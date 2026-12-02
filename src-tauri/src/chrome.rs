//! The 3.0 window's side of `zclients::shell`: the SolidJS chrome draws the
//! sidebar, tabs, toolbar, launcher, Email chooser and error screens from one
//! state snapshot; pages stay the core's native web views, placed in a
//! container view inside the rect the chrome reports.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use ts_rs::TS;
use uuid::Uuid;
use zclients::web::LoadError;
use zclients::{app, apps, mailpick, model, policy, ui, util, web};

pub static APP: OnceLock<AppHandle> = OnceLock::new();

#[derive(Default)]
struct Host {
    window: Option<Retained<NSWindow>>,
    /// Holds the active tab's web view, above the chrome's own web view.
    content: Option<Retained<NSView>>,
    /// Where the chrome wants pages: CSS px (= points) from the window's top-left.
    rect: (f64, f64, f64, f64),
    errors: HashMap<Uuid, (LoadError, Option<String>)>,
    shown_tab: Option<Uuid>,
    /// The "Blocked by Zoho Profile Policy" banner: which tab, which site,
    /// and a number so an old auto-hide timer cannot hide a newer banner.
    blocked: Option<(Option<Uuid>, url::Url, u64)>,
    blocked_seq: u64,
}

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host::default());
}

fn uid(u: Uuid) -> String {
    u.hyphenated().to_string().to_uppercase()
}

pub fn parse_id(s: &str) -> Result<Uuid, String> {
    Uuid::parse_str(s).map_err(|_| format!("not an id: {s}"))
}

/// Put the page container into the chrome window (once, at launch).
pub fn attach(window: Retained<NSWindow>) {
    let mtm = MainThreadMarker::new().expect("main thread");
    let content = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    content.setHidden(true);
    if let Some(cv) = window.contentView() {
        cv.addSubview(&content);
    }
    HOST.with_borrow_mut(|h| {
        h.window = Some(window);
        h.content = Some(content);
    });
}

fn layout() {
    HOST.with_borrow(|h| {
        let (Some(win), Some(content)) = (&h.window, &h.content) else { return };
        let Some(cv) = win.contentView() else { return };
        let (x, y, w, hh) = h.rect;
        let total = cv.frame().size.height;
        let oy = if cv.isFlipped() { y } else { total - y - hh };
        content.setFrame(NSRect::new(NSPoint::new(x, oy), NSSize::new(w.max(0.0), hh.max(0.0))));
    });
}

/// Show the active tab's page, or hide the container so the chrome's own
/// launcher, Email chooser or error screen shows through. Never holds the
/// host borrowed while calling into the core (which may call back).
fn place_content() {
    let Some(content) = HOST.with_borrow(|h| h.content.clone()) else { return };
    let active = app::store(|s| s.active_tab().map(|(c, t)| (c.id, t.clone())));
    let Some((client, tab)) = active.filter(|(_, t)| t.url.is_some()) else {
        web::set_active(None);
        content.setHidden(true);
        HOST.with_borrow_mut(|h| h.shown_tab = None);
        return;
    };
    web::set_active(Some(tab.id));
    let view = web::view_for(client, &tab);
    let already = unsafe { view.superview() }.is_some_and(|s| Retained::as_ptr(&s) == Retained::as_ptr(&content));
    if !already {
        for v in content.subviews().iter() {
            v.removeFromSuperview();
        }
        view.setFrame(content.bounds());
        view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        content.addSubview(&view);
    }
    let (errored, changed, window) = HOST.with_borrow_mut(|h| {
        let changed = h.shown_tab != Some(tab.id);
        h.shown_tab = Some(tab.id);
        (h.errors.contains_key(&tab.id), changed, h.window.clone())
    });
    content.setHidden(errored);
    // A tab the user switched to gets the keyboard, as in the native window.
    if changed
        && !errored
        && let Some(w) = window
    {
        w.makeFirstResponder(Some(&view));
    }
}

/// Give the keyboard to the chrome (its address field, find field), not the page.
pub fn focus_chrome() {
    let Some(a) = APP.get() else { return };
    let Some(w) = a.get_webview_window("chrome") else { return };
    let _ = w.with_webview(move |wv| {
        // Runs on the main thread, where the host state lives.
        if let Some(win) = HOST.with_borrow(|h| h.window.clone()) {
            let view = wv.inner() as *const NSView;
            // SAFETY: Tauri's inner() is its live WKWebView (an NSView), on the main thread.
            win.makeFirstResponder(Some(unsafe { &*view }));
        }
    });
}

// ---------------------------------------------------------------------------
// The state the chrome draws.
// ---------------------------------------------------------------------------

