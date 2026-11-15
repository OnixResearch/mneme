//! A bounded TeX math subset and deterministic text layout.

/// The largest source formula accepted by the layout parser.
#[allow(unknown_lints, usize_in_public_api)] // bounded formula byte size
pub const SOURCE_LIMIT: usize = 4096;
const STEP_LIMIT: usize = 32_768;
const NODE_LIMIT: usize = 1024;
const DEPTH_LIMIT: usize = 32;
const BASE_SIZE: u32 = 18;

/// A laid-out formula in canvas-independent logical pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    pub width: u32,
    pub height: u32,
    pub baseline: u32,
    pub glyphs: Vec<Glyph>,
    pub rules: Vec<Rule>,
}

/// One positioned formula glyph.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub text: String,
    pub x: u32,
    pub y: u32,
    pub size: u32,
}

/// One horizontal stroke, used for fractions and square-root bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub x: u32,
    pub y: u32,
    pub width: u32,
}

/// The render result and the parsing/layout work it used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub result: Result<Layout, String>,
    #[allow(unknown_lints, usize_in_public_api)] // bounded formula parsing work counter
    pub steps: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    Text(String),
    Row(Vec<Node>),
    Fraction(Box<Node>, Box<Node>),
    Root(Box<Node>),
    Script {
        base: Box<Node>,
        superscript: Option<Box<Node>>,
        subscript: Option<Box<Node>>,
    },
    Operator {
        text: String,
        superscript: Option<Box<Node>>,
        subscript: Option<Box<Node>>,
    },
}

#[derive(Clone, Copy)]
struct Size {
    width: u32,
    height: u32,
    baseline: u32,
}

struct Parser {
    characters: Vec<char>,
    cursor: usize,
    steps: usize,
    nodes: usize,
    left_depth: usize,
}

/// Parse and lay out a formula. Unsupported commands and malformed groups
/// return a reason so the caller can keep the original source visible.
pub fn layout(source: &str) -> Outcome {
    if source.trim().is_empty() {
        return Outcome {
            result: Err("malformed formula: empty expression".to_owned()),
            // Keep the legacy saturating measurement for whitespace-only inputs.
            steps: source.len().min(STEP_LIMIT),
        };
    }
    if source.len() > SOURCE_LIMIT {
        return Outcome {
            result: Err("formula source limit reached".to_owned()),
            steps: 0,
        };
    }
    let mut parser = Parser {
        characters: source.chars().collect(),
        cursor: 0,
        steps: 0,
        nodes: 0,
        left_depth: 0,
    };
    let result = parser
        .sequence(None, 0)
        .and_then(|nodes| parser.complete(nodes));
    let steps = parser.steps.saturating_add(parser.nodes);
    let result = result.and_then(|node| compose(&node));
    Outcome { result, steps }
}

impl Parser {
    fn sequence(&mut self, closing: Option<char>, depth: usize) -> Result<Node, String> {
        if depth > DEPTH_LIMIT {
            return Err("formula nesting limit reached".to_owned());
        }
        let mut nodes = Vec::with_capacity(NODE_LIMIT);
        while let Some(character) = self.peek() {
            if Some(character) == closing {
                self.step();
                return Ok(Node::Row(nodes));
            }
            if character == '}' {
                return Err("malformed formula: unmatched closing brace".to_owned());
            }
            if self.steps >= STEP_LIMIT || self.nodes >= NODE_LIMIT {
                return Err("formula step limit reached".to_owned());
            }
            let mut node = self.atom(depth)?;
            node = self.scripts(node, depth)?;
            nodes.push(node);
        }
        if closing.is_some() {
            return Err("malformed formula: unclosed group".to_owned());
        }
        Ok(Node::Row(nodes))
    }

