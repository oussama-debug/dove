//! The bar and overlay panels. The only file with the panel macro, so its generated `unsafe` stays here.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use objc2_app_kit::{NSEvent, NSScreen};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize};
use serde::{Deserialize, Serialize};
use tauri::{
    AppHandle, Emitter as _, LogicalPosition, LogicalSize, Manager as _, Position, Size, WebviewUrl,
};
use tauri_nspanel::{CollectionBehavior, ManagerExt as _, PanelBuilder, PanelLevel, StyleMask};

use crate::place::{
    BAR_HEIGHT, BAR_WIDTH, Display, Island, Keys, Point, Rect, Shape, hit, in_points, keys,
    overlay_over, place,
};

/// The macro brings its own imports, so it gets a module of its own.
mod kinds {
    use tauri_nspanel::tauri_panel;

    tauri_panel! {
        panel!(BarPanel {
            config: {
                can_become_key_window: true,
                can_become_main_window: false,
                becomes_key_only_if_needed: true,
                is_floating_panel: true
            }
        })
        panel!(OverlayPanel {
            config: {
                can_become_key_window: false,
                can_become_main_window: false,
                is_floating_panel: true
            }
        })
    }
}
use kinds::{BarPanel, OverlayPanel};

/// One level above the menu bar (24) and the status items (25), as the window test measured.
const BAR_LEVEL: i32 = 26;
const POINTER_EVERY: Duration = Duration::from_millis(16);

/// What the shell knows about the bar. Touched on the main thread only, behind a lock for Tauri's state.
#[derive(Debug, Default)]
pub struct Bar {
    frame: Option<Rect>,
    display: Option<Rect>,
    island: Option<Island>,
    /// The display a run is on; set while the page says a run is on.
    held: Option<Rect>,
    sent: Option<Placed>,
    takes_mouse: bool,
    /// The page's field is open, so the bar may hold the keyboard.
    typing: bool,
    /// The page has drawn once, so it hears what the shell sends.
    ready: bool,
    /// The shell's last act, written beside any focus the panels take.
    last: &'static str,
    /// Each overlay's display in points, by the overlay's number.
    overlays: Vec<Rect>,
    /// The overlay over the island's display.
    island_overlay: Option<usize>,
}

pub type BarState = Mutex<Bar>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
struct Placed {
    #[serde(flatten)]
    shape: Shape,
    gone: bool,
}

fn lock(app: &AppHandle) -> std::sync::MutexGuard<'_, Bar> {
    app.state::<BarState>()
        .inner()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// The shell's last act, without waiting: a focus change can arrive while the bar is being moved.
pub fn last(app: &AppHandle) -> &'static str {
    app.state::<BarState>()
        .try_lock()
        .map_or("a bar move", |bar| bar.last)
}

fn behavior() -> CollectionBehavior {
    CollectionBehavior::new()
        .can_join_all_spaces()
        .stationary()
        .full_screen_auxiliary()
        .ignores_cycle()
}

/// One click-through overlay per display, placed in points at that display's own scale.
fn overlays(app: &AppHandle) -> tauri::Result<Vec<Rect>> {
    let mut overlays = Vec::new();
    for (i, monitor) in app.available_monitors()?.iter().enumerate() {
        let (at, size) = (monitor.position(), monitor.size());
        let shown = in_points(
            (at.x, at.y),
            (size.width, size.height),
            monitor.scale_factor(),
        );
        overlays.push(shown);
        let overlay = PanelBuilder::<_, OverlayPanel>::new(app, format!("overlay-{i}"))
            .url(WebviewUrl::App("overlay.html".into()))
            .position(Position::Logical(LogicalPosition::new(shown.x, shown.y)))
            .size(Size::Logical(LogicalSize::new(shown.width, shown.height)))
            .level(PanelLevel::Status)
            .ignores_mouse_events(true)
            .has_shadow(false)
            .opaque(false)
            .transparent(true)
            .no_activate(true)
            .collection_behavior(behavior())
            .style_mask(StyleMask::empty().borderless().nonactivating_panel())
            .with_window(|w| {
                w.visible(false)
                    .decorations(false)
                    .transparent(true)
                    .focused(false)
            })
            .build()?;
        overlay.as_panel().orderFrontRegardless();
    }
    Ok(overlays)
}

