use std::sync::mpsc::{self, Sender};

use cpui::{
    App, AppControl, Color, Font, Key, LineCap, Monitor, Options, Path, Rect, StrokeStyle, Ui,
    Window,
};
use cpui_desktop::{Tray, TrayEvent, TrayItem, TrayMenu};

use crate::buddy;
use crate::buddy::compose::{AnimState, ComposedAvatar};

pub const DEFAULT_PROMPT: &str = "Have you filled your timesheet?";
pub const OVERLAY_WIDTH: f32 = 380.0;
pub const OVERLAY_HEIGHT: f32 = 560.0;
pub const BUDDY_DISPLAY_HEIGHT: f32 = 300.0;
pub const WALK_SPEED_PX_PER_SEC: f32 = 260.0;
pub const RUN_SPEED_PX_PER_SEC: f32 = 520.0;
pub const RUN_ANIM_SPEED_MULTIPLIER: f32 = 1.9;
pub const WALK_DECEL_DISTANCE_PX: f32 = 72.0;
pub const WALK_ACCEL_TIME_SECS: f32 = 0.25;
pub const START_EDGE_OVERLAP_PX: f32 = 145.0;
pub const THUMBS_UP_DURATION_SECS: f32 = 1.1;
pub const IDLE_DURATION_SECS: f32 = 25.0;
pub const STOP_WORK_AREA_FRACTION: f32 = 0.36;
pub const OFFSCREEN_MARGIN: f32 = 16.0;
pub const MAX_FRAME_DT_SECS: f32 = 0.05;

/// User decision emitted by the overlay speech bubble to the main application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuddyAction {
    OpenTimesheet,
    AlreadyFilled,
    Snooze,
}

/// Horizontal walk track derived from a monitor's work area (excluding Dock and menu bar):
/// enters immediately from the bottom-left edge, pauses left-of-center ("almost center"), and exits off-right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayTrack {
    pub start_x: f32,
    pub target_x: f32,
    pub exit_right_x: f32,
    pub y: f32,
}

impl OverlayTrack {
    pub fn from_work_area(work_area: Rect, (window_w, window_h): (f32, f32)) -> Self {
        let start_x = work_area.x - (window_w - START_EDGE_OVERLAP_PX).max(0.0);
        let desired_x = work_area.x + work_area.w * STOP_WORK_AREA_FRACTION - window_w * 0.5;
        let max_x = (work_area.right() - window_w).max(work_area.x);
        let target_x = desired_x.clamp(work_area.x, max_x);
        let exit_right_x = work_area.right() + OFFSCREEN_MARGIN;
        let y = (work_area.bottom() - window_h).max(work_area.y);
        Self {
            start_x,
            target_x,
            exit_right_x,
            y,
        }
    }

    /// Computes a walk track from a `Monitor` while respecting Dock placement (bottom/left/right)
    /// and multi-monitor layout: exits outside physical monitor bounds if no neighbor sits on the right.
    pub fn from_monitor(
        monitor: &Monitor,
        all_monitors: &[Monitor],
        window_size: (f32, f32),
    ) -> Self {
        let other_bounds: Vec<Rect> = all_monitors.iter().map(|m| m.bounds).collect();
        Self::from_monitor_rects(monitor.bounds, monitor.work_area, &other_bounds, window_size)
    }

    pub fn from_monitor_rects(
        bounds: Rect,
        work_area: Rect,
        other_monitor_bounds: &[Rect],
        window_size: (f32, f32),
    ) -> Self {
        let mut track = Self::from_work_area(work_area, window_size);
        let has_right_neighbor = other_monitor_bounds.iter().any(|other| {
            *other != bounds
                && other.x >= work_area.right() - 1.0
                && other.y < bounds.bottom()
                && other.bottom() > bounds.y
        });
        if !has_right_neighbor {
            track.exit_right_x = bounds.right().max(work_area.right()) + OFFSCREEN_MARGIN;
        }
        track
    }
}

/// Lifecycle and animation phase of the overlay buddy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum OverlayPhase {
    Inactive,
    WalkIn {
        x: f32,
        track: OverlayTrack,
        walk_secs: f32,
    },
    Idle {
        x: f32,
        track: OverlayTrack,
        idle_secs: f32,
    },
    Celebrate {
        x: f32,
        track: OverlayTrack,
        elapsed_secs: f32,
    },
    RunOut {
        x: f32,
        track: OverlayTrack,
        run_secs: f32,
    },
    WalkOut {
        x: f32,
        track: OverlayTrack,
        walk_secs: f32,
    },
}

/// Controller for the transparent, always-on-top, unfocused buddy overlay window.
pub struct BuddyOverlay {
    composed: ComposedAvatar,
    prompt: String,
    action_tx: Sender<BuddyAction>,
    phase: OverlayPhase,
    preview_only: bool,
    last_elapsed_secs: Option<f32>,
    track_synced: bool,
    preferred_monitor_bounds: Option<Rect>,
    last_work_area: Option<Rect>,
    last_window_pos: Option<(f32, f32)>,
}

