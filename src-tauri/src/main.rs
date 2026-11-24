//! ZClients 3.0 (Phase 2, Test app only): the core (`zclients`) in a Tauri v2
//! window whose chrome is SolidJS + Tailwind (`ui/`). Pages stay the core's
//! native web views, so profile isolation and every policy rule are the
//! ones 2.7.0 ships. See the plan doc, section 3.

mod chrome;
mod selftest;

use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::Retained;
use objc2_app_kit::{NSWindow, NSWindowOrderingMode};
use tauri::menu::{Menu, MenuItemBuilder, PredefinedMenuItem, SubmenuBuilder};
use tauri::{AppHandle, LogicalPosition, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use zclients::{app, settings, theme, util, web};

static QUITTING: AtomicBool = AtomicBool::new(false);

fn ns_window(w: &tauri::WebviewWindow) -> Option<Retained<NSWindow>> {
    let ptr = w.ns_window().ok()? as *mut NSWindow;
    // SAFETY: Tauri hands out its live NSWindow on the main thread.
    unsafe { Retained::retain(ptr) }
}

// ---- the ⌘K palette: its own window above the page, made on first use ----

fn toggle_palette(app: &AppHandle) {
    if app.get_webview_window("palette").is_some_and(|p| p.is_visible().unwrap_or(false)) {
        hide_palette(app);
        return;
    }
    let palette = match app.get_webview_window("palette") {
        Some(p) => p,
        None => match WebviewWindowBuilder::new(app, "palette", WebviewUrl::App("index.html".into()))
            .initialization_script("window.__ZC_PALETTE__ = true;")
            .transparent(true)
            .decorations(false)
            .shadow(false)
            .resizable(false)
            .visible(false)
            .skip_taskbar(true)
            .inner_size(600.0, 440.0)
            .build()
        {
            Ok(p) => p,
            Err(e) => return util::log(format!("palette window: {e}")),
        },
    };
    let Some(main) = app.get_webview_window("chrome") else { return };
    let scale = main.scale_factor().unwrap_or(2.0);
    if let (Ok(pos), Ok(size)) = (main.outer_position(), main.outer_size()) {
        let (x, y, w) = (pos.x as f64 / scale, pos.y as f64 / scale, size.width as f64 / scale);
        let _ = palette.set_position(LogicalPosition::new(x + (w - 600.0) / 2.0, y + 60.0));
    }
    let _ = palette.show();
    // Attached only while shown: a child window is always ordered in with its parent.
    if let (Some(m), Some(p)) = (ns_window(&main), ns_window(&palette)) {
        unsafe { m.addChildWindow_ordered(&p, NSWindowOrderingMode::Above) };
    }
    let _ = palette.set_focus();
    let _ = tauri::Emitter::emit_to(app, "palette", "palette://open", ());
    util::log("KEYS palette shown");
}

pub fn hide_palette(app: &AppHandle) {
    let (Some(main), Some(palette)) = (app.get_webview_window("chrome"), app.get_webview_window("palette")) else { return };
    if let (Some(m), Some(p)) = (ns_window(&main), ns_window(&palette)) {
        m.removeChildWindow(&p);
    }
    let _ = palette.hide();
    let _ = main.set_focus();
    util::log("KEYS palette hidden");
    // An idle palette costs a web process (~25 MB, Phase 0): close it after a minute.
    let a = app.clone();
    util::after(60.0, move || {
        if let Some(p) = a.get_webview_window("palette")
            && !p.is_visible().unwrap_or(true)
        {
            let _ = p.close();
        }
    });
}

// ---- quitting: the same questions as 2.7.0 (downloads, calls) ----

fn quit(app: &AppHandle) {
    match app::should_quit() {
        app::QuitReply::Now => finish_quit(app),
        app::QuitReply::Cancel => {}
        app::QuitReply::Later => {
            let a = app.clone();
            util::after(0.8, move || finish_quit(&a));
        }
    }
}

pub fn finish_quit(app: &AppHandle) {
    app::app_will_quit();
    QUITTING.store(true, Ordering::SeqCst);
    app.exit(0);
}

fn menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let item = |id: &str, title: &str, key: Option<&str>| {
        let b = MenuItemBuilder::with_id(id, title);
        match key {
            Some(k) => b.accelerator(k).build(app),
            None => b.build(app),
        }
    };
    // The same items and keys as the 2.x native menu (ui.rs build_menu),
    // except ⌘K: the brief's client switcher. Google Search stays on ⌥⌘K.
    let zc = SubmenuBuilder::new(app, "ZClients")
        .item(&PredefinedMenuItem::about(app, Some("About ZClients"), None)?)
        .separator()
        .item(&item("settings", "Settings…", Some("CmdOrCtrl+,"))?)
        .separator()
        .item(&PredefinedMenuItem::hide(app, None)?)
        .item(&PredefinedMenuItem::hide_others(app, None)?)
        .item(&PredefinedMenuItem::show_all(app, None)?)
        .separator()
        .item(&item("quit", "Quit ZClients", Some("CmdOrCtrl+Q"))?)
        .build()?;
    let file = SubmenuBuilder::new(app, "File")
        .item(&item("new-tab", "New Tab", Some("CmdOrCtrl+T"))?)
        .item(&item("new-client", "New Client…", Some("CmdOrCtrl+Shift+N"))?)
        .item(&item("duplicate-tab", "Duplicate Tab", Some("CmdOrCtrl+D"))?)
        .item(&item("reopen-tab", "Reopen Closed Tab", Some("CmdOrCtrl+Shift+T"))?)
        .separator()
        .item(&item("customise", "Customise Client…", Some("CmdOrCtrl+Shift+,"))?)
        .item(&item("download-page", "Download Current Page", Some("CmdOrCtrl+Shift+S"))?)
        .item(&item("print", "Print…", Some("CmdOrCtrl+P"))?)
        .separator()
        .item(&item("close-tab", "Close Tab", Some("CmdOrCtrl+W"))?)
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .item(&PredefinedMenuItem::undo(app, None)?)
        .item(&PredefinedMenuItem::redo(app, None)?)
        .separator()
        .item(&PredefinedMenuItem::cut(app, None)?)
        .item(&PredefinedMenuItem::copy(app, None)?)
        .item(&PredefinedMenuItem::paste(app, None)?)
        .item(&PredefinedMenuItem::select_all(app, None)?)
        .separator()
        .item(&item("find", "Find…", Some("CmdOrCtrl+F"))?)
        .item(&item("find-next", "Find Next", Some("CmdOrCtrl+G"))?)
        .item(&item("find-prev", "Find Previous", Some("CmdOrCtrl+Shift+G"))?)
        .build()?;
    let view = SubmenuBuilder::new(app, "View")
        .item(&item("toggle-sidebar", "Toggle Sidebar", Some("Ctrl+S"))?)
        .separator()
        .item(&item("zoom-in", "Zoom In", Some("CmdOrCtrl+="))?)
        .item(&item("zoom-out", "Zoom Out", Some("CmdOrCtrl+-"))?)
        .item(&item("zoom-reset", "Actual Size", Some("CmdOrCtrl+0"))?)
        .separator()
        .item(&item("downloads", "Downloads", Some("CmdOrCtrl+Shift+J"))?)
        .item(&PredefinedMenuItem::fullscreen(app, None)?)
        .build()?;
    let mut go = SubmenuBuilder::new(app, "Go")
        .item(&item("back", "Back", Some("CmdOrCtrl+["))?)
        .item(&item("forward", "Forward", Some("CmdOrCtrl+]"))?)
        .item(&item("reload", "Reload", Some("CmdOrCtrl+R"))?)
        .item(&item("force-reload", "Force Reload", Some("CmdOrCtrl+Shift+R"))?)
        .separator()
        .item(&item("home", "App Launcher (Home)", Some("CmdOrCtrl+Shift+H"))?)
        .item(&item("open-location", "Open Location", Some("CmdOrCtrl+L"))?)
        .item(&item("search", "Google Search", Some("CmdOrCtrl+Alt+K"))?)
        .item(&item("meet", "New Google Meet Meeting", Some("CmdOrCtrl+Shift+M"))?)
        .item(&item("email", "Email", Some("CmdOrCtrl+Shift+E"))?)
        .separator()
        .item(&item("palette", "Switch to Client…", Some("CmdOrCtrl+K"))?)
        .item(&item("palette-alias", "Switch to Client (classic key)", Some("CmdOrCtrl+Shift+O"))?)
        .item(&item("next-client", "Next Client", Some("CmdOrCtrl+Ctrl+Down"))?)
        .item(&item("prev-client", "Previous Client", Some("CmdOrCtrl+Ctrl+Up"))?)
        .separator()
        .item(&item("next-tab", "Next Tab", Some("Ctrl+Tab"))?)
        .item(&item("prev-tab", "Previous Tab", Some("Ctrl+Shift+Tab"))?)
        .item(&item("next-tab-2", "Next Tab", Some("CmdOrCtrl+Shift+]"))?)
        .item(&item("prev-tab-2", "Previous Tab", Some("CmdOrCtrl+Shift+["))?)
        .item(&item("next-tab-3", "Next Tab", Some("CmdOrCtrl+Alt+Right"))?)
        .item(&item("prev-tab-3", "Previous Tab", Some("CmdOrCtrl+Alt+Left"))?)
        .item(&item("last-tab", "Last Tab", Some("CmdOrCtrl+9"))?)
        .item(&item("search-tabs", "Search Tabs…", Some("CmdOrCtrl+Shift+A"))?)
        .item(&item("move-tab-left", "Move Tab Left", Some("CmdOrCtrl+Ctrl+Alt+Left"))?)
        .item(&item("move-tab-right", "Move Tab Right", Some("CmdOrCtrl+Ctrl+Alt+Right"))?)
        .separator();
    // ⌘1–8: the tabs of the client in front, like any browser (⌘9 = last
    // tab, above). Clients by number moved to ⌥⌘1–8.
    for n in 1..=8 {
        go = go.item(&item(&format!("tab-{n}"), &format!("Tab {n}"), Some(&format!("CmdOrCtrl+{n}")))?);
    }
    go = go.separator();
    for n in 1..=8 {
        go = go.item(&item(&format!("client-{n}"), &format!("Client {n}"), Some(&format!("CmdOrCtrl+Alt+{n}")))?);
    }
    let go = go.build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .item(&PredefinedMenuItem::minimize(app, None)?)
        .item(&PredefinedMenuItem::maximize(app, None)?)
        .separator()
        .item(&item("show-window", "ZClients", None)?)
        .build()?;
    let help = SubmenuBuilder::new(app, "Help").item(&item("diagnostics", "Export Diagnostics…", None)?).build()?;
    Menu::with_items(app, &[&zc, &file, &edit, &view, &go, &window, &help])
}

