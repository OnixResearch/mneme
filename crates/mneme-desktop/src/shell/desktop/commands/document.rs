//! Execution of open-document controller commands off the UI thread.

use super::*;

/// Report a failed save with its reconciliation hint and the controller state
/// the failure left behind.
fn save_failure(
    controller: mneme_desktop::model::WorkspaceController,
    error: &mneme_desktop::model::UiError,
) -> CommandFailure {
    CommandFailure {
        message: save_failure_message(controller.state(), error),
        is_unavailable: controller.state().unavailable.is_some(),
        is_cancelled: false,
        controller: Some(Box::new(controller)),
    }
}

/// Report a failed document command and the controller state it left behind.
fn command_failure(
    controller: mneme_desktop::model::WorkspaceController,
    error: &mneme_desktop::model::UiError,
) -> CommandFailure {
    CommandFailure {
        message: error.to_string(),
        is_unavailable: controller.state().unavailable.is_some(),
        is_cancelled: false,
        controller: Some(Box::new(controller)),
    }
}

/// Describe a changed controller as the outcome of a commit.
fn changed(
    controller: mneme_desktop::model::WorkspaceController,
    message: String,
    effect: CommitEffect,
) -> CommandOutcome {
    let selection = capture_selection_from(&controller);
    CommandOutcome::Document(Box::new(DocumentCommand {
        controller,
        selection,
        message,
        effect,
    }))
}

/// Describe one applied commit outcome.
fn commit_outcome(
    controller: mneme_desktop::model::WorkspaceController,
    outcome: mneme_desktop::model::views::runtime::UiOutcome,
    effect: CommitEffect,
) -> CommandOutcome {
    changed(
        controller,
        format!(
            "{} at revision {} generation {}",
            outcome.status, outcome.revision, outcome.generation
        ),
        effect,
    )
}

/// Commit the recoverable draft.
fn save_command(
    mut controller: mneme_desktop::model::WorkspaceController,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.apply(mneme_desktop::model::views::runtime::UiIntent::SaveDraft) {
        Ok(Some(outcome)) => Ok(changed(
            controller,
            format!(
                "committed revision {} generation {}; publication {}",
                outcome.revision, outcome.generation, outcome.publication
            ),
            CommitEffect::Keep,
        )),
        Ok(None) => Err(failure("save returned no outcome".to_owned(), false)),
        Err(error) => Err(save_failure(controller, &error)),
    }
}