impl BuddyOverlay {
    pub fn new(composed: ComposedAvatar, action_tx: Sender<BuddyAction>) -> Self {
        Self {
            composed,
            prompt: DEFAULT_PROMPT.to_owned(),
            action_tx,
            phase: OverlayPhase::Inactive,
            preview_only: false,
            last_elapsed_secs: None,
            track_synced: false,
            preferred_monitor_bounds: None,
            last_work_area: None,
            last_window_pos: None,
        }
    }

    pub fn set_composed(&mut self, composed: ComposedAvatar) {
        self.composed = composed;
    }

    pub fn window() -> Window {
        Window::named("buddy-overlay")
    }

    pub fn prompt(&self) -> &str {
        &self.prompt
    }

    pub fn set_prompt(&mut self, prompt: impl Into<String>) {
        let next = prompt.into();
        let trimmed = next.trim();
        self.prompt = if trimmed.is_empty() {
            DEFAULT_PROMPT.to_owned()
        } else {
            trimmed.to_owned()
        };
    }

    pub fn is_active(&self) -> bool {
        !matches!(self.phase, OverlayPhase::Inactive)
    }

    /// True only while the buddy is paused with its speech bubble visible.
    pub fn is_bubble_showing(&self) -> bool {
        matches!(self.phase, OverlayPhase::Idle { .. })
    }

    pub fn phase(&self) -> OverlayPhase {
        self.phase
    }

    /// Remembers the monitor where OneApp lives (or primary fallback) from an existing window
    /// (`Window::MAIN`) so initial overlay placement opens near the active work area, while still
    /// re-syncing live monitor/Dock geometry on frame 0 of each trigger.
    pub fn observe_monitors(&mut self, ui: &Ui<'_>) {
        if let Some(monitor) = ui
            .window_monitor()
            .or_else(|| select_monitor(ui, self.preferred_monitor_bounds))
        {
            self.preferred_monitor_bounds = Some(monitor.bounds);
            self.last_work_area = Some(monitor.work_area);
        }
    }

    /// Starts (or restarts) a scheduled walk-in cycle without taking focus.
    pub fn trigger(&mut self, app: &mut AppControl<'_>) {
        self.trigger_internal(app, false);
    }

    /// Runs the overlay as a preview without altering today's reminder schedule state.
    pub fn trigger_preview(&mut self, app: &mut AppControl<'_>) {
        self.trigger_internal(app, true);
    }

    fn trigger_internal(&mut self, app: &mut AppControl<'_>, preview_only: bool) {
        let initial_area = self
            .last_work_area
            .unwrap_or_else(|| Rect::new(0.0, 25.0, 1280.0, 775.0));
        let track = OverlayTrack::from_work_area(initial_area, (OVERLAY_WIDTH, OVERLAY_HEIGHT));

        self.preview_only = preview_only;
        self.phase = OverlayPhase::WalkIn {
            x: track.start_x,
            track,
            walk_secs: 0.0,
        };
        self.last_elapsed_secs = None;
        // Always re-read live monitors/work_area on frame 0 so Dock moves or display hot-plugs apply.
        self.track_synced = false;
        self.last_window_pos = None;

        let win = Self::window();
        if !app.windows().contains(&win) {
            app.open_window(
                win,
                overlay_options(track.start_x, track.y, OVERLAY_WIDTH, OVERLAY_HEIGHT),
            );
        }
        app.waker().wake();
    }

    /// Triggers the overlay directly for a known `work_area` (used in tests).
    #[cfg(test)]
    pub fn start_with_work_area(&mut self, work_area: Rect) -> OverlayTrack {
        let track = OverlayTrack::from_work_area(work_area, (OVERLAY_WIDTH, OVERLAY_HEIGHT));
        self.apply_synced_track(track, work_area);
        track
    }

    /// Syncs the overlay track against a specific `Monitor` and full monitor list.
    pub fn start_with_monitor(
        &mut self,
        monitor: &Monitor,
        all_monitors: &[Monitor],
    ) -> OverlayTrack {
        let track = OverlayTrack::from_monitor(monitor, all_monitors, (OVERLAY_WIDTH, OVERLAY_HEIGHT));
        self.apply_synced_track(track, monitor.work_area);
        track
    }

    fn apply_synced_track(&mut self, track: OverlayTrack, work_area: Rect) {
        self.last_work_area = Some(work_area);
        self.phase = OverlayPhase::WalkIn {
            x: track.start_x,
            track,
            walk_secs: 0.0,
        };
        self.last_elapsed_secs = None;
        self.track_synced = true;
        self.last_window_pos = None;
    }

