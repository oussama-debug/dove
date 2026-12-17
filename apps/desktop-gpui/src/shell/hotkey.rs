//! Option-Space shows the island from any app, with no Accessibility permission.

use std::time::Instant;

use anyhow::Context as _;
use futures::channel::mpsc::UnboundedSender;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

use crate::shell::{Command, send};

/// Keeps the hotkey registered while it lives.
pub fn register(commands: UnboundedSender<Command>) -> anyhow::Result<GlobalHotKeyManager> {
    let hotkey = HotKey::new(Some(Modifiers::ALT), Code::Space);
    let manager = GlobalHotKeyManager::new().context("the hotkey manager")?;
    manager
        .register(hotkey)
        .context("Option-Space is taken by another app")?;
    let id = hotkey.id();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        let pressed = Instant::now();
        if shows(event, id) {
            send(&commands, Command::Show { pressed });
        }
    }));
    Ok(manager)
}

fn shows(event: GlobalHotKeyEvent, id: u32) -> bool {
    event.id == id && event.state == HotKeyState::Pressed
}

#[cfg(test)]
mod tests {
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, HotKeyState};

    use crate::shell::hotkey::shows;

    #[test]
    fn only_a_press_of_our_hotkey_shows_the_island() {
        let ours = HotKey::new(Some(Modifiers::ALT), Code::Space).id();
        let other = HotKey::new(Some(Modifiers::ALT), Code::KeyK).id();
        let event = |id, state| GlobalHotKeyEvent { id, state };
        assert!(shows(event(ours, HotKeyState::Pressed), ours));
        assert!(!shows(event(ours, HotKeyState::Released), ours));
        assert!(!shows(event(other, HotKeyState::Pressed), ours));
    }
}
