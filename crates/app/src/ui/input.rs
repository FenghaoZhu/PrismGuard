//! A one-line text field (the search boxes): typing, the Chinese input method (its candidate window is placed at the
//! caret), selecting with the mouse or Shift, copy, cut, paste, Esc to clear. GPUI 0.3 has no text field of its own;
//! this follows GPUI's example `examples/input.rs` (Apache-2.0), cut down to what a search box needs.
use gpui::*;
use std::ops::Range;

actions!(text_field, [Backspace, Delete, Left, Right, SelectLeft, SelectRight, SelectAll, Home, End, Paste, Cut, Copy, Clear]);

/// The keys of every text field; called once when the program starts
pub fn bind(cx: &mut App) {
    let k = Some("TextField");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, k),
        KeyBinding::new("delete", Delete, k),
        KeyBinding::new("left", Left, k),
        KeyBinding::new("right", Right, k),
        KeyBinding::new("shift-left", SelectLeft, k),
        KeyBinding::new("shift-right", SelectRight, k),
        KeyBinding::new("ctrl-a", SelectAll, k),
        KeyBinding::new("home", Home, k),
        KeyBinding::new("end", End, k),
        KeyBinding::new("ctrl-v", Paste, k),
        KeyBinding::new("ctrl-x", Cut, k),
        KeyBinding::new("ctrl-c", Copy, k),
        KeyBinding::new("escape", Clear, k),
    ]);
}

pub struct TextField {
    pub focus: FocusHandle,
    pub text: SharedString,
    placeholder: SharedString,
    /// Colours: the text, the placeholder, the caret and the selection
    colors: [Hsla; 4],
    selected: Range<usize>,
    reversed: bool,
    /// The input method's text not yet confirmed
    marked: Option<Range<usize>>,
    last_line: Option<ShapedLine>,
    last_bounds: Option<Bounds<Pixels>>,
    selecting: bool,
}

impl TextField {
    /// Text, hint, caret and selection colours, after the window's look changed
    pub fn set_colors(&mut self, colors: [Hsla; 4]) {
        self.colors = colors;
    }

    pub fn new(placeholder: impl Into<SharedString>, colors: [Hsla; 4], cx: &mut Context<Self>) -> TextField {
        TextField { focus: cx.focus_handle(), text: "".into(), placeholder: placeholder.into(), colors, selected: 0..0, reversed: false, marked: None, last_line: None, last_bounds: None, selecting: false }
    }

    pub fn set_placeholder(&mut self, p: impl Into<SharedString>) {
        self.placeholder = p.into();
    }

    /// The text, trimmed and in lower case, for matching
    pub fn query(&self) -> String {
        self.text.trim().to_lowercase()
    }

    pub fn set_text(&mut self, t: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.text = t.into();
        self.selected = self.text.len()..self.text.len();
        self.reversed = false;
        self.marked = None;
        cx.notify();
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.text = "".into();
        self.selected = 0..0;
        self.reversed = false;
        self.marked = None;
        cx.notify();
    }

    fn cursor(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }

    fn prev(&self, at: usize) -> usize {
        self.text[..at].char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
    }

    fn next(&self, at: usize) -> usize {
        self.text[at..].chars().next().map(|c| at + c.len_utf8()).unwrap_or(self.text.len())
    }

    fn move_to(&mut self, at: usize, cx: &mut Context<Self>) {
        self.selected = at..at;
        self.reversed = false;
        cx.notify();
    }

