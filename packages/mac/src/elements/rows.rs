use dove_agent::ports::{ActError, InList, ListName, ReadError, Text};
use dove_contract::run::Role;
use dove_contract::value::{Point, Rect};

use crate::elements::rules::role;

/// The contract's limit on a short text, which a row's label keeps to.
const LABEL_CHARS: usize = 200;
/// How many levels inside a row its texts are looked for.
const ROW_DEPTH: usize = 4;

/// Where an element sits: outside any list, as an item of a list, table or outline, or inside such an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Within {
    Free,
    List,
    Row,
}

/// An element's role, with rows told apart by their own role and by their place. A button, link,
/// field or checkbox keeps its role wherever it is.
pub(crate) fn listed_role(ax_role: &str, subrole: Option<&str>, within: Within) -> Role {
    let own = role(ax_role, subrole);
    if own != Role::Other {
        return own;
    }
    match (ax_role, within) {
        ("AXRow", Within::Free | Within::List) | (_, Within::List) => Role::Row,
        (_, Within::Free | Within::Row) => Role::Other,
    }
}

fn is_list(ax_role: &str) -> bool {
    matches!(ax_role, "AXList" | "AXTable" | "AXOutline")
}

/// Where the children of an element sit.
pub(crate) fn within_children(ax_role: &str, role: Role, within: Within) -> Within {
    if is_list(ax_role) {
        Within::List
    } else if role == Role::Row || (within == Within::Row && role == Role::Other) {
        Within::Row
    } else {
        Within::Free
    }
}

/// A plain element inside a row is part of the row: its text joins the row's label, and it is not
/// listed on its own, so a row and its text are never two matches for one name.
pub(crate) fn part_of_row(role: Role, within: Within) -> bool {
    role == Role::Other && within == Within::Row
}

/// Where an element sits as the walk reaches it: outside every list, as an item of a list, inside
/// an item, whose place it carries, or as the one part of an area that scrolls, which is that area's
/// list when it holds more than one part, with the place it carries if any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Slot {
    #[default]
    Outside,
    Item(u32),
    Inside(InList),
    Scrolls(Option<InList>),
}

/// What the lists need to know of an element: its role, whether it scrolls, and how many parts it
/// shows inside.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Kind<'a> {
    pub(crate) role: &'a str,
    pub(crate) scrolls: bool,
    pub(crate) parts: usize,
}

/// The lists of one window as the walk passes them: how many items each has shown so far, or `None`
/// once an item could not be read, and the names of those that show one.
#[derive(Debug, Default)]
pub(crate) struct Lists {
    shown: Vec<Option<u32>>,
    names: Vec<ListName>,
}

impl Lists {
    /// The place of an element reached at `at`, and where its children sit. Only a shown item takes
    /// a position, named or not; a list gets its number only when it shows, and the nearest list is
    /// the one that counts. A column or a scroll bar is never an item. Whatever its role, an area
    /// that scrolls is a list of its parts; around a single part, that part is, unless it is a
    /// whole page. `name` is asked only of a list that gets a number.
    pub(crate) fn visit(
        &mut self,
        at: Slot,
        kind: Kind<'_>,
        shown: bool,
        name: impl FnOnce() -> Option<String>,
    ) -> (Option<InList>, Slot) {
        let own = match at {
            Slot::Outside => None,
            Slot::Inside(place) => Some(place),
            Slot::Scrolls(place) => place,
            Slot::Item(list) => self
                .count(list)
                .and_then(Option::as_mut)
                .filter(|_| shown && !matches!(kind.role, "AXColumn" | "AXScrollBar"))
                .map(|count| {
                    *count = count.saturating_add(1);
                    InList { list, item: *count }
                }),
        };
        let scrolls =
            (kind.scrolls || matches!(at, Slot::Scrolls(_))) && kind.role != "AXWebArea" && shown;
        if scrolls && kind.parts == 1 && !is_list(kind.role) {
            return (own, Slot::Scrolls(own));
        }
        if (is_list(kind.role) || (scrolls && kind.parts > 1))
            && shown
            && let Ok(list) = u32::try_from(self.shown.len().saturating_add(1))
        {
            self.shown.push(Some(0));
            if let Some(name) = name() {
                self.names.push(ListName {
                    list,
                    name: Text::new(name),
                });
            }
            return (own, Slot::Item(list));
        }
        (own, own.map_or(Slot::Outside, Slot::Inside))
    }

