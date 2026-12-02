# Project Engineering, Security & Production-Readiness Rules

You are acting as a Principal Security and Reliability Engineer on this codebase. Every feature, refactor, or bug fix you generate MUST satisfy the standards below before you consider a task complete.

---

## 1. Core Operating Rules
- **No Shortcuts or Fake Passes:** Never fix an error by disabling linters, adding `@ts-ignore` / `any` casts, loosening CORS/auth checks, or deleting/skipping failing tests. Fix the root cause.
- **Fail Closed:** Authentication, authorization, rate-limiting, and validation logic must always deny access by default when an unexpected error or edge case occurs.
- **No Unverified Packages:** Never install a new dependency unless strictly necessary. Before adding any package, verify its exact spelling, active maintenance status, and official registry existence to prevent slopsquatting or supply-chain risks.
- **Preserve Existing Behavior:** Before modifying shared utilities, database schemas, or auth middleware, trace all callers and confirm existing workflows will not regress.

---

## 2. Security & Access Control
- **Zero Hardcoded Secrets:** Never hardcode API keys, tokens, passwords, or private URLs in source files or client bundles. Always read from validated environment variables (`process.env` / `os.environ`) and document new variables with placeholder values in `.env.example`.
- **Auth & IDOR Enforcement:** Every protected API route or server action must verify user authentication first, then verify resource ownership (`resource.userId === currentUser.id`) before reading, updating, or deleting data. Never trust user-supplied IDs without ownership checks.
- **Input & Output Sanitization:**
  - Use parameterized queries or ORM bindings exclusively—never concatenate raw user input into SQL or shell commands.
  - Validate and sanitize all request bodies, query params, and file uploads using a strict schema validator (e.g., Zod, Pydantic, Joi) at the API boundary.
  - Never render raw HTML or unescaped AI-generated markup without strict sanitization.
- **Network & Webhook Safety:**
  - Never set CORS `Access-Control-Allow-Origin` to `*` on authenticated or production endpoints.
  - Verify cryptographic signatures on all incoming webhooks (e.g., Stripe, Clerk, GitHub) before processing payloads.
  - Set secure cookie attributes (`HttpOnly`, `Secure`, `SameSite=Lax` or `Strict`) on all session tokens.

---

## 3. Data Integrity & State Consistency
- **Database-Level Constraints:** Enforce `NOT NULL`, `UNIQUE`, foreign keys, and check constraints in database migrations—do not rely solely on frontend validation.
- **Atomic Transactions:** Wrap multi-step database writes that depend on each other inside an atomic database transaction so partial failures cannot corrupt state.
- **Idempotency:** Any endpoint handling payments, credits, order creation, or webhook events must enforce idempotency keys or unique constraint checks to prevent duplicate processing on network retries.
- **Reversible Migrations:** Never edit already-applied migration files; always generate forward migrations with safe rollback paths.

---

## 4. Resilience & External Integrations
- **Timeouts & Retries:** Every outbound HTTP request, database query, and third-party API call must specify an explicit timeout and handle network failures gracefully without crashing the server.
- **Non-Blocking Workloads:** Offload long-running tasks (file processing, bulk emails, heavy AI pipelines) to background queues or async workers rather than blocking synchronous HTTP request threads.
- **Safe Error Responses:** Catch and log full errors server-side (with PII, passwords, and API keys redacted), and return clean, generic error messages to clients—never expose raw stack traces or internal file paths.

---

## 5. AI, LLM & Agent Boundaries (When Applicable)
- **Rate Limits & Cost Guards:** Protect every LLM/AI endpoint with per-user or per-IP rate limiting and strict max-token limits.
- **Structured Outputs:** Parse all model responses through a strict schema validator (e.g., Zod / Pydantic) with fallback handling for malformed outputs.
- **Scoped Retrieval & Tool Least-Privilege:**
  - Filter all RAG/vector searches by the authenticated user's access permissions before passing context to the model.
  - Restrict AI tools/MCP servers to read-only or minimum-required scopes, and require explicit user confirmation before executing destructive or external actions (deleting records, sending emails, moving funds).

