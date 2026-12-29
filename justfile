# Single command surface for ArtSCII development and verification.
# Run inside `nix develop` (or via `nix develop -c just <recipe>`).

set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

# Run the core local Rust quality gates (fmt, lint, doc, test)
check: fmt lint doc test

# Check Rust formatting across the workspace
fmt:
    cargo fmt --all --check

# Format Rust and Nix files in-place
fmt-fix:
    cargo fmt --all
    nix fmt

# Run Clippy across native crates, CLI feature matrix, and WASM web crate
lint:
    cargo clippy --workspace --exclude artscii-web --all-targets -- -D warnings
    cargo check -p artscii-cli --no-default-features --all-targets
    cargo check -p artscii-cli --no-default-features --features video --all-targets
    cargo clippy -p artscii-web --target wasm32-unknown-unknown --all-targets -- -D warnings

# Run all workspace unit tests, doctests, and pure-Rust web unit tests
test:
    cargo test --workspace --exclude artscii-web
    cargo test -p artscii-web

# Build rustdoc with warnings denied (no transitive dependency docs)
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --exclude artscii-web --no-deps

# Verify supply-chain policy (advisories, licenses, bans, sources)
deny:
    cargo deny check

# Audit Cargo.lock against RustSec
audit:
    cargo audit

# Verify declared MSRV (1.88) on pure-Rust, image-only CLI, and WASM crates
msrv:
    cargo +1.88 check --locked -p artscii-core -p artscii-img --all-targets
    cargo +1.88 check --locked -p artscii-cli --no-default-features --all-targets
    cargo +1.88 check --locked -p artscii-web --target wasm32-unknown-unknown --all-targets

# Run deterministic conversion and dithering benchmarks
bench *ARGS:
    cargo bench -p artscii-img --bench conversion -- {{ARGS}}

# Lint Markdown documentation
lint-md:
    markdownlint-cli2 '**/*.md' '#target' '#crates/artscii-web/dist'

# Lint GitHub Actions workflow files
lint-actions:
    actionlint

# Check Nix formatting, statix, and deadnix
lint-nix:
    nixfmt --check flake.nix $(find nix -name '*.nix' | sort)
    statix check .
    deadnix --fail flake.nix nix

# Lint workflows, Markdown, and Nix files
lint-repo: lint-actions lint-md lint-nix

# Run the full offline Nix flake check suite (matches CI `nix-check`)
nix-check:
    nix flake check --keep-going --no-update-lock-file -L

# Run Trunk development server for artscii-web
web-serve:
    cd crates/artscii-web && trunk serve --open

# Build the static WASM site via Nix
web-build:
    nix build .#artscii-web
