//! A connection that the server closes while the client still sends a request body stays open until
//! the body has been read to its end.
//!
//! The server answers some requests before it reads their body: a task that does not exist (404),
//! a method that the route does not know (405), a cross-origin write (403), a rate limit (429).
//! Hyper writes the answer and closes the connection. When the client has sent more than the socket
//! buffers hold, the bytes that arrive after the close get a reset from the operating system, and
//! the reset can erase the answer before the client reads it. The client then sees a broken pipe in
//! place of the answer.
//!
//! The Python program did not close in that case. Werkzeug read the rest of the body, so the client
//! finished its upload and read the answer. [`Lingering`] does the same. It sees the bytes that pass
//! through it, and it knows from `Content-Length` or from the chunk framing how much of the current
//! body is still to come. When the server closes while a body is owed, the connection reads and
//! drops what is owed, and then it closes. The answer is written at once, as before.
//!
//! A connection that owes nothing closes at once, as before: an idle connection, and one that the
//! client closed. A client that sends `Expect: 100-continue` may send its body before the
//! `100 Continue` (RFC 9110, section 10.1.1), so the body of such a request is owed from the head.
//! The wait ends when the client closes its side, when [`IDLE`] passes without a byte, when
//! [`LIMIT`] bytes have been dropped, or when [`TOTAL`] has passed. At most [`MOST_LINGERING`]
//! connections wait at the same time.
//!
//! An answer that goes out while the body is still unread says `Connection: close`, as the Python
//! program's does. Hyper closes the connection after such an answer without saying so, and a client
//! that reused the connection for its next request then failed. See [`answer_and_mark_unread`].

use std::future::Future;
use std::io::{self, IoSlice};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use axum::body::{Body, BodyDataStream, Bytes};
use axum::extract::Request;
use axum::http::HeaderValue;
use axum::http::header::{CONNECTION, CONTENT_LENGTH, TRANSFER_ENCODING};
use axum::response::Response;
use futures_util::Stream;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::time::{Instant, Sleep, sleep};

/// How long a connection waits for the next byte of a body that it reads only so that it can close.
pub const IDLE: Duration = Duration::from_secs(30);

/// The most bytes that one connection reads and drops before it closes.
pub const LIMIT: u64 = 1 << 30;

/// The longest that one connection waits for the end of a body, however fast or slow the client
/// sends. A bound on time only: an upload that is still going after this long is cut off.
pub const TOTAL: Duration = Duration::from_secs(600);

/// The most connections that wait for the end of a body at the same time. A connection that comes
/// when all places are taken closes at once, as it did before.
pub const MOST_LINGERING: usize = 256;

/// The size of one read while a body is dropped.
const CHUNK: usize = 16 * 1024;

/// The most bytes that the next read may take: a chunk, or less when the limit is nearer than that,
/// so that the limit is never passed.
fn room(limit: u64, seen: u64) -> usize {
    limit.saturating_sub(seen).min(CHUNK as u64) as usize
}

/// The longest head of a request that the framing reads. A longer head is not followed.
const MAX_HEAD: usize = 64 * 1024;

/// The longest size line or trailer line of a chunked body.
const MAX_LINE: usize = 1024;

/// The limits of one connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub idle: Duration,
    pub bytes: u64,
    pub total: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            idle: IDLE,
            bytes: LIMIT,
            total: TOTAL,
        }
    }
}

/// The places for the connections that wait for the end of a body.
#[derive(Debug)]
pub struct Places {
    used: AtomicUsize,
    most: usize,
}

impl Places {
    pub fn new(most: usize) -> Arc<Self> {
        Arc::new(Self {
            used: AtomicUsize::new(0),
            most,
        })
    }

    /// How many connections wait now.
    pub fn in_use(&self) -> usize {
        self.used.load(Ordering::Acquire)
    }

    /// One place, or `None` when all are taken. The place is given back when it is dropped.
    fn take(self: &Arc<Self>) -> Option<Place> {
        let mut used = self.used.load(Ordering::Acquire);
        loop {
            if used >= self.most {
                return None;
            }
            match self.used.compare_exchange_weak(
                used,
                used + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(Place {
                        places: Arc::clone(self),
                    });
                }
                Err(now) => used = now,
            }
        }
    }
}

struct Place {
    places: Arc<Places>,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.places.used.fetch_sub(1, Ordering::AcqRel);
    }
}

/// What the bytes of one connection say about the request that is being read.
#[derive(Debug)]
pub struct Framing {
    state: State,
}

#[derive(Debug)]
enum State {
    /// The head of a request, with the bytes of it so far.
    Head(Vec<u8>),
    /// A body of `remaining` bytes.
    Length { remaining: u64 },
    /// A chunked body, in the part that comes next.
    Chunked(Chunk),
    /// A request that the framing cannot follow. Nothing is owed for it.
    Unknown,
}

#[derive(Debug)]
enum Chunk {
    /// A size line, with the bytes of it so far.
    Size(Vec<u8>),
    /// The data of a chunk, `remaining` bytes of it.
    Data(u64),
    /// The line break that ends the data of a chunk.
    LineEnd,
    /// A trailer line, with the bytes of it so far. An empty line ends the body.
    Trailer(Vec<u8>),
}

enum Step {
    More,
    Done,
    Broken,
}

impl Default for Framing {
    fn default() -> Self {
        Self {
            state: State::Head(Vec::new()),
        }
    }
}

impl Framing {
    /// Is the body of the current request still to come? Closing now would cut it off.
    pub fn owes_body(&self) -> bool {
        match &self.state {
            State::Length { remaining } => *remaining > 0,
            State::Chunked(_) => true,
            State::Head(_) | State::Unknown => false,
        }
    }

    /// Follow the bytes that the connection delivered, in the order they came.
    pub fn feed(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let state = std::mem::replace(&mut self.state, State::Unknown);
            self.state = match state {
                State::Unknown => return,
                State::Head(mut head) => {
                    let known = head.len();
                    head.extend_from_slice(bytes);
                    match head_end(&head, known) {
                        // A head that ends past the limit is not followed, even when its end came
                        // in the read that passed the limit.
                        Some(end) if end > MAX_HEAD => return,
                        Some(end) => {
                            bytes = &bytes[end - known..];
                            after_head(&head[..end])
                        }
                        None if head.len() > MAX_HEAD => return,
                        None => {
                            bytes = &[];
                            State::Head(head)
                        }
                    }
                }
                State::Length { remaining } => {
                    let take = remaining.min(bytes.len() as u64) as usize;
                    bytes = &bytes[take..];
                    let remaining = remaining - take as u64;
                    if remaining == 0 {
                        State::Head(Vec::new())
                    } else {
                        State::Length { remaining }
                    }
                }
                State::Chunked(mut chunk) => match chunk.feed(&mut bytes) {
                    Step::More => State::Chunked(chunk),
                    Step::Done => State::Head(Vec::new()),
                    Step::Broken => return,
                },
            };
        }
    }
}

