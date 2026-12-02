.PHONY: install install-local deps-update cargo-target-dir build typecheck lint fmt test check run version release release-tag release-push

PROJECT_NAME := $(notdir $(CURDIR))
CONSTRUCTION_SIDE := $(HOME)/construction_side
CARGO_TARGET_DIR := $(CONSTRUCTION_SIDE)/$(PROJECT_NAME)/target
export CARGO_TARGET_DIR

install:
	cargo fetch --locked

install-local:
	scripts/install.sh --source "$(CURDIR)"

deps-update:
	cargo update

cargo-target-dir:
	@mkdir -p "$(CARGO_TARGET_DIR)"

build: cargo-target-dir
	cargo build --release --locked

typecheck: cargo-target-dir
	cargo check --locked --all-targets

lint: cargo-target-dir
	cargo clippy --locked --all-targets -- -D warnings

fmt:
	cargo fmt --all

test: cargo-target-dir
	cargo test --locked --all-targets

check: cargo-target-dir
	cargo fmt --all -- --check
	cargo check --locked --all-targets
	cargo clippy --locked --all-targets -- -D warnings
	cargo test --locked --all-targets
	cargo build --release --locked

run: cargo-target-dir
	cargo run --locked --

version: cargo-target-dir
	cargo run --locked -- --version

release:
	scripts/release.sh

release-tag:
	@if [ -n "$$(git status --porcelain)" ]; then echo "ERROR: commit or stash changes before tagging."; exit 1; fi
	@version="$$(awk -F'"' '/^version = / { print $$2; exit }' Cargo.toml)"; \
	if [ -z "$$version" ]; then echo "ERROR: could not read version."; exit 1; fi; \
	if git rev-parse "v$$version" >/dev/null 2>&1; then echo "ERROR: tag v$$version already exists."; exit 1; fi; \
	git tag -a "v$$version" -m "v$$version"; \
	echo "Created tag v$$version"

release-push:
	@set -eu; \
	test "$$(git branch --show-current)" = main || { echo "Release push requires main" >&2; exit 1; }; \
	test -z "$$(git status --porcelain)" || { echo "Release push requires a clean checkout" >&2; exit 1; }; \
	version="$$(awk -F'"' '/^version = / { print $$2; exit }' Cargo.toml)"; \
	tag="refs/tags/v$$version"; \
	test "$$(git cat-file -t "$$tag")" = tag || { echo "Expected annotated $$tag" >&2; exit 1; }; \
	test "$$(git rev-parse "$$tag^{commit}")" = "$$(git rev-parse HEAD)" || { echo "$$tag must identify HEAD" >&2; exit 1; }; \
	git push --no-follow-tags origin refs/heads/main:refs/heads/main; \
	git push --no-follow-tags origin "$$tag:$$tag"
