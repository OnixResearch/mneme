//! Bounded Mermaid flowchart and sequence-diagram parsing and layout.

/// The largest Mermaid source block accepted by the parser.
#[allow(unknown_lints, usize_in_public_api)] // bounded diagram bytes
pub const SOURCE_LIMIT: usize = 16 * 1024;
const LINE_LIMIT: usize = 128;
const ITEM_LIMIT: usize = 64;

/// One supported deterministic diagram model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Model {
    Flowchart {
        direction: Direction,
        nodes: Vec<Node>,
        edges: Vec<Edge>,
    },
    Sequence {
        participants: Vec<Participant>,
        events: Vec<Event>,
    },
}

/// A supported flowchart orientation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    TopDown,
    LeftRight,
}

/// A flowchart node's supported shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Box,
    Rounded,
    Diamond,
}

/// A flowchart node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub shape: Shape,
}

/// A directed, undirected, dashed or thick flowchart edge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edge {
    pub from: u16,
    pub to: u16,
    pub label: String,
    pub kind: EdgeKind,
}

/// The visual style of one flowchart edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeKind {
    Arrow,
    Plain,
    DashedArrow,
    ThickArrow,
}

/// A named lifeline in a sequence diagram.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Participant {
    pub id: String,
    pub label: String,
}

/// A sequence-diagram note or message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Message {
        from: u16,
        to: u16,
        text: String,
        is_dashed: bool,
    },
    Note {
        from: u16,
        to: u16,
        text: String,
    },
}

/// A deterministic diagram drawing plan in logical pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawing {
    pub width: u32,
    pub height: u32,
    pub nodes: Vec<PlacedNode>,
    pub edges: Vec<PlacedEdge>,
    pub participants: Vec<PlacedParticipant>,
    pub events: Vec<PlacedEvent>,
}

/// A node's rectangle in a flowchart drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedNode {
    pub index: u16,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub shape: Shape,
    pub label: String,
}

/// An edge's endpoints and label in a flowchart drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedEdge {
    pub from: (u32, u32),
    pub to: (u32, u32),
    pub label: String,
    pub kind: EdgeKind,
}

/// A participant's lifeline position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlacedParticipant {
    pub x: u32,
    pub label: String,
}

/// One placed sequence message or note.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlacedEvent {
    Message {
        from: u32,
        to: u32,
        y: u32,
        text: String,
        is_dashed: bool,
    },
    Note {
        from: u32,
        to: u32,
        y: u32,
        text: String,
    },
}

/// The parser result and measured input work.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub result: Result<Model, String>,
    #[allow(unknown_lints, usize_in_public_api)] // bounded diagram parsing work counter
    pub steps: usize,
}

/// Parse a Mermaid flowchart or sequence diagram. Other kinds and malformed
/// input are returned as a reason for showing their original source.
pub fn parse(source: &str) -> Outcome {
    if source.len() > SOURCE_LIMIT {
        return Outcome {
            result: Err("diagram source or line limit reached".to_owned()),
            steps: 0,
        };
    }
    let lines: Vec<&str> = source.lines().collect();
    let Some(steps) = source.len().checked_add(lines.len()) else {
        return Outcome {
            result: Err("diagram source or line limit reached".to_owned()),
            steps: 0,
        };
    };
    if lines.len() > LINE_LIMIT {
        return Outcome {
            result: Err("diagram source or line limit reached".to_owned()),
            steps,
        };
    }
    let result = match lines.first().map(|line| line.trim()) {
        Some(header) if flow_header(header).is_some() => {
            if let Some(direction) = flow_header(header) {
                parse_flowchart(&lines, direction)
            } else {
                Err("malformed Mermaid flowchart header".to_owned())
            }
        }
        Some("sequenceDiagram") => parse_sequence(&lines),
        Some(header) => Err(format!("unsupported Mermaid diagram kind: {header}")),
        None => Err("malformed Mermaid diagram: empty source".to_owned()),
    };
    Outcome { result, steps }
}

