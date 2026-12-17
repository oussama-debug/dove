//! HTTP/1.1 as the decider speaks it: a request head written whole, and the answer read as its bytes
//! arrive, framed by `Content-Length` or chunked. Nothing here touches a socket.

use std::str;

use dove_contract::value::ApiKey;

/// A longer answer is refused, however it is framed.
pub const MOST_BODY: usize = 4 * 1024 * 1024;
/// The status line, headers and trailers together.
pub const MOST_HEAD: usize = 64 * 1024;
const MOST_CHUNK_LINE: usize = 4 * 1024;

/// The head of a JSON `POST`. The key is printable ASCII with no space, so it cannot end the line.
pub fn head(host: &str, path: &str, key: &ApiKey, length: usize) -> Vec<u8> {
    format!(
        "POST {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\n\
         Content-Type: application/json\r\nAccept: application/json\r\nContent-Length: {length}\r\n\r\n",
        key.expose()
    )
    .into_bytes()
}

#[derive(Debug, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    pub retry_after: Option<Box<str>>,
    /// The connection can carry the next request.
    pub keep_alive: bool,
    pub body: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum BadReply {
    #[error("the status line or a header is malformed")]
    Head,
    #[error("the head is over {MOST_HEAD} bytes")]
    LongHead,
    #[error("the answer's length is not given once and plainly")]
    Framing,
    #[error("a chunk size is malformed")]
    ChunkSize,
    #[error("a chunk does not end where its size says")]
    Chunk,
    #[error("the body is over {MOST_BODY} bytes")]
    TooLarge,
}

#[derive(Debug, Default)]
enum Stage {
    #[default]
    Status,
    Headers,
    Sized(usize),
    ChunkSize,
    ChunkData(usize),
    ChunkEnd,
    Trailers,
}

#[derive(Debug, Default)]
struct Head {
    status: u16,
    length: Option<usize>,
    chunked: bool,
    close: bool,
    retry_after: Option<Box<str>>,
}

enum Step {
    More,
    Next,
    Done,
}

/// One answer, fed the bytes as they come.
#[derive(Debug, Default)]
pub struct Reader {
    stage: Stage,
    buffer: Vec<u8>,
    head: Head,
    head_bytes: usize,
    body: Vec<u8>,
    fed: bool,
}

impl Reader {
    /// Whether any byte of the answer came.
    pub const fn started(&self) -> bool {
        self.fed
    }