    /// Advances the overlay state machine by `dt` seconds (clamped against frame spikes).
    pub fn step(&mut self, dt_secs: f32) {
        let dt = if dt_secs.is_finite() {
            dt_secs.clamp(0.0, MAX_FRAME_DT_SECS)
        } else {
            0.0
        };

        self.phase = match self.phase {
            OverlayPhase::Inactive => OverlayPhase::Inactive,
            OverlayPhase::WalkIn {
                x,
                track,
                walk_secs,
            } => {
                let remaining = (track.target_x - x).max(0.0);
                let speed_factor = if remaining < WALK_DECEL_DISTANCE_PX {
                    (remaining / WALK_DECEL_DISTANCE_PX).sqrt().max(0.28)
                } else {
                    1.0
                };
                let next_x = (x + WALK_SPEED_PX_PER_SEC * speed_factor * dt).min(track.target_x);
                if next_x >= track.target_x {
                    OverlayPhase::Idle {
                        x: track.target_x,
                        track,
                        idle_secs: 0.0,
                    }
                } else {
                    OverlayPhase::WalkIn {
                        x: next_x,
                        track,
                        walk_secs: walk_secs + dt * speed_factor,
                    }
                }
            }
            OverlayPhase::Idle {
                x,
                track,
                idle_secs,
            } => {
                let next_idle = idle_secs + dt;
                if next_idle >= IDLE_DURATION_SECS {
                    if !self.preview_only {
                        let _ = self.action_tx.send(BuddyAction::Snooze);
                    }
                    OverlayPhase::WalkOut {
                        x,
                        track,
                        walk_secs: 0.0,
                    }
                } else {
                    OverlayPhase::Idle {
                        x,
                        track,
                        idle_secs: next_idle,
                    }
                }
            }
            OverlayPhase::Celebrate {
                x,
                track,
                elapsed_secs,
            } => {
                let next_elapsed = elapsed_secs + dt;
                if next_elapsed >= THUMBS_UP_DURATION_SECS {
                    OverlayPhase::RunOut {
                        x,
                        track,
                        run_secs: 0.0,
                    }
                } else {
                    OverlayPhase::Celebrate {
                        x,
                        track,
                        elapsed_secs: next_elapsed,
                    }
                }
            }
            OverlayPhase::RunOut { x, track, run_secs } => {
                let accel = ((run_secs + dt) / WALK_ACCEL_TIME_SECS).clamp(0.35, 1.0);
                let next_x = x + RUN_SPEED_PX_PER_SEC * accel * dt;
                if next_x >= track.exit_right_x {
                    OverlayPhase::Inactive
                } else {
                    OverlayPhase::RunOut {
                        x: next_x,
                        track,
                        run_secs: run_secs + dt,
                    }
                }
            }
            OverlayPhase::WalkOut {
                x,
                track,
                walk_secs,
            } => {
                let accel = ((walk_secs + dt) / WALK_ACCEL_TIME_SECS).clamp(0.28, 1.0);
                let next_x = x + WALK_SPEED_PX_PER_SEC * accel * dt;
                if next_x >= track.exit_right_x {
                    OverlayPhase::Inactive
                } else {
                    OverlayPhase::WalkOut {
                        x: next_x,
                        track,
                        walk_secs: walk_secs + dt,
                    }
                }
            }
        };
    }

    fn emit_action_and_transition(&mut self, action: BuddyAction) {
        if !self.preview_only || action == BuddyAction::OpenTimesheet {
            let _ = self.action_tx.send(action);
        }
        if let OverlayPhase::Idle { x, track, .. } = self.phase {
            self.phase = match action {
                BuddyAction::AlreadyFilled => OverlayPhase::Celebrate {
                    x,
                    track,
                    elapsed_secs: 0.0,
                },
                BuddyAction::OpenTimesheet => OverlayPhase::RunOut {
                    x,
                    track,
                    run_secs: 0.0,
                },
                BuddyAction::Snooze => OverlayPhase::WalkOut {
                    x,
                    track,
                    walk_secs: 0.0,
                },
            };
        }
    }

    /// Click-through stays ON while walking/celebrating/running and turns OFF only while
    /// the speech bubble is showing (`Idle`).
    pub fn is_click_through(&self) -> bool {
        !self.is_bubble_showing()
    }

    /// Current logical `(x, y)` window position if active.
    pub fn position(&self) -> Option<(f32, f32)> {
        match self.phase {
            OverlayPhase::Inactive => None,
            OverlayPhase::WalkIn { x, track, .. }
            | OverlayPhase::Idle { x, track, .. }
            | OverlayPhase::Celebrate { x, track, .. }
            | OverlayPhase::RunOut { x, track, .. }
            | OverlayPhase::WalkOut { x, track, .. } => Some((x, track.y)),
        }
    }