    fn select_to(&mut self, at: usize, cx: &mut Context<Self>) {
        if self.reversed { self.selected.start = at } else { self.selected.end = at }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        cx.notify();
    }

    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected.is_empty() { self.prev(self.cursor()) } else { self.selected.start };
        self.move_to(to, cx);
    }

    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let to = if self.selected.is_empty() { self.next(self.selected.end) } else { self.selected.end };
        self.move_to(to, cx);
    }

    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.prev(self.cursor()), cx);
    }

    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next(self.cursor()), cx);
    }

    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.text.len(), cx);
    }

    fn home(&mut self, _: &Home, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, cx);
    }

    fn end(&mut self, _: &End, _: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.text.len(), cx);
    }

    fn backspace(&mut self, _: &Backspace, w: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.prev(self.cursor()), cx);
        }
        self.replace_text_in_range(None, "", w, cx);
    }

    fn delete(&mut self, _: &Delete, w: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            self.select_to(self.next(self.cursor()), cx);
        }
        self.replace_text_in_range(None, "", w, cx);
    }

    fn paste(&mut self, _: &Paste, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(t) = cx.read_from_clipboard().and_then(|i| i.text()) {
            self.replace_text_in_range(None, &t.replace(['\r', '\n'], " "), w, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.selected.clone()].to_string()));
        }
    }

    fn cut(&mut self, _: &Cut, w: &mut Window, cx: &mut Context<Self>) {
        if !self.selected.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.text[self.selected.clone()].to_string()));
            self.replace_text_in_range(None, "", w, cx);
        }
    }

    fn clear_key(&mut self, _: &Clear, _: &mut Window, cx: &mut Context<Self>) {
        self.clear(cx);
    }

    fn index_at(&self, p: Point<Pixels>) -> usize {
        match (&self.last_bounds, &self.last_line) {
            (Some(b), Some(l)) if !self.text.is_empty() => l.closest_index_for_x(p.x - b.left()),
            _ => 0,
        }
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        self.selecting = true;
        w.focus(&self.focus, cx);
        if e.modifiers.shift { self.select_to(self.index_at(e.position), cx) } else { self.move_to(self.index_at(e.position), cx) }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.select_to(self.index_at(e.position), cx);
        }
    }

    fn to_utf16(&self, at: usize) -> usize {
        self.text[..at.min(self.text.len())].encode_utf16().count()
    }

    fn from_utf16(&self, at: usize) -> usize {
        let mut n = 0;
        for (i, c) in self.text.char_indices() {
            if n >= at {
                return i;
            }
            n += c.len_utf16();
        }
        self.text.len()
    }

    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.to_utf16(r.start)..self.to_utf16(r.end)
    }

    fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.from_utf16(r.start)..self.from_utf16(r.end)
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(&mut self, r: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let r = self.range_from_utf16(&r);
        actual.replace(self.range_to_utf16(&r));
        Some(self.text[r].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: self.range_to_utf16(&self.selected), reversed: self.reversed })
    }

    fn set_selected_text_range(&mut self, r: Range<usize>, _: &mut Window, cx: &mut Context<Self>) {
        self.selected = self.range_from_utf16(&r);
        self.reversed = false;
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.text.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.marked = None;
        cx.notify();
    }

    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, _: &mut Window, cx: &mut Context<Self>) {
        let r = r.as_ref().map(|r| self.range_from_utf16(r)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        self.text = format!("{}{new}{}", &self.text[..r.start], &self.text[r.end..]).into();
        self.selected = r.start + new.len()..r.start + new.len();
        self.reversed = false;
        self.marked = None;
        cx.notify();
    }

    fn replace_and_mark_text_in_range(&mut self, r: Option<Range<usize>>, new: &str, sel: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let r = r.as_ref().map(|r| self.range_from_utf16(r)).or(self.marked.clone()).unwrap_or(self.selected.clone());
        self.text = format!("{}{new}{}", &self.text[..r.start], &self.text[r.end..]).into();
        self.marked = (!new.is_empty()).then(|| r.start..r.start + new.len());
        let start16 = self.to_utf16(r.start);
        let len16 = new.encode_utf16().count();
        self.selected = sel.map(|s| self.range_from_utf16(&(start16 + s.start.min(len16)..start16 + s.end.min(len16)))).unwrap_or(r.start + new.len()..r.start + new.len());
        self.reversed = false;
        cx.notify();
    }

    fn bounds_for_range(&mut self, r: Range<usize>, b: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let line = self.last_line.as_ref()?;
        let r = self.range_from_utf16(&r);
        Some(Bounds::from_corners(point(b.left() + line.x_for_index(r.start), b.top()), point(b.left() + line.x_for_index(r.end), b.bottom())))
    }

    fn character_index_for_point(&mut self, p: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let local = self.last_bounds?.localize(&p)?;
        let i = self.last_line.as_ref()?.closest_index_for_x(local.x);
        Some(self.to_utf16(i))
    }
}

/// The line of text itself, with the caret and the selection
struct Line(Entity<TextField>);

struct Painted {
    line: Option<ShapedLine>,
    caret: Option<PaintQuad>,
    selection: Option<PaintQuad>,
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

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, w: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut s = Style::default();
        s.size.width = relative(1.).into();
        s.size.height = w.line_height().into();
        (w.request_layout(s, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), w: &mut Window, cx: &mut App) -> Painted {
        let f = self.0.read(cx);
        let style = w.text_style();
        let [text_color, hint, caret_color, sel_color] = f.colors;
        let (shown, color) = if f.text.is_empty() { (f.placeholder.clone(), hint) } else { (f.text.clone(), text_color) };
        let run = TextRun { len: shown.len(), font: style.font(), color, background_color: None, underline: None, strikethrough: None };
        let runs = match &f.marked {
            Some(m) if !f.text.is_empty() => [TextRun { len: m.start, ..run.clone() }, TextRun { len: m.end - m.start, underline: Some(UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false }), ..run.clone() }, TextRun { len: shown.len() - m.end, ..run }].into_iter().filter(|r| r.len > 0).collect(),
            _ => vec![run],
        };
        let size = style.font_size.to_pixels(w.rem_size());
        let line = w.text_system().shape_line(shown, size, &runs, None);
        let (caret, selection) = if f.text.is_empty() {
            (Some(fill(Bounds::new(point(b.left(), b.top() + px(2.)), size_of(px(1.5), b.size.height - px(4.))), caret_color)), None)
        } else if f.selected.is_empty() {
            (Some(fill(Bounds::new(point(b.left() + line.x_for_index(f.cursor()), b.top() + px(2.)), size_of(px(1.5), b.size.height - px(4.))), caret_color)), None)
        } else {
            (None, Some(fill(Bounds::from_corners(point(b.left() + line.x_for_index(f.selected.start), b.top()), point(b.left() + line.x_for_index(f.selected.end), b.bottom())), sel_color)))
        };
        Painted { line: Some(line), caret, selection }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, b: Bounds<Pixels>, _: &mut (), p: &mut Painted, w: &mut Window, cx: &mut App) {
        let focus = self.0.read(cx).focus.clone();
        w.handle_input(&focus, ElementInputHandler::new(b, self.0.clone()), cx);
        if let Some(s) = p.selection.take() {
            w.paint_quad(s);
        }
        let Some(line) = p.line.take() else { return };
        let _ = line.paint(b.origin, w.line_height(), TextAlign::Left, None, w, cx);
        if focus.is_focused(w)
            && let Some(c) = p.caret.take()
        {
            w.paint_quad(c);
        }
        let empty = self.0.read(cx).text.is_empty();
        self.0.update(cx, |f, _| {
            f.last_line = (!empty).then_some(line);
            f.last_bounds = Some(b);
        });
    }
}

fn size_of(w: Pixels, h: Pixels) -> Size<Pixels> {
    size(w, h)
}

impl Focusable for TextField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .overflow_hidden()
            .key_context("TextField")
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
            .on_action(cx.listener(Self::clear_key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .line_height(px(20.))
            .child(Line(cx.entity()))
    }
}
