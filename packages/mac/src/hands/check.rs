use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use dove_agent::ports::ActError;
use dove_contract::live::{ElementSeen, NotSent, Outcome, Refusal, ScreenVersion, Toward};
use dove_contract::run::Target;
use dove_contract::value::{Rect, ShortText};

use crate::elements::press::Told;

/// Points an element may have moved by, from rounding, and still be the one read.
const SLACK: i64 = 2;

/// How closely an element read again must sit where it was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// About the same frame, as for a press or a scroll.
    Placed,
    /// About the same origin, since a field grows as it is written into.
    Origin,
}

/// Whether the element read again now is still the one recorded: there, with the same role and
/// label, where it was.
pub(crate) fn recheck(was: &ElementSeen, now: Option<Target>, fit: Fit) -> Result<(), NotSent> {
    let now = now.ok_or(NotSent::Gone)?;
    let label = now.label.and_then(|label| ShortText::try_from(label).ok());
    if now.role == was.role && label == was.label && near(was.frame, now.bounds, fit) {
        Ok(())
    } else {
        Err(NotSent::Changed)
    }
}

fn near(was: Rect, now: Rect, fit: Fit) -> bool {
    let close = |a: i64, b: i64| (a - b).abs() <= SLACK;
    let origin = close(was.x_pt.into(), now.x_pt.into()) && close(was.y_pt.into(), now.y_pt.into());
    match fit {
        Fit::Origin => origin,
        Fit::Placed => {
            origin
                && close(was.width_pt.into(), now.width_pt.into())
                && close(was.height_pt.into(), now.height_pt.into())
        }
    }
}

/// What a done act gives: the screen it changed is the next version the eyes publish.
pub(crate) fn outcome(result: Result<(), Outcome>, seen: ScreenVersion) -> Outcome {
    match result {
        Ok(()) => Outcome::Done { seen: seen.next() },
        Err(outcome) => outcome,
    }
}

/// How far an act that failed got.
pub(crate) const fn failed(error: ActError) -> Outcome {
    match error {
        ActError::NotAllowed(_) => Outcome::NotSent(NotSent::NotAllowed),
        ActError::Refused => Outcome::Refused(Refusal::NeverTouched),
        ActError::TimedOut => Outcome::NotSent(NotSent::TimedOut),
        ActError::Unanswered => Outcome::Unanswered,
        ActError::Gone => Outcome::NotSent(NotSent::Gone),
        ActError::Ambiguous | ActError::Changed => Outcome::NotSent(NotSent::Changed),
        // The element offers no press: the call named the wrong one, and nothing was sent.
        ActError::NotPressable => Outcome::Invalid,
    }
}

