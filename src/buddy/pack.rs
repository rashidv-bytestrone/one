use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use cpui::Bitmap;
use serde::Deserialize;

pub const DEFAULT_PACK_ID: &str = "default";
pub const ANASWAR_PACK_ID: &str = "casual-office";

pub const MAX_MANIFEST_BYTES: usize = 64 * 1024;
pub const MAX_NAME_CHARS: usize = 64;
pub const MIN_FRAMES_PER_ANIM: usize = 1;
pub const MAX_FRAMES_PER_ANIM: usize = 16;
pub const MAX_TOTAL_FRAMES: usize = 32;
pub const MIN_FPS: f32 = 1.0;
pub const MAX_FPS: f32 = 30.0;
pub const MAX_FRAME_PNG_BYTES: usize = 2 * 1024 * 1024;
pub const MIN_FRAME_DIM: u32 = 32;
pub const MAX_FRAME_DIM: u32 = 512;
pub const MIN_HEAD_SIZE: f32 = 8.0;
pub const MAX_ROTATION_DEG: f32 = 180.0;

const DEFAULT_MANIFEST_JSON: &[u8] =
    include_bytes!("../../assets/buddy/default-body/manifest.json");
const DEFAULT_FRAME_FILES: &[(&str, &[u8])] = &[
    (
        "idle_0.png",
        include_bytes!("../../assets/buddy/default-body/idle_0.png"),
    ),
    (
        "idle_1.png",
        include_bytes!("../../assets/buddy/default-body/idle_1.png"),
    ),
    (
        "idle_2.png",
        include_bytes!("../../assets/buddy/default-body/idle_2.png"),
    ),
    (
        "idle_3.png",
        include_bytes!("../../assets/buddy/default-body/idle_3.png"),
    ),
    (
        "idle_4.png",
        include_bytes!("../../assets/buddy/default-body/idle_4.png"),
    ),
    (
        "idle_5.png",
        include_bytes!("../../assets/buddy/default-body/idle_5.png"),
    ),
    (
        "idle_6.png",
        include_bytes!("../../assets/buddy/default-body/idle_6.png"),
    ),
    (
        "idle_7.png",
        include_bytes!("../../assets/buddy/default-body/idle_7.png"),
    ),
    (
        "idle_8.png",
        include_bytes!("../../assets/buddy/default-body/idle_8.png"),
    ),
    (
        "idle_9.png",
        include_bytes!("../../assets/buddy/default-body/idle_9.png"),
    ),
    (
        "idle_10.png",
        include_bytes!("../../assets/buddy/default-body/idle_10.png"),
    ),
    (
        "idle_11.png",
        include_bytes!("../../assets/buddy/default-body/idle_11.png"),
    ),
    (
        "idle_12.png",
        include_bytes!("../../assets/buddy/default-body/idle_12.png"),
    ),
    (
        "idle_13.png",
        include_bytes!("../../assets/buddy/default-body/idle_13.png"),
    ),
    (
        "idle_14.png",
        include_bytes!("../../assets/buddy/default-body/idle_14.png"),
    ),
    (
        "idle_15.png",
        include_bytes!("../../assets/buddy/default-body/idle_15.png"),
    ),
    (
        "walk_0.png",
        include_bytes!("../../assets/buddy/default-body/walk_0.png"),
    ),
    (
        "walk_1.png",
        include_bytes!("../../assets/buddy/default-body/walk_1.png"),
    ),
    (
        "walk_2.png",
        include_bytes!("../../assets/buddy/default-body/walk_2.png"),
    ),
    (
        "walk_3.png",
        include_bytes!("../../assets/buddy/default-body/walk_3.png"),
    ),
    (
        "walk_4.png",
        include_bytes!("../../assets/buddy/default-body/walk_4.png"),
    ),
    (
        "walk_5.png",
        include_bytes!("../../assets/buddy/default-body/walk_5.png"),
    ),
    (
        "walk_6.png",
        include_bytes!("../../assets/buddy/default-body/walk_6.png"),
    ),
    (
        "walk_7.png",
        include_bytes!("../../assets/buddy/default-body/walk_7.png"),
    ),
    (
        "walk_8.png",
        include_bytes!("../../assets/buddy/default-body/walk_8.png"),
    ),
    (
        "walk_9.png",
        include_bytes!("../../assets/buddy/default-body/walk_9.png"),
    ),
    (
        "walk_10.png",
        include_bytes!("../../assets/buddy/default-body/walk_10.png"),
    ),
    (
        "walk_11.png",
        include_bytes!("../../assets/buddy/default-body/walk_11.png"),
    ),
    (
        "walk_12.png",
        include_bytes!("../../assets/buddy/default-body/walk_12.png"),
    ),
    (
        "walk_13.png",
        include_bytes!("../../assets/buddy/default-body/walk_13.png"),
    ),
    (
        "walk_14.png",
        include_bytes!("../../assets/buddy/default-body/walk_14.png"),
    ),
    (
        "walk_15.png",
        include_bytes!("../../assets/buddy/default-body/walk_15.png"),
    ),
];

