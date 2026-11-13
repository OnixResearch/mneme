//! Application key chords that reach the shell before any widget.
//!
//! The pinned Iced text widgets insert the text of every key press, whatever
//! modifiers are held: `Alt+1` types `1` into the focused field and `Ctrl+2`
//! types `2` into the source editor, and the chord never reaches a keyboard
//! subscription because the widget captured it. [`KeyLayer`] wraps the whole
//! shell and is asked first, so a chord the application claims is a shortcut in
//! every focus state and is never typed into a note.

/// What the application does with one key press.
pub enum Claim<Message> {
    /// Publish the message and keep the key press from every widget.
    Take(Message),
    /// Publish the message and let the widgets handle the key press as well.
    Share(Message),
}

/// The function a [`KeyLayer`] asks about each key press.
type OnKeyPress<'a, Message> = Box<dyn Fn(&iced::keyboard::Event) -> Option<Claim<Message>> + 'a>;

/// A wrapper that offers every key press to the application before its content.
pub struct KeyLayer<'a, Message, Theme, Renderer> {
    content: iced::Element<'a, Message, Theme, Renderer>,
    on_key_press: OnKeyPress<'a, Message>,
}

impl<'a, Message, Theme, Renderer> KeyLayer<'a, Message, Theme, Renderer> {
    /// Wrap `content`. `on_key_press` returns `None` for a key press the
    /// application does not claim; the content then handles it as usual.
    pub fn new(
        content: impl Into<iced::Element<'a, Message, Theme, Renderer>>,
        on_key_press: impl Fn(&iced::keyboard::Event) -> Option<Claim<Message>> + 'a,
    ) -> Self {
        KeyLayer {
            content: content.into(),
            on_key_press: Box::new(on_key_press),
        }
    }

    /// Ask the application about `event`. Only key presses are offered.
    fn claim(&self, event: &iced::Event) -> Option<Claim<Message>> {
        let iced::Event::Keyboard(key) = event else {
            return None;
        };
        if !matches!(key, iced::keyboard::Event::KeyPressed { .. }) {
            return None;
        }
        (self.on_key_press)(key)
    }
}

impl<Message, Theme, Renderer> iced::advanced::Widget<Message, Theme, Renderer>
    for KeyLayer<'_, Message, Theme, Renderer>
where
    Renderer: iced::advanced::Renderer,
{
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
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        match self.claim(event) {
            Some(Claim::Take(message)) => {
                shell.publish(message);
                shell.capture_event();
                return;
            }
            Some(Claim::Share(message)) => shell.publish(message),
            None => {}
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::mouse::Cursor,
        viewport: &iced::Rectangle,
        renderer: &Renderer,
    ) -> iced::mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'b>,
        renderer: &Renderer,
        viewport: &iced::Rectangle,
        translation: iced::Vector,
    ) -> Option<iced::advanced::overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<'a, Message, Theme, Renderer> From<KeyLayer<'a, Message, Theme, Renderer>>
    for iced::Element<'a, Message, Theme, Renderer>
where
    Message: 'a,
    Theme: 'a,
    Renderer: 'a + iced::advanced::Renderer,
{
    fn from(layer: KeyLayer<'a, Message, Theme, Renderer>) -> Self {
        iced::Element::new(layer)
    }
}
