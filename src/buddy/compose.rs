use std::time::Instant;

use cpui::Bitmap;
use cpui::{Response, Ui};

#[cfg(test)]
use cpui::{App, ClipboardImage, Color, Context, Offscreen, Style, Theme};

use crate::buddy::pack::{BodyFrame, BodyPack, HeadAnchor};

/// Animation cycle currently playing for the buddy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimState {
    Idle,
    Walk,
}

/// Pre-composited sprite frames (`body frame N + head at anchor N`) cached in memory when the
/// selected body pack or head bitmap changes.
#[derive(Debug, Clone)]
pub struct ComposedAvatar {
    pub pack_id: String,
    pub fps: f32,
    pub frame_size: (u32, u32),
    idle_right: Vec<Bitmap>,
    walk_right: Vec<Bitmap>,
    idle_left: Vec<Bitmap>,
    walk_left: Vec<Bitmap>,
    pub compose_time_ms: f32,
}

impl ComposedAvatar {
    /// Pre-composes every `idle` and `walk` frame (right-facing and left-facing) once whenever
    /// the body pack or head image changes.
    pub fn from_pack_and_head(pack: &BodyPack, head: &Bitmap) -> Self {
        let start = Instant::now();
        let idle_right = pack
            .idle
            .iter()
            .map(|f| compose_single_frame(f, head, false))
            .collect();
        let walk_right = pack
            .walk
            .iter()
            .map(|f| compose_single_frame(f, head, false))
            .collect();
        let idle_left = pack
            .idle
            .iter()
            .map(|f| compose_single_frame(f, head, true))
            .collect();
        let walk_left = pack
            .walk
            .iter()
            .map(|f| compose_single_frame(f, head, true))
            .collect();

        Self {
            pack_id: pack.id.clone(),
            fps: pack.fps,
            frame_size: pack.frame_size,
            idle_right,
            walk_right,
            idle_left,
            walk_left,
            compose_time_ms: start.elapsed().as_secs_f32() * 1000.0,
        }
    }

    pub fn frame_count(&self, state: AnimState) -> usize {
        match state {
            AnimState::Idle => self.idle_right.len(),
            AnimState::Walk => self.walk_right.len(),
        }
    }

    /// Returns cached composed frame `frame_index` for `state` and facing direction without allocating.
    pub fn frame_bitmap(&self, state: AnimState, frame_index: usize, facing_left: bool) -> &Bitmap {
        let frames = match (state, facing_left) {
            (AnimState::Idle, false) => &self.idle_right,
            (AnimState::Walk, false) => &self.walk_right,
            (AnimState::Idle, true) => &self.idle_left,
            (AnimState::Walk, true) => &self.walk_left,
        };
        &frames[frame_index % frames.len()]
    }

    /// Selects the frame corresponding to `elapsed_secs` at `self.fps`.
    pub fn frame_for_elapsed(
        &self,
        state: AnimState,
        elapsed_secs: f32,
        facing_left: bool,
    ) -> (usize, &Bitmap) {
        let count = self.frame_count(state).max(1);
        let idx = if elapsed_secs.is_finite() && elapsed_secs > 0.0 {
            ((elapsed_secs * self.fps).floor() as usize) % count
        } else {
            0
        };
        (idx, self.frame_bitmap(state, idx, facing_left))
    }

    /// Logical `(width, height)` scaled proportionally to `display_height`.
    pub fn display_size(&self, display_height: f32) -> (f32, f32) {
        let (fw, fh) = self.frame_size;
        let aspect = if fh > 0 { fw as f32 / fh as f32 } else { 1.0 };
        (display_height * aspect, display_height)
    }