fn emit(app: &AppHandle, event: &str) {
    let _ = tauri::Emitter::emit_to(app, "chrome", event, ());
}

fn on_menu(app: &AppHandle, id: &str) {
    if util::is_test_build() && std::env::var("ZCLIENTS_SELFTEST").as_deref() == Ok("keys") {
        util::log(format!("KEYS menu {id}"));
    }
    if let Some(rest) = id.strip_prefix("ctx:")
        && let Some((verb, arg)) = rest.split_once(':')
    {
        return chrome::context_action(verb, arg);
    }
    if let Some(n) = id.strip_prefix("tab-").and_then(|n| n.parse::<usize>().ok()) {
        return app::select_tab_index(n.saturating_sub(1));
    }
    if let Some(n) = id.strip_prefix("client-").and_then(|n| n.parse::<usize>().ok()) {
        return app::select_client_number(n);
    }
    let active = || app::store(|s| s.active_tab().map(|(c, t)| (c.id, t.id)));
    match id {
        "settings" => zclients::privacy::show(),
        "quit" => quit(app),
        "new-tab" => app::new_tab(),
        "new-client" => zclients::ui::show_client_sheet(None),
        "duplicate-tab" => app::duplicate_tab(),
        "reopen-tab" => app::reopen_closed_tab(),
        "customise" => {
            if let Some(c) = app::store(|s| s.active_client().filter(|c| !c.is_system()).map(|c| c.id)) {
                zclients::ui::show_client_sheet(Some(c));
            }
        }
        "download-page" => web::download_current(),
        "print" => web::print(),
        "close-tab" => app::close_active_tab(),
        // The find field needs the keyboard: a page that has it would
        // otherwise get the typing and the Esc (which then reached the
        // window and left full screen).
        // Moved after the key event is done (as ⌘L does): moved during it,
        // the page that sent the key equivalent took the keyboard back.
        "find" | "find-next" | "find-prev" => {
            let (a, event) = (app.clone(), format!("find://{}", id.strip_prefix("find-").unwrap_or("open")));
            util::later(move || {
                chrome::focus_chrome();
                emit(&a, &event);
            });
        }
        "toggle-sidebar" => emit(app, "sidebar://toggle"),
        "zoom-in" => web::zoom(0.1),
        "zoom-out" => web::zoom(-0.1),
        "zoom-reset" => web::zoom(0.0),
        "downloads" => emit(app, "downloads://show"),
        "back" => web::go_back(),
        "forward" => web::go_forward(),
        "reload" => web::reload(false),
        "force-reload" => web::reload(true),
        "home" => app::go_home(),
        "open-location" => zclients::shell::focus_new_tab_soon(),
        "search" => app::open_search(""),
        "meet" => {
            if !app::meet_locked() {
                app::open_meet()
            }
        }
        "email" => app::open_mail(),
        "palette" | "palette-alias" | "search-tabs" => toggle_palette(app),
        "next-client" => app::cycle_client(1),
        "prev-client" => app::cycle_client(-1),
        "next-tab" | "next-tab-2" | "next-tab-3" => app::cycle_tab(1),
        "prev-tab" | "prev-tab-2" | "prev-tab-3" => app::cycle_tab(-1),
        "last-tab" => app::select_last_tab(),
        "move-tab-left" | "move-tab-right" => {
            if let Some((c, t)) = active() {
                app::move_tab(c, t, if id == "move-tab-left" { -1 } else { 1 });
            }
        }
        "diagnostics" => zclients::privacy::export_diagnostics(),
        "show-window" => zclients::shell::show_window(),
        _ => {}
    }
}