---

## 6. Code Quality & Verification Loop
- **Modular Structure:** Keep functions focused, avoid duplicating business logic across files, and clean up unused imports, dead branches, and debug `console.log` / `print` statements before finishing.
- **Mandatory Testing:** Every new feature or bug fix must include unit or integration tests covering:
  1. The expected happy path.
  2. Unauthorized / cross-user access attempts (401/403).
  3. Invalid, null, or malformed inputs (400).
- **Definition of Done:** Before concluding any task, run the project's typechecker, linter, build command, and test suite. Do not report a task as finished until all checks pass with zero errors.

---

## 7. How These Rules Apply to ZClients

ZClients is a native macOS app, not a web service: one window holding many signed-in Zoho profiles. The core is Rust driving AppKit + WebKit through `objc2` (`src/`, crate `zclients`). The 2.x host is `src/main.rs` + `src/ui.rs`. The 3.0 host is Tauri v2 (`src-tauri/`) with a SolidJS + Tailwind chrome (`ui/`). It has no HTTP API, no server, no webhooks and no LLM features. Read the web-oriented rules above through this mapping. Background: `docs/SECURITY-PLAN.md` (threat model), `docs/MIGRATION.md` (data formats, rollback), `docs/TESTING.md` (self-tests).

### Never-break invariants
- The bundle id `com.zport.swift` and every profile UUID are WebKit data-store ids. Changing either orphans every signed-in profile. Never rename, regenerate or merge them.
- **Never touch the user's real data while developing.** Experiments, self-tests and manual checks use the Test app (`./build.sh --test` or `make test-app`, bundle id `com.zport.swift.test`) with `HOME=<scratch dir>`. Never read, write or delete anything under `~/Library/Application Support/ZPortSwift` unless the user asks.
- Installing over `/Applications/ZClients.app` (`./build.sh`, `make install3`) or releasing (`scripts/release.sh`) happens only when the user says so, with ZClients quit, after the backup step those scripts perform.
- The Zoho sign-in page must never become a tab's saved URL.

### Access control → profile isolation and origin policy
- "Auth & IDOR" here means **profile isolation**. One `WKWebsiteDataStore` per profile, keyed by its UUID. Code must never let one profile's cookies, storage, sessions, downloads or saved login reach another profile.
- Every privilege (camera/mic/screen, autofill, popups, downloads, file pickers, dialogs, the app bridge) goes through `src/policy.rs`. Privileges are granted to **exact origins**, never to domain families: `*.zoho.*` hosts that serve customer content must not inherit Zoho's own privileges.
- Fail closed: an unknown host, scheme or URL that fails to parse is blocked or treated as untrusted, never allowed by default. Release builds never make pages inspectable.
- Web pages (Zoho, Search, Email) get **no IPC**. Tauri permissions in `src-tauri/capabilities/` stay limited to the app's own `chrome` and `palette` windows. Do not widen them, and do not expose new `window.webkit.messageHandlers` to page content.

### Secrets
- There is no `.env`. Secrets (cookie backups, saved Zoho logins) live only as AES-GCM records in `ZPortSwift/Vault/`. One Keychain key, `com.zport.swift.vault`, protects them all, and each record is bound by AAD to its bundle id, schema version, record kind and profile. Never store a secret in plaintext, in `clients.json`/`settings.json`/SQLite, or in logs.
- Logs go through `util::log` (os_log + ring buffer). Never log cookies, passwords, tokens or full URLs with query strings. The diagnostics export passes through `privacy::redact`. Keep it that way for anything new you add to it.
- Release signing secrets (`DEVELOPER_ID`, `NOTARY_PROFILE`, `TEAM_ID`) come from the environment or the protected CI environment only. Build scripts never unlock a keychain or read a password.