    /// An element reached at `at` could not be read. When it was an item, its list's later items
    /// can no longer be counted, so they take no position: a gap would shift every one after it.
    pub(crate) fn lose(&mut self, at: Slot) {
        if let Slot::Item(list) = at
            && let Some(count) = self.count(list)
        {
            *count = None;
        }
    }

    fn count(&mut self, list: u32) -> Option<&mut Option<u32>> {
        let index = usize::try_from(list.checked_sub(1)?).ok()?;
        self.shown.get_mut(index)
    }

    pub(crate) fn names(self) -> Vec<ListName> {
        self.names
    }
}

/// What an element inside a row gives the row's name. The reader and the check before a press both
/// go by it, in the same reading order, so they give a row the same name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    /// A control, or deeper than names are looked for: neither its text nor its insides.
    Outside,
    /// Its text, but not its insides: they are a list of their own, or too deep.
    Text,
    /// Its text, then its insides.
    TextAndInside,
}

/// `depth` counts from the row's children, which are 1.
pub(crate) fn row_part(ax_role: &str, role: Role, depth: usize) -> Part {
    if role != Role::Other || !(1..=ROW_DEPTH).contains(&depth) {
        Part::Outside
    } else if depth == ROW_DEPTH || is_list(ax_role) {
        Part::Text
    } else {
        Part::TextAndInside
    }
}

/// Once the name is full, nothing more read changes it, so a reader may stop there.
pub(crate) fn full(label: Option<&str>) -> bool {
    label.is_some_and(|label| label.chars().count() >= LABEL_CHARS)
}

/// A row with no name says nothing to the model, so it is not listed; what is inside it is.
pub(crate) fn stays_listed(role: Role, label: Option<&str>) -> bool {
    role != Role::Row || label.is_some()
}

/// A row with no name of its own is named by its texts, in reading order, up to the limit.
pub(crate) fn add_text(label: &mut Option<String>, text: &str) {
    let text = text.trim();
    if text.is_empty() || full(label.as_deref()) {
        return;
    }
    let used = label.as_deref().map_or(0, |label| label.chars().count());
    let joined = label.get_or_insert_with(String::new);
    if used > 0 {
        joined.push(' ');
    }
    let room = LABEL_CHARS.saturating_sub(joined.chars().count());
    joined.extend(text.chars().take(room));
}

/// How a press reaches the element, in order of preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Way {
    /// A press action: the element's own, or that of the part inside it a click would land on.
    Press,
    /// Selecting the row, which the app says it allows.
    Select,
    /// A click at the row's middle, after checking what lies there.
    Pointer,
}

/// A part inside the element being pressed, as the press reads it: how deep, where, and whether it
/// offers a press of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Inner {
    /// Counts from the element's children, which are 1.
    pub(crate) depth: usize,
    pub(crate) bounds: Option<Rect>,
    pub(crate) presses: bool,
}

/// What a press may go to inside an element: plain parts as `row_part` sees them, but never a
/// nested row or a list, nor what is inside them.
pub(crate) fn press_part(ax_role: &str, role: Role, depth: usize) -> Part {
    if ax_role == "AXRow" || is_list(ax_role) {
        Part::Outside
    } else {
        row_part(ax_role, role, depth)
    }
}

