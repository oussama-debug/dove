use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};

use axuielement::AXError;
use dove_agent::ports::{ActError, ElementId, ElementKind, Layout, ReadError, Selection};
use dove_contract::app::Permission;
use dove_contract::run::{Role, Target};
use dove_contract::value::{Rect, WindowId};

/// The longest one question to another app may take; the whole read stops at its own deadline.
const PER_CALL: Duration = Duration::from_millis(250);

/// The time one call may take, or `None` once the deadline has passed.
pub(crate) fn call_timeout(by: Instant, now: Instant) -> Option<f32> {
    let left = by
        .checked_duration_since(now)
        .filter(|left| !left.is_zero())?;
    Some(left.min(PER_CALL).as_secs_f32())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

impl Frame {
    /// Whether the origin of `self` lies within `clip`, edges included.
    fn sits_in(self, clip: Self) -> bool {
        (clip.x..=clip.x + clip.width).contains(&self.x)
            && (clip.y..=clip.y + clip.height).contains(&self.y)
    }

    /// The part of `self` inside `clip`, or `None` when nothing of it shows.
    pub(crate) fn inside(self, clip: Self) -> Option<Self> {
        let left = self.x.max(clip.x);
        let top = self.y.max(clip.y);
        let right = (self.x + self.width).min(clip.x + clip.width);
        let bottom = (self.y + self.height).min(clip.y + clip.height);
        (right > left && bottom > top).then_some(Self {
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
        })
    }

    pub(crate) fn rect(self) -> Option<Rect> {
        // Whole points without a lossy cast: NaN, infinities and values past i32 fail to parse.
        let point = |value: f64| format!("{:.0}", value.round()).parse::<i32>().ok();
        let size = |value: f64| u32::try_from(point(value)?).ok();
        Some(Rect {
            x_pt: point(self.x)?,
            y_pt: point(self.y)?,
            width_pt: size(self.width)?,
            height_pt: size(self.height)?,
        })
    }
}

pub(crate) fn role(ax_role: &str, subrole: Option<&str>) -> Role {
    match (ax_role, subrole) {
        ("AXRadioButton", Some("AXTabButton")) => Role::Tab,
        ("AXButton" | "AXPopUpButton" | "AXMenuButton" | "AXDisclosureTriangle", _) => Role::Button,
        ("AXLink", _) => Role::Link,
        ("AXMenuItem" | "AXMenuBarItem", _) => Role::MenuItem,
        ("AXTextField" | "AXTextArea" | "AXComboBox" | "AXSearchField", _) => Role::TextField,
        ("AXCheckBox", _) => Role::Checkbox,
        _ => Role::Other,
    }
}

/// Lists and tables are asked for the rows they show, never for all of them.
pub(crate) fn children_attribute(ax_role: &str) -> &'static str {
    match ax_role {
        "AXTable" | "AXOutline" => "AXVisibleRows",
        "AXList" => "AXVisibleChildren",
        _ => "AXChildren",
    }
}

/// What a container is asked besides what every element is: the children a list or table says it
/// shows, and the parts an area that scrolls holds.
pub(crate) fn container_asks(
    ax_role: &str,
    scrolls: bool,
) -> (Option<&'static str>, Option<&'static str>) {
    let visible = Some(children_attribute(ax_role)).filter(|name| *name != "AXChildren");
    (visible, scrolls.then_some("AXContents"))
}

/// The rows a list or table says it shows; when it says none, or cannot say, as an app drawn as a web
/// page may not, all its children, which the frame clip and the element limit still keep to what shows.
pub(crate) fn shown_children<T>(visible: Option<Vec<T>>, all: Vec<T>) -> Vec<T> {
    match visible {
        Some(visible) if !visible.is_empty() => visible,
        Some(_) | None => all,
    }
}

/// Containers whose children show only inside their own frame.
pub(crate) fn clips(ax_role: &str) -> bool {
    matches!(
        ax_role,
        "AXWindow" | "AXScrollArea" | "AXTable" | "AXOutline" | "AXList" | "AXWebArea"
    )
}

/// The first readable text a person would call this element by.
pub(crate) fn label(candidates: [Option<&str>; 4]) -> Option<String> {
    candidates
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|text| !text.is_empty())
        .map(str::to_owned)
}

/// `runs_commands`: the field's app runs what is typed, so typing there asks first. `holder`: what
/// the field sits inside. A field that runs commands searches only by the system's own search role.
pub(crate) fn kind(
    runs_commands: bool,
    ax_role: &str,
    subrole: Option<&str>,
    label: Option<&str>,
    holder: Holder,
) -> ElementKind {
    if subrole == Some("AXSecureTextField") {
        return ElementKind::Password;
    }
    let says_terminal = label.is_some_and(|label| label.to_lowercase().contains("terminal"));
    let terminal = role(ax_role, subrole) == Role::TextField && (runs_commands || says_terminal);
    let holder = if terminal { Holder::default() } else { holder };
    if searches(ax_role, subrole, holder) {
        ElementKind::Search
    } else if terminal {
        ElementKind::Terminal
    } else {
        ElementKind::Plain
    }
}

/// What a field sits inside, from the window down. A page draws its own toolbars, so a toolbar
/// counts only for a field outside every web area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Holder {
    toolbar: bool,
    search: bool,
    web: bool,
}

impl Holder {
    /// The holder of what is inside an element with this role.
    pub(crate) fn with(self, ax_role: &str, subrole: Option<&str>) -> Self {
        let web = self.web || ax_role == "AXWebArea";
        Self {
            toolbar: !web && (self.toolbar || ax_role == "AXToolbar"),
            search: self.search || subrole == Some("AXLandmarkSearch"),
            web,
        }
    }
}

