impl crate::shell::mobile::State {
    pub(in crate::shell::mobile) fn reload_captures(
        &mut self,
        is_restart: bool,
    ) -> Result<(), String> {
        if is_restart {
            self.clear_media();
        }
        let workspace = self.workspace_path()?;
        let mut captures = self
            .capture_store
            .all()?
            .into_iter()
            .filter(|c| c.workspace == workspace && c.scope == self.scope_text)
            .collect::<Vec<_>>();
        self.capture_store.refresh(&mut captures)?;
        if is_restart {
            for capture in &mut captures {
                if matches!(
                    capture.phase,
                    crate::shell::mobile::capture::Phase::Waiting
                        | crate::shell::mobile::capture::Phase::Recording
                        | crate::shell::mobile::capture::Phase::Uncertain
                ) && capture.kind == crate::shell::mobile::capture::Kind::Record
                {
                    capture.phase = crate::shell::mobile::capture::Phase::Interrupted;
                    capture.detail = "Recording interrupted by activity/process loss; recover complete frames or discard".to_owned();
                    self.capture_store.write(capture)?;
                }
                if capture.phase == crate::shell::mobile::capture::Phase::Saved {
                    self.capture_store.release_saved(capture)?;
                }
            }
        }
        self.captures = captures;
        Ok(())
    }

    pub(in crate::shell::mobile) fn begin_media_capture(
        &mut self,
        kind: crate::shell::mobile::capture::Kind,
    ) -> Result<(), String> {
        if self.capture_save.is_some() {
            return Err("wait for the captured original to finish saving".to_owned());
        }
        if self.captures.iter().any(|c| {
            matches!(
                c.phase,
                crate::shell::mobile::capture::Phase::Waiting
                    | crate::shell::mobile::capture::Phase::Recording
                    | crate::shell::mobile::capture::Phase::Uncertain
            )
        }) {
            return Err("another capture is active; stop or cancel it first".to_owned());
        }
        self.vault.as_ref().ok_or("open a vault before capturing")?;
        let capture = self.capture_store.begin(
            &self.root,
            &self.workspace_path()?,
            &self.scope_text,
            &self.capture_title,
            kind,
        )?;
        let request = self.capture_store.request(&capture)?;
        self.captures.push(capture);
        self.native_effects.push(request);
        self.status = Some(
            "Capture staged privately. A permission request or picker is not a saved original."
                .to_owned(),
        );
        Ok(())
    }

    pub(in crate::shell::mobile) fn save_media_capture(&mut self, id: &str) -> Result<(), String> {
        if self.capture_save.is_some() {
            return Err("another capture is being saved".to_owned());
        }
        let mut capture = self
            .captures
            .iter()
            .find(|c| c.id == id)
            .ok_or("capture no longer exists")?
            .clone();
        if !capture.recoverable() {
            return Err("capture has no finalized/recoverable original; denial and cancellation cannot be retried as successful captures".to_owned());
        }
        let vault = crate::notes::Vault::open(
            self.workspace_path()?,
            crate::shell::mobile::MOBILE_ACTOR,
            crate::shell::mobile::parse_scope(&self.scope_text)?,
        );
        let store = self.capture_store.clone();
        let worker = std::thread::Builder::new()
            .name("mneme-phone-admission".to_owned())
            .spawn(move || {
                let mut result = store.admit(&mut capture, &vault);
                if let Err(error) = &result
                    && capture.phase != crate::shell::mobile::capture::Phase::Saved
                {
                    let refusal = error.clone();
                    capture.detail = refusal.clone();
                    if let Err(journal) = store.write(&capture) {
                        result = Err(format!(
                            "{refusal}; the capture journal could not record it: {journal}"
                        ));
                    }
                }
                (capture, result)
            })
            .map_err(|e| e.to_string())?;
        self.capture_save = Some(worker);
        self.status =
            Some("Admitting original bytes through the core; not yet reported saved".to_owned());
        Ok(())
    }

    pub(in crate::shell::mobile) fn capture_tick(&mut self) {
        let completed = self
            .capture_save
            .take_if(|worker| worker.is_finished())
            .map(|worker| worker.join().map_err(|_| "Capture completion is uncertain; restart/recover its owned journal, do not capture again".to_owned()));
        if let Some(result) = completed {
            match result {
                Ok((capture, outcome)) => self.capture_completed(capture, outcome),
                Err(error) => self.status = Some(error),
            }
        }
        if let Err(error) = self.capture_store.refresh(&mut self.captures) {
            self.status = Some(error);
        }
    }

    /// Adopt a finished admission, unless the reader moved to another vault
    /// or scope meanwhile.
    fn capture_completed(
        &mut self,
        capture: crate::shell::mobile::capture::JournalEntry,
        outcome: Result<mneme_core::RecordId, String>,
    ) {
        let is_same_vault = capture.workspace == self.workspace_path().unwrap_or_default()
            && capture.scope == self.scope_text;
        if !is_same_vault {
            return;
        }
        if let Some(existing) = self.captures.iter_mut().find(|c| c.id == capture.id) {
            *existing = capture;
        }
        match outcome {
            Ok(document) => {
                self.reload_listing();
                self.open_note(document);
                self.status = Some("Original saved. Recognition pending; local/peer processing can be configured later.".to_owned());
            }
            Err(error) => self.status = Some(format!("Capture remains in recovery: {error}")),
        }
    }