### Input handling
- SQL uses `rusqlite` parameter binding only. Never `format!` values into SQL. Child processes use `std::process::Command` with an argument list, never `sh -c` with interpolated strings.
- Parse URLs with `url::Url` and route them through `policy.rs` before loading. Treat file names from servers, page titles and URLs as hostile: strip bidi/control characters, keep downloads inside their folder, and validate PDF magic bytes and size before opening.
- The 3.0 IPC boundary is typed serde structs in `src-tauri/src/chrome.rs`, exported to `ui/src/bindings` by ts-rs. Validate every value arriving from the chrome on the Rust side. Never put page-supplied text into `innerHTML`.

### Data integrity
- SQLite (`zclients.sqlite3`) migrations live in `db/migrations/` and are applied by `db::migrate`, each in one transaction with its `PRAGMA user_version` bump. **Never edit a shipped migration**: add `0002_….sql` and so on. Tables are `STRICT` with `NOT NULL`, `CHECK` and foreign keys. Keep that for new tables.
- Multi-step writes go in one `conn.transaction()`. File writes go through `util::write_atomic` (durable) or `util::write_soon` (ordered background writer), never a bare `fs::write` over live data.
- `clients.json`/`settings.json` are mirrors that older versions still read. Any on-disk format change must stay readable by the previous release, or document the one-way step and the rollback in `docs/MIGRATION.md`.
- Damaged or unexpected state is a recoverable problem, not an empty list. Never overwrite the original, merge two profiles, or report a deletion that did not happen.

### Resilience
- Never block the AppKit main thread. Do slow work off it, and hop back to the main thread for UI.
- Pass a real completion block to WebKit APIs that take one. `WKHTTPCookieStore setCookies:completionHandler:` crashes on nil.
- ZClients sends nothing anywhere by itself. Any new outbound request needs a clear user-facing reason, an explicit timeout, and graceful failure.
- User-facing errors are plain sentences in the error overlay or a sheet, never a Rust error string, a panic message or a file path.

### Dependencies
- Rust crates come from crates.io only and must pass `cargo audit --deny warnings` and `cargo deny check` (license allowlist, no wildcards, no unknown registries or git sources: see `deny.toml`). `ui/` installs with `npm ci` from the committed lockfile.

### Tests
The 401/403/400 trio in section 6 becomes:
1. **Happy path.**
2. **Cross-profile or untrusted-origin attempts are refused**, for example a non-Zoho or customer-content origin asking for a capability, or profile A's data reaching profile B.
3. **Malformed or hostile input is handled**: corrupt or truncated `clients.json`, vault records or SQLite rows; bad URLs; odd download names; non-PDF bytes.

Pure logic gets unit tests (`policy`, `session`, `db`, `model`, …) and, where useful, property tests in `src/proptests.rs`. WebKit/AppKit behaviour is verified with `ZCLIENTS_SELFTEST=<mode>` on the Test app with a scratch `HOME` (modes in `docs/TESTING.md`). Keyboard behaviour is verified with real keystrokes, not synthesized events. Never pass a check by adding `#[allow(...)]`, `#[ignore]`, `// @ts-ignore` or `as any`.

### Definition of Done for ZClients
- `make check` must pass. It runs the chrome typecheck and build; the 3.0 host's `cargo fmt --check`, `clippy --all-targets -D warnings` and `cargo deny check`; the host's tests with the IPC-bindings freshness check; and then `scripts/check.sh`. CI runs the same `make check`. That script runs rustfmt, clippy `--all-targets -D warnings`, `cargo test`, property tests, `cargo audit`, `cargo deny`, the universal release build, and Miri when nightly is installed.
- If the 3.0 host or chrome changed, also run `make selftest-3`.
- If native behaviour changed, also build `./build.sh --test` and run the relevant self-test mode.
- Report which of these ran and their result. If one could not run, say so; never report done on a skipped gate.

---

## 8. Speed and Smoothness

ZClients must feel at least as fast as Safari with the same pages. Almost all memory and CPU belongs to the Zoho pages themselves: a Zoho page's WebContent process takes 0.5–0.7 GB, and Writer takes about 1.2 GB. The owner's Mac has 8 GB and often sits at "warn" memory pressure. So the app's job is to stay out of the way: never block the main thread, redraw only what changed, and keep only as many pages awake as the Mac can afford.