    fn atom(&mut self, depth: usize) -> Result<Node, String> {
        let character = self
            .step()
            .ok_or_else(|| "malformed formula: missing atom".to_owned())?;
        match character {
            '{' => self.sequence(Some('}'), depth.saturating_add(1)),
            '}' => Err("malformed formula: unmatched closing brace".to_owned()),
            '\\' => self.command(depth),
            '^' | '_' => Err("malformed formula: script has no base".to_owned()),
            '$' => Err("malformed formula: unexpected dollar delimiter".to_owned()),
            other => {
                self.add_node()?;
                Ok(Node::Text(other.to_string()))
            }
        }
    }

    fn command(&mut self, depth: usize) -> Result<Node, String> {
        let mut name = String::new();
        while self
            .peek()
            .is_some_and(|character| character.is_ascii_alphabetic())
        {
            if let Some(character) = self.step() {
                name.push(character);
            }
        }
        if name.is_empty() {
            let character = self
                .step()
                .ok_or_else(|| "malformed formula: trailing escape".to_owned())?;
            self.add_node()?;
            return Ok(Node::Text(character.to_string()));
        }
        if let Some(symbol) = greek(&name).or_else(|| symbol(&name)) {
            self.add_node()?;
            return Ok(Node::Text(symbol.to_owned()));
        }
        match name.as_str() {
            "frac" => {
                let numerator = self.argument(depth)?;
                let denominator = self.argument(depth)?;
                self.add_node()?;
                Ok(Node::Fraction(Box::new(numerator), Box::new(denominator)))
            }
            "sqrt" => {
                let radicand = self.argument(depth)?;
                self.add_node()?;
                Ok(Node::Root(Box::new(radicand)))
            }
            "sum" | "int" => {
                self.add_node()?;
                Ok(Node::Operator {
                    text: if name == "sum" { "∑" } else { "∫" }.to_owned(),
                    superscript: None,
                    subscript: None,
                })
            }
            "left" | "right" => self.delimiter(&name),
            "text" | "mathrm" | "operatorname" => {
                let text = self.raw_group()?;
                self.add_node()?;
                Ok(Node::Text(text))
            }
            other => Err(format!("unsupported formula command \\{other}")),
        }
    }

    fn delimiter(&mut self, command: &str) -> Result<Node, String> {
        let character = self
            .step()
            .ok_or_else(|| "malformed formula: missing delimiter".to_owned())?;
        if !matches!(character, '(' | ')' | '[' | ']' | '|' | '.' | '{' | '}') {
            return Err("malformed formula: unsupported delimiter".to_owned());
        }
        if command == "left" {
            self.left_depth = self.left_depth.saturating_add(1);
        } else {
            if self.left_depth == 0 {
                return Err("malformed formula: unmatched \\right".to_owned());
            }
            self.left_depth = self.left_depth.saturating_sub(1);
        }
        self.add_node()?;
        Ok(Node::Text(if character == '.' {
            String::new()
        } else {
            character.to_string()
        }))
    }

    fn scripts(&mut self, node: Node, depth: usize) -> Result<Node, String> {
        let mut superscript = None;
        let mut subscript = None;
        while matches!(self.peek(), Some('^' | '_')) {
            let marker = self.step();
            let value = self.argument(depth)?;
            match marker {
                Some('^') if superscript.is_none() => superscript = Some(Box::new(value)),
                Some('_') if subscript.is_none() => subscript = Some(Box::new(value)),
                Some('^') | Some('_') => {
                    return Err("malformed formula: duplicate script".to_owned());
                }
                Some(_) => return Err("malformed formula: invalid script".to_owned()),
                None => return Err("malformed formula: missing script".to_owned()),
            }
        }
        if superscript.is_none() && subscript.is_none() {
            return Ok(node);
        }
        match node {
            Node::Operator { text, .. } => Ok(Node::Operator {
                text,
                superscript,
                subscript,
            }),
            base => Ok(Node::Script {
                base: Box::new(base),
                superscript,
                subscript,
            }),
        }
    }

