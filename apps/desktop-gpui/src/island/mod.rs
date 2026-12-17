//! The island: a small panel over every app and space, shown by the hotkey, that takes typing
//! without making dove the active app.

mod draft;
mod field;

use std::time::Instant;

use anyhow::Context as _;
use dove_native::{Panel, Role};
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, Focusable as _, KeyBinding, Pixels,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, actions,
    div, point, prelude::*, px, rgba, size,
};

use crate::island::field::Field;

actions!(island, [Hide, Send]);

const WIDTH: f32 = 560.;
const HEIGHT: f32 = 56.;
/// From the top of the display to the island, and the least space kept at each side.
const MARGIN: f32 = 96.;

pub struct Island {
    field: Entity<Field>,
    panel: Option<Panel>,
}

impl Island {
    /// Opens the island hidden on the main display; [`Self::show`] brings it up.
    pub async fn open(cx: &mut gpui::AsyncApp) -> anyhow::Result<WindowHandle<Self>> {
        let display = cx
            .update(|cx| cx.primary_display())
            .context("no display to show the island on")?;
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(place(display.bounds()))),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            display_id: Some(display.id()),
            window_background: WindowBackgroundAppearance::Transparent,
            ..WindowOptions::default()
        };
        let island = cx
            .update(|cx| {
                cx.open_window(options, |_, cx| {
                    cx.new(|cx| Self {
                        field: cx.new(|cx| Field::new("Ask anything", cx)),
                        panel: None,
                    })
                })
            })
            .await?;
        cx.update(|cx| {
            island.update(cx, |island, window, _| {
                let panel = Panel::of(window)?;
                panel.apply(Role::Island.style());
                panel.hide();
                island.panel = Some(panel);
                anyhow::Ok(())
            })
        })??;
        Ok(island)
    }

    /// Brings the island up with the keyboard in its field, and reports how long after the
    /// key press its first frame was drawn.
    pub fn show(&mut self, pressed: Instant, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let Some(panel) = self.panel.as_ref() else {
            return;
        };
        panel.show(true);
        window.focus(&self.field.focus_handle(cx), cx);
        window.on_next_frame(move |_, _| {
            eprintln!(
                "island drawn {:.2} ms after the key press",
                pressed.elapsed().as_secs_f64() * 1e3
            );
        });
        cx.notify();
    }

    fn hide(&mut self, _: &Hide, _: &mut gpui::Window, _: &mut Context<Self>) {
        if let Some(panel) = self.panel.as_ref() {
            panel.hide();
        }
    }

    fn send(&mut self, _: &Send, window: &mut gpui::Window, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.clear(window, cx));
    }
}

impl Render for Island {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .key_context("Island")
            .on_action(cx.listener(Self::hide))
            .on_action(cx.listener(Self::send))
            .size_full()
            .flex()
            .items_center()
            .px(px(20.))
            .rounded(px(16.))
            .bg(rgba(0x1c1d22f2))
            .text_color(rgba(0xf4f5f7ff))
            .child(Entity::clone(&self.field))
    }
}

pub fn bind_keys(cx: &mut App) {
    let field = Some(field::CONTEXT);
    cx.bind_keys([
        KeyBinding::new("backspace", field::Backspace, field),
        KeyBinding::new("delete", field::Delete, field),
        KeyBinding::new("left", field::Left, field),
        KeyBinding::new("right", field::Right, field),
        KeyBinding::new("shift-left", field::SelectLeft, field),
        KeyBinding::new("shift-right", field::SelectRight, field),
        KeyBinding::new("cmd-a", field::SelectAll, field),
        KeyBinding::new("home", field::Home, field),
        KeyBinding::new("end", field::End, field),
        KeyBinding::new("cmd-v", field::Paste, field),
        KeyBinding::new("cmd-c", field::Copy, field),
        KeyBinding::new("cmd-x", field::Cut, field),
        KeyBinding::new("escape", Hide, Some("Island")),
        KeyBinding::new("enter", Send, Some("Island")),
    ]);
}

/// Centred near the top of the display, narrowed to fit a small one.
fn place(display: Bounds<Pixels>) -> Bounds<Pixels> {
    let room = (f32::from(display.size.width) - 2. * MARGIN).max(0.);
    let width = WIDTH.min(room);
    let left = f32::from(display.origin.x) + (f32::from(display.size.width) - width) / 2.;
    let top = f32::from(display.origin.y) + MARGIN;
    Bounds::new(point(px(left), px(top)), size(px(width), px(HEIGHT)))
}

#[cfg(test)]
mod tests {
    use gpui::{Bounds, point, px, size};

    use crate::island::{HEIGHT, MARGIN, WIDTH, place};

    #[test]
    fn the_island_is_centred_near_the_top_of_its_display() {
        let display = Bounds::new(point(px(-1512.), px(0.)), size(px(1512.), px(982.)));
        let island = place(display);
        assert_eq!(f32::from(island.size.width), WIDTH);
        assert_eq!(f32::from(island.size.height), HEIGHT);
        assert_eq!(f32::from(island.origin.x), -1512. + (1512. - WIDTH) / 2.);
        assert_eq!(f32::from(island.origin.y), MARGIN);
    }

    #[test]
    fn a_narrow_display_keeps_a_margin_on_each_side() {
        let display = Bounds::new(point(px(0.), px(40.)), size(px(600.), px(800.)));
        let island = place(display);
        assert_eq!(f32::from(island.size.width), 600. - 2. * MARGIN);
        assert_eq!(f32::from(island.origin.x), MARGIN);
        assert_eq!(f32::from(island.origin.y), 40. + MARGIN);
    }
}
