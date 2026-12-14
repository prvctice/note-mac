//! Automated QA runs in the background on macOS: it never takes the owner's
//! screen, keyboard or Dock (docs/rust/QA-BACKGROUND.md).
//!
//! The drivers (`scripts/test-desktop-*.mjs`) start `NOTE QA.app` dozens of
//! times per run. Each launch would otherwise become the frontmost app: tao
//! calls `activateIgnoringOtherApps(true)` when the app finishes launching and
//! registers it as a regular Dock app. A QA run instead
//! - is an *accessory* app (no Dock tile, no menu bar) that does not activate
//!   at launch while another app is active;
//! - creates its window hidden and unfocused, then orders it in *behind* every
//!   other window, never in front, and never makes it key;
//! - keeps WebKit rendering while that window is covered: the WKWebView's
//!   window-occlusion detection is turned off, because an occluded page is
//!   treated as hidden and gets no animation frames (the locked-Mac scene run
//!   of 2026-11-04 delivered none). The window stays on a screen, so the
//!   display link that drives `requestAnimationFrame` still exists; it is not
//!   hidden or minimised, both of which also stop frames.
//!
//! The explicit focus test (`NOTE_DESKTOP_QA_FOCUS`, tests/desktop/focus.js)
//! keeps the previous foreground behaviour, because it must take the real
//! keyboard focus: it needs the owner's OK before it runs. The real `NOTE.app`
//! is never affected.

/// How this launch presents itself to the window server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presence {
    /// The real app, or an explicit focus test: a normal foreground app.
    Foreground,
    /// Any other QA launch: accessory app, window kept behind all others.
    QaBackground {
        /// An automated run also ignores the pointer, so a stray click on the
        /// desktop never activates it mid-run. A QA bundle opened by hand
        /// (no autorun) stays clickable.
        ignore_cursor: bool,
    },
}

/// `qa_run`: NOTE_DESKTOP_QA_DIR is set. `qa_bundle`: the executable belongs
/// to `NOTE QA.app`. `focus_test`: NOTE_DESKTOP_QA_FOCUS is set (the opt-in
/// that inherently takes the keyboard). `autorun`: NOTE_DESKTOP_QA_AUTORUN.
pub fn presence(qa_run: bool, qa_bundle: bool, focus_test: bool, autorun: bool) -> Presence {
    if !(qa_run || qa_bundle) || focus_test {
        Presence::Foreground
    } else {
        Presence::QaBackground {
            ignore_cursor: qa_run && autorun,
        }
    }
}

/// Before the event loop starts: registered as an accessory app, and the
/// launch does not steal activation from the app the owner is using.
#[cfg(target_os = "macos")]
pub fn configure_builder<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    presence: Presence,
) -> tauri::Builder<R> {
    match presence {
        Presence::Foreground => builder,
        Presence::QaBackground { .. } => builder.activate_ignoring_other_apps(false),
    }
}
#[cfg(not(target_os = "macos"))]
pub fn configure_builder<R: tauri::Runtime>(
    builder: tauri::Builder<R>,
    _presence: Presence,
) -> tauri::Builder<R> {
    builder
}

/// Applied to the built app before `run`, so tao sets the policy inside
/// `applicationDidFinishLaunching`, before its launch activation: the app is
/// never a regular Dock app, not even for a frame. (LSUIElement in the QA
/// bundle's Info.plist covers the moment before that; tao would otherwise
/// reset an LSUIElement app to Regular.)
#[cfg(target_os = "macos")]
pub fn configure_app<R: tauri::Runtime>(app: &mut tauri::App<R>, presence: Presence) {
    if let Presence::QaBackground { .. } = presence {
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    }
}
#[cfg(not(target_os = "macos"))]
pub fn configure_app<R: tauri::Runtime>(_app: &mut tauri::App<R>, _presence: Presence) {}

/// The window config for a background run: created hidden (so it is never
/// ordered in front, even briefly) and unfocused. `keep_behind` shows it.
pub fn configure_window(window: &mut tauri::utils::config::WindowConfig, presence: Presence) {
    if let Presence::QaBackground { .. } = presence {
        window.visible = false;
        window.focus = false;
    }
}

/// Orders the hidden QA window in behind every other window without making
/// it key or activating the app, and keeps its WebView rendering while it is
/// covered.
pub fn keep_behind<R: tauri::Runtime>(window: &tauri::WebviewWindow<R>, presence: Presence) {
    let Presence::QaBackground { ignore_cursor } = presence else {
        return;
    };
    if ignore_cursor {
        let _ = window.set_ignore_cursor_events(true);
    }
    #[cfg(target_os = "macos")]
    let _ = window.with_webview(|webview| {
        use objc2::runtime::AnyObject;
        use objc2::{msg_send, sel};
        // SAFETY: tauri hands over the live WKWebView and its NSWindow on the
        // main thread; both outlive this closure. The private selector is
        // only sent when WebKit answers to it.
        unsafe {
            if let Some(view) = (webview.inner() as *const AnyObject).as_ref() {
                let selector = sel!(_setWindowOcclusionDetectionEnabled:);
                let supported: bool = msg_send![view, respondsToSelector: selector];
                if supported {
                    let _: () = msg_send![view, _setWindowOcclusionDetectionEnabled: false];
                }
            }
            if let Some(ns_window) = (webview.ns_window() as *const AnyObject).as_ref() {
                // orderBack: orders a hidden window in at the back of its
                // level, leaving the key and main windows (and the active
                // app) untouched.
                let _: () = msg_send![ns_window, orderBack: None::<&AnyObject>];
            }
        }
    });
    #[cfg(not(target_os = "macos"))]
    let _ = window.show();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_qa_launches_run_in_the_background() {
        // The real app (no QA dir, not the QA bundle) is a normal foreground app.
        assert_eq!(presence(false, false, false, false), Presence::Foreground);
        assert_eq!(presence(false, false, true, true), Presence::Foreground);
        // Any QA launch is background: a driver run, or the QA bundle itself.
        assert_eq!(
            presence(true, true, false, true),
            Presence::QaBackground { ignore_cursor: true }
        );
        assert_eq!(
            presence(true, false, false, true),
            Presence::QaBackground { ignore_cursor: true }
        );
        // Opened by hand: still background, but clickable.
        assert_eq!(
            presence(false, true, false, false),
            Presence::QaBackground { ignore_cursor: false }
        );
        assert_eq!(
            presence(true, true, false, false),
            Presence::QaBackground { ignore_cursor: false }
        );
        // The explicit focus test takes the keyboard by design.
        assert_eq!(presence(true, true, true, true), Presence::Foreground);
    }
    #[test]
    fn a_background_window_is_created_hidden_and_unfocused() {
        let mut window = tauri::utils::config::WindowConfig::default();
        configure_window(&mut window, Presence::Foreground);
        assert!(window.visible && window.focus, "the real app is untouched");
        configure_window(&mut window, Presence::QaBackground { ignore_cursor: true });
        assert!(!window.visible && !window.focus);
    }
    #[test]
    fn only_the_qa_bundle_is_an_agent_app() {
        // The packager adds LSUIElement to `NOTE QA.app` alone.
        let packager = include_str!("../../scripts/package-desktop.mjs");
        assert!(packager.contains("${qa?'<key>LSUIElement</key><true/>':''}"));
        assert_eq!(packager.matches("LSUIElement</key>").count(), 1);
    }
}