/// A field where Return only searches, known by structure alone: the system's search field, a
/// one-line field in an app's own toolbar, or a one-line field or combo box in a search landmark.
/// Never a text area, where Return often sends, and never by its words: a label may only make a
/// decision stricter.
pub(crate) fn searches(ax_role: &str, subrole: Option<&str>, holder: Holder) -> bool {
    match ax_role {
        "AXSearchField" => true,
        "AXTextField" => subrole == Some("AXSearchField") || holder.toolbar || holder.search,
        "AXComboBox" => holder.search,
        _ => false,
    }
}

/// The longest password read back; an app that says more is taken as unreadable.
const MOST_MARKS: usize = 4096;

/// What a password field reads back: one mark a character, never the characters.
pub(crate) fn masked(count: Option<i64>) -> Option<String> {
    count
        .and_then(|count| usize::try_from(count).ok())
        .filter(|count| *count <= MOST_MARKS)
        .map(|count| "•".repeat(count))
}

/// Whether what holds a field read alone can change its kind, so is worth climbing for.
pub(crate) fn held(ax_role: &str, subrole: Option<&str>) -> bool {
    matches!(ax_role, "AXTextField" | "AXComboBox")
        && !matches!(subrole, Some("AXSearchField" | "AXSecureTextField"))
}

/// Pure layout containers with no name are not worth sending.
pub(crate) fn worth_listing(role: Role, label: Option<&str>) -> bool {
    role != Role::Other || label.is_some()
}

/// Up to two named neighbours on each side, in reading order.
pub(crate) fn around(labels: &[Option<String>], at: usize) -> Vec<String> {
    let named = |range: &mut dyn Iterator<Item = usize>| -> Vec<String> {
        range
            .filter_map(|index| labels.get(index).cloned().flatten())
            .take(2)
            .collect()
    };
    let mut before = named(&mut (0..at).rev());
    before.reverse();
    before.extend(named(&mut (at.saturating_add(1)..labels.len())));
    before
}

/// macOS gives no window number through accessibility, so a window is named by what identifies it now.
pub(crate) fn window_id(pid: i32, title: Option<&str>, frame: Option<Frame>) -> WindowId {
    let mut hasher = DefaultHasher::new();
    pid.hash(&mut hasher);
    title.hash(&mut hasher);
    frame
        .and_then(Frame::rect)
        .map(|rect| (rect.x_pt, rect.y_pt, rect.width_pt, rect.height_pt))
        .hash(&mut hasher);
    WindowId::new(u32::try_from(hasher.finish() >> 33).unwrap_or(u32::MAX))
}

/// An element's place among its parent's children, the parent known by its own path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Trail {
    pub(crate) parent: u64,
    pub(crate) index: usize,
}

impl Trail {
    /// The path of the window itself, which every path in it starts from.
    pub(crate) const TOP: u64 = 0;

    pub(crate) const fn top(index: usize) -> Self {
        Self {
            parent: Self::TOP,
            index,
        }
    }

    /// The element's path: the roles and indexes from its window down to it, so it holds while
    /// the element stays where it is, whatever it says.
    pub(crate) fn path(self, ax_role: &str, subrole: Option<&str>) -> u64 {
        let mut hasher = DefaultHasher::new();
        (self.parent, self.index, ax_role, subrole).hash(&mut hasher);
        hasher.finish()
    }
}

/// Whether an element's value is the text it shows; a secure field's value is never read.
pub(crate) fn shows_value(ax_role: &str, subrole: Option<&str>) -> bool {
    ax_role == "AXStaticText" && subrole != Some("AXSecureTextField")
}

/// The one element now that is the element read before: same role, label and window, at the same place.
/// How closely the element read again must sit where it was read before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// Pressing: the same bounds.
    Exact,
    /// Reading text: the same origin, since a field grows as it is typed into.
    SameOrigin,
}

/// The element read now, by the handle kept from the read the engine judged, is still that element:
/// the same role and label, and the same bounds or, for reading text, the same origin.
pub(crate) fn same_target(wanted: &Target, now: Option<&Target>, fit: Fit) -> Result<(), ActError> {
    let now = now.ok_or(ActError::Gone)?;
    let placed = match fit {
        Fit::Exact => now.bounds == wanted.bounds,
        Fit::SameOrigin => {
            (now.bounds.x_pt, now.bounds.y_pt) == (wanted.bounds.x_pt, wanted.bounds.y_pt)
        }
    };
    if placed && now.role == wanted.role && now.label == wanted.label {
        Ok(())
    } else {
        Err(ActError::Changed)
    }
}

/// Where a read's elements are, for a proof by looking: a read cut short may miss what moved, and an
/// empty one has nothing to compare.
pub(crate) fn comparable(
    cut: bool,
    nodes: impl IntoIterator<Item = (WindowId, Target)>,
) -> Result<Layout, ReadError> {
    if cut {
        return Err(ReadError::TimedOut);
    }
    let mut nodes = nodes.into_iter().peekable();
    let window = nodes.peek().ok_or(ReadError::Gone)?.0;
    Ok(Layout {
        window,
        targets: nodes.map(|(_, target)| target).collect(),
    })
}

/// What a read does with an element that has no size, which may still hold shown ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sizeless {
    /// Entered wherever it sits.
    Entered,
    /// Entered only when it sits inside the clip: one outside it is taken to hold nothing shown.
    EnteredInside,
}

impl Sizeless {
    /// The clip for an element's children, as `branch_clip` gives it, with this rule for an
    /// element that has no size.
    pub(crate) fn branch_clip(
        self,
        frame: Option<Frame>,
        clip: Frame,
        clips_children: bool,
    ) -> Option<Frame> {
        let outside = frame.is_some_and(|frame| {
            (frame.width <= 0.0 || frame.height <= 0.0) && !frame.sits_in(clip)
        });
        match self {
            Self::EnteredInside if outside => None,
            Self::Entered | Self::EnteredInside => branch_clip(frame, clip, clips_children),
        }
    }
}

