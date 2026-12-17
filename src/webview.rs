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
    if (el.closest && el.closest('[aria-hidden="true"], [hidden]')) return false;
    var style = window.getComputedStyle(el);
    if (style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') return false;
    if (!el.offsetParent && style.position !== 'fixed') return false;
    var r = el.getBoundingClientRect();
    if (r.width <= 4 || r.height <= 4) return false;
    if (r.right <= 0 || r.left >= (window.innerWidth || 2000)) return false;
    return true;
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
    var onLoginRoute =
      pathLower.indexOf('login') !== -1 ||
      pathLower.indexOf('sign-in') !== -1 ||
      pathLower.indexOf('signin') !== -1 ||
      pathLower.indexOf('auth') !== -1;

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

  function isAuthHostOrPath(host, pathLower) {
    if (host === 'auth.bytestrone.com' || host.indexOf('auth.') === 0) {
      return true;
    }
    return (
      pathLower === '/login' ||
      pathLower.indexOf('/login') !== -1 ||
      pathLower.indexOf('/sign-in') !== -1 ||
      pathLower.indexOf('/signin') !== -1 ||
      pathLower.indexOf('/auth/') !== -1 ||
      pathLower.indexOf('/oauth') !== -1 ||
      pathLower.indexOf('/realms/') !== -1 ||
      pathLower.indexOf('/callback') !== -1
    );
  }

  function looksLikeTransientLoader() {
    var text = (document.body && document.body.innerText ? document.body.innerText : '').replace(/\s+/g, ' ').trim();
    if (text.length < 20) return true;
    if (text.length < 80) {
      var lower = text.toLowerCase();
      if (
        lower.indexOf('loading') !== -1 ||
        lower.indexOf('signing in') !== -1 ||
        lower.indexOf('redirecting') !== -1 ||
        lower.indexOf('authenticating') !== -1 ||
        lower.indexOf('verifying') !== -1
      ) {
        return true;
      }
    }
    return false;
  }

  function checkAuthAndAutoSso() {
    var host = (location.hostname || '').toLowerCase();
    var pathLower = (location.pathname || '').toLowerCase();

    if (host === 'login.microsoftonline.com' || host.endsWith('.microsoftonline.com') || host === 'login.live.com') {
      window.__oneAuthDone = false;
      reportAuth('microsoft');

      var pw = document.querySelector('input[type="password"]');
      var otp = document.querySelector('#idTxtBx_SAOTCC_OTC, input[name="otc"], #idRichContext_DisplaySign');
      var userInput = document.querySelector('input[name="loginfmt"]');
      var err = document.querySelector('#usernameError, #passwordError, .alert-error');

      if (!isVisible(pw) && !isVisible(otp) && !isVisible(userInput) && !isVisible(err)) {
        // Always opt into persistent Entra session ("Stay signed in?") after user authenticates,
        // including on initial login, so ESTSAUTHPERSISTENT survives quitting OneApp.
        var bodyTextLower = (document.body && document.body.innerText ? document.body.innerText : '').toLowerCase();
        var kmsiMarker = document.querySelector('#KmsiDescription, #KmsiCheckboxField, input[name="DontShowAgain"]');
        var yesBtn = document.querySelector('#idSIButton9');
        if (!isVisible(yesBtn)) {
          yesBtn = null;
          var allBtns = document.querySelectorAll('button, input[type="submit"], input[type="button"]');
          for (var b = 0; b < allBtns.length; b++) {
            var bLabel = ((allBtns[b].innerText || allBtns[b].value || '') + '').trim().toLowerCase();
            if (bLabel === 'yes' && isVisible(allBtns[b])) {
              yesBtn = allBtns[b];
              break;
            }
          }
        }
        var yesLabel = yesBtn ? ((yesBtn.innerText || yesBtn.value || '') + '').trim().toLowerCase() : '';
        var onKmsi =
          (isVisible(kmsiMarker) || bodyTextLower.indexOf('stay signed in?') !== -1) &&
          isVisible(yesBtn) &&
          (yesLabel === 'yes' || isVisible(kmsiMarker));
        if (onKmsi) {
          var dontShow = document.querySelector('#KmsiCheckboxField, input[name="DontShowAgain"]');
          if (dontShow && !dontShow.checked) {
            if (isVisible(dontShow)) {
              dontShow.click();
            } else {
              var lbl = document.querySelector('label[for="KmsiCheckboxField"]');
              if (lbl && isVisible(lbl)) {
                lbl.click();
              } else {
                dontShow.checked = true;
                dontShow.dispatchEvent(new Event('change', { bubbles: true }));
              }
            }
          }
          if (!recentlyTried('__one_auto_kmsi', 3000)) {
            markTried('__one_auto_kmsi');
            setTimeout(function() {
              var btn = document.querySelector('#idSIButton9');
              if (!isVisible(btn)) {
                var btns = document.querySelectorAll('button, input[type="submit"], input[type="button"]');
                for (var k = 0; k < btns.length; k++) {
                  var txt = ((btns[k].innerText || btns[k].value || '') + '').trim().toLowerCase();
                  if (txt === 'yes' && isVisible(btns[k])) {
                    btn = btns[k];
                    break;
                  }
                }
              }
              if (btn && isVisible(btn)) btn.click();
            }, 120);
          }
          return;
        }

        // Once initial sign-in is complete, auto-select a single signed-in account tile if shown.
        if (window.__oneAutoSelectAccount) {
          var tiles = document.querySelectorAll('#tilesHolder [data-test-id], [role="button"][data-test-id]');
          var byEmail = {};
          var emails = [];
          for (var i = 0; i < tiles.length; i++) {
            var el = tiles[i];
            var id = (el.getAttribute('data-test-id') || '').trim().toLowerCase();
            if (!id || id.indexOf('@') === -1 || id.indexOf('other') !== -1 || !isVisible(el)) {
              continue;
            }
            if (!byEmail[id]) {
              byEmail[id] = el.closest('[role="button"], .tile, .table') || el;
              emails.push(id);
            }
          }
          if (emails.length === 1 && !recentlyTried('__one_auto_tile', 8000)) {
            markTried('__one_auto_tile');
            byEmail[emails[0]].click();
          }
        }
      }
      return;
    }

    if (host === 'bytestrone.com' || host.endsWith('.bytestrone.com')) {
      var trigger = findMicrosoftLoginTrigger();
      var onAuthPath = isAuthHostOrPath(host, pathLower);

      if (trigger) {
        window.__oneAuthDone = false;
        reportAuth('app_login');
        var originKey = '__one_auto_sso:' + location.origin;
        if (!recentlyTried(originKey, 8000)) {
          markTried(originKey);
          setTimeout(function() {
            var btn = findMicrosoftLoginTrigger();
            if (btn) btn.click();
          }, 120);
        }
        return;
      }

      if (onAuthPath) {
        window.__oneAuthDone = false;
        scheduleCheck(300);
        return;
      }

      if (document.readyState === 'loading' || looksLikeTransientLoader()) {
        scheduleCheck(300);
        return;
      }

      window.__oneAuthDone = true;
      reportAuth('authenticated');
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

  function onRouteChange() {
    window.__oneAuthDone = false;
    scheduleCheck(150);
  }
  ['pushState', 'replaceState'].forEach(function(fn) {
    var orig = history[fn];
    if (typeof orig === 'function') {
      history[fn] = function() {
        var res = orig.apply(this, arguments);
        onRouteChange();
        return res;
      };
    }
  });
  var observer = new MutationObserver(function() {
    if (!window.__oneAuthDone) {
      scheduleCheck(200);
    }
  });
  if (document.documentElement) {
    observer.observe(document.documentElement, { childList: true, subtree: true });
  }
  document.addEventListener('DOMContentLoaded', function() {
    if (document.documentElement && !window.__oneObserverAttached) {
      window.__oneObserverAttached = true;
      observer.observe(document.documentElement, { childList: true, subtree: true });
    }
    scheduleCheck(150);
  });
  window.addEventListener('load', function() { scheduleCheck(250); });
  window.addEventListener('popstate', onRouteChange);
  window.addEventListener('hashchange', onRouteChange);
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

            let mut builder = WebViewBuilder::new_with_web_context(&mut self.context)
                .with_url(app.url())
                .with_bounds(wry_bounds)
                .with_visible(visible)
                .with_initialization_script(&init_script);
            if let Some(ua) = platform_user_agent() {
                builder = builder.with_user_agent(ua);
            }
            let view = builder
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
                if visible {
                    raise_webview_layer_order(ui);
                }
            }
        }

        Ok(())
    }

    pub fn has_view(&self, app_id: &str) -> bool {
        self.views.contains_key(app_id)
    }

    /// Forces macOS CoreAnimation / WKWebView to re-composite the active view after
    /// authentication transitions or header relayouts so it never remains blank until a tab switch.
    pub fn refresh_compositor(&self, ui: &Ui<'_>, app_id: &str) {
        if !self.last_visible.get(app_id).copied().unwrap_or(false) {
            return;
        }
        let Some(view) = self.views.get(app_id) else {
            return;
        };
        let _ = view.set_visible(false);
        flush_macos_transactions();
        let _ = view.set_visible(true);
        raise_webview_layer_order(ui);
        flush_macos_transactions();
        let _ = view.evaluate_script("window.dispatchEvent(new Event('resize'));");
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

    /// Forces an IPC round-trip with the WebKit cookie store so newly issued
    /// persistent SSO cookies (like ESTSAUTHPERSISTENT) commit before shutdown.
    pub fn flush_cookies(&self) {
        if let Some(any_view) = self.views.values().next() {
            let _ = any_view.cookies();
        }
    }
}

