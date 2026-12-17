//! The window-server calls the desktop shell needs and its UI framework does not offer.
//! This is the only crate where `unsafe` is allowed; every block says why it is sound.

use std::ffi::CStr;

mod app;
mod window;

pub use app::prepare_text_input;
pub use window::Panel;
pub use window::style::{Role, Style};

#[derive(Debug, thiserror::Error)]
pub enum NativeError {
    #[error("window-server calls must run on the main thread")]
    NotMainThread,
    #[error("the application class {0:?} is not registered")]
    ClassMissing(&'static CStr),
    #[error("the class {0:?} does not inherit from the system application class")]
    NotAnApplication(&'static CStr),
    #[error("the shared application could not be created")]
    NoApplication,
    #[error("the window has no handle")]
    Handle(#[source] raw_window_handle::HandleError),
    #[error("the window is not a desktop window")]
    NotDesktop,
    #[error("no open window holds the view")]
    WindowMissing,
}
