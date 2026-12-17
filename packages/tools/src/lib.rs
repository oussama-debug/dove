//! The tools a planner may call, each turned into one native action against the screen it saw.
//!
//! `registry` names and describes them; `act` holds one file per tool; `hands` runs a call through
//! its tool and a system executor; `reflex` turns a few stable spoken phrases into a call with no
//! model.

pub mod registry {
    mod list;
    mod tool;

    pub use list::Tools;
    pub use tool::{Tool, Unplanned};
    pub(crate) use tool::{element, parse};
}

pub mod act {
    mod arrange;
    mod key;
    mod open;
    mod press;
    mod scroll;
    mod write;

    pub use arrange::Arrange;
    pub use key::KeyPress;
    pub use open::Open;
    pub use press::Press;
    pub use scroll::Scroll;
    pub use write::Write;
}

pub mod hands {
    mod executor;
    mod planned;

    pub use executor::Executor;
    pub use planned::PlannedHands;
}

pub mod reflex {
    mod grammar;
    mod phrases;

    pub use grammar::Grammar;
}