const ANASWAR_MANIFEST_JSON: &[u8] =
    include_bytes!("../../assets/buddy/anaswar-body/manifest.json");
const ANASWAR_FRAME_FILES: &[(&str, &[u8])] = &[
    (
        "idle_0.png",
        include_bytes!("../../assets/buddy/anaswar-body/idle_0.png"),
    ),
    (
        "idle_1.png",
        include_bytes!("../../assets/buddy/anaswar-body/idle_1.png"),
    ),
    (
        "walk_0.png",
        include_bytes!("../../assets/buddy/anaswar-body/walk_0.png"),
    ),
    (
        "walk_1.png",
        include_bytes!("../../assets/buddy/anaswar-body/walk_1.png"),
    ),
    (
        "walk_2.png",
        include_bytes!("../../assets/buddy/anaswar-body/walk_2.png"),
    ),
    (
        "walk_3.png",
        include_bytes!("../../assets/buddy/anaswar-body/walk_3.png"),
    ),
    (
        "walk_4.png",
        include_bytes!("../../assets/buddy/anaswar-body/walk_4.png"),
    ),
    (
        "walk_5.png",
        include_bytes!("../../assets/buddy/anaswar-body/walk_5.png"),
    ),
];

/// Head placement anchor in body-frame pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadAnchor {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    #[serde(default)]
    pub rotation: f32,
    #[serde(default)]
    pub bob: f32,
}

/// Single frame entry inside `manifest.json`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameManifest {
    pub file: String,
    pub head: HeadAnchor,
}

/// Approved `manifest.json` schema for a body pack.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyManifest {
    pub name: String,
    pub fps: f32,
    pub idle: Vec<FrameManifest>,
    pub walk: Vec<FrameManifest>,
}

/// Validated body frame with decoded RGBA `Bitmap` and head anchor.
#[derive(Debug, Clone)]
pub struct BodyFrame {
    pub bitmap: Bitmap,
    pub head: HeadAnchor,
}

/// Validated body pack ready for avatar composition.
#[derive(Debug, Clone)]
pub struct BodyPack {
    pub id: String,
    pub name: String,
    pub fps: f32,
    pub frame_size: (u32, u32),
    pub idle: Vec<BodyFrame>,
    pub walk: Vec<BodyFrame>,
}

/// Lists every valid pack (`default` built-in first, then valid packs in `packs_dir`) alongside
/// readable per-pack errors for any invalid custom packs.
pub fn load_all_packs(packs_dir: &Path) -> PackScanResult {
    let mut result = scan_custom_packs(packs_dir);
    if let Ok(anaswar_pack) = load_builtin_anaswar_pack()
        && !result.packs.iter().any(|p| p.id == ANASWAR_PACK_ID)
    {
        result.packs.insert(0, anaswar_pack);
    }
    if let Ok(default_pack) = load_builtin_default_pack() {
        result.packs.insert(0, default_pack);
    }
    result
}

/// Reads `(width, height)` directly from a PNG `IHDR` header before decoding pixel data.
pub(crate) fn inspect_png_dims(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() >= 24
        && bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        && &bytes[12..16] == b"IHDR"
    {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        Some((w, h))
    } else {
        None
    }
}

