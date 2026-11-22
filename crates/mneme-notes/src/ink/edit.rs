//! Reversible operations own only changed strokes or prior translations, not
//! complete document snapshots. Admission finishes before the first mutation.

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Add {
        page: String,
        layer: String,
        stroke: super::Stroke,
    },
    Remove {
        page: String,
        layer: String,
        ids: Vec<String>,
    },
    Move {
        page: String,
        layer: String,
        ids: Vec<String>,
        dx: f64,
        dy: f64,
    },
}

#[derive(Debug)]
enum Delta {
    Insert {
        page: usize,
        layer: usize,
        strokes: Vec<(usize, super::Stroke)>,
    },
    Delete {
        page: usize,
        layer: usize,
        indices: Vec<usize>,
    },
    Offsets {
        page: usize,
        layer: usize,
        positions: Vec<(usize, super::Point)>,
    },
}

impl Delta {
    const fn layer(&self) -> (usize, usize) {
        match self {
            Self::Insert { page, layer, .. }
            | Self::Delete { page, layer, .. }
            | Self::Offsets { page, layer, .. } => (*page, *layer),
        }
    }
}

#[derive(Debug)]
struct Entry {
    operation: Delta,
    restored_samples: usize,
}

#[derive(Debug)]
pub struct Editor {
    document: super::Document,
    samples: usize,
    undo: Vec<Entry>,
    redo: Vec<Entry>,
}