/// Makes every panel once, at start: the bar, then one click-through overlay per display. They are never destroyed.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let displays = overlays(app)?;
    lock(app).overlays = displays;
    let bar = PanelBuilder::<_, BarPanel>::new(app, "bar")
        .url(WebviewUrl::App("bar.html".into()))
        .position(Position::Logical(LogicalPosition::new(0.0, 0.0)))
        .size(Size::Logical(LogicalSize::new(BAR_WIDTH, BAR_HEIGHT)))
        .level(PanelLevel::Custom(BAR_LEVEL))
        .ignores_mouse_events(true)
        .has_shadow(false)
        .opaque(false)
        .transparent(true)
        .no_activate(true)
        .collection_behavior(behavior())
        .style_mask(StyleMask::empty().borderless().nonactivating_panel())
        .with_window(|w| {
            w.visible(false)
                .decorations(false)
                .transparent(true)
                .focused(false)
        })
        .build()?;
    bar.as_panel().orderFrontRegardless();
    move_bar(app, &mut lock(app));
    watch_pointer(app.clone());
    Ok(())
}

/// What the bar page sends as `island` each time it draws:
/// `{ "island": { x, y, width, height }, "run": bool, "press_ms": number | null, "typing": bool }`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Drawn {
    island: Island,
    /// A run is on, so the bar stays on its display.
    run: bool,
    /// The `at_ms` of the press this draw answers.
    press_ms: Option<u64>,
    /// The field is open and wants the keyboard.
    typing: bool,
}

pub fn island(app: &AppHandle, payload: &str) {
    let drawn: Drawn = match serde_json::from_str(payload) {
        Ok(drawn) => drawn,
        Err(e) => {
            crate::log(&format!("island not understood: {e}"));
            return;
        }
    };
    let handle = app.clone();
    let shown = move || {
        let mut bar = lock(&handle);
        bar.island = Some(drawn.island);
        bar.held = if drawn.run { bar.display } else { None };
        bar.last = "island";
        crate::drawn(drawn.press_ms);
        keyboard(&handle, &mut bar, drawn.typing, false);
        if !bar.ready {
            bar.ready = true;
            // What was placed before the page listened is said again.
            bar.sent = None;
            crate::shortcut::register(&handle);
        }
        move_bar(&handle, &mut bar);
    };
    if let Err(e) = app.run_on_main_thread(shown) {
        crate::log(&format!("island not moved: {e}"));
    }
}

/// Before any run command: the field has closed, so typed keys go to the app in front, never to us.
pub fn give_back_keys(app: AppHandle) {
    let main = app.clone();
    let give = move || keyboard(&app, &mut lock(&app), false, false);
    if MainThreadMarker::new().is_some() {
        give();
        return;
    }
    crate::log("keyboard given back after the command: it came off the main thread");
    if let Err(e) = main.run_on_main_thread(give) {
        crate::log(&format!("keyboard not given back: {e}"));
    }
}

/// The one place that moves the keyboard, on the main thread. The panel never activates the app, so
/// the app in front stays in front.
fn keyboard(app: &AppHandle, bar: &mut Bar, typing: bool, clicked: bool) {
    if MainThreadMarker::new().is_none() {
        crate::log("keyboard asked off the main thread");
        return;
    }
    let Ok(panel) = app.get_webview_panel("bar") else {
        return;
    };
    let window = panel.as_panel();
    match keys(bar.typing, typing, window.isKeyWindow(), clicked) {
        Keys::Take => {
            window.makeKeyWindow();
            // The window's content view holds the page's web view, which must have the keys.
            if let Some(page) = window
                .contentView()
                .and_then(|view| view.subviews().firstObject())
            {
                window.makeFirstResponder(Some(&page));
            }
            bar.last = "typing";
        }
        Keys::GiveBack => {
            // Out and in again: the keys return to the app in front, and the island never leaves.
            window.orderOut(None);
            window.orderFrontRegardless();
        }
        Keys::Leave => {}
    }
    bar.typing = typing;
}