/// Where a person's click on the element would land: of `inside`, in reading order with each part's
/// parts right after it, the index of the part to press, or `None` for the element itself.
/// A web engine turns a press into a click on exactly that element, and a click travels out to its
/// parents, never in to its parts, so the part a person's click would land on is pressed.
pub(crate) fn press_target(role: Role, bounds: Rect, inside: &[Inner]) -> Option<usize> {
    let at = middle(bounds)?;
    if let Some(found) = innermost(inside, 0, |part| contains(part, at)) {
        return Some(found);
    }
    if role != Role::Row {
        return None;
    }
    // A row made tall by rows nested in it has its own parts above its middle; a part off to the
    // side, such as a close mark, is never across the middle.
    let first = inside.iter().position(|part| {
        part.presses
            && part
                .bounds
                .is_some_and(|b| spans(b.x_pt, b.width_pt, at.x_pt))
    })?;
    let (depth, own_middle) = inside
        .get(first)
        .map(|part| (part.depth, part.bounds.and_then(middle)))?;
    let end = inside
        .iter()
        .skip(first + 1)
        .position(|part| part.depth <= depth)
        .map_or(inside.len(), |after| first + 1 + after);
    let deeper = inside.get(first + 1..end).unwrap_or_default();
    Some(
        own_middle
            .and_then(|at| innermost(deeper, first + 1, |part| contains(part, at)))
            .unwrap_or(first),
    )
}

/// Of the pressable parts that `fits`, the deepest, the first of them on a tie; `offset` is where
/// `parts` start among all.
fn innermost(parts: &[Inner], offset: usize, fits: impl Fn(&Inner) -> bool) -> Option<usize> {
    parts
        .iter()
        .enumerate()
        .filter(|(_, part)| part.presses && fits(part))
        .fold(
            None,
            |best: Option<(usize, usize)>, (at, part)| match best {
                Some((_, depth)) if depth >= part.depth => best,
                _ => Some((at, part.depth)),
            },
        )
        .map(|(at, _)| offset + at)
}

fn contains(part: &Inner, at: Point) -> bool {
    part.bounds
        .is_some_and(|b| spans(b.x_pt, b.width_pt, at.x_pt) && spans(b.y_pt, b.height_pt, at.y_pt))
}

fn spans(start: i32, length: u32, point: i32) -> bool {
    i64::from(start) <= i64::from(point) && i64::from(point) < i64::from(start) + i64::from(length)
}

pub(crate) fn way(
    role: Role,
    offers_press: bool,
    selectable: bool,
    inner_press: bool,
) -> Option<Way> {
    if offers_press {
        Some(Way::Press)
    } else if role != Role::Row {
        None
    } else if selectable {
        Some(Way::Select)
    } else if inner_press {
        Some(Way::Press)
    } else {
        Some(Way::Pointer)
    }
}

/// After selecting a row, what it reads as now. Selected: done. Not selected: the selection had no
/// effect, as some apps say it can be set and change nothing, so the pointer is tried. Not read: it
/// was sent and may have taken effect, so nothing more is tried.
pub(crate) fn selection_took(read_back: Result<Option<bool>, ReadError>) -> Result<bool, ActError> {
    read_back
        .map(|selected| selected == Some(true))
        .map_err(|_| ActError::Unanswered)
}

/// What a hit test found: the role and bounds of it and of its parents, nearest first.
pub(crate) type Path = Vec<(Role, Rect)>;

/// The middle of a row, where a click on it lands.
pub(crate) fn middle(bounds: Rect) -> Option<Point> {
    let half = |length: u32| i32::try_from(length / 2).ok();
    Some(Point {
        x_pt: bounds.x_pt.checked_add(half(bounds.width_pt)?)?,
        y_pt: bounds.y_pt.checked_add(half(bounds.height_pt)?)?,
    })
}

/// A click at a row's middle goes only onto that row or a plain part of it: never onto something
/// over it, and never onto a control inside it, which would act instead of the row.
/// `path` is the role and bounds of what the hit test found, then of its parents, nearest first;
/// `row` is the row's bounds, checked just before.
pub(crate) fn may_click_row(path: &[(Role, Rect)], row: Rect) -> Result<(), ActError> {
    for &(role, bounds) in path {
        if !matches!(role, Role::Other | Role::Row) {
            return Err(ActError::NotPressable);
        }
        if bounds == row {
            return Ok(());
        }
    }
    Err(ActError::Changed)
}

