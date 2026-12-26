.PHONY: build release test lint lint-actions fmt check coverage ci-tools clean install release-patch release-minor release-major

build:
	cargo build

release:
	cargo build --release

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