// ---- address suggestions: a small window under the address field, above
// the page, that never takes the keyboard from the field ----

static LAST_SUGGESTIONS: std::sync::Mutex<Option<serde_json::Value>> = std::sync::Mutex::new(None);

/// The suggestions window asks for the current list once its page has
/// loaded: the list sent while it was still loading would otherwise be lost.
#[tauri::command]
fn last_suggestions() -> Option<serde_json::Value> {
    LAST_SUGGESTIONS.lock().ok().and_then(|g| g.clone())
}

#[tauri::command]
fn show_suggestions(app: AppHandle, x: f64, y: f64, width: f64, payload: serde_json::Value) {
    if let Ok(mut g) = LAST_SUGGESTIONS.lock() {
        *g = Some(payload.clone());
    }
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        let window = match a.get_webview_window("suggest") {
            Some(w) => w,
            None => match WebviewWindowBuilder::new(&a, "suggest", WebviewUrl::App("index.html".into()))
                .initialization_script("window.__ZC_SUGGEST__ = true;")
                .transparent(true)
                .decorations(false)
                .shadow(false)
                .resizable(false)
                .visible(false)
                .focused(false)
                .skip_taskbar(true)
                .inner_size(width, 300.0)
                .build()
            {
                Ok(w) => w,
                Err(e) => return util::log(format!("suggestions window: {e}")),
            },
        };
        let Some(main) = a.get_webview_window("chrome") else { return };
        let scale = main.scale_factor().unwrap_or(2.0);
        if let Ok(pos) = main.inner_position() {
            let _ = window.set_position(LogicalPosition::new(pos.x as f64 / scale + x, pos.y as f64 / scale + y));
            let _ = window.set_size(tauri::LogicalSize::new(width, 300.0));
        }
        util::log(format!("KEYS suggestions shown: {}", payload["items"].as_array().map_or(0, Vec::len)));
        let _ = tauri::Emitter::emit_to(&a, "suggest", "suggest://items", payload);
        // Ordered in as a child, never made key: typing stays in the address field.
        if let (Some(m), Some(w)) = (ns_window(&main), ns_window(&window))
            && !w.isVisible()
        {
            unsafe { m.addChildWindow_ordered(&w, NSWindowOrderingMode::Above) };
            w.orderFront(None);
        }
    });
}

