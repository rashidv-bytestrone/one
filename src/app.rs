use cpui::{
    App, AppControl, Bitmap, CursorIcon, IconName, Key, Options, Response, Shortcut, Theme, Ui,
    Window,
};

use crate::config::{
    AppConfig, AppEntry, AppIcon, BrowserChoice, ThemeMode, build_app_url, default_apps,
    make_app_id, normalize_slug,
};
use crate::launcher::{LaunchOutcome, open_or_focus_app};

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

pub struct OneBytestroneApp {
    config: AppConfig,
    logo: Option<Bitmap>,
    dock_icon_applied: bool,
    toolbar_applied: bool,
    switcher_query: String,
    form: AppFormState,
    appearance_applied: bool,
    top_bar_hint: Option<&'static str>,
    last_status: Option<String>,
}

impl OneBytestroneApp {
    pub fn new(logo: Option<Bitmap>) -> Self {
        let config = AppConfig::load();
        Self {
            config,
            logo,
            dock_icon_applied: false,
            toolbar_applied: false,
            switcher_query: String::new(),
            form: AppFormState::default(),
            appearance_applied: false,
            top_bar_hint: None,
            last_status: None,
        }
    }

    fn selected_browser(&self) -> Option<BrowserChoice> {
        self.config.browser
    }

    fn launch_app(&mut self, ui: &mut Ui<'_>, id: &str) {
        let Some(app) = self.config.apps.iter().find(|a| a.id == id).cloned() else {
            return;
        };
        self.config.active_app_id = Some(id.to_owned());
        self.config.save();

        let browser = self.selected_browser().unwrap_or(BrowserChoice::Safari);
        match open_or_focus_app(browser, &app) {
            Ok(LaunchOutcome::FocusedExistingTab) => {
                let msg = format!("Switched to {} in {}", app.name, browser.label());
                self.last_status = Some(msg.clone());
                ui.toast(&msg).success();
            }
            Ok(LaunchOutcome::OpenedNewTab) => {
                let msg = format!("Opened {} in {}", app.name, browser.label());
                self.last_status = Some(msg.clone());
                ui.toast(&msg).success();
            }
            Err(err) => {
                self.last_status = Some(err.clone());
                ui.toast("Could not open app").description(err).danger();
            }
        }
    }