    /// Draws the pre-composed body + head frame `N` in a single `Ui::image` call with zero per-frame
    /// pixel buffer allocations.
    pub fn draw_frame(
        &self,
        ui: &mut Ui<'_>,
        state: AnimState,
        frame_index: usize,
        display_height: f32,
        facing_left: bool,
    ) -> Response {
        let (w, h) = self.display_size(display_height);
        let bitmap = self.frame_bitmap(state, frame_index, facing_left);
        ui.image(bitmap).size(w, h).response()
    }
}

/// Composites one body frame and the circular head at `frame.head` (supporting `x`, `y`, `size`,
/// optional `rotation`, and optional `bob`). When `flip_body_x` is true, mirrors the body frame
/// horizontally and reflects `head.x` & `head.rotation` while keeping the user's face un-mirrored.
pub fn compose_single_frame(frame: &BodyFrame, head: &Bitmap, flip_body_x: bool) -> Bitmap {
    let (bw, bh) = frame.bitmap.size();
    let mut out = if flip_body_x {
        flip_horizontal_rgba(frame.bitmap.rgba(), bw, bh)
    } else {
        frame.bitmap.rgba().to_vec()
    };

    blend_head_onto_rgba(&mut out, bw, bh, frame.head, head, flip_body_x);

    Bitmap::from_rgba(bw, bh, out).expect("composed pixel buffer matches body dimensions")
}

