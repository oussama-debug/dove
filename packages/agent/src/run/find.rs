use std::time::Instant;

use dove_contract::run::Target;
use dove_contract::value::Rect;

use crate::policy::{self, Decision};
use crate::ports::{ActError, Element, InList, ListName, Seen, Text, Toward};
use crate::run::engine::{Cx, Effect, POLL, Run, Trace, UNSTIRRED};
use crate::run::halt::Miss;
use crate::run::step::Stage;

/// A label looked for in one list of the window, a page at a time, because a list shows, and an app
/// may build, only the items in view.
pub(crate) struct Find {
    list: u32,
    toward: Toward,
    /// What the model was shown of the list, so a fresh read is turned only if it is the same list.
    mark: Option<Mark>,
    paging: Paging,
}

impl Find {
    /// `elements` and `names` are what the model was shown.
    pub(crate) fn new(list: u32, toward: Toward, elements: &[Element], names: &[ListName]) -> Self {
        Self {
            list,
            toward,
            mark: Mark::of(list, elements, names),
            paging: Paging::Fresh,
        }
    }

    /// Only the list's own items count: by its number before a page goes out, then by its area.
    fn holds(&self, element: &Element) -> bool {
        match &self.paging {
            Paging::Fresh => in_list(element, self.list),
            Paging::Turned { area, .. } => middle_in(&element.target.bounds, *area),
        }
    }
}

/// A list as the model was shown it: by its name, or else by its first item.
enum Mark {
    Named(Text),
    First(Option<String>, InList),
}

impl Mark {
    fn of(list: u32, elements: &[Element], names: &[ListName]) -> Option<Self> {
        if let Some(named) = names.iter().find(|named| named.list == list) {
            return Some(Self::Named(named.name.clone()));
        }
        elements
            .iter()
            .filter_map(|element| {
                Some((element.place.filter(|place| place.list == list)?, element))
            })
            .min_by_key(|(place, _)| place.item)
            .map(|(place, element)| Self::First(element.target.label.clone(), place))
    }

    /// The fresh read still shows this list under the same number.
    fn kept(&self, list: u32, seen: &Seen) -> bool {
        match self {
            Self::Named(name) => seen
                .lists
                .iter()
                .any(|named| named.list == list && named.name == *name),
            Self::First(label, place) => seen
                .elements
                .iter()
                .any(|element| element.place == Some(*place) && element.target.label == *label),
        }
    }
}

enum Paging {
    Fresh,
    /// `pages` went out over `area`. `before` is what it showed before the latest page and `last`
    /// the latest look since; the list counts as not moved until `still`.
    Turned {
        area: Rect,
        pages: u32,
        before: Vec<Target>,
        last: Option<Vec<Target>>,
        still: Instant,
    },
}

/// What a look at the list decides.
pub(crate) enum Paged {
    /// Nothing is looked for, or the list stopped: the matches decide, as for any label.
    Settled,
    /// The step goes on in this stage.
    Turning(Stage),
    /// The step has ended.
    Ended,
}

impl Run {
    /// A label not in view turns its list a page, then looks until the list stops: a match decides
    /// only on a list at rest, as a press checks its target's place. Only the list's own items match.
    /// Only the end of the list ends it, as not found; the person stops a list that never rests.
    pub(crate) fn sought(
        &mut self,
        find: Option<&mut Find>,
        label: &str,
        seen: &Seen,
        matches: &mut Vec<Element>,
        cx: &mut Cx<'_>,
    ) -> Paged {
        let Some(find) = find else {
            return Paged::Settled;
        };
        matches.retain(|element| find.holds(element));
        let found = !matches.is_empty();
        let now = cx.now.at;
        let Paging::Turned {
            area,
            before,
            last,
            still,
            ..
        } = &mut find.paging
        else {
            return self.start(find, label, seen, found, cx);
        };
        let shown = inside(seen, *area);
        let resting = last.as_ref() == Some(&shown) && (shown != *before || now >= *still);
        cx.out.push(Effect::Trace(Trace::Rest(resting)));
        if !resting {
            *last = Some(shown);
            return Paged::Turning(Stage::Rereading { until: now + POLL });
        }
        if found {
            return Paged::Settled;
        }
        if shown == *before {
            return self.lost(label, cx);
        }
        self.turned(find, label, seen, cx)
    }

