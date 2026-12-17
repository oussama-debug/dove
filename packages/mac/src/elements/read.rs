use std::time::Instant;

use axuielement::{AXCopyMultipleAttributeOptions, AXError, AXUIElement, AXValue};
use dove_agent::ports::{ElementKind, InList, ListName, ReadError};
use dove_contract::run::{Role, Target};
use dove_contract::value::{Point, Rect, WindowId};

use crate::apps::rules::is_terminal;
use crate::elements::page::Shows;
use crate::elements::rows::{
    Inner, Kind, Lists, Part, Path, Slot, Within, add_text, full, listed_role, part_of_row,
    press_part, row_part, stays_listed, within_children,
};
use crate::elements::rules::{
    During, Frame, Holder, Sizeless, Trail, absent_is_none, around, call_timeout, clips,
    container_asks, during, held, keyboard_at, kind, label, listed_actions, menus_around,
    no_value_is_none, offers_press, read_error, role, selection, shown_children, shows_value,
    window_id, worth_listing,
};
use crate::input::keys::{Bar, Place};
use crate::pointer::rules::hit_point;

/// One read asks about at most this many elements; a window with more is cut, never waited on.
const MOST_ELEMENTS: usize = 3000;
const DEEPEST: usize = 64;
const MENU_DEPTH: usize = 3;
/// How far up from what a click would hit its row is looked for.
const PATH_DEPTH: usize = 12;
/// What a parent is asked on the climb from a field to its window.
const CLIMB: [&str; 3] = ["AXRole", "AXSubrole", "AXParent"];
/// Everything asked of every element, in one call: then its children and what says it scrolls.
/// What only lists and areas that scroll answer is asked of those alone, as it costs some apps
/// more than all the rest.
const ASKED: [&str; 11] = [
    "AXRole",
    "AXSubrole",
    "AXTitle",
    "AXDescription",
    "AXPlaceholderValue",
    "AXPosition",
    "AXSize",
    "AXSelected",
    "AXChildren",
    "AXVerticalScrollBar",
    "AXFocused",
];

/// One element as read now, with the handle to ask it again.
pub(crate) struct Node {
    pub(crate) ax: AXUIElement,
    pub(crate) target: Target,
    pub(crate) window: WindowId,
    pub(crate) kind: ElementKind,
    pub(crate) around: Vec<String>,
    pub(crate) pressable: bool,
    pub(crate) place: Option<InList>,
    pub(crate) selected: Option<bool>,
    /// Where it sits in its window, the same for as long as it stays there.
    pub(crate) path: u64,
    pub(crate) focused: bool,
}

struct Attributes {
    role: String,
    subrole: Option<String>,
    title: Option<String>,
    description: Option<String>,
    placeholder: Option<String>,
    frame: Option<Frame>,
    selected: Option<bool>,
    focused: Option<bool>,
    children: Vec<AXUIElement>,
    /// A scroll area, or an element that offers a vertical scroll bar.
    scrolls: bool,
    /// The parts it shows inside: a scroll area's contents, without its bars, or its children.
    parts: usize,
}

impl Attributes {
    fn holds(&self) -> Kind<'_> {
        Kind {
            role: &self.role,
            scrolls: self.scrolls,
            parts: self.parts,
        }
    }

    /// The name the element shows by itself, as a list does.
    fn name(&self) -> Option<String> {
        label([
            self.title.as_deref(),
            self.description.as_deref(),
            None,
            None,
        ])
    }
}

/// One question to another app, bounded by the time left before `by`.
pub(crate) fn ask<T>(
    ax: &AXUIElement,
    by: Instant,
    call: impl FnOnce(&AXUIElement) -> Result<T, AXError>,
) -> Result<T, ReadError> {
    answer(ax, by, |ax| call(ax).map_err(|error| read_error(&error)))
}

fn answer<T>(
    ax: &AXUIElement,
    by: Instant,
    call: impl FnOnce(&AXUIElement) -> Result<T, ReadError>,
) -> Result<T, ReadError> {
    let seconds = call_timeout(by, Instant::now()).ok_or(ReadError::TimedOut)?;
    ax.set_timeout(seconds)
        .map_err(|error| read_error(&error))?;
    call(ax)
}

pub(crate) fn actions(ax: &AXUIElement, by: Instant) -> Result<Vec<String>, ReadError> {
    answer(ax, by, |ax| listed_actions(ax.action_names()))
}