/// The end of the blank line that closes a head, searched from `known` on. `None` while the head
/// is not complete. The head ends at an LF that is followed by an LF or by a CRLF, so it may end in
/// LF LF, LF CRLF, CRLF LF or CRLF CRLF. httparse, which hyper uses, accepts all four.
fn head_end(head: &[u8], known: usize) -> Option<usize> {
    let start = known.saturating_sub(3);
    (start..head.len()).find_map(|at| {
        if head[at] != b'\n' {
            return None;
        }
        match &head[at + 1..] {
            [b'\n', ..] => Some(at + 2),
            [b'\r', b'\n', ..] => Some(at + 3),
            _ => None,
        }
    })
}

/// The state after a head: the body that the head announces.
fn after_head(head: &[u8]) -> State {
    let mut length: Option<u64> = None;
    // Whether the last `Transfer-Encoding` line ends in `chunked`. hyper decides by that line.
    let mut chunked: Option<bool> = None;
    for line in head.split(|b| *b == b'\n').skip(1) {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let Some(colon) = line.iter().position(|b| *b == b':') else {
            continue;
        };
        let name = &line[..colon];
        let value = line[colon + 1..].trim_ascii();
        if name.eq_ignore_ascii_case(b"content-length") {
            let Some(n) = decimal(value) else {
                return State::Unknown;
            };
            if length.is_some_and(|known| known != n) {
                return State::Unknown;
            }
            length = Some(n);
        } else if name.eq_ignore_ascii_case(b"transfer-encoding") {
            let last = value.rsplit(|b| *b == b',').next().unwrap_or_default();
            chunked = Some(last.trim_ascii().eq_ignore_ascii_case(b"chunked"));
        }
    }
    match chunked {
        Some(true) => State::Chunked(Chunk::Size(Vec::new())),
        // A request whose last coding is not `chunked` has no length that can be read. hyper
        // answers it with 400 Bad Request and closes the connection.
        Some(false) => State::Unknown,
        None => match length {
            None | Some(0) => State::Head(Vec::new()),
            Some(remaining) => State::Length { remaining },
        },
    }
}

/// A decimal number of digits only, as `Content-Length` is written.
fn decimal(text: &[u8]) -> Option<u64> {
    if text.is_empty() || !text.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(text).ok()?.parse().ok()
}

/// The size of a chunk: hexadecimal digits, before any `;` extension, with white space allowed only
/// after them, as hyper reads it. A size that does not fit in 64 bits is refused. Leading zeros do
/// not overflow, as in hyper's checked arithmetic.
fn chunk_size(line: &[u8]) -> Option<u64> {
    let digits = line.split(|b| *b == b';').next()?.trim_ascii_end();
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    u64::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
}

/// Takes the bytes of one line of a chunked body from `bytes`, up to its LF or to the end of
/// `bytes`. `Some(true)` when the line ended, `Some(false)` when it did not, and `None` when the
/// line is longer than [`MAX_LINE`], whether or not its LF has come. The CR counts.
fn take_line(line: &mut Vec<u8>, bytes: &mut &[u8]) -> Option<bool> {
    let data: &[u8] = bytes;
    let (content, rest, ended) = match data.iter().position(|b| *b == b'\n') {
        Some(at) => (&data[..at], &data[at + 1..], true),
        None => (data, &data[data.len()..], false),
    };
    line.extend_from_slice(content);
    *bytes = rest;
    (line.len() <= MAX_LINE).then_some(ended)
}

impl Chunk {
    /// Follow the bytes of a chunked body. `bytes` is left with the bytes after the part that ended.
    fn feed(&mut self, bytes: &mut &[u8]) -> Step {
        loop {
            if bytes.is_empty() {
                return Step::More;
            }
            match self {
                Chunk::Data(remaining) => {
                    let take = (*remaining).min(bytes.len() as u64) as usize;
                    *bytes = &bytes[take..];
                    *remaining -= take as u64;
                    if *remaining == 0 {
                        *self = Chunk::LineEnd;
                    }
                }
                Chunk::LineEnd => match bytes.iter().position(|b| *b == b'\n') {
                    Some(at) => {
                        *bytes = &bytes[at + 1..];
                        *self = Chunk::Size(Vec::new());
                    }
                    None => *bytes = &[],
                },
                Chunk::Size(line) => {
                    let Some(ended) = take_line(line, bytes) else {
                        return Step::Broken;
                    };
                    if !ended {
                        return Step::More;
                    }
                    match chunk_size(line.as_slice()) {
                        Some(0) => *self = Chunk::Trailer(Vec::new()),
                        Some(size) => *self = Chunk::Data(size),
                        None => return Step::Broken,
                    }
                }
                Chunk::Trailer(line) => {
                    let Some(ended) = take_line(line, bytes) else {
                        return Step::Broken;
                    };
                    if !ended {
                        return Step::More;
                    }
                    if line.trim_ascii().is_empty() {
                        return Step::Done;
                    }
                    line.clear();
                }
            }
        }
    }
}

/// A connection that the server closes while a body is owed. It reads the body first.
pub struct Lingering<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    /// `None` once the stream has gone to a task of its own.
    inner: Option<S>,
    framing: Framing,
    limits: Limits,
    places: Arc<Places>,
    closing: Option<Closing>,
    /// Set once the wait for the body is over: the body was read, a limit was reached, the client
    /// went, or no place was free. The wait is never started again on the same connection, so its
    /// limits do not start over.
    wait_over: bool,
    closed: bool,
}

struct Closing {
    idle: Pin<Box<Sleep>>,
    deadline: Pin<Box<Sleep>>,
    seen: u64,
    _place: Place,
}

impl<S> Lingering<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    pub fn new(inner: S, places: Arc<Places>) -> Self {
        Self::with_limits(inner, places, Limits::default())
    }

    pub fn with_limits(inner: S, places: Arc<Places>, limits: Limits) -> Self {
        Self {
            inner: Some(inner),
            framing: Framing::default(),
            limits,
            places,
            closing: None,
            wait_over: false,
            closed: false,
        }
    }
}

