//! The seam between the app's core (`app.rs`, `web.rs`) and the window it
//! runs in. The core only ever reaches the window through these calls, so
//! the native AppKit window (`ui.rs`, the default) and the 3.0 Tauri +
//! SolidJS window can each provide them.
//!
//! A window is installed once at launch, before anything is shown; without
//! one, the native window is used.

use std::sync::OnceLock;

use uuid::Uuid;

use crate::web::LoadError;

/// What the core asks of the window. Every call comes on the main thread.
pub trait Shell: Sync {
    /// Redraw the parts named by the `app::SIDEBAR | TABS | TOOLBAR | CONTENT` bits.
    fn refresh(&self, what: u8);
    /// A tab is gone: drop whatever the window keeps for it.
    fn forget_tab(&self, tab: Uuid);
    /// Show why a tab's page could not be shown, over the page.
    fn show_load_error(&self, tab: Uuid, kind: LoadError, failing_url: Option<String>);
    fn clear_load_error(&self, tab: Uuid);
    fn load_error_of(&self, tab: Uuid) -> Option<LoadError>;
    /// The network came back: retry tabs that are showing "offline".
    fn network_restored(&self);
    /// A new tab was opened by the user: put the cursor in its address field.
    fn focus_new_tab_soon(&self);
    /// Ask which profile something should open in (`None`: cancelled).
    fn pick_profile(&self, question: &str, profiles: &[(Uuid, String)]) -> Option<Uuid>;
    fn window_visible(&self) -> bool;
    fn show_window(&self);
    fn show_downloads(&self);
    /// A code editor in the page left ⌘F / ⌘G unhandled: the window's find takes it.
    fn editor_left_find_key(&self, key: &str);
    /// A website a Zoho client may not show (typed, or a link the user
    /// followed). Nothing has loaded in the client.
    fn blocked(&self, tab: Option<Uuid>, url: &url::Url);
}

static SHELL: OnceLock<&'static dyn Shell> = OnceLock::new();

/// Install the window the core talks to. Only the first call counts.
pub fn install(shell: &'static dyn Shell) -> bool {
    SHELL.set(shell).is_ok()
}

fn current() -> &'static dyn Shell {
    SHELL.get().copied().unwrap_or(&Native)
}

pub fn refresh(what: u8) {
    current().refresh(what)
}
pub fn forget_tab(tab: Uuid) {
    current().forget_tab(tab)
}
pub fn show_load_error(tab: Uuid, kind: LoadError, failing_url: Option<String>) {
    current().show_load_error(tab, kind, failing_url)
}
pub fn clear_load_error(tab: Uuid) {
    current().clear_load_error(tab)
}
pub fn load_error_of(tab: Uuid) -> Option<LoadError> {
    current().load_error_of(tab)
}
pub fn network_restored() {
    current().network_restored()
}
pub fn focus_new_tab_soon() {
    current().focus_new_tab_soon()
}
pub fn pick_profile(question: &str, profiles: &[(Uuid, String)]) -> Option<Uuid> {
    current().pick_profile(question, profiles)
}
pub fn window_visible() -> bool {
    current().window_visible()
}
pub fn show_window() {
    current().show_window()
}
pub fn show_downloads() {
    current().show_downloads()
}
pub fn editor_left_find_key(key: &str) {
    current().editor_left_find_key(key)
}
pub fn blocked(tab: Option<Uuid>, url: &url::Url) {
    current().blocked(tab, url)
}

/// Today's native AppKit window (`ui.rs`).
pub struct Native;

impl Shell for Native {
    fn refresh(&self, what: u8) {
        crate::ui::refresh(what)
    }
    fn forget_tab(&self, tab: Uuid) {
        crate::ui::forget_tab(tab)
    }
    fn show_load_error(&self, tab: Uuid, kind: LoadError, failing_url: Option<String>) {
        crate::ui::show_load_error(tab, kind, failing_url)
    }
    fn clear_load_error(&self, tab: Uuid) {
        crate::ui::clear_load_error(tab)
    }
    fn load_error_of(&self, tab: Uuid) -> Option<LoadError> {
        crate::ui::load_error_of(tab)
    }
    fn network_restored(&self) {
        crate::ui::network_restored()
    }
    fn focus_new_tab_soon(&self) {
        crate::ui::focus_new_tab_soon()
    }
    fn pick_profile(&self, question: &str, profiles: &[(Uuid, String)]) -> Option<Uuid> {
        crate::ui::pick_profile(question, profiles)
    }
    fn window_visible(&self) -> bool {
        crate::ui::window_visible()
    }
    fn show_window(&self) {
        crate::ui::show_window()
    }
    fn show_downloads(&self) {
        crate::ui::show_downloads()
    }
    fn editor_left_find_key(&self, key: &str) {
        crate::ui::editor_left_find_key(key)
    }
    /// 2.x behaviour: the Mac's default browser.
    fn blocked(&self, _tab: Option<Uuid>, url: &url::Url) {
        crate::web::open_externally(url)
    }
}
