# Backlog after 2.0.0

Every P0, P1 and P2 finding of the 2.0 work order was implemented (see the
commit log, one commit per finding ID). What was deliberately left, and why:

| Item | Status | Why |
|---|---|---|
| S1 option: closing the main window hides it instead of quitting | Done in 2.3.1 | Owner chose "hide, keep running" (2026-10-30). ⌘Q still quits with the confirmation. |
| U3: custom SAML identity providers (an organisation's own ADFS/Ping host) | Not needed (owner, 2026-10-30: no client uses one) | Only a fixed, tested list (Microsoft, Apple, Okta, OneLogin; Google was already allowed) is trusted. Adding an arbitrary IdP host needs a per-client setting with its own policy tests. |
| U4: Log360 Cloud in SA, SG and CN | Not trusted | `log360cloud.manageengine.{sa,sg,com.cn}` gave no HTTPS answer on 2026-10-26, nor on 2026-10-30 (SA/SG time out, CN does not resolve). Remove the entry from `LOG360_UNAVAILABLE` (policy.rs) once Zoho serves it there. |
| U4: data centre for a brand-new client | By design | Unknown until the client loads its first Zoho app page; until then the launcher uses `.zoho.com`, which Zoho redirects. |
| U10: notification permission | By design | macOS asks once ("ZClients would like to send notifications"); if declined, nothing is shown. |
| D4: darkening all seven weak palette colours | Owner choice | Text colour now follows luminance (always ≥ 4.5:1); only Blue had to change (no text colour reached 4.5:1 on it). If white initials are preferred everywhere, darken Amber, Teal, Lime, Green, Orange, Cyan one step. |
| D7: lock/globe glyph *inside* the address field | Done in 2.3.1 | `AddressCell` (an NSTextFieldCell) leaves `theme::ADDRESS_ICON_INSET` at the left for drawing and editing; the icon sits there. A magnifying glass replaces it with no address and while typing. Checked with `ZCLIENTS_SELFTEST=addressbar` + `screencapture -l`. |
| U2: VoiceOver announcement of the sheet's inline error | Done in 2.3.1 | The message is also posted as a high-priority `NSAccessibilityAnnouncementRequestedNotification` (`ZCLIENTS_SELFTEST=announce`; an AX observer receives it). |
| Manual passes (Light/Dark with a changed accent, "Larger Text", VoiceOver script, real Zoho accounts in EU/IN/UK, SSO, Wi-Fi off/on) | Not run here | Need a signed-in account / a person at the Mac. Checklist in `docs/TESTING.md` › New in 2.0.0. |

# Backlog after 2.3.0

| Item | Status | Why |
|---|---|---|
| A2: Chrome-parity shim (`requestIdleCallback`, `scheduler.postTask`) | Not done | A0 found no page error from a missing API: the Analytics panel failed only because the first click on an inactive window never reached the page (fixed by A1). WebKit's own `RequestIdleCallbackEnabled` exists (private `WKPreferences _setEnabled:forFeature:`), but its status on macOS 27.0.1 is "Testable" and Safari ships it off, so turning it on, or shimming it in the page world, would change the code path Zoho tests against Safari. Add it only when a page is shown to fail without it. |
| A3: smooth animations in Low Power Mode | macOS limit | With Low Power Mode on, WebKit runs `requestAnimationFrame` (and CSS animations) at 30 fps; Chrome keeps 60. Checked on macOS 27.0.1: none of the 601 `WKPreferences._features` controls it (searched Throttl, LowPower, 60FPS, RenderingUpdate, Power, Timer; `PreferPageRenderingUpdatesNear60FPSEnabled` is about high-refresh displays and already on), and the only selector is the testing-only `WKWebView _setThrottleStateForTesting:`. Animations still finish on time (parity: 31 fps, ~310 ms). Turning Low Power Mode off in System Settings › Battery gives 60 fps. |
| B2: web notifications (Cliq, Mail, CRM reminders) | Verified missing; not implemented | Reproduced on macOS 27.0.1 in a bare WKWebView (https page, real click): `Notification.permission` is `default`, `requestPermission()` resolves `denied` at once, `new Notification()` fires `error`. The SDK has no public WebKit notification API. Tried, with no effect: the UI-delegate method `_webView:requestNotificationPermissionForSecurityOrigin:decisionHandler:` (never called), and a data-store `_delegate` answering `notificationPermissionsForWebsiteDataStore:` (asked, but the page still sees `default`) and `websiteDataStore:showNotification:` (never called), with and without the `BuiltInNotificationsEnabled` feature. The remaining route is WebKit's private C API (`WKContextGetNotificationManager` + `WKNotificationManagerSetProvider` with a versioned callback struct, permission through `WKPageSetPageUIClient`, which would replace WKWebView's own UI client). A struct layout cannot be checked like a selector, so a macOS update could crash the app; that breaks the "guarded, fail closed" rule. Safari's own path goes through `webpushd`, which needs Apple entitlements. Workaround: Zoho's own Mac apps (Cliq, Mail) or Zoho's mobile apps for alerts. |
| B6: two-finger swipe-back inside wide Zoho grids | Not reproduced; dropped | On the user's Mac "Swipe between pages" is off (`AppleEnableSwipeNavigateWithScrolls` = 0; three-finger horizontal swipes switch full-screen apps), and AppKit reports `NSEvent.isSwipeTrackingFromScrollEventsEnabled` = false, so WKWebView never starts a back swipe however the grid scrolls. `setAllowsBackForwardNavigationGestures(true)` stays. If "Swipe between pages" is ever turned on and a grid edge navigates back, ignore the gesture while an editable element has focus (`EDITOR_HOOK` already reports focus changes). |

