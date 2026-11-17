//! The link graph: notes as nodes and wiki links as edges, laid out by a
//! deterministic force simulation so the same vault always draws the same
//! picture.
//!
//! [`around`] takes the notes within a few links of one note; [`whole`] takes
//! the most linked notes of the vault. Both draw only the notes a [`Lens`]
//! admits and name each note's group, stop at [`GRAPH_NODE_LIMIT`], and
//! report how many notes they could have shown. Positions are in the unit
//! square.

/// Notes one graph shows at most.
pub const GRAPH_NODE_LIMIT: usize = 400;
/// The farthest a local graph reaches, in links.
pub const DEPTH_LIMIT: u32 = 3;
/// How strongly every note is pulled towards the middle, so notes without
/// links stay near the linked ones.
const GRAVITY: f32 = 0.6;
/// Steps of the force simulation.
const STEPS: usize = 120;

/// One note in the graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub document: mneme_core::RecordId,
    pub title: String,
    /// Links to and from the note within the graph.
    pub degree: u32,
    pub x: f32,
    pub y: f32,
    /// The tag or folder the note is colored by, when the lens groups notes.
    pub group: Option<String>,
}

/// What a graph colors its notes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grouping {
    /// One color for every note.
    Plain,
    /// A note's first tag in alphabetical order.
    Tag,
    /// The folder a note is in; notes at the top have none.
    Folder,
}

/// Which notes a graph draws and how it groups them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lens {
    /// Words every drawn note's title or path holds, ignoring case;
    /// `tag:name` asks for a tag and `path:text` for text in the path.
    pub query: String,
    /// Whether notes without any link are drawn.
    pub should_show_orphans: bool,
    /// Whether archived notes are drawn.
    pub should_show_archived: bool,
    pub grouping: Grouping,
}

impl Lens {
    /// Every note but the archived ones, in one color.
    pub fn unfiltered() -> Lens {
        Lens {
            query: String::new(),
            should_show_orphans: true,
            should_show_archived: false,
            grouping: Grouping::Plain,
        }
    }

    /// Whether `note` is drawn; `is_orphan` says it has no links at all.
    /// Templates are never drawn.
    fn admits(
        &self,
        index: &crate::vault::NoteIndex,
        note: &crate::vault::NoteSummary,
        is_orphan: bool,
    ) -> bool {
        if crate::vault::templates::is_path(&note.path) {
            return false;
        }
        if !self.should_show_archived && crate::linking::is_archived_path(&note.path) {
            return false;
        }
        if !self.should_show_orphans && is_orphan {
            return false;
        }
        let (title, path) = (note.title.to_lowercase(), note.path.to_lowercase());
        self.query.split_whitespace().all(|term| {
            let term = term.to_lowercase();
            if let Some(wanted) = term.strip_prefix("tag:") {
                let wanted = wanted.trim_start_matches('#');
                index
                    .note_tags(note.document)
                    .iter()
                    .any(|tag| tag.trim_start_matches('#').to_lowercase() == wanted)
            } else if let Some(wanted) = term.strip_prefix("path:") {
                path.contains(wanted)
            } else {
                title.contains(&term) || path.contains(&term)
            }
        })
    }

    /// The group `note` is colored by.
    fn group_of(
        &self,
        index: &crate::vault::NoteIndex,
        note: &crate::vault::NoteSummary,
    ) -> Option<String> {
        match self.grouping {
            Grouping::Plain => None,
            Grouping::Tag => index
                .note_tags(note.document)
                .iter()
                .map(|tag| tag.trim_start_matches('#').to_lowercase())
                .min(),
            Grouping::Folder => note
                .path
                .rsplit_once('/')
                .map(|(folder, _)| folder.to_owned()),
        }
    }
}

/// A laid-out graph.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub nodes: Vec<Node>,
    /// Pairs of node positions, each link once.
    pub edges: Vec<(usize, usize)>,
    /// Notes that qualified before the node limit.
    pub total: usize,
}

impl Drawing {
    /// Whether qualifying notes were left out.
    pub fn is_truncated(&self) -> bool {
        self.total > self.nodes.len()
    }
}

/// Undirected neighbours of every note, from the index's resolved links.
fn neighbours(
    index: &crate::vault::NoteIndex,
) -> std::collections::BTreeMap<
    mneme_core::RecordId,
    std::collections::BTreeSet<mneme_core::RecordId>,
