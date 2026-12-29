# Contributing to ✰ArtSCII✰

## Quick start

```bash
git clone git@github.com:4ster-light/artscii.git
cd artscii
nix develop          # pinned toolchain + ffmpeg, ALSA, clang, trunk, just, ...
just check           # fmt + clippy (native & wasm) + doc + tests
nix flake check      # full offline flake gate (includes nix-lint)
```

## How the repository fits together

```mermaid
graph TD
    core["artscii-core<br/>config, errors, dithering"]
    img["artscii-img<br/>image decode + ASCII"]
    video["artscii-video<br/>video decode + encode"]
    cli["artscii-cli<br/>binary: artscii"]
    web["artscii-web<br/>Leptos CSR / WASM"]
    ffmpeg["ffmpeg-next<br/>codec, format, swscale, swresample"]
    cpal["cpal<br/>optional audio feature"]

    img --> core
    video --> core
    video --> img
    cli --> img
    cli -. "optional video" .-> video
    web --> core
    web --> img
    video --> ffmpeg
    video -. "audio" .-> cpal
```

Everything shares one `Cargo.toml` workspace, one `Cargo.lock`, one pinned
`rust-toolchain.toml`, and one `[workspace.package]` version. The crates are
versioned and released together; do not split them across branches.

Distribution surface:

```mermaid
flowchart TD
    tag["git tag vX.Y.Z / vX.Y.Z-rc.N"] --> verify["verify<br/>tag matches workspace version"]
    verify --> bins["build<br/>Linux, macOS, Windows binaries"]
    verify --> image["container<br/>amd64 + arm64"]
    verify --> copr["copr<br/>SRPM, six chroots"]
    bins --> release["GitHub release<br/>assets + SHA256SUMS.txt"]
    image --> manifest["multi-arch manifest"]
    manifest --> ghcr["ghcr.io/4ster-light/artscii"]
    copr -->|"stable tag"| stable["COPR 4ster-light/artscii"]
    copr -->|"rc tag"| testing["COPR 4ster-light/artscii-testing"]
    release --> users["install.sh / cargo binstall / manual download"]
```

## Development workflow

### Branches

`main` is the integration branch: work on a topic branch and open a pull
request instead of pushing directly. Direct pushes to `main` are acceptable
for minor, inconsequential changes, but that should not become the norm.

Name branches `<label>/<title>` using the same labels as conventional commits,
with a short kebab-case title:

- `feat/dithering-presets`
- `fix/gif-loop`
- `docs/branch-workflow`
- `chore/nix-update`

Common labels are `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`,
`ci`, `chore`, `style`, `revert` and `packaging`. Dependabot branches keep
their generated names.

| Branch                    | Purpose                                         | Lifetime               |
| ------------------------- | ----------------------------------------------- | ---------------------- |
| `main`                    | Always releasable. Everything merges here.      | forever                |
| `feat/<title>`            | New behaviour                                   | hours to days          |
| `fix/<title>`             | Bug fixes                                       | hours to days          |
| `packaging/<title>`       | Spec, Containerfile, workflows, `install.sh`    | hours to days          |
| `chore/<title>`           | Lockfile, toolchain, docs, tooling              | hours to days          |
| `release/<major>.<minor>` | Stabilisation of one minor (RC fixes, hotfixes) | RC.1 until X.Y.0 ships |

- Branch from `main`, keep the branch short, delete it after merging.
- Cut `release/<major>.<minor>` only when you actually need it: while RC fixes
  and next-minor work overlap, or when a shipped version needs a hotfix.
  Tagging RCs from `main` is fine before that.
- Merge `release/<major>.<minor>` back into `main` after the final tag.

### Commits

