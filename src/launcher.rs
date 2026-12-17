use std::process::Command;

use crate::config::{AppEntry, BrowserChoice};

/// Result of launching or focusing a portal in the chosen browser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchOutcome {
    FocusedExistingTab,
    OpenedNewTab,
}

/// Normalizes an app URL into a base prefix used to match open browser tabs.
pub fn tab_match_prefix(raw_url: &str) -> String {
    let mut trimmed = raw_url.trim().trim_end_matches('/');
    for suffix in ["/login", "/sign-in", "/signin"] {
        if let Some(stripped) = trimmed.strip_suffix(suffix) {
            trimmed = stripped.trim_end_matches('/');
            break;
        }
    }
    trimmed.to_string()
}

/// Opens an app URL in the user's selected browser, focusing an already-open matching tab when possible.
pub fn open_or_focus_app(browser: BrowserChoice, app: &AppEntry) -> Result<LaunchOutcome, String> {
    let url = app.url();
    let prefix = tab_match_prefix(&url);

    #[cfg(target_os = "macos")]
    if !prefix.is_empty() && try_focus_existing_tab(browser, &prefix) {
        return Ok(LaunchOutcome::FocusedExistingTab);
    }

    open_in_browser(browser, &url)?;
    Ok(LaunchOutcome::OpenedNewTab)
}

fn open_in_browser(browser: BrowserChoice, url: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    if let Some(app_name) = browser.bundle_app_name() {
        let status = Command::new("open")
            .args(["-a", app_name, url])
            .status()
            .map_err(|err| format!("Failed to launch {app_name}: {err}"))?;
        if status.success() {
            return Ok(());
        }
        return Err(format!("{app_name} could not open {url} (exit {status})"));
    }

    #[cfg(not(target_os = "macos"))]
    let _ = browser;

    open::that_detached(url).map_err(|err| format!("Failed to open default browser: {err}"))
}

#[cfg(target_os = "macos")]
fn try_focus_existing_tab(browser: BrowserChoice, target_prefix: &str) -> bool {
    let Some(script) = focus_tab_script(browser) else {
        return false;
    };

    let Ok(output) = Command::new("osascript")
        .args(["-e", script, target_prefix])
        .output()
    else {
        return false;
    };

    if !output.status.success() {
        return false;
    }

    String::from_utf8_lossy(&output.stdout).trim() == "focused"
}

#[cfg(target_os = "macos")]
fn focus_tab_script(browser: BrowserChoice) -> Option<&'static str> {
    match browser {
        BrowserChoice::Edge => Some(EDGE_FOCUS_TAB_SCRIPT),
        BrowserChoice::Safari => Some(SAFARI_FOCUS_TAB_SCRIPT),
        BrowserChoice::Default => None,
    }
}

#[cfg(target_os = "macos")]
const EDGE_FOCUS_TAB_SCRIPT: &str = r##"on run argv
  set targetBase to item 1 of argv
  set targetSlash to targetBase & "/"
  set targetQuery to targetBase & "?"
  set targetHash to targetBase & "#"
  if application "Microsoft Edge" is running then
    tell application "Microsoft Edge"
      repeat with w in windows
        set tabCount to count of tabs of w
        repeat with i from 1 to tabCount
          try
            set tabUrl to URL of tab i of w
            if tabUrl is not missing value then
              if tabUrl is equal to targetBase or tabUrl starts with targetSlash or tabUrl starts with targetQuery or tabUrl starts with targetHash then
                set active tab index of w to i
                set index of w to 1
                activate
                return "focused"
              end if
            end if
          end try
        end repeat
      end repeat
    end tell
  end if
  return "not_found"
end run"##;

#[cfg(target_os = "macos")]
const SAFARI_FOCUS_TAB_SCRIPT: &str = r##"on run argv
  set targetBase to item 1 of argv
  set targetSlash to targetBase & "/"
  set targetQuery to targetBase & "?"
  set targetHash to targetBase & "#"
  if application "Safari" is running then
    tell application "Safari"
      repeat with w in windows
        repeat with t in tabs of w
          try
            set tabUrl to URL of t
            if tabUrl is not missing value then
              if tabUrl is equal to targetBase or tabUrl starts with targetSlash or tabUrl starts with targetQuery or tabUrl starts with targetHash then
                set current tab of w to t
                set index of w to 1
                activate
                return "focused"
              end if
            end if
          end try
        end repeat
      end repeat
    end tell
  end if
  return "not_found"
end run"##;

#[cfg(test)]
mod tests {
    use super::tab_match_prefix;

    #[test]
    fn normalizes_tab_match_prefixes() {
        assert_eq!(
            tab_match_prefix("https://one.bytestrone.com/timesheet/"),
            "https://one.bytestrone.com/timesheet"
        );
        assert_eq!(
            tab_match_prefix("https://internal.bytestrone.com/group-management/login"),
            "https://internal.bytestrone.com/group-management"
        );
        assert_eq!(
            tab_match_prefix("https://one.bytestrone.com/care/sign-in/"),
            "https://one.bytestrone.com/care"
        );
    }
}
