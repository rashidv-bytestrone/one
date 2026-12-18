use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use cpui::{Bitmap, ClipboardImage, FileDialog, FileDialogOutcome, Sizing, Ui};

use crate::buddy::buddy_heads_dir;
use crate::buddy::pack::{ANASWAR_PACK_ID, inspect_png_dims};

pub const DEFAULT_HEAD_SIZE: u32 = 256;
pub const MIN_HEAD_OUTPUT_SIZE: u32 = 16;
pub const MAX_HEAD_OUTPUT_SIZE: u32 = 512;
pub const MAX_INPUT_PHOTO_BYTES: usize = 15 * 1024 * 1024;
pub const MAX_INPUT_PHOTO_DIM: u32 = 4096;
pub const MIN_ZOOM: f32 = 1.0;
pub const MAX_ZOOM: f32 = 8.0;

const DEFAULT_HEAD_PNG: &[u8] = include_bytes!("../../assets/buddy/default-head.png");
const ANASWAR_HEAD_PNG: &[u8] = include_bytes!("../../assets/buddy/anaswar-head.png");

/// Readable error for decoding, cropping, resizing, or saving a head image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadError(pub String);

impl fmt::Display for HeadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for HeadError {}

/// Interactive square crop parameters in normalized image coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HeadCropState {
    pub zoom: f32,
    pub center_x: f32,
    pub center_y: f32,
}

impl Default for HeadCropState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            center_x: 0.5,
            center_y: 0.5,
        }
    }
}

impl HeadCropState {
    /// Clamps zoom to `1.0..=8.0` and keeps the square crop strictly inside `(img_w, img_h)`.
    pub fn clamp(&mut self, img_w: u32, img_h: u32) {
        if img_w == 0 || img_h == 0 {
            *self = Self::default();
            return;
        }
        if !self.zoom.is_finite() {
            self.zoom = MIN_ZOOM;
        }
        self.zoom = self.zoom.clamp(MIN_ZOOM, MAX_ZOOM);

        let w = img_w as f32;
        let h = img_h as f32;
        let side = self.crop_side(img_w, img_h);
        let half_x = (side * 0.5) / w;
        let half_y = (side * 0.5) / h;

        if !self.center_x.is_finite() {
            self.center_x = 0.5;
        }
        if !self.center_y.is_finite() {
            self.center_y = 0.5;
        }
        self.center_x = self.center_x.clamp(half_x, (1.0 - half_x).max(half_x));
        self.center_y = self.center_y.clamp(half_y, (1.0 - half_y).max(half_y));
    }

    pub fn set_zoom(&mut self, zoom: f32, img_w: u32, img_h: u32) {
        self.zoom = zoom;
        self.clamp(img_w, img_h);
    }

    /// Adjusts crop center from a pointer drag `(dx, dy)` in a `preview_side`-px square preview.
    pub fn drag_by_preview_delta(
        &mut self,
        dx_px: f32,
        dy_px: f32,
        preview_side: f32,
        img_w: u32,
        img_h: u32,
    ) {
        if preview_side <= 0.0 || img_w == 0 || img_h == 0 {
            return;
        }
        let side = self.crop_side(img_w, img_h);
        let scale = preview_side / side;
        self.center_x -= (dx_px / scale) / img_w as f32;
        self.center_y -= (dy_px / scale) / img_h as f32;
        self.clamp(img_w, img_h);
    }

    fn crop_side(&self, img_w: u32, img_h: u32) -> f32 {
        let base_side = (img_w as f32).min(img_h as f32);
        let z = if self.zoom.is_finite() {
            self.zoom.clamp(MIN_ZOOM, MAX_ZOOM)
        } else {
            MIN_ZOOM
        };
        (base_side / z).clamp(1.0, base_side)
    }

    /// Exact source square `(left, top, side)` in source image pixels.
    pub fn crop_rect(&self, img_w: u32, img_h: u32) -> (f32, f32, f32) {
        let mut clamped = *self;
        clamped.clamp(img_w, img_h);
        let side = clamped.crop_side(img_w, img_h);
        let w = img_w as f32;
        let h = img_h as f32;
        let left = (clamped.center_x * w - side * 0.5).clamp(0.0, (w - side).max(0.0));
        let top = (clamped.center_y * h - side * 0.5).clamp(0.0, (h - side).max(0.0));
        (left, top, side)
    }
}

/// Interactive CPUI editor state for choosing, zooming, dragging, and saving a user head photo.
pub struct HeadCropEditor {
    pub avatar_id: String,
    pub source_name: Option<String>,
    pub source: Option<Bitmap>,
    pub crop: HeadCropState,
    pub output_size: u32,
    pub preview: Option<Bitmap>,
    pub last_error: Option<String>,
    dragging: bool,
    last_pointer: Option<(f32, f32)>,
    last_preview_crop: Option<HeadCropState>,
    last_source_key: Option<(u32, u32)>,
}

/// Outcome returned by [`head_cropper_ui`] for the calling window.
#[derive(Debug, Clone)]
pub enum HeadEditorEvent {
    None,
    Saved { path: PathBuf, bitmap: Bitmap },
    ResetToDefault(Bitmap),
}