/// Validates a user-selected folder and copies `manifest.json` and its PNG frames into `packs_dir`.
/// Never writes partial/broken files into `packs_dir` if validation fails.
pub fn import_pack_from_dir(src_dir: &Path, packs_dir: &Path) -> Result<BodyPack, PackError> {
    let src_canonical = fs::canonicalize(src_dir).map_err(|e| {
        PackError::new(
            "<import>",
            format!("cannot access folder \"{}\": {e}", src_dir.display()),
        )
    })?;
    let base_name = src_canonical
        .file_name()
        .and_then(|s| s.to_str())
        .map(sanitize_pack_folder_name)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "custom-pack".to_owned());

    // Validate before copying anything into app data!
    let validated = load_pack_from_dir_with_id(&src_canonical, &base_name)?;

    fs::create_dir_all(packs_dir).map_err(|e| {
        PackError::new(
            &base_name,
            format!("cannot create packs folder \"{}\": {e}", packs_dir.display()),
        )
    })?;
    let packs_canonical = fs::canonicalize(packs_dir).unwrap_or_else(|_| packs_dir.to_path_buf());

    // If user selected a folder already inside `packs_dir`, reload it in place.
    if src_canonical.parent() == Some(packs_canonical.as_path()) {
        return Ok(validated);
    }

    let mut target_id = base_name.clone();
    if target_id == DEFAULT_PACK_ID {
        target_id = "custom-default".to_owned();
    }
    let mut suffix = 2_usize;
    while packs_canonical.join(&target_id).exists() {
        target_id = format!("{base_name}-{suffix}");
        suffix += 1;
    }

    let manifest_bytes = fs::read(src_canonical.join("manifest.json"))
        .map_err(|e| PackError::new(&target_id, format!("cannot read manifest.json: {e}")))?;
    let manifest: BodyManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| PackError::new(&target_id, format!("invalid manifest.json: {e}")))?;

    let staging = packs_canonical.join(format!(".{target_id}.{}.tmp", std::process::id()));
    let _ = fs::remove_dir_all(&staging);
    if let Err(e) = fs::create_dir_all(&staging) {
        return Err(PackError::new(
            &target_id,
            format!("cannot create staging directory: {e}"),
        ));
    }

    let copy_result: Result<(), PackError> = (|| {
        fs::write(staging.join("manifest.json"), &manifest_bytes).map_err(|e| {
            PackError::new(&target_id, format!("cannot copy manifest.json: {e}"))
        })?;
        for entry in manifest.idle.iter().chain(manifest.walk.iter()) {
            let src_file = resolve_safe_png_path(&src_canonical, &entry.file)
                .map_err(|reason| PackError::new(&target_id, reason))?;
            let rel_path = Path::new(&entry.file);
            let dst_file = staging.join(rel_path);
            if let Some(parent) = dst_file.parent() {
                fs::create_dir_all(parent).map_err(|e| {
                    PackError::new(&target_id, format!("cannot create frame subfolder: {e}"))
                })?;
            }
            fs::copy(&src_file, &dst_file).map_err(|e| {
                PackError::new(
                    &target_id,
                    format!("cannot copy frame \"{}\": {e}", entry.file),
                )
            })?;
        }
        Ok(())
    })();

    if let Err(err) = copy_result {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }

    let final_dir = packs_canonical.join(&target_id);
    if let Err(err) = fs::rename(&staging, &final_dir) {
        let _ = fs::remove_dir_all(&staging);
        return Err(PackError::new(
            &target_id,
            format!("cannot install body pack into app data: {err}"),
        ));
    }

    load_pack_from_dir(&final_dir)
}

fn sanitize_pack_folder_name(raw: &str) -> String {
    raw.trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_owned()
}

/// Result of scanning a custom packs directory.
#[derive(Debug, Default)]
pub struct PackScanResult {
    pub packs: Vec<BodyPack>,
    pub errors: Vec<(String, PackError)>,
}

/// Readable validation or I/O error returned when loading a body pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackError {
    pub pack_id: String,
    pub message: String,
}

impl PackError {
    fn new(pack_id: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            pack_id: pack_id.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pack \"{}\": {}", self.pack_id, self.message)
    }
}

impl std::error::Error for PackError {}

/// Loads and validates an embedded body pack from compile-time manifest and PNG bytes.
fn load_embedded_pack(
    pack_id: &str,
    manifest_json: &[u8],
    frame_files: &[(&str, &[u8])],
) -> Result<BodyPack, PackError> {
    let manifest: BodyManifest = serde_json::from_slice(manifest_json)
        .map_err(|e| PackError::new(pack_id, format!("invalid built-in manifest: {e}")))?;

    let mut embedded = HashMap::with_capacity(frame_files.len());
    for &(name, bytes) in frame_files {
        embedded.insert(name, bytes);
    }

    build_validated_pack(pack_id, &manifest, |file| {
        let bytes = embedded
            .get(file)
            .copied()
            .ok_or_else(|| format!("missing built-in frame \"{file}\""))?;
        if bytes.len() > MAX_FRAME_PNG_BYTES {
            return Err(format!(
                "frame \"{file}\" is {} bytes (max {MAX_FRAME_PNG_BYTES})",
                bytes.len()
            ));
        }
        Bitmap::from_png(bytes).map_err(|e| format!("failed to decode \"{file}\": {e}"))
    })
}

