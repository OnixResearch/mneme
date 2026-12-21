//! Streaming Markdown reference benchmark (`#74`, inspired by `@pierre/words`).
//!
//! Implements a deterministic incremental block-level Markdown parser supporting
//! Mneme notes, fenced code blocks, Mermaid diagrams, and `$$` display math
//! blocks, and compares committed-prefix streaming against full-document
//! reparsing per chunk. Every chunking strategy (1-byte, 7-byte, line-by-line,
//! and seeded pseudo-random byte splits — including splits inside multi-byte
//! UTF-8 sequences) must produce the exact same block AST as full-document
//! parsing.

use std::fmt;

/// Default maximum input document size accepted by the streaming parser.
pub const DEFAULT_MAX_DOCUMENT_BYTES: u64 = 1_048_576;
/// Hard ceiling on configured document size so parsing stays finitely bounded.
pub const HARD_MAX_DOCUMENT_BYTES: u64 = 16 * 1_048_576;

/// Failure returned when streaming Markdown parsing or benchmarking encounters
/// invalid configuration, invalid UTF-8, or an over-budget input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamingMdError {
    InvalidConfig(String),
    BudgetExceeded(String),
    InvalidUtf8(String),
    Serialization(String),
}

impl fmt::Display for StreamingMdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(message) => {
                write!(formatter, "invalid streamingmd config: {message}")
            }
            Self::BudgetExceeded(message) => {
                write!(formatter, "streamingmd budget exceeded: {message}")
            }
            Self::InvalidUtf8(message) => write!(formatter, "invalid UTF-8 in markdown: {message}"),
            Self::Serialization(message) => {
                write!(formatter, "AST serialization failed: {message}")
            }
        }
    }
}

impl std::error::Error for StreamingMdError {}

/// Fence delimiter character used by a fenced code block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FenceChar {
    Backtick,
    Tilde,
}

impl FenceChar {
    const fn as_byte(self) -> u8 {
        match self {
            Self::Backtick => b'`',
            Self::Tilde => b'~',
        }
    }
}

/// Kind of list item parsed from Markdown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ListKind {
    Unordered,
    Ordered,
    TaskUnchecked,
    TaskChecked,
}

/// One deterministic block-level AST node emitted by the parser.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BlockNode {
    Heading {
        level: u8,
        text: String,
    },
    FencedCode {
        fence: FenceChar,
        language: String,
        body: String,
    },
    MermaidDiagram {
        body: String,
    },
    MathBlock {
        body: String,
    },
    BlockQuote {
        lines: Vec<String>,
    },
    ListItem {
        list_kind: ListKind,
        marker: String,
        text: String,
    },
    ThematicBreak,
    Paragraph {
        text: String,
    },
}

/// Deterministic chunking policy for streaming-vs-full-reparse benchmarks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum ChunkStrategy {
    /// Emit fixed-size byte slices of `chunk_bytes` (including 1-byte or 7-byte splits).
    FixedBytes { chunk_bytes: u32 },
    /// Emit one line at a time, splitting immediately after each `\n`.
    LineByLine,
    /// Emit deterministic pseudo-random chunk sizes in `1..=max_chunk_bytes`.
    DeterministicSeed { seed: u64, max_chunk_bytes: u32 },
}

impl ChunkStrategy {
    /// Validate that the chunking policy has positive finite parameters.
    pub fn validate(self) -> Result<(), StreamingMdError> {
        match self {
            Self::FixedBytes { chunk_bytes: 0 } => Err(StreamingMdError::InvalidConfig(
                "chunk_bytes must be >= 1".to_owned(),
            )),
            Self::DeterministicSeed {
                max_chunk_bytes: 0, ..
            } => Err(StreamingMdError::InvalidConfig(
                "max_chunk_bytes must be >= 1".to_owned(),
            )),
            _ => Ok(()),
        }
    }
}

/// Measured work performed by an incremental or full-reparse pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WorkMeasurement {
    pub nodes_parsed: u64,
    pub bytes_rescanned: u64,
    pub elapsed_ns: u64,
}

/// Output of one completed streaming or full-document parse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamingParseOutput {
    pub blocks: Vec<BlockNode>,
    pub ast_digest: String,
    pub nodes_parsed: u64,
    pub bytes_rescanned: u64,
}

/// One frozen Markdown document included in the reference benchmark corpus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrozenDocument {
    pub id: &'static str,
    pub source: &'static str,
}

/// Per-document streaming-vs-full-reparse measurement and equivalence verdict.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DocumentBenchmarkResult {
    pub id: String,
    pub bytes: u64,
    pub chunks: u64,
    pub block_count: u64,
    pub ast_digest: String,
    pub equivalent: bool,
    pub incremental: WorkMeasurement,
    pub full_reparse: WorkMeasurement,
}

