use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, Sender};

use cpui::{Rect, Ui, Waker};
use url::Url;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, PageLoadEvent, Rect as WryRect, WebContext, WebView, WebViewBuilder};

use crate::config::{AppEntry, webview_data_dir};

const BRIDGE_JS: &str = r#"
(function() {
  if (window.__oneBridgeInstalled) return;
  window.__oneBridgeInstalled = true;

  // Keyboard shortcuts forwarded to the native One shell
  window.addEventListener('keydown', function(e) {
    var mod = e.metaKey || e.ctrlKey;
    if (!mod) return;
    var key = (e.key || '').toLowerCase();
    if (key === 'k' && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      e.stopPropagation();
      window.ipc.postMessage('quick_switcher');
    } else if (key === 'n' && e.shiftKey && !e.altKey) {
      e.preventDefault();
      e.stopPropagation();
      window.ipc.postMessage('add_app');
    } else if (key === 'r' && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      e.stopPropagation();
      window.ipc.postMessage('reload');
    } else if (!e.shiftKey && !e.altKey && key >= '1' && key <= '9') {
      e.preventDefault();
      e.stopPropagation();
      window.ipc.postMessage('switch_' + key);
    }
  }, true);

  function isVisible(el) {
    if (!el) return false;
    var style = window.getComputedStyle(el);
    if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') return false;
    var r = el.getBoundingClientRect();
    return r.width > 4 && r.height > 4;
  }

  function recentlyTried(key, ms) {
    try {
      var prev = Number(sessionStorage.getItem(key) || '0');
      return prev && (Date.now() - prev) < ms;
    } catch (_) {
      return false;
    }
  }

  function markTried(key) {
    try {
      sessionStorage.setItem(key, String(Date.now()));
    } catch (_) {}
  }

  function findMicrosoftLoginTrigger() {
    var candidates = document.querySelectorAll('button, a, [role="button"], input[type="submit"], input[type="button"]');
    var pathLower = (location.pathname || '').toLowerCase();
    var onLoginRoute = pathLower.indexOf('login') !== -1 || pathLower.indexOf('signin') !== -1 || pathLower.indexOf('auth') !== -1;

    for (var i = 0; i < candidates.length; i++) {
      var el = candidates[i];
      if (!isVisible(el)) continue;
      var text = ((el.innerText || el.value || el.getAttribute('aria-label') || el.getAttribute('title') || '') + '').trim();
      var lower = text.toLowerCase();
      var href = ((el.getAttribute('href') || '') + '').toLowerCase();

      var isExplicitPhrase =
        /(log\s*in|sign\s*in|continue|login)\s*(with|using|via)?\s*(microsoft|entra|azure|office\s*365|sso)/i.test(lower) ||
        /(microsoft|entra)\s*(log\s*in|sign\s*in|sso)/i.test(lower);
      var isMsHref =
        href.indexOf('login.microsoftonline.com') !== -1 ||
        href.indexOf('/auth/microsoft') !== -1 ||
        href.indexOf('oauth2/authorization') !== -1 ||
        href.indexOf('microsoft') !== -1;

      if (isExplicitPhrase || (onLoginRoute && (isMsHref || lower === 'microsoft'))) {
        return el;
      }
    }
    return null;
  }

  var lastReported = '';
  function reportAuth(state) {
    if (lastReported === state) return;
    lastReported = state;
    try {
      window.ipc.postMessage('auth:' + state);
    } catch (_) {}
  }

  function checkAuthAndAutoSso() {
    var host = (location.hostname || '').toLowerCase();
    var pathLower = (location.pathname || '').toLowerCase();

    if (host === 'login.microsoftonline.com' || host.endsWith('.microsoftonline.com') || host === 'login.live.com') {
      reportAuth('microsoft');

      // Once initial sign-in is complete, auto-select a single @bytestrone.com account tile if shown.
      if (window.__oneAutoSelectAccount) {
        var pw = document.querySelector('input[type="password"]');
        var otp = document.querySelector('#idTxtBx_SAOTCC_OTC, input[name="otc"]');
        var err = document.querySelector('#usernameError, #passwordError, .alert-error');
        if (!isVisible(pw) && !isVisible(otp) && !isVisible(err)) {
          var tiles = document.querySelectorAll('#tilesHolder [data-test-id]');
          var matched = [];
          for (var i = 0; i < tiles.length; i++) {
            var id = (tiles[i].getAttribute('data-test-id') || '').toLowerCase();
            if (id.indexOf('@bytestrone.com') !== -1 && isVisible(tiles[i])) {
              matched.push(tiles[i]);
            }
          }
          if (matched.length === 1 && !recentlyTried('__one_auto_tile', 12000)) {
            markTried('__one_auto_tile');
            matched[0].click();
          }
        }
      }
      return;
    }

    if (host === 'bytestrone.com' || host.endsWith('.bytestrone.com')) {
      var trigger = findMicrosoftLoginTrigger();
      var onAuthPath =
        pathLower === '/login' ||
        pathLower.indexOf('/login/') !== -1 ||
        pathLower.indexOf('/signin') !== -1 ||
        pathLower.indexOf('/auth/') !== -1;

      if (trigger) {
        reportAuth('app_login');
        var originKey = '__one_auto_sso:' + location.origin;
        if (!recentlyTried(originKey, 12000)) {
          markTried(originKey);
          setTimeout(function() {
            var btn = findMicrosoftLoginTrigger();
            if (btn) btn.click();
          }, 120);
        }
        return;
      }

      if (!onAuthPath && document.readyState !== 'loading') {
        reportAuth('authenticated');
      }
    }
  }

  var scheduled = null;
  function scheduleCheck(delay) {
    if (scheduled) clearTimeout(scheduled);
    scheduled = setTimeout(function() {
      scheduled = null;
      checkAuthAndAutoSso();
    }, delay);
  }

  document.addEventListener('DOMContentLoaded', function() { scheduleCheck(150); });
  window.addEventListener('load', function() { scheduleCheck(250); });
  window.addEventListener('popstate', function() { scheduleCheck(250); });
  window.addEventListener('hashchange', function() { scheduleCheck(250); });

  var observer = new MutationObserver(function() {
    scheduleCheck(200);
  });
  if (document.documentElement) {
    observer.observe(document.documentElement, { childList: true, subtree: true });
  }
  scheduleCheck(300);
})();
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthPageState {
    MicrosoftLogin,
    AppLoginScreen,
    Authenticated,
}

