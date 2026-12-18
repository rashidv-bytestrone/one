# Desktop Buddy & Timesheet Reminder — Research Notes

> Scope: Pre-implementation research for adding a PixelFriend-inspired timesheet reminder buddy to **OneApp** (`onebytestrone`). No feature code or crate changes have been made.

---

## Part A — PixelFriend App Research

### 1. Official Presence & Distribution
- **Developer:** Aakash Arumugam (`aakashcreates` / `@aakashcreatedthis`)
- **Official Product Page:** https://www.aakashcreates.com/products/pixelfriend
- **Official Download Page:** https://www.aakashcreates.com/products/pixelfriend/download
- **GitHub Releases Repo:** https://github.com/aakash-arumugam/pixelfriend-releases
  - Windows release tag observed: `windows-v1.0.5` (`2026-10-09`, installer `PixelFriend-Setup-1.0.5.exe`)
  - macOS release tag observed: `mac-v1.0.01` (`2026-10-17`, disk image `PixelFriend.1.0.dmg`)
- **Microsoft Store Listing (via search results):** https://apps.microsoft.com/detail/pixel-friend/9nxbj7g4x5qb
- **Short-form Video / Demo Presence (via search results):** Creator `@aakashcreatedthis` on YouTube/Instagram, including custom-character showcases (such as a viral Thalapathy Vijay avatar variation). Direct YouTube video/watch URLs were only returned behind search redirects and were not directly opened inside the offline terminal sandbox.

### 2. Appearance, Movement & Interaction (Directly Observed on Official Site)
From `https://www.aakashcreates.com/products/pixelfriend`:
- **Concept:** *"a friendly 3D animated character occasionally walks onto your desktop and reminds you to hydrate... Once you acknowledge the check-in (or click 'Later'), he waves and quietly exits your screen."*
- **Characters:** Built-in character pack includes a brown-jacket character, a South Indian look (red shirt + white veshti), and two upcoming fitness looks (blue, burgundy).
- **Speech Bubble & Controls:** Preview UI shows:
  - Header/context label: `TODAY'S PLAN` / `Hydration check, bestie`
  - Message copy: `Big ideas need a little water. Take a sip?`
  - Two action buttons: `Drank it ✓` and `Later`
  - Copy states: *"Respond right from his speech bubble. No new windows, no lost focus."*
- **Schedules & Customisation:**
  - Check-in cadence presets shown: `30`, `45`, `60`, `90` minutes.
  - Working hours window (example shown: `9:00 AM — 6:00 PM`).
  - Runs offline; no accounts or analytics/tracking.
- **Window / Full-Screen Behavior (Official Site):**
  - Explicit setting/claim: *"Respect fullscreen: ✓ Absolutely"* — hides during fullscreen apps, presentations, and calls.

### 3. Additional Details Reported via Microsoft Store Search Summary (Not Directly Fetched)
Search summaries indexing `apps.microsoft.com` also describe:
- **Click-through:** Click-through everywhere except on the character itself.
- **Direct manipulation:** Drag anywhere on screen; single-click to wave; double-click to celebrate.
- **Extra modules:** Hydration streaks/goals, stretch breaks, 20-20-20 eye-care countdowns, Pomodoro focus timer with ambient sounds (rain, thunderstorm, forest, cafe, birds).
- *(See **Unverified or Unknown** below for exact walking path, multi-monitor behavior, and macOS Space behavior of PixelFriend itself.)*

---

## Part B — CPUI APIs & Version Comparison

### 1. Project Version vs Upstream CPUI
- **Our `Cargo.toml` (`/Users/muhammed.rashid/Documents/onebytestrone/Cargo.toml`):**
  - `cpui = "0.3.0"` (default features only — `jpeg` and `webp` features are **not** enabled).
  - `cpui-desktop` is **not** currently in `Cargo.toml`.
  - macOS bindings already in `Cargo.toml`: `objc2 = "0.6"`, `block2 = "0.6"`, `objc2-foundation = "0.3.2"`, `objc2-web-kit = "0.3.2"`.
- **Upstream `DEEIX-AI/cpui` (`CHANGELOG.md`):**
  - Latest release is **`0.3.0` (2026-12-12)**, matching our `cpui = "0.3.0"`.
  - All `cpui` APIs below are present in our installed `cpui-0.3.0` crate unless noted as belonging to the separate **`cpui-desktop = "0.3.0"`** crate.