fn attributes(ax: &AXUIElement, by: Instant) -> Result<Attributes, ReadError> {
    let values = ask(ax, by, |ax| {
        ax.copy_multiple_attribute_values(&ASKED, AXCopyMultipleAttributeOptions::NONE)
    })?;
    let [
        role,
        subrole,
        title,
        description,
        placeholder,
        position,
        size,
        selected,
        children,
        bar,
        focused,
    ] = <[AXValue; 11]>::try_from(values).map_err(|_| ReadError::Gone)?;
    let role = role.as_string().unwrap_or_default();
    let scrolls = role == "AXScrollArea" || bar.as_element().is_some();
    let all = elements_in(&children).unwrap_or_default();
    let (children, parts) = shown_parts(ax, &role, scrolls, all, by)?;
    Ok(Attributes {
        scrolls,
        parts,
        subrole: subrole.as_string(),
        title: title.as_string(),
        description: description.as_string(),
        placeholder: placeholder.as_string(),
        frame: frame(&position, &size),
        selected: selected.as_bool(),
        focused: focused.as_bool(),
        children,
        role,
    })
}

/// The children a list or table shows, and the parts an area that scrolls holds, in one more call
/// made only for those.
fn shown_parts(
    ax: &AXUIElement,
    ax_role: &str,
    scrolls: bool,
    all: Vec<AXUIElement>,
    by: Instant,
) -> Result<(Vec<AXUIElement>, usize), ReadError> {
    let (visible, contents) = container_asks(ax_role, scrolls);
    let asked: Vec<&str> = visible.into_iter().chain(contents).collect();
    if asked.is_empty() {
        let parts = all.len();
        return Ok((all, parts));
    }
    let values = ask(ax, by, |ax| {
        ax.copy_multiple_attribute_values(&asked, AXCopyMultipleAttributeOptions::NONE)
    })?;
    let mut answers = values.iter().map(elements_in);
    let shown = visible.and_then(|_| answers.next().flatten());
    let held = contents.and_then(|_| answers.next().flatten());
    let children = shown_children(shown, all);
    let parts = held.map_or(children.len(), |held| held.len());
    Ok((children, parts))
}

fn elements_in(value: &AXValue) -> Option<Vec<AXUIElement>> {
    value
        .as_array()
        .map(|values| values.iter().filter_map(AXValue::as_element).collect())
}

fn frame(position: &AXValue, size: &AXValue) -> Option<Frame> {
    position
        .as_point()
        .zip(size.as_size())
        .map(|(point, size)| Frame {
            x: point.x,
            y: point.y,
            width: size.width,
            height: size.height,
        })
}

pub(crate) fn elements(
    ax: &AXUIElement,
    attribute: &str,
    by: Instant,
) -> Result<Vec<AXUIElement>, ReadError> {
    let value = ask(ax, by, |ax| ax.attribute(attribute))?;
    Ok(value
        .and_then(|value| value.as_array())
        .unwrap_or_default()
        .iter()
        .filter_map(AXValue::as_element)
        .collect())
}

/// One call for each listed element: its list of actions.
fn pressable(ax: &AXUIElement, by: Instant) -> Result<bool, ReadError> {
    let actions = skip_gone(actions(ax, by))?;
    Ok(actions.is_some_and(|names| offers_press(&names)))
}

/// A read stops at the deadline or when access is refused; an element that vanished mid-read is skipped.
fn skip_gone<T>(result: Result<T, ReadError>) -> Result<Option<T>, ReadError> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(ReadError::Gone) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The window's id, and its frame as the clip for everything in it.
pub(crate) fn window_of(
    window: &AXUIElement,
    pid: i32,
    by: Instant,
) -> Result<(WindowId, Option<Frame>), ReadError> {
    let top = attributes(window, by)?;
    Ok((window_id(pid, top.title.as_deref(), top.frame), top.frame))
}

/// The app's front window: the one with the keyboard, or else its main window.
pub(crate) fn window_in_front(
    app: &AXUIElement,
    by: Instant,
) -> Result<Option<AXUIElement>, ReadError> {
    match ask(app, by, |app| app.element_attribute("AXFocusedWindow"))? {
        Some(window) => Ok(Some(window)),
        None => ask(app, by, |app| app.element_attribute("AXMainWindow")),
    }
}

/// What one read found, and whether it stopped at a limit before the end.
pub(crate) struct Read {
    pub(crate) nodes: Vec<Node>,
    pub(crate) cut: bool,
    /// The lists of the window that show a name.
    pub(crate) lists: Vec<ListName>,
}

