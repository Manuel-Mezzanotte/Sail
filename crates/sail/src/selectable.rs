//! Text that can be selected with the mouse and copied with ⌘C, as in a web
//! page, keeping its colors: the developer tools' code, headers and values.
//!
//! The selection is gpui-base's, one for the whole window: its layer
//! (`TextSelectionLayer`) and ⌘C (`Copy`, in the `Root` context) are already
//! in every window's `Root`. Each piece of text joins it with a handle of its
//! own, kept in the element's state; copying a selection that spans several
//! pieces gives them in order (`order`), one per line. gpui-base's own
//! `SelectableText` paints one color only: this one takes `StyledText`'s
//! highlights, so colored code stays colored.

use std::cell::Cell;
use std::ops::Range;

use gpui::{
    App, BorderStyle, Bounds, Corners, Edges, Element, ElementId, GlobalElementId, HighlightStyle, Hitbox, HitboxBehavior,
    Hsla, InspectorElementId, IntoElement, LayoutId, PaintQuad, Pixels, Point, SharedString, StyledText, Window, hsla,
    transparent_black,
};
use gpui_base::{TextSelectionHandle, TextSelectionRegistration, TextSelectionRun};

pub struct Selectable {
    id: ElementId,
    text: SharedString,
    styled: StyledText,
    order: u64,
}

impl Selectable {
    /// Text in the color and font of its parent.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        let text = text.into();
        Self { id: id.into(), styled: StyledText::new(text.clone()), text, order: 0 }
    }

    /// Text made of pieces, each in its color: a line of colored code.
    pub fn colored<S: AsRef<str>>(id: impl Into<ElementId>, pieces: impl IntoIterator<Item = (S, Hsla)>) -> Self {
        let mut text = String::new();
        let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        for (piece, color) in pieces {
            let start = text.len();
            text.push_str(piece.as_ref());
            highlights.push((start..text.len(), HighlightStyle { color: Some(color), ..Default::default() }));
        }
        let text = SharedString::from(text);
        Self { id: id.into(), styled: StyledText::new(text.clone()).with_highlights(highlights), text, order: 0 }
    }

    /// Where this piece comes among the others when a selection spans them.
    pub fn order(mut self, order: u64) -> Self {
        self.order = order;
        self
    }

    /// The next place in reading order: pieces made one after the other
    /// since `start_reading_order` are copied in the order they were made.
    pub fn in_reading_order(self) -> Self {
        let order = READING.with(|next| {
            next.set(next.get() + 1);
            next.get()
        });
        self.order(order)
    }
}

thread_local! {
    static READING: Cell<u64> = const { Cell::new(0) };
}

/// Starts counting the reading order again: call it where a view starts
/// drawing its selectable texts, so each frame numbers them the same way.
pub fn start_reading_order() {
    READING.with(|next| next.set(0));
}

/// The selection's color: Sail's blue, see-through so the text stays legible.
fn selection_color() -> Hsla {
    hsla(212. / 360., 0.90, 0.60, 0.38)
}

/// The rectangles a selection from `start` to `end` covers, line by line.
fn quads(start: Point<Pixels>, end: Point<Pixels>, bounds: Bounds<Pixels>, line_height: Pixels) -> Vec<Bounds<Pixels>> {
    if start.y == end.y {
        return vec![Bounds::from_corners(start, Point::new(end.x, end.y + line_height))];
    }
    let mut quads = vec![Bounds::from_corners(start, Point::new(bounds.right(), start.y + line_height))];
    if end.y > start.y + line_height {
        quads.push(Bounds::from_corners(Point::new(bounds.left(), start.y + line_height), Point::new(bounds.right(), end.y)));
    }
    quads.push(Bounds::from_corners(Point::new(bounds.left(), end.y), Point::new(end.x, end.y + line_height)));
    quads
}

impl IntoElement for Selectable {
    type Element = Self;

    fn into_element(self) -> Self::Element {
        self
    }
}

