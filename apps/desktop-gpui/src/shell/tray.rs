//! The icon by the clock: a plain ring drawn as a template image, with Open, each permission the
//! engine needs, and Quit.

use std::sync::Arc;

use anyhow::Context as _;
use dove_desktop_gpui::permission::{self, Asked, Asker};
use futures::channel::mpsc::UnboundedSender;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::shell::{Command, send};

/// 18 points at twice the pixel density, the menu bar's icon height.
const SIDE: u32 = 36;
/// The ring's outer and inner radius, in pixels.
const OUTER: i64 = 14;
const INNER: i64 = 10;

pub fn build(commands: UnboundedSender<Command>, asker: Arc<Asker>) -> anyhow::Result<TrayIcon> {
    let open = MenuItem::new("Open", true, None);
    let quit = MenuItem::new("Quit", true, None);
    let allow = permission::SHOWN.map(|shown| {
        let item = MenuItem::new(format!("Allow {}", permission::name(shown)), true, None);
        (shown, item)
    });
    let menu =
        Menu::with_items(&[&open, &PredefinedMenuItem::separator()]).context("the tray menu")?;
    for (_, item) in &allow {
        menu.append(item).context("the tray menu")?;
    }
    menu.append_items(&[&PredefinedMenuItem::separator(), &quit])
        .context("the tray menu")?;
    let (open_id, quit_id) = (MenuId::clone(open.id()), MenuId::clone(quit.id()));
    let allow_ids = allow.map(|(shown, item)| (shown, MenuId::clone(item.id())));
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if event.id == open_id {
            send(&commands, Command::Show);
        } else if event.id == quit_id {
            send(&commands, Command::Quit);
        } else if let Some((shown, _)) = allow_ids.iter().find(|(_, id)| *id == event.id) {
            asker.ask(*shown, Asked::ByPerson);
        }
    })));
    let icon = Icon::from_rgba(ring(), SIDE, SIDE).context("the tray image")?;
    TrayIconBuilder::new()
        .with_icon_templated(icon)
        .with_menu(Box::new(menu))
        .with_tooltip("dove")
        .build()
        .context("the tray icon")
}

/// Black where the ring is and clear elsewhere; the menu bar recolours a template image itself.
fn ring() -> Vec<u8> {
    let side = i64::from(SIDE);
    (0..side)
        .flat_map(|y| (0..side).map(move |x| (x, y)))
        .flat_map(|(x, y)| {
            let (dx, dy) = (2 * x + 1 - side, 2 * y + 1 - side);
            let distance = dx * dx + dy * dy;
            let inside = (4 * INNER * INNER..=4 * OUTER * OUTER).contains(&distance);
            [0, 0, 0, if inside { 255 } else { 0 }]
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::shell::tray::{SIDE, ring};

    fn alpha(image: &[u8], x: u32, y: u32) -> Option<u8> {
        let at = usize::try_from((y * SIDE + x) * 4 + 3).ok()?;
        image.get(at).copied()
    }

    #[test]
    fn the_ring_is_opaque_on_its_band_and_clear_in_the_middle_and_corners() {
        let image = ring();
        assert_eq!(Some(image.len()), usize::try_from(SIDE * SIDE * 4).ok());
        assert_eq!(alpha(&image, 18, 18), Some(0));
        assert_eq!(alpha(&image, 0, 0), Some(0));
        assert_eq!(alpha(&image, 18, 5), Some(255));
        assert_eq!(alpha(&image, 30, 18), Some(255));
    }

    #[test]
    fn the_ring_is_only_black_so_the_menu_bar_can_tint_it() {
        let image = ring();
        let (pixels, rest) = image.as_chunks::<4>();
        assert!(rest.is_empty());
        assert!(
            pixels
                .iter()
                .all(|[red, green, blue, _]| [red, green, blue] == [&0, &0, &0])
        );
    }
}