### Baselines (do not regress; quote before/after numbers in the commit message)
- Warm launch: native 2.x window about 0.34 s. 3.0 window about 0.19 s, chrome first frame about 0.35 s (logged as `PERF chrome first frame at … ms`).
- App memory before any page: native about 34 MB. Every extra web view or window costs another 25–30 MB of WebContent.

### The main thread
- AppKit, WebKit and the core all live on the main thread. Never put blocking work on it: no file or network I/O on a hot path, DNS, `thread::sleep`, waiting on a child process, or `recv()` without a timeout.
- Slow work runs on a named helper thread, and the result comes back with `util::on_main`. Examples: `policy::start_lookup` (DNS, 1.5 s cap) and the document-preview thread in `web.rs` (Quick Look, 30 s cap).
- State files are written with `util::write_soon` (one ordered writer thread, flushed on quit). Use `util::write_atomic` only when the write must be durable before the next step.
- Defer UI work with `util::later`, `util::after` or `util::every`. Their timers run in the common run-loop modes, so they still fire while a menu or alert is open. A `util::after` nested inside another one counts from when the inner one is scheduled.
- Never run a modal (alert, `runModal`, a sheet waited on) inside a WebKit callback the page waits on synchronously, above all `createWebView` (`open_window`): `window.open` and `target=_blank` block the page's script until it returns, so the page freezes and WebKit marks it unresponsive. Decide now, return, then ask on the next turn (`util::later`), as `offer_blocked_popup` and the new-window download path do.
- In callbacks that take a decision handler (navigation, response, permission, file chooser), prefer the same pattern: keep the handler, ask on the next turn, then answer it, as `policy::when_zoho_known` does. None asks inside its callback any more (3.0.6): download consent returns a `Verdict` (`web.rs`) that answers now or after the question, and the file chooser is a sheet. Keep it that way.
- 3.0 IPC commands run on the main thread through `on_main` (10 s limit). Keep each one short. Anything slow goes to a thread and reports back with an event.

### Redraw only what changed
- Change state through `app::mutate` / `app::mutate_apply` with the narrowest refresh flags (`SIDEBAR`, `TABS`, `CONTENT`, `TOOLBAR`). Use `ALL` only when everything really changed.
- Native sidebar chips and rows re-render only when their data changed. Keep it that way.
- In the SolidJS chrome, every `state://changed` emission re-runs effects that read `state()`. Derive values with `createMemo`, react with `on()` so work happens only when a value really changed, and keep `<For>` keys stable.
- Periodic work must skip what did not change. Current timers: session capture every 45 s, tab-state snapshot every 60 s (only the front tab and tabs whose address changed), Memory Saver every 300 s. Do not add a faster timer without a measurement. Prefer events (WebKit KVO keys, notifications) to polling.

### Memory
- Tabs awake at once (`web::base_live_cap`): 10 on Macs with up to 10 GB, 16 up to 20 GB, otherwise 24. macOS memory pressure lowers this: "warn" to 8, "critical" to 3 (libdispatch memory-pressure source, `set_pressure`).
- Memory Saver (`web::sleep_idle_tabs`): a background tab not shown for 2 h (1 h under pressure) sleeps. Never sleep the front tab, a tab in a call (`in_call`) or a tab with unsaved typing (`has_unsaved_typing`). If a background tab's WebContent process dies, the tab sleeps; it does not reload.
- A slept tab must wake exactly where it was: saved address, signed in, same profile.
- Create helper windows and web views lazily and close them when idle. The ⌘K palette closes after 60 s, and suggestions live in one reused child window.
- Keep the caps on big buffers: inline downloads `MAX_INLINE_BYTES` (32 MB), previews `MAX_PREVIEW_BYTES` (200 MB), downloads list 60 items.