    fn argument(&mut self, depth: usize) -> Result<Node, String> {
        match self.peek() {
            Some('{') => {
                self.step();
                self.sequence(Some('}'), depth.saturating_add(1))
            }
            Some(_) => self.atom(depth),
            None => Err("malformed formula: missing argument".to_owned()),
        }
    }

    fn raw_group(&mut self) -> Result<String, String> {
        if self.step() != Some('{') {
            return Err("malformed formula: expected a braced text argument".to_owned());
        }
        let mut text = String::new();
        let mut depth = 1_usize;
        while let Some(character) = self.step() {
            match character {
                '{' => {
                    depth = depth.saturating_add(1);
                    text.push(character);
                }
                '}' if depth == 1 => return Ok(text),
                '}' => {
                    depth = depth.saturating_sub(1);
                    text.push(character);
                }
                '\\' => {
                    if let Some(escaped) = self.step() {
                        text.push(escaped);
                    }
                }
                other => text.push(other),
            }
            if depth > DEPTH_LIMIT {
                return Err("formula nesting limit reached".to_owned());
            }
        }
        Err("malformed formula: unclosed text argument".to_owned())
    }

    fn complete(&self, nodes: Node) -> Result<Node, String> {
        if self.left_depth != 0 {
            return Err("malformed formula: unmatched \\left".to_owned());
        }
        if self.steps > STEP_LIMIT || self.nodes > NODE_LIMIT {
            return Err("formula step limit reached".to_owned());
        }
        Ok(nodes)
    }

    fn add_node(&mut self) -> Result<(), String> {
        self.nodes = self.nodes.saturating_add(1);
        if self.nodes > NODE_LIMIT {
            Err("formula step limit reached".to_owned())
        } else {
            Ok(())
        }
    }

    fn peek(&self) -> Option<char> {
        self.characters.get(self.cursor).copied()
    }

    fn step(&mut self) -> Option<char> {
        self.steps = self.steps.saturating_add(1);
        if self.steps > STEP_LIMIT {
            return None;
        }
        let character = self.characters.get(self.cursor).copied()?;
        self.cursor = self.cursor.saturating_add(1);
        Some(character)
    }
}

fn compose(node: &Node) -> Result<Layout, String> {
    let size = measure(node, BASE_SIZE);
    if size.width > 8192 || size.height > 4096 {
        return Err("formula layout limit reached".to_owned());
    }
    let mut layout = Layout {
        width: size.width.max(1),
        height: size.height.max(1),
        baseline: size.baseline,
        glyphs: Vec::new(),
        rules: Vec::new(),
    };
    draw(node, 0, 0, BASE_SIZE, &mut layout);
    if layout.glyphs.len() > NODE_LIMIT {
        return Err("formula glyph limit reached".to_owned());
    }
    Ok(layout)
}