/// The press of the shortcut: the bar goes to the display with the pointer, unless a run holds it.
pub fn pressed(app: &AppHandle) {
    let mut bar = lock(app);
    bar.last = "press";
    move_bar(app, &mut bar);
}

fn move_bar(app: &AppHandle, bar: &mut Bar) {
    let Some(mtm) = MainThreadMarker::new() else {
        crate::log("panel call off the main thread");
        return;
    };
    let displays: Vec<Display> = NSScreen::screens(mtm).iter().map(|s| display(&s)).collect();
    let Some(placed) = place(&displays, pointer(), bar.held) else {
        return;
    };
    if bar.frame != Some(placed.bar) {
        if let Ok(panel) = app.get_webview_panel("bar") {
            let r = placed.bar;
            panel.as_panel().setFrame_display(
                NSRect::new(NSPoint::new(r.x, r.y), NSSize::new(r.width, r.height)),
                true,
            );
        }
        bar.frame = Some(placed.bar);
    }
    bar.display = Some(placed.display);
    bar.island_overlay = displays
        .first()
        .and_then(|main| overlay_over(&bar.overlays, placed.display, main.frame.height));
    if placed.gone {
        bar.held = Some(placed.display);
    }
    let now = Placed {
        shape: placed.shape,
        gone: placed.gone,
    };
    if bar.sent != Some(now) {
        bar.sent = Some(now);
        if let Err(e) = app.emit_to("bar", "placed", now) {
            crate::log(&format!("placed not sent: {e}"));
        }
    }
}

/// Sent to each overlay as `key`: Option+Space went down or up, and whether the island is on its display.
#[derive(Clone, Copy, Debug, Serialize)]
struct Key {
    state: &'static str,
    here: bool,
}

/// Each overlay hears the key, so it can clear dove's cursor at a press and rest it under the island.
pub fn key(app: &AppHandle, pressed: bool) {
    let (count, island) = {
        let bar = lock(app);
        (bar.overlays.len(), bar.island_overlay)
    };
    let state = if pressed { "pressed" } else { "released" };
    for i in 0..count {
        let key = Key {
            state,
            here: island == Some(i),
        };
        if let Err(e) = app.emit_to(format!("overlay-{i}"), "key", key) {
            crate::log(&format!("key not sent to an overlay: {e}"));
        }
    }
}

/// Only the island takes the mouse: the bar ignores it everywhere else, checked every 16 ms.
fn watch_pointer(app: AppHandle) {
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(POINTER_EVERY);
            let handle = app.clone();
            if app
                .run_on_main_thread(move || follow_pointer(&handle))
                .is_err()
            {
                return;
            }
        }
    });
}

fn follow_pointer(app: &AppHandle) {
    let mut bar = lock(app);
    let over = match (bar.frame, bar.island) {
        (Some(frame), Some(island)) => hit(frame, island, pointer()),
        _ => false,
    };
    let pressed = NSEvent::pressedMouseButtons() != 0;
    // A click on the island while its field is open gives the field the keys again.
    if over && pressed && bar.typing {
        keyboard(app, &mut bar, true, true);
    }
    // A press that started on the island keeps it until the button is let go.
    let holding = bar.takes_mouse && pressed;
    if over == bar.takes_mouse || holding {
        return;
    }
    /// Sent to the bar as `pointer`: the page's only word on whether the pointer is on the island.
    #[derive(Clone, Serialize)]
    struct Said {
        over: bool,
    }
    if let Ok(panel) = app.get_webview_panel("bar") {
        panel.as_panel().setIgnoresMouseEvents(!over);
        bar.takes_mouse = over;
        if let Err(e) = app.emit_to("bar", "pointer", Said { over }) {
            crate::log(&format!("pointer not sent: {e}"));
        }
    }
}

fn pointer() -> Point {
    let p = NSEvent::mouseLocation();
    Point { x: p.x, y: p.y }
}

