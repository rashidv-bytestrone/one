use std::collections::HashSet;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use cpui::{
    App, AppControl, Bitmap, CursorIcon, IconName, Key, Options, Response, Shortcut, Theme, Ui,
    Window,
};
use cpui_desktop::{Tray, TrayEvent, TrayItem, TrayMenu};

use crate::buddy;
use crate::buddy::overlay::{BuddyAction, BuddyOverlay};
use crate::buddy::schedule::BuddyScheduler;
use crate::buddy::settings::BuddySettingsController;

use crate::config::{
    AppConfig, AppEntry, AppIcon, ThemeMode, build_app_url, default_apps, make_app_id,
    normalize_slug,
};
use crate::webview::{AuthPageState, WebEvent, WebViewPool};

const DEFAULT_TOP_BAR_HEIGHT: f32 = 40.0;

#[derive(Debug, Default)]
struct AppFormState {
    editing_id: Option<String>,
    name: String,
    slug: String,
    icon: AppIcon,
    error: Option<String>,
}

impl AppFormState {
    fn reset_new(&mut self, prefill_slug: &str) {
        self.editing_id = None;
        self.slug = normalize_slug(prefill_slug);
        self.name = if self.slug.is_empty() {
            String::new()
        } else {
            title_case_slug(&self.slug)
        };
        self.icon = AppIcon::Modules;
        self.error = None;
    }

