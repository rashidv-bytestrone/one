use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use cpui::{Bitmap, FileDialog, FileDialogOutcome, IconName, Key, Time, Ui};
use serde::{Deserialize, Serialize};

use crate::buddy::compose::{AnimState, ComposedAvatar};
use crate::buddy::head::{
    HeadCropEditor, HeadEditorEvent, has_custom_head, head_cropper_ui, load_builtin_default_head,
    load_or_default_head, remove_head_for_avatar,
};
use crate::buddy::overlay::DEFAULT_PROMPT;
use crate::buddy::pack::{
    BodyPack, DEFAULT_PACK_ID, import_pack_from_dir, load_all_packs, load_builtin_default_pack,
};
use crate::buddy::schedule::ScheduleConfig;

/// Persisted user configuration for the Reminder Buddy feature (`buddy/config.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BuddyConfig {
    pub schedule: ScheduleConfig,
    pub bubble_text: String,
    pub selected_pack_id: String,
    pub use_default_head: bool,
}

impl Default for BuddyConfig {
    fn default() -> Self {
        Self {
            schedule: ScheduleConfig::default(),
            bubble_text: DEFAULT_PROMPT.to_owned(),
            selected_pack_id: DEFAULT_PACK_ID.to_owned(),
            use_default_head: false,
        }
    }
}

pub fn load_buddy_config(path: &Path) -> BuddyConfig {
    let Ok(bytes) = fs::read(path) else {
        return BuddyConfig::default();
    };
    match serde_json::from_slice::<BuddyConfig>(&bytes) {
        Ok(mut cfg) => {
            if cfg.bubble_text.trim().is_empty() {
                cfg.bubble_text = DEFAULT_PROMPT.to_owned();
            }
            if cfg.selected_pack_id.trim().is_empty() {
                cfg.selected_pack_id = DEFAULT_PACK_ID.to_owned();
            }
            cfg
        }
        Err(_) => {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                let backup = path.with_file_name(format!("{name}.corrupt"));
                let _ = fs::rename(path, backup);
            }
            BuddyConfig::default()
        }
    }
}

pub fn save_buddy_config_atomic(path: &Path, config: &BuddyConfig) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("cannot create buddy config dir: {e}"))?;
    }
    let json = serde_json::to_vec_pretty(config)
        .map_err(|e| format!("cannot serialize buddy config: {e}"))?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config.json");
    let tmp = path.with_file_name(format!(".{file_name}.{}.{}.tmp", std::process::id(), nonce));

    fs::write(&tmp, json).map_err(|e| format!("cannot write temp buddy config: {e}"))?;
    if let Ok(file) = fs::File::open(&tmp) {
        let _ = file.sync_all();
    }
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("cannot replace buddy config: {err}"));
    }
    Ok(())
}

/// Side effects emitted to `OneBytestroneApp` when settings change.
#[derive(Debug, Default)]
pub struct SettingsEffects {
    pub schedule_changed: Option<ScheduleConfig>,
    pub avatar_changed: Option<ComposedAvatar>,
    pub prompt_changed: Option<String>,
    pub open_crop_window: bool,
    pub preview_now: bool,
}

#[derive(Debug, Clone)]
pub struct InstalledPackEntry {
    pub pack: BodyPack,
    pub preview: ComposedAvatar,
}

/// Manages installed body packs, custom head selection, live walk preview, and persistence.
pub struct BuddySettingsController {
    pub config: BuddyConfig,
    pub packs: Vec<InstalledPackEntry>,
    pub pack_errors: Vec<String>,
    pub active_head: Bitmap,
    pub active_composed: ComposedAvatar,
    pub has_saved_photo: bool,
    pub head_editor: HeadCropEditor,
    pub status_message: Option<String>,
    pub error_message: Option<String>,
}

