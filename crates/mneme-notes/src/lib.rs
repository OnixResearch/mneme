//! The functional core of the Mneme notes experience.
//!
//! Everything in this crate is deterministic over its inputs: it parses wiki
//! links, resolves them, builds the per-revision note index that serves the
//! listing, backlinks and search, and computes which rows of a long list are
//! visible; its [`editing`] module holds the editor's undo history, find and
//! replace, highlighting, link completion, checklist toggles and autosave
//! policy. It never reads storage, the clock or the environment. The desktop
//! shell reads one [`ports::Catalog`] through an adapter that implements the
//! [`ports::CatalogSource`] port and hands the value in.
//!
//! A note is AsciiDoc or Markdown, chosen by its path ([`Format`]); link
//! parsing and highlighting follow the note's format.
#![forbid(unsafe_code)]
#![deny(clippy::print_stdout, clippy::print_stderr)]
#![cfg_attr(dylint_lib = "octet", feature(register_tool), register_tool(octet))]
#![allow(unknown_lints, module_file_count)] // one module per pure notes capability keeps each core boundary visible
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))] // tests fail loudly on fixture errors

pub mod direction;
pub mod editing;
pub mod fence;
pub mod frontmatter;
pub mod ink;
pub mod lines;
pub mod linking;
pub mod listing;
pub mod ports;
pub mod search;
pub mod vault;

/// The markup a note is written in, chosen by its path's extension exactly as
/// the document engine chooses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Format {
    /// AsciiDoc: `.adoc`, and every path that is not Markdown.
    AsciiDoc,
    /// Markdown: `.md` and `.markdown`, compared without case.
    Markdown,
}

impl Format {
    /// Both formats, in the order a picker offers them.
    pub const ALL: [Format; 2] = [Format::AsciiDoc, Format::Markdown];

    /// The format of the note at a logical path.
    pub fn of_path(path: &str) -> Format {
        let extension = path
            .rsplit_once('.')
            .map(|(stem, extension)| (stem.rsplit('/').next().unwrap_or(stem), extension))
            .filter(|(name, extension)| !name.is_empty() && !extension.contains('/'))
            .map_or("", |(_, extension)| extension);
        if extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown") {
            Format::Markdown
        } else {
            Format::AsciiDoc
        }
    }

    /// The extension, without its dot, of a new note in this format.
    pub fn extension(self) -> &'static str {
        match self {
            Format::AsciiDoc => "adoc",
            Format::Markdown => "md",
        }
    }

    /// The source a new note titled `title` starts with: its title line and a
    /// blank line.
    pub fn initial_source(self, title: &str) -> String {
        match self {
            Format::AsciiDoc => format!("= {title}\n\n"),
            Format::Markdown => format!("# {title}\n\n"),
        }
    }

    /// The name a picker shows for this format.
    pub fn label(self) -> &'static str {
        match self {
            Format::AsciiDoc => "AsciiDoc",
            Format::Markdown => "Markdown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_extension_chooses_the_format_like_the_engine() {
        for path in ["a.md", "notes/b.MD", "c.Markdown", "d/e.f/g.md"] {
            assert_eq!(Format::of_path(path), Format::Markdown, "{path}");
        }
        for path in [
            "a.adoc",
            "notes/md",
            "md.d/notes",
            ".md",
            "notes/.md",
            "a.mdx",
            "a.txt",
        ] {
            assert_eq!(Format::of_path(path), Format::AsciiDoc, "{path}");
        }
        for format in Format::ALL {
            let path = format!("notes/new.{}", format.extension());
            assert_eq!(Format::of_path(&path), format);
        }
    }
}