impl HeadCropEditor {
    pub fn new(avatar_id: impl Into<String>) -> Self {
        Self {
            avatar_id: avatar_id.into(),
            source_name: None,
            source: None,
            crop: HeadCropState::default(),
            output_size: DEFAULT_HEAD_SIZE,
            preview: None,
            last_error: None,
            dragging: false,
            last_pointer: None,
            last_preview_crop: None,
            last_source_key: None,
        }
    }

    pub fn load_file(&mut self, path: &Path) -> bool {
        match decode_photo_from_path(path) {
            Ok(bitmap) => {
                self.source_name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(ToOwned::to_owned);
                self.crop = HeadCropState::default();
                self.last_error = None;
                self.source = Some(bitmap);
                self.last_preview_crop = None;
                self.refresh_preview();
                true
            }
            Err(err) => {
                self.last_error = Some(err.to_string());
                false
            }
        }
    }

    pub fn clear_source(&mut self) {
        self.source = None;
        self.source_name = None;
        self.preview = None;
        self.crop = HeadCropState::default();
        self.last_preview_crop = None;
        self.last_error = None;
    }

    fn refresh_preview(&mut self) {
        let Some(source) = &self.source else {
            self.preview = None;
            return;
        };
        let dims = source.size();
        self.crop.clamp(dims.0, dims.1);
        if self.last_preview_crop == Some(self.crop)
            && self.last_source_key == Some(dims)
            && self.preview.is_some()
        {
            return;
        }
        match process_head_crop(source, &self.crop, 220) {
            Ok(bmp) => {
                self.preview = Some(bmp);
                self.last_preview_crop = Some(self.crop);
                self.last_source_key = Some(dims);
            }
            Err(err) => {
                self.last_error = Some(err.to_string());
            }
        }
    }
}

/// Renders the CPUI square cropper (file picker, drag to pan, zoom slider, circular preview, save).
pub fn head_cropper_ui(ui: &mut Ui<'_>, editor: &mut HeadCropEditor) -> HeadEditorEvent {
    const FILE_DIALOG_KEY: &str = "buddy-head-photo-picker";
    const PREVIEW_SIDE: f32 = 220.0;

    if let Some(outcome) = ui.file_dialog_outcome(FILE_DIALOG_KEY) {
        match outcome {
            FileDialogOutcome::Chosen(paths) => {
                if let Some(path) = paths.first().cloned() {
                    editor.load_file(&path);
                }
            }
            FileDialogOutcome::Cancelled => {}
            FileDialogOutcome::Unavailable => {
                editor.last_error = Some("System file dialog is unavailable".to_owned());
            }
            _ => {}
        }
    }

    let mut event = HeadEditorEvent::None;

    ui.column().gap(10).children(|ui| {
        ui.row().gap(8).items_center().children(|ui| {
            if ui.button("Choose PNG / JPEG...").clicked() {
                let dialog = FileDialog::open_file()
                    .filter("Images (PNG, JPEG)", &["png", "jpg", "jpeg"]);
                ui.show_file_dialog(FILE_DIALOG_KEY, dialog);
            }
            if ui.button("Use Default Head").outline().clicked() {
                match load_builtin_default_head() {
                    Ok(bmp) => {
                        editor.source = None;
                        editor.source_name = None;
                        editor.preview = None;
                        editor.last_error = None;
                        event = HeadEditorEvent::ResetToDefault(bmp);
                    }
                    Err(e) => editor.last_error = Some(e.to_string()),
                }
            }
        });

        if let Some(name) = &editor.source_name {
            ui.text(format_args!("Photo: {name} (original file untouched)"))
                .text_sm()
                .muted();
        }
        if let Some(err) = &editor.last_error {
            ui.text(err).text_sm();
        }

        editor.refresh_preview();

        if let (Some(source), Some(preview)) = (&editor.source, &editor.preview) {
            let (img_w, img_h) = source.size();
            let mut preview_response = None;
            ui.stack()
                .w(PREVIEW_SIDE)
                .h(PREVIEW_SIDE)
                .center()
                .rounded_full()
                .overflow_hidden()
                .bg_muted()
                .children(|ui| {
                    preview_response = Some(
                        ui.image(preview)
                            .size(PREVIEW_SIDE, PREVIEW_SIDE)
                            .response(),
                    );
                    ui.canvas(Sizing::FILL, Sizing::FILL)
                        .pointer_events_none()
                        .paint(|p| {
                            let (w, h) = p.size();
                            let r = w.min(h) * 0.5;
                            let stroke = p.theme().accent;
                            p.circle((w * 0.5, h * 0.5), r - 1.5, 2.0, stroke);
                        });
                });

            if let Some(preview_area) = preview_response {
                if preview_area.pressed() {
                    ui.grab(&preview_area);
                    let pointer = ui.pointer();
                    if editor.dragging
                        && let (Some((px, py)), Some((lx, ly))) = (pointer, editor.last_pointer)
                    {
                        editor.crop.drag_by_preview_delta(
                            px - lx,
                            py - ly,
                            PREVIEW_SIDE,
                            img_w,
                            img_h,
                        );
                    }
                    editor.dragging = true;
                    editor.last_pointer = pointer;
                } else {
                    editor.dragging = false;
                    editor.last_pointer = None;
                }
            }

            ui.text("Drag circle to frame head").text_sm().muted();

            let mut zoom = editor.crop.zoom;
            ui.row().gap(8).items_center().children(|ui| {
                ui.text(format_args!("Zoom {zoom:.1}x")).text_sm();
                if ui.slider(&mut zoom, MIN_ZOOM..=MAX_ZOOM).changed() {
                    editor.crop.set_zoom(zoom, img_w, img_h);
                }
            });

            ui.row().gap(8).children(|ui| {
                if ui.button("Center").outline().clicked() {
                    editor.crop = HeadCropState::default();
                    editor.crop.clamp(img_w, img_h);
                }
                if ui.button("Save Head").primary().clicked() {
                    let target_size = editor.output_size;
                    let avatar_id = editor.avatar_id.clone();
                    match process_head_crop(source, &editor.crop, target_size).and_then(|bmp| {
                        let path = save_head_for_avatar(&buddy_heads_dir(), &avatar_id, &bmp)?;
                        Ok((path, bmp))
                    }) {
                        Ok((path, bitmap)) => {
                            editor.last_error = None;
                            event = HeadEditorEvent::Saved { path, bitmap };
                        }
                        Err(err) => editor.last_error = Some(err.to_string()),
                    }
                }
            });
        }
    });

    event
}