#[tauri::command]
fn hide_suggestions(app: AppHandle) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        let (Some(main), Some(w)) = (a.get_webview_window("chrome"), a.get_webview_window("suggest")) else { return };
        if let (Some(m), Some(s)) = (ns_window(&main), ns_window(&w)) {
            m.removeChildWindow(&s);
            s.orderOut(None);
        }
    });
}

#[tauri::command]
fn pick_suggestion(app: AppHandle, input: String) {
    hide_suggestions(app.clone());
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        app::address_entered(&input);
        if let Some(m) = a.get_webview_window("chrome") {
            let _ = m.set_focus();
        }
        emit(&a, "address://picked");
    });
}

/// `ZCLIENTS_SELFTEST=chrome` (Test builds only): drive the 3.0 window
/// through its main paths without a mouse or keyboard. Each step logs the
/// chrome's state; "SHOT <name>" marks a moment to screenshot.
fn selftest(app: AppHandle) {
    fn log_state(step: &str) {
        let s = serde_json::to_value(chrome::snapshot()).unwrap_or_default();
        util::log(format!(
            "SELFTEST {step}: content={} profile={} tabs={} address={} blocked={}",
            s["content"]["kind"],
            s["activeProfileId"],
            s["tabs"].as_array().map_or(0, Vec::len),
            s["address"],
            s["blocked"]
        ));
    }
    let zoho = app::store(|s| s.clients.iter().find(|c| !c.is_system() && c.tabs.iter().any(|t| t.url.as_deref().is_some_and(|u| u.contains("zoho")))).map(|c| c.id));
    util::after(3.0, move || {
        if let Some(c) = zoho {
            app::select_client(c);
        }
        log_state("select a Zoho client");
    });
    util::after(9.0, || {
        log_state("page loaded");
        util::log("SHOT page");
    });
    util::after(10.0, || {
        app::new_tab();
        log_state("new tab");
    });
    util::after(11.5, || util::log("SHOT launcher"));
    util::after(12.0, || {
        let crm = zclients::apps::ZOHO_APPS.iter().position(|a| a.slug == "crm").unwrap_or(0);
        app::open_app(crm);
        log_state("open CRM");
    });
    util::after(18.0, || {
        log_state("CRM loaded");
        util::log("SHOT app");
    });
    util::after(19.0, || {
        app::address_entered("https://example.com/");
        log_state("typed a non-Zoho address");
    });
    util::after(22.0, || {
        log_state("after the non-Zoho address");
        util::log("SHOT blocked");
    });
    let a = app.clone();
    util::after(23.0, move || {
        let r = chrome::blocked_open_in(a, "mail".into());
        log_state(&format!("Open in Email ({r:?})"));
    });
    util::after(27.0, || {
        log_state("the site in the Email profile");
        util::log("SHOT email");
    });
    let a = app.clone();
    util::after(28.0, move || {
        toggle_palette(&a);
        util::log("palette open");
    });
    util::after(30.0, || util::log("SHOT palette"));
    let a = app.clone();
    util::after(31.0, move || hide_palette(&a));
    // Find in page: the bar opens, WebKit searches the Email tab's page.
    let a = app.clone();
    util::after(32.0, move || {
        emit(&a, "find://open");
        web::find("domain", false, |found| util::log(format!("SELFTEST find \"domain\": found={found}")));
    });
    util::after(33.5, || util::log("SHOT find"));
    let a = app.clone();
    util::after(34.0, move || {
        emit(&a, "downloads://show");
        let n = zclients::downloads::with_items(|i| i.len());
        util::log(format!("SELFTEST downloads panel open ({n} items)"));
    });
    util::after(35.5, || util::log("SHOT downloads"));
    let a = app.clone();
    util::after(36.0, move || {
        emit(&a, "downloads://show");
        let r = chrome::suggestions(a.clone(), "books".into()).map(|v| serde_json::to_string(&v).unwrap_or_default());
        util::log(format!("SELFTEST suggestions for \"books\": {}", r.unwrap_or_default().chars().take(220).collect::<String>()));
        zclients::ui::show_client_sheet(None);
        util::log("SELFTEST New Client sheet shown");
    });
    util::after(38.0, || util::log("SHOT sheet"));
    util::after(39.0, || {
        zclients::ui::finish_sheet(false);
        zclients::privacy::show();
        util::log("SELFTEST sheet cancelled; Settings window shown");
    });
    // The one-click Meet button: a new meeting in the client in front, and
    // the button locks while that meeting is open (2.5.1).
    util::after(41.0, move || {
        if let Some(c) = zoho {
            app::select_client(c);
        }
        let before = app::meet_locked();
        app::open_meet();
        let url = app::store(|s| s.active_tab().and_then(|(_, t)| t.url.clone())).unwrap_or_default();
        util::log(format!("SELFTEST Meet: opened {url} (locked before: {before})"));
    });
    util::after(47.0, || {
        let url = app::store(|s| s.active_tab().and_then(|(_, t)| t.url.clone())).unwrap_or_default();
        util::log(format!("SELFTEST Meet after load: {url}; button locked: {}", app::meet_locked()));
        util::log("SHOT meet");
    });
    util::after(48.0, move || {
        util::log("SELFTEST done");
        finish_quit(&app);
    });
}