Still open from the 2.0 backlog after 2.3.1: Log360 Cloud SA/SG/CN (waits on Zoho; re-checked 2026-10-30), web notifications (B2, no safe route), and the manual passes with real accounts (checklist in `docs/TESTING.md`). Done in 2.3.1 with the owner's go-ahead: closing the window hides it (S1), VoiceOver announces the sheet's inline error (U2), the address icon sits inside the field (D7). Custom SAML providers (U3): not needed, no client uses one.

# 2.4.0 (owner's real-account pass, 2026-10-31)

| Item | Status | Notes |
|---|---|---|
| Function editor shortcuts mixed with the app's (⌘F, ⌘S) | Done | In a code editor ⌘A ⌘Z ⇧⌘Z ⌘F ⌘G ⇧⌘G ⌥⌘F ⇧⌘F ⌘S ⇧⌘S ⌘D ⌘/ ⌘[ ⌘] go to the editor as keystrokes (`web::editor_owned_shortcut`); an editor that leaves ⌘F/⌘G/⇧⌘G unhandled gets the app's find bar (EDITOR_HOOK, window bubble phase). Real-key self-test passes; the real Deluge editor needs the owner's check. |
| Pictures, video, audio as tabs | Done | `preview.rs` (was `pdf.rs`): kind from the bytes, preview copy named for that kind so WebKit never treats it as a page. SVG excluded (scripts). Not done: Word/Excel/PowerPoint/CSV — WebKit cannot show them; a Quick Look (`QLPreviewView`) tab would, but tabs are web views today. |
| `.ae` address became `.com` | Done, needs a real UAE account to confirm | Signed out, Zoho itself sends most `<app>.zoho.ae` roots to www.zoho.com (checked with curl for every catalogue app: 39 of 68). Bare app roots outside the US now open `accounts.<dc>/signin?serviceurl=<app root>` (`policy::regional_entry`), from the address bar, the launcher and a tab reloading a saved bare root. |
| Wi-Fi off/on did not reload | Done | The log of the owner's test showed "network is back" with no tab on the offline screen. Tabs whose page loaded or failed *during* the outage are now reloaded too; pages already open before it are left to Zoho (unsaved work). Load failures are now logged (domain + code). |
| Light / dark setting | Done | Settings › Appearance: Same as the Mac / Light / Dark (`settings.appearance`, `theme::apply_appearance`). |
| Quit during a download "does not work" | Not reproduced | `stability` self-test: ⌘Q asks "Quit and cancel 1 download?", Cancel keeps it, Quit deletes the partial file. The red close button hides the window by design (2.3.1) and asks nothing. Waiting for the owner's exact steps. |

# 2.5.0 (owner's Meet report, 2026-11-02)

| Item | Status | Notes |
|---|---|---|
| ⌘D in Meet duplicated the tab | Done | WebKit re-sends a key the page leaves unhandled to the menu bar; Meet leaves ⌘D unhandled when the Mac's microphone is turned down (its "unmute your mic" bubble), so File › Duplicate Tab ran. A Meet tab is never duplicated now (`Store::duplicate_active_tab`), and ⌘D with the keyboard outside the page is handed to Meet (`web::forward_meet_shortcut`, no resend loop). |
| Blank "Loading…" window from Meet | Done | Meet's "Open Sound Settings" opens an empty window and sends it to `x-apple.systempreferences:`; the app refused that and the window stayed blank. System Settings links from a trusted page now open System Settings, and a popup that has shown nothing closes when a script sends it somewhere refused (`close_blank_popup`; a link the user clicks inside a popup never closes it). |
| Meet button starts an instant meeting | Done | `meet.google.com/new`; a tab already in a call (camera/mic on) is brought forward instead; an idle Meet tab is reused. |
| See/update every saved login | Done | Settings › Saved logins › Show Saved Logins… (`logins.rs`): LocalAuthentication (Touch ID / Mac password) first; per-client email, hidden password, Show/Copy (marked concealed)/Save; fields cleared on close. |
| Performance / RAM | Small change | The minute timer re-snapshots only the front tab and tabs whose address changed. Nothing else changed: memory is the Zoho pages themselves (0.5–0.7 GB each, already capped and slept by Memory Saver). The remaining lever — sleeping unseen tabs sooner than 2 h (1 h under pressure) — trades memory for more "page reloaded when I came back", so it stays as is unless the owner asks. The 45 s cookie backup also stays: it catches cookie expiry the change observer cannot see. |