impl Element for Selectable {
    type RequestLayoutState = TextSelectionHandle;
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        // The handle lives as long as the element does, frame after frame.
        let handle = window.with_element_state(global_id.expect("a selectable text has an id"), |kept: Option<TextSelectionHandle>, _| {
            let handle = kept.unwrap_or_else(|| TextSelectionHandle::new(self.text.clone(), cx));
            (handle.clone(), handle)
        });
        let (layout, ()) = self.styled.request_layout(global_id, inspector_id, window, cx);
        (layout, handle)
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        handle: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.styled.prepaint(global_id, inspector_id, bounds, &mut (), window, cx);
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
        let registration = TextSelectionRegistration::new(hitbox.clone(), bounds)
            .with_document_order(self.order)
            .with_text_bounds(vec![bounds])
            .with_rendered_element(handle, window, cx);
        handle.register(registration, window, cx);
        hitbox
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        handle: &mut Self::RequestLayoutState,
        _: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let layout = self.styled.layout().clone();
        let projection = handle.update_runs(&[TextSelectionRun::new(self.text.clone(), layout.clone(), bounds).with_document_order(self.order)], cx);
        for range in projection.ranges().iter().flatten() {
            let (Some(start), Some(end)) = (layout.position_for_index(range.start), layout.position_for_index(range.end)) else {
                continue;
            };
            for quad in quads(start, end, layout.bounds(), layout.line_height()) {
                window.paint_quad(PaintQuad {
                    bounds: quad,
                    background: selection_color().into(),
                    corner_radii: Corners::default(),
                    border_widths: Edges::default(),
                    border_color: transparent_black(),
                    border_style: BorderStyle::default(),
                });
            }
        }
        self.styled.paint(global_id, inspector_id, bounds, &mut (), &mut (), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use gpui::{point, px, size};

    use super::*;

    #[test]
    fn a_selection_over_three_lines_covers_the_middle_one_whole() {
        let bounds = Bounds::new(point(px(10.), px(20.)), size(px(100.), px(100.)));
        let quads = quads(point(px(40.), px(20.)), point(px(30.), px(80.)), bounds, px(20.));
        assert_eq!(
            quads,
            vec![
                Bounds::from_corners(point(px(40.), px(20.)), point(px(110.), px(40.))),
                Bounds::from_corners(point(px(10.), px(40.)), point(px(110.), px(80.))),
                Bounds::from_corners(point(px(10.), px(80.)), point(px(30.), px(100.))),
            ]
        );
    }

    use gpui::{Context, InteractiveElement as _, Modifiers, MouseButton, ParentElement as _, Render, Styled as _, TestAppContext, div};
    use gpui_base::{TextSelection, TextSelectionLayer};

    /// Two lines of colored code, and below two rows of name and value, as
    /// the developer tools draw them.
    struct Tools;

    impl Render for Tools {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let red = hsla(0., 0.8, 0.6, 1.);
            let blue = hsla(0.6, 0.8, 0.6, 1.);
            start_reading_order();
            let row = |name: &str, value: &str| {
                div()
                    .h(px(20.))
                    .flex()
                    .child(div().w(px(100.)).child(Selectable::new("name", name.to_string()).in_reading_order()))
                    .child(div().w(px(200.)).child(Selectable::new("value", value.to_string()).in_reading_order()))
            };
            div()
                .size_full()
                .child(TextSelectionLayer)
                .child(
                    div()
                        .w(px(300.))
                        .flex()
                        .flex_col()
                        .child(div().h(px(20.)).child(Selectable::colored(("code", 1usize), [("{\"a\": ", red), ("1,", blue)]).order(1)))
                        .child(div().h(px(20.)).child(Selectable::colored(("code", 2usize), [("\"b\": 2}", red)]).order(2)))
                        .child(div().id(("row", 0usize)).child(row("Stato", "200 OK")))
                        .child(div().id(("row", 1usize)).child(row("Tipo", "application/json"))),
                )
        }
    }

    fn drag(cx: &mut gpui::VisualTestContext, from: (f32, f32), to: (f32, f32)) -> String {
        cx.simulate_mouse_down(point(px(from.0), px(from.1)), MouseButton::Left, Modifiers::default());
        cx.simulate_mouse_move(point(px(to.0), px(to.1)), Some(MouseButton::Left), Modifiers::default());
        cx.simulate_mouse_up(point(px(to.0), px(to.1)), MouseButton::Left, Modifiers::default());
        cx.update(|window, cx| {
            let _ = window.draw(cx);
            TextSelection::selected_text(window, cx)
        })
    }

    #[gpui::test]
    fn a_drag_over_two_lines_of_code_copies_both(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Tools);
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert_eq!(drag(cx, (1., 10.), (299., 30.)), "{\"a\": 1,\n\"b\": 2}");
    }

    #[gpui::test]
    fn a_drag_over_two_rows_copies_names_and_values_in_reading_order(cx: &mut TestAppContext) {
        let (_, cx) = cx.add_window_view(|_, _| Tools);
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert_eq!(drag(cx, (1., 50.), (299., 70.)), "Stato\n200 OK\nTipo\napplication/json");
    }

    /// The same text inside a panel that stops every press, as the
    /// developer tools did before the 4th of December.
    struct Stopping;

    impl Render for Stopping {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(TextSelectionLayer).child(
                div()
                    .w(px(300.))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(div().h(px(20.)).child(Selectable::new("code", "{\"a\": 1}"))),
            )
        }
    }

    #[gpui::test]
    fn a_press_stopped_on_the_way_never_starts_a_selection(cx: &mut TestAppContext) {
        // The selection starts after every element has heard the press:
        // no element around selectable text may stop it.
        let (_, cx) = cx.add_window_view(|_, _| Stopping);
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        assert_eq!(drag(cx, (1., 10.), (299., 10.)), "");
    }

    #[gpui::test]
    fn a_click_without_dragging_selects_nothing(cx: &mut TestAppContext) {
        // So a click on a style or an attribute still opens it to edit.
        let (_, cx) = cx.add_window_view(|_, _| Tools);
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        drag(cx, (20., 10.), (20., 10.));
        assert!(!cx.update(TextSelection::has_selection));
    }

    #[test]
    fn colored_pieces_make_one_text() {
        let line = Selectable::colored("line", [("\"a\"", hsla(0., 0., 1., 1.)), (": ", hsla(0., 0., 0.5, 1.)), ("1", hsla(0.5, 0.5, 0.5, 1.))]);
        assert_eq!(line.text.as_ref(), "\"a\": 1");
    }
}