impl BuddySettingsController {
    pub fn load(config_path: &Path, packs_dir: &Path, heads_dir: &Path) -> Self {
        let mut config = load_buddy_config(config_path);
        let scan = load_all_packs(packs_dir);
        let mut pack_errors: Vec<String> =
            scan.errors.into_iter().map(|(_, err)| err.to_string()).collect();

        let fallback_pack = load_builtin_default_pack().expect("built-in pack must decode");
        let raw_packs = if scan.packs.is_empty() {
            vec![fallback_pack.clone()]
        } else {
            scan.packs
        };

        let selected_idx = raw_packs
            .iter()
            .position(|p| p.id == config.selected_pack_id)
            .unwrap_or_else(|| {
                if config.selected_pack_id != DEFAULT_PACK_ID {
                    pack_errors.push(format!(
                        "Selected body pack \"{}\" is unavailable; fell back to default.",
                        config.selected_pack_id
                    ));
                    config.selected_pack_id = DEFAULT_PACK_ID.to_owned();
                }
                0
            });

        let selected_id = raw_packs[selected_idx].id.clone();
        let has_saved = has_custom_head(heads_dir, &selected_id);
        let active_head = if config.use_default_head {
            load_builtin_default_head().expect("built-in default head must decode")
        } else {
            load_or_default_head(heads_dir, &selected_id)
                .unwrap_or_else(|_| load_builtin_default_head().expect("default head"))
        };

        let packs: Vec<InstalledPackEntry> = raw_packs
            .into_iter()
            .map(|pack| {
                let pack_head = if config.use_default_head {
                    load_builtin_default_head().expect("default head")
                } else {
                    load_or_default_head(heads_dir, &pack.id)
                        .unwrap_or_else(|_| load_builtin_default_head().expect("default head"))
                };
                let preview = ComposedAvatar::from_pack_and_head(&pack, &pack_head);
                InstalledPackEntry { pack, preview }
            })
            .collect();

        let active_composed = packs[selected_idx].preview.clone();
        let head_editor = HeadCropEditor::new(selected_id);

        Self {
            config,
            packs,
            pack_errors,
            active_head,
            active_composed,
            has_saved_photo: has_saved,
            head_editor,
            status_message: None,
            error_message: None,
        }
    }

    pub fn reload_packs(&mut self, packs_dir: &Path, heads_dir: &Path) {
        let scan = load_all_packs(packs_dir);
        self.pack_errors = scan.errors.into_iter().map(|(_, e)| e.to_string()).collect();

        if scan.packs.is_empty() {
            return;
        }
        self.packs = scan
            .packs
            .into_iter()
            .map(|pack| {
                let head = if self.config.use_default_head {
                    load_builtin_default_head().expect("default head")
                } else {
                    load_or_default_head(heads_dir, &pack.id)
                        .unwrap_or_else(|_| load_builtin_default_head().expect("default head"))
                };
                let preview = ComposedAvatar::from_pack_and_head(&pack, &head);
                InstalledPackEntry { pack, preview }
            })
            .collect();

        self.sync_active_selection(heads_dir);
    }

    fn sync_active_selection(&mut self, heads_dir: &Path) {
        let idx = self
            .packs
            .iter()
            .position(|entry| entry.pack.id == self.config.selected_pack_id)
            .unwrap_or(0);
        let id = self.packs[idx].pack.id.clone();
        self.config.selected_pack_id = id.clone();
        self.has_saved_photo = has_custom_head(heads_dir, &id);
        self.active_head = if self.config.use_default_head {
            load_builtin_default_head().expect("default head")
        } else {
            load_or_default_head(heads_dir, &id)
                .unwrap_or_else(|_| load_builtin_default_head().expect("default head"))
        };
        let composed = ComposedAvatar::from_pack_and_head(&self.packs[idx].pack, &self.active_head);
        self.packs[idx].preview = composed.clone();
        self.active_composed = composed;
        self.head_editor.avatar_id = id;
    }

    pub fn select_pack(
        &mut self,
        pack_id: &str,
        packs_dir: &Path,
        heads_dir: &Path,
        config_path: &Path,
    ) -> Option<ComposedAvatar> {
        if !self.packs.iter().any(|p| p.pack.id == pack_id) {
            self.reload_packs(packs_dir, heads_dir);
        }
        if !self.packs.iter().any(|p| p.pack.id == pack_id) {
            return None;
        }
        self.config.selected_pack_id = pack_id.to_owned();
        self.sync_active_selection(heads_dir);
        self.error_message = None;
        self.status_message = Some(format!("Selected body pack \"{}\"", self.active_pack_name()));
        let _ = save_buddy_config_atomic(config_path, &self.config);
        Some(self.active_composed.clone())
    }