#[derive(TS, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProfileView {
    id: String,
    name: String,
    color_hex: String,
    initials: String,
    #[ts(type = "\"zoho\" | \"search\" | \"mail\"")]
    kind: &'static str,
    subtitle: String,
    symbol: Option<String>,
    /// The client's symbol (SF Symbol) drawn in `glyph_color`, as a PNG data URL.
    symbol_image: Option<String>,
    /// White or near-black, whichever reads at 4.5:1 on `color_hex` (2.0 D4).
    glyph_color: &'static str,
}

thread_local! {
    static SYMBOLS: RefCell<HashMap<(String, &'static str), Option<String>>> = RefCell::new(HashMap::new());
}

/// An SF Symbol in one colour, as a PNG data URL the chrome can show (a web
/// page cannot draw SF Symbols itself). Made once per symbol and colour.
fn symbol_image(name: &str, glyph: &'static str) -> Option<String> {
    if let Some(hit) = SYMBOLS.with_borrow(|m| m.get(&(name.to_string(), glyph)).cloned()) {
        return hit;
    }
    let made = render_symbol(name, glyph);
    SYMBOLS.with_borrow_mut(|m| m.insert((name.to_string(), glyph), made.clone()));
    made
}

fn render_symbol(name: &str, glyph: &str) -> Option<String> {
    use objc2::AllocAnyThread;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSImageSymbolConfiguration};
    use objc2_foundation::{NSArray, NSDictionary};
    let img = NSImage::imageWithSystemSymbolName_accessibilityDescription(&util::ns(name), None)?;
    let weight = unsafe { objc2_app_kit::NSFontWeightSemibold };
    let size = NSImageSymbolConfiguration::configurationWithPointSize_weight(48.0, weight);
    let colour = NSImageSymbolConfiguration::configurationWithPaletteColors(&NSArray::from_retained_slice(&[util::color(glyph)]));
    let img = img.imageWithSymbolConfiguration(&size.configurationByApplyingConfiguration(&colour))?;
    let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), img.size());
    let cg = unsafe { img.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
    let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg);
    let png = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
    let b64 = png.base64EncodedStringWithOptions(objc2_foundation::NSDataBase64EncodingOptions(0));
    Some(format!("data:image/png;base64,{b64}"))
}

#[derive(TS, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TabView {
    id: String,
    title: String,
    url: Option<String>,
    can_close: bool,
    in_call: bool,
}

#[derive(TS, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PageView {
    url: String,
    title: String,
    can_back: bool,
    can_forward: bool,
    loading: bool,
    progress: f64,
}

#[derive(TS, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ErrorButton {
    action: &'static str,
    title: &'static str,
}

#[derive(TS, Serialize, Clone)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum ContentView {
    Page,
    #[serde(rename_all = "camelCase")]
    Launcher {
        profile_name: String,
        data_centre: String,
    },
    Mail,
    #[serde(rename_all = "camelCase")]
    Error {
        tab_id: String,
        title: String,
        message: String,
        url: Option<String>,
        primary: ErrorButton,
        secondary: Option<ErrorButton>,
    },
    Empty,
}

#[derive(TS, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BlockedView {
    url: String,
    host: String,
    /// The general profiles whose own rules allow this site: "mail", "search".
    #[ts(type = "Array<\"mail\" | \"search\">")]
    offers: Vec<&'static str>,
}

fn offers(u: &url::Url) -> Vec<&'static str> {
    let mut v = vec![];
    if policy::is_allowed_web(u, model::Workspace::Mail) {
        v.push("mail");
    }
    if policy::search_route(u) == policy::SearchRoute::Here {
        v.push("search");
    }
    v
}

#[derive(TS, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChromeState {
    profiles: Vec<ProfileView>,
    active_profile_id: Option<String>,
    tabs: Vec<TabView>,
    active_tab_id: Option<String>,
    address: String,
    page: Option<PageView>,
    content: ContentView,
    meet_locked: bool,
    read_only: bool,
    blocked: Option<BlockedView>,
}

/// The chrome replaces "Open in Browser" with the plan's D3 answer: a
/// non-Zoho page opens in the Email profile, never the default browser.
fn button(a: ui::ErrorAction) -> ErrorButton {
    match a {
        ui::ErrorAction::TryAgain => ErrorButton { action: "tryAgain", title: "Try Again" },
        ui::ErrorAction::OpenInBrowser => ErrorButton { action: "openInEmail", title: "Open in Email" },
        ui::ErrorAction::Redownload => ErrorButton { action: "tryAgain", title: "Re-download" },
        ui::ErrorAction::CloseTab => ErrorButton { action: "closeTab", title: "Close Tab" },
        ui::ErrorAction::Dismiss => ErrorButton { action: "dismiss", title: a.title() },
    }
}