/// Loads and validates the built-in default headless body pack embedded in the binary.
pub fn load_builtin_default_pack() -> Result<BodyPack, PackError> {
    load_embedded_pack(DEFAULT_PACK_ID, DEFAULT_MANIFEST_JSON, DEFAULT_FRAME_FILES)
}

/// Loads and validates the built-in Anaswar body pack embedded in the binary.
pub fn load_builtin_anaswar_pack() -> Result<BodyPack, PackError> {
    load_embedded_pack(ANASWAR_PACK_ID, ANASWAR_MANIFEST_JSON, ANASWAR_FRAME_FILES)
}

/// Loads and validates a user body pack from `<pack_dir>/manifest.json` and its PNG frames.
pub fn load_pack_from_dir(pack_dir: &Path) -> Result<BodyPack, PackError> {
    let pack_id = pack_dir
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| PackError::new("<unknown>", "pack directory has an invalid name"))?
        .to_owned();

    if pack_id == DEFAULT_PACK_ID {
        return Err(PackError::new(
            &pack_id,
            "folder name \"default\" is reserved for the built-in body pack",
        ));
    }

    load_pack_from_dir_with_id(pack_dir, &pack_id)
}

fn load_pack_from_dir_with_id(pack_dir: &Path, pack_id: &str) -> Result<BodyPack, PackError> {
    let canonical_root = fs::canonicalize(pack_dir).map_err(|e| {
        PackError::new(
            pack_id,
            format!("cannot access pack directory \"{}\": {e}", pack_dir.display()),
        )
    })?;
    if !canonical_root.is_dir() {
        return Err(PackError::new(pack_id, "pack path is not a directory"));
    }

    let manifest_path = canonical_root.join("manifest.json");
    let manifest_meta = fs::metadata(&manifest_path)
        .map_err(|_| PackError::new(pack_id, "missing manifest.json"))?;
    if !manifest_meta.is_file() {
        return Err(PackError::new(pack_id, "manifest.json is not a regular file"));
    }
    if manifest_meta.len() > MAX_MANIFEST_BYTES as u64 {
        return Err(PackError::new(
            pack_id,
            format!(
                "manifest.json is {} bytes (max {MAX_MANIFEST_BYTES} bytes)",
                manifest_meta.len()
            ),
        ));
    }

    let manifest_bytes = fs::read(&manifest_path)
        .map_err(|e| PackError::new(pack_id, format!("cannot read manifest.json: {e}")))?;
    if manifest_bytes.len() > MAX_MANIFEST_BYTES {
        return Err(PackError::new(
            pack_id,
            format!(
                "manifest.json is {} bytes (max {MAX_MANIFEST_BYTES} bytes)",
                manifest_bytes.len()
            ),
        ));
    }

    let manifest: BodyManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| PackError::new(pack_id, format!("invalid manifest.json: {e}")))?;

    let mut decoded_cache: HashMap<PathBuf, Bitmap> = HashMap::new();
    build_validated_pack(pack_id, &manifest, |rel_file| {
        let resolved = resolve_safe_png_path(&canonical_root, rel_file)?;
        if let Some(cached) = decoded_cache.get(&resolved) {
            return Ok(cached.clone());
        }
        let meta = fs::metadata(&resolved)
            .map_err(|e| format!("cannot access frame \"{rel_file}\": {e}"))?;
        if !meta.is_file() {
            return Err(format!("frame \"{rel_file}\" is not a file"));
        }
        if meta.len() > MAX_FRAME_PNG_BYTES as u64 {
            return Err(format!(
                "frame \"{rel_file}\" is {} bytes (max {MAX_FRAME_PNG_BYTES} bytes)",
                meta.len()
            ));
        }
        let bytes =
            fs::read(&resolved).map_err(|e| format!("cannot read frame \"{rel_file}\": {e}"))?;
        if bytes.len() > MAX_FRAME_PNG_BYTES {
            return Err(format!(
                "frame \"{rel_file}\" is {} bytes (max {MAX_FRAME_PNG_BYTES} bytes)",
                bytes.len()
            ));
        }
        if let Some((w, h)) = inspect_png_dims(&bytes)
            && (w < MIN_FRAME_DIM || h < MIN_FRAME_DIM || w > MAX_FRAME_DIM || h > MAX_FRAME_DIM)
        {
            return Err(format!(
                "frame \"{rel_file}\" dimensions {w}x{h} must be between {MIN_FRAME_DIM} and {MAX_FRAME_DIM} px"
            ));
        }
        let bitmap = Bitmap::from_png(&bytes)
            .map_err(|e| format!("frame \"{rel_file}\" is not a valid PNG: {e}"))?;
        decoded_cache.insert(resolved, bitmap.clone());
        Ok(bitmap)
    })
}