    /// Builds and animates the overlay window UI each frame; closes the window and stops requesting
    /// repaints once the buddy finishes walking/running off screen.
    pub fn ui(&mut self, ui: &mut Ui<'_>) {
        if !self.track_synced {
            let monitors = ui.monitors();
            if let Some(monitor) = select_monitor(ui, self.preferred_monitor_bounds) {
                self.start_with_monitor(&monitor, monitors);
            }
            self.track_synced = true;
        }

        let now = ui.elapsed().as_secs_f32();
        let dt = match self.last_elapsed_secs {
            Some(prev) => (now - prev).max(0.0),
            None => 0.0,
        };
        self.last_elapsed_secs = Some(now);
        self.step(dt);

        if let Some((x, y)) = self.position()
            && self.last_window_pos != Some((x, y))
        {
            ui.set_window_position(x, y);
            self.last_window_pos = Some((x, y));
        }

        let bubble_visible = self.is_bubble_showing();
        if bubble_visible && ui.key_pressed(Key::Escape) {
            self.emit_action_and_transition(BuddyAction::Snooze);
            ui.waker().wake();
        }

        // Click-through is disabled ONLY while the speech bubble is showing.
        ui.set_click_through(self.is_click_through());

        let (anim, elapsed, facing_left, celebrate_secs) = match self.phase {
            OverlayPhase::Inactive => {
                ui.close_window();
                return;
            }
            OverlayPhase::WalkIn { walk_secs, .. } => (AnimState::Walk, walk_secs, false, None),
            OverlayPhase::Idle { idle_secs, .. } => (AnimState::Idle, idle_secs, false, None),
            OverlayPhase::Celebrate { elapsed_secs, .. } => {
                (AnimState::Idle, elapsed_secs, false, Some(elapsed_secs))
            }
            OverlayPhase::RunOut { run_secs, .. } => (
                AnimState::Walk,
                run_secs * RUN_ANIM_SPEED_MULTIPLIER,
                false,
                None,
            ),
            OverlayPhase::WalkOut { walk_secs, .. } => (AnimState::Walk, walk_secs, false, None),
        };

        let (frame_idx, _) = self.composed.frame_for_elapsed(anim, elapsed, facing_left);
        let mut chosen_action = None;

        ui.column().fill().items_center().px(8).children(|ui| {
            ui.spacer();
            if self.is_bubble_showing() {
                ui.column()
                    .w_fill()
                    .p(18)
                    .gap(12)
                    .bg_surface()
                    .bordered()
                    .rounded_lg()
                    .shadow_md()
                    .children(|ui| {
                        ui.text(&self.prompt).font_bold();
                        ui.column().w_fill().gap(8).children(|ui| {
                            if ui
                                .button("Yes, already filled")
                                .primary()
                                .w_fill()
                                .clicked()
                            {
                                chosen_action = Some(BuddyAction::AlreadyFilled);
                            }
                            if ui
                                .button("No, open Timesheet")
                                .outline()
                                .w_fill()
                                .clicked()
                            {
                                chosen_action = Some(BuddyAction::OpenTimesheet);
                            }
                            if ui
                                .button("Remind me in 10 min")
                                .ghost()
                                .w_fill()
                                .clicked()
                            {
                                chosen_action = Some(BuddyAction::Snooze);
                            }
                        });
                    });

                ui.canvas(26, 13).paint(|p| {
                    let surface = p.theme().surface;
                    let border = p.theme().border;
                    let mut fill = Path::new();
                    fill.move_to(2.0, 0.0);
                    fill.line_to(24.0, 0.0);
                    fill.line_to(13.0, 12.0);
                    fill.close();
                    p.fill_path(&fill, cpui::FillRule::NonZero, surface);

                    let mut edge = Path::new();
                    edge.move_to(2.0, 0.0);
                    edge.line_to(13.0, 12.0);
                    edge.line_to(24.0, 0.0);
                    p.stroke_path(&edge, StrokeStyle::new(1.0), border);
                });
            } else if let Some(celeb_t) = celebrate_secs {
                ui.canvas(156, 76).paint(move |p| {
                    paint_thumbs_up_badge(p, celeb_t);
                });
            }

            let bounce_pad = celebrate_secs
                .map(|t| (t * 14.0).sin().abs() * 8.0)
                .unwrap_or(0.0);
            self.composed
                .draw_frame(ui, anim, frame_idx, BUDDY_DISPLAY_HEIGHT, facing_left);
            if bounce_pad > 0.5 {
                ui.row().h(bounce_pad);
            }
        });

        if let Some(action) = chosen_action {
            self.emit_action_and_transition(action);
            ui.set_click_through(self.is_click_through());
            ui.waker().wake();
        }

        // Only keep requesting repaints while visible; closing stops all redraw work.
        if self.is_active() {
            ui.request_repaint();
        } else {
            ui.close_window();
        }
    }
}

