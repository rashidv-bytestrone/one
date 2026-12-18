pub mod compose;
pub mod head;
pub mod overlay;
pub mod pack;
pub mod schedule;
pub mod settings;

use std::path::PathBuf;

use cpui::{App, Bitmap, Options, Style, Ui};

use crate::buddy::compose::{AnimState, ComposedAvatar};
use crate::buddy::head::{HeadCropEditor, HeadEditorEvent};
use crate::buddy::pack::BodyPack;
use crate::config::project_dirs;

/// Base directory inside OneApp's app data directory for all buddy assets and state.
pub fn buddy_dir() -> PathBuf {
    if let Some(dirs) = project_dirs() {
        dirs.data_local_dir().join("buddy")
    } else {
        PathBuf::from(".onebytestrone-buddy")
    }
}

/// Directory storing user-added body packs (`buddy/packs/<pack-id>/`).
pub fn buddy_packs_dir() -> PathBuf {
    buddy_dir().join("packs")
}

/// Directory storing processed circular user heads (`buddy/heads/<avatar-id>.png`).
pub fn buddy_heads_dir() -> PathBuf {
    buddy_dir().join("heads")
}

/// Path to persisted buddy scheduler state (`buddy/schedule.json`).
pub fn buddy_schedule_path() -> PathBuf {
    buddy_dir().join("schedule.json")
}

/// Path to persisted buddy settings (`buddy/config.json`).
pub fn buddy_config_path() -> PathBuf {
    buddy_dir().join("config.json")
}

/// Loads the built-in default body pack composed with either the saved user head or default head.
pub fn load_default_composed_avatar() -> Result<ComposedAvatar, String> {
    let pack = pack::load_builtin_default_pack().map_err(|e| e.to_string())?;
    let head = head::load_or_default_head(&buddy_heads_dir(), &pack.id)
        .map_err(|e| e.to_string())?;
    Ok(ComposedAvatar::from_pack_and_head(&pack, &head))
}

