pub mod convert;
#[cfg(target_os = "macos")]
mod device;

#[cfg(target_os = "macos")]
pub use device::{MacCapture, MacMicrophone, trouble};