fn display(screen: &NSScreen) -> Display {
    let frame = rect(screen.frame());
    let notch = (screen.safeAreaInsets().top > 0.0).then(|| {
        frame.width
            - screen.auxiliaryTopLeftArea().size.width
            - screen.auxiliaryTopRightArea().size.width
    });
    Display {
        frame,
        visible: rect(screen.visibleFrame()),
        notch,
    }
}

const fn rect(r: NSRect) -> Rect {
    Rect {
        x: r.origin.x,
        y: r.origin.y,
        width: r.size.width,
        height: r.size.height,
    }
}

/// What a page says once loaded about its own window, in its own units.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PageSeen {
    page: String,
    screen_x: f64,
    screen_y: f64,
    width: f64,
    height: f64,
    scale: f64,
    shown: bool,
}

/// Logs a page's own idea of its place beside its panel's frame in points (origin bottom left) and
/// whether macOS shows the panel, so the first run proves the overlay's coordinates and that a panel
/// made hidden does show.
pub fn page_seen(app: &AppHandle, payload: &str) {
    let seen: PageSeen = match serde_json::from_str(payload) {
        Ok(seen) => seen,
        Err(e) => {
            crate::log(&format!("page report not understood: {e}"));
            return;
        }
    };
    let handle = app.clone();
    let logged = move || {
        let panel = handle.get_webview_panel(&seen.page).ok().map(|panel| {
            let frame = panel.as_panel().frame();
            format!(
                "panel_visible={} panel_frame=({},{},{},{})",
                panel.is_visible(),
                frame.origin.x,
                frame.origin.y,
                frame.size.width,
                frame.size.height
            )
        });
        let given = give_display(&handle, &seen.page);
        crate::log(&format!(
            "page {} screen=({},{}) size={}x{} scale={} page_shown={} {} display_given={}",
            seen.page,
            seen.screen_x,
            seen.screen_y,
            seen.width,
            seen.height,
            seen.scale,
            seen.shown,
            panel.as_deref().unwrap_or("panel=none"),
            given.map_or_else(
                || "none".to_owned(),
                |d| format!("({},{},{},{})", d.x, d.y, d.width, d.height)
            )
        ));
    };
    if let Err(e) = app.run_on_main_thread(logged) {
        crate::log(&format!("page report not logged: {e}"));
    }
}

/// Something the content policy blocked on a page, by directive only.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Blocked {
    page: String,
    directive: String,
}

pub fn blocked(payload: &str) {
    match serde_json::from_str::<Blocked>(payload) {
        Ok(Blocked { page, directive }) => {
            crate::log(&format!(
                "page {page} blocked by the content policy: {directive}"
            ));
        }
        Err(e) => crate::log(&format!("block report not understood: {e}")),
    }
}

#[derive(Deserialize)]
struct Broken {
    page: String,
    what: String,
}

/// A page's own failure, which it names with a fixed word, such as an overlay that never heard its display.
pub fn broken(payload: &str) {
    match serde_json::from_str::<Broken>(payload) {
        Ok(Broken { page, what }) => crate::log(&format!("page {page} broken: {what}")),
        Err(e) => crate::log(&format!("broken report not understood: {e}")),
    }
}

/// Sent to an overlay page as `display`: its display in points, in the space of the elements' bounds.
#[derive(Clone, Copy, Debug, Serialize)]
struct Given {
    x_pt: f64,
    y_pt: f64,
    width_pt: f64,
    height_pt: f64,
}

/// Tells an overlay page which display it covers, since the page's own idea of its place is wrong.
fn give_display(app: &AppHandle, page: &str) -> Option<Rect> {
    let index: usize = page.strip_prefix("overlay-")?.parse().ok()?;
    let display = *lock(app).overlays.get(index)?;
    let given = Given {
        x_pt: display.x,
        y_pt: display.y,
        width_pt: display.width,
        height_pt: display.height,
    };
    if let Err(e) = app.emit_to(page, "display", given) {
        crate::log(&format!("display not given: {e}"));
    }
    Some(display)
}
