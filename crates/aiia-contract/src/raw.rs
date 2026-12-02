//! Talk to a server over a bare socket.
//!
//! An HTTP client library fixes or refuses some requests: no `Host`, a `Content-Length` that is
//! larger than the body, bytes that are not HTTP at all. A raw step sends such bytes as they are
//! and reads whatever comes back. A missing answer is part of the record: the transcript says if
//! the server closed the connection or kept it open.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};

use crate::exec::{classify, hex};
use crate::transcript::{Body, Response};

/// How long one `read` waits. A short pause keeps the loop quick to notice a complete answer.
const POLL: Duration = Duration::from_millis(25);

/// Send `bytes` to `127.0.0.1:port` and record the answer.
pub fn talk(port: u16, bytes: &[u8], wait: Duration) -> Result<Response> {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5))
        .with_context(|| format!("connect to {address}"))?;
    stream.set_read_timeout(Some(POLL))?;
    // The server may close first, for example on a TLS hello. The write may then fail, and
    // the answer is what matters.
    let _ = stream.write_all(bytes);
    let _ = stream.flush();

    let deadline = Instant::now() + wait;
    let mut received = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    let mut closed = false;
    loop {
        match stream.read(&mut buffer) {
            Ok(0) => {
                closed = true;
                break;
            }
            Ok(count) => received.extend_from_slice(&buffer[..count]),
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            // A reset is how a server that closes with unread bytes looks to the client.
            Err(_) => {
                closed = true;
                break;
            }
        }
        if is_complete(&received) || Instant::now() >= deadline {
            break;
        }
    }
    Ok(parse(&received, closed))
}

/// The position of the blank line that ends the header block.
fn header_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|window| window == b"\r\n\r\n")
}

/// The header lines of an answer, as `(lowercase name, value)`.
fn header_lines(head: &str) -> Vec<(String, String)> {
    head.split("\r\n")
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
        .collect()
}

fn header<'h>(headers: &'h [(String, String)], name: &str) -> Option<&'h str> {
    headers
        .iter()
        .find(|(candidate, _)| candidate == name)
        .map(|(_, value)| value.as_str())
}

fn is_chunked(headers: &[(String, String)]) -> bool {
    header(headers, "transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"))
}

/// Has the whole answer arrived? Only answers that say where they end can be told apart from
/// answers that wait for the connection to close.
fn is_complete(bytes: &[u8]) -> bool {
    let Some(end) = header_end(bytes) else {
        return false;
    };
    let head = String::from_utf8_lossy(&bytes[..end]);
    if !head.starts_with("HTTP/1.") {
        return false;
    }
    let headers = header_lines(&head);
    let body = &bytes[end + 4..];
    if is_chunked(&headers) {
        return body.ends_with(b"0\r\n\r\n");
    }
    if let Some(length) = header(&headers, "content-length").and_then(|v| v.parse::<usize>().ok()) {
        return body.len() >= length;
    }
    // `HEAD` answers, `204` and `304` have no body, and a close ends everything else.
    matches!(status_of(&head), Some(100..=199 | 204 | 304))
}

fn status_of(head: &str) -> Option<u16> {
    let line = head.lines().next()?;
    let mut parts = line.splitn(3, ' ');
    let version = parts.next()?;
    if !version.starts_with("HTTP/1.") {
        return None;
    }
    parts.next()?.parse().ok()
}

/// Join the chunks of a `chunked` body.
fn unchunk(mut body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    while let Some(line_end) = body.windows(2).position(|window| window == b"\r\n") {
        let size_text = String::from_utf8_lossy(&body[..line_end]);
        let size_text = size_text.split(';').next().unwrap_or_default().trim();
        let Ok(size) = usize::from_str_radix(size_text, 16) else {
            break;
        };
        let start = line_end + 2;
        if size == 0 || body.len() < start + size {
            break;
        }
        out.extend_from_slice(&body[start..start + size]);
        body = body.get(start + size + 2..).unwrap_or_default();
    }
    out
}