/// Aggregate reference benchmark report over a frozen Markdown corpus.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StreamingBenchmarkReport {
    pub corpus_digest: String,
    pub document_count: u64,
    pub total_bytes: u64,
    pub chunk_strategy: ChunkStrategy,
    pub ast_equivalent: bool,
    pub rescan_reduction_per_mille: u64,
    pub incremental: WorkMeasurement,
    pub full_reparse: WorkMeasurement,
    pub documents: Vec<DocumentBenchmarkResult>,
}

/// Active open block maintained at the tail of [`StreamingMarkdownParser`].
#[derive(Clone, Debug)]
enum ActiveBlock {
    Paragraph(Vec<String>),
    BlockQuote(Vec<String>),
    FencedCode {
        fence: FenceChar,
        fence_len: usize,
        language: String,
        lines: Vec<String>,
    },
    Mermaid {
        fence: FenceChar,
        fence_len: usize,
        lines: Vec<String>,
    },
    Math {
        lines: Vec<String>,
    },
}

/// Committed-prefix streaming Markdown block parser.
///
/// Finalized blocks are appended to `committed` once and never reparsed.
/// Arbitrary UTF-8 byte splits across chunks are buffered in `line_bytes` until
/// a newline arrives or [`Self::finish`] is called.
#[derive(Clone, Debug)]
pub struct StreamingMarkdownParser {
    max_document_bytes: u64,
    total_bytes: u64,
    line_bytes: Vec<u8>,
    committed: Vec<BlockNode>,
    active: Option<ActiveBlock>,
    nodes_parsed: u64,
    bytes_rescanned: u64,
}

impl StreamingMarkdownParser {
    /// Construct a parser with explicit finite document byte ceiling.
    pub fn new(max_document_bytes: u64) -> Result<Self, StreamingMdError> {
        if max_document_bytes == 0 || max_document_bytes > HARD_MAX_DOCUMENT_BYTES {
            return Err(StreamingMdError::InvalidConfig(format!(
                "max_document_bytes {max_document_bytes} must be in 1..={HARD_MAX_DOCUMENT_BYTES}"
            )));
        }
        Ok(Self {
            max_document_bytes,
            total_bytes: 0,
            line_bytes: Vec::with_capacity(256),
            committed: Vec::new(),
            active: None,
            nodes_parsed: 0,
            bytes_rescanned: 0,
        })
    }

    /// Construct a parser with [`DEFAULT_MAX_DOCUMENT_BYTES`].
    pub fn with_defaults() -> Self {
        Self {
            max_document_bytes: DEFAULT_MAX_DOCUMENT_BYTES,
            total_bytes: 0,
            line_bytes: Vec::with_capacity(256),
            committed: Vec::new(),
            active: None,
            nodes_parsed: 0,
            bytes_rescanned: 0,
        }
    }

    /// Number of finalized blocks already committed (never reparsed).
    pub fn committed_count(&self) -> u64 {
        self.nodes_parsed
    }

    /// Push an arbitrary byte chunk into the streaming parser.
    ///
    /// Chunk boundaries may split multi-byte UTF-8 characters freely.
    pub fn push_bytes(&mut self, chunk: &[u8]) -> Result<(), StreamingMdError> {
        let chunk_len = usize_to_u64(chunk.len())?;
        let next_total = self.total_bytes.saturating_add(chunk_len);
        if next_total > self.max_document_bytes {
            return Err(StreamingMdError::BudgetExceeded(format!(
                "stream length {next_total} exceeds max_document_bytes {}",
                self.max_document_bytes
            )));
        }
        self.total_bytes = next_total;

        let mut cursor = 0_usize;
        while let Some(rel) = chunk
            .get(cursor..)
            .and_then(|rest| rest.iter().position(|b| *b == b'\n'))
        {
            let end = cursor.saturating_add(rel).saturating_add(1);
            if let Some(slice) = chunk.get(cursor..end) {
                self.line_bytes.extend_from_slice(slice);
            }
            self.process_buffered_line()?;
            cursor = end;
        }
        if let Some(tail) = chunk.get(cursor..) {
            self.line_bytes.extend_from_slice(tail);
        }
        debug_assert!(self.total_bytes <= self.max_document_bytes);
        debug_assert!(cursor <= chunk.len());
        Ok(())
    }