/// Lay out a parsed diagram without inspecting the source again.
pub fn layout(model: &Model) -> Result<Drawing, String> {
    match model {
        Model::Flowchart {
            direction,
            nodes,
            edges,
        } => flow_layout(*direction, nodes, edges),
        Model::Sequence {
            participants,
            events,
        } => sequence_layout(participants, events),
    }
}

fn flow_header(header: &str) -> Option<Direction> {
    let mut parts = header.split_whitespace();
    let kind = parts.next()?;
    let direction = parts.next()?;
    if !matches!(kind, "flowchart" | "graph") || parts.next().is_some() {
        return None;
    }
    match direction {
        "TD" | "TB" => Some(Direction::TopDown),
        "LR" => Some(Direction::LeftRight),
        _ => None,
    }
}

fn parse_flowchart(lines: &[&str], direction: Direction) -> Result<Model, String> {
    let mut nodes: Vec<Node> = Vec::new();
    let mut edges = Vec::new();
    for (line_number, line) in lines.iter().enumerate().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            continue;
        }
        let mut cursor = 0usize;
        let first = flow_node(trimmed, &mut cursor)?;
        let mut from = upsert_node(&mut nodes, first)?;
        loop {
            skip_space(trimmed, &mut cursor);
            if cursor >= trimmed.len() {
                break;
            }
            let (kind, label) = edge(trimmed, &mut cursor)
                .ok_or_else(|| malformed_line(line_number, "expected flowchart edge"))?;
            let target = flow_node(trimmed, &mut cursor)
                .map_err(|_| malformed_line(line_number, "edge has no destination node"))?;
            let to = upsert_node(&mut nodes, target)?;
            if edges.len() >= ITEM_LIMIT * 2 {
                return Err("diagram edge limit reached".to_owned());
            }
            edges.push(Edge {
                from,
                to,
                label,
                kind,
            });
            from = to;
        }
    }
    Ok(Model::Flowchart {
        direction,
        nodes,
        edges,
    })
}

fn flow_node(line: &str, cursor: &mut usize) -> Result<Node, String> {
    skip_space(line, cursor);
    let start = *cursor;
    while line
        .as_bytes()
        .get(*cursor)
        .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
    {
        *cursor = cursor.saturating_add(1);
    }
    let id = line.get(start..*cursor).unwrap_or_default();
    if id.is_empty() || id.len() > 32 || !id.as_bytes()[0].is_ascii_alphabetic() {
        return Err("malformed Mermaid node identifier".to_owned());
    }
    let (shape, label) = match line.as_bytes().get(*cursor).copied() {
        Some(b'[') => (Shape::Box, bracket_label(line, cursor, b'[', b']')?),
        Some(b'(') => (Shape::Rounded, bracket_label(line, cursor, b'(', b')')?),
        Some(b'{') => (Shape::Diamond, bracket_label(line, cursor, b'{', b'}')?),
        _ => (Shape::Box, id.to_owned()),
    };
    Ok(Node {
        id: id.to_owned(),
        label,
        shape,
    })
}

fn bracket_label(line: &str, cursor: &mut usize, open: u8, close: u8) -> Result<String, String> {
    *cursor = cursor.saturating_add(1);
    let start = *cursor;
    while let Some(byte) = line.as_bytes().get(*cursor) {
        if *byte == close {
            let label = line.get(start..*cursor).unwrap_or_default();
            if label.is_empty() || label.len() > 80 || label.chars().any(char::is_control) {
                return Err("malformed or oversized Mermaid node label".to_owned());
            }
            *cursor = cursor.saturating_add(1);
            return Ok(label.to_owned());
        }
        if *byte == open {
            return Err("nested Mermaid node shapes are unsupported".to_owned());
        }
        *cursor = cursor.saturating_add(1);
    }
    Err("malformed Mermaid node: missing closing shape".to_owned())
}

