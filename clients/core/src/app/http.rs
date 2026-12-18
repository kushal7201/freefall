//! A small HTTP/1.1 client for a server on this computer (Ollama).
//!
//! Loopback only: any other address is refused before a connection, so no
//! setting and no variable can make the app send a request somewhere else.
//! No proxy, no redirects, no TLS, one request per connection.
//!
//! The socket never blocks. On Windows a blocking read that times out leaves
//! the socket in an indeterminate state (`transport.rs` tells the story), and
//! nothing wakes a blocked read from another thread. So a wait looks at the
//! socket a few dozen times a second, and [`Cancel`] ends a request at any
//! point, in the middle of a download too.

use std::fmt;
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Bodies are JSON both ways. Named here so that the platform crates can read
/// an answer without a JSON dependency of their own.
pub use serde_json::{Value, json};

/// Ends a request from another thread. The connection is closed, which is
/// also how Ollama learns that nobody waits for a load or a download any more.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// To connect. What listens on this computer accepts at once, and Windows
    /// takes two seconds to say that nothing does.
    pub connect: Duration,
    /// The longest silence of the server, before and inside an answer.
    pub silence: Duration,
    /// The largest body that is read as a whole.
    pub body: usize,
    /// The longest line of a streamed body.
    pub line: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            connect: Duration::from_secs(1),
            silence: Duration::from_secs(10),
            body: 8 << 20,
            line: 1 << 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The address is not on this computer: nothing was sent.
    NotLoopback(SocketAddr),
    /// Nothing accepts connections there.
    NoServer,
    /// It accepted the connection and then said nothing for too long.
    Silent,
    /// [`Cancel`] was used.
    Cancelled,
    /// The connection ended in the middle of the answer.
    Broken(String),
    /// What came back is not HTTP, not JSON, or larger than allowed.
    Bad(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotLoopback(addr) => write!(f, "{addr} is not on this computer"),
            Error::NoServer => write!(f, "nothing answers there"),
            Error::Silent => write!(f, "no answer in time"),
            Error::Cancelled => write!(f, "cancelled"),
            Error::Broken(why) => write!(f, "the connection broke: {why}"),
            Error::Bad(why) => write!(f, "unexpected answer: {why}"),
        }
    }
}

impl std::error::Error for Error {}

/// The status line and the headers together, and one line of them.
const HEAD_LIMIT: usize = 64 << 10;

#[derive(Debug, Clone)]
pub struct Client {
    addr: SocketAddr,
    limits: Limits,
}

impl Client {
    pub fn new(addr: SocketAddr) -> Result<Client, Error> {
        // to_canonical: ::ffff:127.0.0.1 is 127.0.0.1.
        if !addr.ip().to_canonical().is_loopback() {
            return Err(Error::NotLoopback(addr));
        }
        Ok(Client {
            addr,
            limits: Limits::default(),
        })
    }

    pub fn limits(mut self, limits: Limits) -> Client {
        self.limits = limits;
        self
    }

    /// As [`limits`](Self::limits), for the one limit that differs per request.
    pub fn silence(mut self, silence: Duration) -> Client {
        self.limits.silence = silence;
        self
    }

    pub fn get(&self, path: &str, cancel: &Cancel) -> Result<Response, Error> {
        self.request("GET", path, None, cancel)
    }

    pub fn post(&self, path: &str, body: &Value, cancel: &Cancel) -> Result<Response, Error> {
        self.request("POST", path, Some(body), cancel)
    }

    pub fn delete(&self, path: &str, body: &Value, cancel: &Cancel) -> Result<Response, Error> {
        self.request("DELETE", path, Some(body), cancel)
    }

    /// Sends the request and reads the status and the headers. The body waits
    /// in the [`Response`].
    fn request(&self, method: &str, path: &str, body: Option<&Value>, cancel: &Cancel) -> Result<Response, Error> {
        if !path.starts_with('/') || !path.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(Error::Bad("not a path".into()));
        }
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nAccept: application/json\r\nConnection: close\r\n",
            self.addr
        );
        if let Some(body) = body {
            let body = body.to_string();
            request.push_str("Content-Type: application/json\r\n");
            request.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
        } else {
            request.push_str("\r\n");
        }
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let tcp = TcpStream::connect_timeout(&self.addr, self.limits.connect).map_err(|_| Error::NoServer)?;
        let _ = tcp.set_nodelay(true);
        tcp.set_nonblocking(true).map_err(|e| Error::Broken(e.to_string()))?;
        let mut wire = Wire {
            tcp,
            cancel: cancel.clone(),
            silence: self.limits.silence,
            buf: Vec::new(),
            pos: 0,
        };
        wire.send(request.as_bytes())?;
        loop {
            let (status, body) = wire.head()?;
            if status >= 200 {
                return Ok(Response {
                    status,
                    wire,
                    body,
                    limits: self.limits,
                    ready: Vec::new(),
                });
            }
            // 100 Continue and its like: the answer itself comes after it.
        }
    }
}