    /// Flush any trailing line without newline and finalize any open block.
    pub fn finish(mut self) -> Result<StreamingParseOutput, StreamingMdError> {
        if !self.line_bytes.is_empty() {
            self.process_buffered_line()?;
        }
        self.flush_active();
        let ast_digest = ast_digest(&self.committed)?;
        debug_assert!(self.active.is_none(), "active block flushed at EOF");
        debug_assert!(self.line_bytes.is_empty(), "line buffer drained at EOF");
        Ok(StreamingParseOutput {
            blocks: self.committed,
            ast_digest,
            nodes_parsed: self.nodes_parsed,
            bytes_rescanned: self.bytes_rescanned,
        })
    }

    fn process_buffered_line(&mut self) -> Result<(), StreamingMdError> {
        let raw_len = usize_to_u64(self.line_bytes.len())?;
        self.bytes_rescanned = self.bytes_rescanned.saturating_add(raw_len);
        let raw = std::mem::take(&mut self.line_bytes);
        let line_owned = String::from_utf8(raw)
            .map_err(|error| StreamingMdError::InvalidUtf8(error.to_string()))?;
        let line = strip_line_ending(&line_owned);
        self.ingest_line(line);
        Ok(())
    }

    fn commit_node(&mut self, node: BlockNode) {
        self.committed.push(node);
        self.nodes_parsed = self.nodes_parsed.saturating_add(1);
    }

    fn flush_active(&mut self) {
        let Some(active) = self.active.take() else {
            return;
        };
        let node = match active {
            ActiveBlock::Paragraph(lines) => BlockNode::Paragraph {
                text: lines.join("\n"),
            },
            ActiveBlock::BlockQuote(lines) => BlockNode::BlockQuote { lines },
            ActiveBlock::FencedCode {
                fence,
                language,
                lines,
                ..
            } => BlockNode::FencedCode {
                fence,
                language,
                body: lines.join("\n"),
            },
            ActiveBlock::Mermaid { lines, .. } => BlockNode::MermaidDiagram {
                body: lines.join("\n"),
            },
            ActiveBlock::Math { lines } => BlockNode::MathBlock {
                body: lines.join("\n"),
            },
        };
        self.commit_node(node);
    }

    fn ingest_line(&mut self, line: &str) {
        if self.try_continue_delimited_block(line) {
            return;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            self.flush_active();
            return;
        }
        if let Some(opening) = parse_fence_opening(line) {
            self.flush_active();
            self.active = Some(opening);
            return;
        }
        if let Some(single_math) = parse_single_line_math(trimmed) {
            self.flush_active();
            self.commit_node(BlockNode::MathBlock { body: single_math });
            return;
        }
        if trimmed == "$$" {
            self.flush_active();
            self.active = Some(ActiveBlock::Math { lines: Vec::new() });
            return;
        }
        if is_thematic_break(trimmed) {
            self.flush_active();
            self.commit_node(BlockNode::ThematicBreak);
            return;
        }
        if let Some(heading) = parse_heading(line) {
            self.flush_active();
            self.commit_node(heading);
            return;
        }
        if let Some(quote_line) = parse_blockquote_line(line) {
            self.push_blockquote_line(quote_line);
            return;
        }
        if let Some(item) = parse_list_item(line) {
            self.flush_active();
            self.commit_node(item);
            return;
        }
        self.push_paragraph_line(line);
        debug_assert!(
            self.active.is_some(),
            "paragraph line opens or extends active block"
        );
        debug_assert!(!trimmed.is_empty(), "blank lines returned early");
    }

    fn try_continue_delimited_block(&mut self, line: &str) -> bool {
        let is_closing = match &self.active {
            Some(ActiveBlock::FencedCode {
                fence, fence_len, ..
            })
            | Some(ActiveBlock::Mermaid {
                fence, fence_len, ..
            }) => is_fence_closing(line, *fence, *fence_len),
            Some(ActiveBlock::Math { .. }) => line.trim() == "$$",
            _ => false,
        };
        if is_closing {
            self.flush_active();
            return true;
        }
        match &mut self.active {
            Some(ActiveBlock::FencedCode { lines, .. })
            | Some(ActiveBlock::Mermaid { lines, .. })
            | Some(ActiveBlock::Math { lines }) => {
                lines.push(line.to_owned());
                true
            }
            _ => false,
        }
    }

    fn push_blockquote_line(&mut self, content: String) {
        if let Some(ActiveBlock::BlockQuote(lines)) = &mut self.active {
            lines.push(content);
            return;
        }
        self.flush_active();
        self.active = Some(ActiveBlock::BlockQuote(vec![content]));
    }

    fn push_paragraph_line(&mut self, line: &str) {
        if let Some(ActiveBlock::Paragraph(lines)) = &mut self.active {
            lines.push(line.to_owned());
            return;
        }
        self.flush_active();
        self.active = Some(ActiveBlock::Paragraph(vec![line.to_owned()]));
    }
}