enum MeasureTask<'a> {
    Visit(&'a Node, u32),
    Finish(&'a Node, u32, usize),
}

fn measure(node: &Node, size: u32) -> Size {
    let capacity = NODE_LIMIT.saturating_add(DEPTH_LIMIT);
    let mut pending = Vec::with_capacity(capacity.saturating_mul(2));
    let mut sizes = Vec::with_capacity(capacity);
    pending.push(MeasureTask::Visit(node, size));
    while let Some(task) = pending.pop() {
        match task {
            MeasureTask::Visit(node, size) => queue_measure_children(node, size, &mut pending),
            MeasureTask::Finish(node, size, child_count) => {
                finish_measure(node, size, child_count, &mut sizes);
            }
        }
    }
    sizes[0]
}

fn queue_measure_children<'a>(node: &'a Node, size: u32, pending: &mut Vec<MeasureTask<'a>>) {
    let children = match node {
        Node::Text(_) => 0,
        Node::Row(nodes) => nodes.len(),
        Node::Fraction(_, _) => 2,
        Node::Root(_) => 1,
        Node::Script {
            superscript,
            subscript,
            ..
        } => {
            1 + usize::from(u8::from(superscript.is_some()))
                + usize::from(u8::from(subscript.is_some()))
        }
        Node::Operator {
            superscript,
            subscript,
            ..
        } => {
            usize::from(u8::from(superscript.is_some()))
                + usize::from(u8::from(subscript.is_some()))
        }
    };
    pending.push(MeasureTask::Finish(node, size, children));
    match node {
        Node::Text(_) => {}
        Node::Row(nodes) => {
            for child in nodes.iter().rev() {
                pending.push(MeasureTask::Visit(child, size));
            }
        }
        Node::Fraction(top, bottom) => {
            let child_size = size.saturating_mul(4) / 5;
            pending.push(MeasureTask::Visit(bottom, child_size));
            pending.push(MeasureTask::Visit(top, child_size));
        }
        Node::Root(inner) => pending.push(MeasureTask::Visit(inner, size)),
        Node::Script {
            base,
            superscript,
            subscript,
        } => {
            let script_size = size.saturating_mul(3) / 5;
            if let Some(subscript) = subscript {
                pending.push(MeasureTask::Visit(subscript, script_size));
            }
            if let Some(superscript) = superscript {
                pending.push(MeasureTask::Visit(superscript, script_size));
            }
            pending.push(MeasureTask::Visit(base, size));
        }
        Node::Operator {
            superscript,
            subscript,
            ..
        } => {
            let script_size = size.saturating_mul(3) / 5;
            if let Some(subscript) = subscript {
                pending.push(MeasureTask::Visit(subscript, script_size));
            }
            if let Some(superscript) = superscript {
                pending.push(MeasureTask::Visit(superscript, script_size));
            }
        }
    }
}

fn finish_measure(node: &Node, size: u32, child_count: usize, sizes: &mut Vec<Size>) {
    let start = sizes.len().saturating_sub(child_count);
    let children = &sizes[start..];
    let measured = measured_size(node, size, children);
    sizes.truncate(start);
    sizes.push(measured);
}

fn measured_size(node: &Node, size: u32, children: &[Size]) -> Size {
    match node {
        Node::Text(text) => leaf_size(text, size),
        Node::Row(_) => measured_row(children),
        Node::Fraction(_, _) => measured_fraction(children),
        Node::Root(_) => measured_root(children, size),
        Node::Script { .. } => measured_script(node, children),
        Node::Operator { text, .. } => measured_operator(node, text, size, children),
    }
}

fn measured_row(children: &[Size]) -> Size {
    let mut width = 0u32;
    let mut baseline = 0u32;
    let mut below = 0u32;
    for child in children {
        width = width.saturating_add(child.width);
        baseline = baseline.max(child.baseline);
        below = below.max(child.height.saturating_sub(child.baseline));
    }
    Size {
        width,
        height: baseline.saturating_add(below),
        baseline,
    }
}

fn measured_fraction(children: &[Size]) -> Size {
    let top = children[0];
    let bottom = children[1];
    let baseline = top.height.saturating_add(5);
    Size {
        width: top.width.max(bottom.width).saturating_add(10),
        height: baseline.saturating_add(bottom.height),
        baseline,
    }
}

fn measured_root(children: &[Size], size: u32) -> Size {
    Size {
        width: children[0].width.saturating_add(size),
        height: children[0].height,
        baseline: children[0].baseline,
    }
}

fn measured_script(node: &Node, children: &[Size]) -> Size {
    let base = children[0];
    let has_upper = matches!(
        node,
        Node::Script {
            superscript: Some(_),
            ..
        }
    );
    let upper = has_upper.then(|| children[1]);
    let lower = children.get(1 + usize::from(u8::from(has_upper))).copied();
    let upper_shift = upper.map_or(0, |script| script.height / 2);
    let baseline = base.baseline.saturating_add(upper_shift);
    let height =
        base.height
            .saturating_add(upper_shift)
            .max(baseline.saturating_add(
                lower.map_or(0, |script| script.height.saturating_sub(script.baseline)),
            ));
    Size {
        width: base.width.saturating_add(
            upper
                .map_or(0, |item| item.width)
                .max(lower.map_or(0, |item| item.width)),
        ),
        height,
        baseline,
    }
}