const NOTHING: Read = Read {
    nodes: Vec::new(),
    cut: false,
    lists: Vec::new(),
};

/// The visible elements of the app's front window, in reading order.
pub(crate) fn front_window(
    app: &AXUIElement,
    bundle: &str,
    pid: i32,
    by: Instant,
) -> Result<Read, ReadError> {
    let Some(window) = window_in_front(app, by)? else {
        return Ok(NOTHING);
    };
    let (id, frame) = window_of(&window, pid, by)?;
    let Some(clip) = frame else {
        return Ok(NOTHING);
    };
    inside_window(&window, (id, clip, Sizeless::Entered), bundle, by)
}

/// The visible elements of `window`, known as `id` and clipped to its frame, in reading order,
/// entering elements with no size by `sizeless`.
pub(crate) fn inside_window(
    window: &AXUIElement,
    (id, clip, sizeless): (WindowId, Frame, Sizeless),
    bundle: &str,
    by: Instant,
) -> Result<Read, ReadError> {
    let stack: Vec<Visit> = match during(elements(window, "AXChildren", by))? {
        During::Found(children) => children
            .into_iter()
            .enumerate()
            .rev()
            .map(|(index, child)| (child, clip, 1, At::default(), None, Trail::top(index)))
            .collect(),
        During::Skip => Vec::new(),
        During::Stop => {
            return Ok(Read {
                cut: true,
                ..NOTHING
            });
        }
    };
    walk(stack, (id, sizeless, bundle, by))
}

/// Where an element sits: in a row or list, what holds it, and the list item it belongs to.
#[derive(Clone, Copy)]
struct At {
    within: Within,
    holder: Holder,
    slot: Slot,
}

impl At {
    /// Where the children of an element seen with `role` sit, `slot` being their list item.
    fn inside(self, seen: &Attributes, role: Role, slot: Slot) -> Self {
        Self {
            within: within_children(&seen.role, role, self.within),
            holder: self.holder.with(&seen.role, seen.subrole.as_deref()),
            slot,
        }
    }
}

impl Default for At {
    fn default() -> Self {
        Self {
            within: Within::Free,
            holder: Holder::default(),
            slot: Slot::Outside,
        }
    }
}

/// For a part of a row still being named: that row's place in what was found and how deep inside it
/// the part is.
type Naming = Option<(usize, usize)>;

/// An element to visit: its clip, its depth, where it sits, the row it goes on naming, and its
/// place among its parent's children.
type Visit = (AXUIElement, Frame, usize, At, Naming, Trail);

/// The window a walk reads, how it treats elements with no size, the app's bundle and the deadline.
type Reading<'a> = (WindowId, Sizeless, &'a str, Instant);

/// Depth first in reading order, clipped by what shows; stops at the limits or the deadline with what
/// it found. The plain parts of a row name it as they are passed.
fn walk(mut stack: Vec<Visit>, (id, sizeless, bundle, by): Reading<'_>) -> Result<Read, ReadError> {
    let mut cut = false;
    let mut found: Vec<Node> = Vec::new();
    let mut asked = 0_usize;
    let mut lists = Lists::default();
    while let Some((ax, clip, depth, at, naming, trail)) = stack.pop() {
        asked += 1;
        if asked > MOST_ELEMENTS {
            cut = true;
            break;
        }
        let mut seen = match during(attributes(&ax, by))? {
            During::Found(seen) => seen,
            During::Skip => {
                lists.lose(at.slot);
                continue;
            }
            During::Stop => {
                cut = true;
                break;
            }
        };
        let shown = seen.frame.and_then(|frame| frame.inside(clip));
        let role = listed_role(&seen.role, seen.subrole.as_deref(), at.within);
        let listed = shown.is_some() && !part_of_row(role, at.within);
        let path = trail.path(&seen.role, seen.subrole.as_deref());
        let (place, slot) = lists.visit(at.slot, seen.holds(), shown.is_some(), || seen.name());
        let visited = visit(
            &mut found,
            ax,
            &seen,
            (role, listed, naming),
            (at.holder, place),
            (id, path, bundle, by),
        );
        let naming_inside = match during(visited)? {
            During::Found(next) => next,
            During::Skip => None,
            During::Stop => {
                cut = true;
                break;
            }
        };
        if let Some(inner) = entered(sizeless, &seen, clip, naming_inside) {
            let into = (inner, at.inside(&seen, role, slot), naming_inside, path);
            cut |= !enter(&mut stack, std::mem::take(&mut seen.children), depth, into);
        }
    }
    Ok(finished(found, cut, lists))
}