fn untimed(_: &'static str, _: Duration) {}

fn unnoted(_: &str) {}

/// Runs a press or scroll that may move the pointer, which stays the person's while they use it:
/// a step about to move it while `person_active` says so is not sent.
pub(crate) fn by_pointer(
    person_active: impl Fn() -> bool + Send + Sync,
    work: impl FnOnce(&Told<'_>) -> Result<(), ActError>,
) -> Result<(), Outcome> {
    let refused = AtomicBool::new(false);
    let pointer = || {
        let acting = person_active();
        refused.store(acting, Ordering::Relaxed);
        !acting
    };
    let told = Told {
        timing: &untimed,
        note: &unnoted,
        pointer: &pointer,
    };
    work(&told).map_err(|error| {
        if refused.load(Ordering::Relaxed) {
            Outcome::NotSent(NotSent::PersonActing)
        } else {
            failed(error)
        }
    })
}

/// A wheel turn for `points` toward `toward`, up and left positive.
pub(crate) fn wheel(toward: Toward, points: u32) -> Option<(i32, i32)> {
    let points = i32::try_from(points).ok()?;
    match toward {
        Toward::Up => Some((points, 0)),
        Toward::Down => Some((points.checked_neg()?, 0)),
        Toward::Left => Some((0, points)),
        Toward::Right => Some((0, points.checked_neg()?)),
    }
}

#[cfg(test)]
mod tests {
    use dove_agent::ports::ActError;
    use dove_contract::app::Permission;
    use dove_contract::live::{
        ElementId, ElementSeen, NotSent, Outcome, Refusal, ScreenVersion, Toward,
    };
    use dove_contract::run::{Role, Target};
    use dove_contract::value::{Rect, ShortText};

    use crate::elements::press::Told;
    use crate::hands::check::{Fit, by_pointer, failed, outcome, recheck, wheel};

    fn moves(told: &Told<'_>) -> Result<(), ActError> {
        if (told.pointer)() {
            Ok(())
        } else {
            Err(ActError::Changed)
        }
    }

    #[test]
    fn a_step_that_would_move_the_pointer_while_the_person_uses_it_is_not_sent() {
        assert_eq!(
            by_pointer(|| true, moves),
            Err(Outcome::NotSent(NotSent::PersonActing))
        );
        assert_eq!(by_pointer(|| false, moves), Ok(()));
    }

    #[test]
    fn a_step_that_never_reached_the_pointer_fails_for_its_own_reason() {
        assert_eq!(
            by_pointer(|| true, |_| Err(ActError::Gone)),
            Err(Outcome::NotSent(NotSent::Gone))
        );
        let changed = |told: &Told<'_>| {
            (told.pointer)();
            Err(ActError::Changed)
        };
        assert_eq!(
            by_pointer(|| false, changed),
            Err(Outcome::NotSent(NotSent::Changed))
        );
    }

    const FRAME: Rect = Rect {
        x_pt: 100,
        y_pt: 200,
        width_pt: 240,
        height_pt: 28,
    };

    fn was() -> ElementSeen {
        ElementSeen {
            id: ElementId::new(4),
            role: Role::TextField,
            label: ShortText::try_from("Name".to_owned()).ok(),
            frame: FRAME,
            pressable: false,
            focused: false,
            selected: None,
            secret: false,
        }
    }

    fn now(role: Role, label: &str, bounds: Rect) -> Target {
        Target {
            role,
            label: Some(label.to_owned()),
            bounds,
        }
    }

    #[test]
    fn the_same_element_where_it_was_is_acted_on() {
        assert_eq!(
            recheck(
                &was(),
                Some(now(Role::TextField, "Name", FRAME)),
                Fit::Placed
            ),
            Ok(())
        );
        let nudged = Rect {
            x_pt: 101,
            height_pt: 29,
            ..FRAME
        };
        assert_eq!(
            recheck(
                &was(),
                Some(now(Role::TextField, " Name ", nudged)),
                Fit::Placed
            ),
            Ok(())
        );
    }

    #[test]
    fn another_role_label_or_place_is_changed_and_nothing_is_gone() {
        let changed = Err(NotSent::Changed);
        assert_eq!(
            recheck(&was(), Some(now(Role::Button, "Name", FRAME)), Fit::Placed),
            changed
        );
        assert_eq!(
            recheck(
                &was(),
                Some(now(Role::TextField, "Email", FRAME)),
                Fit::Placed
            ),
            changed
        );
        let moved = Rect { y_pt: 260, ..FRAME };
        assert_eq!(
            recheck(
                &was(),
                Some(now(Role::TextField, "Name", moved)),
                Fit::Origin
            ),
            changed
        );
        assert_eq!(recheck(&was(), None, Fit::Placed), Err(NotSent::Gone));
    }

    #[test]
    fn a_field_that_grew_is_still_the_field_to_write_into_but_not_to_press() {
        let grown = Rect {
            height_pt: 90,
            ..FRAME
        };
        assert_eq!(
            recheck(
                &was(),
                Some(now(Role::TextField, "Name", grown)),
                Fit::Origin
            ),
            Ok(())
        );
        assert_eq!(
            recheck(
                &was(),
                Some(now(Role::TextField, "Name", grown)),
                Fit::Placed
            ),
            Err(NotSent::Changed)
        );
    }

    #[test]
    fn a_done_act_waits_for_the_next_screen_and_failures_say_how_far_they_got() {
        let seen = ScreenVersion::NONE.next();
        assert_eq!(outcome(Ok(()), seen), Outcome::Done { seen: seen.next() });
        let gone = Outcome::NotSent(NotSent::Gone);
        assert_eq!(outcome(Err(gone), seen), gone);
        assert_eq!(
            failed(ActError::NotAllowed(Permission::Accessibility)),
            Outcome::NotSent(NotSent::NotAllowed)
        );
        assert_eq!(failed(ActError::Unanswered), Outcome::Unanswered);
        assert_eq!(
            failed(ActError::TimedOut),
            Outcome::NotSent(NotSent::TimedOut)
        );
        assert_eq!(
            failed(ActError::Refused),
            Outcome::Refused(Refusal::NeverTouched)
        );
        assert_eq!(
            failed(ActError::Changed),
            Outcome::NotSent(NotSent::Changed)
        );
        assert_eq!(
            failed(ActError::Ambiguous),
            Outcome::NotSent(NotSent::Changed)
        );
        assert_eq!(failed(ActError::Gone), Outcome::NotSent(NotSent::Gone));
        assert_eq!(failed(ActError::NotPressable), Outcome::Invalid);
    }

    #[test]
    fn each_way_turns_the_wheel_its_own_way() {
        assert_eq!(wheel(Toward::Up, 40), Some((40, 0)));
        assert_eq!(wheel(Toward::Down, 40), Some((-40, 0)));
        assert_eq!(wheel(Toward::Left, 40), Some((0, 40)));
        assert_eq!(wheel(Toward::Right, 40), Some((0, -40)));
        assert_eq!(wheel(Toward::Down, u32::MAX), None);
    }
}