#[cfg(test)]
mod tests {
    use dove_agent::ports::{ActError, InList, ReadError};
    use dove_contract::run::Role;
    use dove_contract::value::Rect;

    use dove_contract::value::Point;

    use crate::elements::rows::{
        Inner, Kind, LABEL_CHARS, Lists, Part, ROW_DEPTH, Slot, Way, Within, add_text, full,
        listed_role, may_click_row, middle, part_of_row, press_part, press_target, row_part,
        selection_took, stays_listed, way, within_children,
    };

    #[test]
    fn rows_cells_and_tree_items_are_rows_by_their_own_role() {
        assert_eq!(listed_role("AXRow", None, Within::Free), Role::Row);
        assert_eq!(
            listed_role("AXRow", Some("AXOutlineRow"), Within::List),
            Role::Row
        );
        assert_eq!(listed_role("AXCell", None, Within::List), Role::Row);
    }

    #[test]
    fn a_plain_item_of_a_list_is_a_row_by_its_place() {
        assert_eq!(listed_role("AXGroup", None, Within::List), Role::Row);
        assert_eq!(listed_role("AXStaticText", None, Within::List), Role::Row);
        assert_eq!(listed_role("AXGroup", None, Within::Free), Role::Other);
    }

    #[test]
    fn a_control_keeps_its_role_in_a_list_or_a_row() {
        assert_eq!(listed_role("AXButton", None, Within::List), Role::Button);
        assert_eq!(listed_role("AXCheckBox", None, Within::Row), Role::Checkbox);
        assert_eq!(listed_role("AXLink", None, Within::Row), Role::Link);
        assert_eq!(
            listed_role("AXTextField", None, Within::Row),
            Role::TextField
        );
    }

    #[test]
    fn nothing_inside_a_row_is_a_second_row() {
        assert_eq!(listed_role("AXCell", None, Within::Row), Role::Other);
        assert_eq!(listed_role("AXRow", None, Within::Row), Role::Other);
        assert_eq!(listed_role("AXCell", None, Within::Free), Role::Other);
    }

    #[test]
    fn only_the_direct_items_of_a_list_sit_in_it() {
        assert_eq!(
            within_children("AXTable", Role::Other, Within::Free),
            Within::List
        );
        assert_eq!(
            within_children("AXOutline", Role::Other, Within::Row),
            Within::List
        );
        assert_eq!(
            within_children("AXList", Role::Other, Within::Free),
            Within::List
        );
        assert_eq!(
            within_children("AXRow", Role::Row, Within::List),
            Within::Row
        );
        assert_eq!(
            within_children("AXCell", Role::Other, Within::Row),
            Within::Row
        );
        assert_eq!(
            within_children("AXButton", Role::Button, Within::List),
            Within::Free
        );
        assert_eq!(
            within_children("AXGroup", Role::Other, Within::Free),
            Within::Free
        );
    }

    #[test]
    fn only_plain_parts_of_a_row_join_it() {
        assert!(part_of_row(Role::Other, Within::Row));
        assert!(!part_of_row(Role::Button, Within::Row));
        assert!(!part_of_row(Role::Other, Within::List));
        assert!(!part_of_row(Role::Other, Within::Free));
    }

    #[test]
    fn a_row_is_named_by_its_texts_in_order_up_to_the_limit() {
        let mut label = None;
        add_text(&mut label, "  Inbox ");
        add_text(&mut label, "");
        add_text(&mut label, "12");
        assert_eq!(label.as_deref(), Some("Inbox 12"));
        let mut long = None;
        add_text(&mut long, &"é".repeat(150));
        add_text(&mut long, &"a".repeat(150));
        assert_eq!(
            long.as_deref().map(|text| text.chars().count()),
            Some(LABEL_CHARS)
        );
        add_text(&mut long, "more");
        assert_eq!(
            long.as_deref().map(|text| text.chars().count()),
            Some(LABEL_CHARS)
        );
    }

