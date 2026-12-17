//! The island's one-line text field, open to input methods.
//! Adapted from `examples/input.rs` of the gpui crate 0.3.0 (Apache-2.0); changed: the text model
//! moved to `draft.rs`, no panics, the island's own look, and no mouse-drag selection.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementId, ElementInputHandler, Entity,
    EntityInputHandler, FocusHandle, Focusable, GlobalElementId, InspectorElementId, LayoutId,
    MouseButton, MouseDownEvent, PaintQuad, Pixels, Point, ShapedLine, SharedString, Style,
    TextAlign, TextRun, UTF16Selection, UnderlineStyle, Window, actions, div, fill, hsla, point,
    prelude::*, px, relative, rgba, size,
};

use crate::island::draft::Draft;

actions!(
    field,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        Paste,
        Copy,
        Cut
    ]
);

pub const CONTEXT: &str = "Field";

pub struct Field {
    focus: FocusHandle,
    draft: Draft,
    placeholder: SharedString,
    shaped: Option<(ShapedLine, Bounds<Pixels>)>,
}

impl Field {
    pub fn new(placeholder: &'static str, cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            draft: Draft::default(),
            placeholder: placeholder.into(),
            shaped: None,
        }
    }

    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.clear();
        self.changed(window, cx);
    }

    fn changed(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn moved(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn step(&mut self, select: bool, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.draft.selected();
        let cursor = self.draft.cursor();
        let target = match (forward, select || selection.is_empty()) {
            (true, true) => self.draft.next_boundary(cursor),
            (false, true) => self.draft.previous_boundary(cursor),
            (true, false) => selection.end,
            (false, false) => selection.start,
        };
        if select {
            self.draft.select_to(target);
        } else {
            self.draft.move_to(target);
        }
        self.moved(window, cx);
    }

    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        self.step(false, false, window, cx);
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        self.step(false, true, window, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.step(true, false, window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.step(true, true, window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.select_all();
        self.moved(window, cx);
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.move_to(0);
        self.moved(window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.move_to(self.draft.text().len());
        self.moved(window, cx);
    }

    fn erase(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.draft.selected().is_empty() {
            let cursor = self.draft.cursor();
            let target = if forward {
                self.draft.next_boundary(cursor)
            } else {
                self.draft.previous_boundary(cursor)
            };
            if target == cursor {
                window.play_system_bell();
                return;
            }
            self.draft.select_to(target);
        }
        self.draft.replace(None, "");
        self.changed(window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        self.erase(false, window, cx);
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        self.erase(true, window, cx);
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.draft.replace(None, &text.replace('\n', " "));
            self.changed(window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let selected = self.draft.selected_text();
        if !selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
        }
    }

    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.draft.selected_text();
        if !selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
            self.draft.replace(None, "");
            self.changed(window, cx);
        }
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.offset_at(event.position);
        if event.modifiers.shift {
            self.draft.select_to(offset);
        } else {
            self.draft.move_to(offset);
        }
        self.moved(window, cx);
    }

    fn offset_at(&self, position: Point<Pixels>) -> usize {
        let Some((line, bounds)) = self.shaped.as_ref() else {
            return 0;
        };
        if line.text != self.draft.text() {
            return 0;
        }
        line.closest_index_for_x(position.x - bounds.left())
    }

    fn shaped_now(&self) -> Option<(&ShapedLine, &Bounds<Pixels>)> {
        self.shaped
            .as_ref()
            .filter(|(line, _)| line.text == self.draft.text())
            .map(|(line, bounds)| (line, bounds))
    }
}

impl EntityInputHandler for Field {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.draft.range_of_utf16(&range_utf16);
        *actual_range = Some(self.draft.utf16_range(&range));
        self.draft.text().get(range).map(str::to_owned)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.draft.utf16_range(&self.draft.selected()),
            reversed: self.draft.is_reversed(),
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.draft.select_utf16(&range_utf16);
        self.moved(window, cx);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.draft.len_utf16())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.draft
            .marked()
            .map(|range| self.draft.utf16_range(&range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.unmark();
        self.changed(window, cx);
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.draft.replace(range_utf16.as_ref(), new_text);
        self.changed(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.draft.replace_and_mark(
            range_utf16.as_ref(),
            new_text,
            new_selected_range_utf16.as_ref(),
        );
        self.changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (line, _) = self.shaped_now()?;
        let range = self.draft.range_of_utf16(&range_utf16);
        Some(Bounds::from_corners(
            point(bounds.left() + line.x_for_index(range.start), bounds.top()),
            point(bounds.left() + line.x_for_index(range.end), bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (line, bounds) = self.shaped_now()?;
        let local = bounds.localize(&point)?;
        Some(self.draft.utf16_of(line.closest_index_for_x(local.x)))
    }
}

impl Focusable for Field {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        FocusHandle::clone(&self.focus)
    }
}

impl Render for Field {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .w_full()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .line_height(px(24.))
            .text_size(px(17.))
            .child(Line { field: cx.entity() })
    }
}

struct Line {
    field: Entity<Field>,
}

struct Painted {
    line: Option<ShapedLine>,
    selection: Option<PaintQuad>,
    cursor: Option<PaintQuad>,
}

impl Element for Line {
    type RequestLayoutState = ();
    type PrepaintState = Painted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let field = self.field.read(cx);
        let style = window.text_style();
        let empty = field.draft.text().is_empty();
        let (shown, color): (SharedString, _) = if empty {
            (
                SharedString::clone(&field.placeholder),
                hsla(0., 0., 1., 0.4),
            )
        } else {
            (field.draft.text().to_owned().into(), style.color)
        };
        let run = TextRun {
            len: shown.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = match field.draft.marked().filter(|_| !empty) {
            Some(marked) => composing(&run, &marked),
            None => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window
            .text_system()
            .shape_line(shown, font_size, &runs, None);
        marks(line, &field.draft, bounds)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        painted: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = FocusHandle::clone(&self.field.read(cx).focus);
        window.handle_input(
            &focus,
            ElementInputHandler::new(bounds, Entity::clone(&self.field)),
            cx,
        );
        if let Some(selection) = painted.selection.take() {
            window.paint_quad(selection);
        }
        let Some(line) = painted.line.take() else {
            return;
        };
        let drawn = line
            .paint(
                bounds.origin,
                window.line_height(),
                TextAlign::Left,
                None,
                window,
                cx,
            )
            .is_ok();
        if focus.is_focused(window)
            && let Some(cursor) = painted.cursor.take()
        {
            window.paint_quad(cursor);
        }
        self.field.update(cx, |field, _| {
            field.shaped = drawn.then_some((line, bounds));
        });
    }
}

/// The cursor when nothing is selected, else the selection's highlight.
fn marks(line: ShapedLine, draft: &Draft, bounds: Bounds<Pixels>) -> Painted {
    let selected = draft.selected();
    if selected.is_empty() {
        let x = line.x_for_index(draft.cursor());
        let cursor = Bounds::new(
            point(bounds.left() + x, bounds.top()),
            size(px(2.), bounds.size.height),
        );
        return Painted {
            line: Some(line),
            selection: None,
            cursor: Some(fill(cursor, hsla(0.58, 0.9, 0.7, 1.))),
        };
    }
    let selection = Bounds::from_corners(
        point(
            bounds.left() + line.x_for_index(selected.start),
            bounds.top(),
        ),
        point(
            bounds.left() + line.x_for_index(selected.end),
            bounds.bottom(),
        ),
    );
    Painted {
        line: Some(line),
        selection: Some(fill(selection, rgba(0x5b8cff55))),
        cursor: None,
    }
}

fn composing(run: &TextRun, marked: &Range<usize>) -> Vec<TextRun> {
    let underline = UnderlineStyle {
        color: Some(run.color),
        thickness: px(1.),
        wavy: false,
    };
    [
        (marked.start, None),
        (marked.end - marked.start, Some(underline)),
        (run.len.saturating_sub(marked.end), None),
    ]
    .into_iter()
    .filter(|(len, _)| *len > 0)
    .map(|(len, underline)| TextRun {
        len,
        underline,
        ..run.clone()
    })
    .collect()
}
