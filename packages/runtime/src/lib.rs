//! Runs what the person asks: lanes that think and act at once, never waiting on each other.
//!
//! `board` decides, with no clock or thread of its own; `shell` does what it decides; `ear` turns the
//! person's sound into their words; `decide` asks quick typed questions about them.

pub mod board {
    mod desk;
    mod lane;
    mod message;
    mod reflex;

    pub use desk::{Desk, MOST_QUEUED};
    pub use lane::MOST_TURNS;
    pub use message::{Effect, Finish, Input, Report, Thought, Turn, Words};
    pub use reflex::{Care, Grasp, Grasped, Reflex};
}

pub mod clock {
    mod budget;
    mod mark;

    pub use budget::{Quantile, Target, Verdict, quantile};
    pub use mark::{Mark, Timeline};
}

pub mod decide {
    mod intent;
    mod port;

    pub use intent::{COMPLETE_AT, Meant, SURE_AT, complete, meant};
    pub use port::{
        About, Answer, Choices, Decider, Levels, Probability, Question, Questions, Unaskable,
        Undecided,
    };
}

pub mod ear {
    mod gate;
    mod microphone;
    mod port;
    mod sound;

    pub use gate::{Edge, Gate};
    pub use microphone::{Capture, Captured, Microphone, MicrophoneFault, Tap, capture};
    pub use port::{
        Closed, Ear, EarError, Feed, Heard, Listening, Next, Order, Phrase, Vocabulary, Why,
        session,
    };
    pub use sound::{HalfSample, RATE_HZ, Sound, lasting};
}

pub mod shell {
    mod coordinator;
    mod ports;

    pub use coordinator::{Coordinator, Handle, Settings, start};
    pub use ports::{Closed, Hands, Job, Mind, Thoughts, TurnFailed};
}