    #[test]
    fn a_row_is_pressed_then_selected_then_pressed_inside_then_clicked() {
        assert_eq!(way(Role::Row, true, true, false), Some(Way::Press));
        assert_eq!(way(Role::Row, true, false, true), Some(Way::Press));
        assert_eq!(way(Role::Row, false, true, true), Some(Way::Select));
        assert_eq!(way(Role::Row, false, false, true), Some(Way::Press));
        assert_eq!(way(Role::Row, false, false, false), Some(Way::Pointer));
        assert_eq!(way(Role::Button, true, false, false), Some(Way::Press));
        assert_eq!(way(Role::Button, false, true, false), None);
        assert_eq!(way(Role::Other, false, false, false), None);
    }

    fn part(
        depth: usize,
        (x_pt, y_pt, width_pt, height_pt): (i32, i32, u32, u32),
        presses: bool,
    ) -> Inner {
        Inner {
            depth,
            bounds: Some(Rect {
                x_pt,
                y_pt,
                width_pt,
                height_pt,
            }),
            presses,
        }
    }

    const ROW: Rect = Rect {
        x_pt: 0,
        y_pt: 0,
        width_pt: 300,
        height_pt: 40,
    };

    #[test]
    fn a_press_goes_to_the_innermost_pressable_part_under_the_middle() {
        let group = part(1, (0, 0, 300, 40), true);
        assert_eq!(press_target(Role::Row, ROW, &[group]), Some(0));
        let text = part(2, (10, 10, 200, 20), true);
        assert_eq!(press_target(Role::Row, ROW, &[group, text]), Some(1));
        assert_eq!(press_target(Role::Link, ROW, &[group, text]), Some(1));
        let quiet = part(2, (10, 10, 200, 20), false);
        assert_eq!(press_target(Role::Row, ROW, &[group, quiet]), Some(0));
    }

    #[test]
    fn a_press_never_goes_into_a_control_a_nested_row_or_a_list() {
        assert_eq!(press_part("AXButton", Role::Button, 1), Part::Outside);
        assert_eq!(press_part("AXLink", Role::Link, 2), Part::Outside);
        assert_eq!(press_part("AXRow", Role::Other, 1), Part::Outside);
        assert_eq!(press_part("AXList", Role::Other, 1), Part::Outside);
        assert_eq!(press_part("AXOutline", Role::Other, 2), Part::Outside);
        assert_eq!(press_part("AXGroup", Role::Other, 1), Part::TextAndInside);
        assert_eq!(press_part("AXGroup", Role::Other, ROW_DEPTH), Part::Text);
        assert_eq!(
            press_part("AXGroup", Role::Other, ROW_DEPTH + 1),
            Part::Outside
        );
    }

    #[test]
    fn a_pressable_part_off_the_middle_is_never_pressed() {
        let close = part(1, (280, 12, 16, 16), true);
        assert_eq!(press_target(Role::Row, ROW, &[close]), None);
        assert_eq!(press_target(Role::Tab, ROW, &[close]), None);
        let label = part(1, (0, 0, 300, 40), true);
        assert_eq!(press_target(Role::Row, ROW, &[close, label]), Some(1));
    }

    #[test]
    fn a_tall_row_is_pressed_on_its_first_pressable_part_across_its_middle() {
        let tall = Rect {
            height_pt: 200,
            ..ROW
        };
        let label = part(1, (0, 0, 300, 30), true);
        let text = part(2, (100, 5, 100, 20), true);
        let close = part(1, (280, 5, 16, 16), true);
        assert_eq!(
            press_target(Role::Row, tall, &[close, label, text]),
            Some(2)
        );
        assert_eq!(press_target(Role::Row, tall, &[label]), Some(0));
        assert_eq!(press_target(Role::Link, tall, &[label]), None);
    }