/// Runs one request through `handle`. When the answer goes out before the request body has been
/// read to its end, the answer says `Connection: close`.
///
/// Hyper closes the connection after such an answer, but it does not say so in the answer. A client
/// that keeps the connection for its next request then finds it closed, and the request fails. The
/// Python program says `Connection: close` in the same case, so the Rust program does too. The
/// connection itself waits for the rest of the body first (see [`Lingering`]).
pub async fn answer_and_mark_unread<F, Fut>(req: Request, handle: F) -> Response
where
    F: FnOnce(Request) -> Fut,
    Fut: Future<Output = Response>,
{
    let chunked = req.headers().contains_key(TRANSFER_ENCODING);
    let length = req
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    if !chunked && length.unwrap_or(0) == 0 {
        return handle(req).await;
    }
    let seen = Arc::new(AtomicU64::new(0));
    let ended = Arc::new(AtomicBool::new(false));
    let (parts, body) = req.into_parts();
    let counted = Counted {
        inner: Box::pin(body.into_data_stream()),
        seen: Arc::clone(&seen),
        ended: Arc::clone(&ended),
    };
    let mut response = handle(Request::from_parts(parts, Body::from_stream(counted))).await;
    let read = ended.load(Ordering::Acquire)
        || length.is_some_and(|length| seen.load(Ordering::Acquire) >= length);
    if !read {
        response
            .headers_mut()
            .insert(CONNECTION, HeaderValue::from_static("close"));
    }
    response
}

/// The data of a request body, counted as the handler reads it.
struct Counted {
    inner: Pin<Box<BodyDataStream>>,
    seen: Arc<AtomicU64>,
    ended: Arc<AtomicBool>,
}

impl Stream for Counted {
    type Item = Result<Bytes, axum::Error>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        let next = ready!(this.inner.as_mut().poll_next(cx));
        match &next {
            Some(Ok(chunk)) => {
                this.seen.fetch_add(chunk.len() as u64, Ordering::AcqRel);
            }
            // A body that fails has not ended: the rest of it was not read.
            Some(Err(_)) => {}
            None => this.ended.store(true, Ordering::Release),
        }
        Poll::Ready(next)
    }
}

fn gone<T>() -> Poll<io::Result<T>> {
    Poll::Ready(Err(io::Error::new(
        io::ErrorKind::NotConnected,
        "the stream is with the task that reads the end of the body",
    )))
}

impl<S> AsyncRead for Lingering<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        let Some(inner) = this.inner.as_mut() else {
            return gone();
        };
        let before = buf.filled().len();
        let ready = Pin::new(inner).poll_read(cx, buf);
        if matches!(ready, Poll::Ready(Ok(()))) {
            this.framing.feed(&buf.filled()[before..]);
        }
        ready
    }
}