#[derive(Debug, Clone)]
pub enum WebEvent {
    PageStarted { app_id: String, url: String },
    PageFinished { app_id: String, url: String },
    AuthState { app_id: String, state: AuthPageState },
    Shortcut(String),
    OpenedExternal(String),
}

pub struct WebViewPool {
    context: WebContext,
    views: HashMap<String, WebView>,
    last_bounds: HashMap<String, (i32, i32, i32, i32)>,
    last_visible: HashMap<String, bool>,
    events_tx: Sender<WebEvent>,
    events_rx: Receiver<WebEvent>,
    auto_select_account: bool,
}

impl WebViewPool {
    pub fn new(auto_select_account: bool) -> Self {
        let data_dir = webview_data_dir();
        let _ = std::fs::create_dir_all(&data_dir);
        let context = WebContext::new(Some(data_dir));
        let (events_tx, events_rx) = mpsc::channel();
        Self {
            context,
            views: HashMap::new(),
            last_bounds: HashMap::new(),
            last_visible: HashMap::new(),
            events_tx,
            events_rx,
            auto_select_account,
        }
    }

    pub fn set_auto_select_account(&mut self, enabled: bool) {
        self.auto_select_account = enabled;
        let script = format!("window.__oneAutoSelectAccount = {enabled};");
        for view in self.views.values() {
            let _ = view.evaluate_script(&script);
        }
    }

    pub fn drain_events(&mut self) -> Vec<WebEvent> {
        self.events_rx.try_iter().collect()
    }

    pub fn hide_all(&mut self) {
        for (id, view) in &self.views {
            if self.last_visible.get(id).copied() != Some(false) {
                let _ = view.set_visible(false);
                self.last_visible.insert(id.clone(), false);
            }
        }
    }