/// An editor over no pages, which admits no change. A holder that hands its
/// editor to a transition leaves this in its place for that call.
impl Default for Editor {
    fn default() -> Self {
        Self {
            document: super::Document {
                version: 1,
                id: String::new(),
                capabilities: super::Capabilities {
                    has_stylus: false,
                    has_pressure: false,
                    has_tilt: false,
                },
                pages: Vec::new(),
            },
            samples: 0,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

impl Editor {
    pub fn new(document: super::Document) -> Result<Self, String> {
        document.validate()?;
        let samples = document.sample_count();
        Ok(Self {
            document,
            samples,
            undo: Vec::with_capacity(super::HISTORY_LIMIT),
            redo: Vec::with_capacity(super::HISTORY_LIMIT),
        })
    }

    pub const fn document(&self) -> &super::Document {
        &self.document
    }

    /// Record device capabilities observed while drawing. Facts accumulate:
    /// later finger or mouse input cannot retract an observed stylus, and no
    /// sample gains pressure or tilt from this. It is not a drawing change,
    /// so undoing a stroke leaves the observed device facts in place. The
    /// editor comes back either way; a refusal leaves it unchanged.
    pub fn observe_capabilities(
        mut self,
        observed: super::Capabilities,
    ) -> (Self, Result<(), String>) {
        let current = self.document.capabilities;
        let merged = super::Capabilities {
            has_stylus: current.has_stylus || observed.has_stylus,
            has_pressure: current.has_pressure || observed.has_pressure,
            has_tilt: current.has_tilt || observed.has_tilt,
        };
        if (merged.has_pressure || merged.has_tilt) && !merged.has_stylus {
            return (
                self,
                Err("pen pressure/tilt requires declared stylus capability".to_owned()),
            );
        }
        self.document.capabilities = merged;
        (self, Ok(()))
    }

    /// Apply one change. The editor comes back either way; a refused change
    /// leaves it unchanged.
    pub fn apply(self, change: Change) -> (Self, Result<(), String>) {
        let previous_samples = self.samples;
        let (mut editor, admitted) = match change {
            Change::Add {
                page,
                layer,
                stroke,
            } => self.add(&page, &layer, stroke),
            Change::Remove { page, layer, ids } => self.remove(&page, &layer, &ids),
            Change::Move {
                page,
                layer,
                ids,
                dx,
                dy,
            } => self.translate((&page, &layer), &ids, (dx, dy)),
        };
        let (operation, next_samples) = match admitted {
            Ok(admitted) => admitted,
            Err(error) => return (editor, Err(error)),
        };
        if editor.undo.len() == super::HISTORY_LIMIT {
            editor.undo.remove(0);
        }
        editor.undo.push(Entry {
            operation,
            restored_samples: previous_samples,
        });
        editor.samples = next_samples;
        editor.redo.clear();
        (editor, Ok(()))
    }

    /// Undo the newest change; the flag is false when there was none.
    pub fn undo(self) -> (Self, bool) {
        self.step(true)
    }

    /// Redo the newest undone change; the flag is false when there was none.
    pub fn redo(self) -> (Self, bool) {
        self.step(false)
    }

    fn position(&self, page: &str, layer: &str) -> Result<(usize, usize), String> {
        let page = self
            .document
            .pages
            .iter()
            .position(|candidate| candidate.id == page)
            .ok_or("ink page is unavailable")?;
        let layer = self.document.pages[page]
            .layers
            .iter()
            .position(|candidate| candidate.id == layer)
            .ok_or("ink layer is unavailable")?;
        Ok((page, layer))
    }

    fn add(
        mut self,
        page: &str,
        layer: &str,
        stroke: super::Stroke,
    ) -> (Self, Result<(Delta, usize), String>) {
        let (page, layer, next) = match self.admit_stroke(page, layer, &stroke) {
            Ok(admitted) => admitted,
            Err(error) => return (self, Err(error)),
        };
        let target = &mut self.document.pages[page].layers[layer].strokes;
        if target.try_reserve(1).is_err() {
            return (self, Err("ink stroke storage is unavailable".to_owned()));
        }
        let at = target.len();
        target.push(stroke);
        (
            self,
            Ok((
                Delta::Delete {
                    page,
                    layer,
                    indices: vec![at],
                },
                next,
            )),
        )
    }

    /// The page, layer and next sample count for a new stroke.
    fn admit_stroke(
        &self,
        page: &str,
        layer: &str,
        stroke: &super::Stroke,
    ) -> Result<(usize, usize, usize), String> {
        let (page, layer) = self.position(page, layer)?;
        if !super::validate::is_identity(&stroke.id) || self.document.has_identity(&stroke.id) {
            return Err("ink stroke identity is invalid or already used".to_owned());
        }
        super::validate::check_stroke(
            stroke,
            self.document.pages[page].frame,
            self.document.capabilities,
        )?;
        let next = self
            .samples
            .checked_add(stroke.samples.len())
            .filter(|count| *count <= super::MAX_TOTAL_SAMPLES)
            .ok_or("ink sample budget exceeded")?;
        if self.document.pages[page].layers[layer].strokes.len() >= super::MAX_STROKES {
            return Err("ink stroke bound reached".to_owned());
        }
        Ok((page, layer, next))
    }

    fn remove(
        self,
        page: &str,
        layer: &str,
        ids: &[String],
    ) -> (Self, Result<(Delta, usize), String>) {
        let (delta, next) = match self.admit_removal(page, layer, ids) {
            Ok(admitted) => admitted,
            Err(error) => return (self, Err(error)),
        };
        let (editor, exchanged) = self.exchange(delta);
        let outcome = exchanged
            .map(|inverse| (inverse, next))
            .map_err(|_| "ink history does not match its document".to_owned());
        (editor, outcome)
    }

    /// The deletion of the selected strokes and the sample count after it.
    fn admit_removal(
        &self,
        page: &str,
        layer: &str,
        ids: &[String],
    ) -> Result<(Delta, usize), String> {
        let (page, layer) = self.position(page, layer)?;
        let strokes = &self.document.pages[page].layers[layer].strokes;
        let indices = selected(strokes, ids)?;
        let removed: usize = indices
            .iter()
            .map(|index| strokes[*index].samples.len())
            .sum();
        let next = self
            .samples
            .checked_sub(removed)
            .ok_or("ink history sample count is inconsistent")?;
        Ok((
            Delta::Delete {
                page,
                layer,
                indices,
            },
            next,
        ))
    }

    fn translate(
        self,
        place: (&str, &str),
        ids: &[String],
        offset: (f64, f64),
    ) -> (Self, Result<(Delta, usize), String>) {
        let delta = match self.admit_translation(place, ids, offset) {
            Ok(delta) => delta,
            Err(error) => return (self, Err(error)),
        };
        let samples = self.samples;
        let (editor, exchanged) = self.exchange(delta);
        let outcome = exchanged
            .map(|inverse| (inverse, samples))
            .map_err(|_| "ink history does not match its document".to_owned());
        (editor, outcome)
    }

    /// The new offsets of the selected strokes, each kept inside its page.
    fn admit_translation(
        &self,
        (page, layer): (&str, &str),
        ids: &[String],
        (dx, dy): (f64, f64),
    ) -> Result<Delta, String> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err("ink translation must be finite".to_owned());
        }
        let (page, layer) = self.position(page, layer)?;
        let strokes = &self.document.pages[page].layers[layer].strokes;
        let indices = selected(strokes, ids)?;
        let frame = self.document.pages[page].frame;
        let mut positions = Vec::with_capacity(indices.len());
        for index in indices {
            let stroke = &strokes[index];
            let offset = super::Point {
                x: stroke.offset.x + dx,
                y: stroke.offset.y + dy,
            };
            // Match persisted validation's addition order. Translating an
            // already-offset bounding box can round differently at an edge.
            if stroke.samples.iter().any(|sample| {
                !frame.contains(super::Point {
                    x: sample.point.x + offset.x,
                    y: sample.point.y + offset.y,
                })
            }) {
                return Err("moving ink would put a stroke outside its page".to_owned());
            }
            positions.push((index, offset));
        }
        Ok(Delta::Offsets {
            page,
            layer,
            positions,
        })
    }

    fn step(mut self, is_undo: bool) -> (Self, bool) {
        let entry = if is_undo {
            self.undo.pop()
        } else {
            self.redo.pop()
        };
        let Some(entry) = entry else {
            return (self, false);
        };
        let current_samples = self.samples;
        let (mut editor, exchanged) = self.exchange(entry.operation);
        match exchanged {
            Ok(operation) => {
                editor.samples = entry.restored_samples;
                let opposite = Entry {
                    operation,
                    restored_samples: current_samples,
                };
                if is_undo {
                    editor.redo.push(opposite);
                } else {
                    editor.undo.push(opposite);
                }
                (editor, true)
            }
            Err(operation) => {
                let original = Entry {
                    operation,
                    restored_samples: entry.restored_samples,
                };
                if is_undo {
                    editor.undo.push(original);
                } else {
                    editor.redo.push(original);
                }
                (editor, false)
            }
        }
    }

    /// Apply a delta to its layer and return its inverse, or return the delta
    /// unchanged when it no longer fits the document.
    fn exchange(mut self, delta: Delta) -> (Self, Result<Delta, Delta>) {
        let (page, layer) = delta.layer();
        let Some(target) = self
            .document
            .pages
            .get_mut(page)
            .and_then(|page| page.layers.get_mut(layer))
        else {
            return (self, Err(delta));
        };
        let strokes = std::mem::take(&mut target.strokes);
        let (strokes, exchanged) = match delta {
            Delta::Delete {
                page,
                layer,
                indices,
            } => delete(strokes, page, layer, indices),
            Delta::Insert {
                page,
                layer,
                strokes: added,
            } => insert(strokes, page, layer, added),
            Delta::Offsets {
                page,
                layer,
                positions,
            } => offsets(strokes, page, layer, positions),
        };
        target.strokes = strokes;
        (self, exchanged)
    }
}

fn selected(strokes: &[super::Stroke], ids: &[String]) -> Result<Vec<usize>, String> {
    if ids.is_empty() || ids.len() > super::MAX_STROKES {
        return Err("select a bounded nonempty set of ink strokes".to_owned());
    }
    let unique: std::collections::BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    if unique.len() != ids.len() {
        return Err("a stroke may be selected only once".to_owned());
    }
    let mut indices = Vec::with_capacity(ids.len());
    for (index, stroke) in strokes.iter().enumerate() {
        if unique.contains(stroke.id.as_str()) {
            indices.push(index);
        }
    }
    if indices.len() != ids.len() {
        return Err("a selected ink stroke is no longer available".to_owned());
    }
    Ok(indices)
}

fn delete(
    mut strokes: Vec<super::Stroke>,
    page: usize,
    layer: usize,
    indices: Vec<usize>,
) -> (Vec<super::Stroke>, Result<Delta, Delta>) {
    if indices.iter().any(|index| *index >= strokes.len())
        || indices.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return (
            strokes,
            Err(Delta::Delete {
                page,
                layer,
                indices,
            }),
        );
    }
    let mut removed = Vec::with_capacity(indices.len());
    for index in indices.into_iter().rev() {
        removed.push((index, strokes.remove(index)));
    }
    removed.reverse();
    (
        strokes,
        Ok(Delta::Insert {
            page,
            layer,
            strokes: removed,
        }),
    )
}