impl<S> AsyncWrite for Lingering<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut().inner.as_mut() {
            Some(inner) => Pin::new(inner).poll_write(cx, buf),
            None => gone(),
        }
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut().inner.as_mut() {
            Some(inner) => Pin::new(inner).poll_write_vectored(cx, bufs),
            None => gone(),
        }
    }

    fn is_write_vectored(&self) -> bool {
        self.inner
            .as_ref()
            .is_some_and(|inner| inner.is_write_vectored())
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut().inner.as_mut() {
            Some(inner) => Pin::new(inner).poll_flush(cx),
            None => gone(),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if this.inner.is_none() {
            return gone();
        }
        if this.closing.is_none() && !this.wait_over && this.framing.owes_body() {
            match this.places.take() {
                Some(place) => {
                    this.closing = Some(Closing {
                        idle: Box::pin(sleep(this.limits.idle)),
                        deadline: Box::pin(sleep(this.limits.total)),
                        seen: 0,
                        _place: place,
                    });
                }
                // With no place free, the connection closes at once, as it did before.
                None => this.wait_over = true,
            }
        }
        if let Some(closing) = this.closing.as_mut() {
            let Some(inner) = this.inner.as_mut() else {
                return gone();
            };
            let mut chunk = [0u8; CHUNK];
            while this.framing.owes_body() && closing.seen < this.limits.bytes {
                // The total time is checked before every read, so that a client which sends fast,
                // and never lets the idle time pass, is cut off as well.
                if closing.deadline.as_mut().poll(cx).is_ready() {
                    break;
                }
                let count = {
                    let room = room(this.limits.bytes, closing.seen);
                    let mut buffer = ReadBuf::new(&mut chunk[..room]);
                    match Pin::new(&mut *inner).poll_read(cx, &mut buffer) {
                        Poll::Ready(Ok(())) => buffer.filled().len(),
                        Poll::Ready(Err(_)) => break,
                        Poll::Pending => {
                            if closing.idle.as_mut().poll(cx).is_ready() {
                                break;
                            }
                            return Poll::Pending;
                        }
                    }
                };
                if count == 0 {
                    break;
                }
                closing.seen += count as u64;
                this.framing.feed(&chunk[..count]);
                closing
                    .idle
                    .as_mut()
                    .reset(Instant::now() + this.limits.idle);
            }
            // The loop has ended: the body was read, a limit was reached, or the client went. A
            // body that is still owed is not waited for again.
            this.closing = None;
            this.wait_over = true;
        }
        let Some(inner) = this.inner.as_mut() else {
            return gone();
        };
        match Pin::new(inner).poll_shutdown(cx) {
            Poll::Ready(result) => {
                this.closed = true;
                Poll::Ready(result)
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

impl<S> Drop for Lingering<S>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    fn drop(&mut self) {
        // Hyper dropped the connection without closing it, while a body is still owed. A task of
        // its own reads the rest, so that the client does not see a reset.
        if self.closed || self.wait_over || !self.framing.owes_body() {
            return;
        }
        let Some(stream) = self.inner.take() else {
            return;
        };
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        // The task takes over the place, the bytes already dropped and the time that is left, so
        // that the limits of the connection hold across the hand-over.
        let (place, seen, deadline) = match self.closing.take() {
            Some(Closing {
                _place,
                seen,
                deadline,
                ..
            }) => (_place, seen, deadline.deadline()),
            None => match self.places.take() {
                Some(place) => (place, 0, Instant::now() + self.limits.total),
                None => return,
            },
        };
        let framing = std::mem::take(&mut self.framing);
        runtime.spawn(read_to_the_end(
            stream,
            framing,
            self.limits,
            place,
            (deadline, seen),
        ));
    }
}

/// Read and drop what the client still sends, then close the stream. `(deadline, seen)` is the time
/// by which the reading must end, and the number of bytes that were dropped before the hand-over.
async fn read_to_the_end<S>(
    mut stream: S,
    mut framing: Framing,
    limits: Limits,
    place: Place,
    (deadline, mut seen): (Instant, u64),
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut chunk = vec![0u8; CHUNK];
    // The deadline ends the reading, however fast the client sends.
    let _ = tokio::time::timeout_at(deadline, async {
        while framing.owes_body() && seen < limits.bytes {
            let room = room(limits.bytes, seen);
            match tokio::time::timeout(limits.idle, stream.read(&mut chunk[..room])).await {
                Ok(Ok(count)) if count > 0 => {
                    seen += count as u64;
                    framing.feed(&chunk[..count]);
                }
                _ => break,
            }
        }
    })
    .await;
    let _ = stream.shutdown().await;
    drop(place);
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::StreamExt;
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
    use tokio::time::{Instant, timeout};

    use super::*;

    const HEAD_20K: &[u8] = b"POST /x HTTP/1.1\r\nHost: t\r\nContent-Length: 20000\r\n\r\n";

    fn small() -> Limits {
        Limits {
            idle: Duration::from_secs(2),
            bytes: 64 * 1024,
            total: Duration::from_secs(60),
        }
    }

    /// The client side of the pair, and the server side in a wrapper.
    fn pair(limits: Limits) -> (DuplexStream, Lingering<DuplexStream>, Arc<Places>) {
        let (client, server) = duplex(64 * 1024);
        let places = Places::new(MOST_LINGERING);
        let lingering = Lingering::with_limits(server, Arc::clone(&places), limits);
        (client, lingering, places)
    }

    fn framed(bytes: &[u8]) -> Framing {
        let mut framing = Framing::default();
        framing.feed(bytes);
        framing
    }

    /// A stream for the tests. It counts the bytes that are read and the vectored writes that
    /// reach it, and its first shutdown can be made pending, as a stream may be.
    struct Probe {
        inner: DuplexStream,
        shutdown_waits: bool,
        read: Arc<AtomicU64>,
        vectored: Arc<AtomicUsize>,
    }

    impl Probe {
        fn new(inner: DuplexStream) -> Self {
            Self {
                inner,
                shutdown_waits: false,
                read: Arc::new(AtomicU64::new(0)),
                vectored: Arc::new(AtomicUsize::new(0)),
            }
        }
    }

    impl AsyncRead for Probe {
        fn poll_read(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &mut ReadBuf<'_>,
        ) -> Poll<io::Result<()>> {
            let this = self.get_mut();
            let before = buf.filled().len();
            let ready = Pin::new(&mut this.inner).poll_read(cx, buf);
            if matches!(ready, Poll::Ready(Ok(()))) {
                this.read
                    .fetch_add((buf.filled().len() - before) as u64, Ordering::SeqCst);
            }
            ready
        }
    }

    impl AsyncWrite for Probe {
        fn poll_write(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            buf: &[u8],
        ) -> Poll<io::Result<usize>> {
            Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
        }

        /// Writes every slice, and says that it does, so that a vectored write is seen as one.
        fn poll_write_vectored(
            self: Pin<&mut Self>,
            cx: &mut Context<'_>,
            bufs: &[IoSlice<'_>],
        ) -> Poll<io::Result<usize>> {
            let this = self.get_mut();
            this.vectored.fetch_add(1, Ordering::SeqCst);
            let joined: Vec<u8> = bufs.iter().flat_map(|buf| buf.iter().copied()).collect();
            Pin::new(&mut this.inner).poll_write(cx, &joined)
        }

        fn is_write_vectored(&self) -> bool {
            true
        }

        fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            Pin::new(&mut self.get_mut().inner).poll_flush(cx)
        }

        fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
            let this = self.get_mut();
            if this.shutdown_waits {
                this.shutdown_waits = false;
                cx.waker().wake_by_ref();
                return Poll::Pending;
            }
            Pin::new(&mut this.inner).poll_shutdown(cx)
        }
    }

    #[test]
    fn a_length_body_is_owed_until_all_of_it_is_fed() {
        let mut framing = framed(HEAD_20K);
        assert!(framing.owes_body());
        framing.feed(&[0u8; 19_999]);
        assert!(framing.owes_body());
        framing.feed(&[0u8; 1]);
        assert!(!framing.owes_body());
        assert!(matches!(framing.state, State::Head(ref head) if head.is_empty()));
    }

    #[test]
    fn a_head_may_arrive_in_pieces() {
        let mut framing = Framing::default();
        framing.feed(b"POST /x HTTP/1.1\r\nContent-Le");
        assert!(!framing.owes_body());
        framing.feed(b"ngth: 3\r\n\r");
        assert!(!framing.owes_body());
        framing.feed(b"\nabc");
        assert!(!framing.owes_body());
        assert!(matches!(framing.state, State::Head(ref head) if head.is_empty()));
    }

    #[test]
    fn a_request_without_a_body_owes_nothing() {
        assert!(!framed(b"GET /api/health HTTP/1.1\r\nHost: t\r\n\r\n").owes_body());
        assert!(!framed(b"GET / HTTP/1.1\nHost: t\n\n").owes_body());
        assert!(!framed(b"POST / HTTP/1.1\r\nContent-Length: 0\r\n\r\n").owes_body());
    }

    #[test]
    fn a_client_that_waits_for_100_continue_is_owed_its_body_from_the_head() {
        // RFC 9110 lets a client send its body before the `100 Continue`, so the body is owed.
        let mut framing =
            framed(b"POST /x HTTP/1.1\r\nExpect: 100-continue\r\nContent-Length: 10\r\n\r\n");
        assert!(framing.owes_body());
        framing.feed(&[0u8; 9]);
        assert!(framing.owes_body());
        framing.feed(&[0u8; 1]);
        assert!(!framing.owes_body());
    }

    #[test]
    fn a_chunked_body_with_expect_is_owed_from_the_head() {
        let framing = framed(
            b"POST /x HTTP/1.1\r\nExpect: 100-continue\r\nTransfer-Encoding: chunked\r\n\r\n",
        );
        assert!(framing.owes_body());
    }

    #[test]
    fn the_last_transfer_encoding_line_decides_the_framing() {
        // hyper reads the last `Transfer-Encoding` line, and a body is followed only when its last
        // coding is `chunked`.
        assert!(
            framed(b"POST /x HTTP/1.1\r\nTransfer-Encoding: gzip, chunked\r\n\r\n").owes_body()
        );
        assert!(
            !framed(b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked, gzip\r\n\r\nabc").owes_body()
        );
        assert!(
            !framed(
                b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\nTransfer-Encoding: gzip\r\n\r\n"
            )
            .owes_body()
        );
        assert!(
            framed(
                b"POST /x HTTP/1.1\r\nTransfer-Encoding: gzip\r\nTransfer-Encoding: chunked\r\n\r\n"
            )
            .owes_body()
        );
    }

    #[test]
    fn a_head_that_ends_in_lf_crlf_is_read() {
        let mut framing = Framing::default();
        framing.feed(b"POST /x HTTP/1.1\nContent-Length: 3\n\r\nab");
        assert!(framing.owes_body());
        framing.feed(b"c");
        assert!(!framing.owes_body());
    }

    #[test]
    fn a_head_that_ends_in_lf_lf_is_read() {
        let mut framing = Framing::default();
        framing.feed(b"POST /x HTTP/1.1\nContent-Length: 3\n\n");
        assert!(
            framing.owes_body(),
            "the announced body is owed after LF LF"
        );
        framing.feed(b"abc");
        assert!(!framing.owes_body());
    }

    #[test]
    fn a_chunk_size_may_carry_leading_zeros() {
        let mut framing = framed(
            b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n00000000000000000003\r\nab",
        );
        assert!(framing.owes_body());
        framing.feed(b"c\r\n0\r\n\r\n");
        assert!(!framing.owes_body());
    }

    #[test]
    fn a_chunk_size_with_seventeen_significant_digits_is_not_followed() {
        let framing = framed(
            b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n10000000000000000\r\nabc",
        );
        assert!(!framing.owes_body());
    }

    #[test]
    fn a_size_line_is_limited_wherever_its_lf_comes() {
        let head = b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        // The limit counts the bytes before the LF, the CR included: this line is MAX_LINE bytes.
        let mut fits = vec![b'0'; MAX_LINE - 2];
        fits.extend_from_slice(b"3\r\nabc");
        let mut framing = framed(&[&head[..], &fits].concat());
        assert!(framing.owes_body(), "a size line of the limit is followed");
        framing.feed(b"\r\n0\r\n\r\n");
        assert!(!framing.owes_body());
        // One byte more is refused, whether the line comes in one feed or in pieces. The body is
        // not ended here, so a line that is wrongly followed leaves the body owed.
        let mut too_long = vec![b'0'; MAX_LINE - 1];
        too_long.extend_from_slice(b"3\r\nabc");
        assert!(
            !framed(&[&head[..], &too_long].concat()).owes_body(),
            "in one feed"
        );
        let mut framing = framed(head);
        for piece in too_long.chunks(100) {
            framing.feed(piece);
        }
        assert!(!framing.owes_body(), "in pieces");
    }

    #[test]
    fn a_trailer_line_is_limited_wherever_its_lf_comes() {
        let head = b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n";
        let mut trailer = vec![b'X'; MAX_LINE];
        trailer.extend_from_slice(b"\r\n");
        assert!(
            !framed(&[&head[..], &trailer[..]].concat()).owes_body(),
            "in one feed, with its LF"
        );
        // The line passes the limit in pieces, before its LF comes, and it is refused there.
        let long = vec![b'X'; MAX_LINE + 100];
        let mut framing = framed(head);
        for piece in long.chunks(100) {
            framing.feed(piece);
        }
        framing.feed(b"\r\n");
        assert!(!framing.owes_body(), "in pieces, before its LF");
    }

    #[test]
    fn a_size_line_that_passes_the_limit_before_its_lf_is_refused() {
        let head = b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        let long = vec![b'0'; MAX_LINE + 100];
        let mut framing = framed(head);
        for piece in long.chunks(100) {
            framing.feed(piece);
        }
        assert!(!framing.owes_body(), "refused before its LF");
        framing.feed(b"3\r\nabc\r\n");
        assert!(
            !framing.owes_body(),
            "nothing is followed after the refusal"
        );
    }

    #[test]
    fn a_head_that_ends_past_the_limit_is_not_followed() {
        // The blank line of this head comes in the same feed as the bytes that pass the limit.
        let mut head = b"POST /x HTTP/1.1\r\nX-Pad: ".to_vec();
        head.extend_from_slice(&vec![b'a'; MAX_HEAD]);
        head.extend_from_slice(b"\r\nContent-Length: 3\r\n\r\n");
        assert!(
            !framed(&head).owes_body(),
            "the body that this head announces is not owed"
        );
        let within = b"POST /x HTTP/1.1\r\nContent-Length: 3\r\n\r\n";
        assert!(
            framed(within).owes_body(),
            "a head within the limit is followed"
        );
    }

    #[test]
    fn a_chunk_size_with_a_leading_space_is_not_followed() {
        let head = b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        // hyper reads white space only after the digits of a size: a size with a trailing space is
        // followed, and one that begins with a space is refused.
        assert!(
            framed(&[&head[..], &b"3 \r\nabc\r\n"[..]].concat()).owes_body(),
            "a trailing space is followed"
        );
        assert!(
            !framed(&[&head[..], &b" 3\r\nabc\r\n"[..]].concat()).owes_body(),
            "a leading space is refused"
        );
    }

    #[test]
    fn a_chunked_body_is_owed_until_its_last_chunk_and_trailer() {
        let mut framing =
            framed(b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n3;ext=1\r\nabc\r\n");
        assert!(framing.owes_body());
        framing.feed(b"0\r\n");
        assert!(framing.owes_body(), "the trailer section is still to come");
        framing.feed(b"X-Trailer: y\r\n");
        assert!(framing.owes_body());
        framing.feed(b"\r\n");
        assert!(!framing.owes_body());
    }

    #[test]
    fn a_chunked_body_may_arrive_one_byte_at_a_time() {
        let head = b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        let bytes = [&head[..], b"4\r\nabcd\r\n0\r\n\r\n"].concat();
        let mut framing = Framing::default();
        for (i, byte) in bytes.iter().enumerate() {
            framing.feed(std::slice::from_ref(byte));
            let fed = i + 1;
            let owed = fed >= head.len() && fed < bytes.len();
            assert_eq!(framing.owes_body(), owed, "after {fed} bytes");
        }
    }

    #[test]
    fn pipelined_requests_are_followed() {
        let mut framing = framed(b"POST /a HTTP/1.1\r\nContent-Length: 2\r\n\r\nab");
        assert!(!framing.owes_body());
        framing.feed(b"GET /b HTTP/1.1\r\nContent-Length: 3\r\n\r\nxy");
        assert!(framing.owes_body());
        framing.feed(b"z");
        assert!(!framing.owes_body());
    }

    #[test]
    fn a_length_that_cannot_be_read_is_not_followed() {
        assert!(!framed(b"POST /x HTTP/1.1\r\nContent-Length: twenty\r\n\r\nabc").owes_body());
        assert!(
            !framed(b"POST /x HTTP/1.1\r\nContent-Length: 5\r\nContent-Length: 6\r\n\r\nabcdef")
                .owes_body()
        );
        assert!(!framed(b"POST /x HTTP/1.1\r\nTransfer-Encoding: gzip\r\n\r\nabc").owes_body());
    }

    #[test]
    fn a_head_that_never_ends_is_not_followed() {
        let mut framing = Framing::default();
        framing.feed(b"POST /x HTTP/1.1\r\n");
        for _ in 0..(MAX_HEAD / 1024 + 1) {
            framing.feed(&[b'a'; 1024]);
        }
        assert!(!framing.owes_body());
        assert!(matches!(framing.state, State::Unknown));
    }

    #[tokio::test]
    async fn nothing_owed_closes_at_once() {
        let (mut client, mut server, places) = pair(small());
        let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n";
        server.write_all(answer).await.expect("answer");
        timeout(Duration::from_secs(1), server.shutdown())
            .await
            .expect("no wait")
            .expect("shutdown");
        assert_eq!(places.in_use(), 0);
        let mut rest = Vec::new();
        client.read_to_end(&mut rest).await.expect("read");
        assert_eq!(rest, answer);
    }

    #[tokio::test]
    async fn an_upload_in_progress_is_read_to_its_end_before_the_close() {
        let (mut client, mut server, places) = pair(small());
        client.write_all(HEAD_20K).await.expect("head");
        client.write_all(&[1u8; 1000]).await.expect("first part");
        // The connection reads the head and the first part, as it does before it answers.
        let mut first = vec![0u8; HEAD_20K.len() + 1000];
        server.read_exact(&mut first).await.expect("read");
        let answer = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
        server.write_all(answer).await.expect("answer");
        let closing = tokio::spawn(async move {
            server.shutdown().await.expect("shutdown");
            server
        });
        // The client still has 19,000 bytes to send. The close must wait for them.
        for _ in 0..19 {
            client
                .write_all(&[2u8; 1000])
                .await
                .expect("the server still reads the upload");
        }
        client.shutdown().await.expect("the client closes its side");
        let mut server = closing.await.expect("the close finished");
        let mut rest = Vec::new();
        server.read_to_end(&mut rest).await.expect("read");
        assert!(rest.is_empty(), "{} bytes were not read", rest.len());
        assert_eq!(places.in_use(), 0);
        let mut received = Vec::new();
        client.read_to_end(&mut received).await.expect("read");
        assert_eq!(received, answer);
    }

    #[tokio::test]
    async fn a_chunked_upload_is_read_to_its_last_chunk() {
        let (mut client, mut server, _places) = pair(small());
        let head = b"POST /x HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n";
        client.write_all(head).await.expect("head");
        let mut buffer = vec![0u8; head.len()];
        server.read_exact(&mut buffer).await.expect("read");
        let closing = tokio::spawn(async move {
            server.shutdown().await.expect("shutdown");
            server
        });
        client.write_all(b"5\r\nhello\r\n").await.expect("chunk");
        client.write_all(b"0\r\n\r\n").await.expect("last chunk");
        client.shutdown().await.expect("the client closes its side");
        let mut server = closing.await.expect("the close finished");
        let mut rest = Vec::new();
        server.read_to_end(&mut rest).await.expect("read");
        assert!(rest.is_empty(), "{} bytes were not read", rest.len());
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_client_is_given_up_after_the_idle_time() {
        let (mut client, mut server, places) = pair(small());
        client.write_all(HEAD_20K).await.expect("head");
        let mut head = vec![0u8; HEAD_20K.len()];
        server.read_exact(&mut head).await.expect("read");
        let before = Instant::now();
        timeout(Duration::from_secs(60), server.shutdown())
            .await
            .expect("the idle time ends the wait")
            .expect("shutdown");
        let waited = Instant::now() - before;
        assert!(
            waited >= small().idle && waited < small().idle + Duration::from_secs(1),
            "waited {waited:?}"
        );
        assert_eq!(places.in_use(), 0);
    }

    #[tokio::test]
    async fn the_byte_limit_ends_the_wait() {
        let limits = Limits {
            idle: Duration::from_secs(3600),
            bytes: 4096,
            total: Duration::from_secs(3600),
        };
        let (mut client, mut server, places) = pair(limits);
        let head = b"POST /x HTTP/1.1\r\nContent-Length: 1000000\r\n\r\n";
        client.write_all(head).await.expect("head");
        let mut buffer = vec![0u8; head.len()];
        server.read_exact(&mut buffer).await.expect("read");
        client.write_all(&[3u8; 60_000]).await.expect("part");
        timeout(Duration::from_secs(5), server.shutdown())
            .await
            .expect("the byte limit ends the wait")
            .expect("shutdown");
        assert_eq!(places.in_use(), 0);
        // The connection read the limit and no more, so the rest of the bytes that the client sent
        // are still in the pipe.
        client.shutdown().await.expect("the client closes its side");
        let mut rest = Vec::new();
        server.read_to_end(&mut rest).await.expect("read");
        assert_eq!(rest.len(), 60_000 - 4096);
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_that_trickles_is_cut_off_at_the_total_time() {
        let limits = Limits {
            idle: Duration::from_secs(2),
            bytes: 1 << 30,
            total: Duration::from_secs(10),
        };
        let (mut client, mut server, places) = pair(limits);
        client.write_all(HEAD_20K).await.expect("head");
        let mut head = vec![0u8; HEAD_20K.len()];
        server.read_exact(&mut head).await.expect("read");
        // One byte a second: the idle time never passes, so only the total time can end the wait.
        let trickle = tokio::spawn(async move {
            while client.write_all(&[5u8]).await.is_ok() {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        });
        let before = Instant::now();
        timeout(Duration::from_secs(60), server.shutdown())
            .await
            .expect("the total time ends the wait")
            .expect("shutdown");
        let waited = Instant::now() - before;
        assert!(
            waited >= limits.total && waited < limits.total + Duration::from_secs(2),
            "waited {waited:?}"
        );
        assert_eq!(places.in_use(), 0);
        trickle.abort();
    }

    #[tokio::test]
    async fn a_body_that_fails_is_not_taken_as_read() {
        let parts = futures_util::stream::iter(vec![
            Ok::<_, std::io::Error>(Bytes::from_static(b"abcd")),
            Err(std::io::Error::other("the body broke")),
        ]);
        let request = Request::builder()
            .method("POST")
            .uri("/x")
            .header("content-length", "10")
            .body(Body::from_stream(parts))
            .expect("request");
        let response = answer_and_mark_unread(request, |req| async move {
            let mut stream = req.into_body().into_data_stream();
            while let Some(part) = stream.next().await {
                if part.is_err() {
                    break;
                }
            }
            Response::new(Body::empty())
        })
        .await;
        assert_eq!(connection_of(&response), Some(&b"close"[..]));
    }

    #[tokio::test]
    async fn when_all_places_are_taken_the_connection_closes_at_once() {
        let places = Places::new(1);
        let (mut first_client, first) = duplex(64 * 1024);
        let mut first = Lingering::with_limits(first, Arc::clone(&places), small());
        let (mut second_client, second) = duplex(64 * 1024);
        let mut second = Lingering::with_limits(second, Arc::clone(&places), small());
        first_client.write_all(HEAD_20K).await.expect("head");
        second_client.write_all(HEAD_20K).await.expect("head");
        let mut buffer = vec![0u8; HEAD_20K.len()];
        first.read_exact(&mut buffer).await.expect("read");
        second.read_exact(&mut buffer).await.expect("read");
        let first_closing = tokio::spawn(async move {
            first.shutdown().await.expect("shutdown");
        });
        // The first close must take the only place before the second one asks for it. The spawned
        // close runs while this task yields, so the wait is for the state itself, not for a time.
        let started = Instant::now();
        while places.in_use() == 0 {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the first close took no place"
            );
            tokio::task::yield_now().await;
        }
        assert_eq!(places.in_use(), 1, "the first connection took the place");
        // The first connection waits for its body; the second one has no place and closes at once.
        timeout(Duration::from_secs(1), second.shutdown())
            .await
            .expect("the second connection closes at once")
            .expect("shutdown");
        assert_eq!(places.in_use(), 1);
        first_client
            .write_all(&[1u8; 20_000])
            .await
            .expect("the body");
        first_closing.await.expect("the first connection closed");
        assert_eq!(places.in_use(), 0);
        drop(second_client);
    }

    fn upload(length: &str) -> Request {
        Request::builder()
            .method("POST")
            .uri("/x")
            .header("content-length", length)
            .body(Body::from(vec![0u8; 10]))
            .expect("request")
    }

    fn connection_of(response: &Response) -> Option<&[u8]> {
        response
            .headers()
            .get(CONNECTION)
            .map(HeaderValue::as_bytes)
    }

    #[tokio::test]
    async fn an_answer_before_the_body_is_read_says_close() {
        let response =
            answer_and_mark_unread(upload("10"), |_| async { Response::new(Body::empty()) }).await;
        assert_eq!(connection_of(&response), Some(&b"close"[..]));
    }

    #[tokio::test]
    async fn an_answer_after_the_whole_body_is_read_keeps_the_connection() {
        let response = answer_and_mark_unread(upload("10"), |req| async move {
            let bytes = axum::body::to_bytes(req.into_body(), usize::MAX)
                .await
                .expect("the body");
            assert_eq!(bytes.len(), 10);
            Response::new(Body::empty())
        })
        .await;
        assert_eq!(connection_of(&response), None);
    }

    #[tokio::test]
    async fn an_answer_part_way_through_the_body_says_close() {
        // The body comes in two frames, so the handler can stop after the first one.
        let parts = futures_util::stream::iter(vec![
            Ok::<_, std::io::Error>(Bytes::from_static(b"abcd")),
            Ok(Bytes::from_static(b"efghij")),
        ]);
        let request = Request::builder()
            .method("POST")
            .uri("/x")
            .header("content-length", "10")
            .body(Body::from_stream(parts))
            .expect("request");
        let response = answer_and_mark_unread(request, |req| async move {
            let mut stream = req.into_body().into_data_stream();
            let first = stream
                .next()
                .await
                .expect("a first part")
                .expect("no error");
            assert_eq!(first.len(), 4);
            Response::new(Body::empty())
        })
        .await;
        assert_eq!(connection_of(&response), Some(&b"close"[..]));
    }

    #[tokio::test]
    async fn a_request_without_a_body_keeps_the_connection() {
        let request = Request::builder()
            .method("GET")
            .uri("/api/health")
            .body(Body::empty())
            .expect("request");
        let response =
            answer_and_mark_unread(request, |_| async { Response::new(Body::empty()) }).await;
        assert_eq!(connection_of(&response), None);
    }

    #[tokio::test]
    async fn a_chunked_body_is_marked_until_its_end_is_read() {
        let request = || {
            Request::builder()
                .method("POST")
                .uri("/x")
                .header("transfer-encoding", "chunked")
                .body(Body::from("abc"))
                .expect("request")
        };
        let unread =
            answer_and_mark_unread(request(), |_| async { Response::new(Body::empty()) }).await;
        assert_eq!(connection_of(&unread), Some(&b"close"[..]));
        let read = answer_and_mark_unread(request(), |req| async move {
            axum::body::to_bytes(req.into_body(), usize::MAX)
                .await
                .expect("the body");
            Response::new(Body::empty())
        })
        .await;
        assert_eq!(connection_of(&read), None);
    }

    #[tokio::test]
    async fn a_connection_dropped_with_a_body_owed_is_read_in_a_task() {
        // A pipe that holds less than the body, so that the body gets through only as it is read.
        let (mut client, server) = duplex(4 * 1024);
        let places = Places::new(MOST_LINGERING);
        let mut server = Lingering::with_limits(server, Arc::clone(&places), small());
        client.write_all(HEAD_20K).await.expect("head");
        let mut buffer = vec![0u8; HEAD_20K.len()];
        server.read_exact(&mut buffer).await.expect("read");
        drop(server);
        assert_eq!(places.in_use(), 1, "a task reads the rest");
        timeout(Duration::from_secs(5), client.write_all(&[4u8; 20_000]))
            .await
            .expect("the task reads the body as it is sent")
            .expect("write");
        client.shutdown().await.expect("the client closes its side");
        let started = Instant::now();
        while places.in_use() > 0 {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the task did not finish"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    #[tokio::test]
    async fn a_shutdown_that_waits_does_not_start_the_wait_again() {
        let limits = Limits {
            idle: Duration::from_secs(3600),
            bytes: 4096,
            total: Duration::from_secs(3600),
        };
        let (mut client, server) = duplex(64 * 1024);
        let mut probe = Probe::new(server);
        probe.shutdown_waits = true;
        let places = Places::new(MOST_LINGERING);
        let mut server = Lingering::with_limits(probe, Arc::clone(&places), limits);
        let head = b"POST /x HTTP/1.1\r\nContent-Length: 1000000\r\n\r\n";
        client.write_all(head).await.expect("head");
        let mut buffer = vec![0u8; head.len()];
        server.read_exact(&mut buffer).await.expect("read");
        client.write_all(&[3u8; 60_000]).await.expect("part");
        timeout(Duration::from_secs(5), server.shutdown())
            .await
            .expect("the shutdown ends")
            .expect("shutdown");
        assert_eq!(places.in_use(), 0);
        client.shutdown().await.expect("the client closes its side");
        let mut rest = Vec::new();
        server.read_to_end(&mut rest).await.expect("read");
        // The limit was read once. The shutdown that was pending did not start a second wait.
        assert_eq!(rest.len(), 60_000 - 4096);
    }

    #[tokio::test]
    async fn a_connection_whose_wait_is_over_does_not_wait_again_on_drop() {
        let limits = Limits {
            idle: Duration::from_secs(3600),
            bytes: 4096,
            total: Duration::from_secs(3600),
        };
        let (mut client, server) = duplex(64 * 1024);
        let mut probe = Probe::new(server);
        probe.shutdown_waits = true;
        let places = Places::new(MOST_LINGERING);
        let mut server = Lingering::with_limits(probe, Arc::clone(&places), limits);
        let head = b"POST /x HTTP/1.1\r\nContent-Length: 1000000\r\n\r\n";
        client.write_all(head).await.expect("head");
        let mut buffer = vec![0u8; head.len()];
        server.read_exact(&mut buffer).await.expect("read");
        client.write_all(&[3u8; 60_000]).await.expect("part");
        // The first shutdown reads the limit, and then it is pending.
        let first =
            std::future::poll_fn(|cx| Poll::Ready(Pin::new(&mut server).poll_shutdown(cx))).await;
        assert!(first.is_pending());
        assert_eq!(places.in_use(), 0, "the wait gave its place back");
        // Hyper drops the connection now. The wait is over, so no task waits for the rest.
        drop(server);
        assert_eq!(places.in_use(), 0, "no task starts on drop");
    }

    #[tokio::test]
    async fn a_connection_without_a_place_does_not_take_one_later() {
        let limits = Limits {
            idle: Duration::from_secs(3600),
            bytes: 4096,
            total: Duration::from_secs(3600),
        };
        let (mut client, server) = duplex(64 * 1024);
        let mut probe = Probe::new(server);
        probe.shutdown_waits = true;
        let places = Places::new(1);
        let holder = places.take().expect("the holder takes the only place");
        let mut server = Lingering::with_limits(probe, Arc::clone(&places), limits);
        let head = b"POST /x HTTP/1.1\r\nContent-Length: 1000000\r\n\r\n";
        client.write_all(head).await.expect("head");
        let mut buffer = vec![0u8; head.len()];
        server.read_exact(&mut buffer).await.expect("read");
        // No place is free, so the connection does not wait. Its shutdown is pending once.
        let first =
            std::future::poll_fn(|cx| Poll::Ready(Pin::new(&mut server).poll_shutdown(cx))).await;
        assert!(first.is_pending());
        // A place is free now, but the wait was given up for want of one, so Drop must not take it.
        drop(holder);
        assert_eq!(places.in_use(), 0, "the place is free");
        drop(server);
        assert_eq!(
            places.in_use(),
            0,
            "no task starts on drop, even with a place free"
        );
    }

    #[tokio::test]
    async fn a_handed_over_wait_keeps_the_bytes_already_dropped() {
        let limits = Limits {
            idle: Duration::from_secs(3600),
            bytes: 4096,
            total: Duration::from_secs(3600),
        };
        let (mut client, server) = duplex(64 * 1024);
        let probe = Probe::new(server);
        let read = Arc::clone(&probe.read);
        let places = Places::new(MOST_LINGERING);
        let mut server = Lingering::with_limits(probe, Arc::clone(&places), limits);
        let head = b"POST /x HTTP/1.1\r\nContent-Length: 1000000\r\n\r\n";
        client.write_all(head).await.expect("head");
        let mut buffer = vec![0u8; head.len()];
        server.read_exact(&mut buffer).await.expect("read");
        // 3000 bytes are dropped before the hand-over. The task may then drop 1096 more, which is
        // the rest of the limit, and no more, although 2000 more are in the pipe.
        client.write_all(&[3u8; 3000]).await.expect("part");
        let first =
            std::future::poll_fn(|cx| Poll::Ready(Pin::new(&mut server).poll_shutdown(cx))).await;
        assert!(first.is_pending());
        client.write_all(&[3u8; 2000]).await.expect("more");
        client.shutdown().await.expect("the client closes its side");
        drop(server);
        assert_eq!(places.in_use(), 1, "the task holds the place");
        let started = Instant::now();
        while places.in_use() > 0 {
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "the task did not finish"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(
            read.load(Ordering::SeqCst),
            head.len() as u64 + 4096,
            "the limit counts the bytes dropped before the hand-over"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_handed_over_wait_keeps_the_time_that_is_left() {
        let limits = Limits {
            idle: Duration::from_secs(3600),
            bytes: LIMIT,
            total: Duration::from_secs(10),
        };
        let (mut client, server) = duplex(64 * 1024);
        let places = Places::new(MOST_LINGERING);
        let mut server = Lingering::with_limits(server, Arc::clone(&places), limits);
        client.write_all(HEAD_20K).await.expect("head");
        let mut buffer = vec![0u8; HEAD_20K.len()];
        server.read_exact(&mut buffer).await.expect("read");
        // The wait starts now, and no byte comes for six seconds.
        let first =
            std::future::poll_fn(|cx| Poll::Ready(Pin::new(&mut server).poll_shutdown(cx))).await;
        assert!(first.is_pending());
        tokio::time::advance(Duration::from_secs(6)).await;
        drop(server);
        assert_eq!(places.in_use(), 1, "the task holds the place");
        // Before the time that was left runs out, the task still holds the place. A task that
        // ended as soon as it ran would pass the last check alone.
        tokio::time::advance(Duration::from_secs(3)).await;
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        assert_eq!(places.in_use(), 1, "the task still waits at nine seconds");
        // The total time ends at ten seconds, which is the time that was left. A new total from
        // six seconds would end at sixteen.
        tokio::time::advance(Duration::from_secs(2)).await;
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        assert_eq!(places.in_use(), 0, "the wait ended at its first deadline");
    }

    #[tokio::test]
    async fn shutdown_can_be_asked_again_after_it_finished() {
        let (_client, mut server, _places) = pair(small());
        server.shutdown().await.expect("first");
        server.shutdown().await.expect("second");
    }

    #[tokio::test]
    async fn reads_and_writes_pass_through() {
        let (mut client, mut server, _places) = pair(small());
        client.write_all(b"ping").await.expect("write");
        let mut four = [0u8; 4];
        server.read_exact(&mut four).await.expect("read");
        assert_eq!(&four, b"ping");
        server.write_all(b"pong").await.expect("write");
        server.flush().await.expect("flush");
        client.read_exact(&mut four).await.expect("read");
        assert_eq!(&four, b"pong");
    }

    #[tokio::test]
    async fn vectored_writes_reach_the_client() {
        let (mut client, server) = duplex(64 * 1024);
        let probe = Probe::new(server);
        let vectored = Arc::clone(&probe.vectored);
        let mut server = Lingering::with_limits(probe, Places::new(MOST_LINGERING), small());
        assert!(
            server.is_write_vectored(),
            "the stream says that it writes vectored"
        );
        let parts = [IoSlice::new(b"ab"), IoSlice::new(b"cd")];
        let written = server.write_vectored(&parts).await.expect("write");
        assert_eq!(written, 4, "every slice is written");
        assert_eq!(
            vectored.load(Ordering::SeqCst),
            1,
            "one vectored write reaches the stream"
        );
        let mut received = [0u8; 4];
        client.read_exact(&mut received).await.expect("read");
        assert_eq!(&received, b"abcd");
    }
}
