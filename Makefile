TARGET ?= $(shell rustc -vV | sed -n 's/^host: //p')
VERSION := $(shell sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml)
BINARY = target/$(TARGET)/release/declutter
PACKAGE = declutter-$(VERSION)-$(TARGET)

.DEFAULT_GOAL := cli-build

# Keep existing commands working.
.PHONY: build install package test release check-release
build: cli-build
install: cli-install
package: cli-package
test: cli-test
release: macos-release
check-release: macos-check-release

.PHONY: cli-build cli-install cli-package cli-test
cli-build:
	cargo build --locked --release --target-dir target --target "$(TARGET)" --bin declutter

cli-install: cli-build
	./scripts/install.sh "$(BINARY)"

cli-package: cli-build
	@mkdir -p dist
	@set -eu; stage=$$(mktemp -d "dist/.stage.XXXXXX"); \
	trap 'rm -rf "$$stage"' EXIT; \
	mkdir "$$stage/$(PACKAGE)"; \
	cp "$(BINARY)" scripts/install.sh README.md LICENSE "$$stage/$(PACKAGE)/"; \
	tar -czf "$$stage/archive.tar.gz" -C "$$stage" "$(PACKAGE)"; \
	mv "$$stage/archive.tar.gz" "dist/$(PACKAGE).tar.gz"; \
	echo "dist/$(PACKAGE).tar.gz"

cli-test:
	cargo test --locked

-include release.env

.PHONY: macos-build macos-run macos-test macos-release macos-check-release
macos-build:
	$(MAKE) -C macos app

macos-run:
	$(MAKE) -C macos run

macos-test:
	$(MAKE) -C macos test

macos-release:
	python3 scripts/release.py --identity "$(SIGN_IDENTITY)" --profile "$(NOTARY_PROFILE)"

macos-check-release:
	python3 scripts/check_release_publication.py

.PHONY: help
help:
	@printf '%s\n' \
		'Terminal CLI (macOS and Linux)' \
		'  make cli-build            Build the executable (default)' \
		'  make cli-install          Install to ~/.local/bin by default' \
		'  make cli-test             Run Rust tests' \
		'  make cli-package          Create a .tar.gz archive in dist/' \
		'' \
		'Native macOS app (Apple Silicon)' \
		'  make macos-build          Build macos/build/Declutter.app' \
		'  make macos-run            Build and launch the app' \
		'  make macos-test           Run native tests' \
		'  make macos-check-release  Test local release file replacement' \
		'  make macos-release        Sign and notarize web-page/Declutter.dmg' \
		'' \
		'Aliases: build, install, test and package target the CLI.' \
		'         release and check-release target the macOS app.'
