//! The connection: a blocking WebSocket over TLS, read on a thread of its own.

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use dove_contract::value::ApiKey;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::client::{Request, Response};
use tungstenite::http::HeaderValue;
use tungstenite::http::header::{AUTHORIZATION, RETRY_AFTER};
use tungstenite::protocol::CloseFrame;
use tungstenite::protocol::frame::Utf8Bytes;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Connector, Error, Message, WebSocket};

use crate::openai::connection::tls::{self, HOST};
use crate::openai::protocol::fault::Trouble;
use crate::openai::protocol::wire::refusal;

pub const ADDRESS: &str = "wss://api.openai.com/v1/responses";
const CONNECT_WAIT: Duration = Duration::from_secs(5);
const HANDSHAKE_WAIT: Duration = Duration::from_secs(10);

pub trait Link: Send {
    /// # Errors
    /// `Trouble::Lost` once the connection is gone.
    fn send(&mut self, text: &str) -> Result<(), Trouble>;
    /// Waits at most `wait`; `None` when nothing came.
    ///
    /// # Errors
    /// `Trouble::Lost` once the connection is gone, `Trouble::Garbled` for a message that is not text.
    fn receive(&mut self, wait: Duration) -> Result<Option<String>, Trouble>;
}

pub type Dial = dyn Fn(&ApiKey) -> Result<Box<dyn Link>, Trouble> + Send + Sync;

/// The upgrade request. The key goes as a bearer token in a header marked sensitive, so the HTTP
/// crate never prints it, and never in the address.
///
/// # Errors
/// `Trouble::Garbled` if the address does not parse; `Trouble::NotConnected` if the key cannot be a
/// header.
pub fn request(key: &ApiKey) -> Result<Request, Trouble> {
    let mut request = ADDRESS
        .into_client_request()
        .map_err(|_| Trouble::Garbled)?;
    let mut value = HeaderValue::from_str(&format!("Bearer {}", key.expose()))
        .map_err(|_| Trouble::NotConnected)?;
    value.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, value);
    Ok(request)
}

/// # Errors
/// `Trouble::NotConnected` when no connection was made, `Trouble::Refused` with the status and the
/// error the server answered the upgrade with.
pub fn dial(key: &ApiKey) -> Result<Box<dyn Link>, Trouble> {
    connect(key).map(|socket| Box::new(socket) as Box<dyn Link>)
}

fn connect(key: &ApiKey) -> Result<Socket, Trouble> {
    let request = request(key)?;
    let config = tls::config().ok_or(Trouble::NotConnected)?;
    let address = (HOST, 443)
        .to_socket_addrs()
        .map_err(|_| Trouble::NotConnected)?
        .next()
        .ok_or(Trouble::NotConnected)?;
    let stream =
        TcpStream::connect_timeout(&address, CONNECT_WAIT).map_err(|_| Trouble::NotConnected)?;
    let timing = stream.try_clone().map_err(|_| Trouble::NotConnected)?;
    let waits = [
        stream.set_nodelay(true),
        stream.set_read_timeout(Some(HANDSHAKE_WAIT)),
        stream.set_write_timeout(Some(HANDSHAKE_WAIT)),
    ];
    if waits.iter().any(Result::is_err) {
        return Err(Trouble::NotConnected);
    }
    let (socket, _) =
        tungstenite::client_tls_with_config(request, stream, None, Some(Connector::Rustls(config)))
            .map_err(|e| match e {
                tungstenite::HandshakeError::Failure(Error::Http(response)) => refused(&response),
                tungstenite::HandshakeError::Failure(_)
                | tungstenite::HandshakeError::Interrupted(_) => Trouble::NotConnected,
            })?;
    Ok(Socket { socket, timing })
}

fn refused(response: &Response) -> Trouble {
    let retry_after = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok());
    let body = response.body().as_deref();
    Trouble::Refused(refusal(response.status().as_u16(), retry_after, body))
}

struct Socket {
    socket: WebSocket<MaybeTlsStream<TcpStream>>,
    /// The same connection as `socket`'s, kept to change how long a read waits.
    timing: TcpStream,
}

impl Link for Socket {
    fn send(&mut self, text: &str) -> Result<(), Trouble> {
        self.socket
            .send(Message::text(text))
            .map_err(|_| Trouble::Lost)
    }

    fn receive(&mut self, wait: Duration) -> Result<Option<String>, Trouble> {
        self.timing
            .set_read_timeout(Some(wait))
            .map_err(|_| Trouble::Lost)?;
        match self.socket.read() {
            Ok(Message::Text(text)) => Ok(Some(text.as_str().to_owned())),
            Ok(Message::Binary(bytes)) => String::from_utf8(bytes.to_vec())
                .map(Some)
                .map_err(|_| Trouble::Garbled),
            Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_)) => Ok(None),
            Ok(Message::Close(_)) => Err(Trouble::Lost),
            Err(Error::Io(e))
                if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                Ok(None)
            }
            Err(Error::Utf8(_)) => Err(Trouble::Garbled),
            Err(_) => Err(Trouble::Lost),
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
