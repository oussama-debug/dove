pub mod command {
    mod fold;
    mod parse;

    pub use fold::fold;
    pub use parse::{Command, Label, Parsed, apps_named, parse};
}

pub mod policy {
    mod decide;
    mod words;

    pub use decide::{
        Chooser, Decision, Refusal, Risk, after_secret, app, press, press_return, said_shortcut,
        scroll, type_into,
    };
}

pub mod ports {
    mod apps;
    mod elements;
    mod input;
    mod microphone;
    mod model;
    mod pointer;
    mod screen;
    mod speech;
    mod takeover;

    pub use apps::{AppError, Apps};
    pub use elements::{
        ActError, Element, ElementId, ElementKind, Elements, InList, Layout, ListName, Page,
        ReadError, Seen, Selection, Watch,
    };
    pub use input::{Input, Scroll, Shortcut, Toward};
    pub use microphone::{Captured, Microphone, MicrophoneError};
    pub use model::{
        Abilities, BRIEF, Busy, CallId, Change, Cut, Dollars, Effect, Entry, Hush, ListShown,
        Model, ModelError, Outcome, Picture, PictureFormat, Pictures, Place, Said, Screen, Session,
        Shown, SoundFormat, Step, Target, Text, Thousandths, Turn, Why,
    };
    pub use pointer::Pointer;
    pub use screen::{
        Capture, PictureNeed, PlaceError, ScreenError, Shot, ShotWindow, picture_due,
    };
    pub use speech::{Heard, Speech, SpeechError};
    pub use takeover::{Listening, Taken, Takeover, TakeoverError};
}

pub mod run {
    mod card;
    mod driver;
    mod engine;
    mod find;
    mod halt;
    mod hear;
    mod line;
    mod loudness;
    mod page;
    mod phrase;
    mod prove;
    mod step;
    mod talk;
    mod think;

    pub use driver::{Clock, Driver, Event};
    pub use engine::{Effect, Engine, Input, Now, Outcome, Talking, Trace};
    pub use loudness::{is_quiet, level};
}

/// Fakes and shared suites for tests, here and in adapters.
pub mod testing {
    pub mod model {
        mod fake;
        pub mod suite;

        pub use fake::FakeModel;
    }

    /// What the engine's run keeps of the steps it tried.
    pub fn kept(engine: &crate::run::Engine) -> String {
        engine.kept()
    }
}

mod agent;

pub use agent::{Adapters, Agent, StartError, Stopped};