/// The clip for the children of an element seen as `seen`, or `None` to skip them. A row's name
/// does not depend on how much of it shows, so the check before a press, which knows no clip, gives
/// the same one.
fn entered(sizeless: Sizeless, seen: &Attributes, clip: Frame, naming: Naming) -> Option<Frame> {
    sizeless
        .branch_clip(seen.frame, clip, clips(&seen.role))
        .or_else(|| naming.map(|_| clip))
}

/// What a walk found, kept to what is worth listing, each element with the labels around it.
fn finished(mut found: Vec<Node>, cut: bool, lists: Lists) -> Read {
    found.retain(|node| stays_listed(node.target.role, node.target.label.as_deref()));
    with_around(&mut found);
    Read {
        nodes: found,
        cut,
        lists: lists.names(),
    }
}

/// Puts an element's children on the stack in reading order; false when the depth limit leaves some out.
fn enter(
    stack: &mut Vec<Visit>,
    children: Vec<AXUIElement>,
    depth: usize,
    (clip, inside, naming, parent): (Frame, At, Naming, u64),
) -> bool {
    if depth >= DEEPEST {
        return children.is_empty();
    }
    stack.extend(
        children
            .into_iter()
            .enumerate()
            .rev()
            .map(|(index, child)| {
                let trail = Trail { parent, index };
                (child, clip, depth + 1, inside, naming, trail)
            }),
    );
    true
}

/// Names the row the element is a part of, then lists the element when it is shown on its own.
/// Gives the row, if any, that the element's own parts go on naming.
fn visit(
    found: &mut Vec<Node>,
    ax: AXUIElement,
    seen: &Attributes,
    (role, listed, naming): (Role, bool, Naming),
    at: (Holder, Option<InList>),
    (window, path, bundle, by): (WindowId, u64, &str, Instant),
) -> Result<Naming, ReadError> {
    let naming = match naming {
        Some(naming) => name_row(found, naming, &ax, seen, role, by)?,
        None => None,
    };
    if !listed {
        return Ok(naming);
    }
    let Some(node) = node(ax, seen, (role, at), (window, path), bundle, by)? else {
        return Ok(naming);
    };
    let starts_naming = node.target.role == Role::Row && node.target.label.is_none();
    found.push(node);
    Ok(if starts_naming {
        Some((found.len() - 1, 1))
    } else {
        naming
    })
}

/// Adds the text of a part of a row to that row's name. Gives where the part's own parts go on naming it.
fn name_row(
    found: &mut [Node],
    (row, depth): (usize, usize),
    ax: &AXUIElement,
    seen: &Attributes,
    role: Role,
    by: Instant,
) -> Result<Option<(usize, usize)>, ReadError> {
    let part = row_part(&seen.role, role, depth);
    if part == Part::Outside {
        return Ok(None);
    }
    if let (Some(text), Some(named)) = (own_label(ax, seen, by)?, found.get_mut(row)) {
        add_text(&mut named.target.label, &text);
    }
    Ok((part == Part::TextAndInside).then_some((row, depth + 1)))
}

fn node(
    ax: AXUIElement,
    seen: &Attributes,
    (role, (holder, place)): (Role, (Holder, Option<InList>)),
    (window, path): (WindowId, u64),
    bundle: &str,
    by: Instant,
) -> Result<Option<Node>, ReadError> {
    let Some(target) = target_of(&ax, seen, role, by)? else {
        return Ok(None);
    };
    if !worth_listing(target.role, target.label.as_deref()) {
        return Ok(None);
    }
    let kind = kind(
        is_terminal(bundle),
        &seen.role,
        seen.subrole.as_deref(),
        target.label.as_deref(),
        holder,
    );
    // A shown row can always be pressed one of three ways; which one is found when it is pressed.
    let pressable = target.role == Role::Row || pressable(&ax, by)?;
    Ok(Some(Node {
        ax,
        selected: selection(target.role, seen.selected),
        target,
        window,
        kind,
        around: Vec::new(),
        pressable,
        place,
        path,
        focused: seen.focused == Some(true),
    }))
}

