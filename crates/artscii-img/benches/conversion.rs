//! Deterministic micro-benchmarks for ArtSCII image conversion, dithering,
//! and output formatters.
//!
//! Run via:
//! ```bash
//! nix develop -c just bench
//! nix develop -c just bench --save-baseline target/bench-baseline.csv
//! nix develop -c just bench --compare target/bench-baseline.csv
//! ```

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::hint::black_box;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use artscii_core::{ConvertConfig, DitheringStrategy, fs::write_file_atomic};
use artscii_img::{AsciiResult, convert_image};
use image::{DynamicImage, Rgb, RgbImage};

const WARMUP_ITERS: usize = 3;
const SAMPLE_ITERS: usize = 15;

fn synthetic_gradient_image(width: u32, height: u32) -> DynamicImage {
    let mut img = RgbImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let r = ((x.wrapping_mul(255)) / width.max(1)) as u8;
            let g = ((y.wrapping_mul(255)) / height.max(1)) as u8;
            let b = (((x ^ y) & 0xff) as u8).wrapping_add(32);
            img.put_pixel(x, y, Rgb([r, g, b]));
        }
    }
    DynamicImage::ImageRgb8(img)
}

fn measure<F, R>(mut f: F) -> Duration
where
    F: FnMut() -> R,
{
    for _ in 0..WARMUP_ITERS {
        black_box(f());
    }

    let mut samples = Vec::with_capacity(SAMPLE_ITERS);
    for _ in 0..SAMPLE_ITERS {
        let start = Instant::now();
        black_box(f());
        samples.push(start.elapsed());
    }
    samples.sort_unstable();
    samples[samples.len() / 2]
}

fn load_baseline(path: &PathBuf) -> Result<BTreeMap<String, u128>, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("failed to read baseline: {err}"))?;
    let mut map = BTreeMap::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let Some((name, ns_str)) = trimmed.split_once(',') else {
            continue;
        };
        if let Ok(ns) = ns_str.trim().parse::<u128>() {
            map.insert(name.trim().to_string(), ns);
        }
    }
    Ok(map)
}

fn format_baseline(results: &[(String, Duration)]) -> String {
    let mut out = String::from("# benchmark,median_ns\n");
    for (name, dur) in results {
        use std::fmt::Write;
        let _ = writeln!(out, "{name},{}", dur.as_nanos());
    }
    out
}

fn run_suite() -> Result<Vec<(String, Duration)>, String> {
    let img = synthetic_gradient_image(640, 480);
    let mut results = Vec::new();

    for (label, dithering) in [
        ("convert_640x480_none", DitheringStrategy::None),
        (
            "convert_640x480_floyd_steinberg",
            DitheringStrategy::FloydSteinberg,
        ),
        ("convert_640x480_atkinson", DitheringStrategy::Atkinson),
        ("convert_640x480_riemersma", DitheringStrategy::Riemersma),
    ] {
        let config = ConvertConfig {
            resolution: 0.3,
            colored: true,
            dithering,
            ..ConvertConfig::default()
        };
        // Sanity check once before timing so timing closure never fails.
        convert_image(&img, &config).map_err(|err| format!("{label} failed: {err}"))?;
        let median = measure(|| convert_image(black_box(&img), black_box(&config)).ok());
        results.push((label.to_string(), median));
    }

    let sample: AsciiResult = convert_image(
        &img,
        &ConvertConfig {
            resolution: 0.3,
            colored: true,
            dithering: DitheringStrategy::Atkinson,
            ..ConvertConfig::default()
        },
    )
    .map_err(|err| format!("failed to prepare formatter fixture: {err}"))?;

    results.push((
        "format_to_plain_text".to_string(),
        measure(|| black_box(&sample).to_plain_text()),
    ));
    results.push((
        "format_to_ansi".to_string(),
        measure(|| black_box(&sample).to_ansi()),
    ));
    results.push((
        "format_to_html_fragment".to_string(),
        measure(|| black_box(&sample).to_html_fragment()),
    ));
    results.push((
        "format_to_html".to_string(),
        measure(|| black_box(&sample).to_html()),
    ));

    Ok(results)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut save_path: Option<PathBuf> = None;
    let mut compare_path: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--save-baseline" => {
                if let Some(val) = args.get(i + 1) {
                    save_path = Some(PathBuf::from(val));
                    i += 1;
                }
            }
            "--compare" => {
                if let Some(val) = args.get(i + 1) {
                    compare_path = Some(PathBuf::from(val));
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    let baseline = match compare_path {
        Some(ref path) => match load_baseline(path) {
            Ok(map) => Some(map),
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        },
        None => None,
    };

    let results = match run_suite() {
        Ok(r) => r,
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    };

    println!("{:<34} {:>12}  delta", "benchmark", "median");
    println!("{}", "-".repeat(62));
    for (name, dur) in &results {
        let ms = dur.as_secs_f64() * 1_000.0;
        let delta = baseline
            .as_ref()
            .and_then(|b| b.get(name))
            .map(|&base_ns| {
                let pct =
                    ((dur.as_nanos() as f64 - base_ns as f64) / base_ns.max(1) as f64) * 100.0;
                format!("{pct:+.1}%")
            })
            .unwrap_or_else(|| "-".to_string());
        println!("{name:<34} {ms:>9.3} ms  {delta}");
    }

    if let Some(path) = save_path {
        let csv = format_baseline(&results);
        if let Err(err) = write_file_atomic(&path, csv.as_bytes()) {
            eprintln!("failed to write baseline {}: {err}", path.display());
            std::process::exit(1);
        }
        eprintln!("Saved benchmark baseline to {}", path.display());
    }
}