    /// # Errors
    /// `BadReply` when the bytes so far cannot begin a well-framed answer within the limits.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Option<Reply>, BadReply> {
        self.fed |= !bytes.is_empty();
        self.buffer.extend_from_slice(bytes);
        loop {
            match self.step()? {
                Step::More => return Ok(None),
                Step::Next => {}
                Step::Done => return Ok(Some(self.reply())),
            }
        }
    }

    fn step(&mut self) -> Result<Step, BadReply> {
        match self.stage {
            Stage::Status => self.status_line(),
            Stage::Headers => match self.head_line()? {
                None => Ok(Step::More),
                Some(line) if line.is_empty() => self.body_starts(),
                Some(line) => self.head.header(&line).map(|()| Step::Next),
            },
            Stage::Sized(left) => Ok(match self.body_part(left) {
                0 => Step::Done,
                left => {
                    self.stage = Stage::Sized(left);
                    Step::More
                }
            }),
            Stage::ChunkSize => self.chunk_size(),
            Stage::ChunkData(left) => Ok(match self.body_part(left) {
                0 => {
                    self.stage = Stage::ChunkEnd;
                    Step::Next
                }
                left => {
                    self.stage = Stage::ChunkData(left);
                    Step::More
                }
            }),
            Stage::ChunkEnd => self.chunk_end(),
            Stage::Trailers => match self.head_line()? {
                None => Ok(Step::More),
                Some(line) if line.is_empty() => Ok(Step::Done),
                Some(line) if line.contains(&b':') => Ok(Step::Next),
                Some(_) => Err(BadReply::Head),
            },
        }
    }

    fn status_line(&mut self) -> Result<Step, BadReply> {
        let Some(line) = self.head_line()? else {
            return Ok(Step::More);
        };
        let (version_1_1, status) = status(&line)?;
        self.head = Head {
            status,
            close: !version_1_1,
            ..Head::default()
        };
        self.stage = Stage::Headers;
        Ok(Step::Next)
    }

    fn chunk_size(&mut self) -> Result<Step, BadReply> {
        let Some(line) =
            line(&mut self.buffer, MOST_CHUNK_LINE).map_err(|Long| BadReply::ChunkSize)?
        else {
            return Ok(Step::More);
        };
        self.stage = match chunk_size(&line)? {
            0 => Stage::Trailers,
            size if size > MOST_BODY.saturating_sub(self.body.len()) => {
                return Err(BadReply::TooLarge);
            }
            size => Stage::ChunkData(size),
        };
        Ok(Step::Next)
    }

    /// Moves up to `left` bytes into the body, and says how many are still to come.
    fn body_part(&mut self, left: usize) -> usize {
        let taken = left.min(self.buffer.len());
        self.body.extend(self.buffer.drain(..taken));
        left.saturating_sub(taken)
    }

    fn chunk_end(&mut self) -> Result<Step, BadReply> {
        match self.buffer.get(..2) {
            None => Ok(Step::More),
            Some(b"\r\n") => {
                self.buffer.drain(..2);
                self.stage = Stage::ChunkSize;
                Ok(Step::Next)
            }
            Some(_) => Err(BadReply::Chunk),
        }
    }

    fn body_starts(&mut self) -> Result<Step, BadReply> {
        let head = &self.head;
        if head.status == 101 {
            return Err(BadReply::Head);
        }
        if (100..200).contains(&head.status) {
            self.stage = Stage::Status;
            self.head_bytes = 0;
            return Ok(Step::Next);
        }
        if matches!(head.status, 204 | 304) {
            return Ok(Step::Done);
        }
        self.stage = match (head.chunked, head.length) {
            (true, None) => Stage::ChunkSize,
            (false, Some(0)) => return Ok(Step::Done),
            (false, Some(length)) => Stage::Sized(length),
            (true, Some(_)) | (false, None) => return Err(BadReply::Framing),
        };
        Ok(Step::Next)
    }

    fn head_line(&mut self) -> Result<Option<Vec<u8>>, BadReply> {
        let room = MOST_HEAD.saturating_sub(self.head_bytes);
        let line = line(&mut self.buffer, room).map_err(|Long| BadReply::LongHead)?;
        if let Some(line) = &line {
            if line.iter().any(|&byte| matches!(byte, b'\r' | b'\n' | 0)) {
                return Err(BadReply::Head);
            }
            self.head_bytes = self.head_bytes.saturating_add(line.len().saturating_add(2));
        }
        Ok(line)
    }

    fn reply(&mut self) -> Reply {
        Reply {
            status: self.head.status,
            retry_after: self.head.retry_after.take(),
            // Bytes after the answer mean the two sides no longer agree where messages start.
            keep_alive: !self.head.close && self.buffer.is_empty(),
            body: std::mem::take(&mut self.body),
        }
    }
}

