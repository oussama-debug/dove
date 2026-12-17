use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::Instant;

use dove_contract::live::DisplayId;
use dove_contract::value::Rect;
use dove_eyes::frames::{CameraFailed, FrameSink};
use screencapturekit::cm::{CMSampleBuffer, CMSampleBufferSCExt, SCFrameStatus};
use screencapturekit::error::SCError;
use screencapturekit::shareable_content::{SCDisplay, SCRunningApplication};
use screencapturekit::stream::ErrorHandler;
use screencapturekit::stream::configuration::SCStreamConfiguration;
use screencapturekit::stream::content_filter::SCContentFilter;
use screencapturekit::stream::output_type::SCStreamOutputType;
use screencapturekit::stream::sc_stream::SCStream;

use crate::elements::rules::Frame as Points;
use crate::frames::develop::{Change, Sample, Work, develop, small};
use crate::frames::handoff::Slot;
use crate::frames::{Wake, refused};
use crate::screen::picture::fit;

/// Enough to read small type on a large display; more mostly adds bytes to every frame.
const LONGEST_PX: u32 = 1440;
const FPS: u32 = 2;
const QUEUE_DEPTH: u32 = 3;

/// A display as filmed: when its place or size changes, it is filmed again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Shown {
    pub(crate) id: DisplayId,
    pub(crate) area: Rect,
}

pub(crate) fn shown(display: &SCDisplay) -> Option<Shown> {
    let frame = display.frame();
    let area = Points {
        x: frame.origin.x,
        y: frame.origin.y,
        width: frame.size.width,
        height: frame.size.height,
    }
    .rect()?;
    Some(Shown {
        id: DisplayId::new(display.display_id()),
        area,
    })
}

/// One display being filmed, with the thread that turns its pictures into frames. Dropping it stops
/// both.
pub(crate) struct Filming {
    pub(crate) shown: Shown,
    display: SCDisplay,
    excluded: Arc<OnceLock<Instant>>,
    stopped: Arc<AtomicBool>,
    stream: SCStream,
    slot: Arc<Slot<Sample>>,
    worker: Option<JoinHandle<()>>,
}

impl Filming {
    pub(crate) fn start(
        display: SCDisplay,
        shown: Shown,
        ours: Option<&SCRunningApplication>,
        sink: &FrameSink,
        wake: &Sender<Wake>,
    ) -> Result<Self, CameraFailed> {
        let (width, height) = fit(shown.area.width_pt, shown.area.height_pt, LONGEST_PX)
            .ok_or(CameraFailed::NoDisplay)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let delegate = told_on_stop(Arc::clone(&stopped), wake.clone());
        let excluded = Arc::new(OnceLock::new());
        if ours.is_some() {
            excluded.get_or_init(Instant::now);
        }
        let mut stream = SCStream::new_with_delegate(
            &filter(&display, ours)?,
            &configuration(width, height),
            delegate,
        )
        .map_err(|error| refused(&error))?;
        let slot = Arc::new(Slot::default());
        let handed = Arc::clone(&slot);
        stream
            .add_output_handler(
                move |sample: CMSampleBuffer, kind: SCStreamOutputType| {
                    hand(&handed, sample, kind, (width, height));
                },
                SCStreamOutputType::Screen,
            )
            .map_err(|error| refused(&error))?;
        let worker = develop(Work {
            slot: Arc::clone(&slot),
            shown,
            sink: sink.clone(),
            excluded: Arc::clone(&excluded),
            wake: wake.clone(),
        })
        .map_err(|_| CameraFailed::NoDisplay)?;
        let filming = Self {
            shown,
            display,
            excluded,
            stopped,
            stream,
            slot,
            worker: Some(worker),
        };
        filming
            .stream
            .start_capture()
            .map_err(|error| refused(&error))?;
        Ok(filming)
    }

    /// False once the system stopped the stream.
    pub(crate) fn filming(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }

    /// Leaves our app out from now on, for an app that had no window when filming started.
    pub(crate) fn exclude(&self, ours: &SCRunningApplication) {
        if self.excluded.get().is_some() {
            return;
        }
        if let Ok(filter) = filter(&self.display, Some(ours))
            && self.stream.update_content_filter(&filter).is_ok()
        {
            self.excluded.get_or_init(Instant::now);
        }
    }
}

impl Drop for Filming {
    fn drop(&mut self) {
        // A stream that never started or already stopped has nothing left to stop.
        match self.stream.stop_capture() {
            Ok(()) | Err(_) => {}
        }
        self.slot.close();
        if let Some(worker) = self.worker.take() {
            // A worker that panicked has nothing left to hand over.
            match worker.join() {
                Ok(()) | Err(_) => {}
            }
        }
    }
}

impl std::fmt::Debug for Filming {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Filming")
            .field("shown", &self.shown)
            .field("excluded", &self.excluded.get().is_some())
            .finish_non_exhaustive()
    }
}

fn configuration(width: u32, height: u32) -> SCStreamConfiguration {
    SCStreamConfiguration::new()
        .with_width(width)
        .with_height(height)
        .with_fps(FPS)
        .with_queue_depth(QUEUE_DEPTH)
        .with_shows_cursor(false)
        .with_captures_audio(false)
}

/// Excludes by app rather than by window, so windows our app opens later stay out too.
fn filter(
    display: &SCDisplay,
    ours: Option<&SCRunningApplication>,
) -> Result<SCContentFilter, CameraFailed> {
    SCContentFilter::create()
        .with_display(display)
        .with_excluding_applications(ours.as_slice(), &[])
        .build()
        .map_err(|error| refused(&error))
}

fn told_on_stop(
    stopped: Arc<AtomicBool>,
    wake: Sender<Wake>,
) -> ErrorHandler<impl Fn(SCError) + Send + Sync + 'static> {
    ErrorHandler::new(move |_: SCError| {
        stopped.store(true, Ordering::Release);
        // The keeper is gone only while filming ends.
        match wake.send(Wake::Relist) {
            Ok(()) | Err(_) => {}
        }
    })
}

/// Runs on the system's capture queue, so it only keeps the picture for the worker and returns.
fn hand(
    slot: &Slot<Sample>,
    sample: CMSampleBuffer,
    kind: SCStreamOutputType,
    (width_px, height_px): (u32, u32),
) {
    if kind == SCStreamOutputType::Screen && sample.frame_status() == Some(SCFrameStatus::Complete)
    {
        let small = small(sample.dirty_rects().as_deref(), width_px, height_px);
        slot.put(Sample {
            sample,
            change: Change {
                taken: Instant::now(),
                small,
            },
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::frames::stream::LONGEST_PX;
    use crate::screen::picture::fit;

    #[test]
    fn a_display_is_filmed_with_its_shape_and_a_capped_long_side() {
        assert_eq!(fit(1512, 982, LONGEST_PX), Some((1440, 935)));
        assert_eq!(fit(1080, 1920, LONGEST_PX), Some((810, 1440)));
        assert_eq!(fit(1280, 800, LONGEST_PX), Some((1280, 800)));
    }
}