    fn load_for_edit(&mut self, app: &AppEntry) {
        self.editing_id = Some(app.id.clone());
        self.name = app.name.clone();
        self.slug = app.slug.clone();
        self.icon = app.icon;
        self.error = None;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SettingsTab {
    #[default]
    Apps,
    Buddy,
    General,
}

pub struct OneBytestroneApp {
    config: AppConfig,
    pool: WebViewPool,
    logo: Option<Bitmap>,
    dock_icon_applied: bool,
    toolbar_applied: bool,
    loading_ids: HashSet<String>,
    current_urls: std::collections::HashMap<String, String>,
    auth_unlocked: bool,
    auth_status_label: String,
    show_quick_switcher: bool,
    switcher_query: String,
    form: AppFormState,
    webview_error: Option<String>,
    appearance_applied: bool,
    confirm_sign_out: bool,
    settings_tab: SettingsTab,
    top_bar_hint: Option<&'static str>,
    pending_compositor_refresh: Option<String>,
    tray: Option<Tray>,
    tray_initialized: bool,
    login_agent_synced: bool,
    main_window_options: Options,
    main_window_opened: bool,
    buddy_overlay: BuddyOverlay,
    buddy_action_rx: mpsc::Receiver<BuddyAction>,
    buddy_settings: BuddySettingsController,
    pending_buddy_preview_now: bool,
    scheduler: Option<BuddyScheduler>,
    buddy_filled_today: bool,
    buddy_snoozed_until: Option<Instant>,
}

impl OneBytestroneApp {
    pub fn new(
        logo: Option<Bitmap>,
        main_window_options: Options,
        start_in_background: bool,
    ) -> Self {
        let config = AppConfig::load();
        let auto_select = config.has_signed_in;
        let auth_unlocked = config.has_signed_in;
        let auth_status_label = if config.has_signed_in {
            "Signed in with Microsoft".to_owned()
        } else {
            "Sign in with Microsoft (choose 'Yes' on 'Stay signed in?')".to_owned()
        };
        let buddy_settings = BuddySettingsController::load(
            &buddy::buddy_config_path(),
            &buddy::buddy_packs_dir(),
            &buddy::buddy_heads_dir(),
        );
        let (action_tx, buddy_action_rx) = mpsc::channel();
        let mut buddy_overlay = BuddyOverlay::new(buddy_settings.active_composed.clone(), action_tx);
        buddy_overlay.set_prompt(buddy_settings.config.bubble_text.clone());
        Self {
            config,
            pool: WebViewPool::new(auto_select),
            logo,
            dock_icon_applied: false,
            toolbar_applied: false,
            loading_ids: HashSet::new(),
            current_urls: std::collections::HashMap::new(),
            auth_unlocked,
            auth_status_label,
            show_quick_switcher: false,
            switcher_query: String::new(),
            form: AppFormState::default(),
            webview_error: None,
            appearance_applied: false,
            confirm_sign_out: false,
            settings_tab: SettingsTab::Apps,
            top_bar_hint: None,
            pending_compositor_refresh: None,
            tray: None,
            tray_initialized: false,
            login_agent_synced: false,
            main_window_options,
            main_window_opened: start_in_background,
            buddy_overlay,
            buddy_action_rx,
            buddy_settings,
            pending_buddy_preview_now: false,
            scheduler: None,
            buddy_filled_today: false,
            buddy_snoozed_until: None,
        }
    }

    fn open_or_focus_main_window(&self, app: &mut AppControl<'_>) {
        if !app.windows().contains(&Window::MAIN) {
            app.open_window(Window::MAIN, self.main_window_options.clone());
        } else {
            app.show_window(Window::MAIN);
        }
        app.focus_window(Window::MAIN);
    }

    fn select_timesheet_tab(&mut self) {
        if let Some(id) = find_timesheet_app_id(&self.config.apps) {
            self.activate_app(&id);
        }
    }

    fn apply_buddy_action(&mut self, action: BuddyAction) -> bool {
        match action {
            BuddyAction::OpenTimesheet => {
                self.select_timesheet_tab();
                true
            }
            BuddyAction::AlreadyFilled => {
                self.buddy_filled_today = true;
                self.buddy_snoozed_until = None;
                if let Some(scheduler) = &self.scheduler {
                    scheduler.record_done_today();
                }
                false
            }
            BuddyAction::Snooze => {
                self.buddy_snoozed_until = Some(Instant::now() + Duration::from_secs(600));
                if let Some(scheduler) = &self.scheduler {
                    scheduler.record_snooze();
                }
                false
            }
        }
    }

    fn active_app(&self) -> Option<&AppEntry> {
        let id = self.config.active_app_id.as_deref()?;
        self.config
            .apps
            .iter()
            .find(|a| a.id == id)
            .or_else(|| self.config.apps.first())
    }

    fn activate_app(&mut self, id: &str) {
        if self.config.apps.iter().any(|a| a.id == id) {
            self.config.active_app_id = Some(id.to_owned());
            #[cfg(not(test))]
            self.config.save();
            if self.pool.has_view(id) {
                self.pending_compositor_refresh = Some(id.to_owned());
            }
        }
        self.show_quick_switcher = false;
        self.switcher_query.clear();
    }

    fn activate_by_index(&mut self, index_1_based: usize) {
        if let Some(app) = index_1_based
            .checked_sub(1)
            .and_then(|idx| self.config.apps.get(idx))
        {
            let id = app.id.clone();
            self.activate_app(&id);
        }
    }

    fn open_add_app_window(&mut self, ui: &mut Ui<'_>, prefill_slug: &str) {
        self.form.reset_new(prefill_slug);
        let options = Options::new("Add App")
            .size(440, 430)
            .resizable(false)
            .parent(Window::MAIN);
        ui.open_window(Self::add_app_window(), options);
    }

    fn open_edit_app_window(&mut self, ui: &mut Ui<'_>, app: &AppEntry) {
        self.form.load_for_edit(app);
        let options = Options::new("Edit App")
            .size(440, 430)
            .resizable(false)
            .parent(Window::MAIN);
        ui.open_window(Self::add_app_window(), options);
    }

    fn open_manage_window(&mut self, ui: &mut Ui<'_>) {
        self.confirm_sign_out = false;
        self.buddy_settings
            .reload_packs(&buddy::buddy_packs_dir(), &buddy::buddy_heads_dir());
        let options = Options::new("Settings — OneApp")
            .size(620, 680)
            .min_size(500, 480)
            .parent(Window::MAIN);
        ui.open_window(Self::manage_window(), options);
    }

    fn add_app_window() -> Window {
        Window::named("add_app")
    }

    fn manage_window() -> Window {
        Window::named("manage_apps")
    }

    fn crop_window() -> Window {
        Window::named("buddy-head-crop")
    }

    fn process_web_events(&mut self, ui: &mut Ui<'_>) {
        for event in self.pool.drain_events() {
            match event {
                WebEvent::PageStarted { app_id, url } => {
                    crate::webview::log_page_event("start", &app_id, &url);
                    self.loading_ids.insert(app_id.clone());
                    self.current_urls.insert(app_id, url);
                }
                WebEvent::PageFinished { app_id, url } => {
                    crate::webview::log_page_event("finish", &app_id, &url);
                    let is_active = self.config.active_app_id.as_deref() == Some(app_id.as_str());
                    self.loading_ids.remove(&app_id);
                    self.current_urls.insert(app_id.clone(), url);
                    if is_active && self.auth_unlocked {
                        self.pending_compositor_refresh = Some(app_id);
                        self.pool.persist_session_cookies(false);
                        ui.request_repaint();
                    }
                }
                WebEvent::AuthState { app_id, state }
                    if self.config.active_app_id.as_deref() == Some(app_id.as_str()) =>
                {
                    match state {
                    AuthPageState::MicrosoftLogin => {
                        self.auth_status_label =
                            "Complete Microsoft sign-in to unlock all apps".to_owned();
                    }
                    AuthPageState::AppLoginScreen => {
                        self.auth_status_label =
                            "Signing in with your Microsoft account…".to_owned();
                    }
                    AuthPageState::Authenticated => {
                        let was_signed_in = self.config.has_signed_in;
                        let was_unlocked = self.auth_unlocked;
                        self.auth_unlocked = true;
                        self.auth_status_label = "Signed in with Microsoft".to_owned();
                        if !was_unlocked {
                            self.pending_compositor_refresh = Some(app_id.clone());
                            ui.request_repaint();
                        }
                        if !was_signed_in {
                            self.config.has_signed_in = true;
                            self.config.save();
                            ui.toast("Signed in with Microsoft")
                                .description("All Bytestrone apps are now unlocked.")
                                .success();
                        }
                        self.pool.set_auto_select_account(true);
                        self.pool.persist_session_cookies(true);
                    }
                    }
                }
                WebEvent::AuthState { .. } => {}
                WebEvent::OpenedExternal(url) => {
                    ui.toast("Opened in default browser").description(url);
                }
                WebEvent::Shortcut(cmd) => match cmd.as_str() {
                    "quick_switcher" if self.auth_unlocked => {
                        self.show_quick_switcher = !self.show_quick_switcher;
                        if self.show_quick_switcher {
                            self.switcher_query.clear();
                            self.pool.hide_all();
                        }
                    }
                    "add_app" if self.auth_unlocked => {
                        self.open_add_app_window(ui, "");
                    }
                    "reload" => {
                        if let Some(id) = self.config.active_app_id.clone() {
                            self.pool.reload(&id);
                        }
                    }
                    s if self.auth_unlocked && s.starts_with("switch_") => {
                        if let Ok(num) = s["switch_".len()..].parse::<usize>() {
                            self.activate_by_index(num);
                        }
                    }
                    s if s.starts_with("diag:") => {
                        crate::webview::log_auth_diag(s);
                    }
                    _ => {}
                },
            }
        }
    }

    fn handle_cpui_shortcuts(&mut self, ui: &mut Ui<'_>) {
        if ui.shortcut_pressed(Shortcut::command('r'))
            && let Some(id) = self.config.active_app_id.clone()
        {
            self.pool.reload(&id);
        }
        if !self.auth_unlocked {
            return;
        }
        if ui.shortcut_pressed(Shortcut::command('k')) {
            self.show_quick_switcher = !self.show_quick_switcher;
            if self.show_quick_switcher {
                self.switcher_query.clear();
                self.pool.hide_all();
            }
        }
        if let Some(shift_n) = Shortcut::parse("mod-shift-n")
            && ui.shortcut_pressed(shift_n)
        {
            self.open_add_app_window(ui, "");
        }
        for (idx, ch) in ('1'..='9').enumerate() {
            if ui.shortcut_pressed(Shortcut::command(ch)) {
                self.activate_by_index(idx + 1);
            }
        }
        if self.show_quick_switcher && ui.key_pressed(Key::Escape) {
            self.show_quick_switcher = false;
            self.switcher_query.clear();
        }
    }

    fn main_ui(&mut self, ui: &mut Ui<'_>) {
        if !self.appearance_applied {
            self.appearance_applied = true;
            ui.set_appearance(self.config.theme.to_appearance());
        }
        if !self.toolbar_applied {
            self.toolbar_applied = true;
            if apply_macos_unified_toolbar(ui) {
                ui.request_repaint();
            }
        }

        self.buddy_overlay.observe_monitors(ui);
        self.process_web_events(ui);
        self.handle_cpui_shortcuts(ui);

        let window_title = if !self.auth_unlocked {
            "Sign in with Microsoft — OneApp".to_owned()
        } else {
            self.active_app()
                .map(|a| format!("{} — OneApp", a.name))
                .unwrap_or_else(|| "OneApp".to_owned())
        };
        ui.set_title(&window_title);

        let insets = ui.title_bar_insets();
        let row_h = if insets.height > 0.0 {
            insets.height
        } else {
            DEFAULT_TOP_BAR_HEIGHT
        };
        let left_pad = insets.left.max(12.0);
        let right_pad = insets.right.max(10.0);

        ui.column().fill().children(|ui| {
            // Single integrated top bar (zero extra sidebar); hides app tabs until Microsoft login completes.
            if self.auth_unlocked {
                self.render_top_bar(ui, row_h, left_pad, right_pad);
            } else {
                self.render_login_gate_bar(ui, row_h, left_pad, right_pad);
            }
            ui.separator();

            // Main content area: either Quick Switcher / App Hub OR active WebView viewport.
            if self.auth_unlocked && self.show_quick_switcher {
                self.pool.hide_all();
                self.render_quick_switcher(ui);
            } else {
                self.render_webview_viewport(ui);
            }
        });
    }

    fn render_login_gate_bar(
        &mut self,
        ui: &mut Ui<'_>,
        row_height: f32,
        left_pad: f32,
        right_pad: f32,
    ) {
        let active_id = self.config.active_app_id.clone();
        let active_loading = active_id
            .as_ref()
            .is_some_and(|id| self.loading_ids.contains(id));

        let mut nav_reload = false;
        let mut cycle_theme = false;
        let mut reset_auth = false;
        let mut hovered_hint: Option<&'static str> = None;

        ui.row()
            .w_fill()
            .h(row_height)
            .pl(left_pad)
            .pr(right_pad)
            .gap(8)
            .items_center()
            .bg_muted()
            .children(|ui| {
                ui.row().gap(8).items_center().drag_window().children(|ui| {
                    if let Some(logo) = &self.logo {
                        ui.image(logo).size(20, 22).alt("OneApp");
                    } else {
                        ui.icon(IconName::ShieldCheck).size(15);
                    }
                    if active_loading {
                        ui.spinner().size(14);
                    }
                    ui.text("OneApp").text_sm().font_bold();
                    ui.badge("Microsoft Sign-In");
                    ui.text(self.top_bar_hint.unwrap_or(self.auth_status_label.as_str()))
                        .text_sm()
                        .muted()
                        .truncate();
                });

                ui.row().w_fill().h_fill().drag_window();

                let reload_btn = top_bar_icon_button(ui, IconName::Refresh);
                if reload_btn.hovered() {
                    hovered_hint = Some("Reload sign-in page (⌘R)");
                }
                if reload_btn.clicked() {
                    nav_reload = true;
                }

                let reset_btn = ui.button("Reset Session").ghost().small().response();
                if reset_btn.hovered() {
                    hovered_hint = Some("Clear cached cookies and restart sign-in");
                }
                if reset_btn.clicked() {
                    reset_auth = true;
                }

                let theme_btn = top_bar_icon_button(ui, self.config.theme.icon());
                if theme_btn.hovered() {
                    hovered_hint = Some(self.config.theme.label());
                }
                if theme_btn.clicked() {
                    cycle_theme = true;
                }
            });

        if self.top_bar_hint != hovered_hint {
            self.top_bar_hint = hovered_hint;
            ui.request_repaint();
        }
        if nav_reload && let Some(id) = active_id {
            self.pool.reload(&id);
        }
        if reset_auth {
            let active = self.active_app().cloned();
            self.config.has_signed_in = false;
            self.config.save();
            self.pool.sign_out_all(active.as_ref());
        }
        if cycle_theme {
            self.config.theme = self.config.theme.next();
            self.config.save();
            ui.set_appearance(self.config.theme.to_appearance());
        }
    }

    fn render_top_bar(
        &mut self,
        ui: &mut Ui<'_>,
        row_height: f32,
        left_pad: f32,
        right_pad: f32,
    ) {
        let mut clicked_app_id: Option<String> = None;
        let mut open_add = false;
        let mut open_manage = false;
        let mut toggle_switcher = false;
        let mut cycle_theme = false;
        let mut nav_back = false;
        let mut nav_forward = false;
        let mut nav_reload = false;
        let mut nav_home = false;
        let mut hovered_hint: Option<&'static str> = None;

        let active_id = self.config.active_app_id.clone();
        let active_loading = active_id
            .as_ref()
            .is_some_and(|id| self.loading_ids.contains(id));

        ui.row()
            .w_fill()
            .h(row_height)
            .pl(left_pad)
            .pr(right_pad)
            .gap(8)
            .items_center()
            .bg_muted()
            .children(|ui| {
                if let Some(logo) = &self.logo {
                    ui.row().items_center().pr(2).drag_window().children(|ui| {
                        ui.image(logo).size(20, 22).alt("OneApp");
                    });
                }

                // Reorderable horizontal app switcher tabs aligned with traffic lights
                let moved = ui
                    .reorderable(&mut self.config.apps, |app| app.id.clone())
                    .row()
                    .gap(4)
                    .show(|ui, app, item| {
                        let is_active = active_id.as_deref() == Some(app.id.as_str())
                            && !self.show_quick_switcher;
                        let is_loading = self.loading_ids.contains(&app.id);
                        let theme = ui.theme();

                        let text_col = if is_active || item.hovered() {
                            theme.foreground
                        } else {
                            theme.muted_foreground
                        };

                        let mut pill = ui
                            .row()
                            .h(26)
                            .px(10)
                            .gap(6)
                            .items_center()
                            .rounded_md()
                            .text_color(text_col);

                        if is_active {
                            pill = pill.bg_surface().bordered().shadow_sm();
                        } else if item.hovered() {
                            pill = pill.bg(theme.secondary);
                        }

                        pill.children(|ui| {
                            if is_loading {
                                ui.spinner().size(13);
                            } else {
                                ui.icon(app.icon.icon_name()).size(14);
                            }
                            ui.text(&app.name).text_sm().when(is_active, |t| t.font_bold());
                        });

                        if item.clicked() {
                            clicked_app_id = Some(app.id.clone());
                        }
                    });

                if moved.is_some() {
                    self.config.save();
                }

                // "+" Add App button right next to app tabs (inline hint avoids WebView clipping)
                let add_btn = top_bar_icon_button(ui, IconName::Plus);
                if add_btn.hovered() {
                    hovered_hint = Some("Add new app by slug (⌘⇧N)");
                }
                if add_btn.clicked() {
                    open_add = true;
                }

                // Flexible draggable window titlebar spacer (also hosts crisp inline hover hints)
                ui.row().w_fill().h_fill().drag_window().items_center().pl(4).children(|ui| {
                    if let Some(hint) = self.top_bar_hint {
                        ui.text(hint).text_sm().muted().truncate();
                    } else if let Some(app) = self.active_app()
                        && active_loading
                    {
                        ui.text(format_args!("Loading {}…", app.name))
                            .text_sm()
                            .muted()
                            .truncate();
                    }
                });

                // Compact browser navigation for active app
                ui.row().gap(2).items_center().children(|ui| {
                    let back_btn = top_bar_icon_button(ui, IconName::ArrowLeft);
                    if back_btn.hovered() {
                        hovered_hint = Some("Back");
                    }
                    if back_btn.clicked() {
                        nav_back = true;
                    }

                    let fwd_btn = top_bar_icon_button(ui, IconName::ArrowRight);
                    if fwd_btn.hovered() {
                        hovered_hint = Some("Forward");
                    }
                    if fwd_btn.clicked() {
                        nav_forward = true;
                    }

                    let reload_btn = top_bar_icon_button(ui, IconName::Refresh);
                    if reload_btn.hovered() {
                        hovered_hint = Some("Reload (⌘R)");
                    }
                    if reload_btn.clicked() {
                        nav_reload = true;
                    }

                    let home_btn = top_bar_icon_button(ui, IconName::Home);
                    if home_btn.hovered() {
                        hovered_hint = Some("Go to app home");
                    }
                    if home_btn.clicked() {
                        nav_home = true;
                    }
                });

                ui.vertical_separator();

                // Quick Switcher / App Hub button (⌘K)
                let switcher_btn = ui
                    .button("Apps")
                    .icon(IconName::Search)
                    .small()
                    .when(self.show_quick_switcher, |b| b.primary())
                    .when(!self.show_quick_switcher, |b| b.outline())
                    .response();
                if switcher_btn.hovered() {
                    hovered_hint = Some("Quick Switcher & App Hub (⌘K)");
                }
                if switcher_btn.clicked() {
                    toggle_switcher = true;
                }

                // Theme quick cycle
                let theme_btn = top_bar_icon_button(ui, self.config.theme.icon());
                if theme_btn.hovered() {
                    hovered_hint = Some(self.config.theme.label());
                }
                if theme_btn.clicked() {
                    cycle_theme = true;
                }

                // Manage Apps & Microsoft SSO settings
                let settings_btn = top_bar_icon_button(ui, IconName::Settings);
                if settings_btn.hovered() {
                    hovered_hint = Some("Manage apps & Microsoft SSO");
                }
                if settings_btn.clicked() {
                    open_manage = true;
                }
            });

        if self.top_bar_hint != hovered_hint {
            self.top_bar_hint = hovered_hint;
            ui.request_repaint();
        }

        if let Some(id) = clicked_app_id {
            self.activate_app(&id);
        }
        if open_add {
            self.open_add_app_window(ui, "");
        }
        if open_manage {
            self.open_manage_window(ui);
        }
        if toggle_switcher {
            self.show_quick_switcher = !self.show_quick_switcher;
            if self.show_quick_switcher {
                self.switcher_query.clear();
                self.pool.hide_all();
            }
        }
        if cycle_theme {
            self.config.theme = self.config.theme.next();
            self.config.save();
            ui.set_appearance(self.config.theme.to_appearance());
        }
        if let Some(app) = self.active_app().cloned() {
            if nav_back {
                self.pool.go_back(&app.id);
            }
            if nav_forward {
                self.pool.go_forward(&app.id);
            }
            if nav_reload {
                self.pool.reload(&app.id);
            }
            if nav_home {
                self.pool.load_home(&app);
            }
        }
    }

    fn render_webview_viewport(&mut self, ui: &mut Ui<'_>) {
        let Some(active_app) = self.active_app().cloned() else {
            self.pool.hide_all();
            ui.column().fill().center().gap(12).children(|ui| {
                ui.empty("No apps configured")
                    .description("Add your first Bytestrone app using its slug.")
                    .icon(IconName::Modules);
                if ui.button("Add App").icon(IconName::Plus).primary().clicked() {
                    self.open_add_app_window(ui, "");
                }
            });
            return;
        };

        if let Some(refresh_id) = self.pending_compositor_refresh.as_deref()
            && refresh_id == active_app.id
            && !self.show_quick_switcher
        {
            self.pool.refresh_compositor(ui, &active_app.id);
            self.pending_compositor_refresh = None;
        }
        let has_view = self.pool.has_view(&active_app.id);
        let (_, viewport_resp): ((), Response) =
            ui.column().fill().center().gap(10).children_with_response(|ui| {
                if let Some(err) = &self.webview_error {
                    ui.alert(err).danger();
                } else if !has_view {
                    if let Some(logo) = &self.logo {
                        ui.image(logo).size(44, 49).alt("One");
                    }
                    ui.spinner();
                    ui.heading(&active_app.name);
                    ui.text(active_app.url()).text_sm().muted();
                    ui.text("Sharing your Microsoft Entra ID session across all apps")
                        .text_sm()
                        .muted();
                }
            });

        let rect = viewport_resp.rect();
        if rect.w < 4.0 || rect.h < 4.0 {
            // Wait for first layout pass to settle so `Response::rect()` has real dimensions.
            ui.request_repaint();
            return;
        }

        // Hide the WebView while a modal child window has focus? On macOS/Windows child windows
        // float cleanly above the main window, so keeping the WebView visible is fine.
        let waker = ui.waker();
        match self
            .pool
            .ensure_and_sync(ui, &active_app, rect, true, &waker)
        {
            Ok(()) => self.webview_error = None,
            Err(err) => self.webview_error = Some(format!("WebView error: {err}")),
        }
    }

    fn render_quick_switcher(&mut self, ui: &mut Ui<'_>) {
        let query = self.switcher_query.trim().to_ascii_lowercase();
        let matches: Vec<(usize, AppEntry)> = self
            .config
            .apps
            .iter()
            .enumerate()
            .filter(|(_, app)| {
                query.is_empty()
                    || app.name.to_ascii_lowercase().contains(&query)
                    || app.slug.to_ascii_lowercase().contains(&query)
            })
            .map(|(idx, app)| (idx, app.clone()))
            .collect();

        let mut pick_id: Option<String> = None;
        let mut edit_app: Option<AppEntry> = None;
        let mut open_add_with: Option<String> = None;
        let mut close_switcher = false;

        ui.scroll().fill().p(32).children(|ui| {
            ui.column()
                .w_fill()
                .max_w(780)
                .self_center()
                .gap(20)
                .children(|ui| {
                    ui.row().w_fill().items_center().gap(12).children(|ui| {
                        if let Some(logo) = &self.logo {
                            ui.image(logo).size(28, 31).alt("One");
                        }
                        ui.column().gap(2).children(|ui| {
                            ui.title("App Hub & Quick Switcher");
                            ui.text("Switch instantly across Bytestrone apps with one Microsoft login.")
                                .text_sm()
                                .muted();
                        });
                        ui.spacer();
                        if ui
                            .button("Close")
                            .icon(IconName::Close)
                            .ghost()
                            .small()
                            .clicked()
                        {
                            close_switcher = true;
                        }
                    });

                    let search = ui
                        .text_input(&mut self.switcher_query)
                        .placeholder("Search apps by name or slug (e.g. timesheet, care)…")
                        .icon(IconName::Search)
                        .clearable()
                        .autofocus()
                        .w_fill();
                    if search.submitted() {
                        if let Some((_, first)) = matches.first() {
                            pick_id = Some(first.id.clone());
                        } else if !query.is_empty() {
                            open_add_with = Some(self.switcher_query.clone());
                        }
                    }

                    if matches.is_empty() {
                        let clean_slug = normalize_slug(&self.switcher_query);
                        ui.card().p(24).gap(12).children(|ui| {
                            ui.empty("No matching app")
                                .description(format!(
                                    "Create a new app shortcut for {}",
                                    build_app_url(&clean_slug)
                                ))
                                .icon(IconName::PlusCircle);
                            ui.row().justify_center().children(|ui| {
                                if ui
                                    .button(format!("Add \"{}\"", title_case_slug(&clean_slug)))
                                    .icon(IconName::Plus)
                                    .primary()
                                    .clicked()
                                {
                                    open_add_with = Some(clean_slug);
                                }
                            });
                        });
                    } else {
                        ui.grid(220).gap(12).children(|ui| {
                            for (idx, app) in &matches {
                                let is_active =
                                    self.config.active_app_id.as_deref() == Some(app.id.as_str());
                                let theme = ui.theme();
                                ui.key(app.id.clone(), |ui| {
                                    let (_, resp) = ui
                                        .card()
                                        .p(16)
                                        .gap(10)
                                        .when(is_active, |c| c.border(1.5, theme.accent))
                                        .children_with_response(|ui| {
                                            ui.row().w_fill().items_center().gap(8).children(|ui| {
                                                ui.icon(app.icon.icon_name());
                                                ui.heading(&app.name).truncate();
                                                ui.spacer();
                                                if idx < &9 {
                                                    ui.kbd(format!("⌘{}", idx + 1));
                                                }
                                            });
                                            ui.text(app.display_target())
                                                .text_sm()
                                                .muted()
                                                .truncate();
                                            ui.row().w_fill().items_center().gap(6).children(|ui| {
                                                if is_active {
                                                    ui.badge("Active").primary();
                                                } else {
                                                    ui.badge("Open");
                                                }
                                                ui.spacer();
                                                if ui
                                                    .button("Edit")
                                                    .icon(IconName::Edit)
                                                    .icon_only()
                                                    .ghost()
                                                    .small()
                                                    .tooltip("Edit app")
                                                    .clicked()
                                                {
                                                    edit_app = Some(app.clone());
                                                }
                                            });
                                        });

                                    if resp.clicked() && edit_app.is_none() {
                                        pick_id = Some(app.id.clone());
                                    }
                                });
                            }

                            // "+ Add New App" card
                            let (_, add_resp) = ui.card().p(16).gap(8).center().children_with_response(|ui| {
                                ui.icon(IconName::PlusCircle);
                                ui.heading("Add New App");
                                ui.text("Enter a slug & name").text_sm().muted();
                            });
                            if add_resp.clicked() {
                                open_add_with = Some(String::new());
                            }
                        });
                    }
                });
        });

        if close_switcher {
            self.show_quick_switcher = false;
            self.switcher_query.clear();
        }
        if let Some(id) = pick_id {
            self.activate_app(&id);
        }
        if let Some(app) = edit_app {
            self.open_edit_app_window(ui, &app);
        }
        if let Some(slug) = open_add_with {
            self.open_add_app_window(ui, &slug);
        }
    }

    fn add_app_ui(&mut self, ui: &mut Ui<'_>) {
        let is_edit = self.form.editing_id.is_some();
        ui.set_title(if is_edit { "Edit App" } else { "Add Bytestrone App" });

        let mut save_clicked = false;
        let mut cancel_clicked = false;

        ui.column().fill().p(20).gap(16).children(|ui| {
            ui.column().gap(4).children(|ui| {
                ui.title(if is_edit { "Edit App" } else { "Add New App" });
                ui.text("Create a launcher tab for any one.bytestrone.com service.")
                    .text_sm()
                    .muted();
            });

            if let Some(err) = &self.form.error {
                ui.alert(err).danger();
            }

            ui.column().gap(12).w_fill().children(|ui| {
                ui.field("App Name").children(|ui| {
                    let input = ui
                        .text_input(&mut self.form.name)
                        .placeholder("e.g. Leave Portal, Payroll, Helpdesk")
                        .autofocus()
                        .w_fill();
                    if input.submitted() {
                        save_clicked = true;
                    }
                });

                ui.field("Slug (or full URL)").children(|ui| {
                    let input = ui
                        .text_input(&mut self.form.slug)
                        .placeholder("e.g. leave (or /leave)")
                        .w_fill();
                    if input.submitted() {
                        save_clicked = true;
                    }
                });

                let preview = build_app_url(&self.form.slug);
                ui.row()
                    .w_fill()
                    .px(10)
                    .py(8)
                    .bg_muted()
                    .rounded_md()
                    .gap(8)
                    .items_center()
                    .children(|ui| {
                        ui.icon(IconName::Globe).size(14);
                        ui.text(preview).text_sm().muted().truncate();
                    });

                ui.field("Icon").children(|ui| {
                    ui.flow().gap(6).children(|ui| {
                        for &(icon, label) in AppIcon::ALL {
                            let selected = self.form.icon == icon;
                            let btn = ui
                                .button(label)
                                .icon(icon.icon_name())
                                .icon_only()
                                .small()
                                .when(selected, |b| b.primary())
                                .when(!selected, |b| b.outline())
                                .tooltip(label);
                            if btn.clicked() {
                                self.form.icon = icon;
                            }
                        }
                    });
                });
            });

            ui.spacer();

            ui.row().w_fill().justify_end().gap(8).children(|ui| {
                if ui.button("Cancel").outline().clicked() {
                    cancel_clicked = true;
                }
                let label = if is_edit { "Save Changes" } else { "Add App" };
                if ui.button(label).icon(IconName::Check).primary().clicked() {
                    save_clicked = true;
                }
            });
        });

        if cancel_clicked || ui.key_pressed(Key::Escape) {
            ui.close_window();
            return;
        }

        if save_clicked {
            let name = self.form.name.trim().to_owned();
            let slug = normalize_slug(&self.form.slug);
            if name.is_empty() {
                self.form.error = Some("Please enter an app name.".to_owned());
                return;
            }
            if slug.is_empty() {
                self.form.error = Some("Please enter a slug (for example: leave).".to_owned());
                return;
            }

            if let Some(editing_id) = self.form.editing_id.clone() {
                let duplicate = self
                    .config
                    .apps
                    .iter()
                    .any(|a| a.id != editing_id && a.slug.eq_ignore_ascii_case(&slug));
                if duplicate {
                    self.form.error = Some(format!("An app with slug \"/{slug}\" already exists."));
                    return;
                }
                if let Some(entry) = self.config.apps.iter_mut().find(|a| a.id == editing_id) {
                    let slug_changed = entry.slug != slug;
                    entry.name = name;
                    entry.slug = slug;
                    entry.icon = self.form.icon;
                    let updated = entry.clone();
                    if slug_changed {
                        self.pool.load_home(&updated);
                    }
                }
                self.config.save();
                ui.close_window();
            } else {
                let duplicate = self
                    .config
                    .apps
                    .iter()
                    .any(|a| a.slug.eq_ignore_ascii_case(&slug));
                if duplicate {
                    self.form.error = Some(format!("An app with slug \"/{slug}\" already exists."));
                    return;
                }
                let id = make_app_id(&slug, &self.config.apps);
                let new_app = AppEntry {
                    id: id.clone(),
                    name,
                    slug,
                    icon: self.form.icon,
                };
                self.config.apps.push(new_app);
                self.activate_app(&id);
                ui.close_window();
            }
        }
    }

    fn manage_apps_ui(&mut self, ui: &mut Ui<'_>) {
        ui.set_title("Settings — OneApp");
        self.buddy_overlay.observe_monitors(ui);

        let mut edit_target: Option<AppEntry> = None;
        let mut delete_id: Option<String> = None;
        let mut open_add = false;
        let mut reset_defaults = false;
        let mut do_sign_out = false;
        let mut copy_url: Option<String> = None;
        let mut open_browser_url: Option<String> = None;

        ui.column().fill().children(|ui| {
            // Segmented Settings Tab Bar
            ui.row()
                .w_fill()
                .px(20)
                .pt(16)
                .pb(10)
                .gap(8)
                .items_center()
                .children(|ui| {
                    for (tab, label, icon) in [
                        (SettingsTab::Apps, "Apps", IconName::Globe),
                        (SettingsTab::Buddy, "Reminder Buddy", IconName::Clock),
                        (SettingsTab::General, "General", IconName::Settings),
                    ] {
                        let active = self.settings_tab == tab;
                        let btn = ui.button(label).icon(icon).small();
                        let clicked = if active {
                            btn.primary().clicked()
                        } else {
                            btn.outline().clicked()
                        };
                        if clicked {
                            self.settings_tab = tab;
                        }
                    }
                    ui.spacer();
                    if ui.button("Done").ghost().small().clicked() {
                        ui.close_window();
                    }
                });

            ui.scroll().fill().px(20).pb(20).pt(6).gap(16).children(|ui| {
                match self.settings_tab {
                    SettingsTab::General => {
                        // Microsoft Entra ID Session section
                        ui.card().p(16).gap(10).children(|ui| {
                            ui.row().w_fill().items_center().gap(8).children(|ui| {
                                ui.icon(IconName::ShieldCheck);
                                ui.heading("Microsoft Entra ID SSO");
                                ui.spacer();
                                ui.badge("Shared Session").primary();
                            });
                            ui.text("All Bytestrone apps share a single persistent Microsoft login session. Sign in once and switch freely between apps.")
                                .text_sm()
                                .muted();

                            ui.row().w_fill().items_center().gap(8).children(|ui| {
                                if !self.confirm_sign_out {
                                    if ui
                                        .button("Sign Out All Apps")
                                        .icon(IconName::LogOut)
                                        .outline()
                                        .small()
                                        .clicked()
                                    {
                                        self.confirm_sign_out = true;
                                    }
                                } else {
                                    ui.text("Clear Microsoft SSO cookies across all apps?").text_sm();
                                    ui.spacer();
                                    if ui.button("Cancel").ghost().small().clicked() {
                                        self.confirm_sign_out = false;
                                    }
                                    if ui.button("Confirm Sign Out").danger().small().clicked() {
                                        do_sign_out = true;
                                        self.confirm_sign_out = false;
                                    }
                                }
                            });
                        });

                        // Appearance section
                        ui.card().p(16).gap(10).children(|ui| {
                            ui.row().w_fill().items_center().children(|ui| {
                                ui.heading("Appearance");
                                ui.spacer();
                                if ui.select(&mut self.config.theme, ThemeMode::OPTIONS).changed() {
                                    self.config.save();
                                    ui.set_appearance(self.config.theme.to_appearance());
                                }
                            });
                        });

                        // Startup & Background section
                        ui.card().p(16).gap(10).children(|ui| {
                            ui.row().w_fill().items_center().gap(8).children(|ui| {
                                ui.heading("Startup & Background");
                                ui.spacer();
                                ui.badge("Menu Bar Active").primary();
                            });
                            if ui
                                .checkbox(
                                    &mut self.config.launch_at_login,
                                    "Start OneApp in background when Mac starts",
                                )
                                .changed()
                            {
                                self.config.save();
                                sync_macos_login_agent(self.config.launch_at_login);
                            }
                            ui.text("Closing the main window keeps OneApp running in the top menu bar so Reminder Buddy stays active.")
                                .text_sm()
                                .muted();
                        });
                    }
                    SettingsTab::Buddy => {
                        let buddy_effects = self.buddy_settings.settings_ui(
                            ui,
                            &buddy::buddy_packs_dir(),
                            &buddy::buddy_heads_dir(),
                            &buddy::buddy_config_path(),
                        );
                        if let Some(schedule_cfg) = buddy_effects.schedule_changed
                            && let Some(scheduler) = &self.scheduler
                        {
                            scheduler.update_config(schedule_cfg);
                        }
                        if let Some(composed) = buddy_effects.avatar_changed {
                            self.buddy_overlay.set_composed(composed);
                        }
                        if let Some(prompt) = buddy_effects.prompt_changed {
                            self.buddy_overlay.set_prompt(prompt);
                        }
                        if buddy_effects.open_crop_window {
                            let crop_opts = Options::new("Crop Head Photo")
                                .size(380, 440)
                                .resizable(false)
                                .centered()
                                .parent(Self::manage_window());
                            ui.open_window(Self::crop_window(), crop_opts);
                        }
                        if buddy_effects.preview_now {
                            self.pending_buddy_preview_now = true;
                            ui.waker().wake();
                        }
                    }
                    SettingsTab::Apps => {
                        // Apps management section
                        ui.card().p(16).gap(12).children(|ui| {
                            ui.row().w_fill().items_center().gap(8).children(|ui| {
                                ui.heading("Configured Apps");
                                ui.spacer();
                                if ui
                                    .button("Reset Defaults")
                                    .ghost()
                                    .small()
                                    .clicked()
                                {
                                    reset_defaults = true;
                                }
                                if ui
                                    .button("Add App")
                                    .icon(IconName::Plus)
                                    .primary()
                                    .small()
                                    .clicked()
                                {
                                    open_add = true;
                                }
                            });

                            let count = self.config.apps.len();
                            let moved = ui
                                .reorderable(&mut self.config.apps, |a| a.id.clone())
                                .gap(8)
                                .w_fill()
                                .show(|ui, app, _| {
                                    ui.row()
                                        .w_fill()
                                        .p(10)
                                        .gap(10)
                                        .items_center()
                                        .bordered()
                                        .rounded_md()
                                        .children(|ui| {
                                            ui.icon(app.icon.icon_name());
                                            ui.column().gap(2).w_fill().children(|ui| {
                                                ui.text(&app.name).font_bold();
                                                ui.text(app.url()).text_sm().muted().truncate();
                                            });
                                            if ui
                                                .button("Copy URL")
                                                .icon(IconName::Copy)
                                                .icon_only()
                                                .ghost()
                                                .small()
                                                .tooltip("Copy URL")
                                                .clicked()
                                            {
                                                copy_url = Some(app.url());
                                            }
                                            if ui
                                                .button("Open in Browser")
                                                .icon(IconName::ExternalLink)
                                                .icon_only()
                                                .ghost()
                                                .small()
                                                .tooltip("Open in default browser")
                                                .clicked()
                                            {
                                                open_browser_url = Some(app.url());
                                            }
                                            if ui
                                                .button("Edit")
                                                .icon(IconName::Edit)
                                                .icon_only()
                                                .ghost()
                                                .small()
                                                .tooltip("Edit app")
                                                .clicked()
                                            {
                                                edit_target = Some(app.clone());
                                            }
                                            if ui
                                                .button("Remove")
                                                .icon(IconName::Trash)
                                                .icon_only()
                                                .ghost()
                                                .small()
                                                .disabled(count <= 1)
                                                .tooltip("Remove app")
                                                .clicked()
                                            {
                                                delete_id = Some(app.id.clone());
                                            }
                                        });
                                });

                            if moved.is_some() {
                                self.config.save();
                            }
                        });
                    }
                }
            });
        });

        if ui.key_pressed(Key::Escape) {
            ui.close_window();
        }
        if let Some(url) = copy_url {
            ui.copy_text(&url);
            ui.toast("Copied URL").description(url).success();
        }
        if let Some(url) = open_browser_url {
            let _ = open::that_detached(&url);
        }
        if open_add {
            self.open_add_app_window(ui, "");
        }
        if let Some(app) = edit_target {
            self.open_edit_app_window(ui, &app);
        }
        if let Some(id) = delete_id {
            self.config.apps.retain(|a| a.id != id);
            self.pool.remove_app(&id);
            if self.config.active_app_id.as_deref() == Some(id.as_str()) {
                self.config.active_app_id = self.config.apps.first().map(|a| a.id.clone());
            }
            self.config.save();
        }
        if reset_defaults {
            for app in &self.config.apps {
                self.pool.remove_app(&app.id);
            }
            self.config.apps = default_apps();
            self.config.active_app_id = self.config.apps.first().map(|a| a.id.clone());
            self.config.save();
        }
        if do_sign_out {
            self.auth_unlocked = false;
            self.pending_compositor_refresh = None;
            self.auth_status_label =
                "Sign in with Microsoft (choose 'Yes' on 'Stay signed in?')".to_owned();
            self.show_quick_switcher = false;
            self.config.has_signed_in = false;
            self.config.active_app_id = self.config.apps.first().map(|a| a.id.clone());
            self.config.save();
            let active = self.active_app().cloned();
            self.pool.sign_out_all(active.as_ref());
            ui.toast("Signed out")
                .description("Cleared shared Microsoft Entra ID session.");
            ui.close_window();
        }
    }
}

impl App for OneBytestroneApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let win = ui.window();
        if win == BuddyOverlay::window() {
            self.buddy_overlay.ui(ui);
        } else if win == Self::crop_window() {
            if let Some(composed) = self.buddy_settings.crop_window_ui(
                ui,
                &buddy::buddy_heads_dir(),
                &buddy::buddy_config_path(),
            ) {
                self.buddy_overlay.set_composed(composed);
            }
        } else if win == Self::add_app_window() {
            self.add_app_ui(ui);
        } else if win == Self::manage_window() {
            self.manage_apps_ui(ui);
        } else {
            self.main_ui(ui);
        }
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window == Window::MAIN {
            self.pool.clear_views();
            self.toolbar_applied = false;
            self.appearance_applied = false;
            self.loading_ids.clear();
        } else if window == Self::crop_window() {
            self.buddy_settings.head_editor.clear_source();
        }
        true
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if !self.main_window_opened {
            self.main_window_opened = true;
            app.open_window(Window::MAIN, self.main_window_options.clone());
        }
        if !self.dock_icon_applied {
            self.dock_icon_applied = true;
            set_macos_dock_icon(crate::DOCK_ICON_PNG);
        }
        if !self.tray_initialized {
            self.tray_initialized = true;
            let icon = buddy::tray_template_icon();
            match Tray::new("com.bytestrone.oneapp", &icon) {
                Ok(tray) => {
                    tray.wake_with(app.waker());
                    tray.set_tooltip("OneApp");
                    tray.set_menu(
                        &TrayMenu::new()
                            .item(TrayItem::new("open", "Open OneApp"))
                            .item(TrayItem::new("test_buddy", "Test buddy now"))
                            .separator()
                            .item(TrayItem::new("quit", "Quit")),
                    );
                    self.tray = Some(tray);
                }
                Err(err) => {
                    eprintln!("OneApp: failed to create menu bar tray icon: {err}");
                }
            }
        }
        if !self.login_agent_synced {
            self.login_agent_synced = true;
            sync_macos_login_agent(self.config.launch_at_login);
        }
        if self.scheduler.is_none() {
            self.scheduler = Some(BuddyScheduler::start(
                buddy::buddy_schedule_path(),
                self.buddy_settings.config.schedule.clone(),
                app.waker(),
            ));
        }
        if std::mem::take(&mut self.pending_buddy_preview_now) {
            self.buddy_overlay.trigger_preview(app);
        }
        if app.reopened() {
            self.open_or_focus_main_window(app);
        }
        let should_trigger_scheduled = self
            .scheduler
            .as_ref()
            .is_some_and(|s| !self.buddy_overlay.is_active() && s.poll_should_trigger());
        if should_trigger_scheduled {
            self.buddy_overlay.trigger(app);
        }
        let actions: Vec<_> = self.buddy_action_rx.try_iter().collect();
        for action in actions {
            if self.apply_buddy_action(action) {
                self.open_or_focus_main_window(app);
            }
        }
        let events: Vec<_> = self.tray.iter().flat_map(Tray::events).collect();
        for event in events {
            match event {
                TrayEvent::Clicked => self.open_or_focus_main_window(app),
                TrayEvent::Menu(id) if id == "open" => self.open_or_focus_main_window(app),
                TrayEvent::Menu(id) if id == "test_buddy" => {
                    self.buddy_overlay.trigger_preview(app);
                }
                TrayEvent::Menu(id) if id == "quit" => app.quit(),
                _ => {}
            }
        }
        // Intentionally keep running when `app.windows().is_empty()` so tray + scheduler stay active.
    }
}