pub struct Response {
    pub status: u16,
    wire: Wire,
    body: Body,
    limits: Limits,
    /// Decoded bytes of the body that no line took yet.
    ready: Vec<u8>,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The next line of the body, without its end; None after the last one.
    /// Comes back as soon as the line is there.
    pub fn line(&mut self) -> Result<Option<String>, Error> {
        let mut looked = 0;
        loop {
            if let Some(end) = self.ready[looked..].iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.ready.drain(..=looked + end).collect();
                return Ok(Some(text(&line)));
            }
            looked = self.ready.len();
            if looked > self.limits.line {
                return Err(Error::Bad("a line that never ends".into()));
            }
            if !self.more()? {
                let rest = std::mem::take(&mut self.ready);
                return Ok((!rest.is_empty()).then(|| text(&rest)));
            }
        }
    }

    /// The whole body (what is left of it).
    pub fn text(mut self) -> Result<String, Error> {
        while self.more()? {
            if self.ready.len() > self.limits.body {
                return Err(Error::Bad("an answer that is far too long".into()));
            }
        }
        Ok(String::from_utf8_lossy(&self.ready).into_owned())
    }

    pub fn json(self) -> Result<Value, Error> {
        serde_json::from_str(&self.text()?).map_err(|_| Error::Bad("not JSON".into()))
    }

    /// Appends the next bytes of the body to `ready`; false at its end.
    fn more(&mut self) -> Result<bool, Error> {
        loop {
            match &mut self.body {
                Body::Over => return Ok(false),
                Body::UntilClose => {
                    if !self.wire.fill()? {
                        self.body = Body::Over;
                        return Ok(false);
                    }
                    self.wire.take(u64::MAX, &mut self.ready);
                    return Ok(true);
                }
                Body::Bytes { left, chunked } => {
                    if *left > 0 {
                        if !self.wire.fill()? {
                            return Err(cut_short());
                        }
                        *left -= self.wire.take(*left, &mut self.ready);
                        if *left == 0 && *chunked && !self.wire.line()?.is_empty() {
                            return Err(Error::Bad("a chunk of the wrong length".into()));
                        }
                        return Ok(true);
                    }
                    if !*chunked {
                        self.body = Body::Over;
                        return Ok(false);
                    }
                    let size = self.wire.line()?;
                    let size = size.split(';').next().unwrap_or("").trim();
                    *left = u64::from_str_radix(size, 16).map_err(|_| Error::Bad("not a chunk size".into()))?;
                    if *left == 0 {
                        // The trailers, then the empty line that ends them.
                        while !self.wire.line()?.is_empty() {}
                        self.body = Body::Over;
                        return Ok(false);
                    }
                }
            }
        }
    }
}

enum Body {
    /// So many bytes, or so many in this chunk and then another chunk.
    Bytes {
        left: u64,
        chunked: bool,
    },
    UntilClose,
    Over,
}

/// The socket and the bytes of it that nobody took yet.
struct Wire {
    tcp: TcpStream,
    cancel: Cancel,
    silence: Duration,
    buf: Vec<u8>,
    pos: usize,
}