/// Decodes the embedded default head PNG.
pub fn load_builtin_default_head() -> Result<Bitmap, HeadError> {
    Bitmap::from_png(DEFAULT_HEAD_PNG)
        .map_err(|e| HeadError(format!("cannot decode built-in default head: {e}")))
}

/// Returns true if a custom processed head PNG currently exists for `avatar_id`.
pub fn has_custom_head(heads_dir: &Path, avatar_id: &str) -> bool {
    let Ok(safe_id) = sanitize_avatar_id(avatar_id) else {
        return false;
    };
    heads_dir.join(format!("{safe_id}.png")).is_file()
}

/// Removes the saved custom head PNG for `avatar_id` if present. Returns `true` if a file was deleted.
pub fn remove_head_for_avatar(heads_dir: &Path, avatar_id: &str) -> Result<bool, HeadError> {
    let safe_id = sanitize_avatar_id(avatar_id)?;
    let path = heads_dir.join(format!("{safe_id}.png"));
    if !path.exists() {
        return Ok(false);
    }
    fs::remove_file(&path).map_err(|e| {
        HeadError(format!(
            "cannot remove saved head \"{}\": {e}",
            path.display()
        ))
    })?;
    Ok(true)
}

/// Loads the saved circular head PNG for `avatar_id` if present, or falls back to the built-in
/// avatar head (Anaswar for `casual-office`, default head otherwise).
pub fn load_or_default_head(heads_dir: &Path, avatar_id: &str) -> Result<Bitmap, HeadError> {
    let safe_id = sanitize_avatar_id(avatar_id)?;
    let path = heads_dir.join(format!("{safe_id}.png"));
    if path.is_file() {
        let bytes = fs::read(&path)
            .map_err(|e| HeadError(format!("cannot read saved head \"{}\": {e}", path.display())))?;
        if let Ok(bitmap) = Bitmap::from_png(&bytes) {
            return Ok(bitmap);
        }
    }
    if safe_id == ANASWAR_PACK_ID {
        return Bitmap::from_png(ANASWAR_HEAD_PNG)
            .map_err(|e| HeadError(format!("cannot decode built-in Anaswar head: {e}")));
    }
    load_builtin_default_head()
}

/// Decodes a user-selected PNG or JPEG photo without modifying or uploading the original file.
/// For JPEG files, parses and applies the EXIF orientation tag (`1..=8`) so camera photos stay upright.
pub fn decode_photo_from_path(path: &Path) -> Result<Bitmap, HeadError> {
    let meta = fs::metadata(path)
        .map_err(|e| HeadError(format!("cannot access photo \"{}\": {e}", path.display())))?;
    if !meta.is_file() {
        return Err(HeadError(format!("\"{}\" is not a file", path.display())));
    }
    if meta.len() > MAX_INPUT_PHOTO_BYTES as u64 {
        return Err(HeadError(format!(
            "photo is too large ({} bytes, max {MAX_INPUT_PHOTO_BYTES} bytes)",
            meta.len()
        )));
    }
    let bytes = fs::read(path)
        .map_err(|e| HeadError(format!("cannot read photo \"{}\": {e}", path.display())))?;
    decode_photo_bytes(&bytes, path)
}

