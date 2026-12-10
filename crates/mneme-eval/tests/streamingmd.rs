//! Integration tests for `#74` (`@pierre/words` streaming Markdown reference
//! benchmark): chunk-boundary AST invariance, incremental-vs-full-reparse work
//! reduction, and frozen corpus determinism.

use mneme_eval::entry::streamingmd::{
    BlockNode, ChunkStrategy, DEFAULT_MAX_DOCUMENT_BYTES, StreamingMarkdownParser,
    StreamingMdError, ast_digest, corpus_digest, frozen_corpus, parse_document, partition_chunks,
    run_benchmark,
};

#[test]
fn streaming_markdown_chunk_boundary_invariance_across_arbitrary_splits()
-> Result<(), Box<dyn std::error::Error>> {
    let corpus = frozen_corpus();
    assert!(corpus.len() >= 5, "frozen corpus covers all block families");
    let digest_a = corpus_digest(&corpus)?;
    let digest_b = corpus_digest(&corpus)?;
    assert_eq!(digest_a, digest_b);
    assert!(digest_a.starts_with("blake3:"));

    let strategies = [
        ChunkStrategy::FixedBytes { chunk_bytes: 1 },
        ChunkStrategy::FixedBytes { chunk_bytes: 7 },
        ChunkStrategy::LineByLine,
        ChunkStrategy::DeterministicSeed {
            seed: 7,
            max_chunk_bytes: 13,
        },
        ChunkStrategy::DeterministicSeed {
            seed: 42,
            max_chunk_bytes: 29,
        },
        ChunkStrategy::DeterministicSeed {
            seed: 9_999,
            max_chunk_bytes: 64,
        },
    ];

    for doc in &corpus {
        let full = parse_document(doc.source.as_bytes(), DEFAULT_MAX_DOCUMENT_BYTES)?;
        for strategy in strategies {
            let chunks = partition_chunks(doc.source.as_bytes(), strategy)?;
            let mut parser = StreamingMarkdownParser::with_defaults();
            for chunk in chunks {
                parser.push_bytes(chunk)?;
            }
            let streamed = parser.finish()?;
            assert_eq!(
                streamed.blocks, full.blocks,
                "doc {} diverged under {strategy:?}",
                doc.id
            );
            assert_eq!(streamed.ast_digest, full.ast_digest);
            assert_eq!(ast_digest(&streamed.blocks)?, full.ast_digest);
        }
    }
    Ok(())
}

#[test]
fn incremental_streaming_strictly_reduces_rescan_and_node_work_over_full_reparse()
-> Result<(), Box<dyn std::error::Error>> {
    let corpus = frozen_corpus();
    for strategy in [
        ChunkStrategy::FixedBytes { chunk_bytes: 7 },
        ChunkStrategy::LineByLine,
        ChunkStrategy::DeterministicSeed {
            seed: 2026,
            max_chunk_bytes: 31,
        },
    ] {
        let report = run_benchmark(&corpus, strategy)?;
        assert!(report.ast_equivalent, "all corpus ASTs must match");
        assert!(report.total_bytes > 0);
        assert!(
            report.incremental.bytes_rescanned < report.full_reparse.bytes_rescanned,
            "incremental bytes_rescanned ({}) must be strictly below full_reparse ({})",
            report.incremental.bytes_rescanned,
            report.full_reparse.bytes_rescanned
        );
        assert!(
            report.incremental.nodes_parsed < report.full_reparse.nodes_parsed,
            "incremental nodes_parsed ({}) must be strictly below full_reparse ({})",
            report.incremental.nodes_parsed,
            report.full_reparse.nodes_parsed
        );
        assert!(
            report.rescan_reduction_per_mille >= 800,
            "expected >=80% rescan savings for {strategy:?}, got {}",
            report.rescan_reduction_per_mille
        );
    }
    Ok(())
}

#[test]
fn committed_prefix_grows_incrementally_and_preserves_mermaid_and_math_blocks()
-> Result<(), Box<dyn std::error::Error>> {
    let doc = concat!(
        "# Title\n\n",
        "```mermaid\n",
        "flowchart LR\n",
        "    A --> B\n",
        "```\n\n",
        "$$\n",
        "E = mc^2\n",
        "$$\n"
    );
    let mut parser = StreamingMarkdownParser::with_defaults();
    parser.push_bytes(b"# Title\n\n")?;
    assert_eq!(
        parser.committed_count(),
        1,
        "heading commits before later blocks arrive"
    );
    parser.push_bytes(b"```mermaid\nflowchart LR\n    A --> B\n```\n\n")?;
    assert_eq!(
        parser.committed_count(),
        2,
        "mermaid block commits upon closing fence"
    );
    parser.push_bytes(b"$$\nE = mc^2\n$$\n")?;
    let out = parser.finish()?;
    let full = parse_document(doc.as_bytes(), DEFAULT_MAX_DOCUMENT_BYTES)?;
    assert_eq!(out.blocks, full.blocks);
    assert_eq!(out.ast_digest, full.ast_digest);
    assert_eq!(out.blocks.len(), 3);
    assert!(matches!(out.blocks[0], BlockNode::Heading { level: 1, .. }));
    assert!(matches!(out.blocks[1], BlockNode::MermaidDiagram { .. }));
    assert!(matches!(out.blocks[2], BlockNode::MathBlock { .. }));

    // Invalid budget and zero-size seed chunk fail closed.
    assert!(matches!(
        StreamingMarkdownParser::new(0),
        Err(StreamingMdError::InvalidConfig(_))
    ));
    assert!(matches!(
        run_benchmark(
            &frozen_corpus(),
            ChunkStrategy::DeterministicSeed {
                seed: 1,
                max_chunk_bytes: 0
            }
        ),
        Err(StreamingMdError::InvalidConfig(_))
    ));
    Ok(())
}