/// Generates a 64x64 black+alpha template icon for macOS menu bar tray rendering.
pub fn tray_template_icon() -> Bitmap {
    let size = 64_u32;
    let mut rgba = vec![0_u8; (size * size * 4) as usize];
    let center = 32.0_f32;

    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let head_d = ((px - center).powi(2) + (py - 23.0).powi(2)).sqrt();
            let body_d = (((px - center) / 15.0).powi(2) + ((py - 45.0) / 11.0).powi(2)).sqrt();

            let head_cov = (12.0 - head_d + 0.5).clamp(0.0, 1.0);
            let body_cov = ((1.0 - body_d) * 12.0 + 0.5).clamp(0.0, 1.0);
            let alpha = head_cov.max(if py >= 34.0 { body_cov } else { 0.0 });
            if alpha > 0.0 {
                let idx = ((y * size + x) * 4) as usize;
                rgba[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    Bitmap::from_rgba(size, size, rgba).expect("64x64 template tray icon")
}

struct BuddyPreviewApp {
    packs: Vec<BodyPack>,
    pack_errors: Vec<String>,
    selected_pack: usize,
    composed: ComposedAvatar,
    editor: HeadCropEditor,
    anim: AnimState,
    facing_left: bool,
    status: String,
}

impl BuddyPreviewApp {
    fn new() -> Result<Self, String> {
        let default_pack = pack::load_builtin_default_pack().map_err(|e| e.to_string())?;
        let scan = pack::scan_custom_packs(&buddy_packs_dir());
        let mut packs = vec![default_pack];
        packs.extend(scan.packs);
        let pack_errors = scan
            .errors
            .into_iter()
            .map(|(_, err)| err.to_string())
            .collect();

        let head = head::load_or_default_head(&buddy_heads_dir(), &packs[0].id)
            .map_err(|e| e.to_string())?;
        let composed = ComposedAvatar::from_pack_and_head(&packs[0], &head);
        let editor = HeadCropEditor::new(packs[0].id.clone());
        Ok(Self {
            packs,
            pack_errors,
            selected_pack: 0,
            composed,
            editor,
            anim: AnimState::Walk,
            facing_left: false,
            status: "Showing default head (or saved custom head)".to_owned(),
        })
    }

    fn select_pack(&mut self, index: usize) {
        if index >= self.packs.len() {
            return;
        }
        self.selected_pack = index;
        let pack = &self.packs[index];
        self.editor.avatar_id = pack.id.clone();
        if let Ok(head) = head::load_or_default_head(&buddy_heads_dir(), &pack.id) {
            self.composed = ComposedAvatar::from_pack_and_head(pack, &head);
        }
    }
}

impl App for BuddyPreviewApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let elapsed = ui.elapsed().as_secs_f32();
        let (frame_idx, _) = self
            .composed
            .frame_for_elapsed(self.anim, elapsed, self.facing_left);
        ui.request_repaint();

        let pack_name = self.packs[self.selected_pack].name.clone();
        let pack_count = self.packs.len();

        ui.container(Style::row().p(20).gap(24).w_fill().h_fill())
            .children(|ui| {
                ui.column().gap(12).w(280).children(|ui| {
                    ui.heading("Walk Cycle Preview");
                    ui.text(format_args!(
                        "{} ({}) • {} fps • composed in {:.1} ms",
                        pack_name,
                        self.composed.pack_id,
                        self.composed.fps,
                        self.composed.compose_time_ms
                    ))
                    .text_sm()
                    .muted();

                    ui.row().p(16).center().bg_muted().rounded_lg().children(|ui| {
                        self.composed
                            .draw_frame(ui, self.anim, frame_idx, 128.0, self.facing_left);
                    });

                    ui.row().gap(8).children(|ui| {
                        let next_label = match self.anim {
                            AnimState::Walk => "Switch to Idle",
                            AnimState::Idle => "Switch to Walk",
                        };
                        if ui.button(next_label).outline().clicked() {
                            self.anim = match self.anim {
                                AnimState::Walk => AnimState::Idle,
                                AnimState::Idle => AnimState::Walk,
                            };
                        }
                        if ui.button(if self.facing_left { "Face Right" } else { "Face Left" })
                            .outline()
                            .clicked()
                        {
                            self.facing_left = !self.facing_left;
                        }
                    });
                    if pack_count > 1 && ui.button("Next Body Pack").outline().clicked() {
                        let next = (self.selected_pack + 1) % pack_count;
                        self.select_pack(next);
                    }
                    for err in &self.pack_errors {
                        ui.text(err).text_sm();
                    }
                    ui.text(&self.status).text_sm().muted();
                });

                ui.column().gap(10).w_fill().children(|ui| {
                    ui.heading("Custom Head Photo");
                    match head::head_cropper_ui(ui, &mut self.editor) {
                        HeadEditorEvent::None => {}
                        HeadEditorEvent::Saved { path, bitmap } => {
                            let pack = &self.packs[self.selected_pack];
                            self.composed = ComposedAvatar::from_pack_and_head(pack, &bitmap);
                            self.status = format!("Saved cropped head to {}", path.display());
                        }
                        HeadEditorEvent::ResetToDefault(bitmap) => {
                            let pack = &self.packs[self.selected_pack];
                            self.composed = ComposedAvatar::from_pack_and_head(pack, &bitmap);
                            self.status = "Reset to built-in default head".to_owned();
                        }
                    }
                });
            });
    }
}

/// Launches a standalone preview window showing the animated walk cycle and interactive head cropper.
pub fn run_preview() -> Result<(), String> {
    let app = BuddyPreviewApp::new()?;
    let options = Options::new("OneApp — Buddy Walk & Crop Preview")
        .size(720, 480)
        .min_size(640, 420)
        .centered();
    cpui::run(options, app).map_err(|e| e.to_string())
}