/// Decodes PNG or JPEG bytes with dimension limits and JPEG EXIF orientation correction.
pub fn decode_photo_bytes(bytes: &[u8], path_hint: &Path) -> Result<Bitmap, HeadError> {
    if bytes.len() > MAX_INPUT_PHOTO_BYTES {
        return Err(HeadError(format!(
            "photo is too large ({} bytes, max {MAX_INPUT_PHOTO_BYTES} bytes)",
            bytes.len()
        )));
    }

    let has_png_magic = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    let has_jpeg_magic = bytes.starts_with(&[0xFF, 0xD8]);
    let ext = path_hint.extension().and_then(|e| e.to_str());
    let is_png = has_png_magic || (!has_jpeg_magic && ext.is_some_and(|e| e.eq_ignore_ascii_case("png")));
    let is_jpeg = has_jpeg_magic
        || (!has_png_magic
            && ext.is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg")));

    let bitmap = if is_png {
        if let Some((w, h)) = inspect_png_dims(bytes) {
            validate_decoded_dims(w, h)?;
        }
        Bitmap::from_png(bytes).map_err(|e| HeadError(format!("invalid PNG photo: {e}")))?
    } else if is_jpeg {
        if let Some((w, h)) = inspect_jpeg_dims(bytes) {
            validate_decoded_dims(w, h)?;
        }
        let raw = Bitmap::from_jpeg(bytes)
            .map_err(|e| HeadError(format!("invalid JPEG photo: {e}")))?;
        let (w, h) = raw.size();
        validate_decoded_dims(w, h)?;
        if let Some(orientation) = read_jpeg_exif_orientation(bytes) {
            apply_exif_orientation(&raw, orientation)
        } else {
            raw
        }
    } else {
        return Err(HeadError(
            "unsupported image format (please choose a PNG or JPEG photo)".to_owned(),
        ));
    };

    let (w, h) = bitmap.size();
    validate_decoded_dims(w, h)?;
    Ok(bitmap)
}

fn inspect_jpeg_dims(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut pos = 2;
    while pos + 3 < bytes.len() {
        while pos < bytes.len() && bytes[pos] != 0xFF {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        if matches!(marker, 0x00 | 0x01 | 0xD0..=0xD8) {
            continue;
        }
        if marker == 0xD9 || marker == 0xDA || pos + 1 >= bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[pos], bytes[pos + 1]]) as usize;
        if seg_len < 2 || pos + seg_len > bytes.len() {
            break;
        }
        let is_sof = matches!(
            marker,
            0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
        );
        if is_sof && seg_len >= 7 {
            let h = u16::from_be_bytes([bytes[pos + 3], bytes[pos + 4]]) as u32;
            let w = u16::from_be_bytes([bytes[pos + 5], bytes[pos + 6]]) as u32;
            return Some((w, h));
        }
        pos += seg_len;
    }
    None
}

fn validate_decoded_dims(w: u32, h: u32) -> Result<(), HeadError> {
    if w == 0 || h == 0 {
        return Err(HeadError("image has zero width or height".to_owned()));
    }
    if w > MAX_INPUT_PHOTO_DIM || h > MAX_INPUT_PHOTO_DIM {
        return Err(HeadError(format!(
            "photo dimensions {w}×{h} exceed max {MAX_INPUT_PHOTO_DIM}×{MAX_INPUT_PHOTO_DIM}"
        )));
    }
    Ok(())
}

/// Crops `source` according to `crop`, resizes to `target_size × target_size`, and applies a
/// smooth circular alpha mask with transparent corners.
pub fn process_head_crop(
    source: &Bitmap,
    crop: &HeadCropState,
    target_size: u32,
) -> Result<Bitmap, HeadError> {
    if !(MIN_HEAD_OUTPUT_SIZE..=MAX_HEAD_OUTPUT_SIZE).contains(&target_size) {
        return Err(HeadError(format!(
            "head size {target_size} must be between {MIN_HEAD_OUTPUT_SIZE} and {MAX_HEAD_OUTPUT_SIZE}"
        )));
    }
    let (src_w, src_h) = source.size();
    if src_w == 0 || src_h == 0 {
        return Err(HeadError("source image is empty".to_owned()));
    }

    let (crop_x, crop_y, crop_side) = crop.crop_rect(src_w, src_h);
    let mut out = vec![0_u8; (target_size as usize) * (target_size as usize) * 4];
    let src_rgba = source.rgba();
    let step = crop_side / target_size as f32;
    let radius = target_size as f32 * 0.5;

    for dy in 0..target_size {
        for dx in 0..target_size {
            let cx = dx as f32 + 0.5;
            let cy = dy as f32 + 0.5;
            let dist = ((cx - radius) * (cx - radius) + (cy - radius) * (cy - radius)).sqrt();
            let circle_cov = (radius - dist + 0.5).clamp(0.0, 1.0);
            let out_idx = ((dy * target_size + dx) * 4) as usize;
            if circle_cov <= 0.0 {
                continue;
            }

            let [r, g, b, a] = if step > 1.0 {
                sample_box_premultiplied(
                    src_rgba,
                    src_w,
                    src_h,
                    crop_x + dx as f32 * step,
                    crop_y + dy as f32 * step,
                    step,
                )
            } else {
                sample_bilinear_premultiplied(
                    src_rgba,
                    src_w,
                    src_h,
                    crop_x + (dx as f32 + 0.5) * step - 0.5,
                    crop_y + (dy as f32 + 0.5) * step - 0.5,
                )
            };

            let final_alpha = (a * circle_cov).round().clamp(0.0, 255.0) as u8;
            if final_alpha == 0 {
                continue;
            }
            out[out_idx] = r.round().clamp(0.0, 255.0) as u8;
            out[out_idx + 1] = g.round().clamp(0.0, 255.0) as u8;
            out[out_idx + 2] = b.round().clamp(0.0, 255.0) as u8;
            out[out_idx + 3] = final_alpha;
        }
    }

    Bitmap::from_rgba(target_size, target_size, out)
        .ok_or_else(|| HeadError("failed to construct cropped head bitmap".to_owned()))
}