### 2. Exact API Signatures, Locations & Version Introduced

#### Second Window
- `cpui-0.3.0/src/window.rs`:
  - `Window::MAIN` (constant)
  - `pub fn Window::named(key: impl Hash) -> Window`
  - `pub fn Ui::window(&self) -> Window`
  - `pub fn Ui::open_window(&mut self, window: Window, options: Options)`
  - `pub fn Ui::is_window_open(&self, window: Window) -> bool`
  - `pub fn Ui::close_window(&mut self)`
  - `pub fn Ui::hide_window(&mut self)`
- `cpui-0.3.0/src/app.rs`:
  - `pub fn AppControl::open_window(&mut self, window: Window, options: Options)`
  - `pub fn AppControl::close_window(&mut self, window: Window)`
  - `pub fn AppControl::hide_window(&mut self, window: Window)`
  - `pub fn AppControl::show_window(&mut self, window: Window)`
- **Version:** Multi-window support (`Window::named`, `Ui::open_window`, `AppControl::open_window`) introduced in **`0.1.0`** (`2026-11-28`); `Ui::hide_window` / `AppControl::hide_window` / `AppControl::show_window` support hiding without closing (`hide_window` noted in `src/platform.rs`, `App::update` window hiding/`visible(false)` introduced in **`0.1.4`**/`0.1.0` series).
- **Note in OneApp today:** `src/app.rs` already uses `ui.open_window(Window::named("add_app"), ...)` and `Window::named("manage_apps")` with `.parent(Window::MAIN)` (`src/app.rs:131-161`).

