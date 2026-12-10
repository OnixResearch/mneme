//! Mobile shell view construction and widget helpers.

use super::*;

impl State {
    pub(super) fn header(&self) -> iced::Element<'_, Message> {
        let title = match self.route {
            Route::Access => "Folder access",
            Route::List => "Notes",
            Route::Note => "Note",
            Route::Details => "Details",
            Route::Search => "Search",
            Route::Capture => "Quick capture",
            Route::Inbox => "Inbox",
            Route::Proposal => "Review proposal",
            Route::Ink => "Editable ink",
            Route::MediaCapture => "Media capture",
            Route::Media => "Media review",
            Route::Exchange => "Device exchange",
            Route::Sync => "P2P Sync",
        };
        let mut row = iced::widget::row![iced::widget::text(title).size(crate::design::TEXT_TITLE)]
            .spacing(crate::design::SPACE_SM)
            .align_y(iced::Alignment::Center);
        if !self.is_root_route() {
            row = row.push(
                iced::widget::button("Back")
                    .style(crate::design::secondary_button)
                    .on_press(Message::Back),
            );
        }
        row.into()
    }

    pub(super) fn status_view(&self) -> iced::Element<'_, Message> {
        match self.status.as_deref() {
            Some(status) => iced::widget::container(
                iced::widget::text(status)
                    .size(crate::design::TEXT_SM)
                    .style(crate::design::muted_text),
            )
            .padding(crate::design::SPACE_SM)
            .style(crate::design::card)
            .into(),
            None => iced::widget::Space::new().into(),
        }
    }

    pub(super) fn access_view(&self) -> iced::Element<'_, Message> {
        let path = self.root.display().to_string();
        let detail = if self.is_access_denied {
            "Mneme needs Android's special All files access permission to read and write this configured folder. Android will show a separate system screen; you can leave permission off and return without granting it."
        } else {
            "Mneme only opens the folder path below. It does not choose another folder, change Syncthing, or claim that files have synced. Create this folder in your sync app first."
        };
        iced::widget::column![
            iced::widget::text("Connect an existing folder vault")
                .size(crate::design::TEXT_LG),
            iced::widget::text(detail).size(crate::design::TEXT_BODY),
            iced::widget::text("Folder path").size(crate::design::TEXT_SM),
            iced::widget::text_input(DEFAULT_VAULT_PATH, &path)
                .on_input(Message::FolderPath)
                .style(crate::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::text_input("Scope: class:local", &self.scope_text)
                .on_input(Message::Scope)
                .style(crate::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::button("Open Android All files access settings")
                .style(crate::design::primary_button)
                .on_press(Message::RequestStorageAccess),
            iced::widget::button("Check access and open folder")
                .style(crate::design::secondary_button)
                .on_press(Message::RetryAccess),
            iced::widget::text("Mneme keeps this folder's workspace in its own app storage, so only the note files sync. The note files remain in the selected folder.")
                .size(crate::design::TEXT_SM)
                .style(crate::design::muted_text),
        ]
        .spacing(crate::design::SPACE_MD)
        .into()
    }

    pub(super) fn list_view(&self) -> iced::Element<'_, Message> {
        let actions = iced::widget::row![
            action_button("Search", Message::OpenSearch, false),
            action_button("Capture", Message::StartCapture, true),
            action_button("Ink", Message::NewInk, false),
            action_button("Inbox", Message::OpenInbox, false),
            action_button("Refresh", Message::Refresh, false),
        ]
        .spacing(crate::design::SPACE_XS);
        let mut rows = iced::widget::column![].spacing(crate::design::SPACE_SM);
        if let Some(listing) = &self.listing {
            for note in &listing.notes {
                rows = rows.push(note_button(&note.title, &note.path, note.document));
            }
            if listing.notes.is_empty() {
                rows = rows.push(iced::widget::text("No notes in this folder vault yet."));
            }
            if listing.truncated {
                rows = rows.push(iced::widget::text(format!(
                    "Listing bounded at {} notes.",
                    listing.notes.len()
                )));
            }
        }
        iced::widget::column![
            iced::widget::text(format!(
                "{} notes · {}",
                self.listing.as_ref().map_or(0, |list| list.total),
                self.root.display()
            ))
            .size(crate::design::TEXT_SM)
            .style(crate::design::muted_text),
            actions,
            iced::widget::row![
                action_button("Voice / Page", Message::OpenMediaCapture, true),
                action_button(
                    "Media exchange",
                    Message::Exchange(transport::Event::Open),
                    false
                ),
                action_button("Sync", Message::Sync(sync::Event::Open), false),
            ]
            .spacing(crate::design::SPACE_XS),
            iced::widget::scrollable(rows).height(iced::Length::Fill),
        ]
        .spacing(crate::design::SPACE_SM)
        .into()
    }

    pub(super) fn note_view(&self) -> iced::Element<'_, Message> {
        let Some(controller) = self.controller.as_ref() else {
            return iced::widget::text("No note is open.").into();
        };
        let document = controller.state();
        iced::widget::column![
            iced::widget::text(&document.title).size(crate::design::TEXT_XL),
            iced::widget::text(&document.path)
                .size(crate::design::TEXT_SM)
                .style(crate::design::muted_text),
            iced::widget::row![
                iced::widget::button("Details")
                    .style(crate::design::secondary_button)
                    .on_press(Message::ShowDetails),
                iced::widget::button(if self.is_source_shown {
                    "Rendered"
                } else {
                    "Source"
                })
                .style(crate::design::secondary_button)
                .on_press(Message::ToggleSource),
                iced::widget::button("Media")
                    .style(crate::design::secondary_button)
                    .on_press(Message::Media(media::Event::Open(None))),
            ]
            .spacing(crate::design::SPACE_SM),
            iced::widget::scrollable(if self.is_source_shown {
                iced::widget::text(controller.draft_source())
                    .size(crate::design::TEXT_BODY)
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                    .into()
            } else {
                self.rendered_view()
            })
            .height(iced::Length::Fill),
        ]
        .spacing(crate::design::SPACE_SM)
        .into()
    }

    /// The open note's blocks; images, embeds and views the phone cannot show
    /// are named instead.
    pub(super) fn rendered_view(&self) -> iced::Element<'_, Message> {
        let mut column = iced::widget::column![].spacing(crate::design::SPACE_SM);
        for block in &self.rendered {
            column = column.push(Self::rendered_block(block));
        }
        column.into()
    }

    /// One rendered block, naming the media the phone cannot show inline.
    pub(super) fn rendered_block(block: &crate::preview::Block) -> iced::Element<'_, Message> {
        match crate::preview::view::block(block) {
            Ok(element) => element,
            Err(crate::preview::view::ShellBlock::Image {
                caption, target, ..
            }) => named_image_block(NamedImage { caption, target }),
            Err(crate::preview::view::ShellBlock::Embed(target)) => embedded_note_button(target),
            Err(crate::preview::view::ShellBlock::View(_)) => {
                muted_phone_note("Table and board views show on the desktop.")
            }
            Err(crate::preview::view::ShellBlock::Query(_)) => {
                muted_phone_note("Datalog queries show on the desktop.")
            }
        }
    }

    pub(super) fn details_view(&self) -> iced::Element<'_, Message> {
        let Some(controller) = self.controller.as_ref() else {
            return iced::widget::text("No note details are available.").into();
        };
        let note = controller.state();
        iced::widget::column![
            detail_line("Title", &note.title),
            detail_line("Path", &note.path),
            detail_line_owned("Document", note.document.to_string()),
            detail_line_owned("Scope", note.scope.to_string()),
            detail_line_owned("Revision", note.revision.to_string()),
            detail_line("Status", &note.status),
            detail_line("Publication", &note.publication),
        ]
        .spacing(crate::design::SPACE_SM)
        .into()
    }

    pub(super) fn search_view(&self) -> iced::Element<'_, Message> {
        let mut rows = iced::widget::column![].spacing(crate::design::SPACE_SM);
        if let Some(search) = &self.search {
            for hit in &search.hits {
                let snippet = hit
                    .lines
                    .first()
                    .map_or(hit.kind.label(), |line| line.text.as_str());
                rows = rows.push(note_button(&hit.note.title, snippet, hit.note.document));
                for passage in &hit.passages {
                    rows = rows.push(
                        iced::widget::button(iced::widget::text(format!(
                            "Recognized passage: {}",
                            passage.excerpt
                        )))
                        .on_press(Message::OpenPassage {
                            document: hit.note.document,
                            passage: passage.clone(),
                        }),
                    );
                }
            }
            if search.hits.is_empty() {
                rows = rows.push(iced::widget::text("No matching notes."));
            }
        }
        iced::widget::column![
            iced::widget::text_input("Search titles, paths and note text", &self.query)
                .on_input(Message::SearchInput)
                .on_submit(Message::RunSearch)
                .style(crate::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::button("Search")
                .style(crate::design::primary_button)
                .on_press(Message::RunSearch),
            iced::widget::scrollable(rows).height(iced::Length::Fill),
        ]
        .spacing(crate::design::SPACE_SM)
        .into()
    }

    pub(super) fn capture_view(&self) -> iced::Element<'_, Message> {
        iced::widget::column![
            iced::widget::text_input("Note title", &self.capture_title)
                .on_input(Message::CaptureTitle)
                .style(crate::design::text_input_style)
                .width(iced::Length::Fill),
            iced::widget::text_editor(&self.capture_source)
                .on_action(Message::CaptureEdit)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                .height(iced::Length::Fill),
            iced::widget::button("Save note")
                .style(crate::design::primary_button)
                .on_press(Message::SaveCapture),
        ]
        .spacing(crate::design::SPACE_SM)
        .into()
    }

    pub(super) fn inbox_view(&self) -> iced::Element<'_, Message> {
        let content = iced::widget::column![
            iced::widget::button("Refresh Inbox")
                .style(crate::design::secondary_button)
                .on_press(Message::OpenInbox),
            self.inbox_proposals_view(),
            self.inbox_activity_view(),
            self.folder_conflicts_view(),
        ]
        .spacing(crate::design::SPACE_MD);
        iced::widget::scrollable(content)
            .height(iced::Length::Fill)
            .into()
    }

    pub(super) fn inbox_proposals_view(&self) -> iced::Element<'_, Message> {
        let mut items =
            iced::widget::column![iced::widget::text("Proposals").size(crate::design::TEXT_MD)];
        if let Some(inbox) = &self.inbox {
            for proposal in &inbox.proposals.items {
                items = items.push(
                    iced::widget::button(iced::widget::column![
                        iced::widget::text(&proposal.subject),
                        iced::widget::text(&proposal.predicate),
                        iced::widget::text(&proposal.value)
                            .size(crate::design::TEXT_SM)
                            .style(crate::design::muted_text),
                        iced::widget::text(&proposal.proposed_by)
                            .size(crate::design::TEXT_SM)
                            .style(crate::design::muted_text),
                    ])
                    .style(crate::design::secondary_button)
                    .width(iced::Length::Fill)
                    .on_press(Message::OpenProposal(proposal.claim)),
                );
            }
            if inbox.proposals.items.is_empty() {
                items = items.push(iced::widget::text("No pending proposals."));
            }
            items = items.push(
                iced::widget::text(format!(
                    "{} proposal(s) · total {}",
                    inbox.proposals.items.len(),
                    inbox.proposals.total
                ))
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            );
        }
        items.spacing(crate::design::SPACE_XS).into()
    }

    pub(super) fn inbox_activity_view(&self) -> iced::Element<'_, Message> {
        let mut items =
            iced::widget::column![iced::widget::text("Activity").size(crate::design::TEXT_MD)];
        if let Some(inbox) = &self.inbox {
            for event in &inbox.activity.items {
                items = items.push(
                    iced::widget::column![
                        iced::widget::text(event.act.verb()).size(crate::design::TEXT_XS),
                        iced::widget::text(&event.summary).size(crate::design::TEXT_SM),
                        iced::widget::text(&event.actor)
                            .size(crate::design::TEXT_XS)
                            .style(crate::design::muted_text),
                    ]
                    .spacing(crate::design::SPACE_XS),
                );
            }
            if inbox.activity.items.is_empty() {
                items = items.push(iced::widget::text("No other-actor activity."));
            }
        }
        items.spacing(crate::design::SPACE_XS).into()
    }

    pub(super) fn folder_conflicts_view(&self) -> iced::Element<'_, Message> {
        let mut items = iced::widget::column![
            iced::widget::text("Syncthing conflict copies").size(crate::design::TEXT_MD)
        ];
        if let Some(report) = &self.folder_report {
            for conflict in &report.conflicts {
                items = items.push(conflict_card(conflict));
            }
            if report.conflicts.is_empty() {
                items = items.push(iced::widget::text(
                    "No conflict copies found in the last folder scan.",
                ));
            }
        }
        items.spacing(crate::design::SPACE_SM).into()
    }

    pub(super) fn proposal_view(&self) -> iced::Element<'_, Message> {
        let Some(inspector) = self.proposal.as_ref() else {
            return iced::widget::text("No proposal is open.").into();
        };
        match inspector {
            crate::model::views::audit::ClaimInspector::Unavailable { target, reason, .. } => {
                proposal_unavailable(target, reason)
            }
            crate::model::views::audit::ClaimInspector::Available {
                metadata,
                explanation,
                evidence,
                ..
            } => proposal_available(explanation, evidence, metadata),
        }
    }
}

