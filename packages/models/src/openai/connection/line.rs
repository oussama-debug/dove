//! One connection on a thread of its own, bridged to async code by channels. While a response is
//! awaited the thread reads in short waits and looks for orders between them; otherwise it waits on
//! its orders, so a send goes out the moment it is given. Dropping the `Line` ends the thread within
//! one read wait, and the connection closes with it.

use std::sync::Arc;
use std::sync::mpsc::{self as std_mpsc, RecvTimeoutError, TryRecvError};
use std::thread;
use std::time::Duration;

use dove_contract::value::ApiKey;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TryRecvError as Unheard;

use crate::openai::connection::link::{Dial, Link};
use crate::openai::protocol::fault::Trouble;

/// The longest one read waits before the thread looks for orders again.
pub const READ_WAIT: Duration = Duration::from_millis(2);
/// While nothing is awaited, how often the thread reads, to answer pings and see the server close.
pub const IDLE_LOOK: Duration = Duration::from_millis(250);
const HEARD: usize = 256;

#[derive(Debug)]
pub enum Heard {
    Open,
    Text(String),
    /// Nothing more comes after this.
    Broken(Trouble),
}

#[derive(Debug)]
enum Order {
    Send(Arc<str>),
    /// The response is over: wait on orders instead of reading.
    Rest,
}

#[derive(Debug)]
pub struct Line {
    orders: std_mpsc::Sender<Order>,
    heard: mpsc::Receiver<Heard>,
}

impl Line {
    /// Dials on the new thread; the first thing heard is `Open`, or why it did not open.
    pub fn open(dial: Arc<Dial>, key: Arc<ApiKey>) -> Self {
        let (orders, inbox) = std_mpsc::channel();
        let (tell, heard) = mpsc::channel(HEARD);
        let spawned = thread::Builder::new()
            .name("model connection".to_owned())
            .spawn(move || serve(&*dial, &key, &inbox, &tell));
        match spawned {
            // With no thread its channel closes at once, which reads as a lost connection.
            Ok(_) | Err(_) => {}
        }
        Self { orders, heard }
    }

    /// # Errors
    /// `Trouble::Lost` once the thread has ended.
    pub fn send(&self, text: Arc<str>) -> Result<(), Trouble> {
        self.orders
            .send(Order::Send(text))
            .map_err(|_| Trouble::Lost)
    }

    /// Nothing more is awaited until the next send.
    pub fn rest(&self) {
        match self.orders.send(Order::Rest) {
            // A thread that ended is seen by the next `settle`.
            Ok(()) | Err(_) => {}
        }
    }

    /// Drops what came after the last response, and says whether the connection still stands.
    pub fn settle(&mut self) -> bool {
        loop {
            match self.heard.try_recv() {
                Ok(Heard::Open | Heard::Text(_)) => {}
                Ok(Heard::Broken(_)) | Err(Unheard::Disconnected) => return false,
                Err(Unheard::Empty) => return true,
            }
        }
    }

    pub async fn hear(&mut self) -> Heard {
        self.heard
            .recv()
            .await
            .unwrap_or(Heard::Broken(Trouble::Lost))
    }
}

fn serve(
    dial: &Dial,
    key: &ApiKey,
    orders: &std_mpsc::Receiver<Order>,
    tell: &mpsc::Sender<Heard>,
) {
    let mut link = match dial(key) {
        Ok(link) => link,
        Err(trouble) => {
            told(tell, Heard::Broken(trouble));
            return;
        }
    };
    if !told(tell, Heard::Open) {
        return;
    }
    let mut awaiting = false;
    while let Some(heard) = step(link.as_mut(), orders, &mut awaiting) {
        let broken = matches!(heard, Heard::Broken(_));
        if !told(tell, heard) || broken {
            return;
        }
    }
}

enum Next {
    Order(Order),
    Read,
    /// The `Line` was dropped.
    Gone,
}

/// Follows orders and reads until something is heard. `None` when the `Line` was dropped.
fn step(
    link: &mut dyn Link,
    orders: &std_mpsc::Receiver<Order>,
    awaiting: &mut bool,
) -> Option<Heard> {
    loop {
        match next(orders, *awaiting) {
            Next::Order(Order::Send(text)) => {
                *awaiting = true;
                if let Err(trouble) = link.send(&text) {
                    return Some(Heard::Broken(trouble));
                }
            }
            Next::Order(Order::Rest) => *awaiting = false,
            Next::Read => match link.receive(READ_WAIT) {
                Ok(Some(text)) => return Some(Heard::Text(text)),
                Ok(None) => {}
                Err(trouble) => return Some(Heard::Broken(trouble)),
            },
            Next::Gone => return None,
        }
    }
}

fn next(orders: &std_mpsc::Receiver<Order>, awaiting: bool) -> Next {
    if awaiting {
        match orders.try_recv() {
            Ok(order) => Next::Order(order),
            Err(TryRecvError::Empty) => Next::Read,
            Err(TryRecvError::Disconnected) => Next::Gone,
        }
    } else {
        match orders.recv_timeout(IDLE_LOOK) {
            Ok(order) => Next::Order(order),
            Err(RecvTimeoutError::Timeout) => Next::Read,
            Err(RecvTimeoutError::Disconnected) => Next::Gone,
        }
    }
}

/// False when nobody listens any more.
fn told(tell: &mpsc::Sender<Heard>, heard: Heard) -> bool {
    tell.blocking_send(heard).is_ok()
}