/// What the engine judges an element by: its role, its label as a person reads it, and its bounds.
fn target_of(
    ax: &AXUIElement,
    seen: &Attributes,
    role: Role,
    by: Instant,
) -> Result<Option<Target>, ReadError> {
    let Some(bounds) = seen.frame.and_then(Frame::rect) else {
        return Ok(None);
    };
    Ok(Some(Target {
        role,
        label: own_label(ax, seen, by)?,
        bounds,
    }))
}

/// The first readable text an element carries itself.
fn own_label(
    ax: &AXUIElement,
    seen: &Attributes,
    by: Instant,
) -> Result<Option<String>, ReadError> {
    let shown_text = if shows_value(&seen.role, seen.subrole.as_deref()) {
        skip_gone(ask(ax, by, |ax| ax.string_attribute("AXValue")))?.flatten()
    } else {
        None
    };
    Ok(label([
        seen.title.as_deref(),
        seen.description.as_deref(),
        shown_text.as_deref(),
        seen.placeholder.as_deref(),
    ]))
}

/// A row's name from the texts of its parts, as the walk names it, read again before a press.
fn row_label(children: Vec<AXUIElement>, by: Instant) -> Result<Option<String>, ReadError> {
    let mut name = None;
    let mut stack: Vec<(AXUIElement, usize)> =
        children.into_iter().rev().map(|child| (child, 1)).collect();
    while let Some((ax, depth)) = stack.pop() {
        if full(name.as_deref()) {
            break;
        }
        let Some(seen) = skip_gone(attributes(&ax, by))? else {
            continue;
        };
        let part = row_part(&seen.role, role(&seen.role, seen.subrole.as_deref()), depth);
        if part == Part::Outside {
            continue;
        }
        if let Some(text) = own_label(&ax, &seen, by)? {
            add_text(&mut name, &text);
        }
        if part == Part::TextAndInside {
            stack.extend(
                seen.children
                    .into_iter()
                    .rev()
                    .map(|child| (child, depth + 1)),
            );
        }
    }
    Ok(name)
}

/// The parts inside `ax` a press may go to, in reading order with each part's parts right after it.
pub(crate) fn press_parts(
    ax: &AXUIElement,
    by: Instant,
) -> Result<Vec<(AXUIElement, Inner)>, ReadError> {
    let mut found = Vec::new();
    let mut stack: Vec<(AXUIElement, usize)> = elements(ax, "AXChildren", by)?
        .into_iter()
        .rev()
        .map(|child| (child, 1))
        .collect();
    while let Some((part, depth)) = stack.pop() {
        let seen = attributes(&part, by)?;
        let kind = press_part(&seen.role, role(&seen.role, seen.subrole.as_deref()), depth);
        if kind == Part::Outside {
            continue;
        }
        let presses = offers_press(&actions(&part, by)?);
        if kind == Part::TextAndInside {
            stack.extend(
                seen.children
                    .into_iter()
                    .rev()
                    .map(|child| (child, depth + 1)),
            );
        }
        let bounds = seen.frame.and_then(Frame::rect);
        found.push((
            part,
            Inner {
                depth,
                bounds,
                presses,
            },
        ));
    }
    Ok(found)
}

/// What the hit test finds at `at`: its process, then the role and bounds of it and of its parents,
/// nearest first.
pub(crate) fn path_at(at: Point, by: Instant) -> Result<Option<(i32, Path)>, ReadError> {
    let (x, y) = hit_point(at).ok_or(ReadError::Refused)?;
    let system = AXUIElement::system_wide().ok_or(ReadError::Gone)?;
    let Some(mut found) = ask(&system, by, |system| system.element_at_position(x, y))? else {
        return Ok(None);
    };
    let pid = found.pid().map_err(|error| read_error(&error))?;
    let mut path = Vec::new();
    for _ in 0..PATH_DEPTH {
        let Some(seen) = skip_gone(attributes(&found, by))? else {
            break;
        };
        if let Some(bounds) = seen.frame.and_then(Frame::rect) {
            path.push((role(&seen.role, seen.subrole.as_deref()), bounds));
        }
        match ask(&found, by, |ax| ax.element_attribute("AXParent"))? {
            Some(parent) => found = parent,
            None => break,
        }
    }
    Ok(Some((pid, path)))
}

