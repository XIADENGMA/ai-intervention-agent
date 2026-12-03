//! The small part of HTTP that the stand-ins of these tests speak: read one request, write one
//! answer and close.
//!
//! The stand-ins are threads on blocking sockets, so that "stop listening before this answer goes
//! out" is exact. A real server would hide that order behind its own tasks.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::Duration;

/// The method, the path, the `Host` header and the body of one request.
pub struct Request {
    pub method: String,
    pub path: String,
    pub host: Option<String>,
    pub body: Vec<u8>,
}

/// Read the head of a request and its body. `None` for a connection that sent nothing,
/// such as the port check of the manager.
pub fn read_request(stream: &mut TcpStream) -> Option<Request> {
    // The accepted socket may inherit the mode of the listening one.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 2048];
    let head_end = loop {
        if let Some(at) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break at + 4;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
        }
        if bytes.len() > 64 * 1024 {
            return None;
        }
    };
    let head = String::from_utf8_lossy(&bytes[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_owned();
    let path = first.next()?.to_owned();
    let headers: Vec<(&str, &str)> = lines.filter_map(|line| line.split_once(':')).collect();
    let header = |wanted: &str| {
        headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value.trim())
    };
    let host = header("host").map(str::to_owned);
    let length = header("content-length")
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut have = bytes.len() - head_end;
    while have < length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                bytes.extend_from_slice(&chunk[..n]);
                have += n;
            }
        }
    }
    let body = bytes[head_end..].to_vec();
    Some(Request {
        method,
        path,
        host,
        body,
    })
}

/// Write an answer and close the connection. `content_type` of `None` sends no such header.
pub fn reply(stream: &mut TcpStream, status: u16, content_type: Option<&str>, body: &[u8]) {
    let kind = content_type.map_or_else(String::new, |kind| format!("Content-Type: {kind}\r\n"));
    let head = format!(
        "HTTP/1.1 {status} X\r\n{kind}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    // A caller that gave up has closed the connection, and that is not an error here.
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Both);
}