impl Head {
    fn header(&mut self, line: &[u8]) -> Result<(), BadReply> {
        let colon = line.iter().position(|&byte| byte == b':');
        let Some((name, value)) = colon.and_then(|at| line.split_at_checked(at)) else {
            return Err(BadReply::Head);
        };
        if name.is_empty() || !name.iter().all(|&byte| is_token(byte)) {
            return Err(BadReply::Head);
        }
        let value = trim(value.get(1..).unwrap_or_default());
        if name.eq_ignore_ascii_case(b"content-length") {
            let length = length(value)?;
            if self.length.is_some_and(|known| known != length) {
                return Err(BadReply::Framing);
            }
            self.length = Some(length);
        } else if name.eq_ignore_ascii_case(b"transfer-encoding") {
            if self.chunked || !value.eq_ignore_ascii_case(b"chunked") {
                return Err(BadReply::Framing);
            }
            self.chunked = true;
        } else if name.eq_ignore_ascii_case(b"connection") {
            self.close |= value
                .split(|&byte| byte == b',')
                .any(|token| trim(token).eq_ignore_ascii_case(b"close"));
        } else if name.eq_ignore_ascii_case(b"retry-after") {
            self.retry_after = str::from_utf8(value).ok().map(Box::from);
        }
        Ok(())
    }
}

/// A line longer than it may be.
struct Long;

/// The next line without its CRLF, or `None` until it is whole.
fn line(buffer: &mut Vec<u8>, most: usize) -> Result<Option<Vec<u8>>, Long> {
    match buffer.windows(2).position(|pair| pair == b"\r\n") {
        Some(end) if end <= most => {
            let mut line: Vec<u8> = buffer.drain(..end.saturating_add(2)).collect();
            line.truncate(end);
            Ok(Some(line))
        }
        Some(_) => Err(Long),
        None if buffer.len() > most.saturating_add(1) => Err(Long),
        None => Ok(None),
    }
}

/// Whether the status line says HTTP/1.1, and its status.
fn status(line: &[u8]) -> Result<(bool, u16), BadReply> {
    let mut parts = line.splitn(3, |&byte| byte == b' ');
    let version_1_1 = match parts.next() {
        Some(b"HTTP/1.1") => true,
        Some(b"HTTP/1.0") => false,
        Some(_) | None => return Err(BadReply::Head),
    };
    let code = parts
        .next()
        .filter(|code| code.len() == 3 && code.iter().all(u8::is_ascii_digit))
        .and_then(|code| str::from_utf8(code).ok()?.parse().ok())
        .filter(|code| (100..=599).contains(code))
        .ok_or(BadReply::Head)?;
    Ok((version_1_1, code))
}

fn length(value: &[u8]) -> Result<usize, BadReply> {
    if value.is_empty() || value.len() > 19 || !value.iter().all(u8::is_ascii_digit) {
        return Err(BadReply::Framing);
    }
    let length: u64 = str::from_utf8(value)
        .ok()
        .and_then(|digits| digits.parse().ok())
        .ok_or(BadReply::Framing)?;
    usize::try_from(length)
        .ok()
        .filter(|&length| length <= MOST_BODY)
        .ok_or(BadReply::TooLarge)
}

/// The size before any `;` extension, in hex.
fn chunk_size(line: &[u8]) -> Result<usize, BadReply> {
    let size = trim(line.split(|&byte| byte == b';').next().unwrap_or_default());
    if size.is_empty() || size.len() > 16 || !size.iter().all(u8::is_ascii_hexdigit) {
        return Err(BadReply::ChunkSize);
    }
    let size = str::from_utf8(size)
        .ok()
        .and_then(|hex| u64::from_str_radix(hex, 16).ok())
        .ok_or(BadReply::ChunkSize)?;
    usize::try_from(size).map_err(|_| BadReply::TooLarge)
}

fn trim(bytes: &[u8]) -> &[u8] {
    let blank = |byte: &u8| matches!(byte, b' ' | b'\t');
    let start = bytes
        .iter()
        .position(|byte| !blank(byte))
        .unwrap_or(bytes.len());
    let end = bytes
        .iter()
        .rposition(|byte| !blank(byte))
        .map_or(start, |end| end.saturating_add(1));
    bytes.get(start..end).unwrap_or_default()
}

const fn is_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'!' | b'#'
                | b'$'
                | b'%'
                | b'&'
                | b'\''
                | b'*'
                | b'+'
                | b'-'
                | b'.'
                | b'^'
                | b'_'
                | b'`'
                | b'|'
                | b'~'
        )
}