fn paint_thumbs_up_badge(p: &mut cpui::Painter<'_>, elapsed_secs: f32) {
    let green = Color::hex(0x16A34A);
    let dark_outline = Color::hex(0x142234);
    let skin = Color::hex(0xF5C69C);
    let white = Color::hex(0xFFFFFF);
    let sparkle = Color::hex(0xFACC15);

    // Rounded green celebration pill + bottom pointer arrow toward the buddy
    p.rounded(Rect::new(6.0, 4.0, 144.0, 56.0), 18.0, green);
    let mut tip = Path::new();
    tip.move_to(70.0, 60.0);
    tip.line_to(86.0, 60.0);
    tip.line_to(78.0, 72.0);
    tip.close();
    p.fill_path(&tip, cpui::FillRule::NonZero, green);

    // Hoodie sleeve cuff
    p.rounded(Rect::new(20.0, 30.0, 12.0, 22.0), 3.0, dark_outline);
    p.rect(Rect::new(22.0, 32.0, 8.0, 18.0), Color::hex(0x26B866));

    // Cartoon thumbs-up hand facing right
    let mut hand = Path::new();
    hand.move_to(32.0, 30.0);
    hand.line_to(39.0, 14.0);
    hand.quad_to(43.0, 10.0, 46.0, 15.0);
    hand.line_to(45.0, 27.0);
    hand.line_to(56.0, 27.0);
    hand.quad_to(60.0, 27.0, 59.0, 33.0);
    hand.line_to(57.0, 47.0);
    hand.quad_to(56.0, 51.0, 51.0, 51.0);
    hand.line_to(32.0, 51.0);
    hand.close();
    p.fill_path(&hand, cpui::FillRule::NonZero, skin);
    p.stroke_path(
        &hand,
        StrokeStyle::new(2.2).cap(LineCap::Round),
        dark_outline,
    );

    // Sparkle accents pulsing gently
    let r = 2.0 + ((elapsed_secs * 10.0).sin().abs()) * 1.4;
    p.circle((14.0, 14.0), r, 1.5, sparkle);
    p.circle((142.0, 16.0), r * 0.9, 1.5, sparkle);

    p.text(Font::ui(15.0).bold(), (66.0, 22.0), "Awesome!", white);
}

pub fn overlay_options(x: f32, y: f32, width: f32, height: f32) -> Options {
    Options::new("OneApp Buddy")
        .size(width, height)
        .resizable(false)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .focused(false)
        .click_through(true)
        .skip_taskbar(true)
        .position(x, y)
}

fn select_monitor(ui: &Ui<'_>, preferred_bounds: Option<Rect>) -> Option<Monitor> {
    let monitors = ui.monitors();
    let entries: Vec<(Rect, bool)> = monitors.iter().map(|m| (m.bounds, m.primary)).collect();
    pick_monitor_index(&entries, preferred_bounds)
        .and_then(|idx| monitors.get(idx).copied())
        .or_else(|| ui.window_monitor())
}

fn pick_monitor_index(entries: &[(Rect, bool)], preferred_bounds: Option<Rect>) -> Option<usize> {
    if let Some(pref) = preferred_bounds
        && let Some(idx) = entries.iter().position(|(bounds, _)| *bounds == pref)
    {
        return Some(idx);
    }
    entries
        .iter()
        .position(|(_, primary)| *primary)
        .or(if entries.is_empty() { None } else { Some(0) })
}

struct BuddyDemoApp {
    overlay: BuddyOverlay,
    action_rx: mpsc::Receiver<BuddyAction>,
    tray: Option<Tray>,
    started: bool,
    tray_initialized: bool,
    last_phase_name: &'static str,
}

impl BuddyDemoApp {
    fn new(composed: ComposedAvatar, prompt: Option<String>) -> Self {
        let (action_tx, action_rx) = mpsc::channel();
        let mut overlay = BuddyOverlay::new(composed, action_tx);
        if let Some(custom_prompt) = prompt {
            overlay.set_prompt(custom_prompt);
        }
        Self {
            overlay,
            action_rx,
            tray: None,
            started: false,
            tray_initialized: false,
            last_phase_name: "Inactive",
        }
    }

    fn phase_name(&self) -> &'static str {
        match self.overlay.phase() {
            OverlayPhase::Inactive => "Inactive",
            OverlayPhase::WalkIn { .. } => "WalkIn",
            OverlayPhase::Idle { .. } => "Idle",
            OverlayPhase::Celebrate { .. } => "Celebrate",
            OverlayPhase::RunOut { .. } => "RunOut",
            OverlayPhase::WalkOut { .. } => "WalkOut",
        }
    }
}

