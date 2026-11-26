//! Application key chords that reach the shell before any widget.
//!
//! The pinned Iced text widgets insert the text of every key press, whatever
//! modifiers are held: `Alt+1` types `1` into the focused field and `Ctrl+2`
//! types `2` into the source editor, and the chord never reaches a keyboard
//! subscription because the widget captured it. [`KeyLayer`] wraps the whole
//! shell and is asked first, so a chord the application claims is a shortcut in
//! every focus state and is never typed into a note.

/// Built-in application chords, named by the commands the shell dispatches.
/// User overrides live in the `shortcuts` section of `window.json`.
pub const DEFAULT_SHORTCUTS: &[(&str, &str)] = &[
    ("back", "Ctrl+Alt+ArrowLeft"),
    ("forward", "Ctrl+Alt+ArrowRight"),
    ("open_today", "Ctrl+Alt+D"),
    ("return_to_result", "Alt+ArrowLeft"),
    ("next_note", "Alt+ArrowDown"),
    ("previous_note", "Alt+ArrowUp"),
    ("inspect_selected_result", "Alt+Enter"),
    ("context_links", "Alt+1"),
    ("context_properties", "Alt+2"),
    ("context_engine", "Alt+3"),
    ("context_outline", "Alt+4"),
    ("context_assistant", "Alt+5"),
    ("context_history", "Alt+6"),
    ("context_media", "Alt+7"),
    ("research_open", "Alt+8"),
    ("open_cluster_graph", "Alt+9"),
    ("passage_select", "Alt+Shift+C"),
    ("passage_copy", "Alt+Shift+Y"),
    ("passage_attach", "Alt+Shift+A"),
    ("research_edit", "Alt+Shift+E"),
    ("research_next", "Alt+Shift+ArrowRight"),
    ("research_previous", "Alt+Shift+ArrowLeft"),
    ("research_evidence", "Alt+Shift+Enter"),
    ("media_next", "Alt+."),
    ("media_previous", "Alt+,"),
    ("media_play", "Alt+L"),
    ("media_edit", "Alt+E"),
    ("accept_proposal", "Alt+A"),
    ("reject_proposal", "Alt+R"),
    ("graph_next", "Alt+J"),
    ("graph_previous", "Alt+K"),
    ("table_next", "Alt+N"),
    ("table_previous", "Alt+P"),
    ("table_next_cell", "Alt+C"),
    ("table_previous_cell", "Alt+V"),
    ("escape", "Escape"),
    ("commit_form", "Ctrl+Shift+Enter"),
    ("run_recall", "Ctrl+Enter"),
    ("focus_next", "Ctrl+Tab"),
    ("focus_previous", "Ctrl+Shift+Tab"),
    ("zoom_in", "Ctrl+Equal"),
    ("zoom_in", "Ctrl+Shift+Equal"),
    ("zoom_out", "Ctrl+Minus"),
    ("zoom_out", "Ctrl+Shift+Minus"),
    ("zoom_reset", "Ctrl+0"),
    ("save", "Ctrl+S"),
    ("refresh", "Ctrl+Shift+R"),
    ("redo", "Ctrl+Shift+Z"),
    ("redo", "Ctrl+Y"),
    ("undo", "Ctrl+Z"),
    ("find", "Ctrl+F"),
    ("filter_notes", "Ctrl+P"),
    ("open_palette", "Ctrl+K"),
    ("open_palette", "Ctrl+Shift+P"),
    ("open_switcher", "Ctrl+O"),
    ("close_tab", "Ctrl+W"),
    ("new_note", "Ctrl+N"),
    ("toggle_source", "Ctrl+E"),
    ("focus_editor", "Ctrl+1"),
    ("focus_property_name", "Ctrl+2"),
    ("focus_property_value", "Ctrl+3"),
    ("focus_table_filter", "Ctrl+4"),
    ("focus_graph_filter", "Ctrl+5"),
    ("focus_recall_query", "Ctrl+6"),
    ("focus_assistant_query", "Ctrl+7"),
    ("copy_block_link", "Ctrl+Shift+C"),
    ("move_item_up", "Alt+Shift+ArrowUp"),
    ("move_item_down", "Alt+Shift+ArrowDown"),
    ("collapse_item", "Ctrl+ArrowUp"),
    ("expand_item", "Ctrl+ArrowDown"),
    ("zoom_into_item", "Ctrl+."),
    ("zoom_out_of_item", "Ctrl+,"),
];