Use [Conventional Commits](https://www.conventionalcommits.org/) with the same
scopes the history already uses: `feat(video):`, `fix(cli):`, `ci(release):`,
`build(nix):`, `docs:`, `chore(release):`. One logical change per commit; keep
lockfile bumps and formatting sweeps in their own commits so `git bisect` stays
useful.

### Pull requests

Open pull requests against `main` with a conventional-commit title; the squash
merge takes the title as the commit message.

`main` is protected:

- the required checks (`nix-check`, `MSRV (1.88)`,
  `Cross-platform (macos-latest)`, `Cross-platform (windows-latest)`, and
  `Lint workflows and Markdown`) must pass
- history must stay linear, so only squash merges are enabled and the head
  branch is deleted automatically
- force pushes and deletions are blocked
- admins are exempt, so the maintainer can still push release chores directly,
  but anything non-trivial should go through a PR so the diff and the CI result
  are on record
- `strict` mode is off: you do not have to rebase onto `main` before merging

CI runs on pull requests and merge queue entries (plus manual dispatch); it
intentionally does not run on every push to `main`, so merging a validated PR
does not duplicate the gate. If you do push directly to `main`, run
`nix flake check` locally first.

### What CI enforces

| Check | Where | Covers |
| --- | --- | --- |
| `nix-check` | `.github/workflows/checks.yml` | `nix flake check` (`fmt`, `clippy`, `test`, `doc --no-deps`, `cli-no-audio`, `cli-image-only`, `artscii`, `web-clippy`, `web-test`, `web-build`, `nix-lint`), packaging version guard, `wasm-bindgen` pin guard |
| `msrv` | `.github/workflows/checks.yml` | Declared `rust-version` (`1.88`) compatibility on pure-Rust, image-only CLI, and WASM crates |
| `cross-platform` | `.github/workflows/checks.yml` | `macos-latest` and `windows-latest` unit tests |
| `lint-repo` | `.github/workflows/checks.yml` | `actionlint` and `markdownlint-cli2` |
| `cargo-deny` & `cargo-audit` | `.github/workflows/security.yml` | License, ban, source, and RustSec advisory checks (PR + weekly) |
| tag & spec guard | `.github/workflows/release.yml` | Pushed tag and `artscii.spec` match `[workspace.package]` |

Run `just check`, `just deny`, `just audit`, `just lint-repo`, and
`nix flake check --keep-going` locally before opening or updating a PR.

## Releases

The version lives in exactly two places and CI keeps them in sync:

- `[workspace.package] version` in the root `Cargo.toml` (single source for all
  five crates and for the Nix builds)
- `Version:` in `packaging/fedora/artscii.spec`

To prepare a release:

1. Bump both versions, move the spec `%changelog` entry, commit as
   `chore(release): prepare X.Y.Z`.
2. Verify `just check`, `just deny`, `just audit`, and `nix flake check --keep-going`.
3. Push `main`, then tag. The tag must match the workspace version:
   `vX.Y.Z` for a release, `vX.Y.Z-rc.N` for a candidate.
4. Once `.github/workflows/release.yml` finishes publishing the GitHub Release
   (with `generate_release_notes: true` and `SHA256SUMS.txt`), prepend curated
   release highlights (including any breaking changes and install notes) on top
   of GitHub's generated changelog.

What each tag produces:

| Tag | GitHub release | GHCR | COPR |
| --- | --- | --- | --- |
| `vX.Y.Z` | published as latest | `:X.Y.Z` and `:latest` | `4ster-light/artscii` (stable) |
| `vX.Y.Z-rc.N` | flagged pre-release, not "latest" | `:X.Y.Z-rc.N` only | `4ster-light/artscii-testing` |

Release candidates build from a generated spec: COPR re-runs `rpmbuild -bs` on
the spec inside the uploaded SRPM, so the workflow rewrites the source tag to
`vX.Y.Z-rc.N` and the RPM release to `0.N` (which sorts below the stable `1`).
You do not have to do anything manually; just tag.

Hotfix after a release: branch `fix/<slug>` from the release tag, merge into
`release/X.Y`, tag `vX.Y.(Z+1)`, then merge `release/X.Y` back into `main`.

Tag hygiene: stable tags (`vX.Y.Z`) are immutable; never delete or move one.
Release-candidate tags can be removed together with their GitHub release when a
candidate is broken or superseded (`gh release delete vX.Y.Z-rc.N
--cleanup-tag`), but the `rc.N` number is never reused.

## Verify changes

```bash
just check               # fmt + clippy (native & wasm) + doc + tests
just deny                # cargo-deny policy check
just audit               # RustSec advisory audit
just lint-repo           # actionlint + markdownlint-cli2 + nix-lint
nix flake check          # full offline flake check suite (includes nix-lint)
nix build .#artscii      # CLI at ./result/bin/artscii
nix build .#artscii-web  # static site at ./result
```

> [!IMPORTANT]
> `nix <COMMAND>` only sees files that are included in the flake source, so new
> workspace files must be tracked before it can see them.

---

> [!NOTE]
> `nix build`, `nix build .#default` and `nix build .#artscii` all build the CLI;
> only `.#artscii-web` builds the site. Each invocation replaces the `./result`
> symlink, so don't `cd` into it if you intend to rebuild (the shell keeps the
> old store path).

---

The following are useful for targeted checks:

```bash
nix develop -c cargo check --workspace
nix develop -c cargo test --workspace
nix develop -c cargo fmt --all --check
nix develop -c cargo clippy --all-targets --workspace -- -D warnings
```

Packaging changes can be checked without COPR:

```bash
make -C packaging/fedora srpm                       # stable SRPM
make -C packaging/fedora srpm PRERELEASE=-rc.1 RC=1 # pre-release SRPM
podman build -f packaging/container/Containerfile -t artscii .
```

## Flake structure

The flake is a thin [flake-parts](https://flake.parts/) bootstrap; the logic
lives in focused modules under `nix/`:

- `nix/utils/{packages,checks,devshell,formatter}.nix`: per-system outputs
- `nix/crane.nix`: shared Crane build context
- `nix/modules/{nixos,home-manager,overlay}.nix`: downstream integrations

## Workspace layout

```text
crates/artscii-core   # shared config, errors, and dithering strategy
crates/artscii-img    # image loading and ASCII conversion
crates/artscii-video  # video decoding and ASCII encoding
crates/artscii-cli    # binary CLI (installs `artscii`)
crates/artscii-web    # Leptos/WASM web app
packaging/fedora      # COPR spec + SRPM helpers
packaging/container   # Alpine image, published to GHCR on tags
nix/                  # flake modules and shared build context
```

## What to keep in mind

- Keep changes focused.
- Update docs when behaviour or structure changes.
- Prefer the Nix flake for local development and validation. The toolchain is
  pinned in `rust-toolchain.toml` and shared by `nix develop` and CI.
- The version is lockstep: bump `[workspace.package]` and the spec together.
- Mention any extra commands needed to verify your change.

## Need help?

Open an issue before a larger refactor if you want to discuss the shape first.
See [`SECURITY.md`](SECURITY.md) for vulnerability reporting and threat model,
[`docs/packaging.md`](docs/packaging.md) for packaging internals, and
[`docs/benchmarks.md`](docs/benchmarks.md) for performance benchmarking.