/// Encodes `head` as PNG (via `cpui::ClipboardImage::from_bitmap`) and writes it atomically to
/// `<heads_dir>/<avatar_id>.png`.
pub fn save_head_for_avatar(
    heads_dir: &Path,
    avatar_id: &str,
    head: &Bitmap,
) -> Result<PathBuf, HeadError> {
    let safe_id = sanitize_avatar_id(avatar_id)?;
    fs::create_dir_all(heads_dir).map_err(|e| {
        HeadError(format!(
            "cannot create heads directory \"{}\": {e}",
            heads_dir.display()
        ))
    })?;

    let encoded = ClipboardImage::from_bitmap(head)
        .ok_or_else(|| HeadError("failed to encode processed head PNG".to_owned()))?;
    let dest = heads_dir.join(format!("{safe_id}.png"));
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = heads_dir.join(format!(".{safe_id}.{}.{}.tmp", std::process::id(), nonce));

    fs::write(&tmp, encoded.png())
        .map_err(|e| HeadError(format!("cannot write processed head PNG: {e}")))?;
    if let Err(err) = fs::rename(&tmp, &dest) {
        let _ = fs::remove_file(&tmp);
        return Err(HeadError(format!(
            "cannot save processed head to \"{}\": {err}",
            dest.display()
        )));
    }
    Ok(dest)
}

pub fn sanitize_avatar_id(avatar_id: &str) -> Result<String, HeadError> {
    let trimmed = avatar_id.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(HeadError(
            "avatar id must be 1..=64 characters".to_owned(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(HeadError(format!(
            "avatar id \"{trimmed}\" may contain only ASCII letters, digits, '-' or '_'"
        )));
    }
    Ok(trimmed.to_owned())
}

fn sample_box_premultiplied(
    rgba: &[u8],
    w: u32,
    h: u32,
    x0: f32,
    y0: f32,
    span: f32,
) -> [f32; 4] {
    let x1 = (x0 + span).min(w as f32);
    let y1 = (y0 + span).min(h as f32);
    let start_x = (x0.floor().max(0.0) as u32).min(w.saturating_sub(1));
    let end_x = (x1.ceil().max(0.0) as u32).min(w);
    let start_y = (y0.floor().max(0.0) as u32).min(h.saturating_sub(1));
    let end_y = (y1.ceil().max(0.0) as u32).min(h);

    let mut sum = [0.0_f32; 4];
    let mut total_area = 0.0_f32;

    for sy in start_y..end_y {
        let wy = (y1.min((sy + 1) as f32) - y0.max(sy as f32)).max(0.0);
        if wy <= 0.0 {
            continue;
        }
        let row_off = (sy * w) as usize;
        for sx in start_x..end_x {
            let wx = (x1.min((sx + 1) as f32) - x0.max(sx as f32)).max(0.0);
            let weight = wx * wy;
            if weight <= 0.0 {
                continue;
            }
            let idx = (row_off + sx as usize) * 4;
            let a = f32::from(rgba[idx + 3]);
            sum[0] += f32::from(rgba[idx]) * a * weight;
            sum[1] += f32::from(rgba[idx + 1]) * a * weight;
            sum[2] += f32::from(rgba[idx + 2]) * a * weight;
            sum[3] += a * weight;
            total_area += weight;
        }
    }

    if total_area <= 0.0 || sum[3] <= 0.0 {
        return [0.0; 4];
    }
    [
        sum[0] / sum[3],
        sum[1] / sum[3],
        sum[2] / sum[3],
        sum[3] / total_area,
    ]
}

fn sample_bilinear_premultiplied(rgba: &[u8], w: u32, h: u32, fx: f32, fy: f32) -> [f32; 4] {
    let x = fx.clamp(0.0, (w - 1) as f32);
    let y = fy.clamp(0.0, (h - 1) as f32);
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = x - x0 as f32;
    let ty = y - y0 as f32;

    let weights = [
        (x0, y0, (1.0 - tx) * (1.0 - ty)),
        (x1, y0, tx * (1.0 - ty)),
        (x0, y1, (1.0 - tx) * ty),
        (x1, y1, tx * ty),
    ];

    let mut sum = [0.0_f32; 4];
    for (sx, sy, weight) in weights {
        let idx = ((sy * w + sx) * 4) as usize;
        let a = f32::from(rgba[idx + 3]);
        sum[0] += f32::from(rgba[idx]) * a * weight;
        sum[1] += f32::from(rgba[idx + 1]) * a * weight;
        sum[2] += f32::from(rgba[idx + 2]) * a * weight;
        sum[3] += a * weight;
    }
    if sum[3] <= 0.0 {
        return [0.0; 4];
    }
    [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], sum[3]]
}

/// Parses EXIF Orientation (`0x0112`, values `1..=8`) from a JPEG file's APP1 `"Exif\0\0"` segment.
pub fn read_jpeg_exif_orientation(bytes: &[u8]) -> Option<u16> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;

        // EOI or SOS ends header scanning.
        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        // Standalone markers without length.
        if marker == 0x00 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            continue;
        }
        if i + 2 > bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        i += 2;
        if seg_len < 2 || i + seg_len - 2 > bytes.len() {
            break;
        }
        let payload = &bytes[i..i + seg_len - 2];
        i += seg_len - 2;

        if marker == 0xE1
            && payload.starts_with(b"Exif\0\0")
            && let Some(ori) = parse_tiff_orientation(&payload[6..])
        {
            return Some(ori);
        }
    }
    None
}