/// Chords reserved for editing text in the Iced text widgets.
const TEXT_WIDGET_SHORTCUTS: &[&str] = &[
    "Ctrl+A",
    "Ctrl+C",
    "Ctrl+V",
    "Ctrl+X",
    "Ctrl+Z",
    "Ctrl+Y",
    "Ctrl+Shift+Z",
    "Ctrl+R",
    "Ctrl+ArrowLeft",
    "Ctrl+ArrowRight",
    "Ctrl+Shift+ArrowLeft",
    "Ctrl+Shift+ArrowRight",
    "Ctrl+Backspace",
    "Ctrl+Delete",
    "Alt+Backspace",
    "Shift+Insert",
    "Escape",
    "Tab",
    "Shift+Tab",
    "Enter",
    "Shift+Enter",
];

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Chord {
    is_control: bool,
    is_alt: bool,
    is_shift: bool,
    key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ShortcutBinding {
    chord: Chord,
    command: String,
}

/// A validated set of application shortcuts and the default chords they replace.
#[derive(Clone, Debug, Default)]
pub struct Keymap {
    bindings: Vec<ShortcutBinding>,
    suppressed: Vec<Chord>,
}

impl Keymap {
    /// Build the effective keymap, retaining defaults when a remap is refused.
    pub fn resolve(
        defaults: &[(&str, &str)],
        overrides: Option<&std::collections::BTreeMap<String, String>>,
    ) -> (Keymap, Vec<String>) {
        let mut bindings = Vec::with_capacity(defaults.len());
        let override_count = overrides.map_or(0, |values| values.len());
        let mut diagnostics = Vec::with_capacity(defaults.len().saturating_add(override_count));
        for (command, value) in defaults {
            let Some(chord) = parse_chord(value) else {
                diagnostics.push(format!("built-in shortcut {value:?} is invalid"));
                continue;
            };
            bindings.push(ShortcutBinding {
                chord,
                command: (*command).to_owned(),
            });
        }
        let original = bindings.clone();
        let mut changed = Vec::with_capacity(override_count);
        if let Some(overrides) = overrides {
            for (command, value) in overrides {
                if !original.iter().any(|binding| binding.command == *command) {
                    diagnostics.push(format!("shortcut remap names unknown command {command:?}"));
                    continue;
                }
                let Some(chord) = parse_chord(value) else {
                    diagnostics.push(format!(
                        "shortcut remap for {command} has invalid chord {value:?}"
                    ));
                    continue;
                };
                let is_default = original
                    .iter()
                    .any(|binding| binding.command == *command && binding.chord == chord);
                if !is_default && is_reserved_chord(&chord) {
                    diagnostics.push(format!(
                        "shortcut remap for {command} uses a text-widget chord; keeping its default"
                    ));
                    continue;
                }
                if let Some(other) = bindings
                    .iter()
                    .find(|binding| binding.chord == chord && binding.command != *command)
                {
                    diagnostics.push(format!(
                        "shortcut remap for {command} conflicts with {}; keeping both defaults",
                        other.command
                    ));
                    continue;
                }
                if is_default {
                    continue;
                }
                bindings.retain(|binding| binding.command != *command);
                bindings.push(ShortcutBinding {
                    chord,
                    command: command.clone(),
                });
                changed.push(command.clone());
            }
        }
        let suppressed = original
            .iter()
            .filter(|binding| changed.contains(&binding.command))
            .filter(|binding| !bindings.iter().any(|active| active.chord == binding.chord))
            .map(|binding| binding.chord.clone())
            .collect();
        (
            Keymap {
                bindings,
                suppressed,
            },
            diagnostics,
        )
    }

    /// The application command on `event`, when its chord is active.
    pub fn command_for(&self, event: &iced::keyboard::Event) -> Option<&str> {
        let chord = event_chord(event)?;
        self.bindings
            .iter()
            .find(|binding| binding.chord == chord)
            .map(|binding| binding.command.as_str())
    }

    /// Whether a remapped default chord must not fall through to legacy handling.
    pub fn is_suppressed(&self, event: &iced::keyboard::Event) -> bool {
        let Some(chord) = event_chord(event) else {
            return false;
        };
        self.suppressed.contains(&chord)
    }

    /// Chords assigned to one named command, in display order.
    pub fn chords_for(&self, command: &str) -> Vec<String> {
        let mut chords: Vec<String> = self
            .bindings
            .iter()
            .filter(|binding| binding.command == command)
            .map(|binding| chord_label(&binding.chord))
            .collect();
        chords.sort();
        chords
    }
}

fn parse_chord(value: &str) -> Option<Chord> {
    let mut is_control = false;
    let mut is_alt = false;
    let mut is_shift = false;
    let mut key = None;
    for part in value.split('+') {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" if !is_control => is_control = true,
            "alt" if !is_alt => is_alt = true,
            "shift" if !is_shift => is_shift = true,
            "ctrl" | "control" | "alt" | "shift" => return None,
            "" => return None,
            _ if key.is_none() => key = parse_key(part),
            _ => return None,
        }
    }
    Some(Chord {
        is_control,
        is_alt,
        is_shift,
        key: key?,
    })
}

