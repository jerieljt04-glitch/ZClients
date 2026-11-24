//! `ZCLIENTS_SELFTEST=isolation` / `isolation-check` (Test builds only): the
//! plan's first quality rule. Two Zoho clients, Search and Email each open
//! the same origin; each writes its own marker into a cookie, localStorage
//! and IndexedDB; every profile must then read back only its own. The
//! `-check` run (after a quit and relaunch) only reads, so persistence is
//! checked too. Prints "ISOLATION PASS" or "ISOLATION FAIL …".

use std::cell::RefCell;
use std::rc::Rc;

use tauri::AppHandle;
use uuid::Uuid;
use zclients::model::{GOOGLE_SEARCH_ID, MAIL_ID, Workspace};
use zclients::{app, util, web};

const URL: &str = "https://www.zoho.com/?zc-isolation=1";

const WRITE: &str = r#"
const m = MARK;
document.cookie = `zc_iso=${m}; path=/; max-age=3600; secure; samesite=lax`;
localStorage.setItem("zc_iso", m);
await new Promise((ok, bad) => {
  const r = indexedDB.open("zc_iso", 1);
  r.onupgradeneeded = () => r.result.createObjectStore("s");
  r.onerror = () => bad(r.error);
  r.onsuccess = () => {
    const tx = r.result.transaction("s", "readwrite");
    tx.objectStore("s").put(m, "k");
    tx.oncomplete = () => ok();
    tx.onerror = () => bad(tx.error);
  };
});
return "written";
"#;

const READ: &str = r#"
const cookie = (document.cookie.match(/(?:^|; )zc_iso=([^;]*)/) || [])[1] || "";
const local = localStorage.getItem("zc_iso") || "";
const idb = await new Promise((ok) => {
  const r = indexedDB.open("zc_iso", 1);
  r.onupgradeneeded = () => r.result.createObjectStore("s");
  r.onerror = () => ok("error");
  r.onsuccess = () => {
    try {
      const g = r.result.transaction("s").objectStore("s").get("k");
      g.onsuccess = () => ok(g.result || "");
      g.onerror = () => ok("error");
    } catch (e) { ok(""); }
  };
});
return [cookie, local, idb].join("|");
"#;

struct Profile {
    id: Uuid,
    name: String,
    ws: Option<Workspace>,
    mark: String,
    tab: Option<Uuid>,
}

fn find_tab(client: Uuid) -> Option<Uuid> {
    app::store(|s| s.client(client).and_then(|c| c.tabs.iter().find(|t| t.url.as_deref() == Some(URL)).map(|t| t.id)))
}

pub fn isolation(app: AppHandle, write: bool) {
    let profiles: Vec<Profile> = app::store(|s| {
        let mut v: Vec<Profile> =
            s.clients.iter().filter(|c| !c.is_system()).take(2).map(|c| Profile { id: c.id, name: c.name.clone(), ws: None, mark: String::new(), tab: None }).collect();
        v.push(Profile { id: GOOGLE_SEARCH_ID, name: "Google Search".into(), ws: Some(Workspace::GoogleSearch), mark: String::new(), tab: None });
        v.push(Profile { id: MAIL_ID, name: "Email".into(), ws: Some(Workspace::Mail), mark: String::new(), tab: None });
        v
    });
    let mut profiles = profiles;
    let mut stores = std::collections::HashSet::new();
    for (i, p) in profiles.iter_mut().enumerate() {
        let store = web::store_identifier(p.id, p.ws.unwrap_or(Workspace::Zoho));
        stores.insert(store);
        p.mark = format!("p{i}-{}", &store.simple().to_string()[..8]);
        util::log(format!("ISOLATION profile {i} {} → store {store}", p.name));
    }
    let distinct = stores.len() == profiles.len();
    util::log(format!("ISOLATION {} distinct data stores for {} profiles", stores.len(), profiles.len()));
    let profiles = Rc::new(RefCell::new(profiles));
    let n = profiles.borrow().len();

    // One profile at a time comes to the front with its test tab (a web view
    // exists only once a tab has been shown), then writes its marker.
    for i in 0..n {
        let ps = profiles.clone();
        util::after(2.0 + 7.0 * i as f64, move || {
            let (id, ws) = {
                let p = &ps.borrow()[i];
                (p.id, p.ws)
            };
            let tab = find_tab(id).or_else(|| {
                if !write {
                    return None;
                }
                app::mutate(app::ALL, |s| s.add_tab(id, Some(URL.into()), Some("Isolation test".into()), ws, true))
            });
            app::select_client(id);
            if let Some(t) = tab {
                app::select_tab(id, t);
            }
            ps.borrow_mut()[i].tab = tab;
            util::log(format!("ISOLATION shown profile {i} tab {tab:?}"));
        });
        if write {
            let ps = profiles.clone();
            util::after(7.5 + 7.0 * i as f64, move || {
                let (tab, mark) = {
                    let p = &ps.borrow()[i];
                    (p.tab, p.mark.clone())
                };
                let Some(tab) = tab else { return util::log(format!("ISOLATION FAIL profile {i}: no tab")) };
                let js = WRITE.replace("MARK", &format!("{mark:?}"));
                web::eval_in_tab_async(tab, &js, move |r| util::log(format!("ISOLATION write profile {i}: {r}")));
            });
        }
    }

    // Every profile reads back all three kinds of storage.
    let results: Rc<RefCell<Vec<(usize, String)>>> = Rc::new(RefCell::new(vec![]));
    let read_at = 2.0 + 7.0 * n as f64 + 1.0;
    for i in 0..n {
        let (ps, rs) = (profiles.clone(), results.clone());
        util::after(read_at + 0.5 * i as f64, move || {
            let Some(tab) = ps.borrow()[i].tab else {
                rs.borrow_mut().push((i, "no tab".into()));
                return;
            };
            let rs = rs.clone();
            web::eval_in_tab_async(tab, READ, move |r| rs.borrow_mut().push((i, r)));
        });
    }
    util::after(read_at + 0.5 * n as f64 + 3.0, move || {
        let ps = profiles.borrow();
        let mut failures = vec![];
        if !distinct {
            failures.push("two profiles share a data store".to_string());
        }
        for i in 0..n {
            let got = results.borrow().iter().find(|(j, _)| *j == i).map(|(_, r)| r.clone()).unwrap_or_else(|| "no answer".into());
            let want = format!("{0}|{0}|{0}", ps[i].mark);
            util::log(format!("ISOLATION read profile {i} {}: {got}", ps[i].name));
            if got != want {
                failures.push(format!("profile {i} ({}) read {got:?}, expected {want:?}", ps[i].name));
            }
        }
        if failures.is_empty() {
            util::log(format!("ISOLATION PASS ({} profiles: cookie, localStorage, IndexedDB; {})", n, if write { "written and read" } else { "read after relaunch" }));
        } else {
            util::log(format!("ISOLATION FAIL {}", failures.join("; ")));
        }
        crate::finish_quit(&app);
    });
}