fn main() {
    util::mark_start();
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            chrome::state,
            chrome::zoho_apps,
            chrome::mail_providers,
            chrome::search_apps,
            last_suggestions,
            chrome::select_profile,
            chrome::select_tab,
            chrome::close_tab,
            chrome::new_tab,
            chrome::submit_address,
            chrome::navigate,
            chrome::open_app,
            chrome::open_meet,
            chrome::open_mail_provider,
            chrome::error_action,
            chrome::set_content_rect,
            chrome::chrome_ready,
            chrome::open_settings,
            chrome::focus_page,
            chrome::find_bar,
            chrome::hide_palette,
            chrome::blocked_open_in,
            chrome::dismiss_blocked,
            chrome::find,
            chrome::downloads,
            chrome::download_action,
            chrome::client_sheet,
            chrome::delete_client,
            chrome::move_client,
            chrome::move_tab,
            chrome::context_menu,
            chrome::suggestions,
            show_suggestions,
            hide_suggestions,
            pick_suggestion,
        ])
        .menu(menu)
        .on_menu_event(|app, e| on_menu(app, e.id().as_ref()))
        .setup(|app| {
            let _ = chrome::APP.set(app.handle().clone());
            zclients::shell::install(&chrome::TauriShell);
            theme::apply_appearance(settings::get(|s| s.appearance));
            app::load();
            let window = WebviewWindowBuilder::new(app, "chrome", WebviewUrl::App("index.html".into()))
                .title("ZClients")
                .inner_size(1320.0, 860.0)
                .min_inner_size(980.0, 620.0)
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true)
                // Shown once the chrome has drawn (chrome_ready): no blank
                // window during a cold launch. A slow start shows it anyway.
                .visible(false)
                .build()?;
            if let Some(w) = ns_window(&window) {
                zclients::ui::set_sheet_parent(w.clone());
                chrome::attach(w);
            }
            chrome::watch_escape();
            util::after(2.0, zclients::shell::show_window);
            util::log(format!("PERF window built at {:.0} ms", util::ms_since_start()));
            web::prewarm_active_profile();
            app::start_background_work();
            util::later(|| zclients::shell::refresh(app::ALL));
            if util::is_test_build() {
                match std::env::var("ZCLIENTS_SELFTEST").as_deref() {
                    Ok("chrome") => selftest(app.handle().clone()),
                    Ok("isolation") => selftest::isolation(app.handle().clone(), true),
                    Ok("isolation-check") => selftest::isolation(app.handle().clone(), false),
                    Ok("keys") => selftest::keys(),
                    Ok("launcher") => selftest::launcher(app.handle().clone()),
                    _ => {}
                }
            }
            Ok(())
        })
        .on_window_event(|w, e| match e {
            // The red close button hides the window (2.3.1); ⌘Q quits.
            WindowEvent::CloseRequested { api, .. } if w.label() == "chrome" => {
                api.prevent_close();
                let _ = w.hide();
            }
            WindowEvent::Focused(false) if w.label() == "chrome" => app::app_resigned_active(),
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("ZClients could not start");
    app.run(|app, event| match event {
        RunEvent::ExitRequested { api, .. } if !QUITTING.load(Ordering::SeqCst) => {
            api.prevent_exit();
            quit(app);
        }
        RunEvent::Reopen { has_visible_windows, .. } if !has_visible_windows || !zclients::shell::window_visible() => zclients::shell::show_window(),
        _ => {}
    });
}