/// The reason an inspected claim cannot be shown.
pub(super) fn proposal_unavailable<'a>(
    target: &'a mneme_core::RecordId,
    reason: &'a str,
) -> iced::Element<'a, Message> {
    iced::widget::column![
        iced::widget::text(format!("Claim {target} is unavailable.")),
        iced::widget::text(reason).style(crate::design::muted_text),
    ]
    .spacing(crate::design::SPACE_SM)
    .into()
}

/// The proposal's claim, origin, base and decision controls.
pub(super) fn proposal_available<'a>(
    explanation: &'a mneme_memory::Explanation,
    evidence: &'a [crate::model::views::audit::ClaimEvidence],
    metadata: &'a crate::model::views::ViewMetadata,
) -> iced::Element<'a, Message> {
    let claim = &explanation.assertion;
    let mut content = iced::widget::column![
        proposal_claim_heading(claim),
        iced::widget::text(format!("Value: {}", mneme_core::text::render(&claim.value))),
        proposal_origin_line(claim, evidence),
        proposal_metadata_line(metadata),
    ]
    .spacing(crate::design::SPACE_SM);
    if claim.lifecycle == mneme_core::Lifecycle::Proposed {
        content = content.push(proposal_decision_row());
    }
    content.into()
}

/// The claim's subject and predicate.
pub(super) fn proposal_claim_heading(
    claim: &mneme_memory::AssertionView,
) -> iced::Element<'_, Message> {
    iced::widget::text(format!("{} · {}", claim.subject, claim.predicate))
        .size(crate::design::TEXT_LG)
        .into()
}

