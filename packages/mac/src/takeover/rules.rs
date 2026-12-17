use dove_agent::ports::Taken;
use dove_contract::value::Modifiers;

/// The pointer counts as the person's only after it moved farther than this from where it was.
const MOVE_PT: f64 = 8.0;

const SHIFT: u64 = 0x0002_0000;
const CONTROL: u64 = 0x0004_0000;
const OPTION: u64 = 0x0008_0000;
const COMMAND: u64 = 0x0010_0000;
/// The modifiers a chord is made of; Caps Lock and Fn may be on or off around it.
const MAIN: u64 = SHIFT | CONTROL | OPTION | COMMAND;
/// The chord modifiers, Caps Lock and Fn in `CGEventFlags`.
const MODIFIERS: u64 = MAIN | 0x0001_0000 | 0x0080_0000;

/// The talk shortcut as the tap sees it: pressing it again is the person speaking, never a takeover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    flags: u64,
    key: u16,
}

impl Chord {
    pub fn new(held: Modifiers, key: u16) -> Self {
        let flags = [
            (held.shift, SHIFT),
            (held.control, CONTROL),
            (held.option, OPTION),
            (held.command, COMMAND),
        ]
        .into_iter()
        .filter_map(|(on, flag)| on.then_some(flag))
        .fold(0, |all, flag| all | flag);
        Self { flags, key }
    }

    pub(crate) const fn key(self) -> u16 {
        self.key
    }

    /// Whether `flags` hold exactly the chord's modifiers, so the shortcut still takes its key.
    pub(crate) const fn held(self, flags: u64) -> bool {
        flags & MAIN == self.flags
    }
}

/// One event as the listening tap saw it, reduced to what decides a takeover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Seen {
    /// `repeat` is true when the key only repeats because it is still held.
    KeyDown {
        key: u16,
        flags: u64,
        repeat: bool,
    },
    KeyUp {
        key: u16,
        flags: u64,
    },
    Modifiers(u64),
    ButtonDown,
    /// `momentum` is true when the scroll only carries on a swipe that already ended.
    Scroll {
        momentum: bool,
    },
    /// `dragging` is true when a button is held while the pointer moves.
    Moved {
        x: f64,
        y: f64,
        dragging: bool,
    },
    ListenerOff,
    Other,
}

/// Decides, event by event, whether the person took the Mac back.
#[derive(Debug)]
pub(crate) struct Judge {
    pointer: (f64, f64),
    held: u64,
    /// `None` when the talk shortcut is not known or not ours: every key then counts.
    talk: Option<Chord>,
    /// The talk key last went down with the talk modifiers, so it may repeat. Alone it may be the
    /// person's own key, such as Space held in their app.
    talking: bool,
    /// The person was told: nothing more is said.
    told: bool,
}

impl Judge {
    /// `pointer`, `held` and `keys` are the pointer place, modifier flags and key codes when listening started.
    pub(crate) fn new(pointer: (f64, f64), held: u64, keys: &[u16], talk: Option<Chord>) -> Self {
        Self {
            pointer,
            held: held & MODIFIERS,
            talk,
            talking: talk
                .is_some_and(|chord| held & MAIN == chord.flags && keys.contains(&chord.key)),
            told: false,
        }
    }

    /// `ours` is true when the event carries the mark our own input puts on every event.
    /// The person is told once. Before that, a move alone is said each time the pointer is farther than
    /// `MOVE_PT` from where it was last said. A switched-off listener is said every time.
    pub(crate) fn judge(&mut self, seen: Seen, ours: bool) -> Option<Taken> {
        if seen == Seen::ListenerOff {
            return Some(Taken::ListenerOff);
        }
        if ours || self.told {
            return None;
        }
        match self.person(seen)? {
            Taken::PointerMoved => Some(Taken::PointerMoved),
            verdict @ (Taken::Person | Taken::SecureTyping(_) | Taken::ListenerOff) => {
                self.told = true;
                Some(verdict)
            }
        }
    }

