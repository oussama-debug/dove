//! The connection: a blocking WebSocket over TLS, one thread, no async runtime.

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use dove_agent::ports::ModelError;
use dove_contract::value::ApiKey;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::client::Request;
use tungstenite::http::HeaderValue;
use tungstenite::protocol::CloseFrame;
use tungstenite::protocol::frame::Utf8Bytes;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Error, Message, WebSocket};

use super::fault::Ending;

const HOST: &str = "generativelanguage.googleapis.com";
pub const ADDRESS: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
/// The provider's own client sends the key in this header, never in the address.
pub const KEY_HEADER: &str = "x-goog-api-key";
const CONNECT_WAIT: Duration = Duration::from_secs(5);
const HANDSHAKE_WAIT: Duration = Duration::from_secs(10);

pub trait Link: Send {
    fn send(&mut self, text: &str) -> Result<(), Ending>;
    /// Waits at most `wait`; `None` when nothing came.
    fn receive(&mut self, wait: Duration) -> Result<Option<String>, Ending>;
}

pub type Dial = dyn Fn(&ApiKey) -> Result<Box<dyn Link>, Ending> + Send + Sync;

/// Finds the key when a session opens, on the session's own thread: the system may ask the person first.
pub type FindKey = dyn Fn() -> Result<ApiKey, ModelError> + Send + Sync;

/// The upgrade request. The header is marked sensitive, so the HTTP crate never prints it.
pub fn request(key: &ApiKey) -> Result<Request, Ending> {
    let mut request = ADDRESS.into_client_request().map_err(|_| Ending::Garbled)?;
    let mut value =
        HeaderValue::from_str(key.expose()).map_err(|_| Ending::Answered { status: 401 })?;
    value.set_sensitive(true);
    request.headers_mut().insert(KEY_HEADER, value);
    Ok(request)
}

pub fn dial(key: &ApiKey) -> Result<Box<dyn Link>, Ending> {
    connect(key).map(|socket| Box::new(socket) as Box<dyn Link>)
}

fn connect(key: &ApiKey) -> Result<Socket, Ending> {
    match rustls::crypto::aws_lc_rs::default_provider().install_default() {
        // Chosen here so a second TLS backend in the build cannot leave rustls unable to pick one;
        // an error only says a provider was installed before, which is as good.
        Ok(()) | Err(_) => {}
    }
    let request = request(key)?;
    let address = (HOST, 443)
        .to_socket_addrs()
        .map_err(|_| Ending::Lost)?
        .next()
        .ok_or(Ending::Lost)?;
    let stream = TcpStream::connect_timeout(&address, CONNECT_WAIT).map_err(|_| Ending::Lost)?;
    let timing = stream.try_clone().map_err(|_| Ending::Lost)?;
    stream.set_nodelay(true).map_err(|_| Ending::Lost)?;
    stream
        .set_read_timeout(Some(HANDSHAKE_WAIT))
        .map_err(|_| Ending::Lost)?;
    stream
        .set_write_timeout(Some(HANDSHAKE_WAIT))
        .map_err(|_| Ending::Lost)?;
    let (socket, _) =
        tungstenite::client_tls_with_config(request, stream, None, None).map_err(|e| match e {
            tungstenite::HandshakeError::Failure(e) => ending(e),
            tungstenite::HandshakeError::Interrupted(_) => Ending::Lost,
        })?;
    Ok(Socket { socket, timing })
}

struct Socket {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    /// The same connection as `socket`'s, kept to change how long a read waits.
    timing: TcpStream,
}

impl Link for Socket {
    fn send(&mut self, text: &str) -> Result<(), Ending> {
        self.socket.send(Message::text(text)).map_err(ending)
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<String>, Ending> {
        self.timing
            .set_read_timeout(Some(wait))
            .map_err(|_| Ending::Lost)?;
        match self.socket.read() {
            Ok(Message::Text(text)) => Ok(Some(text.as_str().to_owned())),
            Ok(Message::Binary(bytes)) => String::from_utf8(bytes.to_vec())
                .map(Some)
                .map_err(|_| Ending::Garbled),
            Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => Ok(None),
            Ok(Message::Close(frame)) => Err(close(frame)),
            Err(Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                Ok(None)
            }
            Err(e) => Err(ending(e)),
        }
    }
}

impl Drop for Socket {
    fn drop(&mut self) {
        let normal = CloseFrame {
            code: CloseCode::Normal,
            reason: Utf8Bytes::default(),
        };
        match self
            .socket
            .close(Some(normal))
            .and_then(|()| self.socket.flush())
        {
            // A close frame is a courtesy to the server; the connection ends with the drop either way.
            Ok(()) | Err(_) => {}
        }
    }
}

fn close(frame: Option<CloseFrame>) -> Ending {
    frame.map_or(Ending::Lost, |f| Ending::Closed {
        code: f.code.into(),
        reason: f.reason.as_str().to_owned(),
    })
}

fn ending(error: Error) -> Ending {
    match error {
        Error::Http(response) => Ending::Answered {
            status: response.status().as_u16(),
        },
        Error::Utf8(_) => Ending::Garbled,
        Error::ConnectionClosed
        | Error::AlreadyClosed
        | Error::Io(_)
        | Error::Tls(_)
        | Error::Capacity(_)
        | Error::Protocol(_)
        | Error::WriteBufferFull(_)
        | Error::Url(_)
        | Error::HttpFormat(_)
        | Error::AttackAttempt => Ending::Lost,
    }
}