> {
    let mut pairs: Vec<(mneme_core::RecordId, mneme_core::RecordId)> = index
        .link_pairs()
        .into_iter()
        .filter(|(source, target)| !index.is_template(*source) && !index.is_template(*target))
        .flat_map(|(source, target)| [(source, target), (target, source)])
        .collect();
    pairs.sort_unstable();
    pairs.dedup();
    pairs
        .chunk_by(|left, right| left.0 == right.0)
        .filter_map(|chunk| {
            let (from, _) = chunk.first()?;
            Some((*from, chunk.iter().map(|(_, to)| *to).collect()))
        })
        .collect()
}

/// The notes the lens admits within `depth` links of `center`, at most
/// [`DEPTH_LIMIT`], nearest first. Links pass only through admitted notes;
/// the center is always drawn.
pub fn around(
    index: &crate::vault::NoteIndex,
    center: mneme_core::RecordId,
    depth: u32,
    lens: &Lens,
) -> Drawing {
    if index.is_template(center) {
        return Drawing {
            nodes: Vec::new(),
            edges: Vec::new(),
            total: 0,
        };
    }
    let adjacent = neighbours(index);
    let is_admitted = |document: &mneme_core::RecordId| {
        index.note(*document).is_some_and(|note| {
            let is_orphan = adjacent
                .get(document)
                .is_none_or(std::collections::BTreeSet::is_empty);
            lens.admits(index, note, is_orphan)
        })
    };
    let mut reached = Vec::with_capacity(GRAPH_NODE_LIMIT);
    reached.push(center);
    let mut seen = std::collections::BTreeSet::from([center]);
    let mut frontier = vec![center];
    for _ in 0..depth.min(DEPTH_LIMIT) {
        let next: Vec<mneme_core::RecordId> = frontier
            .iter()
            .flat_map(|document| adjacent.get(document).into_iter().flatten())
            .copied()
            .filter(|document| is_admitted(document) && seen.insert(*document))
            .collect();
        reached.extend(
            next.iter()
                .copied()
                .take(GRAPH_NODE_LIMIT.saturating_sub(reached.len())),
        );
        frontier = next;
    }
    let total = seen.len();
    build(index, &adjacent, reached, total, lens)
}

/// The notes the lens admits, most linked first, then by title.
pub fn whole(index: &crate::vault::NoteIndex, lens: &Lens) -> Drawing {
    let adjacent = neighbours(index);
    let mut notes: Vec<(usize, &crate::vault::NoteSummary)> = index
        .notes()
        .map(|note| {
            (
                adjacent
                    .get(&note.document)
                    .map_or(0, std::collections::BTreeSet::len),
                note,
            )
        })
        .filter(|(links, note)| lens.admits(index, note, *links == 0))
        .collect();
    let total = notes.len();
    notes.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.title.cmp(&right.1.title))
    });
    let chosen = notes
        .into_iter()
        .take(GRAPH_NODE_LIMIT)
        .map(|(_, note)| note.document)
        .collect();
    build(index, &adjacent, chosen, total, lens)
}

/// Nodes for `chosen`, the links among them, and their layout.
fn build(
    index: &crate::vault::NoteIndex,
    adjacent: &std::collections::BTreeMap<
        mneme_core::RecordId,
        std::collections::BTreeSet<mneme_core::RecordId>,
    >,
    chosen: Vec<mneme_core::RecordId>,
    total: usize,
    lens: &Lens,
) -> Drawing {
    let positions: std::collections::BTreeMap<mneme_core::RecordId, usize> = chosen
        .iter()
        .enumerate()
        .map(|(position, document)| (*document, position))
        .collect();
    let edges: Vec<(usize, usize)> = chosen
        .iter()
        .enumerate()
        .flat_map(|(from, document)| {
            adjacent
                .get(document)
                .into_iter()
                .flatten()
                .filter_map(|other| positions.get(other).copied())
                .filter(move |to| from < *to)
                .map(move |to| (from, to))
        })
        .collect();
    let degrees: Vec<u32> = (0..chosen.len())
        .map(|position| {
            edges
                .iter()
                .filter(|(from, to)| *from == position || *to == position)
                .fold(0_u32, |count, _| count.saturating_add(1))
        })
        .collect();
    let placed = layout(chosen.len(), &edges);
    let nodes = chosen
        .iter()
        .zip(placed)
        .zip(degrees)
        .map(|((document, (x, y)), degree)| {
            let note = index.note(*document);
            Node {
                document: *document,
                title: note.map_or_else(String::new, |note| note.title.clone()),
                degree,
                x,
                y,
                group: note.and_then(|note| lens.group_of(index, note)),
            }
        })
        .collect();
    Drawing {
        nodes,
        edges,
        total,
    }
}

