/// What a selected passage is attached for: the investigation part it
/// belongs to, the author's reading of it, and its relation.
#[derive(Clone, Copy, Debug)]
pub struct PassageUse<'a> {
    pub target: &'a str,
    pub interpretation: &'a str,
    pub relation: crate::model::research::types::Relation,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Select {
    pub document: String,
    pub view: String,
    pub view_generation: u64,
    pub workspace_revision: String,
    pub generation: u64,
    pub start: u64,
    pub end: u64,
}

impl crate::notes::Vault {
    /// Select from committed source coordinates. A renderer first uses SourceMap.
    pub fn select_passage(
        &self,
        request: &Select,
    ) -> Result<crate::model::research::passage::Selection, crate::model::UiError> {
        if request.view.is_empty() || request.view.len() > 128 {
            return Err(crate::model::research::invalid(
                "view identity must contain 1–128 bytes",
            ));
        }
        let workspace = self.open_workspace_handle()?;
        let view = super::view_at(&workspace, self.scope(), None)?;
        if view.revision().to_hex() != request.workspace_revision
            || view.snapshot().eligibility_generation != request.generation
        {
            return Err(crate::model::UiError::Conflict(
                "source view changed; select again".to_owned(),
            ));
        }
        let document = mneme_core::RecordId::from_hex(&request.document)
            .map_err(crate::model::research::invalid)?;
        let record = super::scoped_record(&view, document, self.scope())?;
        let doc = mneme_doc::DocumentView::parse(record.clone())?;
        let source = exact_source(
            &view,
            self.scope(),
            mneme_core::SourcePin::new(doc.source.source, doc.source.revision),
        )?;
        let range = usize::try_from(request.start)
            .map_err(|e| crate::model::research::invalid(e.to_string()))?
            ..usize::try_from(request.end)
                .map_err(|e| crate::model::research::invalid(e.to_string()))?;
        let quote = source.get(range).ok_or_else(|| {
            crate::model::research::invalid("selected range is not a retained UTF-8 range")
        })?;
        let citation = crate::model::research::passage::Citation {
            document: document.to_hex(),
            document_revision: record.revision_id.to_hex(),
            workspace_revision: view.revision().to_hex(),
            source: doc.source.source.to_hex(),
            source_revision: doc.source.revision.to_hex(),
            content_digest: mneme_core::ContentDigest::of_source_bytes(source.as_bytes()).to_hex(),
            start: request.start,
            end: request.end,
            quote_digest: mneme_core::ContentDigest::of_source_bytes(quote.as_bytes()).to_hex(),
            representation: if mneme_notes::Format::of_path(doc.path.as_deref().unwrap_or(""))
                == mneme_notes::Format::Markdown
            {
                "captured-markdown".to_owned()
            } else {
                "captured-asciidoc".to_owned()
            },
        };
        citation
            .validate()
            .map_err(crate::model::research::invalid)?;
        workspace.recheck(view.snapshot())?;
        Ok(crate::model::research::passage::Selection {
            view: request.view.clone(),
            view_generation: request.view_generation,
            workspace_revision: request.workspace_revision.clone(),
            eligibility_generation: request.generation,
            scope: self.scope().to_string(),
            citation,
        })
    }

    /// Reopen old bytes, never the latest note. Current document/source access
    /// and suppression apply even when the workspace snapshot is historical.
    pub fn open_passage(
        &self,
        citation: &crate::model::research::passage::Citation,
    ) -> Result<crate::model::research::passage::Opened, crate::model::UiError> {
        citation
            .validate()
            .map_err(crate::model::research::invalid)?;
        let workspace = self.open_workspace_handle()?;
        let current = super::view_at(&workspace, self.scope(), None)?;
        let id = mneme_core::RecordId::from_hex(&citation.document)
            .map_err(crate::model::research::invalid)?;
        super::scoped_record(&current, id, self.scope())?;
        let selected = mneme_core::WorkspaceRevisionId::from_hex(&citation.workspace_revision)
            .map_err(crate::model::research::invalid)?;
        let historic = super::view_at(&workspace, self.scope(), Some(selected))?;
        let record = super::scoped_record(&historic, id, self.scope())?;
        let doc = mneme_doc::DocumentView::parse(record.clone())?;
        if record.revision_id.to_hex() != citation.document_revision
            || doc.source.source.to_hex() != citation.source
            || doc.source.revision.to_hex() != citation.source_revision
        {
            return Err(crate::model::research::invalid(
                "citation is not bound to this document revision",
            ));
        }
        let source = exact_source(
            &current,
            self.scope(),
            citation.pin().map_err(crate::model::research::invalid)?,
        )?;
        let quote = citation
            .checked_quote(&source)
            .map_err(crate::model::research::invalid)?
            .to_owned();
        let properties = mneme_notes::vault::properties::of_source(
            &source,
            mneme_notes::Format::of_path(doc.path.as_deref().unwrap_or("")),
        );
        let property = |name: &str| {
            properties
                .iter()
                .find(|p| p.name == name)
                .map(|p| p.value.clone())
        };
        let source_url =
            property("source").filter(|url| mneme_notes::linking::web::is_http_url(url));
        let captured = property("captured");
        workspace.recheck(current.snapshot())?;
        workspace.recheck(historic.snapshot())?;
        Ok(crate::model::research::passage::Opened {
            citation: citation.clone(),
            selected_revision: current.revision().to_hex(),
            generation: current.snapshot().eligibility_generation,
            scope: self.scope().to_string(),
            source,
            quote,
            source_url,
            captured,
        })
    }