impl Wire {
    fn send(&mut self, mut bytes: &[u8]) -> Result<(), Error> {
        let mut wait = Wait::new(self.silence);
        while !bytes.is_empty() {
            match self.tcp.write(bytes) {
                Ok(0) => return Err(Error::Broken("it takes no request".into())),
                Ok(n) => {
                    bytes = &bytes[n..];
                    wait = Wait::new(self.silence);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => wait.a_moment(&self.cancel)?,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(Error::Broken(e.to_string())),
            }
        }
        Ok(())
    }

    /// Waits for at least one byte in the buffer; false at the end of the stream.
    fn fill(&mut self) -> Result<bool, Error> {
        if self.pos < self.buf.len() {
            return Ok(true);
        }
        self.buf.resize(16 << 10, 0);
        self.pos = 0;
        let wait = Wait::new(self.silence);
        let got = loop {
            if self.cancel.is_cancelled() {
                break Err(Error::Cancelled);
            }
            match self.tcp.read(&mut self.buf) {
                Ok(n) => break Ok(n),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    if let Err(e) = wait.a_moment(&self.cancel) {
                        break Err(e);
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => break Err(Error::Broken(e.to_string())),
            }
        };
        self.buf.truncate(*got.as_ref().unwrap_or(&0));
        got.map(|n| n > 0)
    }

    /// Moves at most `max` waiting bytes to `out` and says how many.
    fn take(&mut self, max: u64, out: &mut Vec<u8>) -> u64 {
        let n = (self.buf.len() - self.pos).min(usize::try_from(max).unwrap_or(usize::MAX));
        out.extend_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        n as u64
    }

    /// One line of the head or between two chunks, without its end.
    fn line(&mut self) -> Result<String, Error> {
        let mut line = Vec::new();
        loop {
            if !self.fill()? {
                return Err(cut_short());
            }
            let rest = &self.buf[self.pos..];
            if let Some(end) = rest.iter().position(|b| *b == b'\n') {
                line.extend_from_slice(&rest[..end]);
                self.pos += end + 1;
                return Ok(text(&line));
            }
            line.extend_from_slice(rest);
            self.pos = self.buf.len();
            if line.len() > HEAD_LIMIT {
                return Err(Error::Bad("a header that never ends".into()));
            }
        }
    }

    /// The status, and how the body that follows ends.
    fn head(&mut self) -> Result<(u16, Body), Error> {
        let first = self.line()?;
        let status = first
            .strip_prefix("HTTP/1.")
            .and_then(|rest| rest.split(' ').nth(1))
            .and_then(|code| code.parse().ok())
            .filter(|code| (100..600).contains(code))
            .ok_or_else(|| Error::Bad("not HTTP".into()))?;
        let mut body = Body::UntilClose;
        let mut size = first.len();
        loop {
            let line = self.line()?;
            if line.is_empty() {
                break;
            }
            size += line.len();
            if size > HEAD_LIMIT {
                return Err(Error::Bad("headers that never end".into()));
            }
            let Some((name, value)) = line.split_once(':') else {
                return Err(Error::Bad("not a header".into()));
            };
            let value = value.trim();
            if name.eq_ignore_ascii_case("transfer-encoding") {
                if !value.eq_ignore_ascii_case("chunked") {
                    return Err(Error::Bad("an encoding this app does not read".into()));
                }
                body = Body::Bytes { left: 0, chunked: true };
            } else if name.eq_ignore_ascii_case("content-length") && !matches!(body, Body::Bytes { chunked: true, .. })
            {
                // Chunked wins when both are there (RFC 9112, 6.3).
                let left = value.parse().map_err(|_| Error::Bad("not a length".into()))?;
                body = Body::Bytes { left, chunked: false };
            }
        }
        if status < 200 || status == 204 || status == 304 {
            body = Body::Over;
        }
        Ok((status, body))
    }
}

/// One silence of the server.
struct Wait {
    since: Instant,
    longest: Duration,
}

impl Wait {
    fn new(longest: Duration) -> Wait {
        Wait {
            since: Instant::now(),
            longest,
        }
    }

    /// Sleeps until the next look at the socket: often at first, an answer
    /// here takes a moment, and less often while a model loads.
    fn a_moment(&self, cancel: &Cancel) -> Result<(), Error> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let waited = self.since.elapsed();
        if waited >= self.longest {
            return Err(Error::Silent);
        }
        let pause = match waited.as_millis() {
            0..20 => 1,
            20..500 => 8,
            _ => 30,
        };
        std::thread::sleep(Duration::from_millis(pause).min(self.longest - waited));
        Ok(())
    }
}

fn cut_short() -> Error {
    Error::Broken("it ended in the middle".into())
}

fn text(line: &[u8]) -> String {
    String::from_utf8_lossy(line).trim_end_matches(['\r', '\n']).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, channel};

