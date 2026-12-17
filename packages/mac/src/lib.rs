//! The parts of dove that touch macOS, one folder per port.

mod apps;
mod desktop;
mod elements;
mod frames;
mod hands;
mod input;
mod microphone;
pub mod permission;
mod pointer;
mod screen;
mod speech;
mod takeover;

pub use apps::rules::{AppLists, SearchAddress};
pub use apps::{MacApps, keep_away};
pub use desktop::MacDesktop;
pub use elements::{MacElements, Timing};
pub use frames::MacCamera;
pub use hands::{MacHands, desktop_and_hands};
pub use input::{MacInput, OnMain, space_down};
pub use microphone::convert::{Converter, Pieces, Silence, Verdict};
#[cfg(target_os = "macos")]
pub use microphone::{MacCapture, MacMicrophone, trouble};
pub use pointer::MacPointer;
pub use screen::MacScreen;
pub use speech::MacSpeech;
pub use takeover::rules::Chord;
pub use takeover::{End, Held, MacTakeover, hold, talk};