fn parse_key(value: &str) -> Option<String> {
    let named = match value.to_ascii_lowercase().as_str() {
        "escape" | "esc" => "Escape",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "arrowleft" | "left" => "ArrowLeft",
        "arrowright" | "right" => "ArrowRight",
        "arrowup" | "up" => "ArrowUp",
        "arrowdown" | "down" => "ArrowDown",
        "equal" => "=",
        "minus" => "-",
        "plus" => "+",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_owned());
    }
    let mut characters = value.chars();
    let character = characters.next()?;
    (characters.next().is_none() && character.is_ascii() && character != '+')
        .then(|| character.to_ascii_lowercase().to_string())
}

fn event_chord(event: &iced::keyboard::Event) -> Option<Chord> {
    let iced::keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };
    let key = match key.as_ref() {
        iced::keyboard::Key::Character(value) => parse_key(value)?,
        iced::keyboard::Key::Named(name) => match name {
            iced::keyboard::key::Named::Escape => "Escape".to_owned(),
            iced::keyboard::key::Named::Enter => "Enter".to_owned(),
            iced::keyboard::key::Named::Tab => "Tab".to_owned(),
            iced::keyboard::key::Named::Backspace => "Backspace".to_owned(),
            iced::keyboard::key::Named::Delete => "Delete".to_owned(),
            iced::keyboard::key::Named::ArrowLeft => "ArrowLeft".to_owned(),
            iced::keyboard::key::Named::ArrowRight => "ArrowRight".to_owned(),
            iced::keyboard::key::Named::ArrowUp => "ArrowUp".to_owned(),
            iced::keyboard::key::Named::ArrowDown => "ArrowDown".to_owned(),
            _ => return None,
        },
        iced::keyboard::Key::Unidentified => return None,
    };
    Some(Chord {
        is_control: modifiers.control(),
        is_alt: modifiers.alt(),
        is_shift: modifiers.shift(),
        key,
    })
}

fn is_reserved_chord(chord: &Chord) -> bool {
    TEXT_WIDGET_SHORTCUTS
        .iter()
        .filter_map(|value| parse_chord(value))
        .any(|reserved| reserved == *chord)
}

fn chord_label(chord: &Chord) -> String {
    let mut parts = Vec::with_capacity(4);
    if chord.is_control {
        parts.push("Ctrl".to_owned());
    }
    if chord.is_alt {
        parts.push("Alt".to_owned());
    }
    if chord.is_shift {
        parts.push("Shift".to_owned());
    }
    parts.push(match chord.key.as_str() {
        "Escape" => "Esc".to_owned(),
        "ArrowLeft" => "←".to_owned(),
        "ArrowRight" => "→".to_owned(),
        "ArrowUp" => "↑".to_owned(),
        "ArrowDown" => "↓".to_owned(),
        "=" => "=".to_owned(),
        "-" => "-".to_owned(),
        "+" => "+".to_owned(),
        key => key.to_ascii_uppercase(),
    });
    parts.join("+")
}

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