pub fn snapshot() -> ChromeState {
    let (errors, blocked) = HOST.with_borrow(|h| (h.errors.clone(), h.blocked.clone()));
    let calls: Vec<Uuid> = web::tabs_in_calls().into_iter().map(|(_, t, _, _)| t).collect();
    let mut st = app::store(|s| {
        let profiles = s
            .ordered()
            .iter()
            .map(|c| ProfileView {
                id: uid(c.id),
                name: c.name.clone(),
                color_hex: c.color_hex.clone(),
                initials: c.initials(),
                kind: if c.is_search() {
                    "search"
                } else if c.is_mail() {
                    "mail"
                } else {
                    "zoho"
                },
                subtitle: if c.is_search() {
                    "Independent search".into()
                } else if c.is_mail() {
                    "Your work email".into()
                } else {
                    format!("{} tab{}", c.tabs.len(), if c.tabs.len() == 1 { "" } else { "s" })
                },
                symbol: c.symbol_name.clone(),
                // Search and Email have no chosen symbol: the native sidebar's.
                symbol_image: c
                    .symbol_name
                    .as_deref()
                    .or(if c.is_search() {
                        Some("magnifyingglass")
                    } else if c.is_mail() {
                        Some("envelope.fill")
                    } else {
                        None
                    })
                    .and_then(|n| symbol_image(n, zclients::theme::glyph_on(&c.color_hex))),
                glyph_color: zclients::theme::glyph_on(&c.color_hex),
            })
            .collect();
        let active = s.active_client();
        let tabs = active
            .map(|c| {
                c.tabs
                    .iter()
                    .map(|t| TabView { id: uid(t.id), title: t.display_title(), url: t.url.clone(), can_close: s.can_close_tab(c.id, t.id), in_call: calls.contains(&t.id) })
                    .collect()
            })
            .unwrap_or_default();
        let active_tab = s.active_tab().map(|(c, t)| (c.id, c.name.clone(), t.clone(), c.data_centre.clone()));
        let content = match &active_tab {
            None => ContentView::Empty,
            Some((c, _, t, _)) if t.url.is_none() && *c == model::MAIL_ID => ContentView::Mail,
            Some((_, name, t, dc)) if t.url.is_none() => ContentView::Launcher { profile_name: name.clone(), data_centre: dc.clone().unwrap_or_else(|| "zoho.com".into()) },
            Some((_, _, t, _)) => match errors.get(&t.id) {
                Some((kind, url)) => {
                    let (title, message) = ui::load_error_text(*kind, url.as_deref());
                    let (p, sec) = ui::error_actions(*kind, url.as_deref());
                    ContentView::Error { tab_id: uid(t.id), title, message, url: url.clone(), primary: button(p), secondary: sec.map(button) }
                }
                None => ContentView::Page,
            },
        };
        ChromeState {
            profiles,
            active_profile_id: s.active_client_id.map(uid),
            tabs,
            active_tab_id: active_tab.as_ref().map(|(_, _, t, _)| uid(t.id)),
            address: active_tab.as_ref().and_then(|(_, _, t, _)| t.url.clone()).unwrap_or_default(),
            page: None,
            content,
            meet_locked: false,
            read_only: app::is_read_only(),
            blocked: None,
        }
    });
    // The banner belongs to the tab it happened in.
    if let Some((tab, u, _)) = blocked
        && (tab.is_none() || tab.map(uid) == st.active_tab_id)
    {
        st.blocked = Some(BlockedView { url: u.to_string(), host: u.host_str().unwrap_or_default().to_string(), offers: offers(&u) });
    }
    if let Some(id) = st.active_tab_id.as_deref().and_then(|i| Uuid::parse_str(i).ok())
        && let Some(p) = web::page_state(id)
    {
        if !p.url.is_empty() && !p.url.starts_with("file:") {
            st.address = p.url.clone();
        }
        st.page = Some(PageView { url: p.url, title: p.title, can_back: p.can_back, can_forward: p.can_forward, loading: p.loading, progress: p.progress });
    }
    st.meet_locked = app::meet_locked();
    st
}

fn emit_state() {
    if let Some(a) = APP.get() {
        let _ = a.emit("state://changed", snapshot());
    }
}

// ---------------------------------------------------------------------------
// The shell.
// ---------------------------------------------------------------------------

pub struct TauriShell;