/// Who proposed the claim, its lifecycle and evidence count.
pub(super) fn proposal_origin_line<'a>(
    claim: &'a mneme_memory::AssertionView,
    evidence: &'a [crate::model::views::audit::ClaimEvidence],
) -> iced::Element<'a, Message> {
    iced::widget::text(format!(
        "Proposed by {} · {} · evidence {}",
        claim.asserted_by,
        claim.lifecycle.symbol(),
        evidence.len()
    ))
    .into()
}

/// The proposal's base revision and generation.
pub(super) fn proposal_metadata_line(
    metadata: &crate::model::views::ViewMetadata,
) -> iced::Element<'_, Message> {
    iced::widget::text(format!(
        "Base revision {} · generation {}",
        metadata.revision, metadata.generation
    ))
    .size(crate::design::TEXT_SM)
    .style(crate::design::muted_text)
    .into()
}

/// The accept and reject controls for the proposal.
pub(super) fn proposal_decision_row() -> iced::widget::Row<'static, Message> {
    iced::widget::row![
        iced::widget::button("Accept")
            .style(crate::design::primary_button)
            .on_press(Message::DecideProposal {
                should_accept: true
            }),
        iced::widget::button("Reject")
            .style(crate::design::secondary_button)
            .on_press(Message::DecideProposal {
                should_accept: false
            }),
    ]
    .spacing(crate::design::SPACE_SM)
}