fn parse_tiff_orientation(tiff: &[u8]) -> Option<u16> {
    if tiff.len() < 8 {
        return None;
    }
    let little = match &tiff[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let read_u16 = |off: usize| -> Option<u16> {
        let slice = tiff.get(off..off + 2)?;
        Some(if little {
            u16::from_le_bytes([slice[0], slice[1]])
        } else {
            u16::from_be_bytes([slice[0], slice[1]])
        })
    };
    let read_u32 = |off: usize| -> Option<u32> {
        let slice = tiff.get(off..off + 4)?;
        Some(if little {
            u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]])
        } else {
            u32::from_be_bytes([slice[0], slice[1], slice[2], slice[3]])
        })
    };

    if read_u16(2)? != 42 {
        return None;
    }
    let ifd_offset = read_u32(4)? as usize;
    let count = read_u16(ifd_offset)? as usize;
    let entries_start = ifd_offset.checked_add(2)?;

    for idx in 0..count {
        let entry = entries_start.checked_add(idx * 12)?;
        if entry + 12 > tiff.len() {
            break;
        }
        let tag = read_u16(entry)?;
        let field_type = read_u16(entry + 2)?;
        let val_count = read_u32(entry + 4)?;
        if tag == 0x0112 && field_type == 3 && val_count >= 1 {
            let orientation = read_u16(entry + 8)?;
            if (1..=8).contains(&orientation) {
                return Some(orientation);
            }
        }
    }
    None
}