    pub fn import_pack(
        &mut self,
        src_dir: &Path,
        packs_dir: &Path,
        heads_dir: &Path,
        config_path: &Path,
    ) -> Result<ComposedAvatar, String> {
        match import_pack_from_dir(src_dir, packs_dir) {
            Ok(imported) => {
                let id = imported.id.clone();
                let name = imported.name.clone();
                self.reload_packs(packs_dir, heads_dir);
                self.config.selected_pack_id = id;
                self.sync_active_selection(heads_dir);
                self.error_message = None;
                self.status_message = Some(format!("Added body pack \"{name}\""));
                let _ = save_buddy_config_atomic(config_path, &self.config);
                Ok(self.active_composed.clone())
            }
            Err(err) => {
                let msg = err.to_string();
                self.error_message = Some(msg.clone());
                Err(msg)
            }
        }
    }

    pub fn apply_saved_head(
        &mut self,
        bitmap: Bitmap,
        heads_dir: &Path,
        config_path: &Path,
    ) -> ComposedAvatar {
        self.head_editor.clear_source();
        self.config.use_default_head = false;
        self.active_head = bitmap;
        self.has_saved_photo = has_custom_head(heads_dir, &self.config.selected_pack_id);
        self.rebuild_active_composed();
        self.error_message = None;
        self.status_message = Some("Saved custom head photo".to_owned());
        let _ = save_buddy_config_atomic(config_path, &self.config);
        self.active_composed.clone()
    }

    pub fn reset_to_default_head(
        &mut self,
        heads_dir: &Path,
        config_path: &Path,
    ) -> Result<ComposedAvatar, String> {
        let default_head = load_builtin_default_head().map_err(|e| e.to_string())?;
        self.config.use_default_head = true;
        self.active_head = default_head;
        self.has_saved_photo = has_custom_head(heads_dir, &self.config.selected_pack_id);
        self.rebuild_active_composed();
        self.error_message = None;
        self.status_message = Some("Reset to built-in default head".to_owned());
        save_buddy_config_atomic(config_path, &self.config)?;
        Ok(self.active_composed.clone())
    }

    pub fn remove_photo(
        &mut self,
        heads_dir: &Path,
        config_path: &Path,
    ) -> Result<ComposedAvatar, String> {
        let avatar_id = self.config.selected_pack_id.clone();
        remove_head_for_avatar(heads_dir, &avatar_id).map_err(|e| e.to_string())?;
        self.head_editor.clear_source();
        self.config.use_default_head = false;
        self.has_saved_photo = false;
        self.active_head = load_builtin_default_head().map_err(|e| e.to_string())?;
        self.rebuild_active_composed();
        self.error_message = None;
        self.status_message = Some("Removed custom photo; reverted to default head".to_owned());
        save_buddy_config_atomic(config_path, &self.config)?;
        Ok(self.active_composed.clone())
    }

    fn rebuild_active_composed(&mut self) {
        let selected_id = &self.config.selected_pack_id;
        if let Some(entry) = self.packs.iter_mut().find(|p| &p.pack.id == selected_id) {
            let composed = ComposedAvatar::from_pack_and_head(&entry.pack, &self.active_head);
            entry.preview = composed.clone();
            self.active_composed = composed;
        }
    }

    fn active_pack_name(&self) -> String {
        self.packs
            .iter()
            .find(|p| p.pack.id == self.config.selected_pack_id)
            .map(|p| p.pack.name.clone())
            .unwrap_or_else(|| "Byte Buddy".to_owned())
    }

