.PHONY: build test lint client notices

build: client
	cargo build --locked --workspace --release

test: client
	cargo test --locked --workspace

lint: client
	cargo fmt --all --check
	cargo clippy --locked --workspace --all-targets -- -D warnings
	npm --prefix client run lint

client: client/node_modules/.installed
	npm --prefix client run build

client/node_modules/.installed: client/package.json client/package-lock.json
	npm --prefix client ci --no-audit --no-fund
	touch $@

notices: client/node_modules/.installed
	node scripts/notices.mjs > THIRD-PARTY-NOTICES.txt