impl Drop for WebViewPool {
    fn drop(&mut self) {
        self.flush_cookies();
    }
}

#[cfg(target_os = "macos")]
fn raise_webview_layer_order(ui: &Ui<'_>) {
    use cpui::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Bool};

    let Ok(handle) = ui.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    let ns_view = appkit.ns_view.as_ptr().cast::<AnyObject>();
    if ns_view.is_null() {
        return;
    }

    // SAFETY: runs on the main thread for a live winit NSView containing cpui-render's CALayer and child WKWebViews.
    unsafe {
        let mut child_layers: Vec<*mut AnyObject> = Vec::new();
        let subviews: *mut AnyObject = msg_send![ns_view, subviews];
        if !subviews.is_null() {
            let count: usize = msg_send![subviews, count];
            for i in 0..count {
                let subview: *mut AnyObject = msg_send![subviews, objectAtIndex: i];
                if !subview.is_null() {
                    let _: () = msg_send![subview, setWantsLayer: Bool::YES];
                    let layer: *mut AnyObject = msg_send![subview, layer];
                    if !layer.is_null() {
                        let _: () = msg_send![layer, setZPosition: 10.0f64];
                        child_layers.push(layer);
                    }
                    let _: () = msg_send![subview, setNeedsLayout: Bool::YES];
                    let _: () = msg_send![subview, setNeedsDisplay: Bool::YES];
                }
            }
        }

        let root_layer: *mut AnyObject = msg_send![ns_view, layer];
        if !root_layer.is_null() {
            let sublayers: *mut AnyObject = msg_send![root_layer, sublayers];
            if !sublayers.is_null() {
                let count: usize = msg_send![sublayers, count];
                for i in 0..count {
                    let layer: *mut AnyObject = msg_send![sublayers, objectAtIndex: i];
                    if !layer.is_null() && !child_layers.contains(&layer) {
                        let _: () = msg_send![layer, setZPosition: -10.0f64];
                    }
                }
            }
        }
        let _: () = msg_send![ns_view, setNeedsDisplay: Bool::YES];
    }
}

