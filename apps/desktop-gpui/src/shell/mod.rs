//! The always-there parts: the tray icon and the hotkey, and the loop that acts on them.

mod hotkey;
mod tray;

use std::sync::Arc;

use dove_desktop_gpui::compose::{self, OnMain};
use futures::StreamExt as _;
use futures::channel::mpsc::{self, UnboundedSender};
use gpui::App;

use crate::island::{self, Island};
use crate::overlay;

#[derive(Debug)]
pub enum Command {
    Show,
    Quit,
}

fn send(commands: &UnboundedSender<Command>, command: Command) {
    // The receiver lives as long as the app, so a failed send only happens while quitting.
    commands.unbounded_send(command).ok();
}

pub fn start(cx: &mut App) -> anyhow::Result<()> {
    island::bind_keys(cx);
    overlay::follow(cx);
    let started = compose::start(on_main(cx));
    let (commands, mut heard) = mpsc::unbounded();
    let tray = tray::build(UnboundedSender::clone(&commands), started.asker)?;
    let hotkeys = hotkey::register(commands)?;
    cx.spawn(async move |cx| {
        let _kept_alive = (tray, hotkeys, started.seam);
        let island = match Island::open(cx).await {
            Ok(island) => island,
            Err(error) => {
                eprintln!("the island did not open: {error:#}");
                cx.update(|cx| cx.quit());
                return;
            }
        };
        while let Some(command) = heard.next().await {
            match command {
                Command::Show => {
                    let shown = cx.update(|cx| {
                        island.update(cx, |island, window, cx| island.show(window, cx))
                    });
                    if let Err(error) = shown {
                        eprintln!("the island is gone: {error:#}");
                    }
                }
                Command::Quit => cx.update(|cx| cx.quit()),
            }
        }
    })
    .detach();
    Ok(())
}

/// Runs the engine's main-thread jobs, such as keyboard and window calls, on the app's own loop.
fn on_main(cx: &mut App) -> OnMain {
    let (jobs, mut queued) = mpsc::unbounded::<Box<dyn FnOnce() + Send>>();
    cx.spawn(async move |_| {
        while let Some(job) = queued.next().await {
            job();
        }
    })
    .detach();
    // The loop lives as long as the app, so a job is only refused while quitting.
    Arc::new(move |job| {
        jobs.unbounded_send(job).ok();
    })
}