/// Scans `packs_dir` for custom pack folders, returning valid packs and readable per-pack errors.
pub fn scan_custom_packs(packs_dir: &Path) -> PackScanResult {
    let mut result = PackScanResult::default();
    let Ok(entries) = fs::read_dir(packs_dir) else {
        return result;
    };

    let mut dirs: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();

    for dir in dirs {
        match load_pack_from_dir(&dir) {
            Ok(pack) => result.packs.push(pack),
            Err(err) => {
                let id = dir
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("<unknown>")
                    .to_owned();
                result.errors.push((id, err));
            }
        }
    }

    result
}

fn resolve_safe_png_path(canonical_root: &Path, rel: &str) -> Result<PathBuf, String> {
    if rel.trim().is_empty() || rel.contains('\\') || rel.contains('\0') {
        return Err(format!("invalid frame path \"{rel}\""));
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err(format!("frame path \"{rel}\" must be relative"));
    }
    for component in path.components() {
        match component {
            Component::Normal(_) => {}
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "frame path \"{rel}\" cannot escape the pack directory"
                ));
            }
        }
    }
    let has_png_ext = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if !has_png_ext {
        return Err(format!("frame \"{rel}\" must be a .png file"));
    }

    let candidate = canonical_root.join(path);
    let canonical_file = fs::canonicalize(&candidate)
        .map_err(|_| format!("missing frame file \"{rel}\""))?;
    if !canonical_file.starts_with(canonical_root) {
        return Err(format!(
            "frame path \"{rel}\" escapes the pack directory via symlink"
        ));
    }
    Ok(canonical_file)
}

fn build_validated_pack<F>(
    pack_id: &str,
    manifest: &BodyManifest,
    mut load_png: F,
) -> Result<BodyPack, PackError>
where
    F: FnMut(&str) -> Result<Bitmap, String>,
{
    let name = manifest.name.trim();
    if name.is_empty() {
        return Err(PackError::new(pack_id, "manifest \"name\" cannot be empty"));
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(PackError::new(
            pack_id,
            format!("manifest \"name\" exceeds {MAX_NAME_CHARS} characters"),
        ));
    }
    if !manifest.fps.is_finite() || manifest.fps < MIN_FPS || manifest.fps > MAX_FPS {
        return Err(PackError::new(
            pack_id,
            format!(
                "manifest \"fps\" ({}) must be between {MIN_FPS} and {MAX_FPS}",
                manifest.fps
            ),
        ));
    }

    validate_anim_count(pack_id, "idle", manifest.idle.len())?;
    validate_anim_count(pack_id, "walk", manifest.walk.len())?;
    if manifest.idle.len() + manifest.walk.len() > MAX_TOTAL_FRAMES {
        return Err(PackError::new(
            pack_id,
            format!(
                "pack has {} total frames (max {MAX_TOTAL_FRAMES})",
                manifest.idle.len() + manifest.walk.len()
            ),
        ));
    }

    let mut expected_size: Option<(u32, u32)> = None;
    let idle = load_anim_frames(pack_id, "idle", &manifest.idle, &mut expected_size, &mut load_png)?;
    let walk = load_anim_frames(pack_id, "walk", &manifest.walk, &mut expected_size, &mut load_png)?;

    let frame_size = expected_size
        .ok_or_else(|| PackError::new(pack_id, "pack must contain at least one frame"))?;

    Ok(BodyPack {
        id: pack_id.to_owned(),
        name: name.to_owned(),
        fps: manifest.fps,
        frame_size,
        idle,
        walk,
    })
}

fn validate_anim_count(pack_id: &str, state: &str, count: usize) -> Result<(), PackError> {
    if !(MIN_FRAMES_PER_ANIM..=MAX_FRAMES_PER_ANIM).contains(&count) {
        return Err(PackError::new(
            pack_id,
            format!(
                "\"{state}\" must have {MIN_FRAMES_PER_ANIM}..={MAX_FRAMES_PER_ANIM} frames (found {count})"
            ),
        ));
    }
    Ok(())
}