/// The element behind a kept handle as it is now, or `None` when it is gone or no longer placed.
/// A row is read as a row again, its name from its texts as when it was listed.
pub(crate) fn target_now(
    ax: &AXUIElement,
    row: bool,
    by: Instant,
) -> Result<Option<Target>, ReadError> {
    let Some(mut seen) = skip_gone(attributes(ax, by))? else {
        return Ok(None);
    };
    let own = role(&seen.role, seen.subrole.as_deref());
    if !row || own != Role::Other {
        return target_of(ax, &seen, own, by);
    }
    let children = std::mem::take(&mut seen.children);
    let Some(mut target) = target_of(ax, &seen, Role::Row, by)? else {
        return Ok(None);
    };
    if target.label.is_none() {
        target.label = row_label(children, by)?;
    }
    Ok(Some(target))
}

/// What the app's front window shows of a web page: it shows once a web area in it has children.
pub(crate) fn page(app: &AXUIElement, by: Instant) -> Result<Shows, ReadError> {
    let Some(window) = window_in_front(app, by)? else {
        return Ok(Shows::NoWindow);
    };
    let mut page = Shows::NoWebArea;
    let mut stack = vec![(window, 0_usize)];
    let mut asked = 0_usize;
    while let Some((ax, depth)) = stack.pop() {
        asked += 1;
        if asked > MOST_ELEMENTS {
            break;
        }
        let Some(seen) = skip_gone(attributes(&ax, by))? else {
            continue;
        };
        if seen.role == "AXWebArea" {
            if !seen.children.is_empty() {
                return Ok(Shows::Page);
            }
            page = Shows::Empty;
        }
        if depth < DEEPEST {
            stack.extend(seen.children.into_iter().map(|child| (child, depth + 1)));
        }
    }
    Ok(page)
}

fn with_around(found: &mut [Node]) {
    let labels: Vec<Option<String>> = found.iter().map(|node| node.target.label.clone()).collect();
    for (index, node) in found.iter_mut().enumerate() {
        node.around = around(&labels, index);
    }
}

/// The id every menu item of one app shares, as if the menu bar were one window.
pub(crate) fn menu_bar_id(pid: i32) -> WindowId {
    window_id(pid, Some("menu bar"), None)
}

/// Every enabled, named menu item of the app's menu bar, the Apple menu left out.
pub(crate) fn menu_items(app: &AXUIElement, pid: i32, by: Instant) -> Result<Read, ReadError> {
    let Some(bar) = ask(app, by, |app| app.element_attribute("AXMenuBar"))? else {
        return Ok(NOTHING);
    };
    let window = menu_bar_id(pid);
    let mut read = NOTHING;
    // The bar was found, so losing it now leaves the read cut, while one vanished menu is skipped.
    let tops = match during(elements(&bar, "AXChildren", by))? {
        During::Found(tops) => tops,
        During::Skip | During::Stop => return Ok(Read { cut: true, ..read }),
    };
    'menus: for top in tops.iter().skip(1) {
        let menus = match during(elements(top, "AXChildren", by))? {
            During::Found(menus) => menus,
            During::Skip => continue,
            During::Stop => {
                read.cut = true;
                break;
            }
        };
        // The menu's own title, as "File": one call for each menu in the bar.
        let title = skip_gone(ask(top, by, |top| top.string_attribute("AXTitle")))?.flatten();
        let parents = menus_around(&[], title.as_deref());
        for menu in menus {
            if let During::Stop = during(collect_menu(
                &menu, window, &parents, MENU_DEPTH, by, &mut read,
            ))? {
                read.cut = true;
                break 'menus;
            }
        }
    }
    with_around(&mut read.nodes);
    Ok(read)
}

/// `parents` are the titles of the menus `menu` sits in, outermost first; each item keeps them in `around`.
fn collect_menu(
    menu: &AXUIElement,
    window: WindowId,
    parents: &[String],
    depth: usize,
    by: Instant,
    found: &mut Read,
) -> Result<(), ReadError> {
    for item in skip_gone(elements(menu, "AXChildren", by))?.unwrap_or_default() {
        let Some(seen) = skip_gone(attributes(&item, by))? else {
            continue;
        };
        let enabled = skip_gone(ask(&item, by, |item| item.bool_attribute("AXEnabled")))?
            .flatten()
            .unwrap_or(false);
        let name = label([seen.title.as_deref(), None, None, None]);
        let bounds = seen.frame.and_then(Frame::rect);
        let submenus = skip_gone(elements(&item, "AXChildren", by))?.unwrap_or_default();
        match depth.checked_sub(1) {
            Some(inner) => {
                let inside = menus_around(parents, name.as_deref());
                for submenu in submenus {
                    collect_menu(&submenu, window, &inside, inner, by, found)?;
                }
            }
            None => found.cut |= !submenus.is_empty(),
        }
        if let (true, "AXMenuItem", Some(name), Some(bounds)) =
            (enabled, seen.role.as_str(), name, bounds)
        {
            let target = Target {
                role: Role::MenuItem,
                label: Some(name),
                bounds,
            };
            let pressable = pressable(&item, by)?;
            found.nodes.push(Node {
                ax: item,
                target,
                window,
                kind: ElementKind::Plain,
                around: parents.to_vec(),
                pressable,
                place: None,
                selected: None,
                path: Trail::TOP,
                focused: false,
            });
        }
    }
    Ok(())
}