/// Reload the open document from the committed state.
fn refresh_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    cause: RefreshCause,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.apply(mneme_desktop::model::views::runtime::UiIntent::Refresh) {
        Ok(_) => Ok(changed(
            controller,
            cause.report().to_owned(),
            CommitEffect::Reload,
        )),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Drop the recoverable draft.
fn discard_command(
    mut controller: mneme_desktop::model::WorkspaceController,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.apply(mneme_desktop::model::views::runtime::UiIntent::DiscardDraft) {
        Ok(_) => Ok(changed(
            controller,
            "draft discarded".to_owned(),
            CommitEffect::Draft,
        )),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Move the draft's base onto the current committed revision.
fn rebase_command(
    mut controller: mneme_desktop::model::WorkspaceController,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.apply(mneme_desktop::model::views::runtime::UiIntent::RebaseDraft) {
        Ok(_) => Ok(changed(
            controller,
            "draft rebased on the current committed revision".to_owned(),
            CommitEffect::Draft,
        )),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Refresh the document revision and safely rebase after an image import.
fn rebase_after_image_import(
    mut controller: mneme_desktop::model::WorkspaceController,
) -> Result<CommandOutcome, CommandFailure> {
    if let Err(error) = controller.refresh() {
        return Err(image_draft_failure(
            command_failure(controller, &error),
            "refreshed",
        ));
    }
    match controller.apply(mneme_desktop::model::views::runtime::UiIntent::RebaseDraft) {
        Ok(_) => Ok(changed(
            controller,
            "image inserted · draft rebased to the current revision · note not saved".to_owned(),
            CommitEffect::Draft,
        )),
        Err(error) => Err(image_draft_failure(
            command_failure(controller, &error),
            "rebased",
        )),
    }
}

/// Report an image-import failure, keeping the imported draft.
fn image_draft_failure(mut failure: CommandFailure, action: &str) -> CommandFailure {
    failure.message = format!(
        "the image is in the unsaved draft, but the draft could not be {action}: {}",
        failure.message
    );
    failure
}

/// Commit the draft as a new note.
fn copy_command(
    mut controller: mneme_desktop::model::WorkspaceController,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.save_draft_as_copy() {
        Ok(document) => Ok(changed(
            controller,
            format!("draft committed as a new note {document}"),
            CommitEffect::Draft,
        )),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Commit one property through its typed control.
fn property_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    selection: mneme_desktop::model::views::entities::Selection,
    name: String,
    value: mneme_core::Value,
) -> Result<CommandOutcome, CommandFailure> {
    let intent = mneme_desktop::model::views::runtime::UiIntent::EditProperty {
        selection,
        name,
        value,
    };
    match controller.apply(intent) {
        Ok(Some(outcome)) => Ok(commit_outcome(controller, outcome, CommitEffect::Property)),
        Ok(None) => Err(failure(
            "property edit returned no outcome".to_owned(),
            false,
        )),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Change or clear the document's bound entity.
fn binding_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    selection: mneme_desktop::model::views::entities::Selection,
    entity: Option<mneme_core::RecordId>,
) -> Result<CommandOutcome, CommandFailure> {
    let intent =
        mneme_desktop::model::views::runtime::UiIntent::ChangeBinding { selection, entity };
    match controller.apply(intent) {
        Ok(Some(outcome)) => Ok(changed(
            controller,
            format!("binding cleared at revision {}", outcome.revision),
            CommitEffect::Keep,
        )),
        Ok(None) => Err(failure("binding returned no outcome".to_owned(), false)),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Commit one authored table cell.
fn cell_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    page: Box<mneme_desktop::model::views::tables::TablePage>,
    row: mneme_core::RecordId,
    column: String,
    value: mneme_core::Value,
) -> Result<CommandOutcome, CommandFailure> {
    match controller.edit_table_cell(&page, row, &column, value) {
        Ok(outcome) => Ok(commit_outcome(controller, outcome, CommitEffect::Keep)),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Decide one proposal through its inspector.
fn proposal_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    inspector: Box<mneme_desktop::model::views::audit::ClaimInspector>,
    rationale: String,
    decision: ProposalDecision,
) -> Result<CommandOutcome, CommandFailure> {
    let result = match decision {
        ProposalDecision::Accept => controller.accept_proposal(&inspector, &rationale),
        ProposalDecision::Reject => controller.reject_proposal(&inspector, &rationale),
    };
    match result {
        Ok(outcome) => Ok(commit_outcome(controller, outcome, CommitEffect::Keep)),
        Err(error) => Err(command_failure(controller, &error)),
    }
}

/// Run one command over the open document's controller.
pub(super) fn run_document_command(
    mut controller: mneme_desktop::model::WorkspaceController,
    instruction: DocumentInstruction,
) -> Result<CommandOutcome, CommandFailure> {
    match instruction {
        DocumentInstruction::ListDrafts => match controller.available_drafts() {
            Ok(inventory) => Ok(CommandOutcome::DraftInventory(inventory)),
            Err(error) => Err(command_failure(controller, &error)),
        },
        DocumentInstruction::RecoverDraft(candidate) => {
            match controller.recover_draft(&candidate) {
                Ok(()) => Ok(changed(
                    controller,
                    format!(
                        "recovered draft from session {} version {}",
                        candidate.session_id.as_deref().unwrap_or("legacy"),
                        candidate.version
                    ),
                    CommitEffect::Draft,
                )),
                Err(error) => Err(command_failure(controller, &error)),
            }
        }
        DocumentInstruction::SaveDraft => save_command(controller),
        DocumentInstruction::Refresh(cause) => refresh_command(controller, cause),
        DocumentInstruction::DiscardDraft => discard_command(controller),
        DocumentInstruction::RebaseDraft => rebase_command(controller),
        DocumentInstruction::SaveAsCopy => copy_command(controller),
        DocumentInstruction::RebaseAfterImageImport => rebase_after_image_import(controller),
        DocumentInstruction::EditProperty {
            selection,
            name,
            value,
        } => property_command(controller, selection, name, value),
        DocumentInstruction::ChangeBinding { selection, entity } => {
            binding_command(controller, selection, entity)
        }
        DocumentInstruction::EditTableCell {
            page,
            row,
            column,
            value,
        } => cell_command(controller, page, row, column, value),
        DocumentInstruction::DecideProposal {
            inspector,
            rationale,
            decision,
        } => proposal_command(controller, inspector, rationale, decision),
    }
}
