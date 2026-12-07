//! The deterministic synthetic vault: note paths and sources, the history set
//! and the target note of every timed call.

/// Revisions every history note receives after its import.
pub const HISTORY_REVISIONS: u64 = 3;

/// Approximate number of notes with extra history, independent of vault size.
const HISTORY_SET_SIZE: u64 = 1_000;

/// The first stride tried over the history set when selecting targets.
const TARGET_STRIDE: u64 = 397;

/// Notes are spread over this many folders.
const AREAS: u64 = 64;

const WORDS: [&str; 48] = [
    "garden", "ledger", "river", "lantern", "harbor", "orchard", "signal", "meadow", "copper",
    "thread", "compass", "window", "summit", "archive", "ember", "harvest", "quarry", "beacon",
    "canvas", "delta", "forest", "glacier", "island", "journal", "kernel", "lattice", "mosaic",
    "nectar", "obsidian", "prairie", "quartz", "relay", "saddle", "timber", "umber", "valley",
    "willow", "yarrow", "zephyr", "anchor", "bramble", "cinder", "dune", "falcon", "granite",
    "hollow", "ivory", "juniper",
];

/// SplitMix64: a small deterministic generator, stable across platforms.
struct SplitMix64(u64);

/// What one generator stream is keyed by: the vault's seed (or a history
/// edit's seed derived from it) and the note's index.
#[derive(Clone, Copy)]
struct StreamKey {
    seed: u64,
    index: u64,
}

impl SplitMix64 {
    fn new(key: StreamKey) -> Self {
        SplitMix64(key.seed ^ key.index.wrapping_mul(0xD1B5_4A32_D192_ED03))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, bound: u64) -> u64 {
        // An empty bound draws zero, as a bound of one would.
        self.next().checked_rem(bound).unwrap_or(0)
    }

    fn word(&mut self) -> &'static str {
        // The draw is below 48, so its low byte is the whole value.
        let [index, ..] = self.below(48).to_le_bytes();
        WORDS.get(usize::from(index)).copied().unwrap_or("note")
    }

    fn sentence(&mut self, links: Option<u64>) -> String {
        let word_count = self.below(10).saturating_add(8);
        let mut words: Vec<String> = (0..word_count).map(|_| self.word().to_owned()).collect();
        if let Some(notes) = links
            && self.below(3) == 0
        {
            words.push(format!("[[{}]]", note_stem(self.below(notes))));
        }
        let mut sentence = words.join(" ");
        if let Some(first) = sentence.get(..1) {
            sentence = format!(
                "{}{}",
                first.to_uppercase(),
                sentence.get(1..).unwrap_or("")
            );
        }
        sentence.push('.');
        sentence
    }

    fn paragraph(&mut self, links: Option<u64>) -> String {
        let count = self.below(3).saturating_add(2);
        (0..count)
            .map(|_| self.sentence(links))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn note_stem(index: u64) -> String {
    format!("note-{index:06}")
}

/// The vault-relative path of one synthetic note.
pub fn note_path(index: u64) -> String {
    format!("area-{:02}/{}.md", index % AREAS, note_stem(index))
}

/// Everything the source of one synthetic note depends on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteSpec {
    /// The generator seed of the vault.
    pub seed: u64,
    /// The note's index in the vault.
    pub index: u64,
    /// The vault's note count, which bounds the note's wiki-links.
    pub notes: u64,
    /// How many history edits the source carries.
    pub revision: u64,
}