    /// Renders the "Reminder buddy" section inside Settings (`manage_apps_ui`).
    pub fn settings_ui(
        &mut self,
        ui: &mut Ui<'_>,
        packs_dir: &Path,
        heads_dir: &Path,
        config_path: &Path,
    ) -> SettingsEffects {
        const PACK_FOLDER_DIALOG_KEY: &str = "buddy-add-pack-folder";
        const HEAD_FILE_DIALOG_KEY: &str = "buddy-choose-head-photo";
        const WEEKDAY_LABELS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

        let mut effects = SettingsEffects::default();

        if let Some(outcome) = ui.file_dialog_outcome(PACK_FOLDER_DIALOG_KEY) {
            match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    if let Some(folder) = paths.first().cloned()
                        && let Ok(composed) =
                            self.import_pack(&folder, packs_dir, heads_dir, config_path)
                    {
                        effects.avatar_changed = Some(composed);
                    }
                }
                FileDialogOutcome::Unavailable => {
                    self.error_message = Some("System folder dialog is unavailable".to_owned());
                }
                _ => {}
            }
        }

        if let Some(outcome) = ui.file_dialog_outcome(HEAD_FILE_DIALOG_KEY) {
            match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    if let Some(file) = paths.first().cloned() {
                        self.head_editor.avatar_id = self.config.selected_pack_id.clone();
                        if self.head_editor.load_file(&file) {
                            self.error_message = None;
                            effects.open_crop_window = true;
                        } else {
                            self.error_message = self.head_editor.last_error.clone();
                        }
                    }
                }
                FileDialogOutcome::Unavailable => {
                    self.error_message = Some("System file dialog is unavailable".to_owned());
                }
                _ => {}
            }
        }

        let elapsed = ui.elapsed().as_secs_f32();
        let (frame_idx, _) = self
            .active_composed
            .frame_for_elapsed(AnimState::Walk, elapsed, false);
        ui.request_repaint();

        let mut clicked_pack_id: Option<String> = None;
        let mut add_pack_clicked = false;
        let mut choose_photo_clicked = false;
        let mut reset_head_clicked = false;
        let mut remove_photo_clicked = false;
        let mut schedule_dirty = false;
        let mut prompt_dirty = false;

        ui.card().p(16).gap(12).children(|ui| {
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.icon(IconName::Clock);
                ui.heading("Reminder buddy");
                ui.spacer();
                if ui.button("Preview now").outline().small().clicked() {
                    effects.preview_now = true;
                }
                if ui
                    .switch(&mut self.config.schedule.enabled, "Enabled")
                    .changed()
                {
                    schedule_dirty = true;
                }
            });

            // Live walking preview + bubble text preview
            ui.row()
                .w_fill()
                .p(12)
                .gap(14)
                .items_center()
                .bg_muted()
                .rounded_lg()
                .children(|ui| {
                    ui.row()
                        .size(88, 88)
                        .center()
                        .bg_surface()
                        .bordered()
                        .rounded_md()
                        .children(|ui| {
                            self.active_composed.draw_frame(
                                ui,
                                AnimState::Walk,
                                frame_idx,
                                80.0,
                                false,
                            );
                        });
                    ui.column().gap(4).w_fill().children(|ui| {
                        let bubble_preview = if self.config.bubble_text.trim().is_empty() {
                            DEFAULT_PROMPT
                        } else {
                            self.config.bubble_text.trim()
                        };
                        ui.column()
                            .w_fill()
                            .p(8)
                            .bg_surface()
                            .bordered()
                            .rounded_md()
                            .children(|ui| {
                                ui.text(bubble_preview).text_sm();
                            });
                        ui.text(format_args!(
                            "Body: {} • Window: {:02}:{:02}–{:02}:{:02}",
                            self.active_pack_name(),
                            self.config.schedule.start_hour,
                            self.config.schedule.start_minute,
                            self.config.schedule.end_hour,
                            self.config.schedule.end_minute
                        ))
                        .text_sm()
                        .muted();
                    });
                });

            // Schedule time window & weekdays
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                ui.text("Start:").text_sm();
                let mut start_t = Time::new(
                    self.config.schedule.start_hour,
                    self.config.schedule.start_minute,
                );
                if ui.time_input(&mut start_t).changed()
                    && let Some(t) = start_t
                {
                    self.config.schedule.start_hour = t.hour();
                    self.config.schedule.start_minute = t.minute();
                    schedule_dirty = true;
                }

                ui.text("End:").text_sm();
                let mut end_t = Time::new(
                    self.config.schedule.end_hour,
                    self.config.schedule.end_minute,
                );
                if ui.time_input(&mut end_t).changed()
                    && let Some(t) = end_t
                {
                    self.config.schedule.end_hour = t.hour();
                    self.config.schedule.end_minute = t.minute();
                    schedule_dirty = true;
                }
            });

            if self.config.schedule.window_bounds_secs().is_none() {
                ui.text("End time must be after or equal to start time.")
                    .text_sm();
            }

            let mut days = self.config.schedule.effective_days();
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                ui.text("Days:").text_sm();
                for (idx, label) in WEEKDAY_LABELS.iter().enumerate() {
                    if ui.toggle(&mut days[idx], *label).small().changed() {
                        self.config.schedule.active_days = Some(days);
                        schedule_dirty = true;
                    }
                }
            });

            // Configurable bubble text
            ui.column().w_fill().gap(4).children(|ui| {
                ui.text("Bubble text").text_sm();
                if ui
                    .text_input(&mut self.config.bubble_text)
                    .placeholder(DEFAULT_PROMPT)
                    .w_fill()
                    .changed()
                {
                    prompt_dirty = true;
                }
            });

            // Body pack picker + Add body pack
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.text("Body pack").font_bold();
                ui.spacer();
                if ui
                    .button("Add body pack")
                    .icon(IconName::Plus)
                    .outline()
                    .small()
                    .clicked()
                {
                    add_pack_clicked = true;
                }
            });

            ui.row().w_fill().flex_wrap().gap(8).children(|ui| {
                let selected_id = &self.config.selected_pack_id;
                for entry in &self.packs {
                    let is_selected = &entry.pack.id == selected_id;
                    let card = ui.column().p(8).gap(4).items_center().rounded_md().bordered();
                    let card = if is_selected { card.bg_muted() } else { card };
                    let (_, resp) = card.children_with_response(|ui| {
                        entry.preview.draw_frame(ui, AnimState::Idle, 0, 52.0, false);
                        ui.text(&entry.pack.name).text_sm();
                        if is_selected {
                            ui.badge("Active").primary();
                        }
                    });
                    if resp.clicked() {
                        clicked_pack_id = Some(entry.pack.id.clone());
                    }
                }
            });

            for err in &self.pack_errors {
                ui.text(err).text_sm().muted();
            }

            // Head photo controls
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.text("Head photo").font_bold();
                ui.spacer();
                ui.image(&self.active_head).size(28, 28);
                if ui.button("Choose photo").outline().small().clicked() {
                    choose_photo_clicked = true;
                }
                if ui
                    .button("Reset to default head")
                    .ghost()
                    .small()
                    .clicked()
                {
                    reset_head_clicked = true;
                }
                if ui
                    .button("Remove photo")
                    .ghost()
                    .small()
                    .disabled(!self.has_saved_photo)
                    .clicked()
                {
                    remove_photo_clicked = true;
                }
            });

            if let Some(err) = &self.error_message {
                ui.text(err).text_sm();
            } else if let Some(status) = &self.status_message {
                ui.text(status).text_sm().muted();
            }
        });

        if add_pack_clicked {
            ui.show_file_dialog(PACK_FOLDER_DIALOG_KEY, FileDialog::open_folder());
        }
        if choose_photo_clicked {
            let dialog =
                FileDialog::open_file().filter("Images (PNG, JPEG)", &["png", "jpg", "jpeg"]);
            ui.show_file_dialog(HEAD_FILE_DIALOG_KEY, dialog);
        }
        if let Some(pack_id) = clicked_pack_id
            && let Some(composed) = self.select_pack(&pack_id, packs_dir, heads_dir, config_path)
        {
            effects.avatar_changed = Some(composed);
        }
        if reset_head_clicked {
            match self.reset_to_default_head(heads_dir, config_path) {
                Ok(composed) => effects.avatar_changed = Some(composed),
                Err(e) => self.error_message = Some(e),
            }
        }
        if remove_photo_clicked {
            match self.remove_photo(heads_dir, config_path) {
                Ok(composed) => effects.avatar_changed = Some(composed),
                Err(e) => self.error_message = Some(e),
            }
        }
        if schedule_dirty {
            let _ = save_buddy_config_atomic(config_path, &self.config);
            if self.config.schedule.window_bounds_secs().is_some() {
                effects.schedule_changed = Some(self.config.schedule.clone());
            }
        }
        if prompt_dirty {
            let _ = save_buddy_config_atomic(config_path, &self.config);
            effects.prompt_changed = Some(self.config.bubble_text.clone());
        }

        effects
    }

    /// Renders the dedicated square crop screen (`Window::named("buddy-head-crop")`).
    pub fn crop_window_ui(
        &mut self,
        ui: &mut Ui<'_>,
        heads_dir: &Path,
        config_path: &Path,
    ) -> Option<ComposedAvatar> {
        ui.set_title("Crop Head Photo");
        let mut applied: Option<ComposedAvatar> = None;

        ui.column().fill().p(16).gap(12).children(|ui| {
            ui.heading("Crop Head Photo");
            match head_cropper_ui(ui, &mut self.head_editor) {
                HeadEditorEvent::None => {}
                HeadEditorEvent::Saved { bitmap, .. } => {
                    applied = Some(self.apply_saved_head(bitmap, heads_dir, config_path));
                    ui.close_window();
                }
                HeadEditorEvent::ResetToDefault(_) => {
                    self.head_editor.clear_source();
                    if let Ok(composed) = self.reset_to_default_head(heads_dir, config_path) {
                        applied = Some(composed);
                    }
                    ui.close_window();
                }
            }
            ui.row().w_fill().justify_end().children(|ui| {
                if ui.button("Cancel").ghost().clicked() || ui.key_pressed(Key::Escape) {
                    self.head_editor.clear_source();
                    ui.close_window();
                }
            });
        });

        applied
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buddy::head::{HeadCropState, process_head_crop, save_head_for_avatar};
    use cpui::ClipboardImage;
    use std::path::PathBuf;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "onebytestrone_settings_{prefix}_{}_{}",
                std::process::id(),
                nanos
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn write_sample_pack(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        let make_png = |rgba: [u8; 4]| {
            let bmp = Bitmap::from_rgba(64, 64, rgba.repeat(64 * 64)).unwrap();
            ClipboardImage::from_bitmap(&bmp).unwrap().into_png()
        };
        fs::write(dir.join("idle.png"), make_png([30, 50, 90, 255])).unwrap();
        fs::write(dir.join("walk0.png"), make_png([40, 120, 80, 255])).unwrap();
        let manifest = r#"{
            "name": "Robot Pack",
            "fps": 10,
            "idle": [{ "file": "idle.png", "head": { "x": 32, "y": 20, "size": 24 } }],
            "walk": [{ "file": "walk0.png", "head": { "x": 32, "y": 20, "size": 24 } }]
        }"#;
        fs::write(dir.join("manifest.json"), manifest).unwrap();
    }

    #[test]
    fn persists_buddy_config_across_restarts_and_recovers_corrupt_json() {
        let tmp = TempDir::new("config_persist");
        let cfg_path = tmp.0.join("buddy").join("config.json");
        let packs_dir = tmp.0.join("buddy").join("packs");
        let heads_dir = tmp.0.join("buddy").join("heads");

        let mut cfg = BuddyConfig::default();
        cfg.schedule.enabled = false;
        cfg.schedule.start_hour = 17;
        cfg.schedule.start_minute = 45;
        cfg.schedule.end_hour = 18;
        cfg.schedule.end_minute = 15;
        cfg.schedule.active_days = Some([true, true, true, true, false, false, false]);
        cfg.bubble_text = "Submit Friday timesheet!".to_owned();
        save_buddy_config_atomic(&cfg_path, &cfg).unwrap();

        let ctrl = BuddySettingsController::load(&cfg_path, &packs_dir, &heads_dir);
        assert_eq!(ctrl.config, cfg);

        // Corrupt JSON recovers safely
        fs::write(&cfg_path, b"not json").unwrap();
        let recovered = load_buddy_config(&cfg_path);
        assert_eq!(recovered, BuddyConfig::default());
        assert!(cfg_path.with_file_name("config.json.corrupt").is_file());
    }

    #[test]
    fn import_pack_choose_head_reset_and_remove_photo_persist() {
        let tmp = TempDir::new("pack_head_flow");
        let cfg_path = tmp.0.join("buddy").join("config.json");
        let packs_dir = tmp.0.join("buddy").join("packs");
        let heads_dir = tmp.0.join("buddy").join("heads");
        let external_pack = tmp.0.join("Robot Pack");
        write_sample_pack(&external_pack);

        let mut ctrl = BuddySettingsController::load(&cfg_path, &packs_dir, &heads_dir);
        assert_eq!(ctrl.packs.len(), 2);

        // Import custom pack -> copies into packs_dir and selects it
        let composed = ctrl
            .import_pack(&external_pack, &packs_dir, &heads_dir, &cfg_path)
            .expect("import valid pack");
        assert_eq!(composed.pack_id, "robot-pack");
        assert_eq!(ctrl.packs.len(), 3);
        assert!(packs_dir.join("robot-pack").join("manifest.json").is_file());

        // Save custom head for selected pack -> clears temporary full-res editor source from RAM
        let raw_photo = Bitmap::from_rgba(32, 32, [220, 40, 40, 255].repeat(32 * 32)).unwrap();
        ctrl.head_editor.source = Some(raw_photo.clone());
        let processed = process_head_crop(&raw_photo, &HeadCropState::default(), 64).unwrap();
        save_head_for_avatar(&heads_dir, "robot-pack", &processed).unwrap();
        ctrl.apply_saved_head(processed, &heads_dir, &cfg_path);
        assert!(ctrl.has_saved_photo);
        assert!(ctrl.head_editor.source.is_none());

        // Reload simulates restart: custom pack + saved head remain active
        let reloaded = BuddySettingsController::load(&cfg_path, &packs_dir, &heads_dir);
        assert_eq!(reloaded.config.selected_pack_id, "robot-pack");
        assert_eq!(reloaded.active_head.size(), (64, 64));
        assert!(reloaded.has_saved_photo);

        // Reset to default head switches to 256x256 default head and persists
        let mut ctrl = reloaded;
        ctrl.reset_to_default_head(&heads_dir, &cfg_path).unwrap();
        assert!(ctrl.config.use_default_head);
        assert_eq!(ctrl.active_head.size(), (256, 256));
        assert!(ctrl.has_saved_photo); // saved photo still on disk until removed

        // Remove photo deletes the custom PNG and reverts cleanly
        ctrl.remove_photo(&heads_dir, &cfg_path).unwrap();
        assert!(!ctrl.has_saved_photo);
        assert!(!heads_dir.join("robot-pack.png").exists());
        assert_eq!(ctrl.active_head.size(), (256, 256));
    }

    #[test]
    fn renders_reminder_buddy_settings_section_with_live_preview() {
        use cpui::{App, Context, Offscreen, Theme};

        struct SettingsHarness {
            ctrl: BuddySettingsController,
            packs_dir: PathBuf,
            heads_dir: PathBuf,
            cfg_path: PathBuf,
            last_effects: SettingsEffects,
        }

        impl App for SettingsHarness {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.column().fill().p(16).children(|ui| {
                    self.last_effects = self.ctrl.settings_ui(
                        ui,
                        &self.packs_dir,
                        &self.heads_dir,
                        &self.cfg_path,
                    );
                });
            }
        }

        let tmp = TempDir::new("settings_ui");
        let cfg_path = tmp.0.join("buddy").join("config.json");
        let packs_dir = tmp.0.join("buddy").join("packs");
        let heads_dir = tmp.0.join("buddy").join("heads");
        let ctrl = BuddySettingsController::load(&cfg_path, &packs_dir, &heads_dir);

        let mut app = SettingsHarness {
            ctrl,
            packs_dir,
            heads_dir,
            cfg_path,
            last_effects: SettingsEffects::default(),
        };
        let mut target = Offscreen::new(580.0, 560.0, 1.0).unwrap();
        let mut ctx = Context::new(Theme::light());
        let out = ctx.frame(&mut target, &mut app);
        assert!(out.drawn);

        let snap = target.snapshot();
        let mut rgba = Vec::with_capacity(snap.pixels.len() * 4);
        for &argb in &snap.pixels {
            rgba.extend_from_slice(&[
                ((argb >> 16) & 0xff) as u8,
                ((argb >> 8) & 0xff) as u8,
                (argb & 0xff) as u8,
                ((argb >> 24) & 0xff) as u8,
            ]);
        }
        let bmp = Bitmap::from_rgba(snap.width, snap.height, rgba).unwrap();
        let png = ClipboardImage::from_bitmap(&bmp).unwrap().into_png();
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("buddy-settings-render.png");
        fs::write(path, png).unwrap();
    }
}
