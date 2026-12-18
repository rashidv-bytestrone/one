use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use cpui::{Rect, Ui, Waker};
use url::Url;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, PageLoadEvent, Rect as WryRect, WebContext, WebView, WebViewBuilder};

use crate::config::{AppEntry, project_dirs, webview_data_dir};

const BRIDGE_JS: &str = r#"
(function() {
  if (window.__oneBridgeInstalled) return;
  window.__oneBridgeInstalled = true;

  // Persist Group Management (internal.bytestrone.com) sessionStorage auth keys
  // (auth-store and msal.* cache) across WKWebView restarts via localStorage.
  (function installSessionPersistence() {
    var h = (location.hostname || '').toLowerCase();
    if (h !== 'internal.bytestrone.com') return;
    var PREFIX = '__one_ss_cache:';
    function shouldPersistKey(k) {
      if (!k) return false;
      if (
        k.indexOf('__one_') === 0 ||
        k.indexOf('interaction.status') !== -1 ||
        k.indexOf('request.params') !== -1 ||
        k.indexOf('request.origin') !== -1 ||
        k.indexOf('urlHash') !== -1 ||
        k.indexOf('temp.cache') !== -1 ||
        k.indexOf('code.verifier') !== -1
      ) {
        return false;
      }
      return k === 'auth-store' || k.indexOf('msal.') === 0 || k.indexOf('msal_') === 0;
    }
    try {
      var ss = window.sessionStorage;
      var ls = window.localStorage;
      if (!ss || !ls) return;
      var proto = Storage.prototype;
      var origSet = proto.setItem;
      var origRemove = proto.removeItem;
      var origClear = proto.clear;

      var restoredAuth = false;
      for (var i = 0; i < ls.length; i++) {
        var lk = ls.key(i);
        if (lk && lk.indexOf(PREFIX) === 0) {
          var sk = lk.slice(PREFIX.length);
          if (shouldPersistKey(sk) && ss.getItem(sk) === null) {
            var val = ls.getItem(lk);
            if (val !== null) {
              origSet.call(ss, sk, val);
              if (sk === 'auth-store') {
                try {
                  var parsed = JSON.parse(val);
                  if (parsed && parsed.state && parsed.state.isAuthenticated) {
                    restoredAuth = true;
                  }
                } catch (_) {}
              }
            }
          }
        }
      }

      if (
        restoredAuth &&
        (location.pathname === '/group-management' || location.pathname === '/group-management/') &&
        !location.hash &&
        !location.search &&
        typeof history !== 'undefined' &&
        typeof history.replaceState === 'function'
      ) {
        history.replaceState(null, '', '/group-management/houses/dashboard');
      }

      proto.setItem = function(k, v) {
        origSet.call(this, k, v);
        if (this === window.sessionStorage) {
          try {
            if (shouldPersistKey(k)) {
              origSet.call(window.localStorage, PREFIX + k, String(v));
            } else {
              origRemove.call(window.localStorage, PREFIX + k);
            }
          } catch (_) {}
        }
      };

      proto.removeItem = function(k) {
        origRemove.call(this, k);
        if (this === window.sessionStorage) {
          try {
            origRemove.call(window.localStorage, PREFIX + k);
          } catch (_) {}
        }
      };

      proto.clear = function() {
        origClear.call(this);
        if (this === window.sessionStorage) {
          try {
            var lsRef = window.localStorage;
            for (var j = lsRef.length - 1; j >= 0; j--) {
              var key = lsRef.key(j);
              if (key && key.indexOf(PREFIX) === 0) {
                origRemove.call(lsRef, key);
              }
            }
          } catch (_) {}
        }
      };
    } catch (_) {}
  })();

  // Persist Care JS-readable cookies (ucs_access_token / ucs_refresh_token) safely in
  // localStorage + document.cookie (never via wry::set_cookie, which forces HttpOnly=true).
  (function installCareCookiePersistence() {
    var h = (location.hostname || '').toLowerCase();
    if (h !== 'one.bytestrone.com') return;
    var CACHE_KEY = '__one_ucs_cookies';
    var MAX_AGE_MS = 7 * 24 * 60 * 60 * 1000;
    function readDocCookies() {
      var out = {};
      var raw = document.cookie || '';
      var parts = raw.split(';');
      for (var i = 0; i < parts.length; i++) {
        var idx = parts[i].indexOf('=');
        if (idx > 0) {
          var k = parts[i].slice(0, idx).trim();
          var v = parts[i].slice(idx + 1).trim();
          if (k === 'ucs_access_token' || k === 'ucs_refresh_token') {
            out[k] = v;
          }
        }
      }
      return out;
    }
    try {
      var p = (location.pathname || '').toLowerCase();
      var loggingOut = sessionStorage.getItem('usd_is_logging_out') === 'true';
      if (loggingOut || p.indexOf('/care/login') === 0) {
        localStorage.removeItem(CACHE_KEY);
      } else if (p.indexOf('/care') === 0) {
        var cur = readDocCookies();
        if (!cur.ucs_access_token || !cur.ucs_refresh_token) {
          var savedRaw = localStorage.getItem(CACHE_KEY);
          if (savedRaw) {
            var saved = JSON.parse(savedRaw);
            if (saved && saved.ts && (Date.now() - saved.ts) < MAX_AGE_MS) {
              if (!cur.ucs_access_token && saved.ucs_access_token) {
                document.cookie = 'ucs_access_token=' + saved.ucs_access_token + '; path=/; max-age=604800; SameSite=Strict; Secure';
              }
              if (!cur.ucs_refresh_token && saved.ucs_refresh_token) {
                document.cookie = 'ucs_refresh_token=' + saved.ucs_refresh_token + '; path=/; max-age=604800; SameSite=Strict; Secure';
              }
            }
          }
        }
      }
      setInterval(function() {
        try {
          var pathNow = (location.pathname || '').toLowerCase();
          if (pathNow.indexOf('/care') !== 0) return;
          if (sessionStorage.getItem('usd_is_logging_out') === 'true' || pathNow.indexOf('/care/login') === 0) {
            localStorage.removeItem(CACHE_KEY);
            return;
          }
          var cur = readDocCookies();
          if (cur.ucs_access_token || cur.ucs_refresh_token) {
            localStorage.setItem(CACHE_KEY, JSON.stringify({
              ucs_access_token: cur.ucs_access_token || '',
              ucs_refresh_token: cur.ucs_refresh_token || '',
              ts: Date.now()
            }));
          }
        } catch (_) {}
      }, 2000);
    } catch (_) {}
  })();

  // Non-PII HTTP error diagnostics for Bytestrone portals
  (function installHttpErrorDiag() {
    var h = (location.hostname || '').toLowerCase();
    if (h !== 'bytestrone.com' && !h.endsWith('.bytestrone.com')) return;
    function pathOnly(u) {
      try { return new URL(String(u), location.href).pathname || '/'; } catch (_) { return '/'; }
    }
    if (typeof window.fetch === 'function') {
      var origFetch = window.fetch;
      window.fetch = function(input) {
        var reqUrl = typeof input === 'string' ? input : (input && input.url ? input.url : '');
        return origFetch.apply(this, arguments).then(function(resp) {
          if (resp && resp.status >= 400) {
            reportDiag('http host=' + h + ' page=' + (location.pathname || '/') + ' api=' + pathOnly(reqUrl) + ' status=' + resp.status);
          }
          return resp;
        });
      };
    }
    if (typeof XMLHttpRequest !== 'undefined') {
      var origOpen = XMLHttpRequest.prototype.open;
      var origSend = XMLHttpRequest.prototype.send;
      XMLHttpRequest.prototype.open = function(m, u) {
        this.__oneUrl = u;
        return origOpen.apply(this, arguments);
      };
      XMLHttpRequest.prototype.send = function() {
        var xhr = this;
        xhr.addEventListener('loadend', function() {
          if (xhr.status >= 400) {
            reportDiag('http host=' + h + ' page=' + (location.pathname || '/') + ' api=' + pathOnly(xhr.__oneUrl) + ' status=' + xhr.status);
          }
        });
        return origSend.apply(this, arguments);
      };
    }
    window.addEventListener('unhandledrejection', function(e) {
      var msg = e && e.reason ? (e.reason.message || String(e.reason)) : 'rej';
      reportDiag('rej host=' + h + ' path=' + (location.pathname || '/') + ' msg=' + String(msg).slice(0, 80));
    });
  })();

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

  var lastDiag = '';
  function reportDiag(msg) {
    if (lastDiag === msg) return;
    lastDiag = msg;
    try {
      window.ipc.postMessage('diag:' + msg);
    } catch (_) {}
  }

  function checkAuthAndAutoSso() {
    var host = (location.hostname || '').toLowerCase();
    var pathLower = (location.pathname || '').toLowerCase();
    var hasSafariUa = (navigator.userAgent || '').indexOf('Safari/') !== -1;

    if (host === 'login.microsoftonline.com' || host.endsWith('.microsoftonline.com') || host === 'login.live.com') {
      window.__oneAuthDone = false;
      reportAuth('microsoft');

      var pw = document.querySelector('input[type="password"]');
      var otp = document.querySelector('#idTxtBx_SAOTCC_OTC, input[name="otc"], #idRichContext_DisplaySign');
      var userInput = document.querySelector('input[name="loginfmt"]');
      var err = document.querySelector('#usernameError, #passwordError, .alert-error');
      var pwVis = isVisible(pw);
      var otpVis = isVisible(otp);
      var usrVis = isVisible(userInput);
      var errVis = isVisible(err);

      if (!pwVis && !otpVis && !usrVis && !errVis) {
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
          reportDiag('ms path=' + pathLower + ' kmsi=1 safariUA=' + (hasSafariUa ? 1 : 0));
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

        // Once initial sign-in is complete, auto-select a single signed-in account tile
        // (preferring single org tile, "Signed in" org tile, or last selected tile).
        if (!window.__oneTileClickHooked) {
          window.__oneTileClickHooked = true;
          document.addEventListener('click', function(ev) {
            var t = ev.target && ev.target.closest ? ev.target.closest('[data-test-id]') : null;
            var email = t ? (t.getAttribute('data-test-id') || '').trim().toLowerCase() : '';
            if (email && email.indexOf('@') !== -1 && email.indexOf('other') === -1) {
              try { localStorage.setItem('__one_last_ms_email', email); } catch (_) {}
            }
          }, true);
        }

        var tiles = document.querySelectorAll('#tilesHolder [data-test-id], [role="button"][data-test-id]');
        var byEmail = {};
        var emails = [];
        var orgEmails = [];
        var signedInOrgEmails = [];
        for (var i = 0; i < tiles.length; i++) {
          var el = tiles[i];
          var id = (el.getAttribute('data-test-id') || '').trim().toLowerCase();
          if (!id || id.indexOf('@') === -1 || id.indexOf('other') !== -1 || !isVisible(el)) {
            continue;
          }
          if (!byEmail[id]) {
            var card = el.closest('[role="button"], .tile, .table') || el;
            byEmail[id] = card;
            emails.push(id);
            if (id.indexOf('@bytestrone.com') !== -1) {
              orgEmails.push(id);
              var txt = ((card.innerText || '') + '').toLowerCase();
              if (txt.indexOf('signed in') !== -1 && txt.indexOf('signed out') === -1) {
                signedInOrgEmails.push(id);
              }
            }
          }
        }
        var lastEmail = '';
        try { lastEmail = (localStorage.getItem('__one_last_ms_email') || '').trim().toLowerCase(); } catch (_) {}
        reportDiag('ms path=' + pathLower + ' tiles=' + emails.length + ' orgTiles=' + orgEmails.length + ' signedOrg=' + signedInOrgEmails.length + ' auto=' + (window.__oneAutoSelectAccount ? 1 : 0) + ' safariUA=' + (hasSafariUa ? 1 : 0));
        var pickedEmail = emails.length === 1
          ? emails[0]
          : (orgEmails.length === 1
              ? orgEmails[0]
              : (signedInOrgEmails.length === 1
                  ? signedInOrgEmails[0]
                  : (lastEmail && orgEmails.indexOf(lastEmail) !== -1 ? lastEmail : null)));
        if (window.__oneAutoSelectAccount && pickedEmail && !recentlyTried('__one_auto_tile', 12000)) {
          markTried('__one_auto_tile');
          byEmail[pickedEmail].click();
        }
      } else {
        reportDiag('ms path=' + pathLower + ' pw=' + (pwVis ? 1 : 0) + ' otp=' + (otpVis ? 1 : 0) + ' usr=' + (usrVis ? 1 : 0) + ' err=' + (errVis ? 1 : 0) + ' safariUA=' + (hasSafariUa ? 1 : 0));
      }
      return;
    }

    if (host === 'bytestrone.com' || host.endsWith('.bytestrone.com')) {
      var trigger = findMicrosoftLoginTrigger();
      var onAuthPath = isAuthHostOrPath(host, pathLower);

      if (trigger) {
        window.__oneAuthDone = false;
        reportDiag('app host=' + host + ' path=' + pathLower + ' trigger=1');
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
        reportDiag('app host=' + host + ' path=' + pathLower + ' onAuthPath=1');
        scheduleCheck(300);
        return;
      }

      if (document.readyState === 'loading' || looksLikeTransientLoader()) {
        reportDiag('app host=' + host + ' path=' + pathLower + ' loading=1 ready=' + document.readyState);
        scheduleCheck(300);
        return;
      }

      window.__oneAuthDone = true;
      reportDiag('app host=' + host + ' path=' + pathLower + ' authDone=1');
      reportAuth('authenticated');
    }
  }

  window.addEventListener('error', function(e) {
    reportDiag('jserr host=' + (location.hostname || '') + ' path=' + (location.pathname || '') + ' msg=' + String((e && e.message) || 'err').slice(0, 80));
  });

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
    last_persist_at: Option<Instant>,
}

impl WebViewPool {
    pub fn new(auto_select_account: bool) -> Self {
        rotate_auth_log_if_large();
        log_auth_diag(&format!(
            "startup auto_select={auto_select_account} ua={}",
            platform_user_agent().unwrap_or_else(|| "default".to_owned())
        ));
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
            last_persist_at: None,
        }
    }

    pub fn set_auto_select_account(&mut self, enabled: bool) {
        self.auto_select_account = enabled;
        if !enabled {
            self.last_persist_at = None;
        }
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

    /// Drops child WebViews when the parent window closes while keeping the persistent WebContext.
    pub fn clear_views(&mut self) {
        self.views.clear();
        self.last_bounds.clear();
        self.last_visible.clear();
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
            if self.views.len() == 1 {
                self.heal_corrupted_js_cookies();
            }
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

    fn heal_corrupted_js_cookies(&mut self) {
        #[cfg(target_os = "macos")]
        persist_or_heal_macos_cookies_async(false, true);
    }

    /// Upgrades session-only Bytestrone, Keycloak, and Microsoft Entra SSO cookies
    /// to 7-day persistent cookies inside WKWebsiteDataStore asynchronously so winit's
    /// macOS event loop is never re-entered while sessions survive Cmd+Q and reboots.
    pub fn persist_session_cookies(&mut self, force: bool) {
        if !self.auto_select_account {
            return;
        }
        if !force
            && let Some(prev) = self.last_persist_at
            && prev.elapsed() < Duration::from_secs(5)
        {
            return;
        }
        self.last_persist_at = Some(Instant::now());

        #[cfg(target_os = "macos")]
        persist_or_heal_macos_cookies_async(true, force);

        #[cfg(not(target_os = "macos"))]
        {
            let _ = force;
        }
    }
}

impl Drop for WebViewPool {
    fn drop(&mut self) {
        self.persist_session_cookies(true);
    }
}

#[cfg(target_os = "macos")]
fn persist_or_heal_macos_cookies_async(upgrade_sessions: bool, log_summary: bool) {
    use std::collections::HashSet;
    use std::ptr::NonNull;

    use objc2::msg_send;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::{
        MainThreadMarker, NSArray, NSDate, NSDictionary, NSHTTPCookie, NSHTTPCookieExpires,
        NSHTTPCookieMaximumAge, NSHTTPCookiePropertyKey, NSHTTPCookieVersion, NSMutableDictionary,
        NSString, ns_string,
    };
    use objc2_web_kit::WKWebsiteDataStore;

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };

    // SAFETY: called on the main thread; completion block runs asynchronously on the main runloop
    // between winit events so CFRunLoopRunSpecific is never invoked re-entrantly.
    unsafe {
        let store = WKWebsiteDataStore::defaultDataStore(mtm);
        let cookie_store = store.httpCookieStore();
        let store_for_cb = cookie_store.clone();
        let discard_key: &NSHTTPCookiePropertyKey = &*(ns_string!("Discard") as *const NSString
            as *const NSHTTPCookiePropertyKey);

        let block = block2::RcBlock::new(move |cookies_ptr: NonNull<NSArray<NSHTTPCookie>>| {
            let cookies = cookies_ptr.as_ref();
            let expires = NSDate::dateWithTimeIntervalSinceNow(7.0 * 86_400.0);
            let version_0 = ns_string!("0");

            let mut persistent_keys: HashSet<(String, String, String)> = HashSet::new();
            for cookie in cookies.iter() {
                if cookie.expiresDate().is_some() {
                    let dom = cookie
                        .domain()
                        .to_string()
                        .trim_start_matches('.')
                        .to_ascii_lowercase();
                    let name = cookie.name().to_string();
                    let path = cookie.path().to_string();
                    persistent_keys.insert((dom, name, path));
                }
            }

            let mut upgraded = Vec::new();
            let mut healed = Vec::new();
            let mut summary = Vec::new();

            for cookie in cookies.iter() {
                let name = cookie.name().to_string();
                let domain = cookie.domain().to_string();
                let path = cookie.path().to_string();
                let http_only = cookie.isHTTPOnly();
                let is_session = cookie.expiresDate().is_none();

                if domain.contains("bytestrone.com") || domain.contains("microsoftonline.com") {
                    let state = if is_session { "S" } else { "P" };
                    summary.push(format!("{domain}:{name}({state})"));
                }

                if is_corrupted_js_cookie_parts(&domain, &name, http_only) {
                    store_for_cb.deleteCookie_completionHandler(&cookie, None);
                    healed.push(format!("{domain}:{name}"));
                    continue;
                }

                if upgrade_sessions
                    && is_persistable_session_cookie_parts(
                        &domain, &path, &name, http_only, is_session,
                    )
                {
                    let clean_dom = domain.trim_start_matches('.').to_ascii_lowercase();
                    if persistent_keys.contains(&(clean_dom, name.clone(), path.clone())) {
                        continue;
                    }
                    let Some(props): Option<Retained<NSDictionary<NSHTTPCookiePropertyKey, AnyObject>>> =
                        cookie.properties()
                    else {
                        continue;
                    };
                    let mut_props: Retained<NSMutableDictionary<NSHTTPCookiePropertyKey, AnyObject>> =
                        msg_send![&*props, mutableCopy];
                    mut_props.removeObjectForKey(discard_key);
                    mut_props.removeObjectForKey(NSHTTPCookieMaximumAge);
                    mut_props.insert(NSHTTPCookieExpires, &*expires);
                    mut_props.insert(NSHTTPCookieVersion, version_0);
                    if let Some(updated) = NSHTTPCookie::cookieWithProperties(&mut_props) {
                        store_for_cb.setCookie_completionHandler(&updated, None);
                        upgraded.push(format!("{domain}:{name}"));
                    }
                }
            }

            if !healed.is_empty() {
                log_auth_diag(&format!("heal_cookies deleted=[{}]", healed.join(",")));
            }
            if log_summary || !upgraded.is_empty() {
                log_auth_diag(&format!(
                    "persist_cookies total={} upgraded=[{}] summary=[{}]",
                    cookies.len(),
                    upgraded.join(","),
                    summary.join(",")
                ));
            }
        });

        cookie_store.getAllCookies(&block);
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

/// Detects JS-readable Bytestrone cookies that were accidentally converted to HttpOnly=true
/// by wry's `cookie_into_wkwebview` (which passes `"HttpOnly": "FALSE"` to `NSHTTPCookie`).
fn is_corrupted_js_cookie_parts(domain: &str, name: &str, http_only: bool) -> bool {
    if !http_only {
        return false;
    }
    let domain = domain.trim_start_matches('.').to_ascii_lowercase();
    if domain != "bytestrone.com" && !domain.ends_with(".bytestrone.com") {
        return false;
    }
    matches!(name, "ucs_access_token" | "ucs_refresh_token" | "XSRF-TOKEN")
}

/// Only upgrades `HttpOnly` session cookies so JavaScript-managed cookies are never turned
/// into `HttpOnly` and keep their exact browser attributes.
fn is_persistable_session_cookie_parts(
    domain: &str,
    path: &str,
    name: &str,
    http_only: bool,
    is_session: bool,
) -> bool {
    if !is_session || !http_only {
        return false;
    }
    let domain = domain.trim_start_matches('.').to_ascii_lowercase();
    if domain == "microsoftonline.com"
        || domain.ends_with(".microsoftonline.com")
        || domain == "live.com"
        || domain.ends_with(".live.com")
    {
        return matches!(
            name,
            "ESTSAUTH" | "ESTSAUTHLIGHT" | "stsservicecookie" | "x-ms-gateway-slice"
        );
    }
    if domain != "bytestrone.com" && !domain.ends_with(".bytestrone.com") {
        return false;
    }
    if path.starts_with("/appraisal") {
        return false;
    }
    !matches!(
        name,
        "AUTH_SESSION_ID"
            | "AUTH_SESSION_ID_LEGACY"
            | "KC_RESTART"
            | "KC_AUTH_SESSION_HASH"
            | "OAuth_Token_Request_State"
            | "usd_post_login_redirect"
            | "usd_oauth2_auth_request"
            | "ucs_access_token"
            | "ucs_refresh_token"
            | "XSRF-TOKEN"
    )
}

fn auth_log_path() -> PathBuf {
    if let Some(dirs) = project_dirs() {
        dirs.config_dir().join("auth.log")
    } else {
        PathBuf::from("onebytestrone-auth.log")
    }
}

fn rotate_auth_log_if_large() {
    let path = auth_log_path();
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() > 64 * 1024
    {
        let _ = fs::remove_file(&path);
    }
}

pub fn log_auth_diag(msg: &str) {
    let path = auth_log_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{secs}] {msg}");
    }
}

pub fn log_page_event(kind: &str, app_id: &str, raw_url: &str) {
    let safe_url = sanitize_url_for_log(raw_url);
    log_auth_diag(&format!("page_{kind} app={app_id} {safe_url}"));
}

fn sanitize_url_for_log(raw: &str) -> String {
    let Ok(parsed) = Url::parse(raw) else {
        return "url=<invalid>".to_owned();
    };
    let host = parsed.host_str().unwrap_or("");
    let path = parsed.path();
    let mut keys = Vec::new();
    let mut extras = Vec::new();
    for (k, v) in parsed.query_pairs() {
        keys.push(k.to_string());
        if matches!(
            k.as_ref(),
            "prompt" | "error" | "error_description" | "suberror" | "sso_reload"
        ) {
            let trimmed: String = v.chars().take(60).collect();
            extras.push(format!("{k}={trimmed}"));
        }
    }
    format!(
        "url={}://{}{} q=[{}] meta=[{}]",
        parsed.scheme(),
        host,
        path,
        keys.join(","),
        extras.join(" ")
    )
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
    use super::{
        is_corrupted_js_cookie_parts, is_persistable_session_cookie_parts, platform_user_agent,
        sanitize_url_for_log,
    };

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_user_agent_matches_safari_format() {
        let ua = platform_user_agent().expect("Safari UA should be built on macOS");
        assert!(ua.contains("Version/"));
        assert!(ua.ends_with("Safari/605.1.15"));
    }

    #[test]
    fn persists_only_bytestrone_app_session_cookies() {
        assert!(is_persistable_session_cookie_parts(
            "api.bytestrone.com",
            "/",
            "JSESSIONID",
            true,
            true
        ));
        assert!(is_persistable_session_cookie_parts(
            "auth.bytestrone.com",
            "/realms/timesheet-realm/",
            "KEYCLOAK_IDENTITY",
            true,
            true
        ));
        assert!(!is_persistable_session_cookie_parts(
            "one.bytestrone.com",
            "/",
            "ucs_access_token",
            false,
            true
        ));
        assert!(!is_corrupted_js_cookie_parts(
            "one.bytestrone.com",
            "ucs_access_token",
            false
        ));
        assert!(!is_persistable_session_cookie_parts(
            "one.bytestrone.com",
            "/",
            "ucs_access_token",
            true,
            true
        ));
        assert!(is_corrupted_js_cookie_parts(
            "one.bytestrone.com",
            "ucs_access_token",
            true
        ));
        assert!(!is_persistable_session_cookie_parts(
            "one.bytestrone.com",
            "/appraisal/api",
            "JSESSIONID",
            true,
            true
        ));
        assert!(!is_persistable_session_cookie_parts(
            "one.bytestrone.com",
            "/",
            "usd_post_login_redirect",
            false,
            true
        ));
        assert!(!is_persistable_session_cookie_parts(
            "auth.bytestrone.com",
            "/",
            "AUTH_SESSION_ID",
            true,
            true
        ));
        assert!(is_persistable_session_cookie_parts(
            ".login.microsoftonline.com",
            "/",
            "ESTSAUTH",
            true,
            true
        ));
        assert!(!is_persistable_session_cookie_parts(
            ".login.microsoftonline.com",
            "/",
            "SignInStateCookie",
            true,
            true
        ));
        assert!(!is_persistable_session_cookie_parts(
            "internal.bytestrone.com",
            "/",
            "refresh_token",
            true,
            false
        ));
    }

    #[test]
    fn sanitize_url_strips_sensitive_query_values() {
        let s = sanitize_url_for_log(
            "https://login.microsoftonline.com/tenant/oauth2/authorize?code=SECRET123&prompt=select_account&state=XYZ",
        );
        assert!(s.contains("https://login.microsoftonline.com/tenant/oauth2/authorize"));
        assert!(s.contains("prompt=select_account"));
        assert!(!s.contains("SECRET123"));
        assert!(!s.contains("XYZ"));
    }
}