fn measured_operator(node: &Node, text: &str, size: u32, children: &[Size]) -> Size {
    let operator = leaf_size(text, size.saturating_mul(3) / 2);
    let has_upper = matches!(
        node,
        Node::Operator {
            superscript: Some(_),
            ..
        }
    );
    let upper = has_upper.then(|| children[0]);
    let lower = children.get(usize::from(u8::from(has_upper))).copied();
    let top = upper.map_or(0, |item| item.height).saturating_add(2);
    let baseline = top.saturating_add(operator.baseline);
    let bottom = lower.map_or(0, |item| item.height).saturating_add(2);
    Size {
        width: operator
            .width
            .max(upper.map_or(0, |item| item.width))
            .max(lower.map_or(0, |item| item.width))
            .saturating_add(4),
        height: top.saturating_add(operator.height).saturating_add(bottom),
        baseline,
    }
}

fn leaf_size(text: &str, size: u32) -> Size {
    // Accepted formula source is capped at SOURCE_LIMIT bytes.
    let width = text.chars().fold(0_u32, |count, _| count.saturating_add(1));
    let width = width.saturating_mul(size.saturating_mul(3) / 5);
    Size {
        width,
        height: size.saturating_mul(4) / 3,
        baseline: size,
    }
}

fn row_size(nodes: &[Node], size: u32) -> Size {
    let mut width = 0u32;
    let mut baseline = 0u32;
    let mut below = 0u32;
    for node in nodes {
        let child = measure(node, size);
        width = width.saturating_add(child.width);
        baseline = baseline.max(child.baseline);
        below = below.max(child.height.saturating_sub(child.baseline));
    }
    Size {
        width,
        height: baseline.saturating_add(below),
        baseline,
    }
}

#[derive(Clone, Copy)]
struct DrawPosition {
    x: u32,
    y: u32,
    size: u32,
}

#[derive(Clone, Copy)]
struct DrawScripts<'a> {
    superscript: Option<&'a Node>,
    subscript: Option<&'a Node>,
}

enum DrawTask<'a> {
    Node(&'a Node, DrawPosition),
    Rule(Rule),
}

fn draw(node: &Node, x: u32, y: u32, size: u32, layout: &mut Layout) {
    let capacity = NODE_LIMIT.saturating_add(DEPTH_LIMIT).saturating_mul(2);
    let mut pending = Vec::with_capacity(capacity);
    pending.push(DrawTask::Node(node, DrawPosition { x, y, size }));
    while let Some(task) = pending.pop() {
        draw_task(task, &mut pending, layout);
    }
}

fn draw_task<'a>(task: DrawTask<'a>, pending: &mut Vec<DrawTask<'a>>, layout: &mut Layout) {
    let (node, position) = match task {
        DrawTask::Rule(rule) => {
            layout.rules.push(rule);
            return;
        }
        DrawTask::Node(node, position) => (node, position),
    };
    match node {
        Node::Text(text) => add_glyph(layout, text, position.x, position.y, position.size),
        Node::Row(nodes) => draw_row(nodes, position, pending),
        Node::Fraction(top, bottom) => draw_fraction(top, bottom, position, pending),
        Node::Root(inner) => draw_root(inner, position, pending, layout),
        Node::Script {
            base,
            superscript,
            subscript,
        } => draw_script(
            base,
            DrawScripts {
                superscript: superscript.as_deref(),
                subscript: subscript.as_deref(),
            },
            position,
            pending,
        ),
        Node::Operator {
            text,
            superscript,
            subscript,
        } => draw_operator(
            text,
            DrawScripts {
                superscript: superscript.as_deref(),
                subscript: subscript.as_deref(),
            },
            position,
            pending,
            layout,
        ),
    }
}

