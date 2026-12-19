//! A small HTTP/1.1 client for the sidecar on 127.0.0.1: one request per connection, JSON bodies,
//! chunked or sized responses, and a server-sent-events stream that can be cancelled. Local only; it
//! never talks to another host.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::backend::Cancel;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

fn connect(port: u16, timeout: Duration) -> io::Result<TcpStream> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

fn send(stream: &mut TcpStream, method: &str, path: &str, body: Option<&[u8]>) -> io::Result<()> {
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nAccept: */*\r\n"
    );
    if let Some(body) = body {
        head.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if let Some(body) = body {
        stream.write_all(body)?;
    }
    stream.flush()
}

/// The status line and headers: the status code and whether the body is chunked.
fn read_head(reader: &mut impl BufRead) -> io::Result<(u16, bool, Option<usize>)> {
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "no HTTP status line"))?;
    let mut chunked = false;
    let mut length = None;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let header = line.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            let value = value.trim();
            if name.eq_ignore_ascii_case("transfer-encoding")
                && value.eq_ignore_ascii_case("chunked")
            {
                chunked = true;
            } else if name.eq_ignore_ascii_case("content-length") {
                length = value.parse().ok();
            }
        }
    }
    Ok((status, chunked, length))
}

/// Reads a chunked body as a plain stream.
struct Chunked<R> {
    inner: R,
    left: usize,
    done: bool,
}

impl<R: BufRead> Read for Chunked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done {
            return Ok(0);
        }
        if self.left == 0 {
            let mut size = String::new();
            self.inner.read_line(&mut size)?;
            let size = size.trim();
            let size = size.split(';').next().unwrap_or("");
            self.left = usize::from_str_radix(size, 16)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
            if self.left == 0 {
                self.done = true;
                return Ok(0);
            }
        }
        let want = buf.len().min(self.left);
        let n = self.inner.read(&mut buf[..want])?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.left -= n;
        if self.left == 0 {
            let mut crlf = String::new();
            self.inner.read_line(&mut crlf)?;
        }
        Ok(n)
    }
}

fn body_reader(
    reader: BufReader<TcpStream>,
    chunked: bool,
    length: Option<usize>,
) -> Box<dyn Read + Send> {
    if chunked {
        Box::new(Chunked {
            inner: reader,
            left: 0,
            done: false,
        })
    } else if let Some(length) = length {
        Box::new(reader.take(length as u64))
    } else {
        Box::new(reader)
    }
}

/// The status and the whole body of a response, read from its start.
fn read_response(mut reader: BufReader<TcpStream>) -> io::Result<(u16, Vec<u8>)> {
    let (status, chunked, length) = read_head(&mut reader)?;
    let mut out = Vec::new();
    body_reader(reader, chunked, length).read_to_end(&mut out)?;
    Ok((status, out))
}

/// One request; the whole response body.
pub(crate) fn request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    timeout: Duration,
) -> io::Result<(u16, Vec<u8>)> {
    let mut stream = connect(port, timeout)?;
    send(&mut stream, method, path, body)?;
    read_response(BufReader::new(stream))
}

/// One request, as `request`, that gives up as soon as `cancel` fires (ticket 34): the connection is closed, which
/// ends the wait for the reply. None when it was cancelled before the reply came.
pub(crate) fn request_cancellable(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    timeout: Duration,
    cancel: &Cancel,
) -> io::Result<Option<(u16, Vec<u8>)>> {
    let mut stream = connect(port, timeout)?;
    send(&mut stream, method, path, body)?;
    let closer = stream.try_clone()?;
    let (tx, rx) = mpsc::channel::<io::Result<(u16, Vec<u8>)>>();
    let reader = BufReader::new(stream);
    let worker = thread::spawn(move || {
        let _ = tx.send(read_response(reader));
    });
    loop {
        if cancel.is_cancelled() {
            // Not joined: on Windows the shutdown does not always wake a read that is waiting for the reply, and the
            // join would wait for the reply limit. The worker ends with its read (ticket 34).
            let _ = closer.shutdown(Shutdown::Both);
            return Ok(None);
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(reply) => {
                let _ = worker.join();
                return reply.map(Some);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let _ = worker.join();
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
    }
}

/// How a stream ended.
pub(crate) enum StreamEnd {
    /// The server finished the response.
    Finished,
    /// `cancel` fired; the connection was closed, which stops the server's generation.
    Cancelled,
}

/// What the reader thread of a stream passes on: the status line once it has arrived, then each body line.
enum Piece {
    Head(u16),
    Line(String),
}

/// Posts a JSON body and passes each line of the streamed response to `on_line` as it arrives.
/// `timeout` bounds the wait for each next line, not the whole stream. The wait for the status line counts too, and
/// `cancel` ends any of these waits (ticket 34).
pub(crate) fn stream_lines(
    port: u16,
    path: &str,
    body: &[u8],
    timeout: Duration,
    cancel: &Cancel,
    on_line: &mut dyn FnMut(&str),
) -> io::Result<(u16, StreamEnd)> {
    let mut stream = connect(port, timeout)?;
    send(&mut stream, "POST", path, Some(body))?;
    let closer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let (tx, rx) = mpsc::channel::<io::Result<Piece>>();
    let lines = thread::spawn(move || {
        let (status, chunked, length) = match read_head(&mut reader) {
            Ok(head) => head,
            Err(e) => {
                let _ = tx.send(Err(e));
                return;
            }
        };
        if tx.send(Ok(Piece::Head(status))).is_err() {
            return;
        }
        let body = BufReader::new(body_reader(reader, chunked, length));
        for line in body.lines() {
            let failed = line.is_err();
            if tx.send(line.map(Piece::Line)).is_err() || failed {
                break;
            }
        }
    });
    let mut status = 0;
    let mut last = Instant::now();
    let end = loop {
        if cancel.is_cancelled() {
            break Ok(StreamEnd::Cancelled);
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(Piece::Head(code))) => {
                status = code;
                last = Instant::now();
            }
            Ok(Ok(Piece::Line(line))) => {
                last = Instant::now();
                on_line(&line);
            }
            Ok(Err(e)) => break Err(e),
            Err(mpsc::RecvTimeoutError::Disconnected) => break Ok(StreamEnd::Finished),
            Err(mpsc::RecvTimeoutError::Timeout) if last.elapsed() > timeout => {
                break Err(io::ErrorKind::TimedOut.into())
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
    };
    let _ = closer.shutdown(Shutdown::Both);
    // Not joined, for the reason in `request_cancellable`: a cancelled stream must not wait for its reader (ticket 34).
    drop(lines);
    end.map(|e| (status, e))
}