/// Fruchterman–Reingold positions for `count` nodes joined by `edges`,
/// starting from a golden-angle spiral, scaled into the unit square.
fn layout(count: usize, edges: &[(usize, usize)]) -> Vec<(f32, f32)> {
    let count_f = count as f32;
    let mut points: Vec<(f32, f32)> = (0..count)
        .map(|position| {
            let step = position as f32;
            let radius = ((step + 0.5) / count_f.max(1.0)).sqrt();
            let angle = step * 2.399_963;
            (radius * angle.cos(), radius * angle.sin())
        })
        .collect();
    let spacing = 2.0 / count_f.max(1.0).sqrt();
    for step in 0..STEPS {
        let heat = 0.1 * (1.0 - step as f32 / STEPS as f32);
        let mut pushes = vec![(0.0_f32, 0.0_f32); count];
        for first in 0..count {
            for second in first.saturating_add(1)..count {
                let (Some(a), Some(b)) = (points.get(first), points.get(second)) else {
                    continue;
                };
                let (dx, dy) = (a.0 - b.0, a.1 - b.1);
                let distance = (dx * dx + dy * dy).sqrt().max(0.01);
                let force = spacing * spacing / distance;
                let (fx, fy) = (dx / distance * force, dy / distance * force);
                if let Some(push) = pushes.get_mut(first) {
                    *push = (push.0 + fx, push.1 + fy);
                }
                if let Some(push) = pushes.get_mut(second) {
                    *push = (push.0 - fx, push.1 - fy);
                }
            }
        }
        for (from, to) in edges {
            let (Some(a), Some(b)) = (points.get(*from), points.get(*to)) else {
                continue;
            };
            let (dx, dy) = (a.0 - b.0, a.1 - b.1);
            let distance = (dx * dx + dy * dy).sqrt().max(0.01);
            let force = distance * distance / spacing;
            let (fx, fy) = (dx / distance * force, dy / distance * force);
            if let Some(push) = pushes.get_mut(*from) {
                *push = (push.0 - fx, push.1 - fy);
            }
            if let Some(push) = pushes.get_mut(*to) {
                *push = (push.0 + fx, push.1 + fy);
            }
        }
        points = points
            .iter()
            .zip(&pushes)
            .map(|(point, push)| {
                // A pull towards the middle keeps unlinked notes on screen.
                let (px, py) = (push.0 - point.0 * GRAVITY, push.1 - point.1 * GRAVITY);
                let length = (px * px + py * py).sqrt();
                if length <= f32::EPSILON {
                    return *point;
                }
                let moved = length.min(heat);
                (point.0 + px / length * moved, point.1 + py / length * moved)
            })
            .collect();
    }
    normalize(points)
}