fn edge(line: &str, cursor: &mut usize) -> Option<(EdgeKind, String)> {
    skip_space(line, cursor);
    let rest = line.get(*cursor..)?;
    if let Some(after) = rest.strip_prefix("-.->") {
        *cursor = cursor.saturating_add(rest.len().saturating_sub(after.len()));
        return Some((EdgeKind::DashedArrow, String::new()));
    }
    if let Some(after) = rest.strip_prefix("==>") {
        *cursor = cursor.saturating_add(rest.len().saturating_sub(after.len()));
        return Some((EdgeKind::ThickArrow, String::new()));
    }
    if let Some(labeled_arrow) = rest.strip_prefix("-->|") {
        let close = labeled_arrow.find('|')? + 4;
        let label = rest.get(4..close)?.trim();
        if label.len() > 80 {
            return None;
        }
        *cursor = cursor.saturating_add(close.saturating_add(1));
        return Some((EdgeKind::Arrow, label.to_owned()));
    }
    if let Some(after) = rest.strip_prefix("-->") {
        *cursor = cursor.saturating_add(rest.len().saturating_sub(after.len()));
        return Some((EdgeKind::Arrow, String::new()));
    }
    if let Some(after) = rest.strip_prefix("---") {
        *cursor = cursor.saturating_add(rest.len().saturating_sub(after.len()));
        return Some((EdgeKind::Plain, String::new()));
    }
    if let Some(labeled_arrow) = rest.strip_prefix("--") {
        let close = labeled_arrow.find("-->")? + 2;
        let label = rest.get(2..close)?.trim();
        if label.len() > 80 {
            return None;
        }
        *cursor = cursor.saturating_add(close.saturating_add(3));
        return Some((EdgeKind::Arrow, label.to_owned()));
    }
    None
}

fn upsert_node(nodes: &mut Vec<Node>, node: Node) -> Result<u16, String> {
    if let Some(index) = nodes.iter().position(|current| current.id == node.id) {
        if nodes[index].label == nodes[index].id && node.label != node.id {
            nodes[index] = node;
        }
        return u16::try_from(index).map_err(|_| "diagram node index limit reached".to_owned());
    }
    if nodes.len() >= ITEM_LIMIT {
        return Err("diagram node limit reached".to_owned());
    }
    let index =
        u16::try_from(nodes.len()).map_err(|_| "diagram node index limit reached".to_owned())?;
    nodes.push(node);
    Ok(index)
}

fn skip_space(line: &str, cursor: &mut usize) -> bool {
    let start = *cursor;
    while line
        .as_bytes()
        .get(*cursor)
        .is_some_and(u8::is_ascii_whitespace)
    {
        *cursor = cursor.saturating_add(1);
    }
    *cursor > start
}

fn parse_sequence(lines: &[&str]) -> Result<Model, String> {
    let mut participants = Vec::new();
    let mut events = Vec::with_capacity(lines.len().min(ITEM_LIMIT));
    for (line_number, line) in lines.iter().enumerate().skip(1) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("%%") {
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("participant ")
            .or_else(|| trimmed.strip_prefix("actor "))
        {
            participant_declaration(rest, &mut participants)?;
        } else {
            if events.len() >= ITEM_LIMIT {
                return Err("diagram event limit reached".to_owned());
            }
            if trimmed.starts_with("Note ") {
                events.push(sequence_note(trimmed, &mut participants)?);
            } else {
                events.push(sequence_message(trimmed, &mut participants).map_err(|_| {
                    malformed_line(line_number, "expected participant, note, or message")
                })?);
            }
        }
    }
    Ok(Model::Sequence {
        participants,
        events,
    })
}

fn participant_declaration(rest: &str, participants: &mut Vec<Participant>) -> Result<(), String> {
    let (id, label) = rest.split_once(" as ").unwrap_or((rest, rest));
    let id = id.trim();
    let label = label.trim();
    if !valid_identifier(id) || label.is_empty() || label.len() > 80 {
        return Err("malformed sequence participant".to_owned());
    }
    participant_index(participants, id, label).map(|_| ())
}

