use dove_contract::app::Permission;
use dove_contract::value::AppId;

use crate::ports::elements::OnDrop;

/// Tells the engine when the person takes the computer back. The engine listens only while a run is under way.
pub trait Takeover: Send {
    fn start(
        &mut self,
        taken: Box<dyn Fn(Taken) + Send + Sync>,
    ) -> Result<Listening, TakeoverError>;
}

/// Dropping it stops listening.
#[derive(Debug)]
pub struct Listening {
    _stop: OnDrop,
}

impl Listening {
    pub fn new(stop: impl FnOnce() + Send + 'static) -> Self {
        Self {
            _stop: OnDrop::new(stop),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    /// A key, a click or a scroll by the person.
    Person,
    /// The pointer moved, with no key, click or scroll. Right after a card is settled this is the
    /// person's hand leaving the button, so it does not count as taking over.
    PointerMoved,
    /// Secure typing came on, or moved to another app: the app that holds it, when it is known.
    SecureTyping(Option<AppId>),
    ListenerOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TakeoverError {
    #[error("a permission listening needs is off")]
    NotAllowed(Permission),
}