/// A one-line muted note for content the phone view does not render.
pub(super) fn muted_phone_note(text: &'static str) -> iced::Element<'static, Message> {
    iced::widget::text(text)
        .size(crate::design::TEXT_SM)
        .style(crate::design::muted_text)
        .into()
}

/// The caption and target of one image block.
#[derive(Clone, Copy)]
pub(super) struct NamedImage<'a> {
    caption: &'a str,
    target: &'a str,
}

/// An image block the phone opens by name rather than loading inline.
pub(super) fn named_image_block(image: NamedImage<'_>) -> iced::Element<'static, Message> {
    if let Some(element) = ink_image_button(image) {
        return element;
    }
    if let Some(element) = referenced_media_button(image) {
        return element;
    }
    muted_media_label(image)
}

/// A button that follows an embedded note's link.
pub(super) fn embedded_note_button(target: &str) -> iced::Element<'static, Message> {
    iced::widget::button(iced::widget::text(format!("↳ {target}")))
        .style(crate::design::secondary_button)
        .on_press(Message::OpenLink(target.to_owned()))
        .into()
}

/// A button that opens the ink capture an image target embeds.
pub(super) fn ink_image_button(image: NamedImage<'_>) -> Option<iced::Element<'static, Message>> {
    let capture = crate::model::media::ink::parse_target(image.target).ok()?;
    Some(
        iced::widget::button(iced::widget::text(format!("Ink: {}", image.caption)))
            .on_press(Message::OpenInk {
                capture,
                location: None,
            })
            .into(),
    )
}

/// A button that opens the retained original an image target names.
pub(super) fn referenced_media_button(
    image: NamedImage<'_>,
) -> Option<iced::Element<'static, Message>> {
    let reference = mneme_notes::linking::media::parse_target(image.target)?;
    let pin = mneme_core::SourcePin::new(reference.source, reference.revision);
    Some(
        iced::widget::button(iced::widget::text(format!(
            "Open original and recognized text: {}",
            image.caption
        )))
        .on_press(Message::Media(media::Event::Open(Some(pin))))
        .into(),
    )
}

