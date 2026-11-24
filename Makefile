# ZClients — one entry point for every part of the app (plan doc, section 8).
#
#   make check        every gate: native app (scripts/check.sh), 3.0 host, chrome, bindings
#   make native       the 2.x native app, installed (./build.sh; asks first)
#   make native-test  "ZClients Test" (native window)
#   make test-app     "ZClients 3 Test" (Tauri + SolidJS window), universal, ad-hoc signed
#   make selftest-3   run the 3.0 self-tests (chrome, isolation, isolation-check) on a scratch home
#   make dev          the 3.0 chrome with hot reload (Vite) — Test data only
#
# Later phases add: sidecar (Go, Phase 4), pdf (PDFium → WASM, Phase 3).

SHELL := /bin/bash
UI    := ui
HOST  := src-tauri
TAURI := $(UI)/node_modules/.bin/tauri
APP3  := $(HOST)/target/universal-apple-darwin/release/bundle/macos/ZClients 3 Test.app

.PHONY: check native native-test ui bindings host-check test-app selftest-3 dev clean-3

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

host-check: ui
	cd $(HOST) && cargo fmt --check && cargo clippy --locked -- -D warnings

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