/// `ZCLIENTS_SELFTEST=keys`: real keystrokes are sent from outside (System
/// Events); this logs every change of the window's state so the script can
/// check each key's effect. Menu commands are logged by `on_menu`.
pub fn keys() {
    use std::cell::Cell;
    thread_local! {
        static LAST: RefCell<String> = const { RefCell::new(String::new()) };
        static N: Cell<u32> = const { Cell::new(0) };
    }
    fn tick() {
        let s = serde_json::to_value(crate::chrome::snapshot()).unwrap_or_default();
        let line = format!(
            "profile={} tabs={} activeTab={} content={} address={}",
            s["activeProfileId"].as_str().map(|p| &p[..8]).unwrap_or("-"),
            s["tabs"].as_array().map_or(0, Vec::len),
            s["activeTabId"].as_str().map(|p| &p[..8]).unwrap_or("-"),
            s["content"]["kind"],
            s["address"]
        );
        if LAST.with_borrow(|l| *l != line) {
            util::log(format!("KEYS state {line}"));
            LAST.with_borrow_mut(|l| *l = line);
        }
        if N.get() < 600 {
            N.set(N.get() + 1);
            util::after(0.25, tick);
        }
    }
    util::after(1.0, tick);
}

/// `ZCLIENTS_SELFTEST=launcher`: on a new tab, typing in the address bar
/// finds Zoho apps and Return opens the first; an address still loads.
pub fn launcher(app: AppHandle) {
    use tauri::Emitter;
    let zoho = app::store(|s| s.clients.iter().find(|c| !c.is_system()).map(|c| c.id));
    let say = move |a: &AppHandle, event: &'static str, text: &'static str| {
        let _ = a.emit_to("chrome", event, text);
    };
    let tab_url = || app::store(|s| s.active_tab().map(|(_, t)| t.url.clone().unwrap_or_else(|| "(launcher)".into()))).unwrap_or_default();
    util::after(2.0, move || {
        if let Some(c) = zoho {
            app::select_client(c);
        }
        app::new_tab();
        util::log(format!("LAUNCHER new tab: {}", tab_url()));
    });
    let a = app.clone();
    util::after(3.5, move || say(&a, "test://type", "boo"));
    util::after(5.0, || util::log("SHOT typed"));
    let a = app.clone();
    util::after(6.0, move || say(&a, "test://type", "invoice"));
    let a = app.clone();
    util::after(7.0, move || say(&a, "test://submit", ""));
    util::after(10.0, move || util::log(format!("LAUNCHER Return on \"invoice\" opened: {}", tab_url())));
    util::after(10.5, || util::log("SHOT opened"));
    util::after(11.0, app::new_tab);
    let a = app.clone();
    util::after(12.0, move || say(&a, "test://type", "desk.zoho.com"));
    let a = app.clone();
    util::after(13.0, move || say(&a, "test://submit", ""));
    util::after(16.0, move || util::log(format!("LAUNCHER Return on \"desk.zoho.com\" opened: {}", tab_url())));
    util::after(17.0, move || crate::finish_quit(&app));
}
