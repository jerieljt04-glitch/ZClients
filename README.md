# ZClients (Rust)

One Mac app for many signed-in Zoho profiles. Native AppKit + WebKit, driven
from Rust through the `objc2` bindings — no web view is spent on the app's own
interface.

## Download

Mac builds are on the repository's [Releases](../../releases) page (macOS 14+,
Apple Silicon and Intel); install steps are in each release's notes. Releases
are made by `.github/workflows/release.yml` from version tags — see
`docs/RELEASE.md`.

## Build

```sh
scripts/check.sh        # every CI gate: fmt, clippy -D warnings, tests, property
                        # tests, cargo-audit, cargo-deny, universal build, Miri
./build.sh --test       # "ZClients Test": separate bundle id and data, ad-hoc signed
./build.sh              # test, build universal, sign (local identity), ask, install
./build.sh --no-install # build and sign into .build/
cargo test              # 144 unit, migration, failure-injection and property tests
```

The version lives only in `Cargo.toml` (`version` + `[package.metadata.zclients]
build`). Local builds sign with the "ZClients Local Signer" identity made once per Mac by
`scripts/setup-signing-identity.sh`, so macOS treats every build as the
same app (camera/mic grants, Keychain access). `build.sh` never unlocks a
keychain: unlock it yourself if codesign asks. Production releases (Developer
ID, notarized) are `scripts/release.sh` — see `docs/RELEASE.md`.

More: `docs/SECURITY-PLAN.md` (threat model), `docs/MIGRATION.md` (data
formats, rollback), `docs/TESTING.md` (self-tests, manual checklist, VoiceOver
script), `docs/PRIVATE-API.md`.

## ZClients 3.0 window (in progress, Test app only)

The core is a library (`src/lib.rs`, crate `zclients`) that reaches its window
only through `src/shell.rs`. Two hosts use it: the native AppKit app
(`src/main.rs` + `ui.rs`, what ships today) and the 3.0 Tauri v2 app
(`src-tauri/`) whose chrome is SolidJS + Tailwind (`ui/`). Pages stay the
core's native WebKit views in both, so profile isolation and every policy rule
are shared.

```sh
make check        # native gate (scripts/check.sh) + 3.0 host clippy + chrome typecheck + IPC bindings
make test-app     # "ZClients 3 Test" (universal, ad-hoc signed, bundle id com.zport.swift.test)
make selftest-3   # chrome walkthrough, isolation (cookie/localStorage/IndexedDB), isolation after relaunch
```

IPC types are generated from `src-tauri/src/chrome.rs` into `ui/src/bindings`
(ts-rs); `make bindings` fails if they are stale. The 3.0 window never opens
the default browser: a non-Zoho site in a client shows the "Blocked by Zoho
Profile Policy" banner with Open in Email (`shell::blocked`).

## Self-tests (test build only)

Run the test app with its own home so nothing real is touched:
`HOME=/tmp/zc ZCLIENTS_SELFTEST=<mode> ".build/ZClients Test.app/Contents/MacOS/ZClients"`

- `downloads`: PDF popups become tabs, hidden-frame and popup zips download,
  downloaded PDFs and pictures open as tabs (an SVG stays a file), the PDF
  viewer's download button saves.
- `perf`: launch time, tab strip/toolbar cost, tab switches and saves with 12
  tabs open (main-thread milliseconds).
- `input`: ⌘A / Control+A in a text box and on the page, ⌘-click on a plain
  link and on a link a page script opens (background tabs). Add
  `ZCLIENTS_REAL_KEYS=1` and send the keys with System Events, because
  synthesized key events do not behave like a real keyboard here.
- `find`: logs the find bar and window (full screen, minimized) state twice a
  second while ⌘F / typing / Esc are sent with System Events
  (`ZCLIENTS_FULLSCREEN=1` starts in full screen).
- `meet`: with `ZCLIENTS_MOCK_MEDIA=1` (WebKit's fake camera, microphone and
  screens; add `ZCLIENTS_MOCK_PROMPT=1` to keep the app's permission code in
  the loop) a WebRTC call is measured in front, behind another tab and
  minimized (video frames / audio packets per second), then screen sharing;
  ⌘D is sent with System Events on a Zoho page and on a Meet page.
- `security`, `a11y`, `address2`: the 1.5 hardening, accessibility tree and
  address-bar rules (see `docs/TESTING.md`). `ZCLIENTS_ALERTS=accept|decline`
  answers the app's questions unattended.