/// The clip for an element's children, or `None` to skip the whole branch: an element with a real size
/// entirely outside the clip cannot hold anything shown. One with no size says nothing, so it is entered.
pub(crate) fn branch_clip(
    frame: Option<Frame>,
    clip: Frame,
    clips_children: bool,
) -> Option<Frame> {
    match frame {
        Some(frame) if frame.width > 0.0 && frame.height > 0.0 => {
            let shown = frame.inside(clip)?;
            Some(if clips_children { shown } else { clip })
        }
        Some(_) | None => Some(clip),
    }
}

/// An app whose bundle holds a web engine's page helper shows its page to assistive apps only when asked.
pub(crate) fn renders_web<'a>(names: impl IntoIterator<Item = &'a str>) -> bool {
    names
        .into_iter()
        .any(|name| name.ends_with("Helper (Renderer).app"))
}

/// What a step inside a read that already reached its window does next.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum During<T> {
    Found(T),
    /// The element vanished mid-read: go on without it.
    Skip,
    /// The deadline came: keep what was found and say the read was cut.
    Stop,
}

/// Only a refusal fails the whole read; what was found before a deadline is still an answer.
pub(crate) fn during<T>(result: Result<T, ReadError>) -> Result<During<T>, ReadError> {
    match result {
        Ok(value) => Ok(During::Found(value)),
        Err(ReadError::Gone) => Ok(During::Skip),
        Err(ReadError::TimedOut) => Ok(During::Stop),
        Err(error @ (ReadError::NotAllowed(_) | ReadError::Refused)) => Err(error),
    }
}

/// The press itself was sent: no answer then means it may have happened.
pub(crate) fn press_error(error: &AXError) -> ActError {
    match error {
        AXError::CannotComplete => ActError::Unanswered,
        AXError::ActionUnsupported(_) => ActError::NotPressable,
        AXError::Failure
        | AXError::IllegalArgument(_)
        | AXError::InvalidUIElement
        | AXError::InvalidUIElementObserver
        | AXError::AttributeUnsupported(_)
        | AXError::NotificationUnsupported
        | AXError::NotImplemented
        | AXError::NotificationAlreadyRegistered
        | AXError::NotificationNotRegistered
        | AXError::APIDisabled
        | AXError::NoValue
        | AXError::ParameterizedAttributeUnsupported(_)
        | AXError::NotEnoughPrecision
        | AXError::Other(_)
        | _ => act_error(error),
    }
}

/// The titles of the menus a menu item sits in, outermost first, for the items inside one titled `title`.
pub(crate) fn menus_around(parents: &[String], title: Option<&str>) -> Vec<String> {
    parents
        .iter()
        .cloned()
        .chain(title.map(str::to_owned))
        .collect()
}

/// An element can be pressed when it lists the press action; a plain text or a picture does not.
pub(crate) fn offers_press(actions: &[String]) -> bool {
    actions.iter().any(|name| name == "AXPress")
}

/// What a read-back of a pressed row or tab found, for the timings.
pub(crate) const fn trace(read: &Result<Selection, ReadError>) -> &'static str {
    match read {
        Ok(Selection::Selected) => "selected_yes",
        Ok(Selection::NotSelected) => "selected_no",
        Ok(Selection::Silent) => "selected_silent",
        Ok(Selection::Changed) => "selected_changed",
        Ok(Selection::Gone) => "selected_gone",
        Err(
            ReadError::Gone | ReadError::TimedOut | ReadError::Refused | ReadError::NotAllowed(_),
        ) => "selected_unread",
    }
}

/// Whether a row or tab reads as selected; any other element's answer is not kept, and an absent one is `None`.
pub(crate) fn selection(role: Role, selected: Option<bool>) -> Option<bool> {
    selected.filter(|_| matches!(role, Role::Row | Role::Tab))
}

/// Where the keyboard is: the whole Mac's answer when it names an element, since keys go there;
/// else the front app's own answer, as the whole Mac often gives none. A missing permission is
/// never asked around.
pub(crate) fn keyboard_at<T>(
    mac: Result<Option<T>, ReadError>,
    app: impl FnOnce() -> Result<Option<T>, ReadError>,
) -> Result<Option<T>, ReadError> {
    match mac {
        Ok(Some(found)) => Ok(Some(found)),
        Err(error @ ReadError::NotAllowed(_)) => Err(error),
        Ok(None) | Err(ReadError::Refused | ReadError::TimedOut | ReadError::Gone) => app(),
    }
}

/// The answer to which element has the keyboard: no value means nothing has it, which is an answer.
pub(crate) fn no_value_is_none<T>(
    answer: Result<Option<T>, AXError>,
) -> Result<Option<T>, ReadError> {
    match answer {
        Err(AXError::NoValue) => Ok(None),
        answer => answer.map_err(|error| read_error(&error)),
    }
}

/// An attribute the element does not offer, or offers with no value, is absent: an answer, not a failure.
pub(crate) fn absent_is_none<T>(
    answer: Result<Option<T>, AXError>,
) -> Result<Option<T>, ReadError> {
    match answer {
        Err(AXError::AttributeUnsupported(_)) => Ok(None),
        answer => no_value_is_none(answer),
    }
}

