//! The desktop shell drawn natively: an island to type into, a drawing overlay on each display,
//! a tray icon and a hotkey. It never becomes the active app.

mod island;
mod overlay;
mod shell;

use std::time::Instant;

use anyhow::Context as _;
use gpui::{App, QuitMode, WindowingRequest};

fn main() -> anyhow::Result<()> {
    let launched = Instant::now();
    dove_native::prepare_text_input().context("preparing text input")?;
    // On macOS, "headless" only selects the accessory policy before launch: no Dock icon and no
    // menu bar, while windows still draw.
    gpui_platform::application()
        .with_windowing(WindowingRequest::Headless)
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            if let Err(error) = shell::start(launched, cx) {
                eprintln!("dove could not start: {error:#}");
                cx.quit();
            }
        });
    Ok(())
}