- `search` (2.1): the Google Search workspace opens Zoho pages in place,
  blocks every other website, and sends Meet to a client.
- `stability` (2.0): quit/close confirmations, partial-download cleanup, the
  crash-loop guard and download-menu keys (see `docs/TESTING.md`).
- `parity` (2.3): a sliding panel, transitions, keyframes, Web Animations,
  rAF and the first click on an inactive window behave as in Chrome (see
  `docs/TESTING.md`).
- `print` (2.3): `window.print()` from a page and from an iframe opens the
  Print panel.
- `window` (2.3.1): the close button hides the window; alerts and the Dock
  icon bring it back.
- `memory`: with `ZCLIENTS_IDLE_SECS=6`, four tabs are shown once and Memory
  Saver should leave only the front tab awake (measure the WebContent
  processes with `footprint`).

## Layout

| File | What it does |
|---|---|
| `main.rs` | App delegate: launch, background, Dock-icon reopen, quit (asks first during a download or call); closing the window only hides it |
| `app.rs` | The hub: profile store, saving, every user command |
| `model.rs` | Clients, tabs, sorting, each client's data centre; reads/writes the Swift-compatible `clients.json` |
| `policy.rs` | Which URLs load (the Google Search workspace: Google Search and Zoho in place, Meet to a client, nothing else — `search_route`); one `decide(Capability, Request)` for camera, mic, screen, autofill, bridge, downloads, file chooser, deep links, popups — by exact origin; per-data-centre host lists; SSO identity-provider steps |
| `db.rs` | The SQLite store (`db/migrations/*.sql`): profiles, tabs, settings, bookmarks, recent files, per-profile domain rules; which source wins at launch (`choose`) |
| `settings.rs` | settings.json: per-site download permission, zoom, keyboard choices, appearance (light/dark/system), developer mode |
| `preview.rs` | File previews (PDF, pictures, video, audio): kind from the bytes, name must match, size, no links; private per-preview folders |
| `cleanup.rs` | Profile deletion as a persisted, verified, retryable job |
| `privacy.rs` | Settings & Privacy window (⌘,) and redacted diagnostics export |
| `web.rs` | Web views, data stores, sleeping tabs, navigation/UI delegates, page dialogs (sheets), crash guard, popups, network watch |
| `session.rs` | "Keep me signed in": bounded per-profile retention, logout-aware backups |
| `keychain.rs` | AES-GCM vault (format 2, bound to app/kind/profile), one Keychain key |
| `tabstate.rs` | Each tab's exact place (history + scroll) across quits |
| `scripts.rs` | Isolated-world scripts: right-click downloads, sign-in helper |
| `downloads.rs` | Downloads to ~/Downloads (by stable key, with sizes, Dock badge, notification); PDFs a page opens in a window become tabs |
| `ui.rs` | Window, sidebar, toolbar, tab strip, launcher, sheets, menus, error and empty screens |
| `theme.rs` | The only source of fonts (AppKit text styles), sizes (4-pt grid), icon weights and colours for the chrome |
| `switcher.rs` | Switch to Client… (⇧⌘O): searchable list of clients |
| `picker.rs` | The new-tab page: searchable list of Zoho apps |
| `suggest.rs` | Address bar: Zoho app names (in the client's data centre) and Google search |
| `util.rs` | Timers (common run-loop modes), ordered background writes, atomic files, logging (ring buffer + unified log) |

## Data

`~/Library/Application Support/ZPortSwift/` — `zclients.sqlite3` (profiles,
tabs, settings, bookmarks, recent files; since 2.7.0), `clients.json` (+ `.bak`)
and `settings.json` (kept as mirrors of the store so older versions still open
the data), `cleanup.json`, `TabState/`, `Vault/` (sealed),
`PDF Previews/` (one private folder per preview). Per-profile WebKit stores live in
`~/Library/WebKit/com.zport.swift/WebsiteDataStore/<client UUID>`.

## Going back to an earlier version

The old app copies in `backup/` were deleted on 2026-11-02 at the owner's
request (the earlier versions were less reliable). Every release is still
tagged in git, so an older version can be rebuilt if it is ever needed:
quit ZClients, then `git checkout v2.5.0 && ./build.sh` (any `vX.Y.Z` tag),
and `git checkout master` afterwards. Profiles, tabs and saved logins carry
over between versions. `./build.sh` keeps the app it replaces in `backup/`
again from the next install on.