fn sequence_message(line: &str, participants: &mut Vec<Participant>) -> Result<Event, String> {
    let (arrow_at, arrow, is_dashed) = if let Some(at) = line.find("-->>") {
        (at, "-->>", true)
    } else if let Some(at) = line.find("->>") {
        (at, "->>", false)
    } else {
        return Err("malformed sequence message".to_owned());
    };
    let from = line[..arrow_at].trim();
    let rest = line
        .get(arrow_at.saturating_add(arrow.len())..)
        .unwrap_or_default();
    let (to, text) = rest.split_once(':').unwrap_or((rest, ""));
    let to = to.trim();
    if !valid_identifier(from) || !valid_identifier(to) || text.len() > 160 {
        return Err("malformed sequence message".to_owned());
    }
    let from = participant_index(participants, from, from)?;
    let to = participant_index(participants, to, to)?;
    Ok(Event::Message {
        from,
        to,
        text: text.trim().to_owned(),
        is_dashed,
    })
}

fn sequence_note(line: &str, participants: &mut Vec<Participant>) -> Result<Event, String> {
    let (location, text) = line
        .split_once(':')
        .ok_or_else(|| "malformed sequence note".to_owned())?;
    let mut parts = location.split_whitespace();
    if parts.next() != Some("Note") {
        return Err("malformed sequence note".to_owned());
    }
    let side = parts
        .next()
        .ok_or_else(|| "malformed sequence note".to_owned())?;
    let location = parts
        .next()
        .ok_or_else(|| "malformed sequence note".to_owned())?;
    if !matches!(side, "left" | "right" | "over") || text.len() > 160 {
        return Err("malformed sequence note".to_owned());
    }
    let (first, second) = match side {
        "over" => {
            if parts.next().is_some() {
                return Err("malformed sequence note".to_owned());
            }
            location.split_once(',').unwrap_or((location, location))
        }
        "left" | "right" => {
            if location != "of" {
                return Err("malformed sequence note".to_owned());
            }
            let target = parts
                .next()
                .ok_or_else(|| "malformed sequence note".to_owned())?;
            if parts.next().is_some() {
                return Err("malformed sequence note".to_owned());
            }
            (target, target)
        }
        _ => return Err("malformed sequence note".to_owned()),
    };
    if !valid_identifier(first) || !valid_identifier(second) {
        return Err("malformed sequence note".to_owned());
    }
    let from = participant_index(participants, first, first)?;
    let to = participant_index(participants, second, second)?;
    Ok(Event::Note {
        from,
        to,
        text: text.trim().to_owned(),
    })
}