/// The actions an element lists. One that cannot list them offers none, which is an answer; a vanished
/// element, a timeout or a denied permission stays an error.
pub(crate) fn listed_actions(
    answer: Result<Vec<String>, AXError>,
) -> Result<Vec<String>, ReadError> {
    match answer {
        Ok(names) => Ok(names),
        Err(
            error @ (AXError::InvalidUIElement | AXError::CannotComplete | AXError::APIDisabled),
        ) => Err(read_error(&error)),
        Err(
            AXError::Failure
            | AXError::IllegalArgument(_)
            | AXError::InvalidUIElementObserver
            | AXError::AttributeUnsupported(_)
            | AXError::ActionUnsupported(_)
            | AXError::NotificationUnsupported
            | AXError::NotImplemented
            | AXError::NotificationAlreadyRegistered
            | AXError::NotificationNotRegistered
            | AXError::NoValue
            | AXError::ParameterizedAttributeUnsupported(_)
            | AXError::NotEnoughPrecision
            | AXError::Other(_)
            | _,
        ) => Ok(Vec::new()),
    }
}

/// The id the element with the keyboard keeps: the one it was listed with when it reads as it did
/// then; else the one last given the keyboard, when that reads now as the element does, in its window.
/// `last` is that id, its window, and its target read just now.
pub(crate) fn kept_id(
    listed: Option<ElementId>,
    last: Option<(ElementId, WindowId, Option<&Target>)>,
    now: &Target,
    window: WindowId,
) -> Option<ElementId> {
    listed.or_else(|| {
        last.filter(|&(_, was_in, read)| was_in == window && read == Some(now))
            .map(|(id, ..)| id)
    })
}

/// The keyboard's field counts for an app only when that app's own process holds it.
pub(crate) fn keyboard_in(app_pid: i32, field_pid: i32) -> bool {
    app_pid == field_pid
}

pub(crate) fn read_error(error: &AXError) -> ReadError {
    match error {
        AXError::APIDisabled => ReadError::NotAllowed(Permission::Accessibility),
        AXError::CannotComplete => ReadError::TimedOut,
        AXError::Failure
        | AXError::IllegalArgument(_)
        | AXError::InvalidUIElement
        | AXError::InvalidUIElementObserver
        | AXError::AttributeUnsupported(_)
        | AXError::ActionUnsupported(_)
        | AXError::NotificationUnsupported
        | AXError::NotImplemented
        | AXError::NotificationAlreadyRegistered
        | AXError::NotificationNotRegistered
        | AXError::NoValue
        | AXError::ParameterizedAttributeUnsupported(_)
        | AXError::NotEnoughPrecision
        | AXError::Other(_)
        | _ => ReadError::Gone,
    }
}