    pub(in crate::shell::mobile) fn capture_media_view(
        &self,
    ) -> iced::Element<'_, crate::shell::mobile::Message> {
        let mut column = iced::widget::column![
            iced::widget::text_input("Capture title (optional)", &self.capture_title).on_input(crate::shell::mobile::Message::CaptureTitle),
            iced::widget::text("Only foreground audio is recorded. Leaving the activity finalizes what was heard; picker/camera denial or cancellation does not save a capture."),
            iced::widget::button("Record voice memo").on_press(crate::shell::mobile::Message::BeginMediaCapture(crate::shell::mobile::capture::Kind::Record)),
            iced::widget::button("Pick image, PDF or audio").on_press(crate::shell::mobile::Message::BeginMediaCapture(crate::shell::mobile::capture::Kind::Pick)),
            iced::widget::button("Capture page with system camera").on_press(crate::shell::mobile::Message::BeginMediaCapture(crate::shell::mobile::capture::Kind::Camera)),
        ].spacing(crate::design::SPACE_SM);
        for item in self.captures.iter().rev() {
            if item.phase == crate::shell::mobile::capture::Phase::Discarded {
                continue;
            }
            column = column.push(iced::widget::text(format!(
                "{} · {:?}\n{}",
                item.title, item.phase, item.detail
            )));
            if matches!(
                item.phase,
                crate::shell::mobile::capture::Phase::Waiting
                    | crate::shell::mobile::capture::Phase::Recording
                    | crate::shell::mobile::capture::Phase::Uncertain
            ) {
                column = column.push(
                    iced::widget::button("Stop / cancel platform capture").on_press(
                        crate::shell::mobile::Message::StopMediaCapture(item.id.clone()),
                    ),
                );
            } else if item.phase == crate::shell::mobile::capture::Phase::Saved {
                if let Some(document) = item
                    .document
                    .as_deref()
                    .and_then(|id| mneme_core::RecordId::from_hex(id).ok())
                {
                    column = column.push(
                        iced::widget::button("Open saved capture note")
                            .on_press(crate::shell::mobile::Message::OpenNote(document)),
                    );
                }
            } else {
                if item.recoverable() {
                    column = column.push(
                        iced::widget::button("Save / recover original (recognition can wait)")
                            .on_press_maybe(self.capture_save.is_none().then(|| {
                                crate::shell::mobile::Message::SaveMediaCapture(item.id.clone())
                            })),
                    );
                }
                column = column.push(
                    iced::widget::button(if self.discard_capture.as_deref() == Some(&item.id) {
                        "Confirm discard staged bytes"
                    } else {
                        "Discard staged bytes…"
                    })
                    .on_press(
                        crate::shell::mobile::Message::DiscardMediaCapture(item.id.clone()),
                    ),
                );
            }
        }
        iced::widget::scrollable(column)
            .height(iced::Length::Fill)
            .into()
    }

    pub(in crate::shell::mobile) fn private_configuration(&self) -> std::path::PathBuf {
        self.workspaces.join("configuration")
    }

    pub(in crate::shell::mobile) fn native_effect(&mut self) -> crate::shell::mobile::Effect {
        if self.native_effects.is_empty() {
            crate::shell::mobile::Effect::None
        } else {
            crate::shell::mobile::Effect::NativeMedia(std::mem::take(&mut self.native_effects))
        }
    }

    pub(in crate::shell::mobile) fn resume_media(&mut self) {
        if self.vault.is_none() {
            self.open_selected_folder();
        } else {
            self.refresh_folder();
            if self.controller.is_some()
                && let Err(error) = self.reload_media()
            {
                self.clear_media();
                self.status = Some(error);
            }
        }
        if let Err(error) = self.reload_captures(false) {
            self.status = Some(error);
        }
    }

    pub(in crate::shell::mobile) fn suspend_media(&mut self) {
        self.clear_media();
        // Java owns the lifecycle stop. Do not offer recovery until its
        // terminal receipt says the writer has closed, or a fresh process
        // explicitly recovers a journal left by the dead process.
        for capture in &mut self.captures {
            if capture.kind == crate::shell::mobile::capture::Kind::Record
                && matches!(
                    capture.phase,
                    crate::shell::mobile::capture::Phase::Waiting
                        | crate::shell::mobile::capture::Phase::Recording
                )
            {
                capture.detail = "Foreground ended; waiting for finalized input, or recover complete frames after restart".to_owned();
                if let Err(error) = self.capture_store.write(capture) {
                    self.status = Some(error);
                }
            }
        }
        if self.route == crate::shell::mobile::Route::Media {
            self.media.image = None;
        }
    }
}