/// The source of one synthetic note after `spec.revision` history edits.
///
/// The text depends only on `spec`: front matter with tags, a title,
/// headings, prose paragraphs and wiki-links to other notes of the vault.
pub fn note_source(spec: NoteSpec) -> String {
    let NoteSpec {
        seed,
        index,
        notes,
        revision,
    } = spec;
    let mut rng = SplitMix64::new(StreamKey { seed, index });
    let title = format!("{} {} {index}", capitalized(rng.word()), rng.word());
    let tags = [rng.word(), rng.word()];
    let day = rng.below(28).saturating_add(1);
    let mut source = format!(
        "---\ntags: [{}, {}]\ncreated: 2026-01-{day:02}\n---\n# {title}\n\n{}\n",
        tags[0],
        tags[1],
        rng.paragraph(Some(notes)),
    );
    let sections = rng.below(3).saturating_add(1);
    for _ in 0..sections {
        source.push_str(&format!(
            "\n## {}\n\n{}\n",
            capitalized(rng.word()),
            rng.paragraph(Some(notes))
        ));
    }
    for edit in 1..=revision {
        let mut history = SplitMix64::new(StreamKey {
            seed: seed ^ edit.wrapping_mul(0xA24B_AED4_963E_E407),
            index,
        });
        source.push_str(&format!(
            "\n## Revision {edit}\n\n{}\n",
            history.paragraph(Some(notes))
        ));
    }
    debug_assert!(
        source.starts_with("---\ntags: ["),
        "front matter comes first"
    );
    debug_assert!(source.ends_with('\n'), "every section ends its line");
    source
}

fn capitalized(word: &str) -> String {
    let mut characters = word.chars();
    characters
        .next()
        .map(|first| first.to_uppercase().chain(characters).collect())
        .unwrap_or_default()
}

/// Every how many notes one note belongs to the history set.
pub(super) fn history_every(notes: u64) -> u64 {
    (notes / HISTORY_SET_SIZE).max(1)
}

/// How many notes carry extra history.
pub fn history_notes(notes: u64) -> u64 {
    notes.div_ceil(history_every(notes))
}

/// A candidate stride over a history set of `members` notes.
#[derive(Clone, Copy)]
struct StrideCandidate {
    stride: u64,
    members: u64,
}

impl StrideCandidate {
    /// Whether the stride and the set size share no factor (Euclid).
    fn is_coprime(self) -> bool {
        let (mut divisor, mut rest) = (self.stride, self.members);
        while let Some(remainder) = divisor.checked_rem(rest) {
            (divisor, rest) = (rest, remainder);
        }
        divisor == 1
    }
}

/// The stride over a history set of `members` notes: the first value from
/// 397 (`TARGET_STRIDE`) up that is coprime to `members`, so the targets visit
/// every member once before any repeats. An empty set has no stride.
pub fn target_stride(members: u64) -> Option<u64> {
    if members == 0 {
        return None;
    }
    let mut candidate = StrideCandidate {
        stride: TARGET_STRIDE,
        members,
    };
    while !candidate.is_coprime() {
        candidate.stride = candidate.stride.checked_add(1)?;
    }
    Some(candidate.stride)
}

/// A vault's note count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultNotes(pub u64);

/// How many timed calls of one operation a protocol makes, warmups included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallCount(pub u64);

/// The distinct history-set notes `measure` targets, in call order.
///
/// The sequence depends only on the vault's note count and the number of
/// calls; the generator seed decides the notes' text, not which notes are
/// targeted. [`super::policy::ScalingRule::validate`] derives the same sequence to check
/// every recorded target.
pub fn target_indices(notes: VaultNotes, calls: CallCount) -> super::Result<Vec<u64>> {
    let (VaultNotes(notes), CallCount(count)) = (notes, calls);
    let members = history_notes(notes);
    let stride = target_stride(members).ok_or("a vault without notes has no target notes")?;
    debug_assert!(
        stride >= TARGET_STRIDE,
        "the stride search starts at TARGET_STRIDE"
    );
    if count > members {
        return Err(format!(
            "--warmup plus --samples asks for {count} target notes, but the {notes}-note vault \
             has {members} history notes"
        )
        .into());
    }
    let every = history_every(notes);
    let mut seen = std::collections::BTreeSet::new();
    let mut targets = Vec::with_capacity(usize::try_from(count)?);
    for step in 0..count {
        let member = u128::from(step)
            .checked_mul(u128::from(stride))
            .and_then(|offset| offset.checked_rem(u128::from(members)))
            .ok_or("the target offset overflows")?;
        let member = u64::try_from(member)?;
        if !seen.insert(member) {
            return Err("deterministic target notes repeat".into());
        }
        targets.push(
            member
                .checked_mul(every)
                .ok_or("the target index overflows")?,
        );
    }
    debug_assert!(
        targets.iter().all(|index| *index < notes),
        "targets are notes"
    );
    Ok(targets)
}
