//! Phone-size presentation of the same selected recognition, correction and
//! search locations as desktop. Platform effects carry immutable source pins.

#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub enum Event {
    Open(Option<mneme_core::SourcePin>),
    Located(mneme_notes::search::PassageMatch),
    Focus {
        capture: mneme_core::SourcePin,
        text: mneme_core::SourcePin,
        segment: usize,
    },
    Page(u32),
    Play(mneme_core::SourcePin),
    Seek {
        capture: mneme_core::SourcePin,
        seconds: f64,
    },
    Stop,
    Edit,
    Input(String),
    Save,
    ShowMachine(Option<mneme_core::SourcePin>),
    Choose {
        capture: mneme_core::SourcePin,
        text: mneme_core::SourcePin,
        selected: Vec<mneme_core::SourcePin>,
    },
    Recognize(mneme_core::SourcePin),
    InspectJob(mneme_core::SourcePin),
    CancelRecognition,
    Refresh,
}

#[derive(Clone, Debug)]
pub struct Focus {
    pub capture: mneme_core::SourcePin,
    pub text: Option<mneme_core::SourcePin>,
    pub segment: Option<usize>,
    pub location: Option<mneme_core::MediaLocation>,
}

impl Focus {
    fn still_selected(&self, review: &crate::model::media::Review) -> bool {
        let Some(medium) = review.medium(self.capture) else {
            return false;
        };
        if medium.original != crate::model::media::Original::Retained {
            return false;
        }
        let Some(pin) = self.text else {
            return self.location.is_none();
        };
        medium
            .selected
            .iter()
            .find(|text| text.pin == pin)
            .is_some_and(|text| {
                self.segment.is_none_or(|index| {
                    text.segments
                        .get(index)
                        .is_some_and(|segment| segment.location == self.location)
                })
            })
    }
}

enum JobEvent {
    Prepared(std::sync::Arc<mneme_consolidation::recognition::Job>),
    Finished(Result<Option<mneme_consolidation::recognition::Report>, String>),
}

#[derive(Default)]
pub(super) struct Pane {
    pub review: Option<crate::model::media::Review>,
    pub focus: Option<Focus>,
    pub image: Option<(iced::widget::image::Handle, f32)>,
    pub page: u32,
    pub seek: f64,
    pub edit: Option<crate::model::media::SegmentEdit>,
    pub machine: Option<mneme_core::SourcePin>,
    pub view_id: String,
    pub image_label: String,
    pub playback_id: Option<String>,
    job: Option<(
        mneme_recall::inference::InvocationControl,
        std::sync::mpsc::Receiver<JobEvent>,
    )>,
    job_definition: Option<std::sync::Arc<mneme_consolidation::recognition::Job>>,
    job_progress: Option<
        std::sync::mpsc::Receiver<Result<Option<mneme_consolidation::recognition::Report>, String>>,
    >,
    job_worker: Option<std::thread::JoinHandle<Result<(), String>>>,
    progress_worker: Option<std::thread::JoinHandle<Result<(), String>>>,
    job_capture: Option<mneme_core::SourcePin>,
    is_job_running: bool,
    progress_ticks: u8,
    pub job_status: String,
}

impl super::State {
    pub(super) fn media_event(&mut self, event: Event) {
        let result = self.media_action(event);
        if let Err(error) = result {
            self.status = Some(error);
        }
    }