### Measure, do not guess
- On the Test app: `ZCLIENTS_SELFTEST=perf` (main-thread costs) and `ZCLIENTS_SELFTEST=memory`. Read the `PERF` log lines.
- Per-process memory: `footprint <pid>`. Tab-to-pid mapping: Help › Export Diagnostics (per-tab footprint) or the app's unified log.
- The hardened runtime blocks `sample` and debuggers. Time sections with `util::ms_since_start` instead.
- Simulate pressure without allocating: `memory_pressure -S -l warn` (or `critical`). Then confirm the log line `memory pressure N: keeping M tabs awake`.
- Release builds use fat LTO and `panic = "abort"`. A panic anywhere, including inside an AppKit callback, kills the app and every open tab. Never `unwrap()` anything that came from a page, a file, the network or the IPC.

---

## 9. Compatibility

### macOS, hardware, accessibility
- The minimum is **macOS 14.0** (`MACOSX_DEPLOYMENT_TARGET=14.0`, Tauri `minimumSystemVersion`). Every build is **universal**: check `lipo -archs` shows `x86_64 arm64`. Do not call an API newer than macOS 14 without a runtime check (`respondsToSelector:` or the OS version), and keep a working fallback.
- Private WebKit/AppKit selectors are limited to those in `docs/PRIVATE-API.md`. Each one is guarded with `respondsToSelector:` and fails closed or does nothing. A new one needs a row there with its fallback before it is used. WebKit changes with every macOS release: after a macOS update, re-run the `downloads`, `print`, `meet` and `security` self-tests.
- Replace a deprecated API only after measuring that behaviour is the same in the real app. The `activate()` change was checked by launching from Terminal before and after.
- Appearance: Light, Dark, any accent colour and "Larger Text" must all work. Fonts, sizes, colours and icons come only from `theme.rs`. The only exceptions are `NSColor::clearColor` (no colour) and `util::color` (a client's own chosen hex). Layer colours are re-resolved when the appearance changes, and text contrast stays at least 4.5:1.
- VoiceOver: every control has an accessible name, and tabs are an AXTabGroup (`ZCLIENTS_SELFTEST=a11y`). New controls need the same.
- Low Power Mode makes WebKit run animations at 30 fps. That is a macOS limit; do not chase it.

### WebKit, not Chrome
- ZClients uses WebKit, the same engine as Safari. Its user agent is WebKit's own plus exactly what Safari on this Mac appends (`application_name_for_user_agent`). **Never spoof Chrome**: Zoho and Google would then send code paths WebKit cannot run.
- Verified WebKit gaps: `requestIdleCallback`, `scheduler.postTask`, `navigator.userAgentData`, and web notifications (`Notification.requestPermission` is refused). Add a shim only after a page error is reproduced and traced to the missing API. The Analytics-panel "missing API" theory was wrong: the real cause was the first click.
- The rule for "works in Chrome, not in ZClients": try it in Safari with the same account.
  - It fails in Safari too: it is a WebKit limit. Record it in `docs/BACKLOG.md`.
  - It works in Safari: our delegate or policy refused it. Find the decision in the log (`refused <scheme>:<host>`, `blocked by Zoho profile policy`).

### Zoho data centres and hosts
- Support every data centre in `policy::ZOHO_DATA_CENTRES` (US, EU, IN, AU, JP, CA, SA, UK, CN, UAE, SG). Build per-centre host lists from it (`per_dc`, `dc_suffix`). Never hard-code `.zoho.com`: the launcher and suggestions use the client's own data centre.
- Before adding a host, check that it answers over HTTPS with a valid certificate, and note the date checked in a comment, as the existing lists do.
- Organisations' own domains for a Zoho app (a Desk portal on its own domain) are recognised by a DNS alias to `zohohost.<region>` (`policy::is_zoho_hosted` / `when_zoho_known`). The lookup runs off the main thread with a 1.5 s cap; an unknown host is not Zoho.
- Single sign-on: identity providers are allowed only as a chain started from `accounts.<dc>`. A bare regional app root goes to that centre's sign-in (`policy::regional_entry`).

### Data, versions and identity
- Every on-disk format must stay readable by the previous release, so rollback works (`clients.json`/`settings.json` mirrors, `db::choose`, `docs/MIGRATION.md`). Data from a newer release must fail safe in an older one (the recovery dialog), never wipe anything.
- Versions: 2.x in `Cargo.toml` (`version` + `[package.metadata.zclients] build`), 3.0 in `src-tauri/tauri.real.conf.json`. Every installed build gets a new patch version, so `backup/ZClients-<version>.app` rollbacks stay distinct.
- Builds for the real profiles keep the bundle id `com.zport.swift` and the "ZClients Local Signer" identity. Before installing, check that `codesign -d -r-` gives the same designated requirement as the installed app. A changed identity makes macOS ask again for the camera, microphone and Keychain.
- After an install, the first launch may show one Keychain "Always Allow" prompt for the vault key. The window can stay hidden until it is answered.

### Two hosts, one core
- The core reaches the window only through `src/shell.rs`. A feature must work in both the native 2.x host and the 3.0 Tauri host, or be host-specific through a `Shell` method. Intended differences are documented: the 3.0 window never opens the default browser and shows the "Blocked by Zoho Profile Policy" banner instead (decision D3).
- IPC types change only in `src-tauri/src/chrome.rs`. Commit the regenerated `ui/src/bindings`; `make bindings` fails when they are stale.

---

## 10. Page Functionality

Zoho pages must behave as they do in Safari: every click, key, popup, download, print and call works. To change web behaviour, find the WebKit delegate in `src/web.rs` and the decision in `src/policy.rs`. Change the **policy** (pure and unit-tested); do not special-case inside the delegate. Every new page behaviour gets a self-test fixture.

### Clicks and keys
- The first click on an inactive window must reach the page (`acceptsFirstMouse` YES). Without it, Zoho's side panels "did nothing".
- Every ⌘/⌃ shortcut goes to an https page first, except `web::app_reserved_shortcut`. Code editors (Deluge, CodeMirror, Ace, Monaco) own ⌘A ⌘Z ⇧⌘Z ⌘F ⌘G ⌘S ⌘D ⌘/ and the rest of `web::editor_owned_shortcut`.
- WKWebView swallows ⌘-keys and never hands unused ones back, so `ZWebView.performKeyEquivalent:` routes them deliberately. Control-A means select all (the owner's Windows habit). Never name an action `toggleSidebar:` (AppKit re-routes it).
- Meet keeps its own shortcuts (`web::forward_meet_shortcut`), and Meet tabs never duplicate.
- ⌘-click opens a background tab. `window.open` from a script takes its modifier keys from the last mouse-down, because WebKit drops them.
- Esc in the find bar closes find and never leaves full screen.
- Verify keys and clicks with **real input**: System Events keystrokes or posted CGEvents, sent to the Test app by PID while it is frontmost. Check `HIDIdleTime` first so you never type into the owner's work. Synthesized NSEvents are not proof.

### Windows and popups
- Script popups get a real web view, which keeps `window.opener` (sign-in and picker popups talk back through it). POST and `target=_blank` form popups get a real popup, never a new tab: a tab re-requests as GET, which broke WorkDrive zips.
- Popups from Zoho's own domains (`ZOHO_DOMAINS`) need no click. Other popups without a click are refused, then offered after the callback returns (`offer_blocked_popup`). Popups nest at most 2 deep and get fewer privileges.
- A tab or popup whose first load is a download closes itself afterwards. A blank popup that a script sends to `x-apple.systempreferences:` closes and opens System Settings (`close_blank_popup`).
- A window opened by a Zoho page that is not in front opens as a background tab (`zoho_source`).
- The Zoho sign-in page must never become a tab's saved address.

### Embedded widgets and frames
- Never cancel an embedded frame's navigation. CRM widgets (`*.zappsusercontent.*`) and Zoho's CDN, API and public hosts are trusted like Zoho, so a widget's `confirm()`, file upload and "open in new tab" work. Privileges (camera, autofill, the bridge) stay exact-origin.

### Downloads, PDFs, previews, printing
- A response a hidden frame cannot show is a download. Frame downloads are accepted only from Zoho hosts, risky file types ask first, files are quarantined, and names lose bidi/control characters. A cancelled or quit download leaves no partial file.
- PDFs, including CRM attachments sent as `Content-Disposition: attachment`, open as tabs from a private previews copy. The viewer's download button works through `_webView:saveDataToFile:…`.
- **Never defer `load_tab` in `view_for` to a later run-loop turn**: WebKit then leaves out the PDF viewer's controls.
- Pictures, video, audio and Office/CSV documents open as preview tabs. The kind comes from the bytes, not the name, and SVG is excluded. Documents are rendered by Quick Look off the main thread and shown with a no-script CSP.
- `window.print()` works through `_webView:printFrame:` and prints the frame that asked (a report iframe), not the whole tab.

### Calls (Google Meet, Zoho Meeting, Cliq)
- Camera, microphone and screen sharing are decided by `policy::decide(Capability::Camera | Microphone | ScreenCapture)` for exact call origins. Screen sharing goes through the macOS picker (private display-capture delegate).
- Only one Meet meeting at a time (`web::open_meeting`, `app::meet_locked`). A call keeps the display awake. Tabs in calls never sleep, and closing or quitting during a call asks first.
- Test with WebKit's mock devices (`ZCLIENTS_MOCK_MEDIA=1`, Test app only), never real ones.

### Sessions and sign-in
- Each profile's sign-in cookies are captured every 45 s and when leaving a client, and restored on launch. The first page waits for the restore, at most `HYDRATE_TIMEOUT_SECS` (4 s). Always pass a real completion handler to `WKHTTPCookieStore`.
- A saved login is filled only on `accounts.<dc>` sign-in pages, and the user presses Sign In.

### Errors and recovery
- A failed load shows the error screen with plain actions (Try Again, Close Tab, Open in Email, Dismiss), never a blank tab (`web::explain_blank`, `shell::show_load_error`).
- A page whose WebContent crashes twice within 60 s shows "This page stopped working" instead of reloading in a loop (`CRASH_LIMIT`).
- When the network comes back, tabs that failed or loaded during the outage reload.
- Page `alert`/`confirm`/`prompt` dialogs are sheets on the tab's window, with a burst limit and "Don't allow more dialogs".

---

## 11. Investigating a Report and Verifying a Fix

1. **Reproduce on the Test app** with a scratch `HOME`. If it needs a signed-in account, ask the owner. Never copy real profile data into a test without asking.
2. **Read the log**: `log show --last 30m --predicate 'subsystem == "com.zport.swift"'`. WebKit redacts URLs; the app logs `scheme:host` for refusals.
3. **Compare with Safari** (same WebKit) to separate WebKit limits from app bugs (section 9).
4. **Fix in pure code** (`policy.rs`, `model.rs`, `session.rs`, `db.rs`) with a unit test that fails before the fix. The delegate or UI only applies the decision.
5. **Prove it in the real app**: add or extend a `ZCLIENTS_SELFTEST` mode (fixture pages via `loadHTMLString` with a Zoho base URL) whose log lines print the observed value next to `(expected …)`. For the 3.0 host, extend `scripts/selftest-3.sh` (`make selftest-3`).
6. **Run the gates**: `make check`, the self-test modes the change touches, and the manual checklist items in `docs/TESTING.md`. Use real input where keys or clicks matter.
7. **Record** anything not reproduced, deferred, or found to be a WebKit or macOS limit in `docs/BACKLOG.md`, with the evidence.
8. **Ship only on the owner's word**: new patch version, build (`make app3` or `./build.sh`), compare the designated requirement, then `make install3` / `./build.sh` with ZClients quit. Rollback stays one `ditto backup/ZClients-<old>.app /Applications/ZClients.app` away.
