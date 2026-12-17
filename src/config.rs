use std::fs;
use std::path::PathBuf;

use cpui::{Appearance, IconName};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

pub const BASE_URL: &str = "https://one.bytestrone.com";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AppIcon {
    Clock,
    ShieldCheck,
    CalendarCheck,
    ClipboardCheck,
    Building,
    Modules,
    Globe,
    Users,
    Rocket,
    CreditCard,
    Database,
    FileConfig,
    Folder,
    Zap,
    Compass,
    #[default]
    Sparkle,
}

impl AppIcon {
    pub const ALL: &'static [(AppIcon, &'static str)] = &[
        (AppIcon::Clock, "Clock"),
        (AppIcon::ShieldCheck, "Care / Support"),
        (AppIcon::CalendarCheck, "Calendar"),
        (AppIcon::ClipboardCheck, "Tasks"),
        (AppIcon::Building, "Organization"),
        (AppIcon::Modules, "Apps"),
        (AppIcon::Users, "People"),
        (AppIcon::CreditCard, "Finance"),
        (AppIcon::Rocket, "Projects"),
        (AppIcon::Database, "Data"),
        (AppIcon::FileConfig, "Admin"),
        (AppIcon::Folder, "Files"),
        (AppIcon::Globe, "Web"),
        (AppIcon::Compass, "Explore"),
        (AppIcon::Zap, "Quick"),
        (AppIcon::Sparkle, "General"),
    ];

    pub fn icon_name(self) -> IconName {
        match self {
            AppIcon::Clock => IconName::Clock,
            AppIcon::ShieldCheck => IconName::ShieldCheck,
            AppIcon::CalendarCheck => IconName::CalendarCheck,
            AppIcon::ClipboardCheck => IconName::ClipboardCheck,
            AppIcon::Building => IconName::Building,
            AppIcon::Modules => IconName::Modules,
            AppIcon::Globe => IconName::Globe,
            AppIcon::Users => IconName::Users,
            AppIcon::Rocket => IconName::Rocket,
            AppIcon::CreditCard => IconName::CreditCard,
            AppIcon::Database => IconName::Database,
            AppIcon::FileConfig => IconName::FileConfig,
            AppIcon::Folder => IconName::Folder,
            AppIcon::Zap => IconName::Zap,
            AppIcon::Compass => IconName::Compass,
            AppIcon::Sparkle => IconName::Sparkle,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub const OPTIONS: &'static [(ThemeMode, &'static str)] = &[
        (ThemeMode::System, "System"),
        (ThemeMode::Light, "Light"),
        (ThemeMode::Dark, "Dark"),
    ];

    pub fn to_appearance(self) -> Appearance {
        match self {
            ThemeMode::System => Appearance::System,
            ThemeMode::Light => Appearance::Light,
            ThemeMode::Dark => Appearance::Dark,
        }
    }

    pub fn next(self) -> Self {
        match self {
            ThemeMode::System => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::Dark => ThemeMode::System,
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            ThemeMode::System => IconName::Monitor,
            ThemeMode::Light => IconName::Sun,
            ThemeMode::Dark => IconName::Moon,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::System => "System theme",
            ThemeMode::Light => "Light theme",
            ThemeMode::Dark => "Dark theme",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub slug: String,
    #[serde(default)]
    pub icon: AppIcon,
}

impl AppEntry {
    pub fn url(&self) -> String {
        build_app_url(&self.slug)
    }

    pub fn display_target(&self) -> String {
        let clean = normalize_slug(&self.slug);
        if let Some(rest) = clean
            .strip_prefix("https://")
            .or_else(|| clean.strip_prefix("http://"))
        {
            rest.to_owned()
        } else {
            format!("/{clean}")
        }
    }
}

const PREBUILT_VERSION: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrowserChoice {
    Edge,
    Safari,
    Default,
}

impl BrowserChoice {
    pub const ALL: [BrowserChoice; 3] = [
        BrowserChoice::Edge,
        BrowserChoice::Safari,
        BrowserChoice::Default,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BrowserChoice::Edge => "Microsoft Edge",
            BrowserChoice::Safari => "Safari",
            BrowserChoice::Default => "System Default",
        }
    }

    pub fn bundle_app_name(self) -> Option<&'static str> {
        match self {
            BrowserChoice::Edge => Some("Microsoft Edge"),
            BrowserChoice::Safari => Some("Safari"),
            BrowserChoice::Default => None,
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            BrowserChoice::Edge => {
                "Recommended on company Macs. Uses Intune Platform SSO and keeps Microsoft Entra sessions across restarts."
            }
            BrowserChoice::Safari => {
                "Built-in macOS browser with native Platform SSO and Apple Keychain session persistence."
            }
            BrowserChoice::Default => {
                "Opens portals in whatever browser macOS currently uses as your default."
            }
        }
    }

    pub fn is_installed(self) -> bool {
        #[cfg(target_os = "macos")]
        {
            let bundle = match self {
                BrowserChoice::Edge => "Microsoft Edge.app",
                BrowserChoice::Safari => "Safari.app",
                BrowserChoice::Default => return true,
            };
            if PathBuf::from("/Applications").join(bundle).exists() {
                return true;
            }
            if let Some(home) = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf()) {
                return home.join("Applications").join(bundle).exists();
            }
            false
        }
        #[cfg(not(target_os = "macos"))]
        {
            matches!(self, BrowserChoice::Default)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub apps: Vec<AppEntry>,
    pub active_app_id: Option<String>,
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub prebuilt_version: u32,
    #[serde(default)]
    pub has_signed_in: bool,
    #[serde(default)]
    pub browser: Option<BrowserChoice>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let apps = default_apps();
        let active_app_id = apps.first().map(|a| a.id.clone());
        Self {
            apps,
            active_app_id,
            theme: ThemeMode::System,
            prebuilt_version: PREBUILT_VERSION,
            has_signed_in: false,
            browser: None,
        }
    }
}