/// Parse a complete Markdown document in a single pass.
pub fn parse_document(
    bytes: &[u8],
    max_document_bytes: u64,
) -> Result<StreamingParseOutput, StreamingMdError> {
    let mut parser = StreamingMarkdownParser::new(max_document_bytes)?;
    parser.push_bytes(bytes)?;
    parser.finish()
}

/// Canonical `blake3:` digest over the serialized block AST.
pub fn ast_digest(blocks: &[BlockNode]) -> Result<String, StreamingMdError> {
    let bytes = serde_json::to_vec(blocks)
        .map_err(|error| StreamingMdError::Serialization(error.to_string()))?;
    Ok(format!("blake3:{}", blake3::hash(&bytes).to_hex()))
}

/// Deterministic `blake3:` digest of a frozen Markdown corpus.
pub fn corpus_digest(corpus: &[FrozenDocument]) -> Result<String, StreamingMdError> {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"mneme-eval.streamingmd-corpus.v1\0");
    hasher.update(&usize_to_u64(corpus.len())?.to_le_bytes());
    for doc in corpus {
        hasher.update(&usize_to_u64(doc.id.len())?.to_le_bytes());
        hasher.update(doc.id.as_bytes());
        hasher.update(&usize_to_u64(doc.source.len())?.to_le_bytes());
        hasher.update(doc.source.as_bytes());
    }
    Ok(format!("blake3:{}", hasher.finalize().to_hex()))
}

/// Split `bytes` into deterministic slices according to `strategy`.
pub fn partition_chunks(
    bytes: &[u8],
    strategy: ChunkStrategy,
) -> Result<Vec<&[u8]>, StreamingMdError> {
    strategy.validate()?;
    match strategy {
        ChunkStrategy::FixedBytes { chunk_bytes } => {
            let step = usize::try_from(chunk_bytes).map_err(|_| {
                StreamingMdError::InvalidConfig("chunk_bytes does not fit usize".to_owned())
            })?;
            Ok(bytes.chunks(step).collect())
        }
        ChunkStrategy::LineByLine => Ok(bytes.split_inclusive(|byte| *byte == b'\n').collect()),
        ChunkStrategy::DeterministicSeed {
            seed,
            max_chunk_bytes,
        } => partition_seeded_chunks(bytes, seed, max_chunk_bytes),
    }
}

fn partition_seeded_chunks(
    bytes: &[u8],
    seed: u64,
    max_chunk_bytes: u32,
) -> Result<Vec<&[u8]>, StreamingMdError> {
    let cap = u64::from(max_chunk_bytes);
    if cap == 0 {
        return Err(StreamingMdError::InvalidConfig(
            "max_chunk_bytes must be positive".to_owned(),
        ));
    }
    let mut state = seed;
    let mut cursor = 0_usize;
    let mut chunks = Vec::new();
    while cursor < bytes.len() {
        state = splitmix64_next(state);
        let span_u64 = (state % cap).saturating_add(1);
        let span = usize::try_from(span_u64).map_err(|_| {
            StreamingMdError::InvalidConfig("seeded chunk span does not fit usize".to_owned())
        })?;
        let end = cursor.saturating_add(span).min(bytes.len());
        if let Some(slice) = bytes.get(cursor..end) {
            chunks.push(slice);
        }
        cursor = end;
    }
    debug_assert_eq!(cursor, bytes.len(), "all input bytes partitioned");
    debug_assert!(
        chunks.iter().map(|c| c.len()).sum::<usize>() == bytes.len(),
        "chunks cover the exact input"
    );
    Ok(chunks)
}

