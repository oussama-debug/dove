//! The decider's connection: one TLS connection kept open from call to call and opened again when
//! the server closes it, all blocking, on the decider's own thread.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};

use crate::openai::connection::tls::{self, HOST};
use crate::openai::decider::http::{Reader, Reply};
use crate::openai::protocol::fault::Trouble;

const CONNECT_WAIT: Duration = Duration::from_secs(5);
const READ_SIZE: usize = 16 * 1024;

pub trait Pipe: Read + Write + Send {
    /// How long each later read or write may wait.
    ///
    /// # Errors
    /// When the wait cannot be set, which means the connection is unusable.
    fn wait(&mut self, wait: Duration) -> io::Result<()>;
}

/// Opens a connection within the given time.
pub type Connect = dyn Fn(Duration) -> Result<Box<dyn Pipe>, Trouble> + Send + Sync;

impl Pipe for StreamOwned<ClientConnection, TcpStream> {
    fn wait(&mut self, wait: Duration) -> io::Result<()> {
        self.sock.set_read_timeout(Some(wait))?;
        self.sock.set_write_timeout(Some(wait))
    }
}

/// # Errors
/// `Trouble::NotConnected` when no TLS connection could be started.
pub fn connect(within: Duration) -> Result<Box<dyn Pipe>, Trouble> {
    let config = tls::config().ok_or(Trouble::NotConnected)?;
    let address = (HOST, 443)
        .to_socket_addrs()
        .map_err(|_| Trouble::NotConnected)?
        .next()
        .ok_or(Trouble::NotConnected)?;
    let mut stream = TcpStream::connect_timeout(&address, within.min(CONNECT_WAIT))
        .map_err(|_| Trouble::NotConnected)?;
    let waits = [
        stream.set_nodelay(true),
        stream.set_read_timeout(Some(within)),
        stream.set_write_timeout(Some(within)),
    ];
    if waits.iter().any(Result::is_err) {
        return Err(Trouble::NotConnected);
    }
    let name = ServerName::try_from(HOST).map_err(|_| Trouble::NotConnected)?;
    let mut tls = ClientConnection::new(config, name).map_err(|_| Trouble::NotConnected)?;
    // Done here, so a refused certificate reads as no connection rather than a lost request.
    tls.complete_io(&mut stream)
        .map_err(|_| Trouble::NotConnected)?;
    if tls.is_handshaking() {
        return Err(Trouble::NotConnected);
    }
    Ok(Box::new(StreamOwned::new(tls, stream)))
}

/// Why one try failed.
enum Missed {
    /// A kept connection gave no byte back: the server had closed it, so the request may go again.
    Stale,
    Trouble(Trouble),
}

impl From<Trouble> for Missed {
    fn from(trouble: Trouble) -> Self {
        Self::Trouble(trouble)
    }
}

pub struct Kept {
    connect: Box<Connect>,
    pipe: Option<Box<dyn Pipe>>,
}

impl Kept {
    pub fn new(connect: Box<Connect>) -> Self {
        Self {
            connect,
            pipe: None,
        }
    }

    /// One request and its answer, on the kept connection when there is one. A kept connection the
    /// server closed is replaced once; asking the decider has no effect but its cost.
    ///
    /// # Errors
    /// `Trouble::OutOfTime` once `by` passes, and the other `Trouble`s by how far the request got.
    pub fn exchange(&mut self, head: &[u8], body: &[u8], by: Instant) -> Result<Reply, Trouble> {
        let kept = self.pipe.is_some();
        match self.attempt(head, body, by) {
            Ok(reply) => Ok(reply),
            Err(Missed::Stale) if kept => self.attempt(head, body, by).map_err(Missed::trouble),
            Err(missed) => Err(missed.trouble()),
        }
    }

    fn attempt(&mut self, head: &[u8], body: &[u8], by: Instant) -> Result<Reply, Missed> {
        let mut pipe = match self.pipe.take() {
            Some(pipe) => pipe,
            None => (self.connect)(left(by)?)?,
        };
        pipe.wait(left(by)?).map_err(|_| Trouble::NotConnected)?;
        match pipe
            .write_all(head)
            .and_then(|()| pipe.write_all(body))
            .and_then(|()| pipe.flush())
        {
            Ok(()) => {}
            Err(error) if timed_out(&error) => return Err(Trouble::OutOfTime.into()),
            Err(_) => return Err(Missed::Stale),
        }
        let reply = answer(pipe.as_mut(), by)?;
        if reply.keep_alive {
            self.pipe = Some(pipe);
        }
        Ok(reply)
    }
}

impl std::fmt::Debug for Kept {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Kept")
            .field("open", &self.pipe.is_some())
            .finish_non_exhaustive()
    }
}

impl Missed {
    fn trouble(self) -> Trouble {
        match self {
            // The request was written and nothing came back.
            Self::Stale => Trouble::Lost,
            Self::Trouble(trouble) => trouble,
        }
    }
}

fn answer(pipe: &mut dyn Pipe, by: Instant) -> Result<Reply, Missed> {
    let mut reader = Reader::default();
    let mut bytes = [0_u8; READ_SIZE];
    loop {
        pipe.wait(left(by)?).map_err(|_| Trouble::Lost)?;
        let read = match pipe.read(&mut bytes) {
            Ok(read) => read,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) if timed_out(&error) => return Err(Trouble::OutOfTime.into()),
            // A reset ends the answer as the server closing would.
            Err(_) => 0,
        };
        if read == 0 {
            return Err(if reader.started() {
                Trouble::Lost.into()
            } else {
                Missed::Stale
            });
        }
        let fed = bytes.get(..read).unwrap_or_default();
        if let Some(reply) = reader.feed(fed).map_err(|_| Trouble::Garbled)? {
            return Ok(reply);
        }
    }
}

fn left(by: Instant) -> Result<Duration, Trouble> {
    let left = by.saturating_duration_since(Instant::now());
    if left.is_zero() {
        Err(Trouble::OutOfTime)
    } else {
        Ok(left)
    }
}

fn timed_out(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}