fn draw_row<'a>(nodes: &'a [Node], position: DrawPosition, pending: &mut Vec<DrawTask<'a>>) {
    let row = row_size(nodes, position.size);
    let mut left = position.x.saturating_add(row.width);
    for child in nodes.iter().rev() {
        let child_size = measure(child, position.size);
        left = left.saturating_sub(child_size.width);
        pending.push(DrawTask::Node(
            child,
            DrawPosition {
                x: left,
                y: position
                    .y
                    .saturating_add(row.baseline.saturating_sub(child_size.baseline)),
                size: position.size,
            },
        ));
    }
}

fn draw_fraction<'a>(
    top: &'a Node,
    bottom: &'a Node,
    position: DrawPosition,
    pending: &mut Vec<DrawTask<'a>>,
) {
    let child_size = position.size.saturating_mul(4) / 5;
    let top_size = measure(top, child_size);
    let bottom_size = measure(bottom, child_size);
    let width = top_size.width.max(bottom_size.width).saturating_add(10);
    let rule_y = position.y.saturating_add(top_size.height).saturating_add(2);
    pending.push(DrawTask::Node(
        bottom,
        DrawPosition {
            x: position
                .x
                .saturating_add(width.saturating_sub(bottom_size.width) / 2),
            y: rule_y.saturating_add(4),
            size: child_size,
        },
    ));
    pending.push(DrawTask::Rule(Rule {
        x: position.x,
        y: rule_y,
        width,
    }));
    pending.push(DrawTask::Node(
        top,
        DrawPosition {
            x: position
                .x
                .saturating_add(width.saturating_sub(top_size.width) / 2),
            y: position.y,
            size: child_size,
        },
    ));
}

fn draw_root<'a>(
    inner: &'a Node,
    position: DrawPosition,
    pending: &mut Vec<DrawTask<'a>>,
    layout: &mut Layout,
) {
    let inner_size = measure(inner, position.size);
    add_glyph(
        layout,
        "√",
        position.x,
        position.y,
        position.size.saturating_add(2),
    );
    pending.push(DrawTask::Rule(Rule {
        x: position.x.saturating_add(position.size),
        y: position.y.saturating_add(1),
        width: inner_size.width,
    }));
    pending.push(DrawTask::Node(
        inner,
        DrawPosition {
            x: position.x.saturating_add(position.size),
            y: position.y,
            size: position.size,
        },
    ));
}

fn draw_script<'a>(
    base: &'a Node,
    scripts: DrawScripts<'a>,
    position: DrawPosition,
    pending: &mut Vec<DrawTask<'a>>,
) {
    let base_size = measure(base, position.size);
    let script_size = position.size.saturating_mul(3) / 5;
    let upper_shift = scripts
        .superscript
        .map_or(0, |node| measure(node, script_size).height / 2);
    let script_x = position.x.saturating_add(base_size.width);
    if let Some(node) = scripts.subscript {
        pending.push(DrawTask::Node(
            node,
            DrawPosition {
                x: script_x,
                y: position
                    .y
                    .saturating_add(base_size.baseline.saturating_add(upper_shift)),
                size: script_size,
            },
        ));
    }
    if let Some(node) = scripts.superscript {
        pending.push(DrawTask::Node(
            node,
            DrawPosition {
                x: script_x,
                y: position.y,
                size: script_size,
            },
        ));
    }
    pending.push(DrawTask::Node(
        base,
        DrawPosition {
            x: position.x,
            y: position.y.saturating_add(upper_shift),
            size: position.size,
        },
    ));
}

