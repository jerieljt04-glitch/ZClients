# ZClients — one entry point for every part of the app (plan doc, section 8).
#
#   make check        every gate: native app (scripts/check.sh), 3.0 host, chrome, bindings
#   make native       the 2.x native app, installed (./build.sh; asks first)
#   make native-test  "ZClients Test" (native window)
#   make test-app     "ZClients 3 Test" (Tauri + SolidJS window), universal, ad-hoc signed
#   make selftest-3   run the 3.0 self-tests (chrome, isolation, isolation-check) on a scratch home
#   make dev          the 3.0 chrome with hot reload (Vite) — Test data only
#   make app3         3.0 for the REAL profiles (bundle id com.zport.swift), local identity; not installed
#   make install3     back up, then install app3's build over /Applications/ZClients.app (asks first)
#
# Later phases add: sidecar (Go, Phase 4), pdf (PDFium → WASM, Phase 3).

SHELL := /bin/bash
UI    := ui
HOST  := src-tauri
TAURI := $(UI)/node_modules/.bin/tauri
APP3  := $(HOST)/target/universal-apple-darwin/release/bundle/macos/ZClients 3 Test.app
REAL3 := $(HOST)/target/universal-apple-darwin/release/bundle/macos/ZClients.app
SIGN_IDENTITY := ZClients Local Signer
SIGN_KEYCHAIN := $(HOME)/Library/Keychains/zclients-codesign.keychain-db

.PHONY: check native native-test ui bindings host-check test-app selftest-3 dev clean-3 app3 install3

$(UI)/node_modules: $(UI)/package-lock.json
	cd $(UI) && npm ci --no-audit --no-fund
	touch $@

ui: $(UI)/node_modules
	cd $(UI) && npm run typecheck && npm run build

## Regenerate ui/src/bindings from the Rust IPC types; fail if they changed.
bindings:
	cd $(HOST) && cargo test --quiet
	git diff --exit-code -- $(UI)/src/bindings || { echo "ui/src/bindings was stale: commit the regenerated files"; exit 1; }
	test -z "$$(git ls-files --others --exclude-standard -- $(UI)/src/bindings)" || { echo "new files in ui/src/bindings: commit them"; exit 1; }

## The 3.0 host has its own lock file, so its dependencies get their own
## cargo-deny pass (advisories, licenses, bans, sources; deny.toml).
host-check: ui
	cd $(HOST) && cargo fmt --check && cargo clippy --locked --all-targets -- -D warnings
	cd $(HOST) && cargo deny --config ../deny.toml check

check: host-check bindings
	scripts/check.sh

native:
	./build.sh

native-test:
	./build.sh --test

## Universal (Apple Silicon + Intel). The bundle id is the Test one: it only
## ever opens "ZClients Test" data, never the real profiles.
test-app: ui
	cd $(HOST) && ../$(TAURI) build --target universal-apple-darwin --bundles app
	codesign --force --sign - --identifier com.zport.swift.test --options runtime \
	  --entitlements ZClients.entitlements "$(APP3)"
	codesign --verify --strict "$(APP3)" && lipo -archs "$(APP3)/Contents/MacOS/zclients-tauri"

selftest-3: test-app
	scripts/selftest-3.sh

dev: $(UI)/node_modules
	cd $(HOST) && ../$(TAURI) dev

clean-3:
	rm -rf $(UI)/dist $(HOST)/target

## 3.0 with the real bundle id: it opens the real profiles, so it is signed
## with the same local identity as 2.x (camera grants, Keychain vault).
app3: ui
	cd $(HOST) && ../$(TAURI) build --target universal-apple-darwin --bundles app --config tauri.real.conf.json
	xattr -cr "$(REAL3)"
	codesign --force --options runtime --timestamp=none --identifier com.zport.swift \
	  --entitlements ZClients.entitlements --keychain "$(SIGN_KEYCHAIN)" --sign "$(SIGN_IDENTITY)" "$(REAL3)"
	scripts/verify-signature.sh "$(REAL3)" com.zport.swift
	@echo "Built $(REAL3) (not installed). Install with: make install3"

## Keeps the installed app and the profile files, then installs (asks first).
install3:
	@test -d "$(REAL3)" || { echo "build it first: make app3"; exit 1; }
	@! pgrep -x ZClients >/dev/null || { echo "ZClients is running: quit it (⌘Q) first"; exit 1; }
	@read -r -p "Replace /Applications/ZClients.app with 3.0? [y/N] " a; [[ "$$a" =~ ^[Yy]$$ ]] || { echo "Not installed."; exit 1; }
	@OLD=$$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" /Applications/ZClients.app/Contents/Info.plist 2>/dev/null || echo unknown); \
	  mkdir -p backup; [ -d "backup/ZClients-$$OLD.app" ] || ditto /Applications/ZClients.app "backup/ZClients-$$OLD.app"; \
	  D="backup/data-before-3.0-$$(date +%Y%m%d-%H%M%S)"; mkdir -p "$$D"; chmod 700 "$$D"; \
	  cp -p "$(HOME)/Library/Application Support/ZPortSwift/"{clients.json,settings.json,zclients.sqlite3} "$$D/" 2>/dev/null; \
	  echo "Kept backup/ZClients-$$OLD.app and $$D"
	rm -rf /Applications/ZClients.app
	ditto --norsrc "$(REAL3)" /Applications/ZClients.app
	scripts/verify-signature.sh /Applications/ZClients.app com.zport.swift
	@echo "Installed 3.0. Back to 2.x: quit, then ditto backup/ZClients-<version>.app /Applications/ZClients.app"