    /// The first look checks the list is the one the model was shown, then turns it a page unless
    /// the label is in view or scrolling is off.
    fn start(
        &mut self,
        find: &mut Find,
        label: &str,
        seen: &Seen,
        found: bool,
        cx: &mut Cx<'_>,
    ) -> Paged {
        if !find
            .mark
            .as_ref()
            .is_some_and(|mark| mark.kept(find.list, seen))
        {
            self.halt(Miss::Shifted, cx);
            return Paged::Ended;
        }
        let start = (!found && matches!(policy::scroll(cx.rules), Decision::Go))
            .then(|| span(seen.elements.iter().filter(|e| in_list(e, find.list))))
            .flatten();
        let Some(area) = start else {
            return Paged::Settled;
        };
        find.paging = Paging::Turned {
            area,
            pages: 0,
            before: Vec::new(),
            last: None,
            still: cx.now.at,
        };
        self.turned(find, label, seen, cx)
    }

    /// The look after the page proves where the list went, answered or not.
    pub(crate) fn wheeled(
        &mut self,
        acted: Result<(), ActError>,
        cx: &mut Cx<'_>,
    ) -> Option<Stage> {
        match acted {
            Ok(()) | Err(ActError::Unanswered) => Some(Stage::Rereading {
                until: cx.now.at + POLL,
            }),
            Err(error) => self.act_error(error, cx),
        }
    }

    fn turned(&mut self, find: &mut Find, label: &str, seen: &Seen, cx: &mut Cx<'_>) -> Paged {
        match turn(find, seen, cx) {
            Some(stage) => Paged::Turning(stage),
            None => self.lost(label, cx),
        }
    }

    fn lost(&mut self, label: &str, cx: &mut Cx<'_>) -> Paged {
        self.halt(
            Miss::Nothing(format!("“{label}” did not show in that list")),
            cx,
        );
        Paged::Ended
    }
}

/// Turns the list one page over the middle of its own items, never over a button floating on it or
/// a list inside it, and waits for the wheel's answer; `None` when no item of it is left to turn it by.
fn turn(find: &mut Find, seen: &Seen, cx: &mut Cx<'_>) -> Option<Stage> {
    let Paging::Turned {
        area,
        pages,
        before,
        last,
        still,
    } = &mut find.paging
    else {
        return None;
    };
    let own: Vec<&Element> = seen
        .elements
        .iter()
        .filter(|element| in_list(element, find.list) && middle_in(&element.target.bounds, *area))
        .collect();
    let over = own.get(own.len() / 2)?;
    *before = inside(seen, *area);
    *last = None;
    *still = cx.now.at + UNSTIRRED;
    *pages = pages.saturating_add(1);
    let page = area.height_pt.saturating_mul(9) / 10;
    cx.out.push(Effect::Trace(Trace::Page(*pages)));
    cx.out
        .push(Effect::Wheel((*over).clone(), find.toward, page.max(1)));
    Some(Stage::Paging)
}

fn in_list(element: &Element, list: u32) -> bool {
    element.place.is_some_and(|place| place.list == list)
}

/// What the list shows now: every element whose middle lies in its area, in reading order.
fn inside(seen: &Seen, area: Rect) -> Vec<Target> {
    seen.elements
        .iter()
        .filter(|element| middle_in(&element.target.bounds, area))
        .map(|element| element.target.clone())
        .collect()
}

/// The area the items cover together; `None` for no item.
fn span<'a>(items: impl Iterator<Item = &'a Element>) -> Option<Rect> {
    let edges = items.map(|element| {
        let bounds = element.target.bounds;
        (
            i64::from(bounds.x_pt),
            i64::from(bounds.y_pt),
            i64::from(bounds.x_pt) + i64::from(bounds.width_pt),
            i64::from(bounds.y_pt) + i64::from(bounds.height_pt),
        )
    });
    let (left, top, right, bottom) = edges.reduce(|one, other| {
        (
            one.0.min(other.0),
            one.1.min(other.1),
            one.2.max(other.2),
            one.3.max(other.3),
        )
    })?;
    Some(Rect {
        x_pt: i32::try_from(left).ok()?,
        y_pt: i32::try_from(top).ok()?,
        width_pt: u32::try_from(right - left).ok()?,
        height_pt: u32::try_from(bottom - top).ok()?,
    })
}

fn middle_in(bounds: &Rect, area: Rect) -> bool {
    let middle = |start: i32, length: u32| i64::from(start) + i64::from(length) / 2;
    let within = |start: i32, length: u32, value: i64| {
        value >= i64::from(start) && value < i64::from(start) + i64::from(length)
    };
    within(
        area.x_pt,
        area.width_pt,
        middle(bounds.x_pt, bounds.width_pt),
    ) && within(
        area.y_pt,
        area.height_pt,
        middle(bounds.y_pt, bounds.height_pt),
    )
}
