//! Deterministic semantic-parity integration tests for CI.
//!
//! Performance benchmarks (`benches/conversion.rs`) are measured offline against
//! explicit baselines; CI asserts semantic parity and determinism here instead
//! of relying on flaky wall-clock thresholds.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use artscii_core::{ConvertConfig, DitheringStrategy};
use artscii_img::{ImageLimits, convert_image, load_image_from_bytes_with_limits};
use image::{DynamicImage, Rgb, RgbImage};

fn deterministic_gradient(width: u32, height: u32) -> DynamicImage {
    let mut img = RgbImage::new(width, height);
    for y in 0..height {
        for x in 0..width {
            let r = ((x * 255) / width.max(1)) as u8;
            let g = ((y * 255) / height.max(1)) as u8;
            let b = ((x ^ y) & 0xff) as u8;
            img.put_pixel(x, y, Rgb([r, g, b]));
        }
    }
    DynamicImage::ImageRgb8(img)
}

#[test]
fn conversion_is_deterministic_across_all_dithering_strategies() {
    let img = deterministic_gradient(64, 48);

    for strategy in [
        DitheringStrategy::None,
        DitheringStrategy::FloydSteinberg,
        DitheringStrategy::Atkinson,
        DitheringStrategy::Riemersma,
    ] {
        let config = ConvertConfig {
            resolution: 0.5,
            colored: true,
            dithering: strategy,
            ..ConvertConfig::default()
        };

        let first = convert_image(&img, &config).unwrap();
        let second = convert_image(&img, &config).unwrap();

        assert_eq!(first, second, "non-deterministic output for {strategy:?}");
        assert_eq!(first.width, 32);
        assert_eq!(first.height, 12);
        assert_eq!(first.chars.len(), first.width * first.height);
        assert_eq!(first.colors.len(), first.width * first.height);
    }
}

#[test]
fn html_document_wraps_exact_html_fragment_and_plain_parity() {
    let img = deterministic_gradient(40, 40);

    let plain_cfg = ConvertConfig {
        resolution: 0.5,
        colored: false,
        dithering: DitheringStrategy::FloydSteinberg,
        ..ConvertConfig::default()
    };
    let plain_res = convert_image(&img, &plain_cfg).unwrap();
    assert_eq!(plain_res.to_ansi(), plain_res.to_plain_text());
    assert_eq!(plain_res.to_html_fragment(), plain_res.to_plain_text());
    assert!(plain_res.to_html().contains(&plain_res.to_html_fragment()));

    let color_cfg = ConvertConfig {
        colored: true,
        ..plain_cfg
    };
    let color_res = convert_image(&img, &color_cfg).unwrap();
    assert_eq!(color_res.to_plain_text(), plain_res.to_plain_text());
    assert!(color_res.to_ansi().contains("\x1b[38;2;"));
    let fragment = color_res.to_html_fragment();
    assert!(fragment.contains("<span style=\"color:rgb("));
    assert!(color_res.to_html().contains(&fragment));
}

#[test]
fn png_roundtrip_through_bounded_loader_matches_direct_conversion() {
    let img = deterministic_gradient(32, 32);
    let mut encoded = Vec::new();
    img.write_to(
        &mut std::io::Cursor::new(&mut encoded),
        image::ImageFormat::Png,
    )
    .unwrap();

    let decoded = load_image_from_bytes_with_limits(&encoded, &ImageLimits::default()).unwrap();
    let cfg = ConvertConfig {
        resolution: 0.5,
        colored: true,
        dithering: DitheringStrategy::Atkinson,
        ..ConvertConfig::default()
    };
    assert_eq!(
        convert_image(&img, &cfg).unwrap(),
        convert_image(&decoded, &cfg).unwrap()
    );
}