/// Read what the server wrote. `closed` says if the connection ended.
fn parse(bytes: &[u8], closed: bool) -> Response {
    let answered = header_end(bytes).and_then(|end| {
        let head = String::from_utf8_lossy(&bytes[..end]);
        status_of(&head).map(|status| (status, header_lines(&head), &bytes[end + 4..]))
    });
    let Some((status, headers, rest)) = answered else {
        return Response {
            status: 0,
            headers: Vec::new(),
            body: unanswered(bytes, closed),
        };
    };
    let body = if is_chunked(&headers) {
        unchunk(rest)
    } else if let Some(length) =
        header(&headers, "content-length").and_then(|v| v.parse::<usize>().ok())
    {
        rest[..length.min(rest.len())].to_vec()
    } else {
        rest.to_vec()
    };
    let body = classify(&headers, &body);
    Response {
        status,
        headers,
        body,
    }
}

/// Status `0` stands for "no HTTP answer".
fn unanswered(bytes: &[u8], closed: bool) -> Body {
    if bytes.is_empty() {
        let text = if closed {
            "the server closed the connection without an answer"
        } else {
            "the server kept the connection open without an answer"
        };
        return Body::Text {
            text: text.to_owned(),
        };
    }
    Body::Digest {
        len: bytes.len(),
        sha256: hex(&Sha256::digest(bytes)),
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn a_complete_answer_ends_the_wait() {
        let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi";
        assert!(is_complete(answer));
        assert!(!is_complete(
            b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nhi"
        ));
        assert!(!is_complete(b"HTTP/1.1 200 OK\r\n"));
        assert!(is_complete(b"HTTP/1.1 204 No Content\r\n\r\n"));
        assert!(!is_complete(b"HTTP/1.0 200 OK\r\n\r\npartial"));
    }

    #[test]
    fn an_answer_is_cut_into_status_headers_and_body() {
        let response = parse(
            b"HTTP/1.1 404 NOT FOUND\r\nContent-Type: application/json\r\nContent-Length: 7\r\n\r\n{\"a\":1}extra",
            true,
        );
        assert_eq!(response.status, 404);
        assert_eq!(
            response.headers[0],
            ("content-type".to_owned(), "application/json".to_owned())
        );
        assert_eq!(
            response.body,
            Body::Json {
                value: serde_json::json!({"a": 1})
            }
        );
    }

    #[test]
    fn chunks_are_joined() {
        let response = parse(
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nContent-Type: text/plain\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n",
            true,
        );
        assert_eq!(
            response.body,
            Body::Text {
                text: "abcde".to_owned()
            }
        );
    }

    #[test]
    fn no_answer_says_if_the_server_closed() {
        let closed = parse(b"", true);
        let open = parse(b"", false);
        assert_eq!(closed.status, 0);
        assert_ne!(closed.body, open.body);
        let noise = parse(b"\x15\x03\x01", true);
        assert!(matches!(noise.body, Body::Digest { len: 3, .. }));
    }

    #[test]
    fn a_live_exchange_reads_the_answer_without_waiting_for_the_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept");
            let mut request = [0u8; 64];
            let count = socket.read(&mut request).expect("read");
            assert!(request[..count].starts_with(b"GET / "));
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .expect("write");
            // Keep the connection open: the client must not wait for it to close.
            std::thread::sleep(Duration::from_millis(1500));
        });
        let started = Instant::now();
        let response =
            talk(port, b"GET / HTTP/1.1\r\n\r\n", Duration::from_secs(10)).expect("talk");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(response.status, 200);
        server.join().expect("server thread");
    }

    #[test]
    fn a_server_that_closes_at_once_is_recorded_as_closed() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let port = listener.local_addr().expect("address").port();
        let server = std::thread::spawn(move || {
            let (socket, _) = listener.accept().expect("accept");
            drop(socket);
        });
        let response = talk(port, b"\x16\x03\x01", Duration::from_secs(5)).expect("talk");
        server.join().expect("server thread");
        assert_eq!(response.status, 0);
        assert_eq!(
            response.body,
            Body::Text {
                text: "the server closed the connection without an answer".to_owned()
            }
        );
    }
}
