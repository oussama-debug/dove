use std::sync::mpsc::Sender;

use crate::ports::{
    CallId, Microphone, MicrophoneError, Model, ModelError, Outcome as Settlement, Said, Screen,
    Session, SoundFormat, Turn,
};
use crate::run::driver::Event;
use crate::run::engine::{Input, Outcome};

/// The model's session and the microphone. Each session has a number, so anything heard from an
/// earlier one is dropped.
pub(crate) struct Talk {
    model: Option<Box<dyn Model>>,
    microphone: Option<Box<dyn Microphone>>,
    inbox: Sender<Event>,
    opened: u64,
    current: Option<u64>,
    session: Option<Box<dyn Session>>,
}

impl Talk {
    pub(crate) fn new(
        model: Option<Box<dyn Model>>,
        microphone: Option<Box<dyn Microphone>>,
        inbox: Sender<Event>,
    ) -> Self {
        Self {
            model,
            microphone,
            inbox,
            opened: 0,
            current: None,
            session: None,
        }
    }

    /// Drops what an earlier session said; costs are counted where the model is wrapped.
    pub(crate) fn current(&mut self, event: Event) -> Option<Input> {
        match event {
            Event::Said {
                said: Said::Used(_) | Said::Estimated(_),
                ..
            } => None,
            Event::Said { session, said } => {
                (self.current == Some(session)).then_some(Input::Said(said))
            }
            Event::Captured { session, captured } => {
                (self.current == Some(session)).then_some(Input::Captured(captured))
            }
            Event::HeardAll { session } => {
                (self.current == Some(session)).then_some(Input::HeardAll)
            }
            Event::Command(_)
            | Event::Heard { .. }
            | Event::Taken { .. }
            | Event::Changed { .. }
            | Event::Tick => None,
        }
    }

    /// The session opens on its own thread; its answers, `Ready` first, come back through the inbox.
    /// The person is heard through the model when it takes sound and a microphone is there.
    pub(crate) fn open(&mut self) -> Outcome {
        let sound = self
            .microphone
            .as_ref()
            .and(self.model.as_ref())
            .and_then(|model| model.abilities().sound);
        let Some(model) = self.model.as_ref() else {
            return Outcome::ModelOpen { open: None, sound };
        };
        self.opened = self.opened.wrapping_add(1);
        let session = self.opened;
        let inbox = self.inbox.clone();
        let hear = Box::new(move |said| drop(inbox.send(Event::Said { session, said })));
        let opened = model.open(hear);
        self.current = Some(session);
        let open = opened.map(|opened| self.session = Some(opened));
        Outcome::ModelOpen {
            open: Some(open),
            sound,
        }
    }

    pub(crate) fn send(&mut self, turn: Turn) {
        let sent = self.session.as_mut().map(|session| session.send(turn));
        self.failed(sent);
    }

    pub(crate) fn settle(&mut self, call: CallId, outcome: Settlement, screen: Option<Screen>) {
        let sent = self
            .session
            .as_mut()
            .map(|session| session.settle(call, outcome, screen));
        self.failed(sent);
    }

    pub(crate) fn close(&mut self) {
        self.session = None;
        self.current = None;
    }

    /// The microphone starts at once; its pieces come to the engine, which holds them until the screen went out.
    pub(crate) fn hear(&mut self, format: SoundFormat) -> Result<(), MicrophoneError> {
        let session = self.current.ok_or(MicrophoneError::Unavailable)?;
        let microphone = self.microphone.as_mut().ok_or(MicrophoneError::NoDevice)?;
        let inbox = self.inbox.clone();
        microphone.start(
            format,
            Box::new(move |captured| drop(inbox.send(Event::Captured { session, captured }))),
        )
    }

    /// The person let go of the key. The microphone hands over what it held before `stop` returns, so a
    /// mark sent after it reaches the inbox behind the last piece.
    pub(crate) fn end_hearing(&mut self) {
        if let Some(microphone) = self.microphone.as_mut() {
            microphone.stop();
        }
        if let Some(session) = self.current {
            drop(self.inbox.send(Event::HeardAll { session }));
        }
    }

    /// Nothing more is heard, and nothing of the answer under way.
    pub(crate) fn cancel_hearing(&mut self) {
        if let Some(microphone) = self.microphone.as_mut() {
            microphone.stop();
        }
        if let Some(session) = self.session.as_mut() {
            session.cancel();
        }
    }

    /// A send the session refuses at once is heard as its failure, as one that fails later would be.
    fn failed(&self, sent: Option<Result<(), ModelError>>) {
        let error = match sent {
            Some(Ok(())) => return,
            Some(Err(error)) => error,
            None => ModelError::Closed,
        };
        if let Some(session) = self.current {
            drop(self.inbox.send(Event::Said {
                session,
                said: Said::Failed(error),
            }));
        }
    }
}