impl App for BuddyDemoApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.window() == BuddyOverlay::window() {
            self.overlay.ui(ui);
            let name = self.phase_name();
            if name != self.last_phase_name {
                self.last_phase_name = name;
                eprintln!(
                    "buddy-demo: phase={name} bubble={} click_through={} pos={:?}",
                    self.overlay.is_bubble_showing(),
                    self.overlay.is_click_through(),
                    self.overlay.position()
                );
            }
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if !self.tray_initialized {
            self.tray_initialized = true;
            let icon = buddy::tray_template_icon();
            match Tray::new("com.bytestrone.oneapp.buddy-demo", &icon) {
                Ok(tray) => {
                    tray.wake_with(app.waker());
                    tray.set_tooltip("OneApp Buddy Demo");
                    tray.set_menu(
                        &TrayMenu::new()
                            .item(TrayItem::new("test_buddy", "Test buddy now"))
                            .separator()
                            .item(TrayItem::new("quit", "Quit")),
                    );
                    self.tray = Some(tray);
                }
                Err(err) => {
                    eprintln!("buddy-demo: tray unavailable ({err})");
                }
            }
        }
        if !self.started {
            self.started = true;
            self.overlay.trigger(app);
            eprintln!(
                "buddy-demo: triggered WalkIn (focused=false, prompt=\"{}\")",
                self.overlay.prompt()
            );
        }
        for action in self.action_rx.try_iter() {
            match action {
                BuddyAction::OpenTimesheet => {
                    eprintln!(
                        "buddy-demo: received BuddyAction::OpenTimesheet -> would focus main window & switch to Timesheet tab"
                    );
                }
                BuddyAction::AlreadyFilled => {
                    eprintln!("buddy-demo: received BuddyAction::AlreadyFilled -> marked today done");
                }
                BuddyAction::Snooze => {
                    eprintln!("buddy-demo: received BuddyAction::Snooze -> snoozed for 10 min");
                }
            }
        }
        let events: Vec<_> = self.tray.iter().flat_map(Tray::events).collect();
        for event in events {
            match event {
                TrayEvent::Clicked => self.overlay.trigger(app),
                TrayEvent::Menu(id) if id == "test_buddy" => self.overlay.trigger(app),
                TrayEvent::Menu(id) if id == "quit" => app.quit(),
                _ => {}
            }
        }
    }
}