pub(crate) fn act_error(error: &AXError) -> ActError {
    match error {
        AXError::APIDisabled => ActError::NotAllowed(Permission::Accessibility),
        AXError::CannotComplete => ActError::TimedOut,
        AXError::ActionUnsupported(_) => ActError::Refused,
        AXError::Failure
        | AXError::IllegalArgument(_)
        | AXError::InvalidUIElement
        | AXError::InvalidUIElementObserver
        | AXError::AttributeUnsupported(_)
        | AXError::NotificationUnsupported
        | AXError::NotImplemented
        | AXError::NotificationAlreadyRegistered
        | AXError::NotificationNotRegistered
        | AXError::NoValue
        | AXError::ParameterizedAttributeUnsupported(_)
        | AXError::NotEnoughPrecision
        | AXError::Other(_)
        | _ => ActError::Gone,
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use axuielement::AXError;
    use dove_agent::ports::{ActError, ElementId, ElementKind, Layout, ReadError, Selection};
    use dove_contract::app::Permission;
    use dove_contract::run::{Role, Target};
    use dove_contract::value::{Rect, WindowId};

    use crate::elements::rules::{
        During, Fit, Frame, Holder, Sizeless, Trail, absent_is_none, act_error, around,
        branch_clip, call_timeout, children_attribute, clips, comparable, container_asks, during,
        held, kept_id, keyboard_at, keyboard_in, kind, label, listed_actions, masked, menus_around,
        no_value_is_none, offers_press, press_error, read_error, renders_web, role, same_target,
        searches, selection, shown_children, shows_value, trace, window_id, worth_listing,
    };

    #[test]
    fn only_lists_tables_and_areas_that_scroll_are_asked_more() {
        assert_eq!(container_asks("AXGroup", false), (None, None));
        assert_eq!(container_asks("AXStaticText", false), (None, None));
        assert_eq!(
            container_asks("AXTable", false),
            (Some("AXVisibleRows"), None)
        );
        assert_eq!(
            container_asks("AXOutline", false),
            (Some("AXVisibleRows"), None)
        );
        assert_eq!(
            container_asks("AXList", true),
            (Some("AXVisibleChildren"), Some("AXContents"))
        );
        assert_eq!(
            container_asks("AXScrollArea", true),
            (None, Some("AXContents"))
        );
    }

    #[test]
    fn a_path_holds_for_the_same_place_and_role_and_differs_elsewhere() {
        let field = Trail::top(2).path("AXTextField", None);
        assert_eq!(field, Trail::top(2).path("AXTextField", None));
        assert_ne!(field, Trail::top(3).path("AXTextField", None));
        assert_ne!(field, Trail::top(2).path("AXButton", None));
        assert_ne!(
            field,
            Trail::top(2).path("AXTextField", Some("AXSecureTextField"))
        );
        let inside = Trail {
            parent: field,
            index: 0,
        };
        assert_ne!(
            inside.path("AXButton", None),
            Trail::top(0).path("AXButton", None)
        );
    }

    #[test]
    fn only_shown_text_gives_its_value_and_a_secure_field_never_does() {
        assert!(shows_value("AXStaticText", None));
        assert!(!shows_value("AXStaticText", Some("AXSecureTextField")));
        assert!(!shows_value("AXTextField", Some("AXSecureTextField")));
        assert!(!shows_value("AXTextField", None));
    }

    #[test]
    fn a_cut_or_empty_read_has_nothing_to_compare() {
        let target = Target {
            role: Role::Link,
            label: Some("Save".to_owned()),
            bounds: Rect {
                x_pt: 0,
                y_pt: 20,
                width_pt: 10,
                height_pt: 10,
            },
        };
        let window = WindowId::new(4);
        assert_eq!(
            comparable(true, [(window, target.clone())]),
            Err(ReadError::TimedOut)
        );
        assert_eq!(comparable(false, []), Err(ReadError::Gone));
        assert_eq!(
            comparable(false, [(window, target.clone())]),
            Ok(Layout {
                window,
                targets: vec![target],
            })
        );
    }

    #[test]
    fn a_password_field_reads_back_as_one_mark_a_character() {
        assert_eq!(masked(Some(3)).as_deref(), Some("•••"));
        assert_eq!(masked(Some(0)).as_deref(), Some(""));
        assert_eq!(masked(Some(-1)), None);
        assert_eq!(
            masked(Some(4096)).map(|marks| marks.chars().count()),
            Some(4096)
        );
        assert_eq!(masked(Some(i64::MAX)), None);
        assert_eq!(masked(None), None);
    }

    #[test]
    fn only_a_row_or_tab_keeps_whether_it_reads_selected() {
        assert_eq!(selection(Role::Row, Some(false)), Some(false));
        assert_eq!(selection(Role::Tab, Some(true)), Some(true));
        assert_eq!(selection(Role::Row, None), None);
        assert_eq!(selection(Role::Button, Some(true)), None);
        assert_eq!(selection(Role::Checkbox, Some(false)), None);
        assert_eq!(selection(Role::Other, Some(true)), None);
    }

    fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    fn target(role: Role, label: &str, x: i32) -> Target {
        Target {
            role,
            label: Some(label.to_owned()),
            bounds: Rect {
                x_pt: x,
                y_pt: 10,
                width_pt: 40,
                height_pt: 20,
            },
        }
    }

    #[test]
    fn a_press_without_an_answer_may_have_happened() {
        assert_eq!(press_error(&AXError::CannotComplete), ActError::Unanswered);
        assert_eq!(act_error(&AXError::CannotComplete), ActError::TimedOut);
        assert_eq!(press_error(&AXError::InvalidUIElement), ActError::Gone);
    }

    #[test]
    fn an_element_with_no_press_is_not_pressable_and_never_called_refused() {
        let unsupported = AXError::ActionUnsupported("AXPress".to_owned());
        assert_eq!(press_error(&unsupported), ActError::NotPressable);
    }

    #[test]
    fn a_field_searches_by_its_structure_and_never_by_its_words() {
        let nowhere = Holder::default();
        let toolbar = nowhere.with("AXToolbar", None);
        let landmark = nowhere.with("AXGroup", Some("AXLandmarkSearch"));
        assert!(searches("AXTextField", Some("AXSearchField"), nowhere));
        assert!(searches("AXSearchField", None, nowhere));
        assert!(searches("AXTextField", None, toolbar));
        assert!(searches("AXTextField", None, landmark));
        assert!(searches("AXComboBox", None, landmark));
        assert!(!searches("AXComboBox", None, toolbar));
        assert!(!searches("AXTextField", None, nowhere));
        assert!(!searches("AXComboBox", None, nowhere));
        assert!(!searches("AXTextArea", None, toolbar));
        assert!(!searches("AXTextArea", None, landmark));
        assert!(!searches("AXButton", Some("AXSearchField"), toolbar));
        assert_eq!(
            kind(false, "AXTextField", None, None, toolbar),
            ElementKind::Search
        );
        assert_eq!(
            kind(false, "AXTextField", None, Some("Search"), nowhere),
            ElementKind::Plain
        );
        assert_eq!(
            kind(
                false,
                "AXTextField",
                Some("AXSecureTextField"),
                None,
                toolbar
            ),
            ElementKind::Password
        );
    }

    #[test]
    fn a_field_that_runs_commands_searches_only_by_the_system_search_role() {
        let toolbar = Holder::default().with("AXToolbar", None);
        assert_eq!(
            kind(true, "AXTextField", None, None, toolbar),
            ElementKind::Terminal
        );
        assert_eq!(
            kind(false, "AXTextField", None, Some("Terminal 1"), toolbar),
            ElementKind::Terminal
        );
        assert_eq!(
            kind(true, "AXTextField", Some("AXSearchField"), None, toolbar),
            ElementKind::Search
        );
    }

    #[test]
    fn a_toolbar_drawn_by_a_page_never_makes_a_search_field() {
        let page = Holder::default()
            .with("AXGroup", None)
            .with("AXWebArea", None);
        assert!(!searches("AXTextField", None, page.with("AXToolbar", None)));
        let app = Holder::default()
            .with("AXGroup", None)
            .with("AXToolbar", None);
        assert!(searches("AXTextField", None, app));
        assert!(!searches("AXTextField", None, app.with("AXWebArea", None)));
        let landmark = page.with("AXGroup", Some("AXLandmarkSearch"));
        assert!(searches("AXTextField", None, landmark));
        assert_eq!(
            kind(false, "AXTextField", None, Some("Terminal"), landmark),
            ElementKind::Terminal
        );
    }

    #[test]
    fn only_a_one_line_field_without_the_search_role_is_worth_climbing_for() {
        assert!(held("AXTextField", None));
        assert!(held("AXComboBox", None));
        assert!(!held("AXTextField", Some("AXSearchField")));
        assert!(!held("AXTextField", Some("AXSecureTextField")));
        assert!(!held("AXTextArea", None));
        assert!(!held("AXButton", None));
    }

    #[test]
    fn a_menu_item_keeps_the_menus_it_is_in_outermost_first() {
        let file = menus_around(&[], Some("File"));
        assert_eq!(file, ["File"]);
        assert_eq!(menus_around(&file, Some("Share")), ["File", "Share"]);
        assert_eq!(menus_around(&file, None), ["File"]);
    }

    #[test]
    fn only_an_element_that_lists_the_press_action_is_pressable() {
        let listed = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        assert!(offers_press(&listed(&["AXShowMenu", "AXPress"])));
        assert!(!offers_press(&listed(&["AXShowMenu", "AXScrollToVisible"])));
        assert!(!offers_press(&[]));
    }

    #[test]
    fn the_keyboard_counts_only_in_the_app_that_holds_it() {
        assert!(keyboard_in(501, 501));
        assert!(!keyboard_in(501, 777));
    }

    #[test]
    fn the_keyboard_is_asked_of_the_front_app_when_the_whole_mac_does_not_answer() {
        let app = || Ok(Some(501));
        assert_eq!(keyboard_at(Err(ReadError::TimedOut), app), Ok(Some(501)));
        assert_eq!(keyboard_at(Err(ReadError::Gone), app), Ok(Some(501)));
        assert_eq!(keyboard_at(Ok(None), app), Ok(Some(501)));
        assert_eq!(keyboard_at(Ok(Some(777)), app), Ok(Some(777)));
        assert_eq!(keyboard_at(Ok(None), || Ok(None::<i32>)), Ok(None));
        assert_eq!(
            keyboard_at(Err(ReadError::TimedOut), || Err::<Option<i32>, _>(
                ReadError::TimedOut
            )),
            Err(ReadError::TimedOut)
        );
        let off = ReadError::NotAllowed(Permission::Accessibility);
        assert_eq!(keyboard_at(Err(off), app), Err(off));
    }

    #[test]
    fn an_element_that_cannot_list_its_actions_offers_none_and_only_a_vanished_one_is_gone() {
        assert_eq!(listed_actions(Err(AXError::Failure)), Ok(Vec::new()));
        assert_eq!(listed_actions(Err(AXError::NoValue)), Ok(Vec::new()));
        assert_eq!(listed_actions(Err(AXError::NotImplemented)), Ok(Vec::new()));
        assert_eq!(
            listed_actions(Err(AXError::ActionUnsupported("AXPress".to_owned()))),
            Ok(Vec::new())
        );
        assert_eq!(
            listed_actions(Err(AXError::AttributeUnsupported(
                "AXActionNames".to_owned()
            ))),
            Ok(Vec::new())
        );
        assert_eq!(
            listed_actions(Ok(vec!["AXPress".to_owned()])),
            Ok(vec!["AXPress".to_owned()])
        );
        assert_eq!(
            listed_actions(Err(AXError::InvalidUIElement)),
            Err(ReadError::Gone)
        );
        assert_eq!(
            listed_actions(Err(AXError::CannotComplete)),
            Err(ReadError::TimedOut)
        );
        assert_eq!(
            listed_actions(Err(AXError::APIDisabled)),
            Err(ReadError::NotAllowed(Permission::Accessibility))
        );
    }

    #[test]
    fn an_attribute_not_offered_is_absent_and_other_errors_still_fail() {
        assert_eq!(
            absent_is_none::<i32>(Err(AXError::AttributeUnsupported(
                "AXVerticalScrollBar".to_owned()
            ))),
            Ok(None)
        );
        assert_eq!(absent_is_none::<i32>(Err(AXError::NoValue)), Ok(None));
        assert_eq!(
            absent_is_none::<i32>(Err(AXError::CannotComplete)),
            Err(ReadError::TimedOut)
        );
        assert_eq!(
            absent_is_none::<i32>(Err(AXError::InvalidUIElement)),
            Err(ReadError::Gone)
        );
    }

    #[test]
    fn no_value_for_the_keyboard_means_nothing_has_it() {
        assert_eq!(no_value_is_none::<i32>(Err(AXError::NoValue)), Ok(None));
        assert_eq!(no_value_is_none(Ok(Some(3))), Ok(Some(3)));
        assert_eq!(
            no_value_is_none::<i32>(Err(AXError::CannotComplete)),
            Err(ReadError::TimedOut)
        );
        assert_eq!(
            no_value_is_none::<i32>(Err(AXError::APIDisabled)),
            Err(ReadError::NotAllowed(Permission::Accessibility))
        );
    }

    fn search_field(x_pt: i32, width_pt: u32, label: &str) -> Target {
        Target {
            role: Role::TextField,
            label: Some(label.to_owned()),
            bounds: Rect {
                x_pt,
                y_pt: 8,
                width_pt,
                height_pt: 28,
            },
        }
    }

    #[test]
    fn a_field_that_moved_and_grew_on_getting_the_keyboard_keeps_its_id() {
        let window = WindowId::new(4);
        let grown = search_field(40, 600, "Search all");
        let last = Some((ElementId::new(9), window, Some(&grown)));
        assert_eq!(kept_id(None, last, &grown, window), Some(ElementId::new(9)));
        assert_eq!(
            kept_id(Some(ElementId::new(2)), last, &grown, window),
            Some(ElementId::new(2))
        );
        assert_eq!(kept_id(None, last, &grown, WindowId::new(5)), None);
        assert_eq!(
            kept_id(
                None,
                Some((ElementId::new(9), window, None)),
                &grown,
                window
            ),
            None
        );
    }

    #[test]
    fn two_different_fields_never_share_an_id() {
        let window = WindowId::new(4);
        let other = search_field(40, 600, "Message");
        let now = search_field(40, 600, "Search all");
        let last = Some((ElementId::new(9), window, Some(&other)));
        assert_eq!(kept_id(None, last, &now, window), None);
        assert_eq!(kept_id(None, None, &now, window), None);
    }

    #[test]
    fn each_call_gets_the_time_left_but_never_more_than_its_own_limit() {
        let now = Instant::now();
        assert_eq!(call_timeout(now + Duration::from_secs(5), now), Some(0.25));
        assert_eq!(
            call_timeout(now + Duration::from_millis(100), now),
            Some(0.1)
        );
        assert_eq!(call_timeout(now, now), None);
        assert_eq!(call_timeout(now, now + Duration::from_millis(1)), None);
    }

    #[test]
    fn only_the_part_inside_the_clip_shows() {
        let window = frame(0.0, 0.0, 100.0, 100.0);
        assert_eq!(
            frame(90.0, 90.0, 20.0, 20.0).inside(window),
            Some(frame(90.0, 90.0, 10.0, 10.0))
        );
        assert_eq!(frame(100.0, 0.0, 20.0, 20.0).inside(window), None);
        assert_eq!(frame(10.0, -30.0, 20.0, 20.0).inside(window), None);
        assert_eq!(frame(10.0, 10.0, 0.0, 20.0).inside(window), None);
    }

    #[test]
    fn frames_become_whole_points_and_nonsense_is_refused() {
        assert_eq!(
            frame(-10.4, 20.6, 30.5, 0.0).rect(),
            Some(Rect {
                x_pt: -10,
                y_pt: 21,
                width_pt: 31,
                height_pt: 0
            })
        );
        assert_eq!(frame(f64::NAN, 0.0, 1.0, 1.0).rect(), None);
        assert_eq!(frame(1.0e12, 0.0, 1.0, 1.0).rect(), None);
        assert_eq!(frame(0.0, 0.0, -5.0, 1.0).rect(), None);
    }

    #[test]
    fn accessibility_roles_map_to_contract_roles() {
        assert_eq!(role("AXButton", None), Role::Button);
        assert_eq!(role("AXRadioButton", Some("AXTabButton")), Role::Tab);
        assert_eq!(role("AXRadioButton", None), Role::Other);
        assert_eq!(role("AXTextField", Some("AXSearchField")), Role::TextField);
        assert_eq!(role("AXMenuItem", None), Role::MenuItem);
        assert_eq!(role("AXLink", None), Role::Link);
        assert_eq!(role("AXCheckBox", None), Role::Checkbox);
        assert_eq!(role("AXGroup", None), Role::Other);
    }

    #[test]
    fn lists_are_asked_only_for_the_rows_they_show() {
        assert_eq!(children_attribute("AXTable"), "AXVisibleRows");
        assert_eq!(children_attribute("AXOutline"), "AXVisibleRows");
        assert_eq!(children_attribute("AXList"), "AXVisibleChildren");
        assert_eq!(children_attribute("AXGroup"), "AXChildren");
        assert_eq!(shown_children(Some(vec![2]), vec![1, 2, 3]), [2]);
        assert_eq!(shown_children(None, vec![1, 2, 3]), [1, 2, 3]);
        assert_eq!(shown_children(Some(Vec::new()), vec![1, 2, 3]), [1, 2, 3]);
        assert_eq!(
            shown_children::<u8>(Some(Vec::new()), Vec::new()),
            Vec::<u8>::new()
        );
        assert!(clips("AXScrollArea"));
        assert!(!clips("AXGroup"));
    }

    #[test]
    fn the_label_is_the_first_readable_text() {
        assert_eq!(
            label([None, Some("  "), Some(" Send "), Some("x")]),
            Some("Send".to_owned())
        );
        assert_eq!(label([None, None, None, None]), None);
    }

    #[test]
    fn password_and_terminal_fields_are_marked() {
        assert_eq!(
            kind(
                true,
                "AXTextField",
                Some("AXSecureTextField"),
                None,
                Holder::default()
            ),
            ElementKind::Password
        );
        assert_eq!(
            kind(true, "AXTextField", None, None, Holder::default()),
            ElementKind::Terminal
        );
        assert_eq!(
            kind(
                false,
                "AXTextField",
                None,
                Some("Terminal 1"),
                Holder::default()
            ),
            ElementKind::Terminal
        );
        assert_eq!(
            kind(true, "AXButton", None, None, Holder::default()),
            ElementKind::Plain
        );
        assert_eq!(
            kind(false, "AXTextField", None, Some("Body"), Holder::default()),
            ElementKind::Plain
        );
    }

    #[test]
    fn nameless_containers_are_left_out() {
        assert!(!worth_listing(Role::Other, None));
        assert!(worth_listing(Role::Other, Some("Inbox")));
        assert!(worth_listing(Role::Button, None));
    }

    #[test]
    fn around_takes_two_named_neighbours_each_side() {
        let labels = [
            Some("a"),
            None,
            Some("b"),
            Some("c"),
            Some("me"),
            None,
            Some("d"),
            Some("e"),
            Some("f"),
        ]
        .map(|label| label.map(str::to_owned));
        assert_eq!(around(&labels, 4), ["b", "c", "d", "e"]);
        assert_eq!(around(&labels, 0), ["b", "c"]);
        assert_eq!(around(&labels, 8), ["d", "e"]);
    }

    #[test]
    fn a_window_keeps_its_id_while_it_stays_the_same() {
        let place = Some(frame(0.0, 0.0, 800.0, 600.0));
        assert_eq!(
            window_id(7, Some("Jotter"), place),
            window_id(7, Some("Jotter"), place)
        );
        assert_ne!(
            window_id(7, Some("Jotter"), place),
            window_id(8, Some("Jotter"), place)
        );
        assert_ne!(
            window_id(7, Some("Jotter"), place),
            window_id(7, Some("Planner"), place)
        );
        assert_ne!(
            window_id(7, Some("Jotter"), place),
            window_id(7, Some("Jotter"), Some(frame(1.0, 0.0, 800.0, 600.0)))
        );
    }

    #[test]
    fn accessibility_errors_map_to_port_errors() {
        assert_eq!(
            read_error(&AXError::APIDisabled),
            ReadError::NotAllowed(Permission::Accessibility)
        );
        assert_eq!(read_error(&AXError::CannotComplete), ReadError::TimedOut);
        assert_eq!(read_error(&AXError::InvalidUIElement), ReadError::Gone);
        assert_eq!(act_error(&AXError::CannotComplete), ActError::TimedOut);
        assert_eq!(
            act_error(&AXError::ActionUnsupported("AXPress".to_owned())),
            ActError::Refused
        );
        assert_eq!(act_error(&AXError::InvalidUIElement), ActError::Gone);
    }

    #[test]
    fn a_deadline_inside_a_read_keeps_what_was_found_and_only_a_refusal_fails_it() {
        assert_eq!(during(Ok(3)), Ok(During::Found(3)));
        assert_eq!(during::<u8>(Err(ReadError::Gone)), Ok(During::Skip));
        assert_eq!(during::<u8>(Err(ReadError::TimedOut)), Ok(During::Stop));
        let off = ReadError::NotAllowed(Permission::Accessibility);
        assert_eq!(during::<u8>(Err(off)), Err(off));
        assert_eq!(
            during::<u8>(Err(ReadError::Refused)),
            Err(ReadError::Refused)
        );
    }

    #[test]
    fn the_kept_element_is_pressed_only_while_it_is_unchanged() {
        let send = target(Role::Button, "Send", 10);
        let same = target(Role::Button, "Send", 10);
        assert_eq!(same_target(&send, Some(&same), Fit::Exact), Ok(()));
        assert_eq!(same_target(&send, None, Fit::Exact), Err(ActError::Gone));
        for other in [
            target(Role::Button, "Sent", 10),
            target(Role::Link, "Send", 10),
            target(Role::Button, "Send", 30),
        ] {
            assert_eq!(
                same_target(&send, Some(&other), Fit::Exact),
                Err(ActError::Changed)
            );
        }
    }

    #[test]
    fn text_is_read_from_a_field_that_grew_but_a_press_needs_the_same_bounds() {
        let field = target(Role::TextField, "Body", 10);
        let mut grown = target(Role::TextField, "Body", 10);
        grown.bounds.height_pt = 80;
        assert_eq!(same_target(&field, Some(&grown), Fit::SameOrigin), Ok(()));
        assert_eq!(
            same_target(&field, Some(&grown), Fit::Exact),
            Err(ActError::Changed)
        );
        let moved = target(Role::TextField, "Body", 30);
        assert_eq!(
            same_target(&field, Some(&moved), Fit::SameOrigin),
            Err(ActError::Changed)
        );
    }

    #[test]
    fn the_eyes_skip_a_sizeless_branch_outside_the_clip_and_enter_one_inside() {
        let clip = frame(0.0, 0.0, 100.0, 100.0);
        let outside = Some(frame(200.0, 0.0, 0.0, 0.0));
        let inside = Some(frame(40.0, 100.0, 0.0, 30.0));
        assert_eq!(
            Sizeless::EnteredInside.branch_clip(outside, clip, true),
            None
        );
        assert_eq!(
            Sizeless::EnteredInside.branch_clip(inside, clip, true),
            Some(clip)
        );
        assert_eq!(
            Sizeless::EnteredInside.branch_clip(None, clip, true),
            Some(clip)
        );
        assert_eq!(
            Sizeless::Entered.branch_clip(outside, clip, true),
            Some(clip)
        );
        let half = Some(frame(50.0, 0.0, 100.0, 100.0));
        assert_eq!(
            Sizeless::EnteredInside.branch_clip(half, clip, true),
            branch_clip(half, clip, true)
        );
    }

    #[test]
    fn a_branch_wholly_outside_the_clip_is_skipped_and_a_sizeless_one_is_entered() {
        let clip = frame(0.0, 0.0, 100.0, 100.0);
        assert_eq!(
            branch_clip(Some(frame(200.0, 0.0, 50.0, 50.0)), clip, false),
            None
        );
        assert_eq!(
            branch_clip(Some(frame(200.0, 0.0, 50.0, 50.0)), clip, true),
            None
        );
        assert_eq!(
            branch_clip(Some(frame(200.0, 0.0, 0.0, 0.0)), clip, true),
            Some(clip)
        );
        assert_eq!(branch_clip(None, clip, true), Some(clip));
        let half = frame(50.0, 0.0, 100.0, 100.0);
        assert_eq!(branch_clip(Some(half), clip, false), Some(clip));
        assert_eq!(
            branch_clip(Some(half), clip, true),
            Some(frame(50.0, 0.0, 50.0, 100.0))
        );
    }

    #[test]
    fn an_app_with_a_page_helper_renders_web_and_others_do_not() {
        assert!(renders_web([
            "Sparkle.framework",
            "Chatter Helper (Renderer).app"
        ]));
        assert!(renders_web(["Browser Helper (Renderer).app"]));
        assert!(!renders_web(["Sparkle.framework", "Helper.app"]));
        assert!(!renders_web([]));
    }

    #[test]
    fn a_read_back_says_whether_the_item_was_lost_or_only_not_selected() {
        assert_eq!(trace(&Ok(Selection::Changed)), "selected_changed");
        assert_eq!(trace(&Ok(Selection::Gone)), "selected_gone");
        assert_eq!(trace(&Ok(Selection::NotSelected)), "selected_no");
        assert_eq!(trace(&Ok(Selection::Selected)), "selected_yes");
        assert_eq!(trace(&Ok(Selection::Silent)), "selected_silent");
        assert_eq!(trace(&Err(ReadError::TimedOut)), "selected_unread");
    }
}
