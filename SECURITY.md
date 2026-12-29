# Security Policy

## Supported Versions

Security fixes are applied to the latest minor release on `main`:

| Version | Supported |
| --- | --- |
| `3.0.x` | Yes |
| `< 3.0.0` | No |

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues.

Instead, report them privately using one of:

1. **GitHub Security Advisories** (preferred): open a private report at
   <https://github.com/4ster-light/artscii/security/advisories/new>.
2. **Maintainer email**: `4ster.dev@proton.me`.

Include a clear description of the issue, reproduction steps or a minimal proof
of concept (such as a malformed image/video sample or CLI invocation), and the
version / build method affected (Nix, COPR, container, static binary, or WASM).

We aim to acknowledge reports within 72 hours and coordinate a fix and advisory
disclosure timeline with the reporter.

## Threat Model

ArtSCII processes untrusted media files (images and videos) in three execution
contexts: local CLI (`artscii`), embeddable Rust libraries (`artscii-core`,
`artscii-img`, `artscii-video`), and a client-side browser WASM app
(`artscii-web`).

### In-Scope Assets & Mitigations

- **Untrusted image & video decoding (memory exhaustion / decompression bombs):**
  - `artscii-img` enforces [`ImageLimits`](crates/artscii-img/src/converter.rs)
    (compressed byte cap via `Read::take`, max dimensions, `image::Limits`
    decoder allocation cap, and output cell limit).
  - `artscii-web` caps uploaded file size (25 MiB) and decoded dimensions before
    allocating in WASM linear memory.
  - `artscii-video` enforces [`VideoLimits`](crates/artscii-video/src/config.rs)
    (max frame count, max frame dimensions, bounded audio PCM queue) and checked
    stride/dimension arithmetic.
- **Filesystem safety & symlink attacks:**
  - CLI and video exports write to sibling temporary files created with
    `OpenOptions::create_new(true)` (`artscii_core::fs`), call `sync_all()`,
    and atomically replace destinations via `fs::rename`, preventing symlink
    clobbering in shared directories and partial files on crash.
  - Embeddable library callers can restrict filesystem reads/writes via
    `PathPolicy` (`AllowAll`, `ConfinedTo(root)`, or `Disabled`) or pass
    in-memory buffers/readers directly.
- **Memory safety & native C dependencies (FFmpeg):**
  - Workspace lints deny `unsafe_code`, `unwrap_used`, `expect_used`, and
    `panic` across all Rust crates. Only one minimal, null-checked FFI helper
    (`clear_codec_tag` in `artscii-video`) uses `unsafe`.
  - Video decoding/encoding relies on FFmpeg (C). Native builds (Nix, COPR,
    Alpine container) inherit distribution FFmpeg security updates; static
    release binaries pin FFmpeg `release/9.0` and must be rebuilt on upstream
    FFmpeg CVEs.
- **HTML & terminal output safety:**
  - HTML output escapes `&`, `<`, `>`, `"`, and `'` before rendering (including
    `artscii-web`'s live preview).
  - ANSI output only emits fixed 24-bit SGR color escapes and characters from
    the internal ASCII ramp.
- **Supply-chain security:**
  - `cargo-deny` (`deny.toml`) and `cargo-audit` run on dependency PRs and on a
    weekly schedule in `.github/workflows/security.yml`.
  - Release artifacts publish per-asset `.sha256` files and `SHA256SUMS.txt`.

### Out of Scope

- Physical/local host privilege escalation outside ArtSCII's own file I/O.
- Denial of service from intentionally passing valid high-resolution videos to
  the local CLI with user-configured limits disabled.
