//! HTTP/1.1 client for the updater, with the behaviour of `esp_http_client`.
//!
//! Only what the firmware uses: GET, explicit redirects, bodies with a length,
//! chunked, or up to the end of the connection. `http://` is known so that a
//! redirect to it can be refused, but it is never connected.
use crate::stream::{Connector, Stream, StreamErr};
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::ffi::CStr;
use core::fmt::Write;
use pm_hal::{EspErr, EspResult, loge, logw};

const TAG: &CStr = c"HTTP_CLIENT";
const USER_AGENT: &str = "ESP32 HTTP Client/1.0";
/// Limit of ESP-IDF's HTTP parser for all headers of a response.
const MAX_HEADERS: usize = 80 * 1024;

#[derive(Clone, PartialEq, Eq, Debug)]
struct Url {
    https: bool,
    host: String,
    port: u16,
    /// Path and query.
    target: String,
}

fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    text.as_bytes().get(..prefix.len()).is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
}

impl Url {
    fn parse(url: &str) -> Option<Url> {
        // Anything else could smuggle a second line into the request.
        if !url.bytes().all(|c| c.is_ascii_graphic()) {
            return None;
        }
        let (https, rest) = if starts_with_ignore_case(url, "https://") {
            (true, &url[8..])
        } else if starts_with_ignore_case(url, "http://") {
            (false, &url[7..])
        } else {
            return None;
        };
        let rest = rest.split('#').next()?;
        let split = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, target) = rest.split_at(split);
        // User names in the URL are for the server to see, not part of the host.
        let authority = authority.rsplit('@').next()?;
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, port.parse().ok().filter(|p| *p != 0)?),
            None => (authority, if https { 443 } else { 80 }),
        };
        if host.is_empty() || !host.bytes().all(|c| c.is_ascii_alphanumeric() || b"-._".contains(&c)) {
            return None;
        }
        let target = if target.starts_with('/') { target.to_string() } else { alloc::format!("/{target}") };
        Some(Url { https, host: host.to_string(), port, target })
    }
}

pub struct Config<'a> {
    pub url: &'a str,
    pub timeout_ms: u32,
    /// Bytes read from the connection at once.
    pub buffer_size: usize,
}

enum Body {
    /// Bytes left.
    Length(u64),
    Chunked(Chunk),
    /// Up to the end of the connection.
    UntilClose,
    Complete,
}
enum Chunk {
    /// The line with the size, as far as received.
    Size(Vec<u8>),
    Data(u64),
    /// Line end after a chunk: bytes left.
    DataEnd(u8),
    /// Trailers. Length of the current line.
    Trailer(usize),
}

pub struct Client<'c, C: Connector> {
    connector: &'c C,
    url: Url,
    timeout_ms: u32,
    headers: Vec<(&'static str, String)>,
    stream: Option<C::Stream>,
    /// Bytes from the connection.
    buffer: Vec<u8>,
    /// Body bytes that came together with the headers, decoded.
    cached: Vec<u8>,
    cached_pos: usize,
    status: i32,
    location: Option<String>,
    body: Body,
    /// Why the last `read` stopped early, with the codes of `perform`. ESP-IDF 6.1.1 tells these apart, 6.1.0 always
    /// gave `HTTP_INCOMPLETE_DATA`.
    failure: Option<EspErr>,
}

impl<'c, C: Connector> Client<'c, C> {
    /// `esp_http_client_init`. `None` for a bad URL.
    pub fn new(connector: &'c C, config: &Config) -> Option<Self> {
        let Some(url) = Url::parse(config.url) else {
            loge!(TAG, "Error parse url {}", config.url);
            return None;
        };
        Some(Client {
            connector,
            url,
            timeout_ms: config.timeout_ms,
            headers: Vec::new(),
            stream: None,
            buffer: alloc::vec![0; config.buffer_size],
            cached: Vec::new(),
            cached_pos: 0,
            status: 0,
            location: None,
            body: Body::Complete,
            failure: None,
        })
    }
    pub fn set_header(&mut self, name: &'static str, value: &str) {
        self.headers.retain(|h| !h.0.eq_ignore_ascii_case(name));
        self.headers.push((name, value.to_string()));
    }
    /// Status code of the last response. 0 before the first one.
    pub fn status_code(&self) -> i32 {
        self.status
    }
    /// `esp_http_client_get_transport_type() == HTTP_TRANSPORT_OVER_SSL`.
    pub fn is_https(&self) -> bool {
        self.url.https
    }
    /// Closes the connection. The client can be opened again.
    pub async fn close(&mut self) {
        if let Some(mut stream) = self.stream.take() {
            stream.finish().await;
        }
    }

