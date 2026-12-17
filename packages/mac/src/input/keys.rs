use core_graphics::event::CGKeyCode;
use dove_agent::ports::{ActError, ElementKind, Scroll, Shortcut};
use dove_contract::run::{Role, Target};
use dove_contract::value::{Key, KeyChord, KeyKind, Modifiers, NamedKey, Point, Rect, WindowId};
use enigo::Key as Pressed;

use crate::elements::rows::middle;
use crate::takeover::rules::holds;

/// How many pages a wheel scroll to the top or the end covers.
const PAGES_TO_END: i32 = 50;
/// Text goes out at most this many characters at a time, a password one at a time, and the field is
/// checked again before each batch.
const BATCH_CHARS: usize = 8;

/// The keypad repeats digits and signs; a shortcut means the main keys.
fn is_keypad(code: u16) -> bool {
    matches!(code, 65 | 67 | 69 | 71 | 75 | 76 | 78 | 81..=92)
}

pub(crate) fn named(key: NamedKey) -> Pressed {
    match key {
        NamedKey::Return => Pressed::Return,
        NamedKey::Tab => Pressed::Tab,
        NamedKey::Escape => Pressed::Escape,
        NamedKey::Space => Pressed::Space,
        NamedKey::Delete => Pressed::Backspace,
        NamedKey::ForwardDelete => Pressed::Delete,
        NamedKey::ArrowUp => Pressed::UpArrow,
        NamedKey::ArrowDown => Pressed::DownArrow,
        NamedKey::ArrowLeft => Pressed::LeftArrow,
        NamedKey::ArrowRight => Pressed::RightArrow,
        NamedKey::Home => Pressed::Home,
        NamedKey::End => Pressed::End,
        NamedKey::PageUp => Pressed::PageUp,
        NamedKey::PageDown => Pressed::PageDown,
    }
}

/// The key to press for `key`, with `layout` holding what each key code types without modifiers.
/// A character the layout cannot type with one unshifted key is refused, never replaced by a near one.
pub(crate) fn key_for(key: KeyKind, layout: &[(u16, String)]) -> Result<Pressed, ActError> {
    let wanted = match key {
        KeyKind::Named(named_key) => return Ok(named(named_key)),
        KeyKind::Character(character) => character.to_string(),
    };
    let mut codes = layout
        .iter()
        .filter(|(code, typed)| *typed == wanted && !is_keypad(*code))
        .map(|(code, _)| *code);
    match (codes.next(), codes.next()) {
        (Some(code), None) => Ok(Pressed::Other(u32::from(code))),
        _ => Err(ActError::Refused),
    }
}

/// The key code of `key`, read through `layout` when it is a character.
pub(crate) fn code(key: KeyKind, layout: &[(u16, String)]) -> Result<u16, ActError> {
    // enigo's conversion fails with no reason, and only for a key with no code of its own.
    CGKeyCode::try_from(key_for(key, layout)?).map_err(|()| ActError::Refused)
}

/// Sends the words batch by batch, checking before each that the field still has the keys, and stops
/// at the first check that fails: keys meant for a password never land anywhere else.
pub(crate) fn type_in(
    words: &str,
    kind: ElementKind,
    mut check: impl FnMut() -> Result<(), ActError>,
    mut send: impl FnMut(&str) -> Result<(), ActError>,
) -> Result<(), ActError> {
    let size = if kind == ElementKind::Password {
        1
    } else {
        BATCH_CHARS
    };
    for batch in batches(words, size) {
        check()?;
        send(batch)?;
    }
    Ok(())
}

/// Text in batches of `size` characters, each cut on a character boundary.
fn batches(words: &str, size: usize) -> Vec<&str> {
    let mut batches = Vec::with_capacity(words.len() / size + 1);
    let mut start = 0;
    for (count, (index, _)) in words.char_indices().enumerate() {
        if count > 0 && count % size == 0 {
            batches.push(&words[start..index]);
            start = index;
        }
    }
    if start < words.len() {
        batches.push(&words[start..]);
    }
    batches
}