#[cfg(target_os = "macos")]
fn set_macos_dock_icon(png_bytes: &[u8]) {
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    // SAFETY: runs on the main thread inside App::update after winit initializes NSApplication.
    unsafe {
        let data: *mut AnyObject = msg_send![
            class!(NSData),
            dataWithBytes: png_bytes.as_ptr().cast::<std::ffi::c_void>(),
            length: png_bytes.len()
        ];
        if data.is_null() {
            return;
        }
        let alloc: Allocated<AnyObject> = msg_send![class!(NSImage), alloc];
        let image: Option<Retained<AnyObject>> = msg_send![alloc, initWithData: data];
        if let Some(image) = image {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            if !app.is_null() {
                let _: () = msg_send![app, setApplicationIconImage: &*image];
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn set_macos_dock_icon(_png_bytes: &[u8]) {}

#[cfg(target_os = "macos")]
fn sync_macos_login_agent(enabled: bool) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(exe_str) = exe.to_str() else {
        return;
    };
    // Only register LaunchAgent when running from an installed .app bundle (skip cargo test / dev binaries).
    if !exe_str.contains(".app/Contents/MacOS/") {
        return;
    }
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    let launch_agents = std::path::PathBuf::from(home).join("Library/LaunchAgents");
    let plist_path = launch_agents.join("com.bytestrone.oneapp.plist");

    if !enabled {
        let _ = std::fs::remove_file(&plist_path);
        return;
    }

    if std::fs::create_dir_all(&launch_agents).is_err() {
        return;
    }
    let escaped_exe = exe_str
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.bytestrone.oneapp</string>
    <key>ProgramArguments</key>
    <array>
        <string>{escaped_exe}</string>
        <string>--background</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
    );
    let _ = std::fs::write(&plist_path, plist);
}

#[cfg(not(target_os = "macos"))]
fn sync_macos_login_agent(_enabled: bool) {}

#[cfg(target_os = "macos")]
fn apply_macos_unified_toolbar(ui: &Ui<'_>) -> bool {
    use cpui::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send};

    let Ok(handle) = ui.window_handle() else {
        return false;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return false;
    };
    let ns_view = appkit.ns_view.as_ptr().cast::<AnyObject>();
    if ns_view.is_null() {
        return false;
    }

    // SAFETY: runs on the main thread for a live NSView/NSWindow owned by winit.
    unsafe {
        let ns_window: *mut AnyObject = msg_send![ns_view, window];
        if ns_window.is_null() {
            return false;
        }
        let existing: *mut AnyObject = msg_send![ns_window, toolbar];
        if !existing.is_null() {
            return false;
        }
        let id: *mut AnyObject = msg_send![
            class!(NSString),
            stringWithUTF8String: c"OneAppToolbar".as_ptr()
        ];
        let alloc: Allocated<AnyObject> = msg_send![class!(NSToolbar), alloc];
        let toolbar: Option<Retained<AnyObject>> = msg_send![alloc, initWithIdentifier: id];
        let Some(toolbar) = toolbar else {
            return false;
        };
        let _: () = msg_send![&*toolbar, setShowsBaselineSeparator: Bool::NO];
        let _: () = msg_send![&*toolbar, setAllowsUserCustomization: Bool::NO];
        let _: () = msg_send![ns_window, setToolbar: &*toolbar];
        // NSWindowToolbarStyleUnifiedCompact = 4: standard ~38-40px unified header with centered traffic lights.
        let _: () = msg_send![ns_window, setToolbarStyle: 4usize];
        true
    }
}

#[cfg(not(target_os = "macos"))]
fn apply_macos_unified_toolbar(_ui: &Ui<'_>) -> bool {
    false
}

fn top_bar_icon_button(ui: &mut Ui<'_>, icon: IconName) -> Response {
    let theme = ui.theme();
    let (_, resp) = ui
        .row()
        .size(26, 26)
        .center()
        .rounded_md()
        .text_color(theme.muted_foreground)
        .hover(|l| l.bg(theme.secondary))
        .active(|l| l.bg(theme.border))
        .children_with_response(|ui| {
            ui.icon(icon).size(14);
        });
    if resp.hovered() {
        ui.set_cursor(CursorIcon::Pointer);
    }
    resp
}

pub fn build_themes() -> (Theme, Theme) {
    (Theme::light(), Theme::dark())
}

fn title_case_slug(slug: &str) -> String {
    slug.split(['-', '_', '/'])
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut s = first.to_uppercase().to_string();
                    s.push_str(chars.as_str());
                    s
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn find_timesheet_app_id(apps: &[AppEntry]) -> Option<String> {
    apps.iter()
        .find(|a| {
            a.id == "timesheet"
                || a.slug.trim_matches('/').eq_ignore_ascii_case("timesheet")
                || a.url().trim_end_matches('/').ends_with("/timesheet")
        })
        .or_else(|| apps.first())
        .map(|a| a.id.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_timesheet_app_and_routes_buddy_actions() {
        let apps = default_apps();
        assert_eq!(find_timesheet_app_id(&apps).as_deref(), Some("timesheet"));

        let mut app = OneBytestroneApp::new(None, Options::new("OneApp"), false);
        app.config.apps = apps;
        app.config.active_app_id = Some("care".to_owned());

        // Check Snooze and AlreadyFilled state updates without saving user config
        assert!(!app.apply_buddy_action(BuddyAction::Snooze));
        assert!(app.buddy_snoozed_until.is_some());

        assert!(!app.apply_buddy_action(BuddyAction::AlreadyFilled));
        assert!(app.buddy_filled_today);
        assert!(app.buddy_snoozed_until.is_none());

        // OpenTimesheet signals focusing main window + selecting timesheet tab
        assert!(app.apply_buddy_action(BuddyAction::OpenTimesheet));
        assert_eq!(app.config.active_app_id.as_deref(), Some("timesheet"));
    }
}