    /// Connects, with certificate verification, and sends the request.
    pub async fn open(&mut self) -> EspResult {
        self.location = None;
        self.cached.clear();
        self.cached_pos = 0;
        if self.stream.is_none() {
            self.stream = Some(self.connect().await?);
        }
        let mut request = String::with_capacity(512 + self.url.target.len());
        let _ = write!(request, "GET {} HTTP/1.1\r\n", self.url.target);
        let _ = write!(request, "User-Agent: {USER_AGENT}\r\nHost: {}\r\n", self.url.host);
        for (name, value) in &self.headers {
            let _ = write!(request, "{name}: {value}\r\n");
        }
        request.push_str("\r\n");
        let stream = self.stream.as_mut().ok_or(EspErr::HTTP_CONNECT)?;
        if stream.write_all(request.as_bytes(), self.timeout_ms).await.is_err() {
            loge!(TAG, "Error write request");
            self.stream = None;
            return Err(EspErr::HTTP_WRITE_DATA);
        }
        Ok(())
    }

    async fn connect(&self) -> EspResult<C::Stream> {
        // The updater only ever attaches a certificate bundle, never a plain transport.
        if !self.url.https {
            loge!(TAG, "No transport found");
            return Err(EspErr::HTTP_INVALID_TRANSPORT);
        }
        let stream = self.connector.connect_tls(&self.url.host, self.url.port, self.timeout_ms).await;
        stream.inspect_err(|_| loge!(TAG, "Connection failed, sock < 0"))
    }

    /// Reads the response headers. Returns the length of the body, 0 if unknown.
    /// `HTTP_EAGAIN` on a timeout, `FAIL` for all other problems.
    pub async fn fetch_headers(&mut self) -> EspResult<u64> {
        self.status = -1;
        let stream = self.stream.as_mut().ok_or(EspErr::FAIL)?;
        let mut head = Vec::new();
        let end = loop {
            let count = match stream.read(&mut self.buffer, self.timeout_ms).await {
                Ok(0) | Err(StreamErr::Failed) => return Err(EspErr::FAIL),
                Err(StreamErr::Timeout) => {
                    logw!(TAG, "Connection timed out before data was ready!");
                    return Err(EspErr::HTTP_EAGAIN);
                }
                Ok(count) => count,
            };
            let searched = head.len().saturating_sub(3);
            head.extend_from_slice(&self.buffer[..count]);
            if let Some(at) = head[searched..].windows(4).position(|w| w == b"\r\n\r\n") {
                break searched + at;
            }
            if head.len() > MAX_HEADERS {
                return Err(EspErr::FAIL);
            }
        };
        let (length, body) = self.parse_headers(&head[..end]).ok_or(EspErr::FAIL)?;
        self.body = body;
        let mut rest = core::mem::take(&mut head);
        rest.drain(..end + 4);
        let count = self.decode(&mut rest).ok_or(EspErr::FAIL)?;
        rest.truncate(count);
        self.cached = rest;
        self.cached_pos = 0;
        Ok(length)
    }