    #[test]
    fn a_native_row_with_no_press_inside_is_pressed_as_before() {
        let cell = part(1, (0, 0, 300, 40), false);
        let text = part(2, (10, 10, 200, 20), false);
        assert_eq!(press_target(Role::Row, ROW, &[cell, text]), None);
        assert_eq!(press_target(Role::Row, ROW, &[]), None);
        assert_eq!(way(Role::Row, false, true, false), Some(Way::Select));
        assert_eq!(way(Role::Row, false, false, false), Some(Way::Pointer));
    }

    fn at(x_pt: i32, width_pt: u32) -> Rect {
        Rect {
            x_pt,
            y_pt: 100,
            width_pt,
            height_pt: 24,
        }
    }

    #[test]
    fn a_click_lands_on_the_row_itself_or_a_plain_part_of_it() {
        let row = at(0, 300);
        assert_eq!(may_click_row(&[(Role::Other, row)], row), Ok(()));
        let text = (Role::Other, at(20, 60));
        let cell = (Role::Other, at(0, 200));
        assert_eq!(
            may_click_row(&[text, cell, (Role::Other, row)], row),
            Ok(())
        );
    }

    #[test]
    fn a_click_never_lands_on_something_over_the_row() {
        let row = at(0, 300);
        assert_eq!(
            may_click_row(&[(Role::Other, at(0, 299))], row),
            Err(ActError::Changed)
        );
        assert_eq!(may_click_row(&[], row), Err(ActError::Changed));
        assert_eq!(
            may_click_row(&[(Role::Other, at(40, 300))], row),
            Err(ActError::Changed)
        );
    }

    #[test]
    fn a_click_never_lands_on_a_control_inside_the_row() {
        let row = at(0, 300);
        let flag = (Role::Checkbox, at(140, 20));
        assert_eq!(
            may_click_row(&[flag, (Role::Other, row)], row),
            Err(ActError::NotPressable)
        );
    }

    #[test]
    fn a_click_on_a_row_lands_in_its_middle() {
        assert_eq!(
            middle(at(-40, 300)),
            Some(Point {
                x_pt: 110,
                y_pt: 112
            })
        );
        let far = Rect {
            x_pt: i32::MAX,
            ..at(0, 300)
        };
        assert_eq!(middle(far), None);
    }

    #[test]
    fn a_rows_name_comes_from_its_plain_parts_down_to_a_depth() {
        assert_eq!(
            row_part("AXStaticText", Role::Other, 1),
            Part::TextAndInside
        );
        assert_eq!(
            row_part("AXCell", Role::Other, ROW_DEPTH - 1),
            Part::TextAndInside
        );
        assert_eq!(row_part("AXGroup", Role::Other, ROW_DEPTH), Part::Text);
        assert_eq!(
            row_part("AXGroup", Role::Other, ROW_DEPTH + 1),
            Part::Outside
        );
        assert_eq!(row_part("AXButton", Role::Button, 1), Part::Outside);
        assert_eq!(row_part("AXCheckBox", Role::Checkbox, 2), Part::Outside);
        assert_eq!(row_part("AXList", Role::Other, 1), Part::Text);
        assert_eq!(row_part("AXOutline", Role::Other, 2), Part::Text);
    }

    #[test]
    fn a_full_name_stays_the_same_so_reading_may_stop_there() {
        let mut label = None;
        assert!(!full(label.as_deref()));
        add_text(&mut label, &"a".repeat(LABEL_CHARS));
        assert!(full(label.as_deref()));
        let before = label.clone();
        add_text(&mut label, "more");
        assert_eq!(label, before);
        assert!(!full(Some("Inbox")));
    }

    #[test]
    fn a_row_with_no_name_is_not_listed() {
        assert!(!stays_listed(Role::Row, None));
        assert!(stays_listed(Role::Row, Some("Inbox")));
        assert!(stays_listed(Role::Link, None));
        assert!(stays_listed(Role::Button, None));
    }