    fn media_action(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::Open(capture) => self.open_capture(capture)?,
            Event::Refresh => self.refresh_media()?,
            Event::Located(passage) => self.locate_passage(passage)?,
            Event::Focus {
                capture,
                text,
                segment,
            } => self.focus_passage(capture, text, segment)?,
            Event::Page(page) => self.show_page(page)?,
            Event::Play(capture) => self.play_original(capture)?,
            Event::Seek { capture, seconds } => self.seek_audio(capture, seconds)?,
            Event::Stop => self.stop_media_playback(),
            Event::Edit => self.begin_correction()?,
            Event::Input(text) => self.type_correction(text),
            Event::Save => self.save_correction()?,
            Event::ShowMachine(pin) => self.media.machine = pin,
            Event::Choose {
                capture,
                text,
                selected,
            } => self.choose_text(capture, text, &selected)?,
            Event::Recognize(capture) => self.recognize_media(capture, true)?,
            Event::InspectJob(capture) => self.recognize_media(capture, false)?,
            Event::CancelRecognition => self.cancel_recognition(),
        }
        Ok(())
    }
    /// Opening a note's media adopts the requested original (defaulting to the
    /// note's first) and prepares its retained bytes.
    fn open_capture(&mut self, capture: Option<mneme_core::SourcePin>) -> Result<(), String> {
        self.reload_media()?;
        let capture = capture.or_else(|| {
            self.media
                .review
                .as_ref()?
                .media
                .first()
                .map(|medium| medium.pin)
        });
        if let Some(capture) = capture {
            if self
                .media
                .review
                .as_ref()
                .and_then(|r| r.medium(capture))
                .is_none()
            {
                return Err("this note no longer references that exact capture".to_owned());
            }
            self.stop_media_playback();
            self.media.page = 0;
            self.media.seek = 0.0;
            self.media.focus = Some(Focus {
                capture,
                text: None,
                segment: None,
                location: None,
            });
        }
        self.push_route(super::Route::Media);
        self.prepare_original()
    }

    fn refresh_media(&mut self) -> Result<(), String> {
        self.reload_media()?;
        self.prepare_original()
    }

    /// A search hit selects its exact text revision and, when the hit aligns to
    /// exactly one segment, that segment.
    fn locate_passage(&mut self, passage: mneme_notes::search::PassageMatch) -> Result<(), String> {
        self.reload_media()?;
        let text = self.media.review.as_ref().and_then(|r| r.medium(passage.media))
            .and_then(|m| m.selected.iter().find(|t| t.pin == passage.text)).ok_or("Search result is from an earlier text revision; search again. No location was redirected.")?;
        let location = passage
            .location
            .as_ref()
            .and_then(mneme_notes::ports::Location::media);
        let matches = text
            .segments
            .iter()
            .enumerate()
            .filter(|(_, s)| location.is_some() && s.location == location)
            .map(|(i, _)| i)
            .collect::<Vec<_>>();
        let segment = if matches.len() == 1 {
            matches.first().copied()
        } else {
            None
        };
        self.stop_media_playback();
        self.media.focus = Some(Focus {
            capture: passage.media,
            text: Some(passage.text),
            segment,
            location,
        });
        self.media.seek = self.focus_interval().map_or(0.0, |i| i.start_seconds);
        self.push_route(super::Route::Media);
        self.prepare_original()
    }

    /// Focusing one recognized passage moves playback to its own interval.
    fn focus_passage(
        &mut self,
        capture: mneme_core::SourcePin,
        text: mneme_core::SourcePin,
        segment: usize,
    ) -> Result<(), String> {
        self.reload_media()?;
        let selected = self
            .media
            .review
            .as_ref()
            .and_then(|r| r.medium(capture))
            .and_then(|m| m.selected.iter().find(|t| t.pin == text))
            .ok_or("passage changed; refresh and choose it again")?;
        let location = selected
            .segments
            .get(segment)
            .ok_or("passage no longer exists")?
            .location
            .clone();
        self.stop_media_playback();
        self.media.focus = Some(Focus {
            capture,
            text: Some(text),
            segment: Some(segment),
            location,
        });
        self.media.seek = self
            .focus_interval()
            .map_or(0.0, |interval| interval.start_seconds);
        self.prepare_original()
    }

    fn show_page(&mut self, page: u32) -> Result<(), String> {
        let medium = self.focused_medium().ok_or("choose an original first")?;
        let count = match medium.extent {
            Some(mneme_core::MediaExtent::Pages { page_count }) => page_count,
            _ => 1,
        };
        if page >= count {
            return Err("page outside this original".to_owned());
        }
        self.media.page = page;
        if let Some(focus) = &mut self.media.focus {
            focus.location = None;
            focus.text = None;
            focus.segment = None;
        }
        self.prepare_original()
    }

    /// Seeking is only meaningful on a retained audio original.
    fn seek_audio(&mut self, capture: mneme_core::SourcePin, seconds: f64) -> Result<(), String> {
        if !seconds.is_finite() || seconds < 0.0 {
            return Ok(());
        }
        self.reload_media()?;
        let medium = self
            .media
            .review
            .as_ref()
            .and_then(|review| review.medium(capture))
            .ok_or("seek target is not in this note")?;
        if !matches!(medium.extent, Some(mneme_core::MediaExtent::Audio { .. })) {
            return Err("seek target is not audio".to_owned());
        }
        self.stop_media_playback();
        self.media.seek = seconds;
        self.media.focus = Some(Focus {
            capture,
            text: None,
            segment: None,
            location: None,
        });
        Ok(())
    }

    /// A correction edits one aligned segment of the focused passage, seeded with
    /// the text the reader is looking at.
    fn begin_correction(&mut self) -> Result<(), String> {
        let focus = self
            .media
            .focus
            .as_ref()
            .ok_or("choose a recognized passage first")?;
        let text = focus
            .text
            .ok_or("this original has no selected text passage")?;
        let segment = focus
            .segment
            .ok_or("this search match has no single aligned passage")?;
        let shown = self
            .media
            .review
            .as_ref()
            .and_then(|r| r.medium(focus.capture))
            .and_then(|m| m.selected.iter().find(|t| t.pin == text))
            .and_then(|t| t.segments.get(segment))
            .ok_or("passage changed; choose it again")?;
        self.media.edit = Some(crate::model::media::SegmentEdit {
            capture: focus.capture,
            text,
            segment,
            span: shown.span,
            replacement: shown.text.clone(),
        });
        Ok(())
    }

    fn type_correction(&mut self, text: String) {
        if let Some(edit) = &mut self.media.edit {
            edit.replacement = text;
        }
    }

    /// A failed save keeps the typed text and the open correction; a saved one
    /// refreshes both the review and the listing.
    fn save_correction(&mut self) -> Result<(), String> {
        let edit = self.media.edit.as_ref().ok_or("no correction is open")?;
        let outcome = self
            .vault
            .as_ref()
            .ok_or("no vault")?
            .correct_recognized_segment(edit)
            .map_err(|e| e.to_string());
        match outcome {
            Ok(status) => {
                self.status = Some(status);
                self.media.edit = None;
                self.reload_media()?;
                self.reload_listing();
                Ok(())
            }
            Err(error) => {
                self.reload_media()?;
                Err(format!("Correction not saved; typed text kept: {error}"))
            }
        }
    }

    fn choose_text(
        &mut self,
        capture: mneme_core::SourcePin,
        text: mneme_core::SourcePin,
        selected: &[mneme_core::SourcePin],
    ) -> Result<(), String> {
        self.vault
            .as_ref()
            .ok_or("no vault")?
            .choose_recognized_text(capture, text, selected)
            .map_err(|e| e.to_string())?;
        self.reload_media()?;
        self.reload_listing();
        Ok(())
    }

    fn cancel_recognition(&mut self) {
        if let Some((control, _)) = &self.media.job {
            control.cancel();
        }
    }

    pub(super) fn reload_media(&mut self) -> Result<(), String> {
        let document = self
            .controller
            .as_ref()
            .ok_or("open a note first")?
            .state()
            .document;
        let review = self
            .vault
            .as_ref()
            .ok_or("no vault")?
            .media_review(document)
            .map_err(|e| e.to_string())?;
        if self
            .media
            .review
            .as_ref()
            .is_some_and(|r| r.document != document)
        {
            self.clear_media();
        }
        if let Some(focus) = &self.media.focus
            && !focus.still_selected(&review)
        {
            self.stop_media_playback();
            self.media.image = None;
            self.media.view_id.clear();
            self.release_media_views();
            if let Some(focus) = &mut self.media.focus {
                focus.text = None;
                focus.segment = None;
                focus.location = None;
            }
            self.status = Some("The focused passage changed or became unavailable. Choose a current passage; no old location was redirected. A typed correction remains bound to its old revision.".to_owned());
        }
        self.media.review = Some(review);
        Ok(())
    }

    pub(super) fn clear_media(&mut self) {
        self.stop_media_playback();
        if let Some((control, _)) = &self.media.job {
            control.cancel();
        }
        self.media = Pane::default();
        self.release_media_views();
    }

    fn release_media_views(&mut self) {
        let views = self.capture_store.root().join("views");
        match std::fs::remove_dir_all(&views) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                self.status = Some(format!(
                    "Private original-view cache cleanup failed: {error}"
                ))
            }
        }
    }

    pub(super) fn stop_media_playback(&mut self) {
        self.media.playback_id = None;
        self.native_effects
            .push(serde_json::json!({"op":"stop-playback"}).to_string());
    }

    fn focused_medium(&self) -> Option<&crate::model::media::Medium> {
        let capture = self.media.focus.as_ref()?.capture;
        self.media.review.as_ref()?.medium(capture)
    }
    fn focus_interval(&self) -> Option<crate::model::audio::Interval> {
        let focus = self.media.focus.as_ref()?;
        crate::model::audio::Interval::of_location(focus.capture, focus.location.as_ref()?)
    }

    fn view_directory(&self, id: &str) -> Result<std::path::PathBuf, String> {
        let directory = self.capture_store.root().join("views").join(id);
        super::capture::private_directory(&directory)?;
        Ok(directory)
    }

    fn prepare_original(&mut self) -> Result<(), String> {
        self.media.image = None;
        self.media.view_id.clear();
        if self.media.playback_id.is_none() {
            self.release_media_views();
        }
        let Some(medium) = self.focused_medium() else {
            return Ok(());
        };
        if medium.original != crate::model::media::Original::Retained {
            return Ok(());
        }
        if matches!(medium.extent, Some(mneme_core::MediaExtent::Audio { .. })) {
            return Ok(());
        }
        let capture = medium.pin;
        let is_pdf = medium.media_type.as_deref() == Some("application/pdf");
        let vault = self.vault.as_ref().ok_or("no vault")?;
        let bytes = if is_pdf {
            vault.page_original(capture)
        } else {
            vault.medium_bytes(capture)
        }
        .map_err(|e| e.to_string())?;
        if let Some(mneme_core::MediaLocation::PageRegion { page, .. }) =
            self.media.focus.as_ref().and_then(|f| f.location.as_ref())
        {
            self.media.page = *page;
        }
        self.media.view_id = mneme_store::payload::random_hex(16).map_err(|e| e.to_string())?;
        if is_pdf {
            let directory = self.view_directory(&self.media.view_id)?;
            let original = directory.join("original");
            super::capture::write_private(&original, &bytes)?;
            self.native_effects.push(serde_json::json!({"op":"page","id":self.media.view_id,"path":original,"output":directory.join("preview.png"),"page":self.media.page}).to_string());
            self.media.image_label = "Rendering noncanonical PDF page preview".to_owned();
        } else {
            self.install_page_image(&bytes)?;
            self.media.image_label =
                "Retained image; region outline is a display overlay".to_owned();
        }
        Ok(())
    }

    fn install_page_image(&mut self, bytes: &[u8]) -> Result<(), String> {
        let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let (width, height) = reader.into_dimensions().map_err(|e| e.to_string())?;
        if width == 0
            || height == 0
            || width > 8192
            || height > 8192
            || u64::from(width) * u64::from(height) > 16_777_216
        {
            return Err(
                "original preview exceeds the 8192 dimension / 16,777,216 pixel bound".to_owned(),
            );
        }
        let mut rgba = image::load_from_memory(bytes)
            .map_err(|e| e.to_string())?
            .to_rgba8();
        if let Some(mneme_core::MediaLocation::PageRegion {
            frame,
            x,
            y,
            width: rw,
            height: rh,
            ..
        }) = self.media.focus.as_ref().and_then(|f| f.location.as_ref())
        {
            let (fw, fh) = match frame {
                mneme_core::CoordinateFrame::Normalized => (1.0, 1.0),
                mneme_core::CoordinateFrame::Pixels { width, height } => {
                    (f64::from(*width), f64::from(*height))
                }
                mneme_core::CoordinateFrame::PagePoints { width, height } => (*width, *height),
            };
            if fw > 0.0 && fh > 0.0 {
                let left = (x / fw * f64::from(width)).clamp(0.0, f64::from(width - 1)) as u32;
                let right =
                    ((x + rw) / fw * f64::from(width)).clamp(0.0, f64::from(width - 1)) as u32;
                let top = (y / fh * f64::from(height)).clamp(0.0, f64::from(height - 1)) as u32;
                let bottom =
                    ((y + rh) / fh * f64::from(height)).clamp(0.0, f64::from(height - 1)) as u32;
                for x in left..=right {
                    for y in [top, bottom] {
                        rgba.put_pixel(x, y, image::Rgba([235, 72, 40, 255]));
                    }
                }
                for y in top..=bottom {
                    for x in [left, right] {
                        rgba.put_pixel(x, y, image::Rgba([235, 72, 40, 255]));
                    }
                }
            }
        }
        self.media.image = Some((
            iced::widget::image::Handle::from_rgba(width, height, rgba.into_raw()),
            height as f32 / width as f32,
        ));
        Ok(())
    }

    pub(super) fn native_media_events(&mut self, json: &str) -> Result<(), String> {
        if json.len() > 256 * 1024 {
            return Err("platform event batch exceeds bound".to_owned());
        }
        let events: Vec<super::capture::NativeEvent> =
            serde_json::from_str(json).map_err(|e| e.to_string())?;
        if events.len() > 32 {
            return Err("platform event batch exceeds 32 entries".to_owned());
        }
        for event in events {
            if event.state == "page"
                && event.id == self.media.view_id
                && event.page == Some(self.media.page)
            {
                self.reload_media()?;
                if event.id != self.media.view_id
                    || event.page != Some(self.media.page)
                    || self
                        .focused_medium()
                        .is_none_or(|m| m.original != crate::model::media::Original::Retained)
                {
                    continue;
                }
                let directory = self.view_directory(&event.id)?;
                let bytes =
                    super::capture::bounded_file(&directory.join("preview.png"), 64 * 1024 * 1024)?;
                self.install_page_image(&bytes)?;
                self.media.image_label = event.detail;
                for name in ["original", "preview.png"] {
                    std::fs::remove_file(directory.join(name)).map_err(|e| e.to_string())?;
                }
                std::fs::remove_dir(directory).map_err(|e| e.to_string())?;
            } else if event.state == "playback"
                && self.media.playback_id.as_deref() == Some(&event.id)
            {
                self.status = Some(event.detail);
                self.media.playback_id = None;
            } else if let Some(capture) = self.captures.iter_mut().find(|c| c.id == event.id) {
                self.capture_store.apply(capture, &event)?;
            } else if event.state == "failed"
                && (event.id.is_empty()
                    || event.id == self.media.view_id
                    || self.media.playback_id.as_deref() == Some(&event.id))
            {
                self.status = Some(event.detail);
                if self.media.playback_id.as_deref() == Some(&event.id) {
                    self.media.playback_id = None;
                }
            }
        }
        Ok(())
    }

    fn play_original(&mut self, capture: mneme_core::SourcePin) -> Result<(), String> {
        self.reload_media()?;
        let medium = self
            .media
            .review
            .as_ref()
            .and_then(|r| r.medium(capture))
            .ok_or("original no longer belongs to this note")?;
        if medium.original != crate::model::media::Original::Retained {
            return Err("original is not available for playback".to_owned());
        }
        let Some(mneme_core::MediaExtent::Audio {
            duration_ticks,
            time_base,
            ..
        }) = medium.extent
        else {
            return Err("not an audio original".to_owned());
        };
        let duration = crate::model::audio::seconds(duration_ticks, time_base)
            .ok_or("invalid audio extent")?;
        let interval = self.focus_interval().filter(|i| i.capture == capture);
        let is_focused = self
            .media
            .focus
            .as_ref()
            .is_some_and(|focus| focus.capture == capture);
        let start = interval.map_or(if is_focused { self.media.seek } else { 0.0 }, |i| {
            i.start_seconds
        });
        let end = interval.map_or(duration, |i| i.end_seconds);
        if !start.is_finite()
            || !end.is_finite()
            || start < 0.0
            || start >= end
            || end > duration + 0.001
        {
            return Err("seek is outside the original's interval".to_owned());
        }
        let bytes = self
            .vault
            .as_ref()
            .ok_or("no vault")?
            .audio_bytes(capture)
            .map_err(|e| e.to_string())?;
        self.stop_media_playback();
        if !is_focused {
            self.media.seek = 0.0;
            self.media.focus = Some(Focus {
                capture,
                text: None,
                segment: None,
                location: None,
            });
        }
        let id = mneme_store::payload::random_hex(16).map_err(|e| e.to_string())?;
        let path = self.view_directory(&id)?.join("playback");
        super::capture::write_private(&path, &bytes)?;
        self.native_effects.push(serde_json::json!({"op":"play","id":id,"path":path,"startUs":(start * 1_000_000.0).ceil() as u64,"endUs":(end * 1_000_000.0).floor() as u64}).to_string());
        self.media.playback_id = Some(id);
        Ok(())
    }

    fn recognize_media(
        &mut self,
        capture: mneme_core::SourcePin,
        should_run: bool,
    ) -> Result<(), String> {
        if self.media.job.is_some() {
            return Err("stop or wait for the current recognition job".to_owned());
        }
        self.reload_media()?;
        let medium = self
            .media
            .review
            .as_ref()
            .and_then(|r| r.medium(capture))
            .ok_or("original is not in this note")?;
        if medium.original != crate::model::media::Original::Retained {
            return Err("recognition waits for the original".to_owned());
        }
        let is_audio = matches!(medium.extent, Some(mneme_core::MediaExtent::Audio { .. }));
        let vault = crate::notes::Vault::open(
            self.workspace_path()?,
            super::MOBILE_ACTOR,
            super::parse_scope(&self.scope_text)?,
        );
        let config = self.private_configuration();
        let control = mneme_recall::inference::InvocationControl::new();
        let running = control.clone();
        let (send, receive) = std::sync::mpsc::sync_channel(2);
        let worker = std::thread::Builder::new()
            .name("mneme-phone-recognition".to_owned())
            .spawn(move || {
                let result = (|| {
                    let job = if is_audio {
                        let settings = crate::notes::workers::recognizer::Settings::load(Some(&config))?.ok_or("No local recognizer configured; original stays saved/pending. Configure a worker here, or export to the explicitly trusted worker device.")?;
                        vault.transcription_job(&settings, capture).map_err(|e| e.to_string())?
                    } else {
                        let settings = crate::notes::workers::handwriting::Settings::load(Some(&config))?.ok_or("No handwriting worker configured; original stays saved/pending. Export to the explicitly trusted worker device to recognize there.")?;
                        crate::notes::workers::handwriting::job(&vault, capture, &settings)?
                    };
                    let job = std::sync::Arc::new(job);
                    send.send(JobEvent::Prepared(job.clone())).map_err(|_| "media view closed before job preparation completed".to_owned())?;
                    if should_run { vault.run_job(&job, &running).map(Some).map_err(|e| e.to_string()) }
                    else { vault.job_status(&job).map_err(|e| e.to_string()) }
                })();
                send.send(JobEvent::Finished(result))
                    .map_err(|_| "media view closed before the recognition receipt arrived".to_owned())
            })
            .map_err(|e| e.to_string())?;
        self.media.job = Some((control, receive));
        self.media.job_definition = None;
        self.media.job_progress = None;
        self.media.job_worker = Some(worker);
        self.media.job_capture = Some(capture);
        self.media.is_job_running = should_run;
        self.media.job_status = if should_run {
            "Preparing exact-source recognition job; cancellation is available"
        } else {
            "Reading durable recognition state without queuing work"
        }
        .to_owned();
        Ok(())
    }

    pub(super) fn media_tick(&mut self) {
        let outcome = self.media.job.as_ref().and_then(|(_, receive)| match receive.try_recv() {
            Ok(result) => Some(result),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some(JobEvent::Finished(Err("recognition thread ended without a completion receipt; inspect/retry its durable job".to_owned()))),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
        });
        match outcome {
            Some(JobEvent::Prepared(job)) => self.media.job_definition = Some(job),
            Some(JobEvent::Finished(outcome)) => {
                self.media.job = None;
                self.media.job_progress = None;
                self.media.is_job_running = false;
                self.media.job_status = outcome
                    .as_ref()
                    .map_or_else(Clone::clone, |report| job_label(report.as_ref()));
                if let Err(error) = self.reload_media() {
                    self.status = Some(error);
                }
                self.reload_listing();
                self.finish_recognition_worker();
            }
            None => {}
        }
        if let Some(progress) = &self.media.job_progress {
            match progress.try_recv() {
                Ok(report) => {
                    self.media.job_progress = None;
                    self.media.job_status = report
                        .as_ref()
                        .map_or_else(Clone::clone, |report| job_label(report.as_ref()));
                    self.finish_progress_worker();
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.media.job_progress = None;
                    self.finish_progress_worker();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        self.media.progress_ticks = self.media.progress_ticks.wrapping_add(1);
        if self.media.is_job_running
            && self.media.job_progress.is_none()
            && self.media.progress_ticks.is_multiple_of(4)
            && let Some(job) = self.media.job_definition.clone()
            && let (Ok(workspace), Ok(scope)) =
                (self.workspace_path(), super::parse_scope(&self.scope_text))
        {
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            let worker = std::thread::Builder::new()
                .name("mneme-phone-job-progress".to_owned())
                .spawn(move || {
                    let vault = crate::notes::Vault::open(workspace, super::MOBILE_ACTOR, scope);
                    send.send(vault.job_status(&job).map_err(|e| e.to_string()))
                        .map_err(|_| {
                            "media view closed before the progress receipt arrived".to_owned()
                        })
                });
            match worker {
                Ok(worker) => {
                    self.media.job_progress = Some(receive);
                    self.media.progress_worker = Some(worker);
                }
                Err(error) => {
                    self.media.job_status = format!(
                        "Progress read failed: {error}; the job still owns its completion receipt"
                    )
                }
            }
        }
    }

    /// Joining a receipt worker proves it delivered its last message: a panic or
    /// a closed channel becomes a status line instead of a silent drop.
    fn join_receipt_worker(
        &mut self,
        worker: Option<std::thread::JoinHandle<Result<(), String>>>,
        label: &str,
    ) {
        let Some(worker) = worker else {
            return;
        };
        match worker.join() {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                self.status = Some(format!("{label} receipt was not delivered: {error}"));
            }
            Err(_) => {
                self.status = Some(format!(
                    "{label} worker stopped before delivering its receipt; inspect the durable job"
                ));
            }
        }
    }

    fn finish_recognition_worker(&mut self) {
        let worker = self.media.job_worker.take();
        self.join_receipt_worker(worker, "Recognition");
    }

    fn finish_progress_worker(&mut self) {
        let worker = self.media.progress_worker.take();
        self.join_receipt_worker(worker, "Progress read");
    }

    pub(super) fn media_view(&self) -> iced::Element<'_, super::Message> {
        let content = iced::widget::column![
            iced::widget::text("Original and recognized text").size(crate::design::TEXT_LG),
            iced::widget::text("Machine text and interpretations are not verified claims. Corrections preserve earlier output."),
            button("Refresh media / retry arrival", Event::Refresh),
            iced::widget::text(&self.media.job_status),
        ].spacing(crate::design::SPACE_SM);
        let mut content = self.media_controls(content);
        content = self.media_originals(content);
        content = self.media_passages(content);
        if self
            .media
            .focus
            .as_ref()
            .is_some_and(|f| f.segment.is_some())
        {
            content = content.push(button("Correct focused passage", Event::Edit));
        }
        iced::widget::scrollable(content)
            .height(iced::Length::Fill)
            .into()
    }

    /// The job, image and open-correction controls that precede the originals.
    fn media_controls<'a>(
        &'a self,
        mut content: iced::widget::Column<'a, super::Message>,
    ) -> iced::widget::Column<'a, super::Message> {
        if let Some(capture) = self.media.job_capture {
            content = content.push(iced::widget::text(format!(
                "Job source: {} / {}",
                capture.source().to_hex(),
                capture.revision().to_hex()
            )));
        }
        if self.media.is_job_running {
            content = content.push(button("Stop recognition", Event::CancelRecognition));
        }
        if let Some((image, ratio)) = &self.media.image {
            content = content.push(iced::widget::text(&self.media.image_label));
            content = content.push(
                iced::widget::image(image.clone())
                    .width(300)
                    .height(300.0 * ratio),
            );
        }
        if let Some(edit) = &self.media.edit {
            content = content.push(
                iced::widget::text_input("Correct this passage", &edit.replacement)
                    .on_input(|value| super::Message::Media(Event::Input(value)))
                    .on_submit(super::Message::Media(Event::Save)),
            );
            content = content.push(button("Save correction at shown revision", Event::Save));
        }
        content
    }

    /// Every original the note references, with the actions its own state and
    /// extent allow.
    fn media_originals<'a>(
        &'a self,
        mut content: iced::widget::Column<'a, super::Message>,
    ) -> iced::widget::Column<'a, super::Message> {
        let Some(review) = &self.media.review else {
            return content;
        };
        for medium in &review.media {
            content = content.push(iced::widget::text(format!(
                "{} · {}",
                original_state(&medium.original),
                medium.pin.source().to_hex()
            )));
            if medium.original == crate::model::media::Original::Retained {
                content = self.medium_actions(content, medium);
            }
        }
        content
    }

    /// A retained original offers recognition plus the playback or page controls
    /// its extent supports.
    fn medium_actions<'a>(
        &'a self,
        mut content: iced::widget::Column<'a, super::Message>,
        medium: &'a crate::model::media::Medium,
    ) -> iced::widget::Column<'a, super::Message> {
        content = content.push(button("Inspect original", Event::Open(Some(medium.pin))));
        content = content.push(button(
            "Recognize / retry / continue",
            Event::Recognize(medium.pin),
        ));
        content = content.push(button(
            "Read durable job state (no recognition)",
            Event::InspectJob(medium.pin),
        ));
        self.medium_extent(content, medium)
    }

    fn medium_extent<'a>(
        &'a self,
        mut content: iced::widget::Column<'a, super::Message>,
        medium: &'a crate::model::media::Medium,
    ) -> iced::widget::Column<'a, super::Message> {
        match medium.extent {
            Some(mneme_core::MediaExtent::Audio {
                duration_ticks,
                time_base,
                ..
            }) => {
                let end = crate::model::audio::seconds(duration_ticks, time_base).unwrap_or(0.0);
                if end > 0.0 {
                    content = content.push(
                        iced::widget::slider(0.0..=end, self.media.seek.min(end), move |value| {
                            super::Message::Media(Event::Seek {
                                capture: medium.pin,
                                seconds: value,
                            })
                        })
                        .step(0.1),
                    );
                }
                content = content.push(iced::widget::text(format!(
                    "Seek {:.1} s / {end:.1} s; focused passage plays only its own interval",
                    self.media.seek
                )));
                content = content
                    .push(button(
                        "Play original / focused passage",
                        Event::Play(medium.pin),
                    ))
                    .push(button("Stop playback", Event::Stop));
            }
            Some(mneme_core::MediaExtent::Pages { page_count })
                if self
                    .media
                    .focus
                    .as_ref()
                    .is_some_and(|f| f.capture == medium.pin) =>
            {
                content = content.push(iced::widget::text(format!(
                    "Page {} / {page_count}",
                    self.media.page + 1
                )));
                if self.media.page > 0 {
                    content =
                        content.push(button("Previous page", Event::Page(self.media.page - 1)));
                }
                if self.media.page + 1 < page_count {
                    content = content.push(button("Next page", Event::Page(self.media.page + 1)));
                }
            }
            _ => {}
        }
        content
    }

    /// The recognized text of every original, its passages, and the alternative
    /// readings that can replace a selection.
    fn media_passages<'a>(
        &'a self,
        mut content: iced::widget::Column<'a, super::Message>,
    ) -> iced::widget::Column<'a, super::Message> {
        let Some(review) = &self.media.review else {
            return content;
        };
        for medium in &review.media {
            if medium.selected.is_empty() {
                content = content.push(iced::widget::text("No published recognized text. Read durable job state to distinguish pending, failed and empty output. Empty output does not prove the original is blank/silent. Saving required no model or network."));
            }
            for text in &medium.selected {
                content = self.recognized_passage(content, medium, text);
            }
            for text in &medium.alternatives {
                content = alternative_prompt(content, medium, text);
            }
        }
        content
    }

    /// One selected reading: its provenance, its published text, the passages a
    /// reader can focus, and its retained machine output on request.
    fn recognized_passage<'a>(
        &'a self,
        mut content: iced::widget::Column<'a, super::Message>,
        medium: &'a crate::model::media::Medium,
        text: &'a crate::model::media::Text,
    ) -> iced::widget::Column<'a, super::Message> {
        let ink_report = text
            .page
            .as_ref()
            .filter(|_| medium.kind == mneme_notes::linking::media::Medium::Ink);
        let status = if text.is_corrected {
            "Human correction"
        } else {
            "Machine recognition"
        };
        let alignment = if text.is_alignment_invalidated {
            " · unaligned"
        } else {
            ""
        };
        let heading = if ink_report.is_some() {
            format!("{status}{alignment} · {}", text.model)
        } else {
            format!(
                "{status} · coverage {}/{}{alignment} · {}",
                text.coverage.0, text.coverage.1, text.model
            )
        };
        content = content.push(iced::widget::text(heading));
        if let Some(page) = ink_report {
            for line in crate::model::media::ink_page_report(page) {
                content = content.push(iced::widget::text(line));
            }
        }
        content = content.push(iced::widget::text(&text.provenance));
        for telemetry in &text.telemetry {
            content = content.push(iced::widget::text(telemetry));
        }
        match &text.content {
            Ok(value) if value.is_empty() && ink_report.is_some() && !text.is_corrected => {
                content = content.push(iced::widget::text(crate::model::media::NO_READABLE_INK));
            }
            Ok(value) if text.segments.is_empty() => {
                content = content.push(iced::widget::text(value));
            }
            Err(reason) => content = content.push(iced::widget::text(reason)),
            _ => {}
        }
        for (segment, passage) in text.segments.iter().enumerate() {
            content = content.push(passage_button(medium, text, segment, passage));
        }
        let Some(machine) = &text.machine_output else {
            return content;
        };
        content = content.push(button(
            "Compare original machine output",
            Event::ShowMachine(Some(text.pin)),
        ));
        if self.media.machine == Some(text.pin) {
            content = content.push(iced::widget::text(
                machine.as_ref().map_or_else(|e| e.as_str(), |s| s.as_str()),
            ));
        }
        content
    }
}