    fn parse_headers(&mut self, head: &[u8]) -> Option<(u64, Body)> {
        let mut lines = head.split(|c| *c == b'\n').map(|line| line.strip_suffix(b"\r").unwrap_or(line));
        let first = lines.next()?;
        let status = first.strip_prefix(b"HTTP/1.").and_then(|rest| rest.get(2..5))?;
        if !status.iter().all(u8::is_ascii_digit) {
            return None;
        }
        self.status = status.iter().fold(0, |n, c| n * 10 + i32::from(c - b'0'));
        let (mut length, mut chunked) = (None, false);
        for line in lines {
            let colon = line.iter().position(|c| *c == b':')?;
            let (name, value) = (&line[..colon], line[colon + 1..].trim_ascii());
            if name.eq_ignore_ascii_case(b"Location") {
                self.location = Some(String::from_utf8_lossy(value).into_owned());
            } else if name.eq_ignore_ascii_case(b"Content-Length") {
                let number: u64 =
                    core::str::from_utf8(value).ok().filter(|v| v.bytes().all(|c| c.is_ascii_digit()))?.parse().ok()?;
                // Two different lengths, or a length that is not one, is an attack or a broken server.
                if length.replace(number).is_some_and(|old| old != number) {
                    return None;
                }
            } else if name.eq_ignore_ascii_case(b"Transfer-Encoding") {
                chunked = value.eq_ignore_ascii_case(b"chunked");
                if !chunked {
                    return None;
                }
            }
        }
        let no_body = self.status / 100 == 1 || self.status == 204 || self.status == 304;
        Some(match (chunked, length) {
            _ if no_body => (0, Body::Complete),
            (true, Some(_)) => return None,
            (true, None) => (0, Body::Chunked(Chunk::Size(Vec::new()))),
            (false, Some(0)) => (0, Body::Complete),
            (false, Some(length)) => (length, Body::Length(length)),
            (false, None) => (0, Body::UntilClose),
        })
    }

    /// Removes the chunk framing in place. Returns the number of body bytes, which
    /// are then at the start of `data`. `None` if the framing is broken.
    fn decode(&mut self, data: &mut [u8]) -> Option<usize> {
        let (mut from, mut to) = (0, 0);
        while from < data.len() {
            let available = data.len() - from;
            match &mut self.body {
                // Bytes after the end belong to no request.
                Body::Complete => break,
                Body::UntilClose => {
                    data.copy_within(from.., to);
                    return Some(to + available);
                }
                Body::Length(left) => {
                    let count = available.min(usize::try_from(*left).unwrap_or(usize::MAX));
                    data.copy_within(from..from + count, to);
                    (from, to) = (from + count, to + count);
                    *left -= count as u64;
                    if *left == 0 {
                        self.body = Body::Complete;
                    }
                }
                Body::Chunked(chunk) => match chunk {
                    Chunk::Size(line) => {
                        let c = data[from];
                        from += 1;
                        if c != b'\n' {
                            line.push(c);
                            if line.len() > 256 {
                                return None;
                            }
                            continue;
                        }
                        let text = line.split(|c| *c == b';').next()?.trim_ascii();
                        if text.is_empty() || text.len() > 15 || !text.iter().all(u8::is_ascii_hexdigit) {
                            return None;
                        }
                        let size = u64::from_str_radix(core::str::from_utf8(text).ok()?, 16).ok()?;
                        *chunk = if size == 0 { Chunk::Trailer(0) } else { Chunk::Data(size) };
                    }
                    Chunk::Data(left) => {
                        let count = available.min(usize::try_from(*left).unwrap_or(usize::MAX));
                        data.copy_within(from..from + count, to);
                        (from, to) = (from + count, to + count);
                        *left -= count as u64;
                        if *left == 0 {
                            *chunk = Chunk::DataEnd(2);
                        }
                    }
                    Chunk::DataEnd(left) => {
                        let expected = if *left == 2 { b'\r' } else { b'\n' };
                        if data[from] != expected {
                            return None;
                        }
                        from += 1;
                        *left -= 1;
                        if *left == 0 {
                            *chunk = Chunk::Size(Vec::new());
                        }
                    }
                    Chunk::Trailer(length) => {
                        match data[from] {
                            b'\n' if *length == 0 => self.body = Body::Complete,
                            b'\n' => *length = 0,
                            b'\r' => {}
                            _ => *length += 1,
                        }
                        from += 1;
                    }
                },
            }
        }
        Some(to)
    }