/// Typing goes into any field of an app that may be touched. While an app holds secure typing, keys
/// go only into that app: anywhere else they would go past its prompt.
pub(crate) fn may_type(kept_away: bool, secure: Option<u32>, pid: i32) -> Result<(), ActError> {
    if kept_away || (secure.is_some() && !holds(secure, pid)) {
        Err(ActError::Refused)
    } else {
        Ok(())
    }
}

/// Where the vertical scroll bar goes, from 0 at the top to 1 at the bottom.
/// `shown` and `whole` are the heights of the scroll area and of its content; when the content is not
/// known to be taller than the area, a page has no size, so the bar is left alone.
pub(crate) fn scrolled(now: f64, way: Scroll, shown: f64, whole: f64) -> Option<f64> {
    if !(shown > 0.0 && whole > shown) {
        return None;
    }
    let page = (shown / (whole - shown)) * 0.9;
    let next = match way {
        Scroll::Top => 0.0,
        Scroll::Bottom => 1.0,
        Scroll::Up => now - page,
        Scroll::Down => now + page,
    };
    Some(next.clamp(0.0, 1.0))
}

/// A scroll bar as read: where it is, from 0 to 1, and the heights of its area and of the content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bar {
    pub(crate) now: f64,
    pub(crate) shown: f64,
    pub(crate) whole: f64,
}

/// How a scroll is done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ScrollBy {
    /// The bar's value set to this.
    Bar(f64),
    /// A wheel at the middle of the scroll area, by these points; up is positive.
    Wheel { at: Point, points: i32 },
    /// Page keys, for a window with no scroll area.
    Keys,
}

/// The front window's largest scroll area, `None` when it has none: its frame, and its bar when it
/// has a usable one. An area whose page cannot be sized from its bar is scrolled by the wheel.
pub(crate) fn scroll_by(
    area: Option<(Option<Rect>, Option<Bar>)>,
    way: Scroll,
) -> Option<ScrollBy> {
    let Some((frame, bar)) = area else {
        return Some(ScrollBy::Keys);
    };
    if let Some(next) = bar.and_then(|bar| scrolled(bar.now, way, bar.shown, bar.whole)) {
        return Some(ScrollBy::Bar(next));
    }
    let frame = frame.filter(|frame| frame.height_pt > 0)?;
    let page = i32::try_from(i64::from(frame.height_pt) * 9 / 10).ok()?;
    // shortcut: the top or the end is taken as this many pages away; read the content's height
    // through the wheel's own answer if a longer page ever stops short. Such a jump shares nothing
    // between the looks before and after, so only a notice proves it; pin the bar's value instead
    // if a jump must be proven on a page that sends none.
    let to_end = page.checked_mul(PAGES_TO_END)?;
    let points = match way {
        Scroll::Up => page,
        Scroll::Down => -page,
        Scroll::Top => to_end,
        Scroll::Bottom => -to_end,
    };
    Some(ScrollBy::Wheel {
        at: middle(frame)?,
        points,
    })
}

/// The key that scrolls the same way when there is no scroll bar to set.
pub(crate) const fn page_key(way: Scroll) -> NamedKey {
    match way {
        Scroll::Up => NamedKey::PageUp,
        Scroll::Down => NamedKey::PageDown,
        Scroll::Top => NamedKey::Home,
        Scroll::Bottom => NamedKey::End,
    }
}

/// The keys each said shortcut means on macOS. Back and Forward are typed by the layout's `[` and `]`, so a
/// layout without them refuses rather than pressing a near key.
pub(crate) fn shortcut_chord(which: Shortcut) -> Option<KeyChord> {
    let command = Modifiers {
        command: true,
        option: false,
        control: false,
        shift: false,
    };
    let control = Modifiers {
        command: false,
        option: false,
        control: true,
        shift: false,
    };
    let (modifiers, key) = match which {
        Shortcut::Back => (command, Key::character('[').ok()?),
        Shortcut::Forward => (command, Key::character(']').ok()?),
        Shortcut::NewTab => (command, Key::character('t').ok()?),
        Shortcut::NextTab => (control, Key::named(NamedKey::Tab)),
        Shortcut::PreviousTab => (
            Modifiers {
                shift: true,
                ..control
            },
            Key::named(NamedKey::Tab),
        ),
    };
    Some(KeyChord { modifiers, key })
}