    fn launch_all_apps(&mut self, ui: &mut Ui<'_>) {
        let Some(browser) = self.selected_browser() else {
            return;
        };
        let apps = self.config.apps.clone();
        if apps.is_empty() {
            return;
        }
        let mut opened = 0usize;
        let mut focused = 0usize;
        let mut first_err: Option<String> = None;
        for app in &apps {
            match open_or_focus_app(browser, app) {
                Ok(LaunchOutcome::OpenedNewTab) => opened += 1,
                Ok(LaunchOutcome::FocusedExistingTab) => focused += 1,
                Err(err) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                    }
                }
            }
        }
        if let Some(err) = first_err {
            ui.toast("Could not open all apps").description(err).danger();
        } else {
            let msg = format!(
                "Ready in {}: {} opened, {} already open",
                browser.label(),
                opened,
                focused
            );
            self.last_status = Some(msg.clone());
            ui.toast("Bytestrone apps ready").description(msg).success();
        }
    }

    fn launch_by_index(&mut self, ui: &mut Ui<'_>, index_1_based: usize) {
        if let Some(app) = index_1_based
            .checked_sub(1)
            .and_then(|idx| self.config.apps.get(idx))
        {
            let id = app.id.clone();
            self.launch_app(ui, &id);
        }
    }

    fn select_browser(&mut self, ui: &mut Ui<'_>, choice: BrowserChoice) {
        self.config.browser = Some(choice);
        self.config.save();
        let msg = format!("Using {} for Bytestrone apps", choice.label());
        self.last_status = Some(msg.clone());
        ui.toast("Browser saved").description(msg).success();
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
        let options = Options::new("Settings & Apps")
            .size(560, 520)
            .min_size(460, 400)
            .parent(Window::MAIN);
        ui.open_window(Self::manage_window(), options);
    }

    fn add_app_window() -> Window {
        Window::named("add_app")
    }

    fn manage_window() -> Window {
        Window::named("manage_apps")
    }

    fn handle_cpui_shortcuts(&mut self, ui: &mut Ui<'_>) {
        if self.config.browser.is_none() {
            return;
        }
        if let Some(shift_n) = Shortcut::parse("mod-shift-n")
            && ui.shortcut_pressed(shift_n)
        {
            self.open_add_app_window(ui, "");
        }
        for (idx, ch) in ('1'..='9').enumerate() {
            if ui.shortcut_pressed(Shortcut::command(ch)) {
                self.launch_by_index(ui, idx + 1);
            }
        }
        if ui.shortcut_pressed(Shortcut::command(',')) {
            self.open_manage_window(ui);
        }
        if !self.switcher_query.is_empty() && ui.key_pressed(Key::Escape) {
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

        self.handle_cpui_shortcuts(ui);

        let window_title = match self.selected_browser() {
            None => "Choose Browser — OneApp".to_owned(),
            Some(browser) => format!("OneApp · {}", browser.label()),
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
            if self.config.browser.is_none() {
                self.render_onboarding_top_bar(ui, row_h, left_pad, right_pad);
                ui.separator();
                self.render_browser_onboarding(ui);
            } else {
                self.render_top_bar(ui, row_h, left_pad, right_pad);
                ui.separator();
                self.render_launcher_hub(ui);
            }
        });
    }

    fn render_onboarding_top_bar(
        &mut self,
        ui: &mut Ui<'_>,
        row_height: f32,
        left_pad: f32,
        right_pad: f32,
    ) {
        let mut cycle_theme = false;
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
                    ui.text("OneApp").text_sm().font_bold();
                    ui.badge("Browser Setup");
                    if let Some(hint) = self.top_bar_hint {
                        ui.text(hint).text_sm().muted().truncate();
                    }
                });

                ui.row().w_fill().h_fill().drag_window();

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
        if cycle_theme {
            self.config.theme = self.config.theme.next();
            self.config.save();
            ui.set_appearance(self.config.theme.to_appearance());
        }
    }

    fn render_browser_onboarding(&mut self, ui: &mut Ui<'_>) {
        let mut picked: Option<BrowserChoice> = None;
        let edge_installed = BrowserChoice::Edge.is_installed();

        ui.scroll().fill().p(32).children(|ui| {
            ui.column()
                .w_fill()
                .max_w(680)
                .self_center()
                .gap(20)
                .children(|ui| {
                    ui.row().w_fill().items_center().gap(14).children(|ui| {
                        if let Some(logo) = &self.logo {
                            ui.image(logo).size(40, 44).alt("OneApp");
                        }
                        ui.column().gap(4).children(|ui| {
                            ui.title("Choose Your Browser");
                            ui.text("OneApp opens and switches between Bytestrone portals in your browser so macOS Platform SSO keeps you signed in automatically.")
                                .text_sm()
                                .muted();
                        });
                    });

                    ui.column().w_fill().gap(12).children(|ui| {
                        for choice in BrowserChoice::ALL {
                            let installed = choice.is_installed();
                            let is_recommended = (edge_installed && choice == BrowserChoice::Edge)
                                || (!edge_installed && choice == BrowserChoice::Safari);
                            let theme = ui.theme();

                            ui.key(choice.label(), |ui| {
                                let (_, card_resp) = ui
                                    .card()
                                    .p(16)
                                    .gap(8)
                                    .when(is_recommended, |c| c.border(1.5, theme.accent))
                                    .children_with_response(|ui| {
                                        ui.row().w_fill().items_center().gap(8).children(|ui| {
                                            ui.icon(IconName::ExternalLink);
                                            ui.heading(choice.label());
                                            if is_recommended {
                                                ui.badge("Recommended").primary();
                                            }
                                            if !installed {
                                                ui.badge("Not Installed");
                                            }
                                            ui.spacer();
                                            let btn_label = if installed {
                                                format!("Use {}", choice.label())
                                            } else {
                                                "Unavailable".to_owned()
                                            };
                                            let mut btn = ui
                                                .button(btn_label)
                                                .small()
                                                .disabled(!installed);
                                            if is_recommended && installed {
                                                btn = btn.primary();
                                            } else {
                                                btn = btn.outline();
                                            }
                                            if btn.clicked() && installed {
                                                picked = Some(choice);
                                            }
                                        });
                                        ui.text(choice.description()).text_sm().muted();
                                    });

                                if card_resp.clicked() && installed && picked.is_none() {
                                    picked = Some(choice);
                                }
                            });
                        }
                    });

                    ui.text("You can change your browser anytime in Settings.")
                        .text_sm()
                        .muted();
                });
        });

        if let Some(choice) = picked {
            self.select_browser(ui, choice);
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
        let mut cycle_theme = false;
        let mut hovered_hint: Option<&'static str> = None;

        let active_id = self.config.active_app_id.clone();
        let browser_label = self
            .selected_browser()
            .unwrap_or(BrowserChoice::Safari)
            .label();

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

                // Reorderable horizontal quick-launch tabs aligned with traffic lights
                let moved = ui
                    .reorderable(&mut self.config.apps, |app| app.id.clone())
                    .row()
                    .gap(4)
                    .show(|ui, app, item| {
                        let is_active = active_id.as_deref() == Some(app.id.as_str());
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
                            ui.icon(app.icon.icon_name()).size(14);
                            ui.text(&app.name).text_sm().when(is_active, |t| t.font_bold());
                        });

                        if item.clicked() {
                            clicked_app_id = Some(app.id.clone());
                        }
                    });

                if moved.is_some() {
                    self.config.save();
                }

                let add_btn = top_bar_icon_button(ui, IconName::Plus);
                if add_btn.hovered() {
                    hovered_hint = Some("Add new app by slug (⌘⇧N)");
                }
                if add_btn.clicked() {
                    open_add = true;
                }

                ui.row()
                    .w_fill()
                    .h_fill()
                    .drag_window()
                    .items_center()
                    .pl(4)
                    .children(|ui| {
                        if let Some(hint) = self.top_bar_hint {
                            ui.text(hint).text_sm().muted().truncate();
                        } else if let Some(status) = &self.last_status {
                            ui.text(status).text_sm().muted().truncate();
                        }
                    });

                let browser_btn = ui
                    .button(browser_label)
                    .icon(IconName::ExternalLink)
                    .small()
                    .outline()
                    .response();
                if browser_btn.hovered() {
                    hovered_hint = Some("Switch browser or manage apps (⌘,)");
                }
                if browser_btn.clicked() {
                    open_manage = true;
                }

                let theme_btn = top_bar_icon_button(ui, self.config.theme.icon());
                if theme_btn.hovered() {
                    hovered_hint = Some(self.config.theme.label());
                }
                if theme_btn.clicked() {
                    cycle_theme = true;
                }

                let settings_btn = top_bar_icon_button(ui, IconName::Settings);
                if settings_btn.hovered() {
                    hovered_hint = Some("Settings & configured apps (⌘,)");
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
            self.launch_app(ui, &id);
        }
        if open_add {
            self.open_add_app_window(ui, "");
        }
        if open_manage {
            self.open_manage_window(ui);
        }
        if cycle_theme {
            self.config.theme = self.config.theme.next();
            self.config.save();
            ui.set_appearance(self.config.theme.to_appearance());
        }
    }

    fn render_launcher_hub(&mut self, ui: &mut Ui<'_>) {
        let browser = self.selected_browser().unwrap_or(BrowserChoice::Safari);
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
        let mut open_all = false;
        let mut open_settings = false;

        ui.scroll().fill().p(28).children(|ui| {
            ui.column()
                .w_fill()
                .max_w(820)
                .self_center()
                .gap(18)
                .children(|ui| {
                    ui.row().w_fill().items_center().gap(12).children(|ui| {
                        if let Some(logo) = &self.logo {
                            ui.image(logo).size(30, 33).alt("OneApp");
                        }
                        ui.column().gap(2).children(|ui| {
                            ui.title("Bytestrone Apps");
                            ui.text(format!(
                                "Open or jump directly to existing tabs in {}. Platform SSO keeps you signed in.",
                                browser.label()
                            ))
                            .text_sm()
                            .muted();
                        });
                        ui.spacer();
                        if !self.config.apps.is_empty()
                            && ui
                                .button("Open All")
                                .icon(IconName::ExternalLink)
                                .outline()
                                .small()
                                .clicked()
                        {
                            open_all = true;
                        }
                        if ui
                            .button("Add App")
                            .icon(IconName::Plus)
                            .primary()
                            .small()
                            .clicked()
                        {
                            open_add_with = Some(String::new());
                        }
                    });

                    let search = ui
                        .text_input(&mut self.switcher_query)
                        .placeholder("Search apps by name or slug (e.g. timesheet, care)…")
                        .icon(IconName::Search)
                        .clearable()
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
                                                    ui.badge("Recent").primary();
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

                    ui.card().p(12).children(|ui| {
                        ui.row().w_fill().items_center().gap(8).children(|ui| {
                            ui.icon(IconName::ShieldCheck);
                            ui.text(format!("Browser: {}", browser.label()))
                                .text_sm()
                                .font_bold();
                            ui.text("· Tabs reuse your Microsoft Entra Platform SSO session.")
                                .text_sm()
                                .muted()
                                .truncate();
                            ui.spacer();
                            if ui.button("Change Browser").ghost().small().clicked() {
                                open_settings = true;
                            }
                        });
                    });
                });
        });

        if let Some(id) = pick_id {
            self.launch_app(ui, &id);
        }
        if open_all {
            self.launch_all_apps(ui);
        }
        if let Some(app) = edit_app {
            self.open_edit_app_window(ui, &app);
        }
        if let Some(slug) = open_add_with {
            self.open_add_app_window(ui, &slug);
        }
        if open_settings {
            self.open_manage_window(ui);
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
                    let _ = slug_changed;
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
                self.config.save();
                self.launch_app(ui, &id);
                ui.close_window();
            }
        }
    }

    fn manage_apps_ui(&mut self, ui: &mut Ui<'_>) {
        ui.set_title("Settings & Apps");

        let mut edit_target: Option<AppEntry> = None;
        let mut delete_id: Option<String> = None;
        let mut open_add = false;
        let mut reset_defaults = false;
        let mut chosen_browser: Option<BrowserChoice> = None;
        let mut copy_url: Option<String> = None;
        let mut open_app_target: Option<AppEntry> = None;
        let current_browser = self.selected_browser().unwrap_or(BrowserChoice::Safari);

        ui.scroll().fill().p(20).gap(16).children(|ui| {
            // Browser integration section
            ui.card().p(16).gap(10).children(|ui| {
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.icon(IconName::ShieldCheck);
                    ui.heading("Browser & Platform SSO");
                    ui.spacer();
                    ui.badge(current_browser.label()).primary();
                });
                ui.text("Choose which browser opens and focuses Bytestrone apps. Microsoft Edge and Safari preserve your Entra Platform SSO session across quits and restarts.")
                    .text_sm()
                    .muted();

                ui.row().w_fill().gap(8).children(|ui| {
                    for choice in BrowserChoice::ALL {
                        let installed = choice.is_installed();
                        let selected = current_browser == choice;
                        let mut btn = ui.button(choice.label()).small().disabled(!installed);
                        if selected {
                            btn = btn.primary();
                        } else {
                            btn = btn.outline();
                        }
                        if !installed {
                            btn = btn.tooltip("Not installed in Applications");
                        }
                        if btn.clicked() && installed {
                            chosen_browser = Some(choice);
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
                                    .tooltip("Open in selected browser")
                                    .clicked()
                                {
                                    open_app_target = Some(app.clone());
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

            ui.row().w_fill().justify_end().children(|ui| {
                if ui.button("Done").primary().clicked() {
                    ui.close_window();
                }
            });
        });

        if ui.key_pressed(Key::Escape) {
            ui.close_window();
        }
        if let Some(choice) = chosen_browser {
            self.select_browser(ui, choice);
        }
        if let Some(url) = copy_url {
            ui.copy_text(&url);
            ui.toast("Copied URL").description(url).success();
        }
        if let Some(app) = open_app_target {
            self.launch_app(ui, &app.id);
        }
        if open_add {
            self.open_add_app_window(ui, "");
        }
        if let Some(app) = edit_target {
            self.open_edit_app_window(ui, &app);
        }
        if let Some(id) = delete_id {
            self.config.apps.retain(|a| a.id != id);
            if self.config.active_app_id.as_deref() == Some(id.as_str()) {
                self.config.active_app_id = self.config.apps.first().map(|a| a.id.clone());
            }
            self.config.save();
        }
        if reset_defaults {
            self.config.apps = default_apps();
            self.config.active_app_id = self.config.apps.first().map(|a| a.id.clone());
            self.config.save();
        }
    }
}

impl App for OneBytestroneApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let win = ui.window();
        if win == Self::add_app_window() {
            self.add_app_ui(ui);
        } else if win == Self::manage_window() {
            self.manage_apps_ui(ui);
        } else {
            self.main_ui(ui);
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        if !self.dock_icon_applied {
            self.dock_icon_applied = true;
            set_macos_dock_icon(crate::DOCK_ICON_PNG);
        }
        if app.windows().is_empty() {
            app.quit();
        }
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