fn draw_operator<'a>(
    text: &str,
    scripts: DrawScripts<'a>,
    position: DrawPosition,
    pending: &mut Vec<DrawTask<'a>>,
    layout: &mut Layout,
) {
    let operator_size = position.size.saturating_mul(3) / 2;
    let operator = leaf_size(text, operator_size);
    let script_size = position.size.saturating_mul(3) / 5;
    let upper = scripts.superscript.map(|node| measure(node, script_size));
    let lower = scripts.subscript.map(|node| measure(node, script_size));
    let width = operator
        .width
        .max(upper.map_or(0, |item| item.width))
        .max(lower.map_or(0, |item| item.width));
    let top = upper.map_or(0, |item| item.height).saturating_add(2);
    add_glyph(
        layout,
        text,
        position
            .x
            .saturating_add(width.saturating_sub(operator.width) / 2),
        position.y.saturating_add(top),
        operator_size,
    );
    if let Some(node) = scripts.subscript {
        let item = measure(node, script_size);
        pending.push(DrawTask::Node(
            node,
            DrawPosition {
                x: position
                    .x
                    .saturating_add(width.saturating_sub(item.width) / 2),
                y: position
                    .y
                    .saturating_add(top)
                    .saturating_add(operator.height),
                size: script_size,
            },
        ));
    }
    if let Some(node) = scripts.superscript {
        let item = measure(node, script_size);
        pending.push(DrawTask::Node(
            node,
            DrawPosition {
                x: position
                    .x
                    .saturating_add(width.saturating_sub(item.width) / 2),
                y: position.y,
                size: script_size,
            },
        ));
    }
}

fn add_glyph(layout: &mut Layout, text: &str, x: u32, y: u32, size: u32) {
    if !text.is_empty() {
        layout.glyphs.push(Glyph {
            text: text.to_owned(),
            x,
            y,
            size,
        });
    }
}

fn greek(name: &str) -> Option<&'static str> {
    match name {
        "alpha" => Some("α"),
        "beta" => Some("β"),
        "gamma" => Some("γ"),
        "delta" => Some("δ"),
        "epsilon" => Some("ε"),
        "theta" => Some("θ"),
        "lambda" => Some("λ"),
        "mu" => Some("μ"),
        "pi" => Some("π"),
        "rho" => Some("ρ"),
        "sigma" => Some("σ"),
        "phi" => Some("φ"),
        "omega" => Some("ω"),
        "Gamma" => Some("Γ"),
        "Delta" => Some("Δ"),
        "Theta" => Some("Θ"),
        "Lambda" => Some("Λ"),
        "Pi" => Some("Π"),
        "Sigma" => Some("Σ"),
        "Phi" => Some("Φ"),
        "Omega" => Some("Ω"),
        _ => None,
    }
}

fn symbol(name: &str) -> Option<&'static str> {
    match name {
        "times" => Some("×"),
        "cdot" => Some("·"),
        "pm" => Some("±"),
        "le" | "leq" => Some("≤"),
        "ge" | "geq" => Some("≥"),
        "neq" | "ne" => Some("≠"),
        "infty" => Some("∞"),
        "to" | "rightarrow" => Some("→"),
        "leftarrow" => Some("←"),
        "approx" => Some("≈"),
        "dots" | "cdots" => Some("⋯"),
        "partial" => Some("∂"),
        "nabla" => Some("∇"),
        "div" => Some("÷"),
        "degree" => Some("°"),
        "in" => Some("∈"),
        "notin" => Some("∉"),
        "land" => Some("∧"),
        "lor" => Some("∨"),
        "cup" => Some("∪"),
        "cap" => Some("∩"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn lays_out_fraction_root_scripts_and_limit_operators() {
        let result = super::layout(r"\frac{\alpha_1}{\sqrt{x}} + \sum_{i=1}^{n}").result;
        let layout = result.expect("supported formula");
        assert!(layout.width > 0);
        assert!(layout.height > 30);
        assert!(layout.glyphs.iter().any(|glyph| glyph.text == "∑"));
        assert!(!layout.rules.is_empty());
    }

    #[test]
    fn malformed_and_unsupported_formulas_keep_a_reason() {
        assert!(super::layout(r"\frac{a}").result.is_err());
        assert!(
            super::layout(r"\madeup{x}")
                .result
                .expect_err("unsupported")
                .contains("unsupported")
        );
        assert!(
            super::layout(r"\left(x")
                .result
                .expect_err("unmatched")
                .contains("unmatched")
        );
    }
}