/// Paging keys would move the caret or type in a text field, so they are refused while one has the keyboard.
pub(crate) fn may_page(focused: Option<Role>) -> Result<(), ActError> {
    if focused == Some(Role::TextField) {
        Err(ActError::Refused)
    } else {
        Ok(())
    }
}

/// Where a field the keys go into sits: its app, its role, its origin and its window's frame. A window's
/// title is left out, since typing can change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) pid: i32,
    pub(crate) role: Role,
    pub(crate) origin: Option<(i32, i32)>,
    pub(crate) window: Option<Rect>,
}

/// Each later piece of a text goes only where the first piece went.
pub(crate) fn same_place(first: &Place, now: &Place) -> Result<(), ActError> {
    if first == now && first.origin.is_some() && first.window.is_some() {
        Ok(())
    } else {
        Err(ActError::Changed)
    }
}

/// The field with the keyboard is still the kind judged: a password field, or not one.
pub(crate) fn same_kind(judged: ElementKind, password: bool) -> Result<(), ActError> {
    if (judged == ElementKind::Password) == password {
        Ok(())
    } else {
        Err(ActError::Changed)
    }
}

/// The keyboard is in `into` only when the focused element has its role and window and starts where it
/// started: a field grows as it is typed into, so its size is not compared.
pub(crate) fn same_field(
    into: &Target,
    into_window: WindowId,
    role: Role,
    at: Option<Rect>,
    window: Option<WindowId>,
) -> Result<(), ActError> {
    let origin = at.map(|at| (at.x_pt, at.y_pt));
    if role == into.role
        && window == Some(into_window)
        && origin == Some((into.bounds.x_pt, into.bounds.y_pt))
    {
        Ok(())
    } else {
        Err(ActError::Changed)
    }
}

#[cfg(test)]
mod tests {
    use dove_agent::ports::{ActError, ElementKind, Scroll, Shortcut};
    use dove_contract::value::{KeyKind, NamedKey};
    use enigo::Key as Pressed;

    use dove_contract::run::{Role, Target};
    use dove_contract::value::{Key, Modifiers, Rect, WindowId};

    use crate::elements::rules::{Frame, window_id};
    use crate::input::keys::{
        Bar, ScrollBy, batches, code, key_for, may_page, may_type, page_key, same_field, same_kind,
        scroll_by, scrolled, shortcut_chord, type_in,
    };
    use crate::input::keys::{Place, same_place};
    use dove_contract::value::Point;

    const AREA: Rect = Rect {
        x_pt: 100,
        y_pt: 200,
        width_pt: 400,
        height_pt: 600,
    };

    #[test]
    fn a_window_with_no_scroll_area_is_paged_with_keys() {
        assert_eq!(scroll_by(None, Scroll::Down), Some(ScrollBy::Keys));
    }

    #[test]
    fn a_usable_bar_is_set() {
        let bar = Bar {
            now: 0.0,
            shown: 100.0,
            whole: 1100.0,
        };
        let by = scroll_by(Some((Some(AREA), Some(bar))), Scroll::Down);
        assert!(
            matches!(by, Some(ScrollBy::Bar(next)) if (next - 0.09).abs() < 1e-9),
            "{by:?}"
        );
    }

    #[test]
    fn an_area_with_no_usable_bar_is_scrolled_by_the_wheel_at_its_middle() {
        let middle = Point {
            x_pt: 300,
            y_pt: 500,
        };
        assert_eq!(
            scroll_by(Some((Some(AREA), None)), Scroll::Down),
            Some(ScrollBy::Wheel {
                at: middle,
                points: -540
            })
        );
        assert_eq!(
            scroll_by(Some((Some(AREA), None)), Scroll::Up),
            Some(ScrollBy::Wheel {
                at: middle,
                points: 540
            })
        );
        let no_size = Bar {
            now: 0.2,
            shown: 600.0,
            whole: 0.0,
        };
        assert_eq!(
            scroll_by(Some((Some(AREA), Some(no_size))), Scroll::Down),
            Some(ScrollBy::Wheel {
                at: middle,
                points: -540
            })
        );
    }