    /// `esp_http_client_is_complete_data_received`.
    pub fn is_complete_data_received(&self) -> bool {
        matches!(self.body, Body::Complete)
    }

    /// Fills `buf`, or returns less at the end of the body or when the connection
    /// stalls. 0 at the end. `HTTP_EAGAIN` if nothing came in time, `FAIL` if the
    /// connection broke before the end.
    pub async fn read(&mut self, buf: &mut [u8]) -> EspResult<usize> {
        let mut done = buf.len().min(self.cached.len() - self.cached_pos);
        buf[..done].copy_from_slice(&self.cached[self.cached_pos..][..done]);
        self.cached_pos += done;
        self.failure = None;
        while done < buf.len() && !self.is_complete_data_received() {
            let space = (buf.len() - done).min(self.buffer.len());
            let stream = self.stream.as_mut().ok_or(EspErr::FAIL)?;
            let failed = match stream.read(&mut buf[done..done + space], self.timeout_ms).await {
                Ok(0) => {
                    self.failure = Some(EspErr::HTTP_CONNECTION_CLOSED);
                    if matches!(self.body, Body::UntilClose) {
                        self.body = Body::Complete;
                    }
                    EspErr::FAIL
                }
                Ok(count) => match self.decode(&mut buf[done..done + count]) {
                    Some(count) => {
                        done += count;
                        continue;
                    }
                    None => EspErr::FAIL,
                },
                Err(StreamErr::Timeout) => {
                    self.failure = Some(EspErr::HTTP_READ_TIMEOUT);
                    EspErr::HTTP_EAGAIN
                }
                Err(StreamErr::Failed) => {
                    self.failure = Some(EspErr::HTTP_INCOMPLETE_DATA);
                    loge!(TAG, "transport_read: error - {} | {}", EspErr::FAIL.0, EspErr::FAIL.name());
                    EspErr::FAIL
                }
            };
            if done == 0 && !self.is_complete_data_received() {
                return Err(failed);
            }
            break;
        }
        Ok(done)
    }

    /// `esp_http_client_set_redirection`. From https only https is accepted.
    pub async fn set_redirection(&mut self) -> EspResult {
        let location = self.location.as_deref().ok_or(EspErr::INVALID_ARG)?;
        if self.url.https && !starts_with_ignore_case(location, "https://") {
            loge!(
                TAG,
                "HTTPS origin can only redirect to https:// targets (got {location}). Set disable_auto_redirect and handle manually if intended."
            );
            return Err(EspErr::HTTP_REDIRECT_DOWNGRADE);
        }
        let Some(url) = Url::parse(location) else {
            loge!(TAG, "Error parse url {location}");
            return Err(EspErr::INVALID_ARG);
        };
        if (&url.host, url.port) != (&self.url.host, self.url.port) {
            self.close().await;
        }
        self.url = url;
        Ok(())
    }

    /// `esp_http_client_perform` with `disable_auto_redirect`: one whole request.
    /// The body goes to `on_data` in pieces, whatever the status code is.
    pub async fn perform(&mut self, on_data: impl FnMut(&[u8])) -> EspResult {
        let result = self.request(on_data).await;
        self.close().await;
        result
    }

    async fn request(&mut self, mut on_data: impl FnMut(&[u8])) -> EspResult {
        self.open().await?;
        if let Err(e) = self.fetch_headers().await {
            return Err(if e == EspErr::HTTP_EAGAIN { e } else { EspErr::HTTP_FETCH_HEADER });
        }
        let mut piece = alloc::vec![0; self.buffer.len()];
        loop {
            let result = self.read(&mut piece).await;
            if let Ok(count) = result {
                if count == 0 {
                    return Ok(());
                }
                on_data(&piece[..count]);
            }
            // `read` first hands out the bytes in front of a failure.
            if !self.is_complete_data_received() && (result.is_err() || self.failure.is_some()) {
                loge!(TAG, "Incomplete data received");
                return Err(self.failure.unwrap_or(EspErr::HTTP_INCOMPLETE_DATA));
            }
        }
    }
}
