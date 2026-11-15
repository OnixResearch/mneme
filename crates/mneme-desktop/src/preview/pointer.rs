//! Which link of a rich text the pointer is over.
//!
//! iced's rich text opens a link when it is clicked but does not say which
//! link the pointer is over. [`Watch`] wraps a rich text, lays the same spans
//! out in a paragraph of its own to find the span under the pointer, and
//! publishes a message whenever the hovered link changes: the link the pointer
//! left and the link it entered, so that leaving one text and entering another
//! in the same event cannot be read in the wrong order.

/// The message a [`Watch`] publishes for the link left and the link entered.
type Change<'a, Message> = Box<dyn Fn(Option<String>, Option<String>) -> Message + 'a>;

/// A rich text that reports the link under the pointer.
pub struct Watch<'a, Message, Theme, Renderer>
where
    Renderer: iced::advanced::text::Renderer,
{
    content: iced::Element<'a, Message, Theme, Renderer>,
    spans: Vec<iced::advanced::text::Span<'static, String, Renderer::Font>>,
    size: iced::Pixels,
    width: iced::Length,
    on_change: Change<'a, Message>,
}

impl<'a, Message, Theme, Renderer> Watch<'a, Message, Theme, Renderer>
where
    Renderer: iced::advanced::text::Renderer,
{
    /// Watch `content`, a rich text laid out at `size` and `width` from
    /// `spans` in the renderer's default font. The spans that carry a link are
    /// the ones reported; `on_change` receives the link left and the link
    /// entered.
    pub fn new(
        content: impl Into<iced::Element<'a, Message, Theme, Renderer>>,
        spans: Vec<iced::advanced::text::Span<'static, String, Renderer::Font>>,
        size: impl Into<iced::Pixels>,
        width: iced::Length,
        on_change: impl Fn(Option<String>, Option<String>) -> Message + 'a,
    ) -> Self {
        Watch {
            content: content.into(),
            spans,
            size: size.into(),
            width,
            on_change: Box::new(on_change),
        }
    }
}

/// A watch's own layout of the spans and the link it last reported.
struct Seen<P: iced::advanced::text::Paragraph> {
    paragraph: P,
    spans: Vec<iced::advanced::text::Span<'static, String, P::Font>>,
    hovered: Option<String>,
}

impl<Message, Theme, Renderer> Watch<'_, Message, Theme, Renderer>
where
    Renderer: iced::advanced::text::Renderer,
{
    /// Lay the spans out within `bounds` as the rich text does, reusing the
    /// previous layout when only the bounds changed.
    fn lay_out(
        &self,
        seen: &mut Seen<Renderer::Paragraph>,
        renderer: &Renderer,
        bounds: iced::Size,
    ) {
        let font = renderer.default_font();
        let spans = self.spans.as_slice();
        if seen.spans != self.spans {
            seen.paragraph =
                iced::advanced::text::Paragraph::with_spans(laid(spans, bounds, self.size, font));
            seen.spans.clone_from(&self.spans);
            return;
        }
        match iced::advanced::text::Paragraph::compare(
            &seen.paragraph,
            laid((), bounds, self.size, font),
        ) {
            iced::advanced::text::Difference::None => {}
            iced::advanced::text::Difference::Bounds => {
                iced::advanced::text::Paragraph::resize(&mut seen.paragraph, bounds);
            }
            iced::advanced::text::Difference::Shape => {
                seen.paragraph = iced::advanced::text::Paragraph::with_spans(laid(
                    spans, bounds, self.size, font,
                ));
            }
        }
    }
}

/// `content` laid out as iced's rich text lays out its spans, with its
/// default line height and word wrapping.
fn laid<Content, Font>(
    content: Content,
    bounds: iced::Size,
    size: iced::Pixels,
    font: Font,
) -> iced::advanced::Text<Content, Font> {
    iced::advanced::Text {
        content,
        bounds,
        size,
        line_height: iced::widget::text::LineHeight::Relative(1.3),
        font,
        align_x: iced::advanced::text::Alignment::Default,
        align_y: iced::alignment::Vertical::Top,
        shaping: iced::widget::text::Shaping::Advanced,
        wrapping: iced::widget::text::Wrapping::Word,
    }
}

impl<Message, Theme, Renderer> iced::advanced::Widget<Message, Theme, Renderer>
    for Watch<'_, Message, Theme, Renderer>
where
    Renderer: iced::advanced::text::Renderer,
{
    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<Seen<Renderer::Paragraph>>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(Seen::<Renderer::Paragraph> {
            paragraph: <Renderer::Paragraph as Default>::default(),
            spans: Vec::new(),
            hovered: None,
        })
    }

    fn children(&self) -> Vec<iced::advanced::widget::Tree> {
        vec![iced::advanced::widget::Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> iced::Size<iced::Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        let Some(child) = tree.children.first_mut() else {
            return iced::advanced::layout::Node::new(iced::Size::ZERO);
        };
        let node = self.content.as_widget_mut().layout(child, renderer, limits);
        let bounds = limits.width(self.width).height(iced::Length::Shrink).max();
        self.lay_out(
            tree.state.downcast_mut::<Seen<Renderer::Paragraph>>(),
            renderer,
            bounds,
        );
        node
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        if let Some(child) = tree.children.first_mut() {
            self.content.as_widget_mut().update(
                child, event, layout, cursor, renderer, clipboard, shell, viewport,
            );
        }
        if !matches!(event, iced::Event::Mouse(_)) {
            return;
        }
        let seen = tree.state.downcast_mut::<Seen<Renderer::Paragraph>>();
        let hovered = cursor
            .position_in(layout.bounds())
            .and_then(|point| iced::advanced::text::Paragraph::hit_span(&seen.paragraph, point))
            .and_then(|index| self.spans.get(index))
            .and_then(|span| span.link.clone());
        if hovered != seen.hovered {
            let left = std::mem::replace(&mut seen.hovered, hovered.clone());
            shell.publish((self.on_change)(left, hovered));
        }
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &Renderer,
    ) -> iced::mouse::Interaction {
        tree.children
            .first()
            .map_or(iced::mouse::Interaction::None, |child| {
                self.content
                    .as_widget()
                    .mouse_interaction(child, layout, cursor, viewport, renderer)
            })
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        if let Some(child) = tree.children.first() {
            self.content
                .as_widget()
                .draw(child, renderer, theme, style, layout, cursor, viewport);
        }
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        if let Some(child) = tree.children.first_mut() {
            self.content
                .as_widget_mut()
                .operate(child, layout, renderer, operation);
        }
    }
}

impl<'a, Message, Theme, Renderer> From<Watch<'a, Message, Theme, Renderer>>
    for iced::Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: iced::advanced::text::Renderer + 'a,
{
    fn from(watch: Watch<'a, Message, Theme, Renderer>) -> Self {
        iced::Element::new(watch)
    }
}