    #[test]
    fn an_area_that_cannot_be_placed_is_not_scrolled() {
        assert_eq!(scroll_by(Some((None, None)), Scroll::Down), None);
        let flat = Rect {
            height_pt: 0,
            ..AREA
        };
        assert_eq!(scroll_by(Some((Some(flat), None)), Scroll::Up), None);
    }

    fn layout() -> Vec<(u16, String)> {
        [
            (0, "a"),
            (17, "t"),
            (33, "["),
            (30, "]"),
            (24, "="),
            (81, "="),
            (12, "q"),
            (13, "w"),
        ]
        .into_iter()
        .map(|(code, typed)| (code, typed.to_owned()))
        .collect()
    }

    #[test]
    fn a_character_is_pressed_by_the_key_that_types_it() {
        assert_eq!(
            key_for(KeyKind::Character('t'), &layout()),
            Ok(Pressed::Other(17))
        );
        assert_eq!(
            key_for(KeyKind::Character('['), &layout()),
            Ok(Pressed::Other(33))
        );
        assert_eq!(
            key_for(KeyKind::Character('='), &layout()),
            Ok(Pressed::Other(24))
        );
    }

    #[test]
    fn a_character_the_layout_lacks_is_refused_not_guessed() {
        assert_eq!(
            key_for(KeyKind::Character('z'), &layout()),
            Err(ActError::Refused)
        );
        assert_eq!(
            key_for(KeyKind::Character('{'), &layout()),
            Err(ActError::Refused)
        );
        let twice = vec![(5, "x".to_owned()), (6, "x".to_owned())];
        assert_eq!(
            key_for(KeyKind::Character('x'), &twice),
            Err(ActError::Refused)
        );
    }

    #[test]
    fn a_key_code_is_found_by_name_or_through_the_layout() {
        assert_eq!(code(KeyKind::Named(NamedKey::Space), &[]), Ok(49));
        assert_eq!(code(KeyKind::Character('t'), &layout()), Ok(17));
        assert_eq!(
            code(KeyKind::Character('{'), &layout()),
            Err(ActError::Refused)
        );
    }

    #[test]
    fn named_keys_need_no_layout() {
        assert_eq!(
            key_for(KeyKind::Named(NamedKey::Tab), &[]),
            Ok(Pressed::Tab)
        );
        assert_eq!(
            key_for(KeyKind::Named(NamedKey::Delete), &[]),
            Ok(Pressed::Backspace)
        );
        assert_eq!(
            key_for(KeyKind::Named(NamedKey::ForwardDelete), &[]),
            Ok(Pressed::Delete)
        );
    }

    #[test]
    fn text_is_cut_into_batches_on_character_boundaries() {
        assert_eq!(batches("", 8), Vec::<&str>::new());
        assert_eq!(batches("buy milk", 8), ["buy milk"]);
        let long = "é".repeat(45);
        let cut = batches(&long, 20);
        assert_eq!(
            cut.iter()
                .map(|batch| batch.chars().count())
                .collect::<Vec<_>>(),
            [20, 20, 5]
        );
        assert_eq!(cut.concat(), long);
    }

    /// Types `words` while the checks answer in turn, and gives what went out and how it ended.
    fn typing(
        words: &str,
        kind: ElementKind,
        checks: Vec<Result<(), ActError>>,
    ) -> (Vec<String>, Result<(), ActError>) {
        let mut checks = checks.into_iter();
        let mut sent = Vec::new();
        let ended = type_in(
            words,
            kind,
            || checks.next().unwrap_or(Err(ActError::Changed)),
            |batch| {
                sent.push(batch.to_owned());
                Ok(())
            },
        );
        (sent, ended)
    }