impl zclients::shell::Shell for TauriShell {
    fn refresh(&self, what: u8) {
        if what & (app::CONTENT | app::TABS) != 0 {
            place_content();
        }
        emit_state();
    }
    fn forget_tab(&self, tab: Uuid) {
        HOST.with_borrow_mut(|h| {
            h.errors.remove(&tab);
            if h.shown_tab == Some(tab) {
                h.shown_tab = None;
            }
        });
    }
    fn show_load_error(&self, tab: Uuid, kind: LoadError, failing_url: Option<String>) {
        HOST.with_borrow_mut(|h| h.errors.insert(tab, (kind, failing_url)));
        self.refresh(app::CONTENT | app::TOOLBAR);
    }
    fn clear_load_error(&self, tab: Uuid) {
        if HOST.with_borrow_mut(|h| h.errors.remove(&tab)).is_some() {
            self.refresh(app::CONTENT | app::TOOLBAR);
        }
    }
    fn load_error_of(&self, tab: Uuid) -> Option<LoadError> {
        HOST.with_borrow(|h| h.errors.get(&tab).map(|(k, _)| *k))
    }
    fn network_restored(&self) {
        // As the native window: retry tabs on the offline screen, reload
        // pages that loaded during the outage.
        let offline: Vec<(Uuid, Option<String>)> = HOST.with_borrow_mut(|h| h.errors.extract_if(|_, (k, _)| *k == LoadError::Offline).map(|(t, (_, u))| (t, u)).collect());
        let stale: Vec<Uuid> = web::take_loaded_offline().into_iter().filter(|t| !offline.iter().any(|(o, _)| o == t)).collect();
        for (tab, url) in offline {
            web::reload_tab_at(tab, url.as_deref().and_then(policy::parse).as_ref());
        }
        for tab in stale {
            web::reload_tab_at(tab, None);
        }
        self.refresh(app::CONTENT | app::TOOLBAR);
    }
    fn focus_new_tab_soon(&self) {
        util::later(|| {
            focus_chrome();
            if let Some(a) = APP.get() {
                let _ = a.emit("focus://address", ());
            }
        });
    }
    fn pick_profile(&self, question: &str, profiles: &[(Uuid, String)]) -> Option<Uuid> {
        ui::pick_profile(question, profiles)
    }
    fn window_visible(&self) -> bool {
        APP.get().and_then(|a| a.get_webview_window("chrome")).and_then(|w| w.is_visible().ok()).unwrap_or(false)
    }
    fn show_window(&self) {
        if let Some(w) = APP.get().and_then(|a| a.get_webview_window("chrome")) {
            let _ = w.show();
            let _ = w.set_focus();
        }
    }
    fn show_downloads(&self) {
        if let Some(a) = APP.get() {
            let _ = a.emit("downloads://show", ());
        }
    }
    fn editor_left_find_key(&self, key: &str) {
        if let Some(a) = APP.get() {
            let _ = a.emit("find://key", key.to_string());
        }
    }
    /// Plan decision D3: never the default browser. A banner over the page
    /// offers the general profiles whose rules allow the site; it hides
    /// itself after 8 s.
    fn blocked(&self, tab: Option<Uuid>, url: &url::Url) {
        util::log(format!("blocked by Zoho profile policy: {}", url.host_str().unwrap_or_default()));
        let seq = HOST.with_borrow_mut(|h| {
            h.blocked_seq += 1;
            h.blocked = Some((tab, url.clone(), h.blocked_seq));
            h.blocked_seq
        });
        util::later(emit_state);
        util::after(8.0, move || {
            let hide = HOST.with_borrow_mut(|h| h.blocked.as_ref().is_some_and(|b| b.2 == seq) && h.blocked.take().is_some());
            if hide {
                emit_state();
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Commands (the chrome's half of the IPC contract). The core lives on the
// main thread, so every command runs there.
// ---------------------------------------------------------------------------

fn on_main<R: Send + 'static>(app: &AppHandle, f: impl FnOnce() -> R + Send + 'static) -> Result<R, String> {
    if MainThreadMarker::new().is_some() {
        return Ok(f());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = tx.send(f());
    })
    .map_err(|e| e.to_string())?;
    rx.recv_timeout(Duration::from_secs(10)).map_err(|_| "the app is busy (a dialog is open)".to_string())
}

#[tauri::command]
pub fn state(app: AppHandle) -> Result<ChromeState, String> {
    on_main(&app, snapshot)
}

#[derive(TS, Serialize)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct AppView {
    #[ts(type = "number")]
    index: usize,
    name: &'static str,
    category: &'static str,
    color: &'static str,
    keywords: &'static str,
}

#[tauri::command]
pub fn zoho_apps() -> Vec<AppView> {
    apps::ZOHO_APPS.iter().enumerate().map(|(index, a)| AppView { index, name: a.name, category: a.category, color: a.color, keywords: a.keywords }).collect()
}

/// The Zoho apps matching what is typed, best first (names, slugs and the
/// plain words people search with: "invoice", "chat", "leads"…).
#[tauri::command]
pub fn search_apps(text: String) -> Vec<usize> {
    apps::search(&text)
}

#[tauri::command]
pub fn mail_providers() -> Vec<(&'static str, &'static str)> {
    mailpick::PROVIDERS.to_vec()
}

#[tauri::command]
pub fn select_profile(app: AppHandle, id: String) -> Result<(), String> {
    let id = parse_id(&id)?;
    on_main(&app, move || app::select_client(id))
}

#[tauri::command]
pub fn select_tab(app: AppHandle, profile_id: String, tab_id: String) -> Result<(), String> {
    let (p, t) = (parse_id(&profile_id)?, parse_id(&tab_id)?);
    on_main(&app, move || app::select_tab(p, t))
}

#[tauri::command]
pub fn close_tab(app: AppHandle, profile_id: String, tab_id: String) -> Result<(), String> {
    let (p, t) = (parse_id(&profile_id)?, parse_id(&tab_id)?);
    on_main(&app, move || app::request_close_tab(p, t))
}

#[tauri::command]
pub fn new_tab(app: AppHandle) -> Result<(), String> {
    on_main(&app, app::new_tab)
}

/// Typed text: the core normalises it, searches, and applies every policy rule.
#[tauri::command]
pub fn submit_address(app: AppHandle, text: String) -> Result<(), String> {
    if util::is_test_build() {
        util::log(format!("KEYS address submitted: {text}"));
    }
    on_main(&app, move || app::address_entered(&text))
}

#[tauri::command]
pub fn navigate(app: AppHandle, action: String) -> Result<(), String> {
    if util::is_test_build() && std::env::var("ZCLIENTS_SELFTEST").as_deref() == Ok("keys") {
        util::log(format!("KEYS chrome {action}"));
    }
    let go = navigation(&action)?;
    on_main(&app, go)
}

/// What a toolbar/keyboard navigation action does; an unknown one is refused.
fn navigation(action: &str) -> Result<fn(), String> {
    Ok(match action {
        "back" => web::go_back,
        "forward" => web::go_forward,
        "reload" => || web::reload(false),
        "stop" => web::stop,
        "home" => app::go_home,
        "next-tab" => || app::cycle_tab(1),
        "prev-tab" => || app::cycle_tab(-1),
        _ => return Err(unknown_action(action)),
    })
}

/// What the error screen's buttons send (see `button`); "dismiss" only clears the error.
const ERROR_ACTIONS: &[&str] = &["tryAgain", "closeTab", "openInEmail", "dismiss"];
const DOWNLOAD_ACTIONS: &[&str] = &["cancel", "retry", "open", "reveal", "clear"];

/// The chrome may only ask for an action the command knows.
fn check_action(action: &str, known: &[&str]) -> Result<(), String> {
    if known.contains(&action) { Ok(()) } else { Err(unknown_action(action)) }
}

fn unknown_action(action: &str) -> String {
    format!("unknown action: {action}")
}

#[tauri::command]
pub fn open_app(app: AppHandle, index: usize) -> Result<(), String> {
    on_main(&app, move || app::open_app(index))
}

#[tauri::command]
pub fn open_meet(app: AppHandle) -> Result<(), String> {
    on_main(&app, || {
        if !app::meet_locked() {
            app::open_meet();
        }
    })
}

#[tauri::command]
pub fn open_mail_provider(app: AppHandle, url: String) -> Result<(), String> {
    on_main(&app, move || {
        if let Some(u) = mailpick::typed_address(&url) {
            mailpick::open(u);
        }
    })
}

#[tauri::command]
pub fn error_action(app: AppHandle, tab_id: String, action: String) -> Result<(), String> {
    let tab = parse_id(&tab_id)?;
    // Checked before the tab's error is taken: a bad request leaves it shown.
    check_action(&action, ERROR_ACTIONS)?;
    on_main(&app, move || {
        let error = HOST.with_borrow_mut(|h| h.errors.remove(&tab));
        let url = error.as_ref().and_then(|(_, u)| u.as_deref()).and_then(policy::parse);
        match action.as_str() {
            "tryAgain" => web::reload_tab_at(tab, url.as_ref()),
            "closeTab" => {
                if let Some(c) = app::store(|s| s.clients.iter().find(|c| c.tabs.iter().any(|t| t.id == tab)).map(|c| c.id)) {
                    app::request_close_tab(c, tab);
                }
            }
            "openInEmail" => {
                if let Some(u) = url.filter(policy::is_https) {
                    app::open_in_mail(u);
                }
            }
            "dismiss" => {}
            _ => {}
        }
        zclients::shell::refresh(app::ALL);
    })
}

/// "Open in Email" / "Open in Search" from the banner. The target profile's
/// own rules are checked again here; the chrome only names the target.
#[tauri::command]
pub fn blocked_open_in(app: AppHandle, target: String) -> Result<(), String> {
    on_main(&app, move || {
        let Some((_, u, _)) = HOST.with_borrow_mut(|h| h.blocked.take()) else { return Err("nothing is blocked".to_string()) };
        if !offers(&u).contains(&target.as_str()) {
            emit_state();
            return Err(format!("{target} may not open {}", u.host_str().unwrap_or_default()));
        }
        match target.as_str() {
            "mail" => app::open_in_mail(u),
            "search" => app::open_search_url(&u),
            _ => {}
        }
        emit_state();
        Ok(())
    })?
}

#[tauri::command]
pub fn dismiss_blocked(app: AppHandle) -> Result<(), String> {
    on_main(&app, || {
        HOST.with_borrow_mut(|h| h.blocked = None);
        emit_state();
    })
}

#[derive(Deserialize)]
pub struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

#[tauri::command]
pub fn set_content_rect(app: AppHandle, rect: Rect) -> Result<(), String> {
    on_main(&app, move || {
        HOST.with_borrow_mut(|h| h.rect = (rect.x, rect.y, rect.width, rect.height));
        layout();
    })
}

#[tauri::command]
pub fn chrome_ready(app: AppHandle) {
    util::log(format!("PERF chrome first frame at {:.0} ms", util::ms_since_start()));
    let _ = app.run_on_main_thread(|| {
        if !zclients::shell::window_visible() {
            zclients::shell::show_window();
        }
    });
}

/// Whether the chrome's find bar is open (it says so when it opens and closes).
pub static FIND_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
pub fn find_bar(open: bool) {
    if util::is_test_build() {
        util::log(format!("KEYS find bar open={open}"));
    }
    FIND_OPEN.store(open, std::sync::atomic::Ordering::SeqCst);
}

/// Esc while the find bar is open closes it, wherever the keyboard is (the
/// find field, or the page, which WebKit's find makes first responder to show
/// a match). Watched app-wide, before the key reaches any view: let through,
/// an Esc nobody handles reaches the window, which leaves full screen.
pub fn watch_escape() {
    use objc2_app_kit::{NSEvent, NSEventMask};
    let block = block2::RcBlock::new(|event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        let e = unsafe { event.as_ref() };
        let main_is_key = HOST.with_borrow(|h| h.window.as_ref().is_some_and(|w| w.isKeyWindow()));
        if e.keyCode() == 53 && util::is_test_build() {
            util::log(format!("KEYS esc seen: main window key={main_is_key} find open={}", FIND_OPEN.load(std::sync::atomic::Ordering::SeqCst)));
        }
        if e.keyCode() == 53 && main_is_key && FIND_OPEN.load(std::sync::atomic::Ordering::SeqCst) {
            FIND_OPEN.store(false, std::sync::atomic::Ordering::SeqCst);
            if let Some(a) = APP.get() {
                let _ = a.emit_to("chrome", "find://close", ());
            }
            return std::ptr::null_mut();
        }
        event.as_ptr()
    });
    let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block) };
    std::mem::forget(monitor);
}

