# Benchmarks

ArtSCII tracks conversion, dithering, and formatter performance with a
reproducible, zero-dependency benchmark harness in
[`crates/artscii-img/benches/conversion.rs`](../crates/artscii-img/benches/conversion.rs).

## Running Benchmarks

Always pin an explicit baseline on `main` (or the pre-change commit) before
applying optimizations so you never compare the default configuration against
itself:

```bash
# 1. On the baseline commit (e.g. main), record median timings:
nix develop -c just bench --save-baseline target/bench-main.csv

# 2. Switch to your feature branch and compare against the saved baseline:
nix develop -c just bench --compare target/bench-main.csv
```

Running `nix develop -c just bench` without flags prints median timings (15
samples after 3 warm-up runs) on a deterministic 640×480 synthetic RGB gradient
across:

- `convert_640x480_none`
- `convert_640x480_floyd_steinberg`
- `convert_640x480_atkinson`
- `convert_640x480_riemersma`
- `format_to_plain_text`
- `format_to_ansi`
- `format_to_html_fragment`
- `format_to_html`

## CI Policy: Semantic Parity Over Wall-Clock Thresholds

CI runners exhibit noisy CPU scheduling, so ArtSCII does **not** fail PRs on
wall-clock timing thresholds. Instead:

- **CI enforces semantic parity** via
  [`crates/artscii-img/tests/semantic_parity.rs`](../crates/artscii-img/tests/semantic_parity.rs),
  asserting deterministic outputs across all dithering strategies, ANSI/HTML
  formatters, and bounded PNG round-trips.
- **Performance PRs** should paste the `--compare` table from a quiet local run
  into the PR description.
