mod develop;
mod encode;
mod handoff;
mod stream;

use std::panic::resume_unwind;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use dove_eyes::desktop::Running;
use dove_eyes::frames::{Camera, CameraFailed, FrameSink};
use screencapturekit::error::SCError;
use screencapturekit::shareable_content::{SCDisplay, SCRunningApplication, SCShareableContent};

use crate::frames::stream::{Filming, Shown, shown};
use crate::screen::{declined, may_record};

/// Displays come and go rarely; a stream that stops early asks for a look at once.
const RELIST: Duration = Duration::from_secs(5);

/// Films every display through the system's screen capture, leaving our own app out.
#[derive(Debug, Default)]
pub struct MacCamera;

impl Camera for MacCamera {
    fn film(&self, sink: FrameSink) -> Result<Running, CameraFailed> {
        if !may_record() {
            return Err(CameraFailed::NotAllowed);
        }
        let content = everything().map_err(|error| refused(&error))?;
        let (wake, woken) = mpsc::channel();
        let streams = start_all(&content, &sink, &wake)?;
        let told = wake.clone();
        let keeper = thread::Builder::new()
            .name("dove-camera".to_owned())
            .spawn(move || keep(streams, &sink, &told, &woken))
            .map_err(|_| CameraFailed::NoDisplay)?;
        Ok(Running::new(move || {
            // The keeper only leaves on this.
            match wake.send(Wake::Stop) {
                Ok(()) | Err(_) => {}
            }
            joined(keeper);
        }))
    }
}

/// Waits for `thread` to end and carries its panic on, unless a panic already unwinds here, which
/// a second one would turn into an abort.
fn joined(thread: JoinHandle<()>) {
    if let Err(panic) = thread.join()
        && !thread::panicking()
    {
        resume_unwind(panic);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wake {
    Relist,
    Stop,
}

fn start_all(
    content: &SCShareableContent,
    sink: &FrameSink,
    wake: &Sender<Wake>,
) -> Result<Vec<Filming>, CameraFailed> {
    let ours = ours(content);
    let mut streams = Vec::new();
    for (shown, display) in listed(content) {
        match Filming::start(display, shown, ours.as_ref(), sink, wake) {
            Ok(filming) => streams.push(filming),
            Err(CameraFailed::NotAllowed) => return Err(CameraFailed::NotAllowed),
            Err(CameraFailed::NoDisplay) => {}
        }
    }
    if streams.is_empty() {
        Err(CameraFailed::NoDisplay)
    } else {
        Ok(streams)
    }
}

fn keep(mut streams: Vec<Filming>, sink: &FrameSink, wake: &Sender<Wake>, woken: &Receiver<Wake>) {
    loop {
        match woken.recv_timeout(RELIST) {
            Ok(Wake::Relist) | Err(RecvTimeoutError::Timeout) => relist(&mut streams, sink, wake),
            Ok(Wake::Stop) | Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Films the displays now connected: a display that left or moved, or a stream the system stopped,
/// is dropped, and each display not filmed is started.
fn relist(streams: &mut Vec<Filming>, sink: &FrameSink, wake: &Sender<Wake>) {
    if !may_record() {
        return;
    }
    let Ok(content) = everything() else {
        return;
    };
    let listed = listed(&content);
    let running: Vec<Shown> = streams
        .iter()
        .filter(|filming| filming.filming())
        .map(|filming| filming.shown)
        .collect();
    let connected: Vec<Shown> = listed.iter().map(|(shown, _)| *shown).collect();
    let plan = plan(&running, &connected);
    streams.retain(|filming| filming.filming() && !plan.stop.contains(&filming.shown));
    let ours = ours(&content);
    for (shown, display) in listed {
        if plan.start.contains(&shown)
            && let Ok(filming) = Filming::start(display, shown, ours.as_ref(), sink, wake)
        {
            streams.push(filming);
        }
    }
    if let Some(ours) = &ours {
        for filming in streams.iter() {
            filming.exclude(ours);
        }
    }
}

fn listed(content: &SCShareableContent) -> Vec<(Shown, SCDisplay)> {
    content
        .displays()
        .into_iter()
        .filter_map(|display| Some((shown(&display)?, display)))
        .collect()
}

/// Every display and app, with apps whose windows are all hidden: our app is listed from its first
/// window, before that window shows.
pub(crate) fn everything() -> Result<SCShareableContent, SCError> {
    SCShareableContent::create()
        .with_on_screen_windows_only(false)
        .with_exclude_desktop_windows(true)
        .get()
}

/// Our app is listed only while it has a window.
pub(crate) fn ours(content: &SCShareableContent) -> Option<SCRunningApplication> {
    let pid = i32::try_from(std::process::id()).ok()?;
    content
        .applications()
        .into_iter()
        .find(|app| app.process_id() == pid)
}

/// A permission taken back after the first check makes the system refuse with no reason given.
pub(crate) fn refused(error: &SCError) -> CameraFailed {
    if declined(error) || !may_record() {
        CameraFailed::NotAllowed
    } else {
        CameraFailed::NoDisplay
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Plan {
    stop: Vec<Shown>,
    start: Vec<Shown>,
}

fn plan(running: &[Shown], connected: &[Shown]) -> Plan {
    Plan {
        stop: running
            .iter()
            .filter(|shown| !connected.contains(shown))
            .copied()
            .collect(),
        start: connected
            .iter()
            .filter(|shown| !running.contains(shown))
            .copied()
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use dove_contract::live::DisplayId;
    use dove_contract::value::Rect;

    use crate::frames::stream::Shown;
    use crate::frames::{Plan, joined, plan};

    #[test]
    fn a_keeper_that_panicked_panics_whoever_stops_it() {
        let stops = |keeper| std::thread::spawn(move || joined(keeper)).join();
        assert!(stops(std::thread::spawn(|| panic!("the keeper failed"))).is_err());
        assert!(stops(std::thread::spawn(|| {})).is_ok());
    }

    fn display(id: u32, x_pt: i32) -> Shown {
        Shown {
            id: DisplayId::new(id),
            area: Rect {
                x_pt,
                y_pt: 0,
                width_pt: 1512,
                height_pt: 982,
            },
        }
    }

    #[test]
    fn the_same_displays_change_nothing() {
        let shown = [display(1, 0), display(2, 1512)];
        assert_eq!(plan(&shown, &shown), Plan::default());
    }

    #[test]
    fn a_new_display_is_started_and_a_gone_one_stopped() {
        let plan = plan(
            &[display(1, 0), display(2, 1512)],
            &[display(1, 0), display(3, -1512)],
        );
        assert_eq!(plan.stop, [display(2, 1512)]);
        assert_eq!(plan.start, [display(3, -1512)]);
    }

    #[test]
    fn a_display_that_moved_is_filmed_again() {
        let plan = plan(&[display(1, 0)], &[display(1, 200)]);
        assert_eq!(plan.stop, [display(1, 0)]);
        assert_eq!(plan.start, [display(1, 200)]);
    }

    #[test]
    fn a_stream_left_out_of_the_running_ones_is_started_again() {
        let plan = plan(&[], &[display(1, 0)]);
        assert_eq!(plan.start, [display(1, 0)]);
        assert!(plan.stop.is_empty());
    }
}