fn load_anim_frames<F>(
    pack_id: &str,
    state: &str,
    entries: &[FrameManifest],
    expected_size: &mut Option<(u32, u32)>,
    load_png: &mut F,
) -> Result<Vec<BodyFrame>, PackError>
where
    F: FnMut(&str) -> Result<Bitmap, String>,
{
    let mut frames = Vec::with_capacity(entries.len());
    for (idx, entry) in entries.iter().enumerate() {
        let bitmap = load_png(&entry.file).map_err(|reason| {
            PackError::new(pack_id, format!("{state}[{idx}] ({}): {reason}", entry.file))
        })?;
        let (w, h) = bitmap.size();
        if w < MIN_FRAME_DIM || h < MIN_FRAME_DIM || w > MAX_FRAME_DIM || h > MAX_FRAME_DIM {
            return Err(PackError::new(
                pack_id,
                format!(
                    "{state}[{idx}] ({}) is {w}×{h} px (must be between {MIN_FRAME_DIM}×{MIN_FRAME_DIM} and {MAX_FRAME_DIM}×{MAX_FRAME_DIM})",
                    entry.file
                ),
            ));
        }
        match *expected_size {
            None => *expected_size = Some((w, h)),
            Some((ew, eh)) if (w, h) != (ew, eh) => {
                return Err(PackError::new(
                    pack_id,
                    format!(
                        "{state}[{idx}] ({}) is {w}×{h}, expected uniform {ew}×{eh}",
                        entry.file
                    ),
                ));
            }
            _ => {}
        }
        validate_head_anchor(pack_id, state, idx, entry.head, (w, h))?;
        frames.push(BodyFrame {
            bitmap,
            head: entry.head,
        });
    }
    Ok(frames)
}

