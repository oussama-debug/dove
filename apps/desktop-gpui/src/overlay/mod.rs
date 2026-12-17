//! A transparent, click-through layer over each display, drawing a moving test pattern at the
//! display's refresh rate and reporting how evenly its frames came.

mod displays;
mod pace;

use std::time::{Duration, Instant};

use anyhow::Context as _;
use dove_native::{Panel, Role};
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    AnyWindowHandle, App, AppContext as _, AsyncApp, Context, DisplayEvent, DisplayId,
    WindowBackgroundAppearance, WindowBounds, WindowKind, WindowOptions, div, prelude::*, px, rgba,
};

use crate::overlay::pace::{Report, sweep};

/// Points per second the bar travels.
const SPEED: f32 = 900.;
const BAR: f32 = 24.;
const REPORT_EVERY: Duration = Duration::from_secs(10);
const SIXTY_HZ: Duration = Duration::from_micros(16_667);

struct Overlay {
    display: u64,
    started: Instant,
    launched: Option<Instant>,
    last: Option<Instant>,
    intervals: Vec<Duration>,
    reported: Instant,
}

impl Overlay {
    fn measure(&mut self, now: Instant, window: &mut gpui::Window, cx: &App) {
        if let Some(launched) = self.launched.take() {
            let display = self.display;
            window.on_next_frame(move |_, _| {
                eprintln!(
                    "overlay on display {display}: first frame {:.1} ms after launch",
                    launched.elapsed().as_secs_f64() * 1e3
                );
            });
        }
        if let Some(last) = self.last.replace(now) {
            self.intervals.push(now - last);
        }
        if now - self.reported < REPORT_EVERY {
            return;
        }
        let refresh = window.refresh_interval(cx).unwrap_or(SIXTY_HZ);
        if let Some(report) = Report::of(&mut self.intervals, refresh) {
            eprintln!(
                "overlay on display {}: {} frames, median {:.2} ms, p99 {:.2} ms, {:.2}% late, refresh {:.2} ms",
                self.display,
                report.frames,
                report.median.as_secs_f64() * 1e3,
                report.p99.as_secs_f64() * 1e3,
                report.late_share() * 100.,
                refresh.as_secs_f64() * 1e3,
            );
        }
        self.intervals.clear();
        self.reported = now;
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        self.measure(now, window, cx);
        window.request_animation_frame();
        let width = f32::from(window.viewport_size().width) - BAR;
        let left = sweep(now - self.started, width, SPEED);
        div().size_full().child(
            div()
                .absolute()
                .top_0()
                .left(px(left))
                .w(px(BAR))
                .h_full()
                .bg(rgba(0x5b8cff40)),
        )
    }
}

/// Keeps one overlay on each display for as long as the app runs.
pub fn follow(launched: Instant, cx: &mut App) {
    let (changes, mut heard) = mpsc::unbounded();
    cx.observe_displays(move |event, _| {
        let changed = if let DisplayEvent::Changed { id, .. } = event {
            Some(u64::from(id))
        } else {
            None
        };
        // The receiver lives as long as the app, so a failed send only happens while quitting.
        changes.unbounded_send(changed).ok();
    })
    .detach();
    cx.spawn(async move |cx| {
        let mut open = Vec::new();
        let mut launched = Some(launched);
        sync(&mut open, None, &mut launched, cx).await;
        while let Some(changed) = heard.next().await {
            sync(&mut open, changed, &mut launched, cx).await;
        }
    })
    .detach();
}

async fn sync(
    open: &mut Vec<(u64, AnyWindowHandle)>,
    changed: Option<u64>,
    launched: &mut Option<Instant>,
    cx: &mut AsyncApp,
) {
    let present: Vec<u64> = cx.update(|cx| {
        cx.displays()
            .iter()
            .map(|display| u64::from(display.id()))
            .collect()
    });
    let ids: Vec<u64> = open.iter().map(|(id, _)| *id).collect();
    let plan = displays::plan(&ids, &present, changed);
    for id in plan.close {
        for (_, window) in open.extract_if(.., |(open_id, _)| *open_id == id) {
            // An error means the window is already closed, which is the aim.
            cx.update(|cx| window.update(cx, |_, window, _| window.remove_window()))
                .ok();
        }
    }
    for id in plan.open {
        match open_one(id, launched.take(), cx).await {
            Ok(window) => open.push((id, window)),
            Err(error) => eprintln!("no overlay on display {id}: {error:#}"),
        }
    }
}

async fn open_one(
    id: u64,
    launched: Option<Instant>,
    cx: &mut AsyncApp,
) -> anyhow::Result<AnyWindowHandle> {
    let display = cx
        .update(|cx| cx.find_display(DisplayId::new(id)))
        .context("the display is gone")?;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(display.bounds())),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        display_id: Some(display.id()),
        window_background: WindowBackgroundAppearance::Transparent,
        inactive_frame_interval: None,
        ..WindowOptions::default()
    };
    let started = Instant::now();
    let window = cx
        .update(|cx| {
            cx.open_window(options, move |_, cx| {
                cx.new(|_| Overlay {
                    display: id,
                    started,
                    launched,
                    last: None,
                    intervals: Vec::new(),
                    reported: started,
                })
            })
        })
        .await?;
    cx.update(|cx| {
        window.update(cx, |_, window, _| {
            let panel = Panel::of(window)?;
            panel.apply(Role::Overlay.style());
            panel.show(false);
            anyhow::Ok(())
        })
    })??;
    Ok(window.into())
}