    #[test]
    fn keys_go_only_into_a_field_still_of_the_kind_judged() {
        assert_eq!(same_kind(ElementKind::Password, true), Ok(()));
        assert_eq!(same_kind(ElementKind::Plain, false), Ok(()));
        assert_eq!(
            same_kind(ElementKind::Password, false),
            Err(ActError::Changed)
        );
        assert_eq!(same_kind(ElementKind::Plain, true), Err(ActError::Changed));
    }

    #[test]
    fn a_password_stops_at_the_character_after_its_field_loses_the_keys() {
        let checks = vec![Ok(()), Ok(()), Ok(()), Err(ActError::Changed)];
        let (sent, ended) = typing("Made-up-s3cret", ElementKind::Password, checks);
        assert_eq!(sent, ["M", "a", "d"]);
        assert_eq!(ended, Err(ActError::Changed));
    }

    #[test]
    fn other_text_is_checked_again_every_eight_characters() {
        let checks = vec![Ok(()), Err(ActError::Refused)];
        let (sent, ended) = typing("hello there friend", ElementKind::Plain, checks);
        assert_eq!(sent, ["hello th"]);
        assert_eq!(ended, Err(ActError::Refused));
    }

    #[test]
    fn keys_go_past_secure_typing_only_into_the_app_that_holds_it() {
        assert_eq!(may_type(false, None, 40), Ok(()));
        assert_eq!(may_type(false, Some(40), 40), Ok(()));
        assert_eq!(may_type(false, Some(41), 40), Err(ActError::Refused));
        assert_eq!(may_type(true, None, 40), Err(ActError::Refused));
        assert_eq!(may_type(true, Some(40), 40), Err(ActError::Refused));
    }

    #[test]
    fn scrolling_moves_by_most_of_a_page_and_stays_in_range() {
        assert_eq!(scrolled(0.4, Scroll::Top, 100.0, 1100.0), Some(0.0));
        assert_eq!(scrolled(0.4, Scroll::Bottom, 100.0, 1100.0), Some(1.0));
        let down = scrolled(0.0, Scroll::Down, 100.0, 1100.0).unwrap_or_default();
        assert!((down - 0.09).abs() < 1e-9, "{down}");
        assert_eq!(scrolled(0.05, Scroll::Up, 100.0, 1100.0), Some(0.0));
        assert_eq!(scrolled(0.95, Scroll::Down, 100.0, 1100.0), Some(1.0));
    }

    #[test]
    fn each_said_shortcut_has_its_macos_keys() {
        let chord = |which| shortcut_chord(which).map(|chord| (chord.modifiers, chord.key));
        let command = Modifiers {
            command: true,
            option: false,
            control: false,
            shift: false,
        };
        let control = Modifiers {
            command: false,
            option: false,
            control: true,
            shift: false,
        };
        let back = Key::character('[').ok();
        let forward = Key::character(']').ok();
        let tab = Key::character('t').ok();
        assert_eq!(chord(Shortcut::Back), back.map(|key| (command, key)));
        assert_eq!(chord(Shortcut::Forward), forward.map(|key| (command, key)));
        assert_eq!(chord(Shortcut::NewTab), tab.map(|key| (command, key)));
        assert_eq!(
            chord(Shortcut::NextTab),
            Some((control, Key::named(NamedKey::Tab)))
        );
        assert_eq!(
            chord(Shortcut::PreviousTab),
            Some((
                Modifiers {
                    shift: true,
                    ..control
                },
                Key::named(NamedKey::Tab)
            ))
        );
    }

    #[test]
    fn an_unknown_content_height_never_moves_the_bar() {
        assert_eq!(scrolled(0.2, Scroll::Down, 100.0, 0.0), None);
        assert_eq!(scrolled(0.2, Scroll::Down, 100.0, 100.0), None);
        assert_eq!(scrolled(0.2, Scroll::Bottom, 0.0, 500.0), None);
        assert_eq!(scrolled(0.2, Scroll::Up, 100.0, f64::NAN), None);
    }