#[cfg(not(target_os = "macos"))]
fn raise_webview_layer_order(_ui: &Ui<'_>) {}

#[cfg(target_os = "macos")]
fn flush_macos_transactions() {
    use objc2::msg_send;
    use objc2::runtime::AnyClass;

    // SAFETY: CATransaction +flush is thread-safe on the main thread when QuartzCore is loaded.
    unsafe {
        if let Some(cls) = AnyClass::get(c"CATransaction") {
            let _: () = msg_send![cls, flush];
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn flush_macos_transactions() {}

#[cfg(target_os = "macos")]
fn platform_user_agent() -> Option<String> {
    use std::ffi::CStr;
    use std::sync::OnceLock;

    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    static UA: OnceLock<String> = OnceLock::new();
    Some(
        UA.get_or_init(|| {
            // SAFETY: queries Foundation NSBundle metadata for installed Safari on main thread/process.
            let safari_ver = unsafe {
                let path: *mut AnyObject = msg_send![
                    class!(NSString),
                    stringWithUTF8String: c"/Applications/Safari.app".as_ptr()
                ];
                let bundle: *mut AnyObject = if !path.is_null() {
                    msg_send![class!(NSBundle), bundleWithPath: path]
                } else {
                    std::ptr::null_mut()
                };
                let key: *mut AnyObject = msg_send![
                    class!(NSString),
                    stringWithUTF8String: c"CFBundleShortVersionString".as_ptr()
                ];
                let val: *mut AnyObject = if !bundle.is_null() && !key.is_null() {
                    msg_send![bundle, objectForInfoDictionaryKey: key]
                } else {
                    std::ptr::null_mut()
                };
                let cstr: *const std::ffi::c_char = if !val.is_null() {
                    msg_send![val, UTF8String]
                } else {
                    std::ptr::null()
                };
                if !cstr.is_null() {
                    CStr::from_ptr(cstr).to_string_lossy().into_owned()
                } else {
                    "18.5".to_owned()
                }
            };
            format!(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/{safari_ver} Safari/605.1.15"
            )
        })
        .clone(),
    )
}

#[cfg(not(target_os = "macos"))]
fn platform_user_agent() -> Option<String> {
    None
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

#[cfg(test)]
mod tests {
    use super::platform_user_agent;

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_user_agent_matches_safari_format() {
        let ua = platform_user_agent().expect("Safari UA should be built on macOS");
        assert!(ua.contains("Version/"));
        assert!(ua.ends_with("Safari/605.1.15"));
    }
}
