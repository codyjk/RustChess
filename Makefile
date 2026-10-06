.PHONY: help setup install build dev test nextest perft deps bench fmt fmt-check clippy clean clean-cache watch play benchmark-alpha-beta profile lint pre-commit ci info

# Build for the CPU of this machine. CI sets NATIVE_FLAGS to empty, because a cached
# native binary can fail on a runner with a different CPU.
NATIVE_FLAGS := RUSTFLAGS="-C target-cpu=native"

# Cargo tools that `make setup` installs.
CARGO_TOOLS := samply cargo-nextest cargo-machete cargo-deny

# Expected perft result at depth 5. Use it to check that move generation is correct.
PERFT_DEPTH_5 := 129421093

.DEFAULT_GOAL := install

setup: ## Install the pinned toolchain, the cargo tools, and the git hook
	rustup toolchain install
	@if command -v cargo-binstall >/dev/null 2>&1; then \
		cargo binstall --no-confirm --locked --disable-strategies quick-install $(CARGO_TOOLS); \
	else \
		cargo install --locked $(CARGO_TOOLS); \
	fi
	git config core.hooksPath .githooks

install: ## Build with native CPU optimizations and install to ~/.cargo/bin
	$(NATIVE_FLAGS) cargo install --path . --locked
	@which chess

build: ## Build release with native CPU optimizations (no install)
	$(NATIVE_FLAGS) cargo build --release

dev: ## Build development version
	cargo build

test: ## Run all tests
	cargo test

nextest: ## Run all tests with cargo-nextest (does not run doc tests)
	cargo nextest run

perft: ## Check the perft count at depth 5
	@$(NATIVE_FLAGS) cargo run --release --quiet -- count-positions --depth 5 | tail -n 1 \
		| grep "total positions: $(PERFT_DEPTH_5)," \
		|| (echo "perft failed: expected $(PERFT_DEPTH_5) positions at depth 5 (build error, panic, or wrong count)" >&2; exit 1)

deps: ## Check for unused dependencies, advisories, licenses, and sources
	cargo machete
	cargo deny check

bench: ## Run benchmarks
	cargo bench

fmt: ## Format code in all packages (chess, common, precompile)
	cargo fmt --all

fmt-check: ## Check formatting in all packages
	cargo fmt --all -- --check

clippy: ## Run clippy on the library, binaries, and tests
	cargo clippy --lib --bins --tests -- -D warnings

lint: fmt-check clippy ## Run format check and clippy

clean: ## Clean build artifacts
	cargo clean

clean-cache: ## Clear precompiled caches (opening book, zobrist, magic tables)
	@echo "Clearing build cache to force regeneration of precompiled tables..."
	cargo clean
	@echo "Cache cleared. Next build will regenerate all tables."

watch: install ## Watch engine play itself
	chess watch --depth 4

play: install ## Play against engine
	chess play --color white --depth 4

benchmark-alpha-beta: install ## Run alpha-beta benchmark
	chess benchmark-alpha-beta --depth 4

profile: build ## Profile perft at depth 6 with samply (opens the Firefox Profiler)
	samply record ./target/release/chess count-positions --depth 6

pre-commit: lint test ## Run pre-commit checks

ci: lint deps test perft ## Run CI checks

info: ## Show installed binary info
	@which chess
	@du -h $$(which chess)

help: ## Show this help
	@grep -E '^[a-zA-Z_-]+:.*?## .*$$' $(MAKEFILE_LIST) | sort | awk 'BEGIN {FS = ":.*?## "}; {printf "  \033[36m%-20s\033[0m %s\n", $$1, $$2}'
