# The minimum supported Rust version, as a rustup toolchain name.
MSRV = $(shell sed -n 's/^rust-version = "\([0-9]*\.[0-9]*\)"$$/\1.0/p' Cargo.toml)

.PHONY: build release quick test lint lint-actions fmt check msrv coverage ci-tools clean install release-patch release-minor release-major

build:
	cargo build

release:
	cargo build --release

# Type-check the CLI and library without linking or running tests.
quick:
	cargo check --locked --bin vership

test:
	cargo test

lint:
	cargo fmt -- --check
	cargo clippy -- -D warnings

lint-actions:
	bash scripts/lint-actions.sh

fmt:
	cargo fmt

check: lint test

# Check that the crate builds on the declared minimum supported Rust version.
msrv:
	cargo +$(MSRV) check --locked --all-targets

# Write a Cobertura coverage report (cobertura.xml) for Codecov.
coverage:
	cargo tarpaulin --out xml

# Install the workflow linter at the version pinned in .mise.toml.
ci-tools:
	mise install github:jdx/jactionlint

clean:
	cargo clean

install: release
	cp target/release/vership ~/.local/bin/vership

release-patch:
	vership bump patch

release-minor:
	vership bump minor

release-major:
	vership bump major