/// Give the keyboard back to the page in front (after Esc in the find or
/// address field), as the 2.x window does.
#[tauri::command]
pub fn focus_page(app: AppHandle) -> Result<(), String> {
    if util::is_test_build() && std::env::var("ZCLIENTS_SELFTEST").as_deref() == Ok("keys") {
        util::log("KEYS focus back to the page");
    }
    on_main(&app, || {
        let (Some(win), Some(view)) = (HOST.with_borrow(|h| h.window.clone()), web::active_view()) else { return };
        if HOST.with_borrow(|h| h.content.as_ref().is_some_and(|c| !c.isHidden())) {
            win.makeFirstResponder(Some(&view));
        }
    })
}

#[tauri::command]
pub fn open_settings(app: AppHandle) -> Result<(), String> {
    on_main(&app, zclients::privacy::show)
}

#[tauri::command]
pub fn hide_palette(app: AppHandle) -> Result<(), String> {
    let a = app.clone();
    on_main(&app, move || crate::hide_palette(&a))
}

// ---------------------------------------------------------------------------
// Find in page (⌘F / ⌘G / ⇧⌘G).
// ---------------------------------------------------------------------------

/// Search the page in front. WebKit answers found / not found (no count:
/// its public find API has none, see docs/PRIVATE-API.md).
#[tauri::command]
pub async fn find(app: AppHandle, text: String, backwards: bool) -> Result<bool, String> {
    let (tx, rx) = std::sync::mpsc::channel::<bool>();
    app.run_on_main_thread(move || {
        web::find(&text, backwards, move |found| {
            // WebKit makes the page first responder to show the match; the
            // find field must keep the keyboard (typing, Return, Esc).
            focus_chrome();
            let _ = tx.send(found);
        })
    })
    .map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(Duration::from_secs(5)).unwrap_or(false)).await.map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Downloads (⇧⌘J): the core's list, shown by the chrome.
