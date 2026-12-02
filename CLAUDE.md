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
