use std::collections::HashMap;

use axuielement::AXUIElement;
use dove_agent::ports::{ElementKind, ReadError};
use dove_contract::live::{ElementId, ElementSeen};
use dove_contract::value::{ShortText, WindowId};
use dove_eyes::desktop::ReadFailed;

use crate::elements::read::Node;

/// Reads an element may go unseen, as while another window has the keyboard, and keep its id.
const KEEP: u64 = 32;

/// The id of each element by its window and its path in it, kept across reads, so an element keeps
/// its id for as long as it stays in its place.
#[derive(Debug, Default)]
pub(crate) struct Ids {
    known: HashMap<(WindowId, u64), (ElementId, u64)>,
    next: u32,
    reads: u64,
}

impl Ids {
    /// The id of each path in `window`, in order: the one it had, or a new one.
    pub(crate) fn of(
        &mut self,
        window: WindowId,
        paths: impl IntoIterator<Item = u64>,
    ) -> Vec<ElementId> {
        let Self { known, next, reads } = self;
        *reads = reads.saturating_add(1);
        let now = *reads;
        let ids = paths
            .into_iter()
            .map(|path| {
                let (id, seen) = known.entry((window, path)).or_insert_with(|| {
                    *next = next.wrapping_add(1);
                    (ElementId::new(*next), now)
                });
                *seen = now;
                *id
            })
            .collect();
        known.retain(|_, (_, seen)| now.saturating_sub(*seen) < KEEP);
        ids
    }
}

/// What an element shows, for the eyes, and its handle by its id. A secret field carries its name
/// only, never what it holds, which the read never asked.
pub(crate) fn element(id: ElementId, node: Node) -> ((ElementId, AXUIElement), ElementSeen) {
    let seen = ElementSeen {
        id,
        role: node.target.role,
        label: node
            .target
            .label
            .and_then(|label| ShortText::try_from(label).ok()),
        frame: node.target.bounds,
        pressable: node.pressable,
        focused: node.focused,
        selected: node.selected,
        secret: node.kind == ElementKind::Password,
    };
    ((id, node.ax), seen)
}

/// How far a read of the front window got when it failed: only a missing permission fails the
/// whole read. `Ok(false)` when it stopped at the deadline, so more may show; `Ok(true)` when
/// nothing is there to read.
pub(crate) fn stopped(error: ReadError) -> Result<bool, ReadFailed> {
    match error {
        ReadError::NotAllowed(_) => Err(ReadFailed::NotAllowed),
        ReadError::TimedOut => Ok(false),
        ReadError::Gone | ReadError::Refused => Ok(true),
    }
}

#[cfg(test)]
mod tests {
    use axuielement::AXUIElement;
    use dove_agent::ports::{ElementKind, ReadError};
    use dove_contract::app::Permission;
    use dove_contract::live::ElementId;
    use dove_contract::run::{Role, Target};
    use dove_contract::value::{Rect, WindowId};
    use dove_eyes::desktop::ReadFailed;

    use crate::desktop::elements::{Ids, KEEP, element, stopped};
    use crate::elements::read::Node;

    const WINDOW: WindowId = WindowId::new(7);

    #[test]
    fn an_element_keeps_its_id_while_it_stays_in_its_place() {
        let mut ids = Ids::default();
        let first = ids.of(WINDOW, [1, 2, 3]);
        let again = ids.of(WINDOW, [3, 1, 4, 2]);
        assert_eq!(again.first(), first.get(2));
        assert_eq!(again.get(1), first.first());
        assert_eq!(again.get(3), first.get(1));
        let new = again.get(2).copied();
        assert!(new.is_some_and(|new| !first.contains(&new)));
    }

    #[test]
    fn the_same_path_in_another_window_is_another_element() {
        let mut ids = Ids::default();
        let here = ids.of(WINDOW, [1]);
        let there = ids.of(WindowId::new(8), [1]);
        assert_ne!(here, there);
        assert_eq!(ids.of(WINDOW, [1]), here);
    }

    #[test]
    fn an_element_unseen_for_long_gets_a_new_id_when_it_comes_back() {
        let mut ids = Ids::default();
        let was = ids.of(WINDOW, [1]);
        for _ in 1..KEEP {
            ids.of(WINDOW, [2]);
        }
        assert_eq!(ids.of(WINDOW, [1]), was);
        for _ in 0..KEEP {
            ids.of(WINDOW, [2]);
        }
        assert_ne!(ids.of(WINDOW, [1]), was);
    }

    fn node(kind: ElementKind, label: &str) -> Option<Node> {
        Some(Node {
            ax: AXUIElement::system_wide()?,
            target: Target {
                role: Role::TextField,
                label: Some(label.to_owned()),
                bounds: Rect {
                    x_pt: 10,
                    y_pt: 40,
                    width_pt: 200,
                    height_pt: 24,
                },
            },
            window: WINDOW,
            kind,
            around: Vec::new(),
            pressable: false,
            place: None,
            selected: None,
            path: 9,
            focused: true,
        })
    }

    #[test]
    fn a_password_field_is_secret_and_shows_only_its_name() {
        let secret =
            node(ElementKind::Password, "Password").map(|node| element(ElementId::new(1), node).1);
        let seen = secret.as_ref();
        assert_eq!(seen.map(|seen| seen.secret), Some(true));
        assert_eq!(
            seen.and_then(|seen| seen.label.as_ref())
                .map(|label| label.as_str()),
            Some("Password")
        );
        assert_eq!(seen.map(|seen| seen.focused), Some(true));
        let plain = node(ElementKind::Plain, "Name").map(|node| element(ElementId::new(2), node).1);
        assert_eq!(plain.map(|seen| seen.secret), Some(false));
    }

    #[test]
    fn only_a_missing_permission_fails_the_read_of_the_front_window() {
        let off = ReadError::NotAllowed(Permission::Accessibility);
        assert_eq!(stopped(off), Err(ReadFailed::NotAllowed));
        assert_eq!(stopped(ReadError::TimedOut), Ok(false));
        assert_eq!(stopped(ReadError::Gone), Ok(true));
        assert_eq!(stopped(ReadError::Refused), Ok(true));
    }
}