    pub fn ensure_and_sync(
        &mut self,
        ui: &Ui<'_>,
        app: &AppEntry,
        viewport: Rect,
        visible: bool,
        waker: &Waker,
    ) -> Result<(), String> {
        if viewport.w < 4.0 || viewport.h < 4.0 {
            return Ok(());
        }

        let x = viewport.x.round() as i32;
        let y = viewport.y.round() as i32;
        let w = (viewport.w.round() as i32).max(1);
        let h = (viewport.h.round() as i32).max(1);
        let target_bounds = (x, y, w, h);

        let wry_bounds = WryRect {
            position: LogicalPosition::new(x, y).into(),
            size: LogicalSize::new(w, h).into(),
        };

        for (id, view) in &self.views {
            if id != &app.id && self.last_visible.get(id).copied() != Some(false) {
                let _ = view.set_visible(false);
                self.last_visible.insert(id.clone(), false);
            }
        }

        if !self.views.contains_key(&app.id) {
            let app_id_load = app.id.clone();
            let tx_load = self.events_tx.clone();
            let waker_load = waker.clone();

            let app_id_ipc = app.id.clone();
            let tx_ipc = self.events_tx.clone();
            let waker_ipc = waker.clone();

            let tx_ext = self.events_tx.clone();
            let waker_ext = waker.clone();

            let init_script = format!(
                "window.__oneAutoSelectAccount = {};\n{}",
                self.auto_select_account, BRIDGE_JS
            );

            let view = WebViewBuilder::new_with_web_context(&mut self.context)
                .with_url(app.url())
                .with_bounds(wry_bounds)
                .with_visible(visible)
                .with_initialization_script(&init_script)
                .with_ipc_handler(move |req| {
                    let msg = req.body().to_owned();
                    let evt = match msg.as_str() {
                        "auth:microsoft" => WebEvent::AuthState {
                            app_id: app_id_ipc.clone(),
                            state: AuthPageState::MicrosoftLogin,
                        },
                        "auth:app_login" => WebEvent::AuthState {
                            app_id: app_id_ipc.clone(),
                            state: AuthPageState::AppLoginScreen,
                        },
                        "auth:authenticated" => WebEvent::AuthState {
                            app_id: app_id_ipc.clone(),
                            state: AuthPageState::Authenticated,
                        },
                        _ => WebEvent::Shortcut(msg),
                    };
                    let _ = tx_ipc.send(evt);
                    waker_ipc.wake();
                })
                .with_on_page_load_handler(move |event, url| {
                    let evt = match event {
                        PageLoadEvent::Started => WebEvent::PageStarted {
                            app_id: app_id_load.clone(),
                            url,
                        },
                        PageLoadEvent::Finished => WebEvent::PageFinished {
                            app_id: app_id_load.clone(),
                            url,
                        },
                    };
                    let _ = tx_load.send(evt);
                    waker_load.wake();
                })
                .with_new_window_req_handler(move |url, _features| {
                    if is_shared_sso_or_org_url(&url) {
                        NewWindowResponse::Allow
                    } else {
                        let _ = open::that_detached(&url);
                        let _ = tx_ext.send(WebEvent::OpenedExternal(url));
                        waker_ext.wake();
                        NewWindowResponse::Deny
                    }
                })
                .build_as_child(ui)
                .map_err(|e| e.to_string())?;

            self.views.insert(app.id.clone(), view);
            self.last_bounds.insert(app.id.clone(), target_bounds);
            self.last_visible.insert(app.id.clone(), visible);
            return Ok(());
        }

        if let Some(view) = self.views.get(&app.id) {
            if self.last_bounds.get(&app.id).copied() != Some(target_bounds) {
                let _ = view.set_bounds(wry_bounds);
                self.last_bounds.insert(app.id.clone(), target_bounds);
            }
            if self.last_visible.get(&app.id).copied() != Some(visible) {
                let _ = view.set_visible(visible);
                self.last_visible.insert(app.id.clone(), visible);
            }
        }

        Ok(())
    }

    pub fn go_back(&self, app_id: &str) {
        if let Some(view) = self.views.get(app_id) {
            let _ = view.evaluate_script("window.history.back()");
        }
    }

    pub fn go_forward(&self, app_id: &str) {
        if let Some(view) = self.views.get(app_id) {
            let _ = view.evaluate_script("window.history.forward()");
        }
    }

    pub fn reload(&self, app_id: &str) {
        if let Some(view) = self.views.get(app_id) {
            let _ = view.reload();
        }
    }

    pub fn load_home(&self, app: &AppEntry) {
        if let Some(view) = self.views.get(&app.id) {
            let _ = view.load_url(&app.url());
        }
    }

    pub fn remove_app(&mut self, app_id: &str) {
        if let Some(view) = self.views.remove(app_id) {
            let _ = view.set_visible(false);
        }
        self.last_bounds.remove(app_id);
        self.last_visible.remove(app_id);
    }

    /// Clears shared Microsoft Entra SSO & Bytestrone browsing data across the WebContext,
    /// resets active views, and reloads the first app into the login gate.
    pub fn sign_out_all(&mut self, active_app: Option<&AppEntry>) {
        self.set_auto_select_account(false);
        if let Some(any_view) = self.views.values().next() {
            let _ = any_view.clear_all_browsing_data();
        }
        let active_id = active_app.map(|a| a.id.clone());
        let ids: Vec<String> = self.views.keys().cloned().collect();
        for id in ids {
            if Some(&id) != active_id.as_ref() {
                self.remove_app(&id);
            }
        }
        if let Some(app) = active_app {
            self.load_home(app);
        }
    }
}

fn is_shared_sso_or_org_url(raw: &str) -> bool {
    let Ok(parsed) = Url::parse(raw) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == "bytestrone.com"
        || host.ends_with(".bytestrone.com")
        || host == "login.microsoftonline.com"
        || host.ends_with(".microsoftonline.com")
        || host == "login.live.com"
        || host.ends_with(".live.com")
        || host.ends_with(".msauth.net")
        || host.ends_with(".msftauth.net")
        || host.ends_with(".microsoft.com")
}
