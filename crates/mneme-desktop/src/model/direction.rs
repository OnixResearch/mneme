//! Application direction records and one shared, read-only context boundary.
//! Native work, investigations and decisions remain owned by their existing
//! stores. These entities retain exact references, not parallel acceptance.

use serde::{Deserialize, Serialize};

pub mod cairn;
mod context;
mod records;

pub use context::{Manifest, Query, RecallMode, RecallObservation, RecordedAnswer};

pub const PROFILE_TYPE: &str = "mneme-project-direction-v1";
pub const BINDING_TYPE: &str = "mneme-direction-binding-v1";
pub const ANSWER_TYPE: &str = "mneme-direction-answer-v1";
const JSON_PROPERTY: &str = "direction-json";

/// A host-authenticated local service. Transport callers must authorize the
/// scope before constructing it; MCP does so through LocalSession on every call.
#[derive(Clone)]
pub struct Service {
    root: std::path::PathBuf,
    actor: String,
    scope: mneme_core::ScopeId,
    cache: mneme_store::SharedRecordCache,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub id: String,
    pub expected: Option<mneme_notes::direction::Pin>,
    pub base: String,
    pub generation: u64,
    pub operation_key: String,
    pub profile: mneme_notes::direction::Profile,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mutation<T> {
    pub base: String,
    pub generation: u64,
    pub operation_key: String,
    pub value: T,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub pin: mneme_notes::direction::Pin,
    pub workspace: String,
    pub actor: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub pin: mneme_notes::direction::Pin,
    pub predecessor: Option<String>,
    pub actor: String,
    pub profile: mneme_notes::direction::Profile,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Listing {
    pub workspace: String,
    pub generation: u64,
    pub scope: String,
    pub profiles: Vec<Revision>,
    pub omitted: bool,
}

impl Service {
    pub fn new(
        root: impl AsRef<std::path::Path>,
        actor: impl Into<String>,
        scope: mneme_core::ScopeId,
        cache: mneme_store::SharedRecordCache,
    ) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
            actor: actor.into(),
            scope,
            cache,
        }
    }

    fn open(&self) -> Result<mneme_store::Workspace, super::UiError> {
        // No recovery, registration, publication, plan execution or source sync
        // in an inspection path. Startup recovery belongs to the existing owner.
        Ok(mneme_store::Workspace::open_with_cache(
            &self.root,
            mneme_store::WorkspaceConfig::new(
                Box::new(mneme_store::SystemClock),
                Box::new(mneme_store::NoFaults),
            ),
            self.cache.clone(),
        )?)
    }

    fn access(&self) -> mneme_memory::Access {
        mneme_memory::Access::scopes([self.scope.clone()])
    }

    pub fn metadata(&self) -> Result<(String, u64), super::UiError> {
        let workspace = self.open()?;
        Ok((
            workspace.current_revision()?.to_hex(),
            workspace.eligibility_generation()?,
        ))
    }