/// Applies EXIF orientation `1..=8` to a decoded `Bitmap`.
pub fn apply_exif_orientation(bitmap: &Bitmap, orientation: u16) -> Bitmap {
    let (w, h) = bitmap.size();
    if w == 0 || h == 0 || !(2..=8).contains(&orientation) {
        return bitmap.clone();
    }
    let src = bitmap.rgba();
    let (dst_w, dst_h) = if orientation >= 5 { (h, w) } else { (w, h) };
    let mut dst = vec![0_u8; (dst_w as usize) * (dst_h as usize) * 4];

    for dy in 0..dst_h {
        for dx in 0..dst_w {
            let (sx, sy) = match orientation {
                2 => (w - 1 - dx, dy),
                3 => (w - 1 - dx, h - 1 - dy),
                4 => (dx, h - 1 - dy),
                5 => (dy, dx),
                6 => (dy, h - 1 - dx),
                7 => (w - 1 - dy, h - 1 - dx),
                8 => (w - 1 - dy, dx),
                _ => (dx, dy),
            };
            let s_idx = ((sy * w + sx) * 4) as usize;
            let d_idx = ((dy * dst_w + dx) * 4) as usize;
            dst[d_idx..d_idx + 4].copy_from_slice(&src[s_idx..s_idx + 4]);
        }
    }

    Bitmap::from_rgba(dst_w, dst_h, dst).expect("rotated pixel dimensions match")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "onebytestrone_head_{prefix}_{}_{}",
                std::process::id(),
                nanos
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn pixel_at(bmp: &Bitmap, x: u32, y: u32) -> [u8; 4] {
        let (w, _) = bmp.size();
        let idx = ((y * w + x) * 4) as usize;
        let rgba = bmp.rgba();
        [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
    }

    #[test]
    fn loads_builtin_default_head() {
        let head = load_builtin_default_head().expect("built-in default head");
        assert_eq!(head.size(), (256, 256));
        assert_eq!(pixel_at(&head, 0, 0)[3], 0, "top-left corner must be transparent");
        assert_eq!(pixel_at(&head, 128, 128)[3], 255, "center must be opaque");
    }

    #[test]
    fn crop_drag_and_zoom_stay_clamped_inside_image() {
        let mut crop = HeadCropState::default();
        crop.set_zoom(2.0, 400, 200);
        assert_eq!(crop.crop_rect(400, 200), (150.0, 50.0, 100.0));

        // Drag far right/down -> clamps inside left/top edges without exposing out-of-bounds
        crop.drag_by_preview_delta(10_000.0, 10_000.0, 200.0, 400, 200);
        let (left, top, side) = crop.crop_rect(400, 200);
        assert_eq!((left, top, side), (0.0, 0.0, 100.0));

        // Drag far left/up -> clamps inside right/bottom edges
        crop.drag_by_preview_delta(-10_000.0, -10_000.0, 200.0, 400, 200);
        let (left, top, side) = crop.crop_rect(400, 200);
        assert_eq!((left, top, side), (300.0, 100.0, 100.0));
    }

    #[test]
    fn circular_mask_has_transparent_corners_and_resizes_accurately() {
        // Left half red, right half blue so panning selects color cleanly.
        let mut pixels = vec![0_u8; 64 * 32 * 4];
        for y in 0..32 {
            for x in 0..64 {
                let idx = (y * 64 + x) * 4;
                if x < 32 {
                    pixels[idx..idx + 4].copy_from_slice(&[240, 20, 20, 255]);
                } else {
                    pixels[idx..idx + 4].copy_from_slice(&[20, 60, 240, 255]);
                }
            }
        }
        let source = Bitmap::from_rgba(64, 32, pixels).unwrap();
        let crop = HeadCropState {
            zoom: 1.0,
            center_x: 0.25,
            center_y: 0.5,
        };
        let out = process_head_crop(&source, &crop, 64).expect("crop & resize");
        assert_eq!(out.size(), (64, 64));
        assert_eq!(pixel_at(&out, 0, 0)[3], 0);
        assert_eq!(pixel_at(&out, 63, 0)[3], 0);
        assert_eq!(pixel_at(&out, 0, 63)[3], 0);
        assert_eq!(pixel_at(&out, 63, 63)[3], 0);
        let center = pixel_at(&out, 32, 32);
        assert_eq!(center[3], 255);
        assert!(center[0] > 200 && center[2] < 40, "expected red crop, got {center:?}");
    }

    #[test]
    fn decodes_png_saves_by_avatar_id_without_touching_original() {
        let tmp = TempDir::new("save_head");
        let original_path = tmp.path().join("original.png");
        let heads_dir = tmp.path().join("heads");

        let source_bmp = Bitmap::from_rgba(32, 32, [40, 180, 90, 255].repeat(32 * 32)).unwrap();
        let orig_bytes = ClipboardImage::from_bitmap(&source_bmp).unwrap().into_png();
        fs::write(&original_path, &orig_bytes).unwrap();

        let decoded = decode_photo_from_path(&original_path).expect("decode PNG");
        let processed = process_head_crop(&decoded, &HeadCropState::default(), 64).unwrap();
        let saved_path = save_head_for_avatar(&heads_dir, "avatar_1", &processed).unwrap();
        assert_eq!(saved_path, heads_dir.join("avatar_1.png"));
        assert!(saved_path.is_file());

        // Original photo stays byte-for-byte identical.
        assert_eq!(fs::read(&original_path).unwrap(), orig_bytes);

        let reloaded = load_or_default_head(&heads_dir, "avatar_1").unwrap();
        assert_eq!(reloaded.size(), (64, 64));
        assert_eq!(pixel_at(&reloaded, 0, 0)[3], 0);
        assert_eq!(pixel_at(&reloaded, 32, 32), [40, 180, 90, 255]);
        assert!(has_custom_head(&heads_dir, "avatar_1"));

        // Removing saved photo reverts load_or_default_head cleanly to default 256x256 head
        assert!(remove_head_for_avatar(&heads_dir, "avatar_1").unwrap());
        assert!(!has_custom_head(&heads_dir, "avatar_1"));
        assert_eq!(
            load_or_default_head(&heads_dir, "avatar_1").unwrap().size(),
            (256, 256)
        );
    }

    #[test]
    fn rejects_invalid_avatar_ids_and_unsupported_files() {
        let tmp = TempDir::new("head_errors");
        let bad_file = tmp.path().join("notes.txt");
        fs::write(&bad_file, b"hello world").unwrap();
        assert!(decode_photo_from_path(&bad_file).is_err());

        let bmp = load_builtin_default_head().unwrap();
        assert!(save_head_for_avatar(tmp.path(), "../escape", &bmp).is_err());
        assert!(save_head_for_avatar(tmp.path(), "", &bmp).is_err());
    }

    #[test]
    fn decodes_real_jpeg_via_cpui_and_applies_crop() {
        const SAMPLE_JPEG: &[u8] = &[
            0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00,
            0x00, 0x48, 0x00, 0x48, 0x00, 0x00, 0xff, 0xe1, 0x00, 0x4c, 0x45, 0x78, 0x69, 0x66,
            0x00, 0x00, 0x4d, 0x4d, 0x00, 0x2a, 0x00, 0x00, 0x00, 0x08, 0x00, 0x01, 0x87, 0x69,
            0x00, 0x04, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x1a, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x03, 0xa0, 0x01, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00,
            0xa0, 0x02, 0x00, 0x04, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x10, 0xa0, 0x03,
            0x00, 0x04, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00,
            0xff, 0xed, 0x00, 0x38, 0x50, 0x68, 0x6f, 0x74, 0x6f, 0x73, 0x68, 0x6f, 0x70, 0x20,
            0x33, 0x2e, 0x30, 0x00, 0x38, 0x42, 0x49, 0x4d, 0x04, 0x04, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x38, 0x42, 0x49, 0x4d, 0x04, 0x25, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10,
            0xd4, 0x1d, 0x8c, 0xd9, 0x8f, 0x00, 0xb2, 0x04, 0xe9, 0x80, 0x09, 0x98, 0xec, 0xf8,
            0x42, 0x7e, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x10, 0x03, 0x01, 0x22,
            0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xff, 0xc4, 0x00, 0x1f, 0x00, 0x00, 0x01,
            0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4,
            0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05, 0x04,
            0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
            0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1,
            0x08, 0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82,
            0x09, 0x0a, 0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34,
            0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a,
            0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
            0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86,
            0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2,
            0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
            0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3,
            0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7,
            0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff,
            0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01,
            0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07,
            0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00, 0x02, 0x01, 0x02, 0x04,
            0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00, 0x01, 0x02,
            0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13,
            0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52,
            0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18,
            0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43,
            0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59,
            0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77,
            0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93,
            0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8,
            0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4,
            0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9,
            0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2, 0xf3, 0xf4, 0xf5,
            0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x02, 0x02, 0x02, 0x02,
            0x02, 0x02, 0x03, 0x02, 0x02, 0x03, 0x05, 0x03, 0x03, 0x03, 0x05, 0x06, 0x05, 0x05,
            0x05, 0x05, 0x06, 0x08, 0x06, 0x06, 0x06, 0x06, 0x06, 0x08, 0x0a, 0x08, 0x08, 0x08,
            0x08, 0x08, 0x08, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0c, 0x0c, 0x0c,
            0x0c, 0x0c, 0x0c, 0x0e, 0x0e, 0x0e, 0x0e, 0x0e, 0x0f, 0x0f, 0x0f, 0x0f, 0x0f, 0x0f,
            0x0f, 0x0f, 0x0f, 0x0f, 0xff, 0xdb, 0x00, 0x43, 0x01, 0x02, 0x02, 0x02, 0x04, 0x04,
            0x04, 0x07, 0x04, 0x04, 0x07, 0x10, 0x0b, 0x09, 0x0b, 0x10, 0x10, 0x10, 0x10, 0x10,
            0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
            0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
            0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x10,
            0x10, 0x10, 0x10, 0xff, 0xdd, 0x00, 0x04, 0x00, 0x01, 0xff, 0xda, 0x00, 0x0c, 0x03,
            0x01, 0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0xe6, 0xe8, 0xa2, 0x8a, 0xf8,
            0xb3, 0xf8, 0x5c, 0xff, 0xd9,
        ];
        let bmp = decode_photo_bytes(SAMPLE_JPEG, Path::new("sample.jpg"))
            .expect("decode JPEG via cpui jpeg feature");
        assert_eq!(bmp.size(), (16, 16));
        let cropped = process_head_crop(&bmp, &HeadCropState::default(), 32).unwrap();
        assert_eq!(cropped.size(), (32, 32));
        assert_eq!(pixel_at(&cropped, 0, 0)[3], 0);
        let center = pixel_at(&cropped, 16, 16);
        assert_eq!(center[3], 255);
        assert!(center[1] > center[0] && center[1] > center[2], "expected green JPEG center, got {center:?}");
    }

    #[test]
    fn parses_jpeg_exif_orientation_and_rotates_pixels() {
        // Minimal JPEG SOI + APP1 ("Exif\0\0" + little-endian TIFF with Orientation = 6) + EOI
        let mut jpeg_exif = vec![0xFF, 0xD8, 0xFF, 0xE1];
        let mut payload = Vec::new();
        payload.extend_from_slice(b"Exif\0\0");
        payload.extend_from_slice(b"II"); // Little endian
        payload.extend_from_slice(&42_u16.to_le_bytes());
        payload.extend_from_slice(&8_u32.to_le_bytes()); // IFD0 at 8
        payload.extend_from_slice(&1_u16.to_le_bytes()); // 1 entry
        payload.extend_from_slice(&0x0112_u16.to_le_bytes()); // Orientation tag
        payload.extend_from_slice(&3_u16.to_le_bytes()); // SHORT
        payload.extend_from_slice(&1_u32.to_le_bytes()); // count = 1
        payload.extend_from_slice(&6_u16.to_le_bytes()); // 90 deg CW
        payload.extend_from_slice(&0_u16.to_le_bytes());
        payload.extend_from_slice(&0_u32.to_le_bytes()); // next IFD
        let seg_len = (payload.len() + 2) as u16;
        jpeg_exif.extend_from_slice(&seg_len.to_be_bytes());
        jpeg_exif.extend_from_slice(&payload);
        jpeg_exif.extend_from_slice(&[0xFF, 0xD9]);

        assert_eq!(read_jpeg_exif_orientation(&jpeg_exif), Some(6));

        // 2x1 source: [(255,0,0), (0,0,255)] rotated 90 deg CW -> 1x2: [(255,0,0); (0,0,255)]
        let bmp = Bitmap::from_rgba(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        let rotated = apply_exif_orientation(&bmp, 6);
        assert_eq!(rotated.size(), (1, 2));
        assert_eq!(pixel_at(&rotated, 0, 0), [255, 0, 0, 255]);
        assert_eq!(pixel_at(&rotated, 0, 1), [0, 0, 255, 255]);
    }

    #[test]
    fn corrupt_and_oversized_photos_return_clean_errors_without_panicking() {
        // Corrupt/truncated PNG & JPEG bytes
        assert!(decode_photo_bytes(b"\x89PNG\r\n\x1a\ntruncated", Path::new("bad.png")).is_err());
        assert!(decode_photo_bytes(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00], Path::new("bad.jpg")).is_err());
        assert!(decode_photo_bytes(b"corrupt data", Path::new("fake.jpg")).is_err());

        // Oversized byte length (> MAX_INPUT_PHOTO_BYTES)
        let too_large = vec![0_u8; MAX_INPUT_PHOTO_BYTES + 1];
        assert!(decode_photo_bytes(&too_large, Path::new("huge.png")).is_err());

        // Oversized PNG header (> 4096x4096) rejected before allocating full pixel buffer
        let mut huge_png = vec![
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, // PNG signature
            0x00, 0x00, 0x00, 0x0D, // IHDR length
            b'I', b'H', b'D', b'R',
        ];
        huge_png.extend_from_slice(&5000_u32.to_be_bytes());
        huge_png.extend_from_slice(&5000_u32.to_be_bytes());
        huge_png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        assert!(decode_photo_bytes(&huge_png, Path::new("huge_hdr.png")).is_err());

        // Oversized JPEG SOF0 header (> 4096x4096) rejected cleanly
        let mut huge_jpeg = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08];
        huge_jpeg.extend_from_slice(&5000_u16.to_be_bytes());
        huge_jpeg.extend_from_slice(&5000_u16.to_be_bytes());
        huge_jpeg.extend_from_slice(&[3, 1, 0x11, 0, 2, 0x11, 1, 3, 0x11, 1, 0xFF, 0xD9]);
        assert!(decode_photo_bytes(&huge_jpeg, Path::new("huge_hdr.jpg")).is_err());
    }
}