fn insert(
    mut strokes: Vec<super::Stroke>,
    page: usize,
    layer: usize,
    added: Vec<(usize, super::Stroke)>,
) -> (Vec<super::Stroke>, Result<Delta, Delta>) {
    let is_invalid = added.iter().enumerate().any(|(count, (at, _))| {
        strokes
            .len()
            .checked_add(count)
            .is_none_or(|length| *at > length)
    });
    if is_invalid || strokes.try_reserve(added.len()).is_err() {
        return (
            strokes,
            Err(Delta::Insert {
                page,
                layer,
                strokes: added,
            }),
        );
    }
    let mut indices = Vec::with_capacity(added.len());
    for (index, stroke) in added {
        strokes.insert(index, stroke);
        indices.push(index);
    }
    (
        strokes,
        Ok(Delta::Delete {
            page,
            layer,
            indices,
        }),
    )
}

fn offsets(
    mut strokes: Vec<super::Stroke>,
    page: usize,
    layer: usize,
    mut positions: Vec<(usize, super::Point)>,
) -> (Vec<super::Stroke>, Result<Delta, Delta>) {
    if positions.iter().any(|(index, _)| *index >= strokes.len()) {
        return (
            strokes,
            Err(Delta::Offsets {
                page,
                layer,
                positions,
            }),
        );
    }
    for (index, offset) in &mut positions {
        std::mem::swap(&mut strokes[*index].offset, offset);
    }
    (
        strokes,
        Ok(Delta::Offsets {
            page,
            layer,
            positions,
        }),
    )
}
