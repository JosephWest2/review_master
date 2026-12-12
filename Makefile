.PHONY: build test lint client notices

build: client
	cargo build --locked --workspace --release

test: client
	node --test client/tests/*.test.js
	cargo test --locked --workspace

lint: client
	cargo fmt --all --check
	cargo clippy --locked --workspace --all-targets -- -D warnings
	npm --prefix client run lint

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