#### Borderless, Transparent, Always-On-Top, Click-Through & Unfocused Windows
- `cpui-0.3.0/src/app.rs`:
  - `pub fn decorations(mut self, decorations: bool) -> Options` — **`0.1.4`** (#133)
  - `pub fn transparent(mut self, transparent: bool) -> Options` — **`0.1.4`** (#133; Wayland added in **`0.2.1`** #358)
  - `pub fn always_on_top(mut self, always_on_top: bool) -> Options` — **`0.1.3`** (#55)
  - `pub fn click_through(mut self, click_through: bool) -> Options` — **`0.1.4`** (#133)
  - `pub fn focused(mut self, focused: bool) -> Options`
  - `pub fn skip_taskbar(mut self, skip_taskbar: bool) -> Options` — **Windows only** (`#[cfg(windows)]` in `src/app/view.rs:467`; documented as *"Ignored elsewhere"* in `src/app.rs:1001`)
  - `pub fn size(mut self, width: impl Length, height: impl Length) -> Options` — **`0.1.0`**
  - `pub fn resizable(mut self, resizable: bool) -> Options` — **`0.1.0`**
  - `pub fn position(mut self, x: impl Length, y: impl Length) -> Options` — **`0.1.4`** (#133)
- `cpui-0.3.0/src/window.rs`:
  - `pub fn Ui::set_click_through(&mut self, click_through: bool)` — **`0.1.4`** (#133)
  - `pub fn Ui::drag_window(&mut self)` (in `0.3.0` #412, only begins dragging after pointer moves past click threshold, letting small overlay bodies support both click and drag)
- `cpui-0.3.0/src/ui.rs`:
  - `pub fn set_always_on_top(&mut self, always_on_top: bool)` — **`0.1.3`** (#55)
- **Official `overlay.rs` example (`cpui-0.3.0/examples/overlay.rs`):**
  Uses `Options::new("Stopwatch").size(220, 56).resizable(false).decorations(false).transparent(true).always_on_top(true).focused(false).skip_taskbar(true).position(x, y)` and toggles `ui.set_click_through(...)`.

#### Moving a Window Each Frame
- `cpui-0.3.0/src/window.rs`:
  - `pub fn Ui::window_position(&self) -> Option<(f32, f32)>` — **`0.1.4`** (#133)
  - `pub fn Ui::set_window_position(&mut self, x: impl Length, y: impl Length)` — **`0.1.4`** (#133)
- `cpui-0.3.0/src/ui.rs`:
  - `pub fn request_repaint(&mut self)` — **`0.1.0`** (runs at display refresh rate via macOS `DisplayLink` in `src/app/view.rs:747-748`)
  - `pub fn request_repaint_after(&mut self, delay: Duration)` — **`0.2.0`** (#204)
- **How `set_window_position` executes (`cpui-0.3.0/src/app/view.rs:602-606`, `src/platform.rs:518-525`):**
  Converts logical coordinates via `screens::position_at(...)` and calls `winit::window::Window::set_outer_position(position)` on each frame that requests a new position.

#### Monitor Work Areas
- `cpui-0.3.0/src/window.rs`:
  - `#[non_exhaustive] pub struct Monitor { pub bounds: Rect, pub work_area: Rect, pub scale: f32, pub primary: bool }`
  - `pub fn Ui::monitors(&self) -> &[Monitor]` — **`0.2.0`** (#271)
  - `pub fn Ui::window_monitor(&self) -> Option<Monitor>` — **`0.2.0`** (#271)
- **macOS implementation (`cpui-0.3.0/src/platform/apple.rs:142-176`):**
  Queries `NSScreen.screens`, matches `NSScreenNumber`, reads `frame` and `visibleFrame`, and subtracts the menu bar (`top`) and Dock (`bottom`/`left`/`right`) to populate `work_area` in logical coordinates across monitors.
- **Screen change notifications (`cpui-0.3.0/src/platform/apple/delegate.rs:79-93`, `src/app/runner.rs:435-441`):**
  Once `Ui::monitors` or `Ui::window_monitor` is read, CPUI automatically registers `applicationDidChangeScreenParameters:` and redraws affected windows when monitors or Dock/menu bar sizes change.

#### Background Running & System Tray
- `cpui-0.3.0/src/app.rs`:
  - `pub fn run_in_background(options: Options, app: impl App) -> Result<(), Error>` — **`0.1.4`** (#130)
  - `pub fn AppControl::reopened(&self) -> bool` — **`0.1.4`** (#130; detects Dock icon click on macOS via `applicationShouldHandleReopen:hasVisibleWindows:`)
  - **macOS Dock caveat documented in `src/app.rs:1344`:** *"On macOS, an app bundle whose `Info.plist` sets `LSUIElement` shows no Dock icon."* Note that `OneApp` currently calls `cpui::run(...)` (`src/main.rs:28`), not `run_in_background(...)`. With `cpui::run_in_background`, closing `Window::MAIN` can leave the process alive if `App::update` does not call `app.quit()`, though the Dock icon remains unless `LSUIElement` or `NSApplicationActivationPolicyAccessory` is set.
- `cpui-desktop` crate (`0.3.0`, added in **`0.3.0`** #387/#388/#397):
  - **Separate crate** (`cpui-desktop = "0.3.0"`), **not** included in `cpui = "0.3.0"`.
  - Provides `Tray` (`Tray::new(app_id: &str, icon: &Bitmap)`, `set_icon`, `set_tooltip`, `set_menu`, `wake_with`, `events`), `SingleInstance`, and `GlobalShortcuts`.
  - Source verified on `DEEIX-AI/cpui` `main` (`CHANGELOG.md:24-27`) and documented on `cpui.io` (`search_web` results).

#### Waking the App on a Timer or Thread
- `cpui-0.3.0/src/app.rs`:
  - `pub struct Waker(...)` (`Clone + Send + Sync`)
  - `pub fn Waker::new(wake: impl Fn() + Send + Sync + 'static) -> Waker`
  - `pub fn Waker::wake(&self)`
  - `pub fn AppControl::waker(&self) -> Waker`
- `cpui-0.3.0/src/ui.rs`:
  - `pub fn waker(&self) -> Waker` — **`0.1.0`** (already used in OneApp at `src/app.rs:696` and `src/webview.rs:665-755`)
  - `pub fn request_repaint_after(&mut self, delay: Duration)` — **`0.2.0`** (#204; schedules `winit` `ControlFlow::WaitUntil` without a background thread when a window exists)
- **Important distinction:** `request_repaint_after` lives on `Ui` (inside an active window's `ui()` pass). If all windows are closed/hidden or you want schedule ticks independent of frame rendering, a background timer thread calling `AppControl::waker().wake()` wakes the event loop (`Event::Wake` -> `App::update` -> `redraw_all`) at any time.

#### Drawing Images & Clipping to a Circle
- `cpui-0.3.0/src/ui/image.rs`:
  - `pub fn Bitmap::from_rgba(width: u32, height: u32, rgba: impl Into<Arc<[u8]>>) -> Option<Bitmap>`
  - `pub fn Bitmap::from_png(bytes: &[u8]) -> Result<Bitmap, ImageError>` (built-in since **`0.2.0`** #230; no feature flag needed)
  - `#[cfg(feature = "jpeg")] pub fn Bitmap::from_jpeg(bytes: &[u8]) -> Result<Bitmap, ImageError>` (**`0.1.0`**, requires enabling `cpui = { version = "0.3.0", features = ["jpeg"] }`)
  - `#[cfg(feature = "webp")] pub fn Bitmap::from_webp(bytes: &[u8]) -> Result<Bitmap, ImageError>` (requires `webp` feature)
  - `pub fn Bitmap::size(&self) -> (u32, u32)`
  - `pub fn Bitmap::rgba(&self) -> &[u8]` — **`0.3.0`** (#397)
  - `pub fn Ui::image(&mut self, bitmap: &Bitmap) -> Element<'_, 'a, Image>` (`.size(...)`, `.w(...)`, `.h(...)`)
- `cpui-0.3.0/src/ui/avatar.rs`:
  - `pub fn Ui::avatar<'u>(&'u mut self, name: impl Display) -> Element<'u, 'a, Avatar<'u>>` — **`0.1.0`**
  - `pub fn Element<Avatar>::image(self, bitmap: &'u Bitmap) -> Self`, `.small()`, `.large()`, `.size(size: impl Length)`
- **Container / Canvas / CustomArea Clipping:**
  - `Ui::canvas(width, height)` provides `Painter` (`cpui-0.3.0/src/ui/painter.rs`), which draws primitives (`rect`, `rounded`, `fill_gradient`, `line`, `circle`, `fill_path`, `fill_path_gradient`, `stroke_path`, `icon`, `text`) — **`Painter` has NO image-drawing API.**
  - `Ui::custom_area(tag, width, height)` delegates to `App::paint(tag, frame: &mut Frame<'_>, rect)` (**`0.1.3`** #70), where `Frame` (`cpui-render-0.3.0/src/draw/frame.rs`) **does** expose `pixels`, `pixels_scaled`, and `within_rounded`. However, custom `Frame` painting bypasses `Ui::image` caching unless managed manually.
  - Standard widget clipping (`cpui-0.3.0/src/style.rs`, `src/ui/container.rs`, `src/paint.rs:165-216`): `ui.row().overflow_hidden().rounded_full().children(|ui| { ui.image(...); })` uses `paint_rounded_clip` -> `frame.within_rounded(...)` (added in **`0.1.4`** #238), so **a circular `overflow_hidden` + `rounded_full` container genuinely clips child `Ui::image` widgets to a circle**.

#### File Dialogs
- `cpui-0.3.0/src/file_dialog.rs`:
  - `pub struct FileDialog` (`FileDialog::open_file()`, `FileDialog::open_files()`, `.filter(name: impl Into<String>, extensions: &[&str]) -> FileDialog`)
  - `pub enum FileDialogOutcome<'a> { Chosen(&'a [PathBuf]), Cancelled, Unavailable }`
  - `pub fn Ui::show_file_dialog(&mut self, key: impl Hash, mut dialog: FileDialog)` — **`0.1.0`** (runs native `NSOpenPanel` on macOS without blocking the UI thread; limit of one open file dialog per window enforced in `src/app/view.rs:686-690`)
  - `pub fn Ui::file_dialog_result(&self, key: impl Hash) -> Option<&[PathBuf]>`
  - `pub fn Ui::file_dialog_outcome(&self, key: impl Hash) -> Option<FileDialogOutcome<'_>>` — **`0.1.4`** (#243)

---

## Part C — Turning a User Photo Into a Character Head

### 1. Decoding PNG / JPEG in CPUI (and EXIF Orientation Caveat)
- **PNG:** Works out-of-the-box with `Bitmap::from_png(&bytes)` (`cpui = "0.3.0"`).
- **JPEG:** Requires enabling the **`jpeg`** feature on `cpui` (`zune-jpeg`).
- **Critical caveat in `cpui-0.3.0/src/ui/image.rs:98-100`:**
  `Bitmap::from_jpeg` doc comment explicitly states: **"The metadata orientation is not applied."** iPhone/Android/camera JPEGs often store pixels rotated 90°/180°/270° with an EXIF Orientation tag; decoding them solely via `Bitmap::from_jpeg` will show sideways or upside-down faces unless EXIF orientation is read and applied (e.g., via `image` crate or `kamadak-exif`) or the user can rotate in a crop UI.
- **Other formats (HEIC, AVIF, etc.):** Common on macOS Photos; neither `cpui` nor basic `image` decodes HEIC by default without extra decoders or macOS `ImageIO`/`NSImage` FFI.

### 2. Cropping to a Square, Circular Masking & Resizing — Can CPUI Do It Alone?
- **What CPUI does automatically (`cpui-0.3.0/src/ui/avatar.rs:194-209`):**
  `Ui::avatar("").image(&bitmap).size(px)` internally calls private `fn circle(source: &Bitmap, side: u32) -> Option<Bitmap>`, which:
  1. Center-crops a square of `width.min(height)`.
  2. Resizes via private `Bitmap::scaled` -> `cpui_render::scale_rgba` (box/area-averaging premultiplied downscaler, nearest-neighbor upscaler).
  3. Applies an anti-aliased circular alpha mask (`inside = (radius - dist + 0.5).clamp(0.0, 1.0)`).
  4. Caches the result keyed by `(bitmap.key(), physical_side_px)`.
- **What CPUI does NOT expose publicly:**
  - `Bitmap::scaled` is `pub(crate)` (`src/ui/image.rs:233`).
  - `cpui_render::scale_rgba` is `pub` inside `cpui-render`, which `cpui` does **not** re-export (`src/lib.rs:150-155`).
  - `Ui::avatar(...).image(...)` **always center-crops** the whole photo; it provides **no pan/zoom/offset/custom-crop rectangle** (crucial if the face is off-center, full-body photo, or two people are in frame).
- **Alternatives without adding an image crate:**
  - Using `Bitmap::rgba()` (returns `&[u8]`, `width * height * 4`), we can slice/crop/resize/mask raw RGBA pixels ourselves in ~40 lines of pure Rust and build a new `Bitmap::from_rgba(side, side, out)` (once when the photo or crop changes, then reuse that `Bitmap`), OR use `Ui::image` inside `.overflow_hidden().rounded_full()` if we crop/pan inside a square container.
  - Adding `image` (and/or `fast_image_resize` / `kamadak-exif`) gives format decoding + EXIF orientation + high-quality Lanczos/CatmullRom resampling cleanly.

### 3. Offline Automatic Face Detection in Rust — Options & Trade-Offs (Unbiased Comparison)

Automatic offline face detection **is realistic in Rust**, with significant packaging and UX trade-offs:

| Option | How It Works | App / Binary Footprint | Platform & Dependency Trade-offs | Detection Quality & Speed |
| :--- | :--- | :--- | :--- | :--- |
| **`ort` + ONNX model** (e.g., **YuNet**, **UltraFace**, **BlazeFace**, **SCRFD**) | ONNX Runtime Rust bindings running a pretrained face-detector `.onnx` | Large: ONNX Runtime native libs (~15–40+ MB dynamic/static depending on EPs) + model weights (~0.2–3 MB for YuNet/UltraFace/BlazeFace) | Requires C++/native `onnxruntime` binaries or downloading at build; supports CoreML EP on macOS, DirectML on Windows, CPU fallback | Very high accuracy (especially **YuNet** / **SCRFD**); handles angled/smaller faces and gives 5 facial landmarks (eyes/nose/mouth) for tight head framing |
| **`tract-onnx` + ONNX model** (e.g., UltraFace / BlazeFace) | Pure-Rust ONNX inference engine | Medium: no C++ runtime, adds Rust compile deps + small `.onnx` model (~0.2–1.5 MB) | 100% pure Rust, easiest cross-compilation; slower CPU inference than `ort` and some newer ONNX ops may require model export tweaks | Good for single-shot avatar import (runs once per upload, so 30–150 ms is negligible); operator support must be tested per model |
| **`rustface`** (SeetaFace port) | Pure-Rust multi-view boosted cascade classifier (non-CNN) | Small–Medium: pure Rust crate + bundled SeetaFace cascade `.bin` model | Pure Rust, zero C++ runtime | Legacy detector: fast on upright frontal faces, noticeably weaker on tilted/profile/occluded faces or strong lighting compared to CNN detectors |
| **`opencv`** (OpenCV DNN / Haar / YuNet) | Rust bindings to system C++ OpenCV | Very heavy dev/distribution burden | Requires preinstalled OpenCV C++ libs (`brew install opencv`) or complex static bundling — poor fit for single-file self-contained `install-mac.sh` user builds | Fast and accurate (especially OpenCV YuNet), but build fragility is high |
| **macOS Apple Vision FFI (`VNDetectFaceRectanglesRequest`)** | Objective-C / `objc2` call into macOS `Vision.framework` (on-device Neural Engine/CPU/GPU) | **~0 KB extra binary/model bloat** on macOS | **macOS-only** (not cross-platform for Windows/Linux); OneApp already uses `objc2 = "0.6"` for macOS cookies/toolbar | Very high accuracy, fast, respects Apple hardware/EXIF natively; returns normalized `VNFaceObservation.boundingBox` (`(0,0)` bottom-left) |
| **No ML / Manual Crop + Optional Center Default** | Default to centered crop (like `Ui::avatar`) with drag/zoom crop circle in settings | **0 KB** extra deps or models | Zero cross-platform, Gatekeeper, or model-license complexity; always works even for cartoons, pets, logos, or sunglasses | Cannot auto-frame an off-center full-body photo automatically on first pick |

**Key practical note across all detectors:** Even with face detection, detectors usually return a tight *face* box (forehead-to-chin) rather than a *head+hair* circle, so a heuristic padding factor (e.g., ~1.5x–2.0x upward/outward expansion) plus a **manual adjust/fallback UI** is still needed for non-human avatars (memes, logos, pets) or multi-person group photos.

---

## Part D — macOS Overlay Windows Rules (Apple Docs + CPUI macOS Code)

### 1. What CPUI `0.3.0` + `winit 0.30.13` Currently Does on macOS
Examining `cpui-0.3.0/src/app/view.rs`, `cpui-0.3.0/src/platform.rs`, `cpui-0.3.0/src/platform/apple.rs`, and `winit-0.30.13/src/platform_impl/macos/window_delegate.rs`:
- **Window class:** `winit` creates a standard **`NSWindow`** (`WinitWindow`), **not** an `NSPanel`.
- **`decorations(false)` + `transparent(true)`:**
  - `winit` strips the title bar (`NSWindowStyleMask::Borderless`), sets `window.setOpaque(false)` and `NSColor::clearColor()`, and CPUI sets `with_has_shadow(false)` (`src/app/view.rs:460`) so transparent regions are cleanly invisible.
- **`always_on_top(true)`:**
  - `winit` sets `window.setLevel(kCGFloatingWindowLevel)` (**level `3`**, `NSWindow.Level.floating`) (`window_delegate.rs:1533`).
- **`focused(false)`:**
  - CPUI skips `makeKeyAndOrderFront` and calls Cocoa `orderFront:` (`src/platform/apple.rs:192-204`) so opening the window does not immediately steal key focus.
  - **Caveat:** Because it is an `NSWindow` (not an `NSPanel` with `NSWindowStyleMaskNonactivatingPanel`), **clicking** an interactive speech bubble button (`Drank it` / `Later`) on a `winit` `NSWindow` will activate OneApp (`NSApplication`), pulling OneApp's active state/menu bar forward (and potentially pulling users out of another Space/full-screen app unless handled carefully).
- **`click_through(bool)`:**
  - Calls `window.setIgnoresMouseEvents(!hittest)` (`window_delegate.rs:1187-1190`).
  - **Important granularity rule:** `ignoresMouseEvents` is **per-window**, NOT per-pixel! While `click_through(true)` is active, the character/bubble cannot receive clicks or hover events on macOS through CPUI alone. Either:
    - clicks pass through everywhere until hovered/toggled, **or**
    - click-through is `false` for the small bounding window tightly wrapping only the buddy + speech bubble (so everything outside that window passes straight to underlying apps, while transparent corner pixels inside that small rect catch clicks unless shaped/split into two small windows or cursor-polled).
- **Spaces & Full-Screen Behavior in CPUI/`winit`:**
  - Searching both `cpui-0.3.0` and `winit-0.30.13` confirms **neither sets `NSWindow.collectionBehavior`** (`canJoinAllSpaces`, `fullScreenAuxiliary`, `moveToActiveSpace`). Therefore, by default, a CPUI `always_on_top(true)` window stays on the desktop Space where it opened and will **not** appear over other desktop Spaces or native macOS full-screen apps.

### 2. What macOS Allows (Apple Developer Documentation & AppKit Rules)
- **Floating above normal windows on the current Space:**
  - `NSWindow.Level.floating` (`kCGFloatingWindowLevel = 3`) keeps the window above regular app windows on the same desktop Space.
  - Higher AppKit/CoreGraphics levels exist (`.statusBar` = `25`, `.mainMenu` = `24`, `.popUpMenu` = `101`, `kCGScreenSaverWindowLevel` = `1000`).
- **Appearing across all Spaces (`Mission Control`):**
  - Requires `NSWindow.CollectionBehavior.canJoinAllSpaces` on the `NSWindow`/`NSPanel`.
  - Note from Apple docs: `moveToActiveSpace` is an alternative behavior (moves the window only when activated) rather than persistently staying visible across Space swipes (`canJoinAllSpaces`).
- **Appearing above Native Full-Screen Apps:**
  - Standard `NSWindow` instances at `.floating` generally do **not** render inside a dedicated full-screen app's Space unless configured with **`NSWindow.CollectionBehavior.fullScreenAuxiliary`** (often paired with **`NSPanel`** + **`NSWindowStyleMaskNonactivatingPanel`**, `hidesOnDeactivate = false`, and an elevated level such as `.floating` or `.statusBar`/`.mainMenu` depending on overlay needs).
  - Crucially, Apple documentation / AppKit architecture **allows** floating `NSPanel` overlays over full-screen Spaces — macOS does **not** force hiding them; apps like PixelFriend *choose* to hide during full-screen/calls by detecting full-screen state or window occlusion/presentation options (`NSApplicationPresentationOptions` / active window bounds).
  - Because `OneApp` is a normal Dock app (`NSApplicationActivationPolicyRegular`, unless converted or split into a helper), clicking a standard `NSWindow` switches active application focus and can switch away from a full-screen Space unless `.nonactivatingPanel` is used on an `NSPanel` via `objc2` / AppKit FFI.
- **Multiple Monitors & Work Areas:**
  - `Monitor.work_area` (`NSScreen.visibleFrame`) excludes the menu bar (which appears on all displays when *"Displays have separate Spaces"* is enabled, or primary only if disabled) and the Dock (which sits on one screen edge).
  - Moving a window across monitors with different DPI scales (`Retina 2x` vs external `1x`) works in CPUI's logical coordinate system (`Ui::monitors()`, `Ui::set_window_position`), and CPUI listens to `applicationDidChangeScreenParameters:`.

---

## Sources
- **PixelFriend Official Product Page:** https://www.aakashcreates.com/products/pixelfriend
- **PixelFriend Download Page:** https://www.aakashcreates.com/products/pixelfriend/download
- **PixelFriend GitHub Releases:** https://github.com/aakash-arumugam/pixelfriend-releases
- **Microsoft Store Listing (via web search):** https://apps.microsoft.com/detail/pixel-friend/9nxbj7g4x5qb
- **CPUI Crate & Local Source (`0.3.0`):** `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/cpui-0.3.0/` (`Cargo.toml`, `examples/overlay.rs`, `examples/windows.rs`, `examples/canvas.rs`, `src/lib.rs`, `src/app.rs`, `src/app/runner.rs`, `src/app/view.rs`, `src/window.rs`, `src/ui.rs`, `src/ui/image.rs`, `src/ui/avatar.rs`, `src/ui/canvas.rs`, `src/ui/painter.rs`, `src/ui/container.rs`, `src/paint.rs`, `src/file_dialog.rs`, `src/platform.rs`, `src/platform/apple.rs`, `src/platform/apple/delegate.rs`, `src/platform/apple/dock.rs`, `src/platform/screens.rs`)
- **CPUI Render Local Source (`0.3.0`):** `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/cpui-render-0.3.0/src/` (`draw/frame.rs`, `scale.rs`)
- **Winit Local Source (`0.30.13`):** `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/winit-0.30.13/src/platform_impl/macos/` (`window_delegate.rs`, `ffi.rs`)
- **CPUI Upstream Repo & Docs:** https://github.com/DEEIX-AI/cpui (`CHANGELOG.md`), https://cpui.io
- **Apple Developer Docs (via web search):** `NSWindow.CollectionBehavior` (`fullScreenAuxiliary`, `canJoinAllSpaces`, `moveToActiveSpace`), `NSWindow.Level`, `NSPanel` / `.nonactivatingPanel`, `NSApplication.ActivationPolicy.accessory`, `VNDetectFaceRectanglesRequest` & `VNImageRequestHandler`
- **Rust Face Detection & Image Docs (via web search):** `rustface` (`docs.rs`), `ort` / `tract` / `opencv` / `image` / `fast_image_resize` / `kamadak-exif`

---

## Verified List
- PixelFriend exists as an official Windows/Mac app by Aakash Arumugam (`aakashcreates.com/products/pixelfriend`, `mac-v1.0.01` `.dmg` and `windows-v1.0.5` `.exe` on GitHub), with `30`/`45`/`60`/`90` min intervals, working hours, offline-only design, `Drank it ✓` / `Later` speech bubble actions, and a fullscreen-respect toggle.
- `OneApp` uses `cpui = "0.3.0"` without `jpeg`/`webp` features and without `cpui-desktop`, and already uses `ui.open_window`, `ui.waker()`, and `objc2 = "0.6"`.
- CPUI `0.3.0` matches upstream `DEEIX-AI/cpui` `0.3.0` and includes `Window::named`, `Ui::open_window`, `Options::{decorations, transparent, always_on_top, click_through, focused, position}`, `Ui::{set_click_through, set_always_on_top, window_position, set_window_position, monitors, window_monitor, request_repaint, request_repaint_after, waker, show_file_dialog, file_dialog_outcome}`, `run_in_background`, `AppControl::reopened`, `Bitmap::{from_png, from_rgba, rgba}`, and `.overflow_hidden().rounded_full()` clipping around `Ui::image`.
- `Bitmap::from_jpeg` requires enabling CPUI's `jpeg` feature and does **not** apply EXIF orientation.
- `Painter` (`Ui::canvas`) cannot draw images; circular custom image heads must use `Ui::avatar`, `overflow_hidden().rounded_full()` + `Ui::image`, `Ui::custom_area` (`Frame::pixels_scaled` + `within_rounded`), or pre-masked RGBA pixels into `Bitmap::from_rgba`.
- Neither CPUI `0.3.0` nor `winit 0.30.13` sets `NSWindow.collectionBehavior` (`canJoinAllSpaces`, `fullScreenAuxiliary`) or creates an `NSPanel` with `.nonactivatingPanel` on macOS.
- On macOS, `ignoresMouseEvents` (`set_click_through`) is whole-window, not per-pixel alpha hit-testing.

## Unverified or Unknown List
- **PixelFriend exact walking geometry & multi-screen behavior:** Whether PixelFriend's character walks strictly along the bottom edge, pops in near a corner, or moves horizontally across the whole screen edge, and how its macOS `.dmg` handles multi-monitor setups and Spaces, was not directly observable without downloading and inspecting its `.dmg`/binary.
- **PixelFriend third-party/store-only claims:** Exact interactions attributed to the Microsoft Store description (double-click to celebrate, ambient sounds, 20-20-20 eye-care, per-pixel vs window click-through) come from search summaries rather than direct inspection of the live store HTML or running app.
- **Direct YouTube video content:** Search confirmed YouTube Shorts/tutorials exist (e.g., custom celebrity avatar demo), but the video streams themselves were not fetched or watched.
- **`cpui-desktop` 0.3.0 build & AppKit coexistence with OneApp:** Search confirmed `cpui-desktop = "0.3.0"` docs/CHANGELOG, but it was not fetched/compiled locally (`crates.io` unreachable inside sandbox), so any linker/Obj-C conflicts between `cpui-desktop::Tray` and OneApp's `wry` / `objc2` setup are unverified.
- **CPUI `winit` per-frame `set_window_position` smoothness + WebKit compositor interaction on macOS:** Moving a transparent `NSWindow` via `set_outer_position` at 60/120 Hz alongside a separate `Window::MAIN` hosting `WKWebView` child views has not been benchmarked or tested for stutter/focus glitches yet.
- **Non-activating `NSPanel` mutation on a `winit`-owned `NSWindow`:** While `objc2` can mutate `collectionBehavior` and `level` on a `winit` `NSWindow`, changing an already-instantiated `NSWindow` class/mask to `NSPanel` with `.nonactivatingPanel` is non-trivial/unverified via `winit` `RawWindowHandle` (vs spawning a dedicated `NSPanel` or keeping it non-focus-stealing only on hover/activation).
- **Exact `cpui-render` / `winit` behavior over macOS video-call apps (Teams/Zoom/Meet full-screen or presentation detection):** How macOS reports full-screen calls/presentations (`CGWindowListCopyWindowInfo` vs `NSWorkspace` / active window frame / `kCGWindowLayer`) and what Privacy permissions Screen Recording prompts would trigger if inspecting other apps' window titles were not tested.