/// The element that has the keyboard, with its process, when the app in front is `pid`.
pub(crate) fn focused(pid: i32, by: Instant) -> Result<Option<(AXUIElement, i32)>, ReadError> {
    let with_pid = |found: Option<AXUIElement>| {
        found
            .map(|ax| {
                let pid = ax.pid().map_err(|error| read_error(&error))?;
                Ok((ax, pid))
            })
            .transpose()
    };
    let now = Instant::now();
    // The whole Mac may take its full time to give no answer; half is left for the app's own.
    let half = now + by.saturating_duration_since(now) / 2;
    let mac = AXUIElement::system_wide()
        .ok_or(ReadError::Gone)
        .and_then(|system| {
            ask(&system, half, |system| {
                Ok(system.element_attribute("AXFocusedUIElement"))
            })
        })
        .and_then(no_value_is_none)
        .and_then(with_pid);
    keyboard_at(mac, || {
        let app = AXUIElement::from_pid(pid).ok_or(ReadError::Gone)?;
        ask(&app, by, |app| {
            Ok(app.element_attribute("AXFocusedUIElement"))
        })
        .and_then(no_value_is_none)
        .and_then(with_pid)
    })
}

/// One element read alone, such as the focused one, as a `Node`.
pub(crate) fn single(
    ax: AXUIElement,
    bundle: &str,
    pid: i32,
    by: Instant,
) -> Result<Option<Node>, ReadError> {
    let seen = attributes(&ax, by)?;
    let window = match ask(&ax, by, |ax| ax.element_attribute("AXWindow"))? {
        Some(window) => window_of(&window, pid, by)?.0,
        None => window_id(pid, None, None),
    };
    let role = role(&seen.role, seen.subrole.as_deref());
    let Some(target) = target_of(&ax, &seen, role, by)? else {
        return Ok(None);
    };
    let kind = kind(
        is_terminal(bundle),
        &seen.role,
        seen.subrole.as_deref(),
        target.label.as_deref(),
        if !is_terminal(bundle) && held(&seen.role, seen.subrole.as_deref()) {
            holder(&ax, by)?
        } else {
            Holder::default()
        },
    );
    let pressable = pressable(&ax, by)?;
    Ok(Some(Node {
        ax,
        selected: selection(target.role, seen.selected),
        target,
        window,
        kind,
        around: Vec::new(),
        pressable,
        place: None,
        path: Trail::TOP,
        focused: seen.focused == Some(true),
    }))
}

/// What holds an element read alone, from its window down; nothing when the climb to the window
/// stops short, so a cut climb never makes a search field.
fn holder(ax: &AXUIElement, by: Instant) -> Result<Holder, ReadError> {
    let mut above: Vec<(String, Option<String>)> = Vec::new();
    let mut at = skip_gone(ask(ax, by, |ax| ax.element_attribute("AXParent")))?.flatten();
    while let Some(parent) = at {
        if above.len() >= DEEPEST {
            break;
        }
        let Some(values) = skip_gone(ask(&parent, by, |parent| {
            parent.copy_multiple_attribute_values(&CLIMB, AXCopyMultipleAttributeOptions::NONE)
        }))?
        else {
            break;
        };
        let Ok([role, subrole, next]) = <[AXValue; 3]>::try_from(values) else {
            break;
        };
        let role = role.as_string().unwrap_or_default();
        if role == "AXWindow" {
            return Ok(above
                .iter()
                .rev()
                .fold(Holder::default(), |holder, (role, subrole)| {
                    holder.with(role, subrole.as_deref())
                }));
        }
        above.push((role, subrole.as_string()));
        at = next.as_element();
    }
    Ok(Holder::default())
}

pub(crate) struct Field {
    pub(crate) role: Role,
    /// A secure text field, which only a password field is.
    pub(crate) password: bool,
    pub(crate) pid: i32,
    pub(crate) at: Option<Rect>,
    pub(crate) window: Option<WindowId>,
    pub(crate) window_at: Option<Rect>,
}