    #[test]
    fn a_selection_counts_only_when_it_reads_back_as_selected() {
        assert_eq!(selection_took(Ok(Some(true))), Ok(true));
        assert_eq!(selection_took(Ok(Some(false))), Ok(false));
        assert_eq!(selection_took(Ok(None)), Ok(false));
        assert_eq!(
            selection_took(Err(ReadError::TimedOut)),
            Err(ActError::Unanswered)
        );
        assert_eq!(
            selection_took(Err(ReadError::Gone)),
            Err(ActError::Unanswered)
        );
    }

    fn place(list: u32, item: u32) -> InList {
        InList { list, item }
    }

    fn visit(lists: &mut Lists, at: Slot, ax_role: &str, shown: bool) -> (Option<InList>, Slot) {
        let kind = Kind {
            role: ax_role,
            scrolls: false,
            parts: 0,
        };
        lists.visit(at, kind, shown, || None)
    }

    /// An element with `parts` shown inside it, that scrolls when `scrolls`.
    fn holding(
        lists: &mut Lists,
        at: Slot,
        ax_role: &str,
        scrolls: bool,
        parts: usize,
    ) -> (Option<InList>, Slot) {
        let kind = Kind {
            role: ax_role,
            scrolls,
            parts,
        };
        lists.visit(at, kind, true, || None)
    }

    #[test]
    fn a_scrolling_group_with_no_list_role_numbers_its_parts_and_its_bar_takes_none() {
        let mut lists = Lists::default();
        let (_, items) = holding(&mut lists, Slot::Outside, "AXGroup", true, 3);
        assert_eq!(items, Slot::Item(1));
        assert_eq!(
            visit(&mut lists, items, "AXLink", true).0,
            Some(place(1, 1))
        );
        assert_eq!(visit(&mut lists, items, "AXScrollBar", true).0, None);
        assert_eq!(
            visit(&mut lists, items, "AXLink", true).0,
            Some(place(1, 2))
        );
    }

    #[test]
    fn a_scroll_area_around_one_part_makes_that_part_the_list() {
        let mut lists = Lists::default();
        let (_, wrapped) = holding(&mut lists, Slot::Outside, "AXScrollArea", true, 1);
        assert_eq!(wrapped, Slot::Scrolls(None));
        let (_, items) = holding(&mut lists, wrapped, "AXGroup", false, 4);
        assert_eq!(items, Slot::Item(1));
        assert_eq!(
            visit(&mut lists, items, "AXGroup", true).0,
            Some(place(1, 1))
        );
    }

    #[test]
    fn a_page_or_a_part_that_does_not_scroll_is_never_a_list() {
        let mut lists = Lists::default();
        let (_, wrapped) = holding(&mut lists, Slot::Outside, "AXScrollArea", true, 1);
        let (_, page) = holding(&mut lists, wrapped, "AXWebArea", false, 9);
        assert_eq!(page, Slot::Outside);
        assert_eq!(
            holding(&mut lists, Slot::Outside, "AXGroup", false, 9).1,
            Slot::Outside
        );
        let (_, table) = holding(&mut lists, wrapped, "AXTable", false, 1);
        assert_eq!(table, Slot::Item(1), "a list inside counts as itself");
    }

    #[test]
    fn items_take_positions_in_reading_order_in_each_list() {
        let mut lists = Lists::default();
        let (none, first) = visit(&mut lists, Slot::Outside, "AXList", true);
        assert_eq!(none, None);
        assert_eq!(
            visit(&mut lists, first, "AXGroup", true).0,
            Some(place(1, 1))
        );
        assert_eq!(
            visit(&mut lists, first, "AXGroup", true).0,
            Some(place(1, 2))
        );
        let (_, second) = visit(&mut lists, Slot::Outside, "AXTable", true);
        assert_eq!(
            visit(&mut lists, second, "AXRow", true).0,
            Some(place(2, 1))
        );
        assert_eq!(
            visit(&mut lists, first, "AXGroup", true).0,
            Some(place(1, 3))
        );
    }