/// How the platform's copy of one original currently stands.
fn original_state(original: &crate::model::media::Original) -> String {
    match original {
        crate::model::media::Original::Retained => "Original saved".to_owned(),
        crate::model::media::Original::Arriving { received, total } => {
            format!("Original pending: {received}/{total} parts arrived")
        }
        crate::model::media::Original::Unavailable(reason) => {
            format!("Original unavailable: {reason}")
        }
    }
}

/// One focusable passage: its classification and location label select it for
/// playback, correction and search.
fn passage_button<'a>(
    medium: &'a crate::model::media::Medium,
    text: &'a crate::model::media::Text,
    segment: usize,
    passage: &'a crate::model::media::Segment,
) -> iced::Element<'a, super::Message> {
    let classification = passage.block.as_ref().map_or_else(String::new, |block| {
        format!(
            "{:?} · {} · order {:?} · ",
            block.reading(),
            block.label(),
            block.order()
        )
    });
    iced::widget::button(iced::widget::text(format!(
        "{classification}{} · {}",
        passage.text,
        location_label(passage.location.as_ref())
    )))
    .on_press(super::Message::Media(Event::Focus {
        capture: medium.pin,
        text: text.pin,
        segment,
    }))
    .into()
}

/// Another reading of the same part, offered as an explicit correction.
fn alternative_prompt<'a>(
    mut content: iced::widget::Column<'a, super::Message>,
    medium: &'a crate::model::media::Medium,
    text: &'a crate::model::media::Text,
) -> iced::widget::Column<'a, super::Message> {
    content = content.push(iced::widget::text(format!(
        "Alternative · {}",
        text.content
            .as_ref()
            .map_or_else(|e| e.as_str(), |s| s.as_str())
    )));
    content = content.push(button(
        "Choose this alternative as a correction",
        Event::Choose {
            capture: medium.pin,
            text: text.pin,
            selected: medium.selected.iter().map(|text| text.pin).collect(),
        },
    ));
    content
}