// ---------------------------------------------------------------------------

#[derive(TS, Serialize)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DownloadView {
    #[ts(type = "number")]
    key: usize,
    name: String,
    status: String,
    state: &'static str,
    has_file: bool,
    can_retry: bool,
}

#[tauri::command]
pub fn downloads(app: AppHandle) -> Result<Vec<DownloadView>, String> {
    use zclients::downloads::{State, status_line, with_items};
    on_main(&app, || {
        let now = std::time::SystemTime::now();
        with_items(|items| {
            items
                .iter()
                .map(|i| DownloadView {
                    key: i.key(),
                    name: i.name.clone(),
                    status: status_line(i, now),
                    state: match i.state {
                        State::Downloading => "downloading",
                        State::Done => "done",
                        State::Failed => "failed",
                    },
                    has_file: i.path.as_ref().is_some_and(|p| p.exists()),
                    can_retry: i.state == State::Failed && i.source_url().is_some(),
                })
                .collect()
        })
    })
}

#[tauri::command]
pub fn download_action(app: AppHandle, key: usize, action: String) -> Result<(), String> {
    use zclients::downloads;
    check_action(&action, DOWNLOAD_ACTIONS)?;
    on_main(&app, move || match action.as_str() {
        "cancel" => {
            downloads::cancel(key);
        }
        "retry" => {
            if let Some((client, url)) = downloads::retry_url(key) {
                web::download_url(client, &url);
            }
        }
        "open" => {
            if !downloads::show_preview(key)
                && let Some(p) = downloads::path_of(key)
                && let Some(u) = util::ns_url(&url::Url::from_file_path(&p).map(|u| u.to_string()).unwrap_or_default())
            {
                objc2_app_kit::NSWorkspace::sharedWorkspace().openURL(&u);
            }
        }
        "reveal" => {
            if let Some(p) = downloads::path_of(key) {
                let u = objc2_foundation::NSURL::fileURLWithPath(&util::ns(&p.to_string_lossy()));
                objc2_app_kit::NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&objc2_foundation::NSArray::from_retained_slice(&[u]));
            }
        }
        "clear" => downloads::clear_finished(),
        _ => {}
    })
}