/// The kind and caption of an image the phone can only name.
pub(super) fn muted_media_label(image: NamedImage<'_>) -> iced::Element<'static, Message> {
    let kind = if mneme_notes::linking::media::is_audio_target(image.target) {
        "Audio"
    } else {
        "Image"
    };
    iced::widget::text(format!("{kind}: {}", image.caption))
        .size(crate::design::TEXT_SM)
        .style(crate::design::muted_text)
        .into()
}

pub(super) fn parse_scope(input: &str) -> Result<mneme_core::ScopeId, String> {
    let (class, local) = input
        .split_once(':')
        .ok_or_else(|| "scope must be class:local".to_owned())?;
    let class =
        mneme_core::ScopeClass::parse(class).ok_or_else(|| "unknown scope class".to_owned())?;
    mneme_core::ScopeId::new(class, local).map_err(str::to_owned)
}

pub(super) fn action_button(
    label: &'static str,
    message: Message,
    is_primary: bool,
) -> iced::Element<'static, Message> {
    let style = if is_primary {
        crate::design::primary_button
    } else {
        crate::design::secondary_button
    };
    iced::widget::button(iced::widget::text(label).size(crate::design::TEXT_SM))
        .style(style)
        .on_press(message)
        .into()
}

pub(super) fn note_button<'a>(
    title: &'a str,
    subtitle: &'a str,
    document: mneme_core::RecordId,
) -> iced::Element<'a, Message> {
    iced::widget::button(
        iced::widget::column![
            iced::widget::text(title).size(crate::design::TEXT_MD),
            iced::widget::text(subtitle)
                .size(crate::design::TEXT_SM)
                .style(crate::design::muted_text),
        ]
        .spacing(crate::design::SPACE_XS),
    )
    .style(crate::design::secondary_button)
    .width(iced::Length::Fill)
    .on_press(Message::OpenNote(document))
    .into()
}

pub(super) fn detail_line<'a>(label: &'a str, value: &'a str) -> iced::Element<'a, Message> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(label)
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            iced::widget::text(value).size(crate::design::TEXT_BODY),
        ]
        .spacing(crate::design::SPACE_XS),
    )
    .padding(crate::design::SPACE_SM)
    .width(iced::Length::Fill)
    .style(crate::design::card)
    .into()
}