fn validate_head_anchor(
    pack_id: &str,
    state: &str,
    idx: usize,
    head: HeadAnchor,
    (w, h): (u32, u32),
) -> Result<(), PackError> {
    let fw = w as f32;
    let fh = h as f32;
    let max_side = fw.max(fh);
    if !head.x.is_finite()
        || !head.y.is_finite()
        || !head.size.is_finite()
        || !head.rotation.is_finite()
        || !head.bob.is_finite()
    {
        return Err(PackError::new(
            pack_id,
            format!("{state}[{idx}].head contains non-finite numbers"),
        ));
    }
    if head.size < MIN_HEAD_SIZE || head.size > max_side {
        return Err(PackError::new(
            pack_id,
            format!(
                "{state}[{idx}].head.size ({}) must be between {MIN_HEAD_SIZE} and {max_side}",
                head.size
            ),
        ));
    }
    if head.x < -head.size || head.x > fw + head.size || head.y < -head.size || head.y > fh + head.size
    {
        return Err(PackError::new(
            pack_id,
            format!(
                "{state}[{idx}].head ({}, {}) is outside the {w}×{h} frame",
                head.x, head.y
            ),
        ));
    }
    if head.rotation < -MAX_ROTATION_DEG || head.rotation > MAX_ROTATION_DEG {
        return Err(PackError::new(
            pack_id,
            format!(
                "{state}[{idx}].head.rotation ({}) must be within -{MAX_ROTATION_DEG}..={MAX_ROTATION_DEG} degrees",
                head.rotation
            ),
        ));
    }
    if head.bob < -fh || head.bob > fh {
        return Err(PackError::new(
            pack_id,
            format!(
                "{state}[{idx}].head.bob ({}) must be within -{fh}..={fh} pixels",
                head.bob
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::ClipboardImage;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(prefix: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock after epoch")
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "onebytestrone_{prefix}_{}_{}",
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

    fn make_solid_png(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let pixels = rgba.repeat((w * h) as usize);
        let bitmap = Bitmap::from_rgba(w, h, pixels).expect("valid rgba");
        ClipboardImage::from_bitmap(&bitmap)
            .expect("encode png")
            .into_png()
    }

    fn write_valid_pack(dir: &Path, w: u32, h: u32) {
        fs::create_dir_all(dir).expect("create pack dir");
        fs::write(dir.join("idle.png"), make_solid_png(w, h, [20, 40, 80, 255])).unwrap();
        fs::write(dir.join("walk0.png"), make_solid_png(w, h, [30, 80, 40, 255])).unwrap();
        fs::write(dir.join("walk1.png"), make_solid_png(w, h, [40, 90, 50, 255])).unwrap();
        let manifest = r#"{
            "name": "Test Buddy",
            "fps": 10,
            "idle": [
                { "file": "idle.png", "head": { "x": 32, "y": 20, "size": 24 } }
            ],
            "walk": [
                { "file": "walk0.png", "head": { "x": 33, "y": 21, "size": 24, "rotation": -4.0, "bob": 1.0 } },
                { "file": "walk1.png", "head": { "x": 32, "y": 19, "size": 24, "rotation": 4.0, "bob": -1.0 } }
            ]
        }"#;
        fs::write(dir.join("manifest.json"), manifest).unwrap();
    }

    #[test]
    fn loads_builtin_default_pack() {
        let pack = load_builtin_default_pack().expect("built-in pack must validate");
        assert_eq!(pack.id, DEFAULT_PACK_ID);
        assert_eq!(pack.name, "Byte Buddy");
        assert_eq!(pack.frame_size, (256, 256));
        assert_eq!(pack.idle.len(), 16);
        assert_eq!(pack.walk.len(), 16);
        assert!((pack.fps - 16.0).abs() < f32::EPSILON);

        let anaswar = load_builtin_anaswar_pack().expect("built-in Anaswar pack must validate");
        assert_eq!(anaswar.id, ANASWAR_PACK_ID);
        assert_eq!(anaswar.name, "Anaswar");
        assert_eq!(anaswar.frame_size, (512, 512));
        assert_eq!(anaswar.idle.len(), 2);
        assert_eq!(anaswar.walk.len(), 6);
    }

    #[test]
    fn loads_valid_custom_pack_from_dir() {
        let tmp = TempDir::new("pack_valid");
        let pack_dir = tmp.path().join("custom-buddy");
        write_valid_pack(&pack_dir, 64, 64);

        let pack = load_pack_from_dir(&pack_dir).expect("valid custom pack");
        assert_eq!(pack.id, "custom-buddy");
        assert_eq!(pack.name, "Test Buddy");
        assert_eq!(pack.frame_size, (64, 64));
        assert_eq!(pack.idle.len(), 1);
        assert_eq!(pack.idle[0].head.rotation, 0.0);
        assert_eq!(pack.idle[0].head.bob, 0.0);
        assert_eq!(pack.walk.len(), 2);
        assert_eq!(pack.walk[0].head.rotation, -4.0);
        assert_eq!(pack.walk[1].head.bob, -1.0);
    }

    #[test]
    fn rejects_missing_and_malformed_manifests() {
        let tmp = TempDir::new("pack_bad_manifest");
        let empty = tmp.path().join("no-manifest");
        fs::create_dir_all(&empty).unwrap();
        let err = load_pack_from_dir(&empty).unwrap_err();
        assert!(err.message.contains("missing manifest.json"), "{err}");

        let bad_json = tmp.path().join("bad-json");
        fs::create_dir_all(&bad_json).unwrap();
        fs::write(bad_json.join("manifest.json"), "{not valid json").unwrap();
        let err = load_pack_from_dir(&bad_json).unwrap_err();
        assert!(err.message.contains("invalid manifest.json"), "{err}");

        let unknown_field = tmp.path().join("unknown-field");
        write_valid_pack(&unknown_field, 64, 64);
        fs::write(
            unknown_field.join("manifest.json"),
            r#"{"name":"X","fps":8,"extra":1,"idle":[{"file":"idle.png","head":{"x":32,"y":20,"size":24}}],"walk":[{"file":"walk0.png","head":{"x":32,"y":20,"size":24}}]}"#,
        )
        .unwrap();
        let err = load_pack_from_dir(&unknown_field).unwrap_err();
        assert!(err.message.contains("unknown field"), "{err}");
    }

    #[test]
    fn rejects_oversized_manifest() {
        let tmp = TempDir::new("pack_huge_manifest");
        let dir = tmp.path().join("huge");
        fs::create_dir_all(&dir).unwrap();
        let huge = vec![b' '; MAX_MANIFEST_BYTES + 1];
        fs::write(dir.join("manifest.json"), huge).unwrap();
        let err = load_pack_from_dir(&dir).unwrap_err();
        assert!(err.message.contains("max"), "{err}");
    }

    #[test]
    fn rejects_path_traversal_and_non_png() {
        let tmp = TempDir::new("pack_paths");
        let dir = tmp.path().join("evil");
        write_valid_pack(&dir, 64, 64);
        fs::write(tmp.path().join("outside.png"), make_solid_png(64, 64, [1, 2, 3, 255])).unwrap();

        fs::write(
            dir.join("manifest.json"),
            r#"{"name":"Evil","fps":8,"idle":[{"file":"../outside.png","head":{"x":32,"y":20,"size":24}}],"walk":[{"file":"walk0.png","head":{"x":32,"y":20,"size":24}}]}"#,
        )
        .unwrap();
        let err = load_pack_from_dir(&dir).unwrap_err();
        assert!(err.message.contains("escape"), "{err}");

        fs::write(dir.join("photo.jpg"), b"fake").unwrap();
        fs::write(
            dir.join("manifest.json"),
            r#"{"name":"BadExt","fps":8,"idle":[{"file":"photo.jpg","head":{"x":32,"y":20,"size":24}}],"walk":[{"file":"walk0.png","head":{"x":32,"y":20,"size":24}}]}"#,
        )
        .unwrap();
        let err = load_pack_from_dir(&dir).unwrap_err();
        assert!(err.message.contains(".png"), "{err}");
    }

    #[test]
    fn rejects_missing_frame_and_mismatched_dimensions() {
        let tmp = TempDir::new("pack_dims");
        let dir = tmp.path().join("dims");
        write_valid_pack(&dir, 64, 64);

        fs::remove_file(dir.join("walk1.png")).unwrap();
        let err = load_pack_from_dir(&dir).unwrap_err();
        assert!(err.message.contains("missing frame file"), "{err}");

        fs::write(dir.join("walk1.png"), make_solid_png(96, 96, [255, 0, 0, 255])).unwrap();
        let err = load_pack_from_dir(&dir).unwrap_err();
        assert!(err.message.contains("expected uniform 64×64"), "{err}");

        let tiny = tmp.path().join("tiny");
        write_valid_pack(&tiny, 16, 16);
        let err = load_pack_from_dir(&tiny).unwrap_err();
        assert!(err.message.contains("must be between"), "{err}");
    }

    #[test]
    fn rejects_invalid_fps_frame_counts_and_anchors() {
        let tmp = TempDir::new("pack_values");
        let dir = tmp.path().join("values");
        write_valid_pack(&dir, 64, 64);

        // Bad FPS
        fs::write(
            dir.join("manifest.json"),
            r#"{"name":"X","fps":99,"idle":[{"file":"idle.png","head":{"x":32,"y":20,"size":24}}],"walk":[{"file":"walk0.png","head":{"x":32,"y":20,"size":24}}]}"#,
        )
        .unwrap();
        assert!(load_pack_from_dir(&dir).is_err());

        // Empty walk frames
        fs::write(
            dir.join("manifest.json"),
            r#"{"name":"X","fps":8,"idle":[{"file":"idle.png","head":{"x":32,"y":20,"size":24}}],"walk":[]}"#,
        )
        .unwrap();
        assert!(load_pack_from_dir(&dir).is_err());

        // Head anchor out of bounds
        fs::write(
            dir.join("manifest.json"),
            r#"{"name":"X","fps":8,"idle":[{"file":"idle.png","head":{"x":999,"y":20,"size":24}}],"walk":[{"file":"walk0.png","head":{"x":32,"y":20,"size":24}}]}"#,
        )
        .unwrap();
        assert!(load_pack_from_dir(&dir).is_err());

        // Head rotation out of bounds
        fs::write(
            dir.join("manifest.json"),
            r#"{"name":"X","fps":8,"idle":[{"file":"idle.png","head":{"x":32,"y":20,"size":24,"rotation":250}}],"walk":[{"file":"walk0.png","head":{"x":32,"y":20,"size":24}}]}"#,
        )
        .unwrap();
        assert!(load_pack_from_dir(&dir).is_err());
    }

    #[test]
    fn scan_custom_packs_skips_broken_without_failing_valid() {
        let tmp = TempDir::new("pack_scan");
        write_valid_pack(&tmp.path().join("alpha-buddy"), 64, 64);

        let broken = tmp.path().join("broken-buddy");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("manifest.json"), "{broken").unwrap();

        let result = scan_custom_packs(tmp.path());
        assert_eq!(result.packs.len(), 1);
        assert_eq!(result.packs[0].id, "alpha-buddy");
        assert_eq!(result.errors.len(), 1);
        assert_eq!(result.errors[0].0, "broken-buddy");
    }

    #[test]
    fn imports_valid_pack_into_app_data_and_rejects_broken_without_copying() {
        let tmp = TempDir::new("pack_import");
        let src_valid = tmp.path().join("Cool Buddy!");
        let packs_dir = tmp.path().join("packs");
        write_valid_pack(&src_valid, 64, 64);

        let imported = import_pack_from_dir(&src_valid, &packs_dir).expect("import succeeds");
        assert_eq!(imported.id, "cool-buddy");
        assert!(packs_dir.join("cool-buddy").join("manifest.json").is_file());

        // Broken pack must fail cleanly without leaving anything in packs_dir
        let src_broken = tmp.path().join("Broken Pack");
        fs::create_dir_all(&src_broken).unwrap();
        fs::write(src_broken.join("manifest.json"), "{bad").unwrap();
        assert!(import_pack_from_dir(&src_broken, &packs_dir).is_err());
        assert!(!packs_dir.join("broken-pack").exists());
    }
}