fn participant_index(
    participants: &mut Vec<Participant>,
    id: &str,
    label: &str,
) -> Result<u16, String> {
    if let Some(index) = participants
        .iter()
        .position(|participant| participant.id == id)
    {
        return u16::try_from(index).map_err(|_| "diagram participant limit reached".to_owned());
    }
    if participants.len() >= 16 {
        return Err("diagram participant limit reached".to_owned());
    }
    let index = u16::try_from(participants.len())
        .map_err(|_| "diagram participant limit reached".to_owned())?;
    participants.push(Participant {
        id: id.to_owned(),
        label: label.to_owned(),
    });
    Ok(index)
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value.as_bytes()[0].is_ascii_alphabetic()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn malformed_line(line: usize, reason: &str) -> String {
    format!("malformed Mermaid diagram at line {}: {reason}", line + 1)
}

fn flow_layout(direction: Direction, nodes: &[Node], edges: &[Edge]) -> Result<Drawing, String> {
    let mut placed = Vec::with_capacity(nodes.len().min(ITEM_LIMIT));
    for (index, node) in nodes.iter().enumerate() {
        // Parsing admits at most ITEM_LIMIT (64) flowchart nodes.
        let position =
            u32::try_from(index).map_err(|_| "diagram node index limit reached".to_owned())?;
        let lane = position % 3;
        let layer = position / 3;
        let (x, y) = match direction {
            Direction::TopDown => (40 + lane * 205, 30 + layer * 120),
            Direction::LeftRight => (40 + layer * 205, 30 + lane * 120),
        };
        // Mermaid node labels are capped at 80 UTF-8 bytes, hence at most 80 chars.
        let label_chars = u32::try_from(node.label.chars().count())
            .map_err(|_| "diagram node label limit reached".to_owned())?;
        let width = (label_chars * 9 + 30).clamp(96, 190);
        placed.push(PlacedNode {
            index: u16::try_from(index)
                .map_err(|_| "diagram node index limit reached".to_owned())?,
            x,
            y,
            width,
            height: 48,
            shape: node.shape,
            label: node.label.clone(),
        });
    }
    let placed_edges = edges
        .iter()
        .filter_map(|edge| {
            let from = placed.get(usize::from(edge.from))?;
            let to = placed.get(usize::from(edge.to))?;
            Some(PlacedEdge {
                from: (from.x + from.width / 2, from.y + from.height / 2),
                to: (to.x + to.width / 2, to.y + to.height / 2),
                label: edge.label.clone(),
                kind: edge.kind,
            })
        })
        .collect();
    let width = placed
        .iter()
        .map(|node| node.x + node.width)
        .max()
        .unwrap_or(360)
        + 30;
    let height = placed
        .iter()
        .map(|node| node.y + node.height)
        .max()
        .unwrap_or(120)
        + 30;
    Ok(Drawing {
        width,
        height,
        nodes: placed,
        edges: placed_edges,
        participants: Vec::new(),
        events: Vec::new(),
    })
}

fn sequence_layout(participants: &[Participant], events: &[Event]) -> Result<Drawing, String> {
    let mut placed = Vec::with_capacity(participants.len().min(ITEM_LIMIT));
    for (index, participant) in participants.iter().enumerate() {
        let position =
            u32::try_from(index).map_err(|_| "diagram participant limit reached".to_owned())?;
        placed.push(PlacedParticipant {
            x: 60 + position * 150,
            label: participant.label.clone(),
        });
    }
    let mut placed_events = Vec::with_capacity(events.len().min(LINE_LIMIT));
    for (index, event) in events.iter().enumerate() {
        // The diagram source/line limits bound events to a small count.
        let event_index =
            u32::try_from(index).map_err(|_| "diagram event limit reached".to_owned())?;
        let y = 96 + event_index * 54;
        match event {
            Event::Message {
                from,
                to,
                text,
                is_dashed,
            } => placed_events.push(PlacedEvent::Message {
                from: participant_x(&placed, *from),
                to: participant_x(&placed, *to),
                y,
                text: text.clone(),
                is_dashed: *is_dashed,
            }),
            Event::Note { from, to, text } => placed_events.push(PlacedEvent::Note {
                from: participant_x(&placed, *from),
                to: participant_x(&placed, *to),
                y,
                text: text.clone(),
            }),
        }
    }
    let width = placed.last().map_or(240, |participant| participant.x + 80);
    let event_count =
        u32::try_from(events.len()).map_err(|_| "diagram event limit reached".to_owned())?;
    let height = 130 + event_count * 54;
    Ok(Drawing {
        width,
        height,
        nodes: Vec::new(),
        edges: Vec::new(),
        participants: placed,
        events: placed_events,
    })
}

fn participant_x(participants: &[PlacedParticipant], index: u16) -> u32 {
    participants
        .get(usize::from(index))
        .map_or(60, |participant| participant.x + 35)
}

#[cfg(test)]
mod tests {
    #[test]
    fn parses_and_lays_out_flowchart_shapes_and_edge_labels() {
        let source = "flowchart TD\nA[Start] -->|yes| B{Decision}\nB -.-> C(Stop)";
        let model = super::parse(source).result.expect("valid flowchart");
        let drawing = super::layout(&model).expect("valid flowchart layout");
        assert_eq!(drawing.nodes.len(), 3);
        assert_eq!(drawing.edges[0].label, "yes");
        assert!(drawing.height > 100);
    }

    #[test]
    fn parses_sequence_messages_notes_and_rejects_unknown_kinds() {
        let model = super::parse(
            "sequenceDiagram\nparticipant A as Alice\nB-->>A: reply\nNote right of A: done",
        )
        .result
        .expect("valid sequence");
        assert!(matches!(&model, super::Model::Sequence { .. }));
        if let super::Model::Sequence {
            participants,
            events,
        } = model
        {
            assert_eq!(participants[0].label, "Alice");
            assert_eq!(events.len(), 2);
        }
        assert!(
            super::parse("classDiagram\nA-->B")
                .result
                .expect_err("unsupported")
                .contains("unsupported")
        );
    }
}
