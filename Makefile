.PHONY: build test lint client notices parser-counts

build: client
	cargo build --locked --workspace --release

test: client
	node --test client/tests/*.test.js desktop/parts.test.mjs
	cargo test --locked --workspace

lint: client
	cargo fmt --all --check
	cargo clippy --locked --workspace --all-targets -- -D warnings
	npm --prefix client run lint
	client/node_modules/.bin/biome check --error-on-warnings --indent-style=space --line-width=100 desktop/*.mjs desktop/demo/*.mjs desktop/*.cjs crates/server/src/handoff.js scripts/parser-support-counts.mjs scripts/check-docs.mjs
	node scripts/parser-support-counts.mjs >/dev/null
	node scripts/check-docs.mjs

parser-counts:
	node scripts/parser-support-counts.mjs

client: client/dist/index.html

# Include directories so removing a source file also invalidates the build.
client/dist/index.html: client/node_modules/.installed client/index.html \
        $(wildcard client/*config.* client/tsconfig*.json client/.env*) \
        $(shell find client/src $(wildcard client/public) -print)
	npm --prefix client run build

client/node_modules/.installed: client/package.json client/package-lock.json
	npm --prefix client ci --no-audit --no-fund
	touch $@

notices: client/node_modules/.installed
	node scripts/notices.mjs > THIRD-PARTY-NOTICES.txt

.PHONY: desktop desktop-build desktop-test desktop-install
desktop/node_modules/.installed: desktop/package.json desktop/package-lock.json
	npm --prefix desktop ci --no-audit --no-fund
	node desktop/node_modules/electron/install.js
	touch $@

desktop-build: build notices desktop/node_modules/.installed
	node desktop/package.mjs

ifeq ($(shell uname -s),Darwin)
DESKTOP := desktop/dist/Review Master.app/Contents/MacOS/Electron
PREFIX ?= $(HOME)/Applications
else
DESKTOP := desktop/dist/lib/review-master/review-master
PREFIX ?= $(HOME)/.local
HEADLESS := xvfb-run -a --server-args="-screen 0 1600x1000x24 -nolisten tcp" env RVW_TEST_XVFB=1
endif

desktop: desktop-build
	"$(DESKTOP)"

desktop-install: build notices desktop/node_modules/.installed
	node desktop/package.mjs "$(PREFIX)"

# PART=1 or PART=2 runs one part. desktop/parts.mjs says what is in each.
desktop-test: export RVW_TEST_PART := $(PART)
desktop-test: build notices desktop/node_modules/.installed
	node --test desktop/notices.test.mjs
	$(HEADLESS) node --test desktop/test.mjs

.PHONY: acceptance
acceptance: export RVW_TEST_MAKE := $(MAKE)
acceptance: desktop/node_modules/.installed
	$(HEADLESS) node --test desktop/acceptance.mjs

# REHEARSE=1 goes through both workflows in the app and writes nothing.
.PHONY: demo
demo: export REHEARSE := $(REHEARSE)
demo:
	node desktop/demo/needs.mjs
	$(MAKE) --no-print-directory build desktop/node_modules/.installed
	node desktop/demo/make.mjs review
	node desktop/demo/make.mjs explore
