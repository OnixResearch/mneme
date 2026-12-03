//! Declarative `.mneme` and fenced AsciiDoc `[mneme]` DSL parser, canonical
//! `RecordDraft` batch compiler, and zero-write `mneme check` evaluator.

pub mod check;
pub mod compiler;
pub mod parser;

pub use compiler::{CompileOptions, CompiledProgram, ExtractRequest, RatificationMode, compile};
pub use parser::{
    ClaimVerb, Diagnostic, EventAction, EventAuthority, SourceFormat, SourceInput, SourceLoc,
    Statement, parse_scope_str, parse_source,
};