fn flip_horizontal_rgba(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut flipped = vec![0_u8; rgba.len()];
    let w_usize = w as usize;
    for y in 0..h as usize {
        let row = y * w_usize;
        for x in 0..w_usize {
            let src = (row + (w_usize - 1 - x)) * 4;
            let dst = (row + x) * 4;
            flipped[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
        }
    }
    flipped
}

fn blend_head_onto_rgba(
    dst_rgba: &mut [u8],
    dst_w: u32,
    dst_h: u32,
    anchor: HeadAnchor,
    head: &Bitmap,
    flip_body_x: bool,
) {
    let (hw, hh) = head.size();
    if hw == 0 || hh == 0 || anchor.size <= 0.0 {
        return;
    }

    let head_rgba = head.rgba();
    let cx = if flip_body_x {
        dst_w as f32 - anchor.x
    } else {
        anchor.x
    };
    let cy = anchor.y + anchor.bob;
    let rad_deg = if flip_body_x {
        -anchor.rotation
    } else {
        anchor.rotation
    };
    let theta = rad_deg.to_radians();
    let (sin_t, cos_t) = theta.sin_cos();

    let half = anchor.size * 0.5;
    let bound = (half * std::f32::consts::SQRT_2).ceil() + 1.0;

    let min_x = ((cx - bound).floor().max(0.0) as u32).min(dst_w);
    let max_x = ((cx + bound).ceil().max(0.0) as u32).min(dst_w);
    let min_y = ((cy - bound).floor().max(0.0) as u32).min(dst_h);
    let max_y = ((cy + bound).ceil().max(0.0) as u32).min(dst_h);

    let scale_x = hw as f32 / anchor.size;
    let scale_y = hh as f32 / anchor.size;

    for dy in min_y..max_y {
        let oy = (dy as f32 + 0.5) - cy;
        for dx in min_x..max_x {
            let ox = (dx as f32 + 0.5) - cx;

            // Inverse clockwise rotation R(-theta) into head-local pixel coordinates
            let lx = ox * cos_t + oy * sin_t;
            let ly = -ox * sin_t + oy * cos_t;

            // Soft circular mask in target coordinates guarantees crisp edges even if unmasked head passed
            let dist = (lx * lx + ly * ly).sqrt();
            let circle_cov = (half - dist + 0.5).clamp(0.0, 1.0);
            if circle_cov <= 0.0 {
                continue;
            }

            let sx = (lx / anchor.size + 0.5) * hw as f32;
            let sy = (ly / anchor.size + 0.5) * hh as f32;
            if sx < -0.5 || sy < -0.5 || sx > hw as f32 + 0.5 || sy > hh as f32 + 0.5 {
                continue;
            }

            let [hr, hg, hb, ha] = if scale_x > 1.25 || scale_y > 1.25 {
                sample_head_box_premultiplied(
                    head_rgba,
                    hw,
                    hh,
                    sx - scale_x * 0.5,
                    sy - scale_y * 0.5,
                    scale_x,
                    scale_y,
                )
            } else {
                sample_head_bilinear_premultiplied(head_rgba, hw, hh, sx - 0.5, sy - 0.5)
            };

            let src_a = (ha / 255.0) * circle_cov;
            if src_a <= 0.0 {
                continue;
            }

            let idx = ((dy * dst_w + dx) * 4) as usize;
            let dst_a = f32::from(dst_rgba[idx + 3]) / 255.0;
            let out_a = src_a + dst_a * (1.0 - src_a);
            if out_a <= 0.0 {
                continue;
            }

            let dr = f32::from(dst_rgba[idx]);
            let dg = f32::from(dst_rgba[idx + 1]);
            let db = f32::from(dst_rgba[idx + 2]);

            dst_rgba[idx] = ((hr * src_a + dr * dst_a * (1.0 - src_a)) / out_a)
                .round()
                .clamp(0.0, 255.0) as u8;
            dst_rgba[idx + 1] = ((hg * src_a + dg * dst_a * (1.0 - src_a)) / out_a)
                .round()
                .clamp(0.0, 255.0) as u8;
            dst_rgba[idx + 2] = ((hb * src_a + db * dst_a * (1.0 - src_a)) / out_a)
                .round()
                .clamp(0.0, 255.0) as u8;
            dst_rgba[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

fn sample_head_box_premultiplied(
    rgba: &[u8],
    w: u32,
    h: u32,
    x0: f32,
    y0: f32,
    span_x: f32,
    span_y: f32,
) -> [f32; 4] {
    let x1 = (x0 + span_x).min(w as f32);
    let y1 = (y0 + span_y).min(h as f32);
    let sx0 = (x0.floor().max(0.0) as u32).min(w.saturating_sub(1));
    let sx1 = (x1.ceil().max(0.0) as u32).min(w);
    let sy0 = (y0.floor().max(0.0) as u32).min(h.saturating_sub(1));
    let sy1 = (y1.ceil().max(0.0) as u32).min(h);

    let mut sum = [0.0_f32; 4];
    let mut area = 0.0_f32;
    for sy in sy0..sy1 {
        let wy = (y1.min((sy + 1) as f32) - y0.max(sy as f32)).max(0.0);
        if wy <= 0.0 {
            continue;
        }
        for sx in sx0..sx1 {
            let wx = (x1.min((sx + 1) as f32) - x0.max(sx as f32)).max(0.0);
            let weight = wx * wy;
            if weight <= 0.0 {
                continue;
            }
            let idx = ((sy * w + sx) * 4) as usize;
            let a = f32::from(rgba[idx + 3]);
            sum[0] += f32::from(rgba[idx]) * a * weight;
            sum[1] += f32::from(rgba[idx + 1]) * a * weight;
            sum[2] += f32::from(rgba[idx + 2]) * a * weight;
            sum[3] += a * weight;
            area += weight;
        }
    }
    if area <= 0.0 || sum[3] <= 0.0 {
        return [0.0; 4];
    }
    [
        sum[0] / sum[3],
        sum[1] / sum[3],
        sum[2] / sum[3],
        sum[3] / area,
    ]
}

fn sample_head_bilinear_premultiplied(rgba: &[u8], w: u32, h: u32, fx: f32, fy: f32) -> [f32; 4] {
    let x = fx.clamp(0.0, (w - 1) as f32);
    let y = fy.clamp(0.0, (h - 1) as f32);
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = x - x0 as f32;
    let ty = y - y0 as f32;

    let taps = [
        (x0, y0, (1.0 - tx) * (1.0 - ty)),
        (x1, y0, tx * (1.0 - ty)),
        (x0, y1, (1.0 - tx) * ty),
        (x1, y1, tx * ty),
    ];

    let mut sum = [0.0_f32; 4];
    for (sx, sy, weight) in taps {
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

#[cfg(test)]
struct WalkCycleStripApp {
    composed: ComposedAvatar,
    tile_height: f32,
}

#[cfg(test)]
impl App for WalkCycleStripApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let count = self.composed.frame_count(AnimState::Walk);
        ui.container(Style::column().p(16).gap(12).bg(Color::hex(0xf4f4f5)))
            .children(|ui| {
                ui.text(format_args!(
                    "Walk Cycle Test Render — {} ({} frames @ {} fps, composed in {:.2} ms)",
                    self.composed.pack_id, count, self.composed.fps, self.composed.compose_time_ms
                ));
                ui.row().gap(10).children(|ui| {
                    for idx in 0..count {
                        ui.column()
                            .p(8)
                            .gap(6)
                            .items_center()
                            .bg(Color::hex(0xffffff))
                            .rounded(8)
                            .children(|ui| {
                                self.composed
                                    .draw_frame(ui, AnimState::Walk, idx, self.tile_height, false);
                                ui.text(format_args!("walk[{idx}]")).text_sm().muted();
                            });
                    }
                });
            });
    }
}

/// Uses CPUI's `Offscreen` renderer + `ComposedAvatar::draw_frame` to render all walk frames
/// side-by-side into a PNG byte buffer for visual verification and automated snapshot testing.
#[cfg(test)]
pub fn render_walk_cycle_sheet_png(
    composed: &ComposedAvatar,
    tile_height: f32,
) -> Result<Vec<u8>, String> {
    let count = composed.frame_count(AnimState::Walk).max(1);
    let (tile_w, _) = composed.display_size(tile_height);
    let width = (32.0 + count as f32 * (tile_w + 16.0) + (count.saturating_sub(1) as f32) * 10.0)
        .ceil()
        .max(240.0);
    let height = (tile_height + 96.0).ceil();

    let mut target = Offscreen::new(width, height, 1.0).map_err(|e| e.to_string())?;
    let mut ctx = Context::new(Theme::light());
    let mut app = WalkCycleStripApp {
        composed: composed.clone(),
        tile_height,
    };
    ctx.frame(&mut target, &mut app);

    let snapshot = target.snapshot();
    if snapshot.width == 0 || snapshot.height == 0 {
        return Err("offscreen snapshot was empty".to_owned());
    }

    let mut rgba = Vec::with_capacity(snapshot.pixels.len() * 4);
    for &argb in &snapshot.pixels {
        let a = ((argb >> 24) & 0xff) as u8;
        let r = ((argb >> 16) & 0xff) as u8;
        let g = ((argb >> 8) & 0xff) as u8;
        let b = (argb & 0xff) as u8;
        rgba.extend_from_slice(&[r, g, b, a]);
    }
    let bitmap = Bitmap::from_rgba(snapshot.width, snapshot.height, rgba)
        .ok_or_else(|| "invalid snapshot dimensions".to_owned())?;
    ClipboardImage::from_bitmap(&bitmap)
        .map(ClipboardImage::into_png)
        .ok_or_else(|| "failed to encode walk cycle sheet PNG".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buddy::head::{HeadCropState, load_builtin_default_head, process_head_crop};
    use crate::buddy::pack::load_builtin_default_pack;
    use std::fs;
    use std::path::PathBuf;

    fn sample_cropped_head_bitmap() -> Bitmap {
        // Distinct radial colorful sample head (magenta ring + cyan center) to prove custom head
        // replacement and anchor tracking cleanly.
        let size = 128_u32;
        let mut rgba = vec![0_u8; (size * size * 4) as usize];
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 + 0.5 - 64.0;
                let dy = y as f32 + 0.5 - 64.0;
                let dist = (dx * dx + dy * dy).sqrt();
                let idx = ((y * size + x) * 4) as usize;
                if dist < 24.0 {
                    rgba[idx..idx + 4].copy_from_slice(&[255, 220, 60, 255]); // Gold face center
                } else if y < 48 {
                    rgba[idx..idx + 4].copy_from_slice(&[210, 40, 120, 255]); // Magenta top hair
                } else {
                    rgba[idx..idx + 4].copy_from_slice(&[40, 170, 230, 255]); // Cyan lower cheek
                }
            }
        }
        let raw = Bitmap::from_rgba(size, size, rgba).unwrap();
        process_head_crop(&raw, &HeadCropState::default(), 128).unwrap()
    }

    fn pixel_at(bmp: &Bitmap, x: u32, y: u32) -> [u8; 4] {
        let (w, _) = bmp.size();
        let idx = ((y * w + x) * 4) as usize;
        let rgba = bmp.rgba();
        [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]]
    }

    #[test]
    fn composes_head_onto_body_and_follows_walk_bob_and_flip() {
        let pack = load_builtin_default_pack().unwrap();
        let sample_head = sample_cropped_head_bitmap();
        let composed = ComposedAvatar::from_pack_and_head(&pack, &sample_head);

        assert_eq!(composed.frame_count(AnimState::Idle), 16);
        assert_eq!(composed.frame_count(AnimState::Walk), 16);

        // walk[6] has bob ≈ -3.0 (y = 77.0), walk[2] has bob ≈ +3.0 (y = 83.0) -> ~6.0 px vertical shift!
        // Body frames have NO head above y=100, so pixel near top edge of head (y = 32, x = 128)
        // must differ between walk[6] (head higher) and walk[2] (head lower).
        let walk_high = composed.frame_bitmap(AnimState::Walk, 6, false);
        let walk_low = composed.frame_bitmap(AnimState::Walk, 2, false);
        assert!(pixel_at(walk_high, 128, 32)[3] > 200, "top of high head visible");
        assert_eq!(
            pixel_at(walk_low, 128, 32)[3],
            0,
            "when head bobs down, y=32 should be transparent above head"
        );

        // Right-facing frame center at anchor.x = 128; left-facing reflects to 256 - 128 = 128
        let walk0_left = composed.frame_bitmap(AnimState::Walk, 0, true);
        let center_left = pixel_at(walk0_left, 128, 81);
        assert_eq!(center_left[3], 255);
        assert!(center_left[0] > 200 && center_left[1] > 180, "expected gold head center");
    }

    #[test]
    fn renders_walk_cycle_test_sheet_with_cpui_offscreen() {
        let pack = load_builtin_default_pack().unwrap();
        let head = load_builtin_default_head().unwrap();
        let composed = ComposedAvatar::from_pack_and_head(&pack, &head);

        let sheet_png = render_walk_cycle_sheet_png(&composed, 128.0)
            .expect("offscreen walk cycle render succeeds");
        let sheet_bmp = Bitmap::from_png(&sheet_png).expect("valid rendered sheet PNG");
        let (w, h) = sheet_bmp.size();
        assert!(w > 700 && h > 180, "expected multi-frame sheet, got {w}×{h}");

        // Save both default-head and custom sample-head walk cycle renders for direct inspection.
        let out_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
        fs::create_dir_all(&out_dir).unwrap();
        fs::write(out_dir.join("buddy-walk-render.png"), &sheet_png).unwrap();

        let sample_head = sample_cropped_head_bitmap();
        let sample_composed = ComposedAvatar::from_pack_and_head(&pack, &sample_head);
        let sample_png = render_walk_cycle_sheet_png(&sample_composed, 128.0)
            .expect("offscreen custom sample head walk render succeeds");
        fs::write(out_dir.join("buddy-walk-sample-head-render.png"), &sample_png).unwrap();
    }
}
