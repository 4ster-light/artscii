# AGENTS.md

Contract for AI coding agents working on the ArtSCII repository.

## Build Environment

**Prefix every `cargo`, `trunk`, or `just` command with `nix develop -c`** (or
work inside `nix develop`). The flake provides the pinned Rust toolchain
(`rust-toolchain.toml`), FFmpeg, ALSA, libclang, Trunk, `wasm-bindgen-cli`,
`cargo-deny`, `cargo-audit`, `just`, `nixfmt`, `statix`, `deadnix`, `actionlint`,
and `markdownlint-cli2`.

- `nix flake check` only sees **git-tracked** files; run `git add` on new files
  before invoking Nix.
- `rust-version` (MSRV) is **1.88**; edition is **2024** across all crates.
  Metadata (`version`, `edition`, `rust-version`, `authors`, `license`,
  `repository`, `publish`) is single-sourced from `[workspace.package]` in root
  `Cargo.toml` and read directly by `nix/crane.nix`.

## Workspace Crate Graph

| Crate | Type | Role & Key Boundaries |
| --- | --- | --- |
| `artscii-core` | lib | Shared `ConvertConfig`, `DitheringStrategy`, `ArtsciiError`, `fs` (atomic writes + `PathPolicy`). No `clap` or I/O framework deps. |
| `artscii-img` | lib | Bounded image loading (`ImageLimits`), ASCII conversion, `to_plain_text`, `to_ansi`, `to_html_fragment`, `to_html`. |
| `artscii-video` | lib | FFmpeg decode/encode, `ArtsciiVideoError` (`thiserror`, never `anyhow`), `VideoLimits`, optional `audio` (`cpal`) and `static-ffmpeg` features. |
| `artscii-cli` | bin | CLI binary named `artscii`; owns `clap` (`DitheringArg`) and `anyhow`. Features: `video` + `audio` (default), `static-ffmpeg`. |
| `artscii-web` | WASM | Leptos CSR SPA built with Trunk (`wasm32-unknown-unknown`); enforces client-side upload/decode limits. |

## Rust Safety, Lint & Security Rules

- Root `Cargo.toml` enforces `[workspace.lints]`: `unsafe_code = "deny"`,
  `missing_docs = "deny"`, `missing_debug_implementations = "warn"`, and Clippy
  `unwrap_used`, `expect_used`, `panic`, `undocumented_unsafe_blocks`,
  `dbg_macro`, `todo`, `unimplemented` = `"deny"`.
- Isolate unavoidable FFI `unsafe` into a minimal wrapper with
  `#[allow(unsafe_code)]`, null/bounds checks, and a `// SAFETY:` comment.
- All file writes must use `artscii_core::fs` (`write_file_atomic`,
  `TempOutputFile`, or `ReservedTempPath` with `create_new(true)` + atomic rename).
- Enforce `ImageLimits` / `VideoLimits` and checked arithmetic on all untrusted
  inputs; never allocate directly from unchecked dimensions or unbounded queues.
- Keep `deny.toml` green (`cargo deny check` and `cargo audit`). Document any
  justified transitive advisory ignore.

## Verification Commands

Run locally before opening or updating a PR (all available via `justfile`):

```bash
nix develop -c just check      # fmt, lint (native + wasm), doc, test (workspace + web)
nix develop -c just deny       # cargo deny check
nix develop -c just audit      # cargo audit
nix develop -c just lint-repo  # actionlint + markdownlint-cli2
nix flake check --keep-going   # full offline flake gate (includes nix-lint)
```

## Workflow & Gotchas

- Never commit non-trivial changes directly to `main`; branch as
  `<label>/<kebab-title>` and open a PR with a Conventional Commit title.
- Keep `[workspace.package] version` in `Cargo.toml` and `Version:` in
  `packaging/fedora/artscii.spec` in lockstep; CI and `release.yml` enforce it.
- Keep `wasm-bindgen = "=X.Y.Z"` pinned exactly in `crates/artscii-web/Cargo.toml`;
  `nix/crane.nix` derives `wasm-bindgen-cli_X_Y_Z` from it.
- Never move or delete stable (`vX.Y.Z`) tags or force-push `main`.
- Cargo prints a future-incompatibility warning for transitive
  `proc-macro-error2 v2.0.1` (from Leptos); upstream is archived and compile-time only.
- See `docs/packaging.md`, `docs/benchmarks.md`, `CONTRIBUTING.md`, and
  `SECURITY.md` for packaging, COPR, container, release, and threat-model details.
