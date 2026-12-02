VERSION ?= $(shell sed -n 's/^version = "\([^"]*\)"$$/\1/p' Cargo.toml | head -n 1)
APPS ?= /Applications
INSTALLED = $(APPS)/Piron.app/Contents/MacOS/piron

install:
	cargo build --release --locked
	keychain="$$(scripts/local-identity.sh)" && \
		PIRON_SIGN_IDENTITY="Piron Local" PIRON_SIGN_KEYCHAIN="$$keychain" \
		scripts/bundle.sh target/release/piron $(VERSION) target
	-pkill -f "$(INSTALLED)"
	for _ in $$(seq 150); do pgrep -qf "$(INSTALLED)" || break; sleep 0.1; done
	mkdir -p $(APPS)
	rm -rf $(APPS)/Piron.app
	cp -R target/Piron.app $(APPS)/Piron.app
	open $(APPS)/Piron.app

test:
	cargo test --workspace --locked
	cd extensions && bun install --frozen-lockfile && bun run typecheck && bun test

# Development engines load the extensions from target/pi.
extensions:
	cd extensions && bun install --frozen-lockfile && bun run build $(CURDIR)/target/pi

engine: extensions
	PIRON_DIR=$(CURDIR)/target/dev cargo run --locked -- engine

app: extensions
	PIRON_DIR=$(CURDIR)/target/dev cargo run --locked

licenses:
	cargo about generate --workspace --fail about.hbs > THIRD_PARTY_LICENSES.md

.PHONY: install test extensions engine app licenses