    #[test]
    fn without_a_bar_each_way_has_its_paging_key() {
        assert_eq!(page_key(Scroll::Up), NamedKey::PageUp);
        assert_eq!(page_key(Scroll::Down), NamedKey::PageDown);
        assert_eq!(page_key(Scroll::Top), NamedKey::Home);
        assert_eq!(page_key(Scroll::Bottom), NamedKey::End);
    }

    #[test]
    fn paging_is_refused_while_a_text_field_has_the_keyboard() {
        assert_eq!(may_page(Some(Role::TextField)), Err(ActError::Refused));
        assert_eq!(may_page(Some(Role::Link)), Ok(()));
        assert_eq!(may_page(None), Ok(()));
    }

    #[test]
    fn the_keyboard_is_in_the_named_field_only_when_role_window_and_origin_match() {
        let window = WindowId::new(7);
        let bounds = Rect {
            x_pt: 10,
            y_pt: 20,
            width_pt: 200,
            height_pt: 30,
        };
        let into = Target {
            role: Role::TextField,
            label: Some("To".to_owned()),
            bounds,
        };
        let grown = Rect {
            height_pt: 90,
            ..bounds
        };
        assert_eq!(
            same_field(&into, window, Role::TextField, Some(grown), Some(window)),
            Ok(())
        );
        let moved = Rect { y_pt: 60, ..bounds };
        assert_eq!(
            same_field(&into, window, Role::TextField, Some(moved), Some(window)),
            Err(ActError::Changed)
        );
        let other = WindowId::new(8);
        assert_eq!(
            same_field(&into, window, Role::TextField, Some(bounds), Some(other)),
            Err(ActError::Changed)
        );
        assert_eq!(
            same_field(&into, window, Role::Button, Some(bounds), Some(window)),
            Err(ActError::Changed)
        );
        assert_eq!(
            same_field(&into, window, Role::TextField, None, Some(window)),
            Err(ActError::Changed)
        );
        assert_eq!(
            same_field(&into, window, Role::TextField, Some(bounds), None),
            Err(ActError::Changed)
        );
    }

    #[test]
    fn a_window_retitled_by_typing_keeps_the_text_going_and_another_window_stops_it() {
        let frame = Frame {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let before = window_id(7, Some("Untitled"), Some(frame));
        let after = window_id(7, Some("Dear Sam"), Some(frame));
        assert_ne!(before, after);
        let first = Place {
            pid: 7,
            role: Role::TextField,
            origin: Some((40, 80)),
            window: frame.rect(),
        };
        assert_eq!(same_place(&first, &first), Ok(()));
        let other = Place {
            window: Some(Rect {
                x_pt: 30,
                y_pt: 30,
                width_pt: 800,
                height_pt: 600,
            }),
            ..first
        };
        assert_eq!(same_place(&first, &other), Err(ActError::Changed));
        let other_app = Place { pid: 8, ..first };
        assert_eq!(same_place(&first, &other_app), Err(ActError::Changed));
        let moved = Place {
            origin: Some((40, 120)),
            ..first
        };
        assert_eq!(same_place(&first, &moved), Err(ActError::Changed));
        let unplaced = Place {
            origin: None,
            ..first
        };
        assert_eq!(same_place(&unplaced, &unplaced), Err(ActError::Changed));
    }

    #[test]
    fn a_field_of_another_app_at_the_same_place_never_gets_the_text() {
        let frame = Frame {
            x: 0.0,
            y: 0.0,
            width: 800.0,
            height: 600.0,
        };
        let bounds = Rect {
            x_pt: 40,
            y_pt: 80,
            width_pt: 200,
            height_pt: 30,
        };
        let into = Target {
            role: Role::TextField,
            label: None,
            bounds,
        };
        let ours = window_id(7, Some("Untitled"), Some(frame));
        let theirs = window_id(8, Some("Untitled"), Some(frame));
        assert_eq!(
            same_field(&into, ours, Role::TextField, Some(bounds), Some(ours)),
            Ok(())
        );
        assert_eq!(
            same_field(&into, ours, Role::TextField, Some(bounds), Some(theirs)),
            Err(ActError::Changed)
        );
    }
}
