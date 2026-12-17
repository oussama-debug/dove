//! The always-there parts: the tray icon and the hotkey, and the loop that acts on them.

mod hotkey;
mod tray;

use std::time::Instant;

use futures::StreamExt as _;
use futures::channel::mpsc::{self, UnboundedSender};
use gpui::App;

use crate::island::{self, Island};
use crate::overlay;

#[derive(Debug)]
pub enum Command {
    /// Show the island; `pressed` is when the key or menu item was pressed.
    Show {
        pressed: Instant,
    },
    Quit,
}

fn send(commands: &UnboundedSender<Command>, command: Command) {
    // The receiver lives as long as the app, so a failed send only happens while quitting.
    commands.unbounded_send(command).ok();
}

pub fn start(launched: Instant, cx: &mut App) -> anyhow::Result<()> {
    island::bind_keys(cx);
    overlay::follow(launched, cx);
    let (commands, mut heard) = mpsc::unbounded();
    let tray = tray::build(UnboundedSender::clone(&commands))?;
    let hotkeys = hotkey::register(commands)?;
    cx.spawn(async move |cx| {
        let _kept_alive = (tray, hotkeys);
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
                Command::Show { pressed } => {
                    let shown = cx.update(|cx| {
                        island.update(cx, |island, window, cx| island.show(pressed, window, cx))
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
