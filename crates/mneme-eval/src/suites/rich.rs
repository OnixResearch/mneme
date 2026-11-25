//! Acceptance suite for bounded code, math, footnote and Mermaid rendering.
//!
//! Cases run the desktop preview parser and its syntax/layout cores against
//! Markdown and AsciiDoc source, retaining the parser's deterministic work
//! count for a generated note with many formulas.

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Expectation {
    format: String,
    construct: String,
    #[serde(default = "empty_string")]
    source: String,
    #[serde(default = "empty_string")]
    formula: String,
    #[serde(default)]
    formula_count: usize,
    #[serde(default)]
    step_limit: usize,
    #[serde(default)]
    measured_steps: usize,
}

fn empty_string() -> String {
    String::new()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DiagramExpectation {
    Flowchart,
    Sequence,
    Malformed,
}

/// The bounded preview behavior for each required rich-rendering case.
pub fn suite(
    _root: &std::path::Path,
    fixtures: &[crate::cases::ResolvedFixture],
) -> Result<crate::summary::SuiteOutcome, crate::HarnessError> {
    super::ui::load_and_run(fixtures, "ui/rich", "rich-rendering", run_case)
}

fn run_case(case: &crate::cases::Case) -> Result<(), String> {
    let expectation: Expectation = super::ui::decode(case)?;
    let format = match expectation.format.as_str() {
        "markdown" => mneme_notes::Format::Markdown,
        "asciidoc" => mneme_notes::Format::AsciiDoc,
        other => return Err(format!("unknown note format {other:?}")),
    };
    let source = if expectation.construct == "formula-cost" {
        let mut source = String::new();
        for _ in 0..expectation.formula_count {
            source.push_str(&expectation.formula);
        }
        source
    } else {
        expectation.source.clone()
    };
    let outcome = mneme_desktop::preview::parse_reporting_in(format, &source);
    match expectation.construct.as_str() {
        "highlighted-code" => highlighted_code(&outcome.blocks),
        "plain-code" => plain_code(&outcome.blocks),
        "footnotes" => footnotes(&outcome.blocks),
        "inline-math" => inline_math(&outcome.blocks),
        "display-math" => display_math(&outcome.blocks),
        "flowchart" => diagram(&outcome.blocks, DiagramExpectation::Flowchart),
        "sequence" => diagram(&outcome.blocks, DiagramExpectation::Sequence),
        "malformed-diagram" => diagram(&outcome.blocks, DiagramExpectation::Malformed),
        "unsupported-diagram" => unsupported_diagram(&outcome.blocks),
        "malformed-math" => malformed_math(&outcome.blocks),
        "formula-cost" => formula_cost(&outcome.blocks, outcome.steps, &expectation),
        other => Err(format!("unknown rich-rendering construct {other:?}")),
    }
}

fn highlighted_code(blocks: &[mneme_desktop::preview::Block]) -> Result<(), String> {
    let Some(mneme_desktop::preview::Block::Code {
        language: Some(language),
        highlighted: Some(lines),
        highlight_error: None,
        ..
    }) = blocks
        .iter()
        .find(|block| matches!(block, mneme_desktop::preview::Block::Code { .. }))
    else {
        return Err("known code language did not produce highlighted source".to_owned());
    };
    if language != "rust" {
        return Err(format!("the rendered code language is {language:?}"));
    }
    let tokens = lines.iter().flatten();
    for wanted in [
        mneme_desktop::preview::rich::code::Kind::Keyword,
        mneme_desktop::preview::rich::code::Kind::String,
        mneme_desktop::preview::rich::code::Kind::Comment,
        mneme_desktop::preview::rich::code::Kind::Number,
    ] {
        if !tokens.clone().any(|token| token.kind == wanted) {
            return Err(format!("the highlighter missed {wanted:?} tokens"));
        }
    }
    Ok(())
}

fn plain_code(blocks: &[mneme_desktop::preview::Block]) -> Result<(), String> {
    let Some(mneme_desktop::preview::Block::Code {
        language: Some(language),
        highlighted: None,
        highlight_error: None,
        lines,
    }) = blocks
        .iter()
        .find(|block| matches!(block, mneme_desktop::preview::Block::Code { .. }))
    else {
        return Err("unknown code language did not stay plain source".to_owned());
    };
    if language != "brainfuck" || lines.join("\n") != "+++[.-]" {
        return Err("unknown source was changed".to_owned());
    }
    Ok(())
}

fn footnotes(blocks: &[mneme_desktop::preview::Block]) -> Result<(), String> {
    if !has_numbered_reference(blocks) {
        return Err("footnote reference did not receive a number".to_owned());
    }
    let Some(mneme_desktop::preview::Block::Footnotes { entries }) = blocks
        .iter()
        .find(|block| matches!(block, mneme_desktop::preview::Block::Footnotes { .. }))
    else {
        return Err("footnote list was not appended to the note".to_owned());
    };
    if entries.len() != 1 || entries[0].number != 1 || entries[0].text != "A retained note." {
        return Err(format!("the numbered footnote list is {entries:?}"));
    }
    Ok(())
}

fn has_numbered_reference(blocks: &[mneme_desktop::preview::Block]) -> bool {
    blocks.iter().any(|block| match block {
        mneme_desktop::preview::Block::Paragraph(spans) => spans.iter().any(|span| {
            matches!(
                span,
                mneme_desktop::preview::Span::FootnoteReference {
                    number: Some(1),
                    ..
                }
            )
        }),
        mneme_desktop::preview::Block::List { items, .. } => items.iter().any(|item| {
            item.spans.iter().any(|span| {
                matches!(
                    span,
                    mneme_desktop::preview::Span::FootnoteReference {
                        number: Some(1),
                        ..
                    }
                )
            })
        }),
        mneme_desktop::preview::Block::Admonition { spans, .. } => spans.iter().any(|span| {
            matches!(
                span,
                mneme_desktop::preview::Span::FootnoteReference {
                    number: Some(1),
                    ..
                }
            )
        }),
        mneme_desktop::preview::Block::Quote(lines) => lines.iter().flatten().any(|span| {
            matches!(
                span,
                mneme_desktop::preview::Span::FootnoteReference {
                    number: Some(1),
                    ..
                }
            )
        }),
        mneme_desktop::preview::Block::Table { header, rows, .. } => {
            header.iter().chain(rows).flatten().flatten().any(|span| {
                matches!(
                    span,
                    mneme_desktop::preview::Span::FootnoteReference {
                        number: Some(1),
                        ..
                    }
                )
            })
        }
        mneme_desktop::preview::Block::Heading { .. }
        | mneme_desktop::preview::Block::Code { .. }
        | mneme_desktop::preview::Block::Math { .. }
        | mneme_desktop::preview::Block::Diagram { .. }
        | mneme_desktop::preview::Block::Footnotes { .. }
        | mneme_desktop::preview::Block::Fallback { .. }
        | mneme_desktop::preview::Block::Image { .. }
        | mneme_desktop::preview::Block::Rule
        | mneme_desktop::preview::Block::Embed { .. }
        | mneme_desktop::preview::Block::View { .. }
        | mneme_desktop::preview::Block::Query { .. } => false,
    })
}

fn inline_math(blocks: &[mneme_desktop::preview::Block]) -> Result<(), String> {
    let formulas = inline_formulas(blocks);
    if formulas == 0 {
        return Err("inline formula was not parsed".to_owned());
    }
    Ok(())
}

fn display_math(blocks: &[mneme_desktop::preview::Block]) -> Result<(), String> {
    let Some(mneme_desktop::preview::Block::Math {
        is_display: true,
        layout: Ok(layout),
        ..
    }) = blocks
        .iter()
        .find(|block| matches!(block, mneme_desktop::preview::Block::Math { .. }))
    else {
        return Err("display formula was not laid out".to_owned());
    };
    if layout.width == 0 || layout.height == 0 {
        return Err("display formula has empty dimensions".to_owned());
    }
    Ok(())
}

fn diagram(
    blocks: &[mneme_desktop::preview::Block],
    expectation: DiagramExpectation,
) -> Result<(), String> {
    let Some(mneme_desktop::preview::Block::Diagram { source, drawing }) = blocks
        .iter()
        .find(|block| matches!(block, mneme_desktop::preview::Block::Diagram { .. }))
    else {
        return Err("Mermaid source was not recognized".to_owned());
    };
    if source.is_empty() {
        return Err("the original diagram source was lost".to_owned());
    }
    if expectation == DiagramExpectation::Malformed {
        return drawing
            .as_ref()
            .err()
            .filter(|reason| !reason.is_empty())
            .map_or_else(
                || Err("malformed diagram had no fallback reason".to_owned()),
                |_| Ok(()),
            );
    }
    let Ok(drawing) = drawing else {
        return Err("valid diagram did not produce a drawing".to_owned());
    };
    let has_construct = match expectation {
        DiagramExpectation::Flowchart => !drawing.nodes.is_empty() && !drawing.edges.is_empty(),
        DiagramExpectation::Sequence => {
            !drawing.participants.is_empty() && !drawing.events.is_empty()
        }
        DiagramExpectation::Malformed => false,
    };
    if !has_construct || drawing.width == 0 || drawing.height == 0 {
        return Err("diagram layout was empty".to_owned());
    }
    Ok(())
}

fn unsupported_diagram(blocks: &[mneme_desktop::preview::Block]) -> Result<(), String> {
    let Some(mneme_desktop::preview::Block::Diagram {
        source,
        drawing: Err(reason),
    }) = blocks
        .iter()
        .find(|block| matches!(block, mneme_desktop::preview::Block::Diagram { .. }))
    else {
        return Err("unsupported diagram did not fall back with a reason".to_owned());
    };
    if source.contains("classDiagram") && reason.contains("unsupported") {
        Ok(())
    } else {
        Err(format!(
            "unexpected source or fallback reason: {source:?}, {reason:?}"
        ))
    }
}

fn malformed_math(blocks: &[mneme_desktop::preview::Block]) -> Result<(), String> {
    let has_reason = blocks.iter().any(|block| match block {
        mneme_desktop::preview::Block::Paragraph(spans) => spans.iter().any(|span| match span {
            mneme_desktop::preview::Span::Math {
                source,
                layout: Err(reason),
            } => {
                (source.starts_with('$')
                    || source.starts_with("stem:[")
                    || source.starts_with("latexmath:["))
                    && !reason.is_empty()
            }
            mneme_desktop::preview::Span::Text(_)
            | mneme_desktop::preview::Span::Strong(_)
            | mneme_desktop::preview::Span::Emphasis(_)
            | mneme_desktop::preview::Span::Code(_)
            | mneme_desktop::preview::Span::Link { .. }
            | mneme_desktop::preview::Span::LineBreak
            | mneme_desktop::preview::Span::Math { layout: Ok(_), .. }
            | mneme_desktop::preview::Span::FootnoteReference { .. } => false,
        }),
        mneme_desktop::preview::Block::Heading { .. }
        | mneme_desktop::preview::Block::List { .. }
        | mneme_desktop::preview::Block::Code { .. }
        | mneme_desktop::preview::Block::Math { .. }
        | mneme_desktop::preview::Block::Diagram { .. }
        | mneme_desktop::preview::Block::Footnotes { .. }
        | mneme_desktop::preview::Block::Fallback { .. }
        | mneme_desktop::preview::Block::Quote(_)
        | mneme_desktop::preview::Block::Admonition { .. }
        | mneme_desktop::preview::Block::Image { .. }
        | mneme_desktop::preview::Block::Rule
        | mneme_desktop::preview::Block::Embed { .. }
        | mneme_desktop::preview::Block::View { .. }
        | mneme_desktop::preview::Block::Query { .. }
        | mneme_desktop::preview::Block::Table { .. } => false,
    });
    if has_reason {
        Ok(())
    } else {
        Err("malformed formula source or its reason was lost".to_owned())
    }
}

fn formula_cost(
    blocks: &[mneme_desktop::preview::Block],
    steps: usize,
    expectation: &Expectation,
) -> Result<(), String> {
    let formulas = inline_formulas(blocks);
    if formulas != expectation.formula_count {
        return Err(format!(
            "found {formulas} formulas, expected {}",
            expectation.formula_count
        ));
    }
    if steps > expectation.step_limit {
        return Err(format!(
            "measured {steps} steps, above limit {}",
            expectation.step_limit
        ));
    }
    if steps != expectation.measured_steps {
        return Err(format!(
            "measured {steps} steps, expected recorded measurement {}",
            expectation.measured_steps
        ));
    }
    Ok(())
}

fn inline_formulas(blocks: &[mneme_desktop::preview::Block]) -> usize {
    blocks
        .iter()
        .map(|block| match block {
            mneme_desktop::preview::Block::Paragraph(spans) => inline_formula_count(spans),
            mneme_desktop::preview::Block::List { items, .. } => items
                .iter()
                .map(|item| inline_formula_count(&item.spans))
                .sum(),
            mneme_desktop::preview::Block::Admonition { spans, .. } => inline_formula_count(spans),
            mneme_desktop::preview::Block::Quote(lines) => {
                lines.iter().map(|line| inline_formula_count(line)).sum()
            }
            mneme_desktop::preview::Block::Table { header, rows, .. } => header
                .iter()
                .chain(rows)
                .flatten()
                .map(|cell| inline_formula_count(cell))
                .sum(),
            mneme_desktop::preview::Block::Heading { .. }
            | mneme_desktop::preview::Block::Code { .. }
            | mneme_desktop::preview::Block::Math { .. }
            | mneme_desktop::preview::Block::Diagram { .. }
            | mneme_desktop::preview::Block::Footnotes { .. }
            | mneme_desktop::preview::Block::Fallback { .. }
            | mneme_desktop::preview::Block::Image { .. }
            | mneme_desktop::preview::Block::Rule
            | mneme_desktop::preview::Block::Embed { .. }
            | mneme_desktop::preview::Block::View { .. }
            | mneme_desktop::preview::Block::Query { .. } => 0,
        })
        .sum()
}

fn inline_formula_count(spans: &[mneme_desktop::preview::Span]) -> usize {
    spans
        .iter()
        .filter(|span| {
            matches!(
                span,
                mneme_desktop::preview::Span::Math { layout: Ok(_), .. }
            )
        })
        .count()
}
