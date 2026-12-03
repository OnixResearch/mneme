//! Retained README pilot. This imports reports; it never runs a benchmark.

/// The pilot's alternatives, fixed by the retained report it imports.
fn manifest_reuse_alternatives() -> Vec<super::Alternative> {
    vec![
        super::Alternative {
            id: "baseline".to_owned(),
            title: "Keep the existing implementation".to_owned(),
            approach: "Retain the reviewed baseline; commit/snapshot cost remains open.".to_owned(),
            status: super::AlternativeStatus::Recommended,
            reason: "No qualified performance improvement is established by this report."
                .to_owned(),
        },
        super::Alternative {
            id: "reuse".to_owned(),
            title: "Manifest-reuse candidate".to_owned(),
            approach: "Reuse retained manifest state as described by the imported report."
                .to_owned(),
            status: super::AlternativeStatus::Rejected,
            reason: "The retained README reports a regression beyond its stated limit.".to_owned(),
        },
    ]
}

impl crate::notes::Vault {
    pub fn manifest_reuse_pilot(
        &self,
        readme: &str,
        result_artifact: Option<&str>,
    ) -> Result<super::Saved, crate::model::UiError> {
        let (note, artifacts, source) = self.manifest_reuse_sources(readme, result_artifact)?;
        let mut edit = self.manifest_reuse_edit()?;
        self.manifest_reuse_pilot_steps(readme, note, artifacts, source, &mut edit)?;
        self.save_research(&edit)
    }

    /// Import the retained report and any retained result into the pilot.
    fn manifest_reuse_sources(
        &self,
        readme: &str,
        result_artifact: Option<&str>,
    ) -> Result<
        (
            mneme_core::RecordId,
            Vec<super::RecordPin>,
            mneme_doc::DocumentView,
        ),
        crate::model::UiError,
    > {
        if readme.len() > super::passage::MAX_SOURCE
            || !readme.contains("18.3%")
            || !readme.contains("10%")
        {
            return Err(super::invalid(
                "the supplied retained README does not contain the reviewed 18.3%/10% report, or exceeds the source bound",
            ));
        }
        let note = self.create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Manifest reuse retained README",
            format: mneme_notes::Format::Markdown,
            source: readme,
        })?;
        let artifacts = self.manifest_artifacts(result_artifact)?;
        let source = self.scoped_document(note)?;
        Ok((note, artifacts, source))
    }

    /// Retain the supplied result artifact, if any, as a pinned source.
    fn manifest_artifacts(
        &self,
        result_artifact: Option<&str>,
    ) -> Result<Vec<super::RecordPin>, crate::model::UiError> {
        let mut artifacts = Vec::new();
        if let Some(result) = result_artifact {
            if result.len() > super::passage::MAX_SOURCE {
                return Err(super::invalid("retained result artifact exceeds 4 MiB"));
            }
            artifacts.push(self.retained_result(result)?);
        }
        Ok(artifacts)
    }

    /// The pinned source for one retained result artifact.
    fn retained_result(&self, result: &str) -> Result<super::RecordPin, crate::model::UiError> {
        let id = self.create_note_from_source(crate::notes::creation::AuthoredNote {
            title: "Manifest reuse retained result (not rerun)",
            format: mneme_notes::Format::Markdown,
            source: result,
        })?;
        let doc = self.scoped_document(id)?;
        Ok(super::RecordPin::new(
            doc.source.source,
            doc.source.revision,
        ))
    }

    /// The pilot edit, fixed by the retained report's interpretation.
    fn manifest_reuse_edit(&self) -> Result<super::Edit, crate::model::UiError> {
        let mut edit = self.prepare_research(
            None,
            Some("Should the manifest-reuse candidate replace the retained-workload baseline?"),
        )?;
        edit.proposal.interpretation = "The supplied README reports an 18.3% ZFS p95 regression against a 10% limit. This is a retained report, not a benchmark executed by this workflow.".to_owned();
        edit.proposal.alternatives = manifest_reuse_alternatives();
        Ok(edit)
    }

    fn manifest_reuse_pilot_steps(
        &self,
        readme: &str,
        note: mneme_core::RecordId,
        artifacts: Vec<super::RecordPin>,
        source: mneme_doc::DocumentView,
        edit: &mut super::Edit,
    ) -> Result<(), crate::model::UiError> {
        let unavailable = if artifacts.is_empty() {
            vec!["Original historical result/source manifest not supplied. No original run, latency sample or environment has been reconstructed.".to_owned()]
        } else {
            Vec::new()
        };
        edit.proposal.attempts.push(super::Attempt {
            id: "retained-historical-report".to_owned(), alternative: "reuse".to_owned(),
            setup: "Historical attempt reported by the imported README; exact setup is unavailable unless present in the supplied retained artifact.".to_owned(),
            sources: vec![super::RecordPin::new(source.source.source, source.source.revision)], artifacts,
            outcome: super::Outcome::InconclusiveMeasurement,
            observation: "Report says 18.3% regression against a 10% limit; this capture does not independently qualify the historical measurement.".to_owned(), unavailable,
        });
        edit.proposal.decisions.push(super::Decision {
            id: "retain-baseline".to_owned(), option: "baseline".to_owned(), kind: super::ChoiceKind::LocalResearch,
            maker: self.actor().to_owned(), rationale: "Keep the baseline while reviewing the retained regression report; no new benchmark was executed.".to_owned(),
            effective_scope: self.scope().to_string(), authority_policy: "local research review; not a native ADR or empirical acceptance".to_owned(),
            assumptions: Vec::new(), claims: Vec::new(), subsequent_work: Vec::new(), supersedes: None,
        });
        edit.proposal.unresolved.push("Recover original source/results and environment before making a reproducibility or new performance claim.".to_owned());
        let start = readme
            .find("18.3%")
            .ok_or_else(|| super::invalid("reported passage unavailable"))?;
        let selection = self.select_passage(&super::Select {
            document: note.to_hex(),
            view: "manifest-report-pilot".to_owned(),
            view_generation: 0,
            workspace_revision: edit.base.clone(),
            generation: edit.generation,
            start: start as u64,
            end: (start + "18.3%".len()) as u64,
        })?;
        edit.proposal.passages.push(super::Attachment {
            id: "reported-regression".to_owned(), target: "retain-baseline".to_owned(), citation: selection.citation,
            interpretation: "A quotation of the retained README's reported regression, not raw historical benchmark evidence.".to_owned(), relation: super::Relation::Organization,
        });
        Ok(())
    }
}