    pub fn copy_passage(
        &self,
        selection: &crate::model::research::passage::Selection,
        view: &str,
        generation: u64,
    ) -> Result<String, crate::model::UiError> {
        self.check_passage_selection(selection, view, generation)?;
        self.export_citation(&selection.citation)
    }

    /// Historical citation export still reopens the exact retained bytes.
    pub fn export_citation(
        &self,
        citation: &crate::model::research::passage::Citation,
    ) -> Result<String, crate::model::UiError> {
        let opened = self.open_passage(citation)?;
        Ok(format!(
            "{}\n\n{}\nRepresentation: {} (not the live page or all its assets)\nSource URL: {}\nCaptured: {}",
            opened.quote,
            citation.uri(),
            citation.representation,
            opened.source_url.as_deref().unwrap_or("not recorded"),
            opened.captured.as_deref().unwrap_or("not recorded")
        ))
    }

    pub fn check_passage_selection(
        &self,
        selection: &crate::model::research::passage::Selection,
        view: &str,
        generation: u64,
    ) -> Result<(), crate::model::UiError> {
        if selection.view != view
            || selection.view_generation != generation
            || selection.scope != self.scope().to_string()
            || selection.citation.workspace_revision != selection.workspace_revision
        {
            return Err(crate::model::UiError::Conflict(
                "passage belongs to a different or stale view".to_owned(),
            ));
        }
        let workspace = self.open_workspace_handle()?;
        if workspace.current_revision()?.to_hex() != selection.workspace_revision
            || workspace.eligibility_generation()? != selection.eligibility_generation
        {
            return Err(crate::model::UiError::Conflict(
                "passage projection changed; select again".to_owned(),
            ));
        }
        self.open_passage(&selection.citation)?;
        Ok(())
    }

    /// Attach without modifying the source or promoting an empirical claim.
    pub fn attach_passage(
        &self,
        edit: &super::Edit,
        selection: &crate::model::research::passage::Selection,
        (view, generation): (&str, u64),
        passage_use: PassageUse<'_>,
    ) -> Result<super::Saved, crate::model::UiError> {
        let PassageUse {
            target,
            interpretation,
            relation,
        } = passage_use;
        // The exact command's engine replay precedes stale-base admission. Do
        // not pre-reject a lost-response retry because its own commit moved HEAD.
        if selection.view != view
            || selection.view_generation != generation
            || selection.scope != self.scope().to_string()
            || selection.citation.workspace_revision != selection.workspace_revision
        {
            return Err(crate::model::UiError::Conflict(
                "passage belongs to a different or stale view".to_owned(),
            ));
        }
        if edit.base != selection.workspace_revision
            || edit.generation != selection.eligibility_generation
        {
            return Err(crate::model::UiError::Conflict(
                "investigation and passage must share a selected revision".to_owned(),
            ));
        }
        let mut proposed = edit.clone();
        let seed = serde_json::to_string(&(target, &selection.citation, interpretation, relation))?;
        let id = format!(
            "passage-{}",
            mneme_core::ContentDigest::of_source_bytes(seed.as_bytes()).to_hex()
        );
        if !proposed.proposal.passages.iter().any(|a| a.id == id) {
            proposed
                .proposal
                .passages
                .push(crate::model::research::types::Attachment {
                    id,
                    target: target.to_owned(),
                    citation: selection.citation.clone(),
                    interpretation: interpretation.to_owned(),
                    relation,
                });
        }
        self.save_research(&proposed)
    }
}

fn exact_source(
    view: &mneme_memory::View,
    scope: &mneme_core::ScopeId,
    pin: mneme_core::SourcePin,
) -> Result<String, crate::model::UiError> {
    let source = view
        .source_at(pin.source(), pin.revision())
        .map_err(|_| crate::model::UiError::Denied)?;
    if source.record.scope != *scope {
        return Err(crate::model::UiError::Denied);
    }
    match view.source_status_for(&source)? {
        mneme_memory::SourceStatus::Retained(bytes)
            if bytes.len() <= crate::model::research::passage::MAX_SOURCE =>
        {
            String::from_utf8(bytes)
                .map_err(|_| crate::model::research::invalid("retained source is not UTF-8"))
        }
        mneme_memory::SourceStatus::Retained(_) => Err(crate::model::research::invalid(
            "retained source exceeds the 4 MiB read bound",
        )),
        status => Err(crate::model::research::invalid(format!(
            "passage source unavailable: {:?}",
            status.availability()
        ))),
    }
}