/// Runs the standalone `--buddy-demo` overlay without opening a main window or taking keyboard focus.
pub fn run_demo() -> Result<(), String> {
    let composed = buddy::load_default_composed_avatar()?;
    let prompt = std::env::args()
        .find_map(|arg| arg.strip_prefix("--buddy-prompt=").map(ToOwned::to_owned));
    let options = Options::new("OneApp Buddy Demo");
    cpui::run_in_background(options, BuddyDemoApp::new(composed, prompt))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buddy::head::load_builtin_default_head;
    use crate::buddy::pack::load_builtin_default_pack;
    use cpui::{Bitmap, ClipboardImage, Context, Offscreen, Theme};
    use std::fs;
    use std::path::PathBuf;

    fn make_overlay() -> (BuddyOverlay, mpsc::Receiver<BuddyAction>) {
        let pack = load_builtin_default_pack().unwrap();
        let head = load_builtin_default_head().unwrap();
        let (tx, rx) = mpsc::channel();
        let overlay = BuddyOverlay::new(ComposedAvatar::from_pack_and_head(&pack, &head), tx);
        (overlay, rx)
    }

    struct OverlayHarnessApp {
        overlay: BuddyOverlay,
    }

    impl App for OverlayHarnessApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            self.overlay.ui(ui);
        }
    }

    fn advance_to_idle(overlay: &mut BuddyOverlay) -> OverlayTrack {
        let work_area = Rect::new(0.0, 25.0, 1000.0, 775.0);
        let track = overlay.start_with_work_area(work_area);
        let distance_in = track.target_x - track.start_x;
        let steps = (distance_in / (WALK_SPEED_PX_PER_SEC * 0.05)).ceil() as usize + 30;
        for _ in 0..steps {
            overlay.step(0.05);
        }
        assert!(matches!(overlay.phase(), OverlayPhase::Idle { .. }));
        assert!(overlay.is_bubble_showing());
        assert!(!overlay.is_click_through());
        track
    }

    fn click_point(ctx: &mut Context, target: &mut Offscreen, app: &mut OverlayHarnessApp, x: f32, y: f32) {
        ctx.input.pointer = Some((x, y));
        ctx.input.pressed = true;
        ctx.input.down = true;
        ctx.frame(target, app);
        ctx.input.pointer = Some((x, y));
        ctx.input.released = true;
        ctx.input.down = false;
        ctx.frame(target, app);
    }

    fn save_offscreen_png(target: &Offscreen, filename: &str) {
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
            .join(filename);
        fs::write(path, png).unwrap();
    }

    #[test]
    fn track_starts_bottom_left_and_stops_left_of_center() {
        let work_area = Rect::new(0.0, 25.0, 1440.0, 800.0);
        let track = OverlayTrack::from_work_area(work_area, (OVERLAY_WIDTH, OVERLAY_HEIGHT));
        let exact_center_x = work_area.x + (work_area.w - OVERLAY_WIDTH) * 0.5;
        assert!(track.start_x < work_area.x);
        assert!(track.target_x > work_area.x);
        assert!(track.target_x < exact_center_x, "must stop almost center, not past center");
        assert!(track.exit_right_x > work_area.right());
        assert_eq!(track.y, 825.0 - OVERLAY_HEIGHT);
        const { assert!(BUDDY_DISPLAY_HEIGHT >= 200.0); }
    }

    #[test]
    fn click_through_turns_off_only_while_bubble_is_showing() {
        let (mut overlay, rx) = make_overlay();
        let track = overlay.start_with_work_area(Rect::new(0.0, 25.0, 1000.0, 775.0));

        assert!(!overlay.is_bubble_showing());
        assert!(overlay.is_click_through());

        let walk_in_steps =
            ((track.target_x - track.start_x) / (WALK_SPEED_PX_PER_SEC * 0.05)).ceil() as usize + 30;
        for _ in 0..walk_in_steps {
            overlay.step(0.05);
        }
        assert!(overlay.is_bubble_showing());
        assert!(!overlay.is_click_through());

        let idle_steps = (IDLE_DURATION_SECS / 0.05).round() as usize + 1;
        for _ in 0..idle_steps {
            overlay.step(0.05);
        }
        assert_eq!(rx.try_recv().ok(), Some(BuddyAction::Snooze));
        assert!(!overlay.is_bubble_showing());
        assert!(overlay.is_click_through());
        assert!(matches!(overlay.phase(), OverlayPhase::WalkOut { .. }));

        let walk_out_steps =
            ((track.exit_right_x - track.target_x) / (WALK_SPEED_PX_PER_SEC * 0.05)).ceil()
                as usize
                + 20;
        for _ in 0..walk_out_steps {
            overlay.step(0.05);
        }
        assert_eq!(overlay.phase(), OverlayPhase::Inactive);
        assert!(overlay.is_click_through());
    }

    #[test]
    fn yes_triggers_thumbs_up_celebration_then_runs_right() {
        let (mut overlay, rx) = make_overlay();
        let track = advance_to_idle(&mut overlay);

        overlay.emit_action_and_transition(BuddyAction::AlreadyFilled);
        assert_eq!(rx.try_recv().ok(), Some(BuddyAction::AlreadyFilled));
        assert!(!overlay.is_bubble_showing());
        assert!(overlay.is_click_through());
        assert!(matches!(overlay.phase(), OverlayPhase::Celebrate { .. }));

        // Render thumbs-up frame for visual inspection
        let mut target = Offscreen::new(OVERLAY_WIDTH, OVERLAY_HEIGHT, 1.0).unwrap();
        let mut app = OverlayHarnessApp { overlay };
        let mut ctx = Context::new(Theme::light());
        ctx.frame(&mut target, &mut app);
        save_offscreen_png(&target, "buddy-thumbs-up-render.png");

        // Celebrate holds for ~1.1s then switches to RunOut moving right at RUN_SPEED_PX_PER_SEC
        let celeb_steps = (THUMBS_UP_DURATION_SECS / 0.05).ceil() as usize + 1;
        for _ in 0..celeb_steps {
            app.overlay.step(0.05);
        }
        assert!(matches!(app.overlay.phase(), OverlayPhase::RunOut { .. }));

        let x_before = app.overlay.position().unwrap().0;
        app.overlay.step(0.05);
        let x_after = app.overlay.position().unwrap().0;
        assert!(x_after > x_before, "RunOut must move right toward exit");

        let run_steps =
            ((track.exit_right_x - track.target_x) / (RUN_SPEED_PX_PER_SEC * 0.05)).ceil() as usize
                + 15;
        for _ in 0..run_steps {
            app.overlay.step(0.05);
        }
        assert_eq!(app.overlay.phase(), OverlayPhase::Inactive);
    }

    #[test]
    fn prompt_is_configurable_and_defaults_correctly() {
        let (mut overlay, _) = make_overlay();
        assert_eq!(overlay.prompt(), "Have you filled your timesheet?");
        overlay.set_prompt("Custom check-in prompt");
        assert_eq!(overlay.prompt(), "Custom check-in prompt");
        overlay.set_prompt("   ");
        assert_eq!(overlay.prompt(), "Have you filled your timesheet?");
    }

    #[test]
    fn speech_bubble_buttons_and_escape_send_actions_through_channel() {
        // Vertical order inside 300 x 430: bottom 430 -> buddy (216px: 214..430) -> tail (10px) -> card
        let mut target = Offscreen::new(OVERLAY_WIDTH, OVERLAY_HEIGHT, 1.0).unwrap();

        let test_cases = [
            ("Yes, already filled", BuddyAction::AlreadyFilled, 133.0_f32),
            ("No, open Timesheet", BuddyAction::OpenTimesheet, 173.0_f32),
            ("Remind me in 10 min", BuddyAction::Snooze, 213.0_f32),
        ];

        for (label, expected_action, guess_y) in test_cases {
            let (mut overlay, rx) = make_overlay();
            advance_to_idle(&mut overlay);
            let mut app = OverlayHarnessApp { overlay };
            let mut ctx = Context::new(Theme::light());

            let out = ctx.frame(&mut target, &mut app);
            assert_eq!(out.click_through, Some(false), "{label}: click_through must be false while bubble shows");

            if expected_action == BuddyAction::AlreadyFilled {
                save_offscreen_png(&target, "buddy-bubble-render.png");
            }

            let mut received = None;
            for dy in [0.0_f32, -4.0, 4.0, -8.0, 8.0] {
                if app.overlay.is_bubble_showing() {
                    click_point(&mut ctx, &mut target, &mut app, OVERLAY_WIDTH * 0.5, guess_y + dy);
                    if let Ok(act) = rx.try_recv() {
                        received = Some(act);
                        break;
                    }
                }
            }
            assert_eq!(received, Some(expected_action), "failed to click button \"{label}\"");
            assert!(!app.overlay.is_bubble_showing(), "{label}: bubble must hide after click");
            assert!(app.overlay.is_click_through(), "{label}: click_through must return to true");
            match expected_action {
                BuddyAction::AlreadyFilled => {
                    assert!(matches!(app.overlay.phase(), OverlayPhase::Celebrate { .. }));
                }
                BuddyAction::OpenTimesheet => {
                    assert!(matches!(app.overlay.phase(), OverlayPhase::RunOut { .. }));
                }
                BuddyAction::Snooze => {
                    assert!(matches!(app.overlay.phase(), OverlayPhase::WalkOut { .. }));
                }
            }
        }

        // Escape = Snooze
        let (mut overlay, rx) = make_overlay();
        advance_to_idle(&mut overlay);
        let mut app = OverlayHarnessApp { overlay };
        let mut ctx = Context::new(Theme::light());
        ctx.frame(&mut target, &mut app);
        ctx.input.push_key(Key::Escape);
        let out = ctx.frame(&mut target, &mut app);
        assert_eq!(rx.try_recv().ok(), Some(BuddyAction::Snooze));
        assert_eq!(out.click_through, Some(true));
        assert!(matches!(app.overlay.phase(), OverlayPhase::WalkOut { .. }));
    }

    #[test]
    fn preview_mode_never_emits_done_or_snooze_actions() {
        let (mut overlay, rx) = make_overlay();
        overlay.preview_only = true;
        let track = overlay.start_with_work_area(Rect::new(0.0, 25.0, 1000.0, 775.0));
        overlay.preview_only = true;

        let steps = ((track.target_x - track.start_x) / (WALK_SPEED_PX_PER_SEC * 0.05)).ceil()
            as usize
            + 30;
        for _ in 0..steps {
            overlay.step(0.05);
        }
        assert!(overlay.is_bubble_showing());

        overlay.emit_action_and_transition(BuddyAction::AlreadyFilled);
        assert!(rx.try_recv().is_err(), "preview mode must not alter reminder state");
        assert!(matches!(overlay.phase(), OverlayPhase::Celebrate { .. }));
    }

    #[test]
    fn multi_monitor_and_dock_positions_keep_track_safe() {
        let m1_bounds = Rect::new(0.0, 0.0, 1440.0, 900.0);
        let m1_right_dock = Rect::new(0.0, 25.0, 1370.0, 875.0);
        let m2_bounds = Rect::new(1440.0, 0.0, 1920.0, 1080.0);
        let m2_bottom_dock = Rect::new(1440.0, 25.0, 1920.0, 995.0);
        let all_bounds = [m1_bounds, m2_bounds];

        // Monitor 2 selected when preferred_bounds matches it (e.g. OneApp window is on Monitor 2)
        let entries = [(m1_bounds, true), (m2_bounds, false)];
        assert_eq!(pick_monitor_index(&entries, Some(m2_bounds)), Some(1));
        let track_m2 = OverlayTrack::from_monitor_rects(
            m2_bounds,
            m2_bottom_dock,
            &all_bounds,
            (OVERLAY_WIDTH, OVERLAY_HEIGHT),
        );
        assert_eq!(track_m2.y, m2_bottom_dock.bottom() - OVERLAY_HEIGHT);
        assert!(track_m2.start_x < m2_bounds.x);
        assert!(track_m2.exit_right_x > m2_bounds.right());
        assert!(track_m2.target_x < m2_bottom_dock.x + (m2_bottom_dock.w - OVERLAY_WIDTH) * 0.5);

        // Left Dock: spawns at left edge of work area (not behind the Dock) and exits off right
        let m1_left_dock = Rect::new(70.0, 25.0, 1370.0, 875.0);
        let single_entries = [(m1_bounds, true)];
        assert_eq!(pick_monitor_index(&single_entries, Some(m2_bounds)), Some(0));
        let track_left_dock = OverlayTrack::from_monitor_rects(
            m1_bounds,
            m1_left_dock,
            &[m1_bounds],
            (OVERLAY_WIDTH, OVERLAY_HEIGHT),
        );
        assert!(track_left_dock.start_x < m1_left_dock.x);
        assert!(track_left_dock.start_x + OVERLAY_WIDTH > m1_left_dock.x);
        assert!(track_left_dock.target_x >= m1_left_dock.x);
        assert!(track_left_dock.exit_right_x > m1_bounds.right());

        // Right Dock with NO right neighbor exits outside bounds.right(), not inside the Dock
        let track_right_dock = OverlayTrack::from_monitor_rects(
            m1_bounds,
            m1_right_dock,
            &[m1_bounds],
            (OVERLAY_WIDTH, OVERLAY_HEIGHT),
        );
        assert!(track_right_dock.exit_right_x > m1_bounds.right());
    }
}