    pub fn list(&self, limit: u32) -> Result<Listing, super::UiError> {
        let limit = page_limit(limit, "direction list limit must be 1–128")?;
        let mut workspace = self.open()?;
        let generation = workspace.eligibility_generation()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, self.access()).view_at(Some(generation))?;
        let mut profiles = Vec::with_capacity(limit);
        let mut is_omitted = false;
        for record in &view.snapshot().records {
            if record.scope != self.scope || !records::is_type(record, PROFILE_TYPE) {
                continue;
            }
            if records::eligible(&view, record, &self.scope).is_err() {
                continue;
            }
            let profile: mneme_notes::direction::Profile = records::decode(record, PROFILE_TYPE)?;
            if !context::profile_safe(&view, &profile, &self.scope) {
                continue;
            }
            if profiles.len() == limit {
                is_omitted = true;
                break;
            }
            profiles.push(Revision {
                pin: mneme_notes::direction::Pin::of(record),
                predecessor: record.predecessor.map(|id| id.to_hex()),
                actor: records::actor(record)?,
                profile,
            });
        }
        profiles.sort_by(|left, right| left.pin.cmp(&right.pin));
        let _guard = workspace.eligibility_guard(generation)?;
        current_revision(&workspace, &view)?;
        Ok(Listing {
            workspace: view.revision().to_hex(),
            generation,
            scope: self.scope.to_string(),
            profiles,
            omitted: is_omitted,
        })
    }

    /// Retained exact revisions, with current dependency/access fences applied.
    pub fn history(&self, id: &str, limit: u32) -> Result<Vec<Revision>, super::UiError> {
        let limit = page_limit(limit, "history limit must be 1–128")?;
        let id = record_id(id)?;
        let mut workspace = self.open()?;
        let generation = workspace.eligibility_generation()?;
        let view =
            mneme_memory::Engine::new(&mut workspace, self.access()).view_at(Some(generation))?;
        records::eligible(&view, view.record(id)?, &self.scope)?;
        let mut history = Vec::with_capacity(limit);
        let mut before = None;
        let mut visited = 0;
        while visited < limit {
            let page = workspace.record_revision_commits(id, before)?;
            for entry in page.entries {
                if visited == limit {
                    break;
                }
                visited += 1;
                let record = entry.record;
                if records::eligible(&view, &record, &self.scope).is_err() {
                    continue;
                }
                let profile: mneme_notes::direction::Profile =
                    records::decode(&record, PROFILE_TYPE)?;
                if !context::profile_safe(&view, &profile, &self.scope) {
                    continue;
                }
                history.push(Revision {
                    pin: mneme_notes::direction::Pin::of(&record),
                    actor: entry.commit.actor,
                    predecessor: record.predecessor.map(|id| id.to_hex()),
                    profile,
                });
            }
            if !page.has_more {
                break;
            }
            before = page.next_before_sequence;
            if before.is_none() {
                return Err(invalid("retained history page lacks its continuation"));
            }
        }
        let _guard = workspace.eligibility_guard(generation)?;
        current_revision(&workspace, &view)?;
        Ok(history)
    }

    pub fn save(&self, edit: &Edit) -> Result<Receipt, super::UiError> {
        edit.profile.validate().map_err(invalid)?;
        let id = record_id(&edit.id)?;
        if let Some(expected) = &edit.expected {
            expected.validate().map_err(invalid)?;
            if expected.record != edit.id {
                return Err(invalid("expected pin names another direction"));
            }
        }
        let pins = edit.profile.pins();
        self.commit(records::Write {
            id,
            kind: PROFILE_TYPE,
            expected: edit.expected.as_ref(),
            base: &edit.base,
            generation: edit.generation,
            key: &edit.operation_key,
            json: serde_json::to_string(&edit.profile)?,
            pins,
        })
    }

    /// One immutable binding per native attempt. Revising direction never
    /// rewrites the binding of a prior attempt.
    pub fn bind(
        &self,
        request: &Mutation<mneme_notes::direction::Binding>,
    ) -> Result<Receipt, super::UiError> {
        request.value.validate().map_err(invalid)?;
        let mut workspace = self.open()?;
        let view = mneme_memory::Engine::new(&mut workspace, self.access())
            .view_at(Some(request.generation))?;
        let direction =
            records::retained(&workspace, &view, &request.value.direction, &self.scope)?;
        let profile: mneme_notes::direction::Profile = records::decode(&direction, PROFILE_TYPE)?;
        for (pins, role) in [
            (
                &request.value.decisions,
                mneme_notes::direction::Role::Decision,
            ),
            (
                &request.value.assumptions,
                mneme_notes::direction::Role::Assumption,
            ),
        ] {
            if pins.iter().any(|pin| {
                !profile
                    .references
                    .iter()
                    .any(|reference| reference.role == role && reference.pin == *pin)
            }) {
                return Err(invalid(
                    "binding premise is not in the exact selected direction revision",
                ));
            }
        }
        let identity = serde_json::to_string(&(
            "direction-binding",
            &self.scope.to_string(),
            &request.value.attempt.owner,
            &request.value.attempt.id,
        ))?;
        let id = super::derived_record_id(&identity)?;
        let pins = std::iter::once(&request.value.direction)
            .chain(&request.value.decisions)
            .chain(&request.value.assumptions)
            .collect();
        self.commit(records::Write {
            id,
            kind: BINDING_TYPE,
            expected: None,
            base: &request.base,
            generation: request.generation,
            key: &request.operation_key,
            json: serde_json::to_string(&request.value)?,
            pins,
        })
    }

    /// Operator-only attributed answer. Agent transport deliberately exposes no
    /// write tool that can pretend a model's answer was the user's preference.
    pub fn answer(
        &self,
        request: &Mutation<mneme_notes::direction::Answer>,
    ) -> Result<Receipt, super::UiError> {
        if !records::human_actor(&self.actor) {
            return Err(super::UiError::Denied);
        }
        request.value.validate().map_err(invalid)?;
        let mut workspace = self.open()?;
        let view = mneme_memory::Engine::new(&mut workspace, self.access()).view()?;
        let direction =
            records::retained(&workspace, &view, &request.value.direction, &self.scope)?;
        let profile: mneme_notes::direction::Profile = records::decode(&direction, PROFILE_TYPE)?;
        if !profile.questions.contains(&request.value.question) {
            return Err(invalid("answer does not match an exact recorded question"));
        }
        let identity = serde_json::to_string(&(
            "direction-answer",
            &self.scope.to_string(),
            &request.value.direction.record,
            &request.value.question.id,
            &request.operation_key,
        ))?;
        let id = super::derived_record_id(&identity)?;
        let pins = std::iter::once(&request.value.direction)
            .chain(request.value.question.validity.iter())
            .collect();
        self.commit(records::Write {
            id,
            kind: ANSWER_TYPE,
            expected: None,
            base: &request.base,
            generation: request.generation,
            key: &request.operation_key,
            json: serde_json::to_string(&request.value)?,
            pins,
        })
    }

    /// Reproducible read only. It never records exposure or accepts a proposal.
    pub fn context(&self, query: &Query) -> Result<Manifest, super::UiError> {
        context::assemble(self, query)
    }

    /// A cached result is a query recipe, not authority to release old text.
    /// Current correction/access/withdrawal facts are loaded again, even when
    /// an old caller-supplied manifest claims its generation is still current.
    pub fn deliver_cached(&self, cached: &Manifest) -> Result<Manifest, super::UiError> {
        self.context(&cached.query)
    }

    /// Emit a bounded local JSON file suitable for a declared Cairn project_fact
    /// reference. No policy class is granted to the exported Mneme context.
    pub fn export(
        &self,
        query: &Query,
        path: &std::path::Path,
    ) -> Result<Manifest, super::UiError> {
        let manifest = self.context(query)?;
        let workspace = self.open()?;
        let generation = manifest.generation;
        let _guard = workspace.eligibility_guard(generation)?;
        if workspace.current_revision()?.to_hex() != manifest.workspace {
            return Err(super::UiError::Conflict(
                "workspace changed before context export".to_owned(),
            ));
        }
        let bytes = serde_json::to_vec_pretty(&manifest)?;
        if bytes.len() > 2 * 1024 * 1024 {
            return Err(invalid("context manifest export exceeds 2 MiB"));
        }
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(super::io_error)?;
        file.write_all(&bytes).map_err(super::io_error)?;
        file.sync_all().map_err(super::io_error)?;
        Ok(manifest)
    }
}

fn invalid(message: impl Into<String>) -> super::UiError {
    super::UiError::State(message.into())
}

/// The most profiles or revisions one list or history read returns.
pub const MAX_PAGE: u32 = 128;

/// A requested page size, admitted when it is 1 to `MAX_PAGE`.
fn page_limit(limit: u32, refusal: &str) -> Result<usize, super::UiError> {
    if limit == 0 || limit > MAX_PAGE {
        return Err(invalid(refusal));
    }
    usize::try_from(limit).map_err(|error| invalid(error.to_string()))
}

fn record_id(value: &str) -> Result<mneme_core::RecordId, super::UiError> {
    mneme_core::RecordId::from_hex(value).map_err(invalid)
}

fn current_revision(
    workspace: &mneme_store::Workspace,
    view: &mneme_memory::View,
) -> Result<(), super::UiError> {
    if workspace.current_revision()? != view.revision() {
        Err(super::UiError::Conflict(
            "workspace changed during context read; retry the query".to_owned(),
        ))
    } else {
        Ok(())
    }
}