fn splitmix64_next(seed: u64) -> u64 {
    let mut value = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

/// Run the streaming-vs-full-reparse reference benchmark across `corpus` under
/// `strategy`, verifying byte-for-byte block AST equivalence on every document.
pub fn run_benchmark(
    corpus: &[FrozenDocument],
    strategy: ChunkStrategy,
) -> Result<StreamingBenchmarkReport, StreamingMdError> {
    strategy.validate()?;
    let digest = corpus_digest(corpus)?;
    let mut documents = Vec::with_capacity(corpus.len());
    let mut total_bytes = 0_u64;
    let mut all_equivalent = true;
    let mut inc_total = WorkMeasurement {
        nodes_parsed: 0,
        bytes_rescanned: 0,
        elapsed_ns: 0,
    };
    let mut full_total = WorkMeasurement {
        nodes_parsed: 0,
        bytes_rescanned: 0,
        elapsed_ns: 0,
    };

    for doc in corpus {
        let measured = benchmark_one_document(doc, strategy)?;
        total_bytes = total_bytes.saturating_add(measured.bytes);
        all_equivalent = all_equivalent && measured.equivalent;
        inc_total = add_work(inc_total, measured.incremental);
        full_total = add_work(full_total, measured.full_reparse);
        documents.push(measured);
    }

    let saved = full_total
        .bytes_rescanned
        .saturating_sub(inc_total.bytes_rescanned);
    let rescan_reduction_per_mille = saved
        .saturating_mul(1_000)
        .checked_div(full_total.bytes_rescanned)
        .unwrap_or(0);

    debug_assert_eq!(documents.len(), corpus.len());
    debug_assert!(rescan_reduction_per_mille <= 1_000);
    Ok(StreamingBenchmarkReport {
        corpus_digest: digest,
        document_count: usize_to_u64(corpus.len())?,
        total_bytes,
        chunk_strategy: strategy,
        ast_equivalent: all_equivalent,
        rescan_reduction_per_mille,
        incremental: inc_total,
        full_reparse: full_total,
        documents,
    })
}

fn benchmark_one_document(
    doc: &FrozenDocument,
    strategy: ChunkStrategy,
) -> Result<DocumentBenchmarkResult, StreamingMdError> {
    let bytes = doc.source.as_bytes();
    let chunks = partition_chunks(bytes, strategy)?;
    let reference = parse_document(bytes, DEFAULT_MAX_DOCUMENT_BYTES)?;

    let inc_start = crate::reader::experiment::measure::start();
    let mut streaming = StreamingMarkdownParser::new(DEFAULT_MAX_DOCUMENT_BYTES)?;
    for chunk in &chunks {
        streaming.push_bytes(chunk)?;
    }
    let inc_out = streaming.finish()?;
    let inc_elapsed = elapsed_nanos(inc_start);

    let full_start = crate::reader::experiment::measure::start();
    let (full_out, full_nodes, full_rescanned) = run_full_reparse_baseline(&chunks)?;
    let full_elapsed = elapsed_nanos(full_start);

    let equivalent = inc_out.blocks == reference.blocks
        && inc_out.ast_digest == reference.ast_digest
        && full_out.blocks == reference.blocks
        && full_out.ast_digest == reference.ast_digest;

    debug_assert!(inc_out.bytes_rescanned == usize_to_u64(bytes.len())?);
    debug_assert!(full_rescanned >= inc_out.bytes_rescanned || chunks.is_empty());
    Ok(DocumentBenchmarkResult {
        id: doc.id.to_owned(),
        bytes: usize_to_u64(bytes.len())?,
        chunks: usize_to_u64(chunks.len())?,
        block_count: usize_to_u64(reference.blocks.len())?,
        ast_digest: reference.ast_digest,
        equivalent,
        incremental: WorkMeasurement {
            nodes_parsed: inc_out.nodes_parsed,
            bytes_rescanned: inc_out.bytes_rescanned,
            elapsed_ns: inc_elapsed,
        },
        full_reparse: WorkMeasurement {
            nodes_parsed: full_nodes,
            bytes_rescanned: full_rescanned,
            elapsed_ns: full_elapsed,
        },
    })
}

fn run_full_reparse_baseline(
    chunks: &[&[u8]],
) -> Result<(StreamingParseOutput, u64, u64), StreamingMdError> {
    let mut accumulated = Vec::new();
    let mut total_nodes = 0_u64;
    let mut total_rescanned = 0_u64;
    let mut last_output = parse_document(&[], DEFAULT_MAX_DOCUMENT_BYTES)?;

    for chunk in chunks {
        accumulated.extend_from_slice(chunk);
        let valid_prefix = longest_valid_utf8_prefix(&accumulated);
        let parsed = parse_document(valid_prefix, DEFAULT_MAX_DOCUMENT_BYTES)?;
        total_nodes = total_nodes.saturating_add(parsed.nodes_parsed);
        total_rescanned = total_rescanned.saturating_add(parsed.bytes_rescanned);
        last_output = parsed;
    }

    if longest_valid_utf8_prefix(&accumulated).len() != accumulated.len() {
        return Err(StreamingMdError::InvalidUtf8(
            "trailing incomplete UTF-8 sequence at EOF".to_owned(),
        ));
    }
    debug_assert!(total_rescanned >= last_output.bytes_rescanned || chunks.is_empty());
    debug_assert!(total_nodes >= last_output.nodes_parsed || chunks.is_empty());
    Ok((last_output, total_nodes, total_rescanned))
}

fn longest_valid_utf8_prefix(bytes: &[u8]) -> &[u8] {
    match std::str::from_utf8(bytes) {
        Ok(_) => bytes,
        Err(error) => bytes.get(..error.valid_up_to()).unwrap_or(&[]),
    }
}

fn add_work(left: WorkMeasurement, right: WorkMeasurement) -> WorkMeasurement {
    WorkMeasurement {
        nodes_parsed: left.nodes_parsed.saturating_add(right.nodes_parsed),
        bytes_rescanned: left.bytes_rescanned.saturating_add(right.bytes_rescanned),
        elapsed_ns: left.elapsed_ns.saturating_add(right.elapsed_ns),
    }
}

fn elapsed_nanos(start: std::time::Instant) -> u64 {
    let now = crate::reader::experiment::measure::start();
    crate::reader::experiment::measure::saturate(now.saturating_duration_since(start).as_nanos())
}

fn usize_to_u64(value: usize) -> Result<u64, StreamingMdError> {
    u64::try_from(value)
        .map_err(|_| StreamingMdError::BudgetExceeded("length exceeds u64 range".to_owned()))
}

fn strip_line_ending(line: &str) -> &str {
    let without_lf = line.strip_suffix('\n').unwrap_or(line);
    without_lf.strip_suffix('\r').unwrap_or(without_lf)
}

fn parse_fence_opening(line: &str) -> Option<ActiveBlock> {
    let trimmed = line.trim_start_matches(' ');
    let leading_spaces = line.len().saturating_sub(trimmed.len());
    if leading_spaces > 3 {
        return None;
    }
    let first = *trimmed.as_bytes().first()?;
    let fence = match first {
        b'`' => FenceChar::Backtick,
        b'~' => FenceChar::Tilde,
        _ => return None,
    };
    let fence_len = trimmed
        .bytes()
        .take_while(|byte| *byte == fence.as_byte())
        .count();
    if fence_len < 3 {
        return None;
    }
    let info = trimmed.get(fence_len..)?.trim();
    if fence == FenceChar::Backtick && info.contains('`') {
        return None;
    }
    let lang_token = info.split_whitespace().next().unwrap_or("");
    if lang_token.eq_ignore_ascii_case("mermaid") {
        Some(ActiveBlock::Mermaid {
            fence,
            fence_len,
            lines: Vec::new(),
        })
    } else {
        Some(ActiveBlock::FencedCode {
            fence,
            fence_len,
            language: lang_token.to_owned(),
            lines: Vec::new(),
        })
    }
}

fn is_fence_closing(line: &str, fence: FenceChar, min_len: usize) -> bool {
    let trimmed = line.trim_start_matches(' ');
    let leading_spaces = line.len().saturating_sub(trimmed.len());
    if leading_spaces > 3 {
        return false;
    }
    let run = trimmed
        .bytes()
        .take_while(|byte| *byte == fence.as_byte())
        .count();
    run >= min_len
        && trimmed
            .get(run..)
            .is_some_and(|rest| rest.trim().is_empty())
}

fn parse_single_line_math(trimmed: &str) -> Option<String> {
    let inner = trimmed.strip_prefix("$$")?.strip_suffix("$$")?;
    if inner.trim().is_empty() {
        return None;
    }
    Some(inner.trim().to_owned())
}

fn is_thematic_break(trimmed: &str) -> bool {
    let compact: Vec<u8> = trimmed
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if compact.len() < 3 {
        return false;
    }
    let first = compact[0];
    matches!(first, b'-' | b'*' | b'_') && compact.iter().all(|byte| *byte == first)
}

fn parse_heading(line: &str) -> Option<BlockNode> {
    let trimmed = line.trim_start_matches(' ');
    let leading_spaces = line.len().saturating_sub(trimmed.len());
    if leading_spaces > 3 {
        return None;
    }
    let hashes = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    let rest = trimmed.get(hashes..)?;
    if !rest.is_empty() && !rest.starts_with(' ') && !rest.starts_with('\t') {
        return None;
    }
    let level = u8::try_from(hashes).ok()?;
    Some(BlockNode::Heading {
        level,
        text: rest.trim().to_owned(),
    })
}

fn parse_blockquote_line(line: &str) -> Option<String> {
    let trimmed = line.trim_start_matches(' ');
    let leading_spaces = line.len().saturating_sub(trimmed.len());
    if leading_spaces > 3 {
        return None;
    }
    let rest = trimmed.strip_prefix('>')?;
    let cleaned = rest.strip_prefix(' ').unwrap_or(rest);
    Some(cleaned.to_owned())
}

fn parse_list_item(line: &str) -> Option<BlockNode> {
    let trimmed = line.trim_start_matches(' ');
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("+ "))
    {
        let marker = trimmed.get(..1)?.to_owned();
        if let Some(task) = rest.strip_prefix("[ ] ") {
            return Some(BlockNode::ListItem {
                list_kind: ListKind::TaskUnchecked,
                marker,
                text: task.to_owned(),
            });
        }
        if let Some(task) = rest
            .strip_prefix("[x] ")
            .or_else(|| rest.strip_prefix("[X] "))
        {
            return Some(BlockNode::ListItem {
                list_kind: ListKind::TaskChecked,
                marker,
                text: task.to_owned(),
            });
        }
        return Some(BlockNode::ListItem {
            list_kind: ListKind::Unordered,
            marker,
            text: rest.to_owned(),
        });
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && digits <= 9 {
        let after = trimmed.get(digits..)?;
        if let Some(rest) = after.strip_prefix(". ") {
            let marker = format!("{}.", trimmed.get(..digits)?);
            return Some(BlockNode::ListItem {
                list_kind: ListKind::Ordered,
                marker,
                text: rest.to_owned(),
            });
        }
    }
    None
}

/// Frozen Mneme Markdown corpus exercising prose, wiki links, checklists,
/// fenced code, Mermaid diagrams, display math, and Unicode/CRLF boundaries.
pub fn frozen_corpus() -> Vec<FrozenDocument> {
    vec![
        FrozenDocument {
            id: "mneme-architecture-note",
            source: concat!(
                "# Mneme Epistemic Architecture — Overview\n\n",
                "Mneme stores every note as an append-only [[SourceRevision]] in café-grade UTF-8.\n",
                "Derived assertions remain linked via cryptographic spans → never raw guesses.\n\n",
                "> Citations must point directly to retained source bytes.\n",
                "> Retractions propagate through support roots.\n\n",
                "- [x] Enforce RFC 6962 history tree proofs\n",
                "- [ ] Benchmark streaming Markdown incremental parser\n",
                "1. Parse committed prefix once\n",
                "2. Hold only the active tail block\n\n",
                "---\n\n",
                "## Summary\n\n",
                "All five epistemic dimensions verify cleanly.\n"
            ),
        },
        FrozenDocument {
            id: "rust-code-and-tilde-fences",
            source: concat!(
                "# Fenced Code Samples\n\n",
                "```rust\n",
                "pub fn verify_span(start: u64, end: u64) -> bool {\n",
                "    start < end\n",
                "}\n",
                "```\n\n",
                "Nested backticks inside a tilde fence:\n\n",
                "~~~markdown\n",
                "```json\n",
                "{\"schema\": \"mneme.extraction-contract.v1\"}\n",
                "```\n",
                "~~~\n"
            ),
        },
        FrozenDocument {
            id: "mermaid-provenance-dag",
            source: concat!(
                "# Provenance DAG\n\n",
                "```mermaid\n",
                "flowchart TD\n",
                "    Source[\"SourceRevision\"] --> Span[\"SpanPin\"]\n",
                "    Span --> Assertion[\"PendingAssertion\"]\n",
                "    Assertion --> Belief[\"CurrentBelief\"]\n",
                "```\n\n",
                "Sequence check:\n\n",
                "```MERMAID\n",
                "sequenceDiagram\n",
                "    participant Reader\n",
                "    participant Store\n",
                "    Reader->>Store: recall(scope=cedar)\n",
                "    Store-->>Reader: cited_excerpts\n",
                "```\n"
            ),
        },
        FrozenDocument {
            id: "epistemic-math-notes",
            source: concat!(
                "# Conformal Calibration Bounds\n\n",
                "Inline risk bound $\\alpha \\in (0, 1)$ applies per query.\n\n",
                "$$\n",
                "\\hat{q} = \\inf \\left\\{ t : \\frac{1}{n+1} \\sum_{i=1}^{n} \\mathbf{1}\\{s_i \\le t\\} \\ge 1 - \\alpha \\right\\}\n",
                "$$\n\n",
                "Single-line display identity:\n\n",
                "$$\\forall x \\in \\mathcal{S},\\; P(Y \\notin C(X)) \\le \\alpha$$\n"
            ),
        },
        FrozenDocument {
            id: "mixed-streaming-edge-cases",
            source: concat!(
                "# Edge Cases\r\n\r\n",
                "Line with CRLF ending — café → proof.\r\n",
                "Second line of same paragraph.\r\n\r\n",
                "```text\r\n",
                "unclosed fence at EOF stays deterministic"
            ),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_boundary_invariance_holds_across_1_byte_7_byte_line_and_seeded_splits() {
        let corpus = frozen_corpus();
        let strategies = [
            ChunkStrategy::FixedBytes { chunk_bytes: 1 },
            ChunkStrategy::FixedBytes { chunk_bytes: 7 },
            ChunkStrategy::LineByLine,
            ChunkStrategy::DeterministicSeed {
                seed: 42,
                max_chunk_bytes: 19,
            },
            ChunkStrategy::DeterministicSeed {
                seed: 1_337,
                max_chunk_bytes: 53,
            },
        ];

        let baseline: Vec<StreamingParseOutput> = corpus
            .iter()
            .map(|doc| {
                parse_document(doc.source.as_bytes(), DEFAULT_MAX_DOCUMENT_BYTES)
                    .expect("baseline parse")
            })
            .collect();

        for strategy in strategies {
            let report = run_benchmark(&corpus, strategy).expect("benchmark run");
            assert!(
                report.ast_equivalent,
                "strategy {strategy:?} must match full AST"
            );
            assert_eq!(
                report.document_count,
                u64::try_from(corpus.len()).expect("len")
            );
            for (doc_result, expected) in report.documents.iter().zip(&baseline) {
                assert!(doc_result.equivalent);
                assert_eq!(doc_result.ast_digest, expected.ast_digest);
                assert_eq!(
                    doc_result.block_count,
                    u64::try_from(expected.blocks.len()).expect("blocks")
                );
            }
            assert!(
                report.incremental.bytes_rescanned < report.full_reparse.bytes_rescanned,
                "incremental must rescan strictly fewer bytes than full reparse for {strategy:?}"
            );
            assert!(
                report.rescan_reduction_per_mille > 500,
                "expected >50% rescan reduction for {strategy:?}, got {}",
                report.rescan_reduction_per_mille
            );
        }
    }

    #[test]
    fn parses_fenced_code_mermaid_math_checklists_and_quotes() {
        let corpus = frozen_corpus();
        let arch = parse_document(corpus[0].source.as_bytes(), DEFAULT_MAX_DOCUMENT_BYTES)
            .expect("arch doc");
        assert!(
            arch.blocks
                .iter()
                .any(|b| matches!(b, BlockNode::Heading { level: 1, .. }))
        );
        assert!(arch.blocks.iter().any(|b| matches!(
            b,
            BlockNode::ListItem {
                list_kind: ListKind::TaskChecked,
                ..
            }
        )));
        assert!(arch.blocks.iter().any(|b| matches!(
            b,
            BlockNode::ListItem {
                list_kind: ListKind::TaskUnchecked,
                ..
            }
        )));
        assert!(
            arch.blocks
                .iter()
                .any(|b| matches!(b, BlockNode::BlockQuote { .. }))
        );
        assert!(
            arch.blocks
                .iter()
                .any(|b| matches!(b, BlockNode::ThematicBreak))
        );

        let code = parse_document(corpus[1].source.as_bytes(), DEFAULT_MAX_DOCUMENT_BYTES)
            .expect("code doc");
        assert!(code.blocks.iter().any(|b| matches!(
            b,
            BlockNode::FencedCode {
                fence: FenceChar::Backtick,
                language,
                ..
            } if language == "rust"
        )));
        assert!(code.blocks.iter().any(|b| matches!(
            b,
            BlockNode::FencedCode {
                fence: FenceChar::Tilde,
                language,
                ..
            } if language == "markdown"
        )));

        let mermaid = parse_document(corpus[2].source.as_bytes(), DEFAULT_MAX_DOCUMENT_BYTES)
            .expect("mermaid doc");
        let mermaid_count = mermaid
            .blocks
            .iter()
            .filter(|b| matches!(b, BlockNode::MermaidDiagram { .. }))
            .count();
        assert_eq!(mermaid_count, 2);

        let math = parse_document(corpus[3].source.as_bytes(), DEFAULT_MAX_DOCUMENT_BYTES)
            .expect("math doc");
        let math_count = math
            .blocks
            .iter()
            .filter(|b| matches!(b, BlockNode::MathBlock { .. }))
            .count();
        assert_eq!(math_count, 2);
    }

    #[test]
    fn enforces_document_budget_and_rejects_invalid_utf8_and_zero_chunk() {
        let mut tiny = StreamingMarkdownParser::new(8).expect("tiny parser");
        assert!(matches!(
            tiny.push_bytes(b"0123456789"),
            Err(StreamingMdError::BudgetExceeded(_))
        ));
        assert!(matches!(
            parse_document(&[0xff, 0xfe, b'\n'], DEFAULT_MAX_DOCUMENT_BYTES),
            Err(StreamingMdError::InvalidUtf8(_))
        ));
        assert!(matches!(
            ChunkStrategy::FixedBytes { chunk_bytes: 0 }.validate(),
            Err(StreamingMdError::InvalidConfig(_))
        ));
    }
}