// ---------------------------------------------------------------------------
// Clients: the native New Client / Customise sheet (validation, saved login
// in the Keychain, VoiceOver) attached to this window; delete; reorder.
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn client_sheet(app: AppHandle, id: Option<String>) -> Result<(), String> {
    let id = id.as_deref().map(parse_id).transpose()?;
    on_main(&app, move || ui::show_client_sheet(id))
}

#[tauri::command]
pub fn delete_client(app: AppHandle, id: String) -> Result<(), String> {
    let id = parse_id(&id)?;
    on_main(&app, move || app::confirm_delete_client(id))
}

/// Drag and drop in the sidebar: `id` lands where `target` is.
#[tauri::command]
pub fn move_client(app: AppHandle, id: String, target: String) -> Result<(), String> {
    let (id, target) = (parse_id(&id)?, parse_id(&target)?);
    on_main(&app, move || {
        app::move_client_over(id, target);
    })
}

/// Drag and drop in the tab strip.
#[tauri::command]
pub fn move_tab(app: AppHandle, profile_id: String, tab_id: String, target: String) -> Result<(), String> {
    let (p, t, target) = (parse_id(&profile_id)?, parse_id(&tab_id)?, parse_id(&target)?);
    on_main(&app, move || {
        app::move_tab_over(p, t, target);
    })
}

/// A right-click menu, drawn by macOS (above the page view, like any menu).
/// Its items come back through the app's menu handler as "ctx:<verb>:<id>".
#[tauri::command]
pub fn context_menu(app: AppHandle, kind: String, id: String, profile_id: Option<String>) -> Result<(), String> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
    let a = app.clone();
    on_main(&app, move || -> Result<(), String> {
        let item = |verb: &str, title: &str, enabled: bool| MenuItem::with_id(&a, format!("ctx:{verb}:{id}"), title, enabled, None::<&str>).map_err(|e| e.to_string());
        let sep = || PredefinedMenuItem::separator(&a).map_err(|e| e.to_string());
        let menu = Menu::new(&a).map_err(|e| e.to_string())?;
        match kind.as_str() {
            "client" => {
                let system = parse_id(&id).ok().is_some_and(|c| app::store(|s| s.client(c).is_some_and(|c| c.is_system())));
                menu.append(&item("select-client", "Open", true)?).map_err(|e| e.to_string())?;
                menu.append(&item("new-tab-in", "New Tab", true)?).map_err(|e| e.to_string())?;
                menu.append(&sep()?).map_err(|e| e.to_string())?;
                menu.append(&item("customise", "Customise Client…", !system)?).map_err(|e| e.to_string())?;
                menu.append(&item("move-up", "Move Up", !system)?).map_err(|e| e.to_string())?;
                menu.append(&item("move-down", "Move Down", !system)?).map_err(|e| e.to_string())?;
                menu.append(&sep()?).map_err(|e| e.to_string())?;
                menu.append(&item("delete", "Delete Client…", !system)?).map_err(|e| e.to_string())?;
            }
            "tab" => {
                let pid = profile_id.clone().unwrap_or_default();
                let close = MenuItem::with_id(&a, format!("ctx:close-tab:{pid}|{id}"), "Close Tab", true, None::<&str>).map_err(|e| e.to_string())?;
                menu.append(&item("duplicate-tab", "Duplicate Tab", true)?).map_err(|e| e.to_string())?;
                menu.append(&item("reload-tab", "Reload", true)?).map_err(|e| e.to_string())?;
                menu.append(&sep()?).map_err(|e| e.to_string())?;
                menu.append(&close).map_err(|e| e.to_string())?;
            }
            _ => return Err(format!("no menu for {kind}")),
        }
        let w = a.get_webview_window("chrome").ok_or("no window")?;
        w.popup_menu(&menu).map_err(|e| e.to_string())
    })?
}

