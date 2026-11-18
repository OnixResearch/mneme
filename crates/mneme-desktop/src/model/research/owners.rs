//! Exact native work inspection, never work dispatch or acceptance inference.

#[derive(Clone, Debug, serde::Serialize)]
pub struct WorkSource {
    pub id: String,
    pub owner: super::Owner,
    pub identity: String,
    pub version: String,
    pub pin: super::RecordPin,
    pub text: Option<String>,
    pub unavailable: Option<String>,
}

pub(super) fn inspect(
    work: &super::NativeWork,
    workspace: &mneme_store::Workspace,
    current: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
) -> WorkSource {
    let read = || -> Result<String, crate::model::UiError> {
        let (id, revision) = work.source.ids().map_err(super::invalid)?;
        super::scoped_record(current, id, scope)?;
        let record = workspace
            .record_revisions(id)?
            .into_iter()
            .find(|r| r.revision_id == revision && r.scope == *scope)
            .ok_or_else(|| super::invalid("exact native owner source revision is unavailable"))?;
        let pin = match record.kind {
            mneme_core::RecordKind::SourceRevision => mneme_core::SourcePin::new(id, revision),
            mneme_core::RecordKind::Document => {
                let doc = mneme_doc::DocumentView::parse(record)?;
                mneme_core::SourcePin::new(doc.source.source, doc.source.revision)
            }
            _ => {
                return Err(super::invalid(
                    "native work inspection requires a retained document or source, not an authored cue",
                ));
            }
        };
        let source = current.source_at(pin.source(), pin.revision())?;
        if source.record.scope != *scope {
            return Err(crate::model::UiError::Denied);
        }
        match current.source_status_for(&source)? {
            mneme_memory::SourceStatus::Retained(bytes) if bytes.len() <= 64 * 1024 => {
                String::from_utf8(bytes)
                    .map_err(|_| super::invalid("native owner source is not UTF-8"))
            }
            mneme_memory::SourceStatus::Retained(_)
            | mneme_memory::SourceStatus::Pruned
            | mneme_memory::SourceStatus::Erased
            | mneme_memory::SourceStatus::Inaccessible(_)
            | mneme_memory::SourceStatus::Corrupt(_) => Err(super::invalid(
                "native owner source unavailable or exceeds 64 KiB inspection bound",
            )),
        }
    };
    let (text, unavailable) = match read() {
        Ok(text) => (Some(text), None),
        Err(error) => (None, Some(error.to_string())),
    };
    WorkSource {
        id: work.id.clone(),
        owner: work.owner,
        identity: work.identity.clone(),
        version: work.version.clone(),
        pin: work.source.clone(),
        text,
        unavailable,
    }
}
