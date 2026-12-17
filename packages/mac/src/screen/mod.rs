pub(crate) mod picture;
mod worker;

use std::time::Instant;

use dove_agent::ports::{Capture, Picture, PictureFormat, ScreenError, Shot, ShotWindow};
use dove_contract::app::Permission;
use dove_contract::value::{App, Rect};
use screencapturekit::error::{SCError, SCStreamErrorCode};
use screencapturekit::screenshot_manager::{CGImageExt, SCScreenshotManager};
use screencapturekit::shareable_content::{SCShareableContent, SCWindow};
use screencapturekit::stream::configuration::SCStreamConfiguration;
use screencapturekit::stream::content_filter::SCContentFilter;

use crate::apps::pid_of;
use crate::apps::rules::is_excluded;
use crate::elements::rules::Frame;
use crate::screen::picture::{Listed, fit, front, jpeg};
use crate::screen::worker::within;

/// One picture of one window through the system's screen capture: only that window, so nothing
/// over it, ours included, is in it. Pictures stay in memory.
#[derive(Debug, Default)]
pub struct MacScreen;

impl Capture for MacScreen {
    fn window(
        &self,
        app: &App,
        number: u32,
        largest_px: u32,
        by: Instant,
    ) -> Result<Shot, ScreenError> {
        if is_excluded(app.id.as_str()) {
            return Err(ScreenError::Refused);
        }
        allowed()?;
        let pid = pid_of(app).ok_or(ScreenError::Gone)?;
        if u32::try_from(pid) == Ok(std::process::id()) {
            return Err(ScreenError::Refused);
        }
        within(by, move || take(pid, number, largest_px))
    }

    fn frame(&self, window: ShotWindow, by: Instant) -> Result<Rect, ScreenError> {
        allowed()?;
        let id = u32::try_from(window.get()).map_err(|_| ScreenError::Gone)?;
        within(by, move || {
            content()?
                .windows()
                .iter()
                .filter_map(listed)
                .find(|seen| seen.id == id)
                .map(|seen| seen.frame)
                .ok_or(ScreenError::Gone)
        })
    }
}

/// Every window the system lists, front first, each with its title; given up at `by`.
pub(crate) fn listed_windows(by: Instant) -> Result<Vec<(Listed, Option<String>)>, ScreenError> {
    allowed()?;
    within(by, || {
        Ok(content()?
            .windows()
            .iter()
            .filter_map(|window| Some((listed(window)?, window.title())))
            .collect())
    })
}

fn allowed() -> Result<(), ScreenError> {
    if may_record() {
        Ok(())
    } else {
        Err(ScreenError::NotAllowed(Permission::ScreenRecording))
    }
}

/// Checked before any capture call, because asking the system for its windows while the permission
/// is undecided makes it prompt the person.
pub(crate) fn may_record() -> bool {
    objc2_core_graphics::CGPreflightScreenCaptureAccess()
}

fn take(pid: i32, number: u32, largest_px: u32) -> Result<Shot, ScreenError> {
    let content = content()?;
    let windows = content.windows();
    let chosen = front(windows.iter().filter_map(listed), pid).ok_or(ScreenError::Gone)?;
    let window = windows
        .iter()
        .find(|window| window.window_id() == chosen.id)
        .ok_or(ScreenError::Gone)?;
    let (width, height) = fit(chosen.frame.width_pt, chosen.frame.height_pt, largest_px)
        .ok_or(ScreenError::Failed)?;
    let filter = SCContentFilter::create()
        .with_window(window)
        .build()
        .map_err(|error| failed(&error))?;
    // Without the shadow the picture is exactly the frame, so a place in it maps to the screen.
    let configuration = SCStreamConfiguration::new()
        .with_width(width)
        .with_height(height)
        .with_shows_cursor(false)
        .with_ignores_shadows_single_window(true)
        .map_err(|error| failed(&error))?;
    let image = SCScreenshotManager::capture_image(&filter, &configuration)
        .map_err(|error| failed(&error))?;
    let width_px = u32::try_from(image.width()).map_err(|_| ScreenError::Failed)?;
    let height_px = u32::try_from(image.height()).map_err(|_| ScreenError::Failed)?;
    let bytes = jpeg(
        &image.rgba_data().map_err(|error| failed(&error))?,
        width_px,
        height_px,
    )
    .ok_or(ScreenError::Failed)?;
    Ok(Shot {
        picture: Picture {
            number,
            format: PictureFormat::Jpeg,
            bytes,
        },
        width_px,
        height_px,
        window: ShotWindow::new(u64::from(chosen.id)),
        frame: chosen.frame,
    })
}

fn content() -> Result<SCShareableContent, ScreenError> {
    SCShareableContent::create()
        .with_on_screen_windows_only(true)
        .with_exclude_desktop_windows(true)
        .get()
        .map_err(|error| failed(&error))
}

fn listed(window: &SCWindow) -> Option<Listed> {
    let frame = window.frame();
    Some(Listed {
        id: window.window_id(),
        pid: window.owning_application()?.process_id(),
        layer: window.window_layer(),
        on_screen: window.is_on_screen(),
        frame: Frame {
            x: frame.origin.x,
            y: frame.origin.y,
            width: frame.size.width,
            height: frame.size.height,
        }
        .rect()?,
    })
}

fn failed(error: &SCError) -> ScreenError {
    if declined(error) {
        ScreenError::NotAllowed(Permission::ScreenRecording)
    } else {
        ScreenError::Failed
    }
}

/// The permission can be taken back after the check; then the capture itself is refused.
pub(crate) fn declined(error: &SCError) -> bool {
    error.stream_error_code() == Some(SCStreamErrorCode::UserDeclined)
}