/// Scale points into the unit square, keeping their aspect.
fn normalize(points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    let (min_x, max_x, min_y, max_y) = points.iter().fold(
        (f32::MAX, f32::MIN, f32::MAX, f32::MIN),
        |(min_x, max_x, min_y, max_y), (x, y)| {
            (min_x.min(*x), max_x.max(*x), min_y.min(*y), max_y.max(*y))
        },
    );
    let span = (max_x - min_x).max(max_y - min_y);
    // A single point, or NaN from a broken layout, is drawn in the middle.
    if span.is_nan() || span <= f32::EPSILON {
        return points.iter().map(|_| (0.5, 0.5)).collect();
    }
    let (offset_x, offset_y) = (
        (span - (max_x - min_x)) / 2.0,
        (span - (max_y - min_y)) / 2.0,
    );
    points
        .iter()
        .map(|(x, y)| ((x - min_x + offset_x) / span, (y - min_y + offset_y) / span))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vault() -> crate::vault::NoteIndex {
        crate::vault::tests::index(vec![
            crate::vault::tests::note(1, "Hub", "[[One]] [[Two]] [[Hub]]\n"),
            crate::vault::tests::note(2, "One", "[[Leaf]]\n"),
            crate::vault::tests::note(3, "Two", "[[Hub]]\n"),
            crate::vault::tests::note(4, "Leaf", ""),
            crate::vault::tests::note(5, "Alone", ""),
        ])
    }

    fn titles(graph: &Drawing) -> Vec<&str> {
        graph.nodes.iter().map(|node| node.title.as_str()).collect()
    }

    #[test]
    fn a_neighbourhood_grows_by_links_in_either_direction() {
        let hub = crate::vault::tests::id(1);
        let near = around(&vault(), hub, 1, &Lens::unfiltered());
        assert_eq!(titles(&near), vec!["Hub", "One", "Two"]);
        assert_eq!(
            near.edges.len(),
            2,
            "a self-link and a repeated pair count once"
        );
        let far = around(&vault(), hub, 2, &Lens::unfiltered());
        assert_eq!(titles(&far), vec!["Hub", "One", "Two", "Leaf"]);
        assert!(!far.is_truncated());
    }

    #[test]
    fn the_whole_vault_puts_the_most_linked_first_and_lays_out_in_the_unit_square() {
        let graph = whole(&vault(), &Lens::unfiltered());
        assert_eq!(titles(&graph), vec!["Hub", "One", "Leaf", "Two", "Alone"]);
        assert_eq!(graph.nodes.first().map(|node| node.degree), Some(2));
        assert!(
            graph
                .nodes
                .iter()
                .all(|node| (0.0..=1.0).contains(&node.x) && (0.0..=1.0).contains(&node.y))
        );
        assert_eq!(
            graph,
            whole(&vault(), &Lens::unfiltered()),
            "the layout is deterministic"
        );
        let linked = graph.nodes.first().expect("hub");
        let alone = graph.nodes.last().expect("alone");
        let one = graph.nodes.get(1).expect("one");
        let distance = |a: &Node, b: &Node| ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
        assert!(
            distance(linked, one) < distance(linked, alone),
            "linked notes sit closer"
        );
    }

    fn lens(query: &str) -> Lens {
        Lens {
            query: query.to_owned(),
            ..Lens::unfiltered()
        }
    }

    #[test]
    fn a_lens_filters_both_scopes_and_links_pass_only_through_drawn_ones() {
        let hub = crate::vault::tests::id(1);
        // Test notes are `<slug>.adoc`, so terms avoid the letters of ".adoc".
        assert_eq!(titles(&whole(&vault(), &lens("n"))), vec!["One", "Alone"]);
        assert_eq!(titles(&whole(&vault(), &lens("path:leaf"))), vec!["Leaf"]);
        let hidden = Lens {
            should_show_orphans: false,
            ..Lens::unfiltered()
        };
        assert!(!titles(&whole(&vault(), &hidden)).contains(&"Alone"));
        // Leaf is reached only through One, which the lens leaves out.
        assert_eq!(titles(&around(&vault(), hub, 3, &lens("-"))), vec!["Hub"]);
        assert_eq!(
            titles(&around(&vault(), hub, 3, &lens("e"))),
            vec!["Hub", "One", "Leaf"],
            "the center is drawn even when the lens would leave it out, and Two is not"
        );
        assert_eq!(
            around(&vault(), hub, 9, &Lens::unfiltered()),
            around(&vault(), hub, DEPTH_LIMIT, &Lens::unfiltered()),
            "the depth stops at the limit"
        );
    }

    #[test]
    fn groups_follow_the_first_tag_or_the_folder() {
        let index = crate::vault::tests::index(vec![
            crate::vault::tests::note(1, "Kale", ":tags: veg, green\n\n[[Peas]]\n"),
            crate::vault::tests::note(2, "Peas", ":tags: veg\n"),
            crate::ports::CatalogNote {
                document: crate::vault::tests::id(3),
                title: "Bed".to_owned(),
                path: Some("garden/beds/bed.adoc".to_owned()),
                text: crate::ports::NoteText::Text("[[Kale]]\n".to_owned()),
                has_draft: false,
                recognized: Vec::new(),
            },
        ]);
        let by_tag = whole(
            &index,
            &Lens {
                grouping: Grouping::Tag,
                ..Lens::unfiltered()
            },
        );
        let groups = |drawing: &Drawing| -> Vec<(String, Option<String>)> {
            drawing
                .nodes
                .iter()
                .map(|node| (node.title.clone(), node.group.clone()))
                .collect()
        };
        assert_eq!(
            groups(&by_tag),
            vec![
                ("Kale".to_owned(), Some("green".to_owned())),
                ("Bed".to_owned(), None),
                ("Peas".to_owned(), Some("veg".to_owned())),
            ]
        );
        let by_folder = whole(
            &index,
            &Lens {
                grouping: Grouping::Folder,
                ..Lens::unfiltered()
            },
        );
        assert_eq!(
            groups(&by_folder),
            vec![
                ("Kale".to_owned(), None),
                ("Bed".to_owned(), Some("garden/beds".to_owned())),
                ("Peas".to_owned(), None),
            ]
        );
        assert_eq!(titles(&whole(&index, &lens("tag:green"))), vec!["Kale"]);
    }
}
