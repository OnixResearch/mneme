//! Declarative `.mneme` and fenced AsciiDoc `[mneme]` DSL parser, canonical
//! `RecordDraft` batch compiler, and zero-write `mneme check` evaluator.

pub mod check;
pub mod compiler;
pub mod parser;

pub use check::{
    CheckOptions, CheckReport, DslEClassSummary, DslExtractionReport, StrictMode, check_path,
    check_text, commit_compiled_batch,
};
pub use compiler::{
    CompileOptions, CompiledProgram, ExtractRequest, RatificationMode, compile,
    deterministic_record_id, deterministic_revision_id,
};
pub use parser::{
    ClaimVerb, DslDiagnostic, EventAction, EventAuthority, SourceFormat, SourceLoc, Statement,
    parse_scope_str, parse_source,
};
