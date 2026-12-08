//! A TLS handshake on the plain HTTP port is closed quietly. Port of `web_ui_http.py`.
//!
//! A browser that is set to try `https://` first opens a TLS connection to the Web UI port before
//! it falls back to plain HTTP. The Web UI speaks plain HTTP only. Nothing is wrong: the browser
//! falls back and the page opens. The server answers the probe the only way a plain HTTP server
//! can: it closes the connection, and it writes one line now and then instead of an error for
//! each connection.
//!
//! Hyper would read the handshake as a broken request and answer `400`. So the listener looks at
//! the first byte of each connection before it hands the connection over.

use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::serve::Listener;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use crate::clock::Clock;

use super::linger::{Lingering, MOST_LINGERING, Places};

/// The first byte of a TLS record that starts a handshake. No HTTP request starts with it: a
/// request line starts with a letter. (An old SSLv2 hello starts with `0x80`, which no browser
/// sends any more.)
pub const TLS_HANDSHAKE: u8 = 0x16;

/// A browser that upgrades to `https://` does it for each page load. One line per ten minutes is
/// enough to explain it.
pub const SAY_AGAIN_AFTER_SECONDS: f64 = 600.0;

/// How many vetted connections wait for the server to take them.
const BACKLOG: usize = 64;

/// `_time_to_say`: says yes for the first probe, and again for the first one after ten minutes.
pub struct HintGate {
    clock: Arc<dyn Clock>,
    said_at: Mutex<Option<f64>>,
}

impl HintGate {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            said_at: Mutex::new(None),
        }
    }

    pub fn time_to_say(&self) -> bool {
        let now = self.clock.monotonic_seconds();
        let mut said_at = self.said_at.lock().unwrap_or_else(|e| e.into_inner());
        if said_at.is_some_and(|at| now - at < SAY_AGAIN_AFTER_SECONDS) {
            return false;
        }
        *said_at = Some(now);
        true
    }
}

/// Does the first byte of the connection say TLS? The byte stays in the socket buffer. A
/// connection that was dropped, or that sends nothing before it closes, is not a handshake: the
/// normal path finds that out.
async fn starts_a_tls_handshake(stream: &TcpStream) -> bool {
    let mut first = [0u8; 1];
    matches!(stream.peek(&mut first).await, Ok(1) if first[0] == TLS_HANDSHAKE)
}

/// The listener that the server takes connections from. A connection arrives here after its first
/// byte was seen and was not the start of a TLS handshake. Each connection is a
/// [`Lingering`] stream: when the server closes it while the client still sends an upload, the
/// stream reads the rest of the upload before it closes, so the client can finish sending it.
pub struct VettedListener {
    connections: mpsc::Receiver<(Lingering<TcpStream>, SocketAddr)>,
    local: SocketAddr,
}

impl Listener for VettedListener {
    type Io = Lingering<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.connections.recv().await {
            Some(connection) => connection,
            // The task that accepts has stopped, so there is nothing left to serve. The server
            // is going away, and a pending future lets it do so.
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        Ok(self.local)
    }
}

/// Accept on `listener` in a task, look at the first byte of each connection in a task of its
/// own (a client may be slow to send it), and give the listener whose connections passed.
pub fn vet(listener: TcpListener, clock: Arc<dyn Clock>) -> io::Result<VettedListener> {
    let local = listener.local_addr()?;
    let (sender, connections) = mpsc::channel(BACKLOG);
    let gate = Arc::new(HintGate::new(clock));
    let places = Places::new(MOST_LINGERING);
    tokio::spawn(async move {
        let mut listener = listener;
        loop {
            // The receiver goes away when the server stops, and then nobody needs connections.
            let (stream, peer) = tokio::select! {
                accepted = Listener::accept(&mut listener) => accepted,
                () = sender.closed() => break,
            };
            let sender = sender.clone();
            let gate = Arc::clone(&gate);
            let places = Arc::clone(&places);
            tokio::spawn(async move {
                if starts_a_tls_handshake(&stream).await {
                    if gate.time_to_say() {
                        tracing::info!(
                            "a client opened https:// on port {} of the Web UI, which speaks \
                             http:// only. A browser set to always use secure connections tries \
                             this first and then falls back, so the page opens as usual. If the \
                             page does not open, use an address that starts with http://. This \
                             line comes at most once in 10 minutes",
                            local.port()
                        );
                    }
                    return;
                }
                // A closed receiver means the server stopped. The connection is dropped.
                let _ = sender.send((Lingering::new(stream, places), peer)).await;
            });
        }
    });
    Ok(VettedListener { connections, local })
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    use crate::clock::ManualClock;

    use super::*;

    #[test]
    fn the_hint_comes_once_in_ten_minutes() {
        let clock = Arc::new(ManualClock::new(0.0));
        let gate = HintGate::new(clock.clone());
        assert!(gate.time_to_say());
        assert!(!gate.time_to_say());
        clock.advance(599.0);
        assert!(!gate.time_to_say());
        clock.advance(1.0);
        assert!(gate.time_to_say());
        assert!(!gate.time_to_say());
    }

    #[tokio::test]
    async fn a_handshake_is_closed_and_a_request_goes_through() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        let mut vetted = vet(listener, Arc::new(ManualClock::new(0.0))).expect("vet");

        let mut tls = TcpStream::connect(address).await.expect("connect");
        tls.write_all(&[TLS_HANDSHAKE, 3, 1]).await.expect("write");
        let mut buffer = [0u8; 8];
        // The server closes with the handshake bytes unread, which a client sees as a reset.
        match tls.read(&mut buffer).await {
            Ok(0) => {}
            Err(error) if error.kind() == io::ErrorKind::ConnectionReset => {}
            other => panic!("the server must close without an answer, got {other:?}"),
        }

        let mut plain = TcpStream::connect(address).await.expect("connect");
        plain
            .write_all(b"GET / HTTP/1.1\r\n\r\n")
            .await
            .expect("write");
        let (mut accepted, _) = vetted.accept().await;
        let mut first = [0u8; 3];
        accepted.read_exact(&mut first).await.expect("read");
        assert_eq!(&first, b"GET");
    }
}
