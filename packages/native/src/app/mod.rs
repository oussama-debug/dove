mod ime;

use objc2::MainThreadMarker;

use crate::NativeError;

pub use ime::prepare_text_input;

pub(crate) fn main_thread() -> Result<MainThreadMarker, NativeError> {
    MainThreadMarker::new().ok_or(NativeError::NotMainThread)
}
