# Packaging & Distribution Architecture

Operational reference for ArtSCII's packaging targets, Nix flake layout, and
release pipelines.

## Packaging Targets

| Path | Purpose |
| --- | --- |
| `Makefile` (`srpm` target) | Entry point COPR uses for SCM builds |
| `packaging/fedora/artscii.spec` | Fedora/COPR RPM spec (`4ster-light/artscii`) |
| `packaging/fedora/Makefile` | Fetches `Source0` and builds the SRPM |
| `packaging/container/Containerfile` | Alpine 3.24 image with dynamic FFmpeg + ALSA, pushed to GHCR |
| `packaging/container/Containerfile.static` | Portable static musl Linux binary (FFmpeg linked in) |

## Fedora COPR

The spec builds from source with `--locked` (no vendoring or bundling), so the
COPR project keeps **"enable internet access during builds"** enabled for the
crates.io fetch. Rebuild an SRPM locally with:

```bash
make -C packaging/fedora srpm
```

Two COPR projects exist:

- `4ster-light/artscii` for stable `vX.Y.Z` tags (`fedora-44`, `fedora-45`, `rawhide`; `x86_64` and `aarch64`)
- `4ster-light/artscii-testing` for release candidates (`vX.Y.Z-rc.N`)

COPR re-runs `rpmbuild -bs` on the spec inside the uploaded SRPM (dropping
`--define` flags), so `.github/workflows/release.yml` rewrites `%global git_tag`
and `%global archive_name` to `v%{version}-rc.N` and sets `Release: 0.<N>`
(sorting below stable `1` while remaining upgradable across RCs). The COPR job
requires the `COPR_CONFIG` repository secret (contents of `~/.config/copr`).

## Static Linux Binaries & Containers

- **Release Linux binaries** (`artscii-linux-x86_64`, `artscii-linux-aarch64`)
  are fully static musl builds linked against an in-tree-only static FFmpeg
  (`--no-default-features --features video,static-ffmpeg`). Audio playback
  (`cpal`/ALSA) is omitted; MP4 audio passthrough works via FFmpeg, and MP4
  encoding falls back from H.264 to MPEG-4 Part 2 when no H.264 encoder is linked.
- Three cross-compilation variables are load-bearing for static musl builds:
  - `CARGO_TARGET_<TRIPLE>_LINKER=musl-gcc`
  - `BINDGEN_EXTRA_CLANG_ARGS_<triple>=-isystem /usr/include/*-linux-musl`
  - `PKG_CONFIG_ALLOW_CROSS=1` and `PKG_CONFIG_ALL_STATIC=1`
- **GHCR container (`packaging/container/Containerfile`)** builds on **Alpine 3.24**
  using `apk`'s dynamically linked `rust`/`cargo` (not `rust:alpine`, whose
  static-musl rustup cannot `dlopen` libclang for bindgen) with
  `LIBCLANG_PATH=/usr/lib/llvm22/lib`.

## Nix Flake Layout

`flake.nix` wires inputs (`nixpkgs`, `systems`, `flake-parts`, `import-tree`,
`crane`, `rust-overlay`) and imports modules under `nix/`:

| Path | Contributes |
| --- | --- |
| `nix/crane.nix` | Shared Crane build context (`artscii`, `artscii-web`, artifacts, `nixSource`) |
| `nix/utils/packages.nix` | `packages.{default,artscii,artscii-cli,artscii-web}` and `apps.*` |
| `nix/utils/checks.nix` | Offline checks: `artscii`, `cli-no-audio`, `cli-image-only`, `fmt`, `clippy`, `test`, `doc`, `web-clippy`, `web-test`, `web-build`, `nix-lint` |
| `nix/utils/devshell.nix` | `devShells.default` with Rust, FFmpeg, WASM, security, and lint tools |
| `nix/utils/formatter.nix` | `formatter` (`nixfmt-tree`) |
| `nix/modules/nixos.nix` | `nixosModules.default` (`programs.artscii.enable`) |
| `nix/modules/home-manager.nix` | `homeManagerModules.default` (`programs.artscii.enable`) |
| `nix/modules/overlay.nix` | `overlays.default` (`pkgs.artscii`) |

## Dependabot & `wasm-bindgen` Sync

`.github/dependabot.yml` tracks Cargo (weekly grouped minor/patch), GitHub
Actions (weekly grouped), and Nix flake inputs (monthly grouped).

- `crates/artscii-web/Cargo.toml` pins `wasm-bindgen = "=X.Y.Z"`. `nix/crane.nix`
  derives `pkgs.wasm-bindgen-cli_X_Y_Z` from that pin, and `checks.yml` rejects
  loose pins or hardcoded attributes. If a `wasm-bindgen` bump fails because
  nixpkgs lacks the matching CLI version, update `nixpkgs` first or hold the bump.
- `release.yml` and `packaging/container/` are release-time-only surfaces; review
  their Dependabot PRs carefully before merging.