pub fn default_apps() -> Vec<AppEntry> {
    vec![
        AppEntry {
            id: "timesheet".to_owned(),
            name: "Timesheet".to_owned(),
            slug: "timesheet".to_owned(),
            icon: AppIcon::Clock,
        },
        AppEntry {
            id: "care".to_owned(),
            name: "Care".to_owned(),
            slug: "care".to_owned(),
            icon: AppIcon::ShieldCheck,
        },
        AppEntry {
            id: "appraisal".to_owned(),
            name: "Appraisal".to_owned(),
            slug: "appraisal".to_owned(),
            icon: AppIcon::ClipboardCheck,
        },
        AppEntry {
            id: "group-management".to_owned(),
            name: "Group Management".to_owned(),
            slug: "https://internal.bytestrone.com/group-management".to_owned(),
            icon: AppIcon::Users,
        },
    ]
}

/// Normalizes user input such as `leave`, `/leave`, or `https://one.bytestrone.com/leave`
/// into a clean slug (`leave`). If a full external URL for another host is entered, keeps it trimmed.
pub fn normalize_slug(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed
        .strip_prefix("https://one.bytestrone.com")
        .or_else(|| trimmed.strip_prefix("http://one.bytestrone.com"))
    {
        return rest.trim_matches('/').to_owned();
    }
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return trimmed.to_owned();
    }
    trimmed.trim_matches('/').to_owned()
}

pub fn build_app_url(slug: &str) -> String {
    let clean = normalize_slug(slug);
    if clean.starts_with("https://") || clean.starts_with("http://") {
        return clean;
    }
    if clean.is_empty() {
        BASE_URL.to_owned()
    } else {
        format!("{BASE_URL}/{clean}")
    }
}

pub fn make_app_id(slug: &str, existing: &[AppEntry]) -> String {
    let base: String = normalize_slug(slug)
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let base = if base.is_empty() {
        "app".to_owned()
    } else {
        base
    };
    if !existing.iter().any(|a| a.id == base) {
        return base;
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{base}-{n}");
        if !existing.iter().any(|a| a.id == candidate) {
            return candidate;
        }
        n += 1;
    }
}

pub fn project_dirs() -> Option<ProjectDirs> {
    ProjectDirs::from("com", "Bytestrone", "One")
}

pub fn config_file_path() -> PathBuf {
    if let Some(dirs) = project_dirs() {
        dirs.config_dir().join("apps.json")
    } else {
        PathBuf::from("onebytestrone-apps.json")
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let path = config_file_path();
        let Ok(bytes) = fs::read(&path) else {
            return Self::default();
        };
        let mut config: AppConfig = serde_json::from_slice(&bytes).unwrap_or_default();
        if config.apps.is_empty() {
            config.apps = default_apps();
        } else if config.prebuilt_version < PREBUILT_VERSION {
            let mut changed = false;
            for prebuilt in default_apps() {
                let exists = config.apps.iter().any(|a| {
                    a.id == prebuilt.id || a.url().eq_ignore_ascii_case(&prebuilt.url())
                });
                if !exists {
                    config.apps.push(prebuilt);
                    changed = true;
                }
            }
            config.prebuilt_version = PREBUILT_VERSION;
            if changed {
                config.save();
            }
        }
        if config
            .active_app_id
            .as_ref()
            .is_none_or(|id| !config.apps.iter().any(|a| &a.id == id))
        {
            config.active_app_id = config.apps.first().map(|a| a.id.clone());
        }
        config
    }

    pub fn save(&self) {
        let path = config_file_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = fs::write(path, json);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_slugs_and_urls() {
        assert_eq!(normalize_slug("leave"), "leave");
        assert_eq!(normalize_slug(" /leave/ "), "leave");
        assert_eq!(
            normalize_slug("https://one.bytestrone.com/care/tickets"),
            "care/tickets"
        );
        assert_eq!(
            build_app_url("/timesheet"),
            "https://one.bytestrone.com/timesheet"
        );
        assert_eq!(
            build_app_url("https://internal.bytestrone.com/group-management"),
            "https://internal.bytestrone.com/group-management"
        );
        let defaults = default_apps();
        assert_eq!(defaults.len(), 4);
        assert_eq!(defaults[2].url(), "https://one.bytestrone.com/appraisal");
        assert_eq!(
            defaults[3].url(),
            "https://internal.bytestrone.com/group-management"
        );
    }

    #[test]
    fn generates_unique_app_ids() {
        let existing = default_apps();
        assert_eq!(make_app_id("leave", &existing), "leave");
        assert_eq!(make_app_id("timesheet", &existing), "timesheet-2");
    }

    #[test]
    fn deserializes_legacy_config_without_browser() {
        let raw = r#"{
            "apps": [],
            "active_app_id": null,
            "theme": "Dark",
            "prebuilt_version": 2,
            "has_signed_in": true
        }"#;
        let cfg: AppConfig = serde_json::from_str(raw).expect("valid legacy json");
        assert_eq!(cfg.browser, None);
        assert_eq!(cfg.theme, ThemeMode::Dark);
    }
}