    fn person(&mut self, seen: Seen) -> Option<Taken> {
        match seen {
            Seen::KeyDown { key, flags, repeat } => {
                let Some(chord) = self.talk.filter(|chord| chord.key == key) else {
                    return Some(Taken::Person);
                };
                if !repeat {
                    self.talking = flags & MAIN == chord.flags;
                }
                (!self.talking).then_some(Taken::Person)
            }
            Seen::ButtonDown | Seen::Scroll { momentum: false } => Some(Taken::Person),
            Seen::Scroll { momentum: true } => None,
            Seen::Modifiers(flags) => {
                let now = flags & MODIFIERS;
                let talk = self.talk.map_or(0, |chord| chord.flags);
                let pressed = now & !self.held & !talk != 0;
                self.held = now;
                pressed.then_some(Taken::Person)
            }
            Seen::Moved { dragging: true, .. } => Some(Taken::Person),
            Seen::Moved { x, y, .. } => {
                let (from_x, from_y) = self.pointer;
                let far = (x - from_x).hypot(y - from_y) > MOVE_PT;
                if far {
                    self.pointer = (x, y);
                }
                far.then_some(Taken::PointerMoved)
            }
            Seen::KeyUp { .. } | Seen::ListenerOff | Seen::Other => None,
        }
    }
}