pub(super) fn detail_line_owned(
    label: &'static str,
    value: String,
) -> iced::Element<'static, Message> {
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(label)
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            iced::widget::text(value).size(crate::design::TEXT_BODY),
        ]
        .spacing(crate::design::SPACE_XS),
    )
    .padding(crate::design::SPACE_SM)
    .width(iced::Length::Fill)
    .style(crate::design::card)
    .into()
}

pub(super) fn conflict_card(
    conflict: &crate::notes::folder::Conflicted,
) -> iced::Element<'static, Message> {
    let copy_path = conflict.conflict.copy.clone();
    let comparison = match (&conflict.three_way, &conflict.comparison) {
        (Some(three_way), Ok(lines)) => format!(
            "3-way merge: {} overlapping hunk(s) · {} changed line(s)",
            three_way.hunks.len(),
            lines.len()
        ),
        (Some(three_way), Err(_)) => {
            format!("3-way merge: {} overlapping hunk(s)", three_way.hunks.len())
        }
        (None, Ok(lines)) => format!("{} changed line(s) compared", lines.len()),
        (None, Err(reason)) => reason.clone(),
    };
    let mut buttons = iced::widget::row![
        conflict_action(
            "Keep current",
            conflict.review(),
            crate::notes::folder::Resolution::KeepCurrent
        ),
        conflict_action(
            "Use other",
            conflict.review(),
            crate::notes::folder::Resolution::UseOther
        ),
        conflict_action(
            "Keep both",
            conflict.review(),
            crate::notes::folder::Resolution::KeepBoth
        ),
    ]
    .spacing(crate::design::SPACE_XS);
    if conflict.three_way.is_some()
        && let Some(review) = conflict.review()
    {
        buttons = buttons.push(
            iced::widget::button(
                iced::widget::text("Merge hunks (keep both)").size(crate::design::TEXT_XS),
            )
            .style(crate::design::secondary_button)
            .on_press(Message::SettleConflictMergedKeepBoth {
                review: Box::new(review.clone()),
            }),
        );
    }
    iced::widget::container(
        iced::widget::column![
            iced::widget::text(format!(
                "{} · copy of {}",
                copy_path, conflict.conflict.original
            ))
            .size(crate::design::TEXT_SM),
            iced::widget::text(comparison)
                .size(crate::design::TEXT_XS)
                .style(crate::design::muted_text),
            buttons.wrap(),
        ]
        .spacing(crate::design::SPACE_XS),
    )
    .padding(crate::design::SPACE_SM)
    .style(crate::design::card)
    .into()
}

pub(super) fn conflict_action(
    label: &'static str,
    review: Option<&crate::notes::folder::ConflictReview>,
    resolution: crate::notes::folder::Resolution,
) -> iced::Element<'static, Message> {
    iced::widget::button(iced::widget::text(label).size(crate::design::TEXT_XS))
        .style(crate::design::secondary_button)
        .on_press_maybe(review.map(|review| Message::SettleConflict {
            review: Box::new(review.clone()),
            resolution,
        }))
        .into()
}

/// The note a link target names, or the note holding the block it names.
pub(super) fn linked_document(
    index: &mneme_notes::vault::NoteIndex,
    current: mneme_core::RecordId,
    target: &str,
) -> Result<mneme_core::RecordId, String> {
    if let Some(reference) = mneme_notes::linking::blocks::parse_target(target) {
        return match index.find_block(current, &reference) {
            mneme_notes::linking::blocks::Found::Block { document, .. } => Ok(document),
            found @ (mneme_notes::linking::blocks::Found::Note(_)
            | mneme_notes::linking::blocks::Found::Missing
            | mneme_notes::linking::blocks::Found::Ambiguous) => {
                Err(found.problem(&reference).unwrap_or_default())
            }
        };
    }
    let note = target.split('#').next().unwrap_or_default().trim();
    if note.is_empty() {
        return Ok(current);
    }
    match index.resolve(note) {
        mneme_notes::linking::Resolution::Resolved(document) => Ok(document),
        mneme_notes::linking::Resolution::Unresolved => {
            Err(format!("No note is named \"{note}\"."))
        }
        mneme_notes::linking::Resolution::Ambiguous => {
            Err(format!("More than one note is named \"{note}\"."))
        }
    }
}