impl Field {
    pub(crate) fn place(&self) -> Place {
        Place {
            pid: self.pid,
            role: self.role,
            origin: self.at.map(|at| (at.x_pt, at.y_pt)),
            window: self.window_at,
        }
    }
}

/// The element that has the keyboard, with what is needed to tell whether it is still the one named.
pub(crate) fn focused_field(front: i32, by: Instant) -> Result<Option<Field>, ReadError> {
    let Some((ax, pid)) = focused(front, by)? else {
        return Ok(None);
    };
    let seen = attributes(&ax, by)?;
    let (window, window_at) = match ask(&ax, by, |ax| ax.element_attribute("AXWindow"))? {
        Some(window) => {
            let (id, frame) = window_of(&window, pid, by)?;
            (Some(id), frame.and_then(Frame::rect))
        }
        None => (None, None),
    };
    Ok(Some(Field {
        role: role(&seen.role, seen.subrole.as_deref()),
        password: seen.subrole.as_deref() == Some("AXSecureTextField"),
        pid,
        at: seen.frame.and_then(Frame::rect),
        window,
        window_at,
    }))
}

/// The largest scroll area in the front window of the front app: the window's frame, the area's
/// frame, and its vertical bar with what the bar says, when it has a usable one.
pub(crate) struct ScrollArea {
    pub(crate) window: Option<Rect>,
    pub(crate) area: Option<Rect>,
    pub(crate) bar: Option<(AXUIElement, Bar)>,
}

/// `front` is the app in front, asked itself since the whole Mac often does not say. `None` when its
/// front window has no scroll area. A bar not offered, or offered with no value, is no bar.
pub(crate) fn scroll_area(front: i32, by: Instant) -> Result<Option<ScrollArea>, ReadError> {
    let app = AXUIElement::from_pid(front).ok_or(ReadError::Gone)?;
    let Some(window) = ask(&app, by, |app| app.element_attribute("AXFocusedWindow"))? else {
        return Ok(None);
    };
    let window_at = attributes(&window, by)?.frame.and_then(Frame::rect);
    let Some(area) = largest_scroll_area(window, by)? else {
        return Ok(None);
    };
    let frame = attributes(&area, by)?.frame;
    let bar = ask(&area, by, |area| {
        Ok(area.element_attribute("AXVerticalScrollBar"))
    })
    .and_then(absent_is_none)?;
    let bar = match bar {
        Some(bar) => {
            let now =
                ask(&bar, by, |bar| Ok(bar.f64_attribute("AXValue"))).and_then(absent_is_none)?;
            let content = ask(&area, by, |area| Ok(area.attribute("AXContents")))
                .and_then(absent_is_none)?
                .and_then(|contents| contents.as_array())
                .and_then(|contents| contents.iter().find_map(AXValue::as_element));
            let whole = match content {
                Some(content) => attributes(&content, by)?
                    .frame
                    .map_or(0.0, |frame| frame.height),
                None => 0.0,
            };
            now.map(|now| {
                let shown = frame.map_or(0.0, |frame| frame.height);
                (bar, Bar { now, shown, whole })
            })
        }
        None => None,
    };
    Ok(Some(ScrollArea {
        window: window_at,
        area: frame.and_then(Frame::rect),
        bar,
    }))
}

fn largest_scroll_area(window: AXUIElement, by: Instant) -> Result<Option<AXUIElement>, ReadError> {
    let mut largest: Option<(f64, AXUIElement)> = None;
    let mut stack: Vec<(AXUIElement, usize)> = vec![(window, 0)];
    let mut asked = 0_usize;
    while let Some((ax, depth)) = stack.pop() {
        asked += 1;
        if asked > MOST_ELEMENTS {
            break;
        }
        let Some(seen) = skip_gone(attributes(&ax, by))? else {
            continue;
        };
        if seen.role == "AXScrollArea" {
            let area = seen.frame.map_or(0.0, |frame| frame.width * frame.height);
            if largest.as_ref().is_none_or(|(known, _)| area > *known) {
                largest = Some((area, ax));
            }
        } else if depth < DEEPEST {
            let children = skip_gone(elements(&ax, "AXChildren", by))?.unwrap_or_default();
            stack.extend(children.into_iter().map(|child| (child, depth + 1)));
        }
    }
    Ok(largest.map(|(_, area)| area))
}