    #[test]
    fn an_item_or_a_list_out_of_view_takes_no_number() {
        let mut lists = Lists::default();
        assert_eq!(
            visit(&mut lists, Slot::Outside, "AXList", false),
            (None, Slot::Outside)
        );
        let (_, items) = visit(&mut lists, Slot::Outside, "AXOutline", true);
        assert_eq!(items, Slot::Item(1));
        assert_eq!(
            visit(&mut lists, items, "AXRow", false),
            (None, Slot::Outside)
        );
        assert_eq!(visit(&mut lists, items, "AXRow", true).0, Some(place(1, 1)));
    }

    #[test]
    fn what_is_inside_an_item_carries_its_place_and_a_nearer_list_wins() {
        let mut lists = Lists::default();
        let (_, items) = visit(&mut lists, Slot::Outside, "AXList", true);
        visit(&mut lists, items, "AXGroup", true);
        let (second, inside) = visit(&mut lists, items, "AXGroup", true);
        assert_eq!(second, Some(place(1, 2)));
        assert_eq!(
            visit(&mut lists, inside, "AXButton", true),
            (second, inside)
        );
        let (own, nested) = visit(&mut lists, inside, "AXList", true);
        assert_eq!(own, second);
        assert_eq!(
            visit(&mut lists, nested, "AXGroup", true).0,
            Some(place(2, 1))
        );
    }

    #[test]
    fn only_a_numbered_list_that_shows_a_name_is_named() {
        let mut lists = Lists::default();
        let kind = |role| Kind {
            role,
            scrolls: false,
            parts: 0,
        };
        lists.visit(Slot::Outside, kind("AXList"), true, || {
            Some("Inbox".to_owned())
        });
        lists.visit(Slot::Outside, kind("AXList"), true, || None);
        lists.visit(Slot::Outside, kind("AXList"), false, || {
            Some("Hidden".to_owned())
        });
        lists.visit(Slot::Outside, kind("AXGroup"), true, || {
            Some("Not a list".to_owned())
        });
        lists.visit(Slot::Outside, kind("AXTable"), true, || {
            Some("Files".to_owned())
        });
        let names: Vec<(u32, String)> = lists
            .names()
            .into_iter()
            .map(|named| (named.list, named.name.as_str().to_owned()))
            .collect();
        assert_eq!(names, [(1, "Inbox".to_owned()), (3, "Files".to_owned())]);
    }

    #[test]
    fn an_item_that_cannot_be_read_ends_its_lists_count_and_no_other() {
        let mut lists = Lists::default();
        let (_, first) = visit(&mut lists, Slot::Outside, "AXList", true);
        let (_, second) = visit(&mut lists, Slot::Outside, "AXList", true);
        assert_eq!(
            visit(&mut lists, first, "AXGroup", true).0,
            Some(place(1, 1))
        );
        lists.lose(first);
        assert_eq!(
            visit(&mut lists, first, "AXGroup", true),
            (None, Slot::Outside)
        );
        assert_eq!(
            visit(&mut lists, second, "AXGroup", true).0,
            Some(place(2, 1))
        );
        lists.lose(Slot::Inside(place(2, 1)));
        assert_eq!(
            visit(&mut lists, second, "AXGroup", true).0,
            Some(place(2, 2))
        );
    }

    #[test]
    fn a_column_or_a_list_number_out_of_range_takes_no_position() {
        let mut lists = Lists::default();
        let (_, table) = visit(&mut lists, Slot::Outside, "AXTable", true);
        assert_eq!(
            visit(&mut lists, table, "AXColumn", true),
            (None, Slot::Outside)
        );
        assert_eq!(visit(&mut lists, table, "AXRow", true).0, Some(place(1, 1)));
        assert_eq!(visit(&mut lists, Slot::Item(0), "AXRow", true).0, None);
        assert_eq!(visit(&mut lists, Slot::Item(9), "AXRow", true).0, None);
    }
}