# 2.5.1 (2026-11-02)

| Item | Status | Notes |
|---|---|---|
| Meet button started a second meeting during a call | Done | Meet's instant meetings live at `meet.google.com/meet/<code>`, which `policy::is_google_meet_call` did not recognise, so the running call looked idle. Both forms are recognised now; the Meet button and ⇧⌘M are disabled while a meeting is open in any client (`web::open_meeting`: an awake Meet tab on a meeting page or using camera/mic) or a Meet page is in front (`app::meet_locked`); `app::open_meet` only brings an open meeting forward. |

# 2.6.0 (2026-11-15)

| Item | Status | Notes |
|---|---|---|
| Unsaved typing lost when Memory Saver slept a tab | Done | A tab typed in (keys, paste, cut, delete) and still on that address is never slept for idleness, nor for the awake-tab cap unless macOS reports critical pressure (`web::has_unsaved_typing`). Selftest `release26`. |
| Background tab's window silently refused | Done | A first-party Zoho page not in front opens its window as a background tab (`zoho_source`, open_window); other pages are still refused. |
| DNS check could freeze the window | Done | `policy::when_zoho_known`: the lookup runs on a helper thread; navigation decisions (WebKit allows answering later), tab loads and new windows wait for it; nothing blocks the main thread (1.5 s cap). |
| Word / Excel / PowerPoint / CSV in a tab | Done | `preview::Kind::Document`; Quick Look (`qlmanage -p -o`) renders `rendered/Preview.html` once, shown with a no-script CSP and read access to that folder only. The tab keeps the original for Download. |
| Page shortcuts first | Done | Every ⌘/⌃ key goes to an https page first except `web::app_reserved_shortcut`. WebKit does NOT hand unused keys back (verified with real keys), so EDITOR_HOOK reports `passed` keys and the app runs its command once (`run_passed_shortcut`). PDF/file tabs keep the menu first. Real-key selftest `pagekeys`. |
| Email workspace | Done | Pinned row `model::MAIL_ID`, `Workspace::Mail` (store = its id); any http(s) site allowed there; chooser `mailpick.rs`. Older builds cannot read a clients.json with the Email row (unknown enum value): they show the "damaged file" dialog, which keeps the file. Roll back by removing that row first. |

# 3.0.5 (CLAUDE.md sections 8–11 check, 2026-12-02)

| Item | Status | Notes |
|---|---|---|
| Download link opened in a new window asked inside `createWebView` | Done | `<a download target=_blank>` (or window.open of a download) from a site set to "Ask" showed a modal alert while the page's script waited on WebKit's `createWebView` — the 2.5.2 freeze pattern. The decision is still taken at once; the question and the download now come on the next turn (`util::later`). `security` self-test: "new-window download without gesture". |
| Every chrome update rebuilt all tab and sidebar rows | Done | `ui/src/store.ts` replaced the whole state on each `state://changed` (several a second while a page loads), so `<For>` rebuilt every row. Now a Solid store merged with `reconcile` keyed by `id`. Measured with Solid's `mapArray`: one 20-step load with 8 tabs built 160 rows, now 0. |
| Colours and the badge font outside `theme.rs` | Done | System colours in ui/picker/privacy/logins now come from `theme` (`secondary_text`, `tertiary_text`, `accent`, `panel_background`, `separator`, `live_media`, `badge_font`); same colours, one source. `clearColor` (no colour) and `util::color` (a client's own hex) stay. |
| Modal questions inside asynchronous WebKit callbacks | Done (3.0.6) | No WebKit callback asks any more. Download consent in `action_policy` / `response_policy` returns a `Verdict`: the answer now when policy and the site's setting settle it, else the question on the next turn and then WebKit's kept handler (a POSTed export or one-time link is never fetched twice). The external-app question answers Cancel at once and asks after; screen sharing keeps `decide` and asks after; the file chooser is a sheet on the page's window; a page's alert() without a window (or under a self-test) is asked on the next turn. `print` self-test: chooser is a sheet, app not modal, page gets its cancel. |
| 0.1 s timer while Touch ID is asked (`logins.rs`) | Done (3.0.6) | LocalAuthentication's reply hands the answer to the main thread (`util::on_main`), which runs the stored callback once; no timer. `logins` self-test checks it with prompting disallowed. |
