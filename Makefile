.PHONY: setup build test fmt lint

# Activate tracked git hooks (run once per clone)
setup:
	git config core.hooksPath .githooks

build:
	cargo build --release

test:
	cargo test

fmt:
	cargo fmt --all

lint:
	cargo fmt --all -- --check
	cargo clippy --all-targets --all-features -- -D warnings