/// Reads the process that holds secure typing from the session description macOS gives without permission.
pub(crate) fn secure_typing_pid(session: &str) -> Option<u32> {
    let rest = session.split("kCGSSessionSecureInputPID").nth(1)?;
    let digits: String = rest
        .chars()
        .skip_while(|character| !character.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok().filter(|pid| *pid != 0)
}

/// Secure typing was turned on, or handed from one app to another with no gap between.
pub(crate) fn hands_over(was: Option<u32>, now: Option<u32>) -> bool {
    now.is_some() && now != was
}

/// Whether the app with this process holds secure typing.
pub(crate) fn holds(secure: Option<u32>, pid: i32) -> bool {
    secure.and_then(|holder| i32::try_from(holder).ok()) == Some(pid)
}

#[cfg(test)]
mod tests {
    use dove_agent::ports::Taken;

    use dove_contract::value::Modifiers;

    use crate::takeover::rules::{Chord, Judge, Seen, hands_over, holds, secure_typing_pid};

    #[test]
    fn secure_typing_taken_on_or_handed_to_another_app_is_noticed() {
        assert!(hands_over(None, Some(40)));
        assert!(hands_over(Some(40), Some(41)));
        assert!(!hands_over(Some(40), Some(40)));
        assert!(!hands_over(Some(40), None));
        assert!(!hands_over(None, None));
    }

    #[test]
    fn only_the_app_named_holds_secure_typing() {
        assert!(holds(Some(40), 40));
        assert!(!holds(Some(41), 40));
        assert!(!holds(None, 40));
        assert!(!holds(Some(u32::MAX), -1));
    }

    const OPTION: u64 = 0x0008_0000;
    const COMMAND: u64 = 0x0010_0000;
    const SPACE: u16 = 49;
    const BACKSPACE: u16 = 51;
    const CONTROL: u64 = 0x0004_0000;
    const CAPS: u64 = 0x0001_0000;
    const RETURN: u16 = 36;
    const PRESS: Seen = down(SPACE, 0, false);

    const fn down(key: u16, flags: u64, repeat: bool) -> Seen {
        Seen::KeyDown { key, flags, repeat }
    }

    /// Option+Space, as settings give it.
    fn talk() -> Chord {
        let held = Modifiers {
            command: false,
            option: true,
            control: false,
            shift: false,
        };
        Chord::new(held, SPACE)
    }

    fn judge(held: u64, keys: &[u16]) -> Judge {
        Judge::new((0.0, 0.0), held, keys, Some(talk()))
    }

    #[test]
    fn keys_buttons_and_scrolls_from_the_person_take_over() {
        for seen in [PRESS, Seen::ButtonDown, Seen::Scroll { momentum: false }] {
            assert_eq!(
                judge(0, &[]).judge(seen, false),
                Some(Taken::Person),
                "{seen:?}"
            );
        }
    }

    #[test]
    fn a_swipe_that_only_carries_on_does_not_take_over() {
        let mut judge = judge(0, &[]);
        assert_eq!(judge.judge(Seen::Scroll { momentum: true }, false), None);
        assert_eq!(
            judge.judge(Seen::Scroll { momentum: false }, false),
            Some(Taken::Person)
        );
    }

    #[test]
    fn our_own_marked_events_never_take_over() {
        let mut judge = judge(0, &[]);
        for seen in [
            PRESS,
            Seen::ButtonDown,
            Seen::Scroll { momentum: false },
            Seen::Moved {
                x: 400.0,
                y: 0.0,
                dragging: false,
            },
            Seen::Modifiers(COMMAND),
        ] {
            assert_eq!(judge.judge(seen, true), None, "{seen:?}");
        }
    }

    #[test]
    fn letting_go_of_our_shortcut_modifier_does_not_count() {
        let mut judge = judge(OPTION, &[]);
        assert_eq!(judge.judge(Seen::Modifiers(0), false), None);
        assert_eq!(
            judge.judge(Seen::Modifiers(COMMAND), false),
            Some(Taken::Person)
        );
    }

    #[test]
    fn pressing_another_modifier_while_ours_is_held_counts() {
        let mut judge = judge(OPTION, &[]);
        assert_eq!(
            judge.judge(Seen::Modifiers(OPTION | COMMAND), false),
            Some(Taken::Person)
        );
    }

    #[test]
    fn the_talk_key_held_since_the_start_may_repeat() {
        let mut judge = judge(OPTION, &[SPACE]);
        let repeat = down(SPACE, OPTION, true);
        assert_eq!(judge.judge(repeat, false), None);
        assert_eq!(judge.judge(repeat, false), None);
    }

    #[test]
    fn a_held_key_still_counts_when_it_is_another_or_pressed_anew_without_its_modifier() {
        assert_eq!(
            judge(OPTION, &[SPACE]).judge(down(BACKSPACE, OPTION, true), false),
            Some(Taken::Person)
        );
        assert_eq!(judge(0, &[SPACE]).judge(PRESS, false), Some(Taken::Person));
    }

    #[test]
    fn the_talk_key_held_alone_since_the_start_counts_when_it_repeats() {
        assert_eq!(
            judge(0, &[SPACE]).judge(down(SPACE, 0, true), false),
            Some(Taken::Person)
        );
    }

    #[test]
    fn with_no_talk_chord_its_keys_count() {
        let mut judge = Judge::new((0.0, 0.0), 0, &[], None);
        assert_eq!(
            judge.judge(Seen::Modifiers(OPTION), false),
            Some(Taken::Person)
        );
        assert_eq!(
            Judge::new((0.0, 0.0), 0, &[], None).judge(down(SPACE, OPTION, false), false),
            Some(Taken::Person)
        );
    }

    #[test]
    fn a_key_held_alone_since_the_start_still_counts_when_it_repeats() {
        let repeat = down(BACKSPACE, 0, true);
        assert_eq!(
            judge(0, &[BACKSPACE]).judge(repeat, false),
            Some(Taken::Person)
        );
    }

    #[test]
    fn letting_go_of_the_chord_modifier_first_keeps_the_key_repeat_exempt() {
        let mut judge = judge(OPTION, &[SPACE]);
        let repeat = down(SPACE, 0, true);
        assert_eq!(judge.judge(Seen::Modifiers(0), false), None);
        assert_eq!(judge.judge(repeat, false), None);
    }

    #[test]
    fn the_talk_chord_pressed_again_during_a_run_is_not_a_takeover() {
        for lock in [0, CAPS] {
            let mut judge = judge(lock, &[]);
            for seen in [
                Seen::Modifiers(OPTION | lock),
                down(SPACE, OPTION | lock, false),
                Seen::Modifiers(lock),
                Seen::Modifiers(OPTION | lock),
                down(SPACE, OPTION | lock, false),
            ] {
                assert_eq!(judge.judge(seen, false), None, "{seen:?}");
            }
        }
    }

    #[test]
    fn the_talk_chord_pressed_again_may_repeat_after_its_modifier_is_let_go() {
        let mut judge = judge(0, &[]);
        assert_eq!(judge.judge(down(SPACE, OPTION, false), false), None);
        assert_eq!(judge.judge(down(SPACE, OPTION, true), false), None);
        assert_eq!(judge.judge(Seen::Modifiers(0), false), None);
        assert_eq!(judge.judge(down(SPACE, 0, true), false), None);
    }

    #[test]
    fn the_talk_key_without_its_modifier_is_a_takeover() {
        assert_eq!(judge(0, &[]).judge(PRESS, false), Some(Taken::Person));
        assert_eq!(
            judge(0, &[]).judge(down(SPACE, OPTION | COMMAND, false), false),
            Some(Taken::Person)
        );
        let mut again = judge(0, &[]);
        assert_eq!(again.judge(down(SPACE, OPTION, false), false), None);
        assert_eq!(again.judge(PRESS, false), Some(Taken::Person));
    }

    #[test]
    fn another_key_with_the_talk_modifier_is_a_takeover() {
        for seen in [
            down(BACKSPACE, OPTION, false),
            down(BACKSPACE, OPTION, true),
        ] {
            assert_eq!(
                judge(0, &[]).judge(seen, false),
                Some(Taken::Person),
                "{seen:?}"
            );
        }
    }

    #[test]
    fn the_chord_set_in_settings_is_the_one_kept_out() {
        let held = Modifiers {
            command: false,
            option: false,
            control: true,
            shift: false,
        };
        let talk = Chord::new(held, RETURN);
        let mut set = Judge::new((0.0, 0.0), 0, &[], Some(talk));
        assert_eq!(set.judge(Seen::Modifiers(CONTROL), false), None);
        assert_eq!(set.judge(down(RETURN, CONTROL, false), false), None);
        let mut old = Judge::new((0.0, 0.0), 0, &[], Some(talk));
        assert_eq!(
            old.judge(down(SPACE, OPTION, false), false),
            Some(Taken::Person)
        );
    }

    #[test]
    fn the_pointer_counts_only_past_eight_points() {
        let mut judge = Judge::new((100.0, 100.0), 0, &[], Some(talk()));
        let moved = |x, y| Seen::Moved {
            x,
            y,
            dragging: false,
        };
        assert_eq!(judge.judge(moved(105.0, 106.0), false), None);
        assert_eq!(judge.judge(moved(100.0, 108.0), false), None);
        assert_eq!(
            judge.judge(moved(106.0, 106.0), false),
            Some(Taken::PointerMoved)
        );
    }

    #[test]
    fn a_move_is_said_again_past_the_distance_and_never_swallows_the_click_after_it() {
        let mut judge = judge(0, &[]);
        let moved = |x| Seen::Moved {
            x,
            y: 0.0,
            dragging: false,
        };
        assert_eq!(judge.judge(moved(50.0), false), Some(Taken::PointerMoved));
        assert_eq!(judge.judge(moved(55.0), false), None);
        assert_eq!(judge.judge(moved(60.0), false), Some(Taken::PointerMoved));
        assert_eq!(judge.judge(Seen::ButtonDown, false), Some(Taken::Person));
        assert_eq!(judge.judge(moved(200.0), false), None);
        assert_eq!(judge.judge(PRESS, false), None);
    }

    #[test]
    fn a_held_button_that_moves_is_a_drag_by_the_person() {
        let dragged = Seen::Moved {
            x: 50.0,
            y: 0.0,
            dragging: true,
        };
        assert_eq!(judge(0, &[]).judge(dragged, false), Some(Taken::Person));
        let mut judge = judge(0, &[]);
        assert_eq!(judge.judge(dragged, true), None);
    }

    #[test]
    fn the_person_is_told_once_and_a_switched_off_listener_always() {
        let mut judge = judge(0, &[]);
        assert_eq!(judge.judge(PRESS, false), Some(Taken::Person));
        assert_eq!(judge.judge(Seen::ButtonDown, false), None);
        assert_eq!(
            judge.judge(Seen::ListenerOff, false),
            Some(Taken::ListenerOff)
        );
        assert_eq!(
            judge.judge(Seen::ListenerOff, false),
            Some(Taken::ListenerOff)
        );
    }

    #[test]
    fn a_listener_switched_off_is_always_said() {
        assert_eq!(
            judge(0, &[]).judge(Seen::ListenerOff, true),
            Some(Taken::ListenerOff)
        );
        assert_eq!(judge(0, &[]).judge(Seen::Other, false), None);
    }

    #[test]
    fn secure_typing_is_read_from_the_session_description() {
        let on = r#"{ kCGSSessionOnConsoleKey = 1; kCGSSessionSecureInputPID = 55158; kCGSessionLoginDoneKey = 1; }"#;
        assert_eq!(secure_typing_pid(on), Some(55158));
        assert_eq!(secure_typing_pid("{ kCGSSessionOnConsoleKey = 1; }"), None);
        assert_eq!(
            secure_typing_pid("{ kCGSSessionSecureInputPID = 0; }"),
            None
        );
    }
}