/// What a right-click menu item does.
pub fn context_action(verb: &str, arg: &str) {
    let id = Uuid::parse_str(arg).ok();
    match (verb, id) {
        ("select-client", Some(c)) => app::select_client(c),
        ("new-tab-in", Some(c)) => {
            app::select_client(c);
            app::new_tab();
        }
        ("customise", Some(c)) => ui::show_client_sheet(Some(c)),
        ("move-up", Some(c)) => app::move_client(c, -1),
        ("move-down", Some(c)) => app::move_client(c, 1),
        ("delete", Some(c)) => app::confirm_delete_client(c),
        ("duplicate-tab", Some(t)) | ("reload-tab", Some(t)) => {
            if let Some(c) = app::store(|s| s.clients.iter().find(|c| c.tabs.iter().any(|x| x.id == t)).map(|c| c.id)) {
                app::select_tab(c, t);
                if verb == "duplicate-tab" {
                    app::duplicate_tab();
                } else {
                    web::reload(false);
                }
            }
        }
        ("close-tab", None) => {
            if let Some((p, t)) = arg.split_once('|')
                && let (Ok(p), Ok(t)) = (Uuid::parse_str(p), Uuid::parse_str(t))
            {
                app::request_close_tab(p, t);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Address suggestions: Zoho apps in the client's data centre, then Google.
// ---------------------------------------------------------------------------

#[derive(TS, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Suggestion {
    title: String,
    detail: String,
    /// What is submitted when it is picked (a URL, or the typed words for Google).
    input: String,
    color: Option<&'static str>,
}

#[tauri::command]
pub fn suggestions(app: AppHandle, text: String) -> Result<Vec<Suggestion>, String> {
    on_main(&app, move || {
        let t = text.trim();
        if t.is_empty() || t.contains("://") || t.contains('/') {
            return vec![];
        }
        let dc = app::store(|s| s.active_data_centre().map(str::to_string));
        let mut out: Vec<Suggestion> = apps::search(t)
            .into_iter()
            .take(5)
            .filter_map(|i| apps::ZOHO_APPS.get(i))
            .map(|a| {
                let url = a.url_in(dc.as_deref());
                Suggestion { title: format!("Zoho {}", a.name), detail: url.clone(), input: url, color: Some(a.color) }
            })
            .collect();
        out.push(Suggestion { title: format!("Search Google for “{t}”"), detail: "Google Search".into(), input: t.to_string(), color: None });
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_navigation_action_is_known() {
        for a in ["back", "forward", "reload", "stop", "home", "next-tab", "prev-tab"] {
            assert!(navigation(a).is_ok(), "{a}");
        }
    }

    #[test]
    fn unknown_or_malformed_actions_are_refused() {
        for a in ["", "Back", "back ", "eval", "reload\0", "tryAgain"] {
            assert_eq!(navigation(a).err(), Some(format!("unknown action: {a}")), "{a:?}");
        }
        for a in ["", "TryAgain", "close", "openInEmail;", "cancel"] {
            assert!(check_action(a, ERROR_ACTIONS).is_err(), "{a:?} is not an error-page action");
        }
        for a in ["", "Cancel", "delete", "open ", "tryAgain"] {
            assert!(check_action(a, DOWNLOAD_ACTIONS).is_err(), "{a:?} is not a download action");
        }
    }

    #[test]
    fn known_actions_pass() {
        for a in ERROR_ACTIONS.iter().chain(DOWNLOAD_ACTIONS) {
            let list = if ERROR_ACTIONS.contains(a) { ERROR_ACTIONS } else { DOWNLOAD_ACTIONS };
            assert_eq!(check_action(a, list), Ok(()), "{a}");
        }
    }

    #[test]
    fn every_error_button_is_an_accepted_action() {
        use zclients::ui::ErrorAction as A;
        for a in [A::TryAgain, A::OpenInBrowser, A::Redownload, A::CloseTab, A::Dismiss] {
            let b = button(a);
            assert_eq!(check_action(b.action, ERROR_ACTIONS), Ok(()), "{}", b.action);
        }
    }

    #[test]
    fn ids_must_be_real_uuids() {
        let id = Uuid::new_v4();
        assert_eq!(parse_id(&id.to_string()), Ok(id));
        assert_eq!(parse_id(&id.to_string().to_uppercase()), Ok(id), "clients.json ids are upper case");
        for bad in ["", "1", "not-an-id", "../clients.json", "' OR 1=1 --"] {
            assert!(parse_id(bad).is_err(), "{bad:?}");
        }
    }
}
