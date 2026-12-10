use std::path::PathBuf;

use android_activity::AndroidApp;
use iced::Element;
use mneme_desktop::shell::mobile;

use crate::touch::{read_settings, write_settings};

const SETTINGS_FILE: &str = "mneme-vault-path";
const DEFAULT_SCOPE: &str = "user:default";

pub(crate) struct AppState {
    shell: mobile::State,
    settings_file: Option<PathBuf>,
}

impl AppState {
    pub(crate) fn open(android_app: &AndroidApp) -> AppState {
        let settings_file = android_app
            .internal_data_path()
            .map(|directory| directory.join(SETTINGS_FILE));
        let (folder, scope) = settings_file
            .as_deref()
            .and_then(read_settings)
            .unwrap_or_else(|| {
                (
                    PathBuf::from(mobile::DEFAULT_VAULT_PATH),
                    DEFAULT_SCOPE.to_owned(),
                )
            });
        let workspaces = android_app
            .internal_data_path()
            .map(|directory| directory.join("workspaces"))
            .unwrap_or_default();
        let mut shell = mobile::State::open_folder_with_scope(folder, workspaces, scope);
        if shell.route() == mobile::Route::List
            && let Some(path) = settings_file.as_deref()
            && let Err(error) = write_settings(path, shell.folder_path(), shell.scope_text())
        {
            shell.update(mobile::Message::PreferencesFailed(error));
        }
        AppState {
            shell,
            settings_file,
        }
    }

    pub(crate) fn update(&mut self, message: mobile::Message) -> mobile::Effect {
        let old_route = self.shell.route();
        let effect = self.shell.update(message);
        let is_newly_opened =
            old_route != mobile::Route::List && self.shell.route() == mobile::Route::List;
        if is_newly_opened
            && let Some(path) = self.settings_file.as_deref()
            && let Err(error) =
                write_settings(path, self.shell.folder_path(), self.shell.scope_text())
        {
            self.shell.update(mobile::Message::PreferencesFailed(error));
        }
        effect
    }

    pub(crate) fn view(&self) -> Element<'_, mobile::Message> {
        self.shell.view()
    }

    /// Raw touches stay native while an ink surface is open. The canvas
    /// decides writing versus page navigation before Gesture can scroll.
    pub(crate) fn route_touch(
        &mut self,
        event: &iced_winit::core::touch::Event,
        time_ms: u64,
    ) -> bool {
        self.shell.route_touch(event, time_ms)
    }

    #[allow(dead_code)]
    pub(crate) fn ink_pointer(
        &mut self,
        phase: mneme_desktop::shell::ink::PointerPhase,
        sample: mneme_desktop::shell::ink::PointerSample,
    ) {
        self.shell.ink_pointer(phase, sample);
    }

    pub(crate) fn ink_surface(&self) -> Option<(String, iced::Rectangle)> {
        self.shell.ink_surface()
    }
    pub(crate) fn ink_packets(&mut self, json: &str) -> Result<bool, String> {
        self.shell.ink_packets(json)
    }
    pub(crate) fn suspend_ink(&mut self) {
        self.shell.suspend_ink();
    }
    pub(crate) fn revalidate_ink(&mut self) -> bool {
        self.shell.revalidate_ink()
    }
    pub(crate) fn ink_input_failed(&mut self, detail: &str) {
        self.shell.ink_input_failed(detail);
    }

    pub(crate) fn is_root_route(&self) -> bool {
        matches!(
            self.shell.route(),
            mobile::Route::Access | mobile::Route::List
        )
    }

    #[allow(dead_code)]
    pub(crate) fn ink_writing(&self) -> bool {
        self.shell.ink_writing()
    }
}

pub(crate) use mobile::{Effect, Message};