    /// A server that answers one request with `parts`, one write each with a
    /// short pause between, and hands over the request it got.
    fn server(parts: Vec<&'static str>) -> (Client, Receiver<String>) {
        server_that(move |tcp| {
            for part in &parts {
                if tcp.write_all(part.as_bytes()).is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        })
    }

    fn server_that(answer: impl Fn(&mut TcpStream) + Send + 'static) -> (Client, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let client = Client::new(listener.local_addr().unwrap()).unwrap();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let (mut tcp, _) = listener.accept().unwrap();
            tx.send(request(&mut tcp)).unwrap();
            answer(&mut tcp);
        });
        (client, rx)
    }

    /// The head and the body of what a client sent.
    fn request(tcp: &mut TcpStream) -> String {
        let mut got = Vec::new();
        let mut byte = [0u8; 1];
        while !got.ends_with(b"\r\n\r\n") {
            assert_eq!(tcp.read(&mut byte).unwrap(), 1);
            got.push(byte[0]);
        }
        let head = String::from_utf8(got).unwrap();
        let length = head
            .lines()
            .find_map(|l| l.strip_prefix("Content-Length: "))
            .map_or(0, |n| n.parse().unwrap());
        let mut body = vec![0; length];
        tcp.read_exact(&mut body).unwrap();
        head + &String::from_utf8(body).unwrap()
    }

    fn lines(mut r: Response) -> Result<Vec<String>, Error> {
        let mut out = Vec::new();
        while let Some(line) = r.line()? {
            out.push(line);
        }
        Ok(out)
    }

    #[test]
    fn only_this_computer_is_ever_asked() {
        for away in [
            "10.0.0.2:11434",
            "0.0.0.0:11434",
            "8.8.8.8:80",
            "[::]:11434",
            "[2001:db8::1]:80",
        ] {
            let addr: SocketAddr = away.parse().unwrap();
            assert_eq!(Client::new(addr).err(), Some(Error::NotLoopback(addr)));
        }
        for here in ["127.0.0.1:11434", "127.8.9.1:1", "[::1]:11434", "[::ffff:127.0.0.1]:80"] {
            assert!(Client::new(here.parse().unwrap()).is_ok(), "{here}");
        }
    }

    #[test]
    fn a_get_and_a_post_look_like_http() {
        let (client, asked) = server(vec![
            "HTTP/1.1 200 OK\r\nContent-Length: 17\r\n\r\n{\"version\"",
            ":\"1.2\"}",
        ]);
        let answer = client.get("/api/version", &Cancel::default()).unwrap();
        assert!(answer.ok());
        assert_eq!(answer.json().unwrap()["version"], "1.2");
        let asked = asked.recv().unwrap();
        assert!(
            asked.starts_with("GET /api/version HTTP/1.1\r\nHost: 127.0.0.1:"),
            "{asked}"
        );
        assert!(
            asked.contains("\r\nConnection: close\r\n") && asked.ends_with("\r\n\r\n"),
            "{asked}"
        );

        let (client, asked) = server(vec!["HTTP/1.1 404 Not Found\r\ncontent-length: 2\r\n\r\n{}"]);
        let answer = client
            .post("/api/show", &json!({"model": "é"}), &Cancel::default())
            .unwrap();
        assert_eq!((answer.status, answer.ok()), (404, false));
        let asked = asked.recv().unwrap();
        assert!(asked.starts_with("POST /api/show HTTP/1.1\r\n"), "{asked}");
        assert!(
            asked.contains("\r\nContent-Length: 14\r\n\r\n{\"model\":\"é\"}"),
            "bytes, not characters: {asked}"
        );
    }

    #[test]
    fn a_path_cannot_smuggle_a_header() {
        let client = Client::new("127.0.0.1:9".parse().unwrap()).unwrap();
        for path in ["api", "/a b", "/a\r\nX: y", ""] {
            assert!(
                matches!(client.get(path, &Cancel::default()), Err(Error::Bad(_))),
                "{path:?}"
            );
        }
    }

    #[test]
    fn chunks_are_put_together_wherever_they_are_cut() {
        let (client, _asked) = server(vec![
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            "6;name=value\r\n{\"a\":1\r",
            "\n4\r\n}\n{\"\r\n9\r\nb\":2}\n\nla\r\n",
            "2\r\nst\r\n0\r\nTrailer: x\r\n\r\n",
        ]);
        let r = client.get("/", &Cancel::default()).unwrap();
        assert_eq!(lines(r).unwrap(), ["{\"a\":1}", "{\"b\":2}", "", "last"]);
    }

    #[test]
    fn a_line_comes_before_the_body_is_over() {
        let (client, _asked) = server_that(|tcp| {
            tcp.write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n6\r\nfirst\n\r\n")
                .unwrap();
            // The second line only after the client saw the first one.
            assert_eq!(tcp.read(&mut [0u8; 1]).unwrap_or(0), 0);
        });
        let mut r = client.get("/", &Cancel::default()).unwrap();
        assert_eq!(r.line().unwrap().as_deref(), Some("first"));
    }

    #[test]
    fn without_a_length_the_body_ends_with_the_connection() {
        let (client, _asked) = server(vec!["HTTP/1.0 200 OK\r\n\r\none\r\ntw", "o"]);
        assert_eq!(
            lines(client.get("/", &Cancel::default()).unwrap()).unwrap(),
            ["one", "two"]
        );
        let (client, _asked) = server(vec!["HTTP/1.1 100 Continue\r\n\r\n", "HTTP/1.1 204 No Content\r\n\r\n"]);
        let r = client.get("/", &Cancel::default()).unwrap();
        assert_eq!((r.status, r.text().unwrap()), (204, String::new()));
    }

    #[test]
    fn an_answer_cut_short_is_never_a_whole_one() {
        for cut in [
            "HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nhalf",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nA\r\nhalf",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nhalf\r\n",
        ] {
            let (client, _asked) = server(vec![cut]);
            let r = client.get("/", &Cancel::default()).unwrap();
            assert!(matches!(r.text(), Err(Error::Broken(_))), "{cut}");
        }
        let (client, _asked) = server(vec!["HTTP/1.1 200 OK\r\nContent-"]);
        assert!(matches!(client.get("/", &Cancel::default()), Err(Error::Broken(_))));
    }

    #[test]
    fn what_is_not_http_or_too_long_is_refused() {
        for bad in [
            "220 mail.example ESMTP\r\n\r\n",
            "HTTP/1.1 abc\r\n\r\n",
            "HTTP/1.1 200 OK\r\nno colon\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\n\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n",
        ] {
            let (client, _asked) = server(vec![bad]);
            assert!(
                matches!(client.get("/", &Cancel::default()), Err(Error::Bad(_))),
                "{bad}"
            );
        }
        let chunk = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n";
        for bad in ["zz\r\n", "2\r\nabc\r\n", "FFFFFFFFFFFFFFFFF\r\n"] {
            let (client, _asked) = server(vec![chunk, bad]);
            let r = client.get("/", &Cancel::default()).unwrap();
            assert!(matches!(r.text(), Err(Error::Bad(_))), "{bad}");
        }
        let small = Limits {
            body: 10,
            line: 10,
            ..Limits::default()
        };
        let (client, _asked) = server_that(|tcp| {
            let _ = tcp.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
            while tcp.write_all(&[b'x'; 4096]).is_ok() {}
        });
        let mut r = client.limits(small).get("/", &Cancel::default()).unwrap();
        assert!(matches!(r.line(), Err(Error::Bad(_))));
        assert!(matches!(r.text(), Err(Error::Bad(_))));
        let (client, _asked) = server_that(|tcp| {
            let _ = tcp.write_all(b"HTTP/1.1 200 OK\r\nX: ");
            while tcp.write_all(&[b'x'; 4096]).is_ok() {}
        });
        assert!(matches!(client.get("/", &Cancel::default()), Err(Error::Bad(_))));
    }

    #[test]
    fn a_server_that_says_nothing_is_not_waited_for_forever() {
        let (client, _asked) = server_that(|tcp| {
            let _ = tcp.read(&mut [0u8; 1]);
        });
        let client = client.silence(Duration::from_millis(150));
        let start = Instant::now();
        assert_eq!(client.get("/", &Cancel::default()).err(), Some(Error::Silent));
        assert!(start.elapsed() >= Duration::from_millis(150) && start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn nobody_there_is_its_own_error() {
        // Port 1: nothing listens there, and no other test can take it.
        let client = Client::new("127.0.0.1:1".parse().unwrap()).unwrap();
        assert_eq!(client.get("/", &Cancel::default()).err(), Some(Error::NoServer));
    }

    #[test]
    fn cancel_ends_a_request_from_another_thread_and_closes_the_connection() {
        let (closed_tx, closed) = channel();
        let (client, _asked) = server_that(move |tcp| {
            tcp.write_all(b"HTTP/1.1 200 OK\r\n\r\nfirst\n").unwrap();
            // Reads 0 or fails when the client is gone.
            closed_tx
                .send(matches!(tcp.read(&mut [0u8; 1]), Ok(0) | Err(_)))
                .unwrap();
        });
        let cancel = Cancel::default();
        let mut r = client.silence(Duration::from_secs(60)).get("/", &cancel).unwrap();
        assert_eq!(r.line().unwrap().as_deref(), Some("first"));
        let other = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            other.cancel();
        });
        let start = Instant::now();
        assert_eq!(r.line(), Err(Error::Cancelled));
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
        drop(r);
        assert!(closed.recv_timeout(Duration::from_secs(5)).unwrap());
        // And a request that is cancelled before it starts never connects.
        let client = Client::new("127.0.0.1:1".parse().unwrap()).unwrap();
        assert_eq!(client.get("/", &cancel).err(), Some(Error::Cancelled));
    }
}