fn job_label(report: Option<&mneme_consolidation::recognition::Report>) -> String {
    let Some(report) = report else {
        return "Recognition not queued for this exact source and configured recognizer".to_owned();
    };
    let runs = report
        .units
        .iter()
        .filter(|unit| unit.run.is_some())
        .count();
    let empty = report
        .units
        .iter()
        .filter(|unit| {
            unit.state == mneme_consolidation::recognition::UnitState::Published
                && unit.run.is_none()
        })
        .count();
    let mut label = format!(
        "{:?}: {}/{} units settled, {runs} published outputs, {empty} empty answers · {} ms charged",
        report.state, report.published, report.total, report.charged.elapsed_ms
    );
    for unit in &report.units {
        if unit.state != mneme_consolidation::recognition::UnitState::Published
            && let Some(detail) = &unit.detail
        {
            label.push('\n');
            label.push_str(detail);
            break;
        }
    }
    label
}

fn button(label: &'static str, event: Event) -> iced::Element<'static, super::Message> {
    iced::widget::button(label)
        .style(crate::design::secondary_button)
        .on_press(super::Message::Media(event))
        .into()
}
fn location_label(location: Option<&mneme_core::MediaLocation>) -> String {
    match location {
        Some(mneme_core::MediaLocation::Audio {
            start_tick,
            end_tick,
            time_base,
            ..
        }) => format!(
            "{:.1}–{:.1} s",
            crate::model::audio::seconds(*start_tick, *time_base).unwrap_or(0.0),
            crate::model::audio::seconds(*end_tick, *time_base).unwrap_or(0.0)
        ),
        Some(mneme_core::MediaLocation::PageRegion { page, .. }) => {
            format!("page {} region", page + 1)
        }
        Some(mneme_core::MediaLocation::InkStrokes { .. }) => "exact ink strokes".to_owned(),
        None => "unaligned; no seek or region implied".to_owned(),
    }
}
