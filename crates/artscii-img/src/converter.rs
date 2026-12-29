//! Image-to-ASCII conversion and output formatters.

use std::fs::File;
use std::io::{Cursor, Read};
use std::path::Path;

use image::{DynamicImage, GenericImageView, ImageReader, Rgb};

use artscii_core::{ArtsciiError, ConvertConfig, PathPolicy};

use crate::error::{ArtsciiImgError, Result};

const ASCII_CHARS: &str = " .,:;i1tfLCG08@";
const ASCII_CHARS_INVERTED: &str = "@80GCLft1i;:,. ";

/// Maximum initial buffer pre-allocation (16 MiB) for formatted outputs so
/// untrusted/huge dimensions cannot trigger an immediate OOM allocation.
const MAX_PREALLOC_BYTES: usize = 16 * 1024 * 1024;

/// Resource limits applied when loading and converting images.
///
/// These defaults protect CLI, embedded library, and WASM callers against
/// decompression bombs and excessive allocations from untrusted inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageLimits {
    /// Maximum encoded input file size in bytes (default: 64 MiB).
    pub max_file_bytes: u64,
    /// Maximum decoded image width in pixels (default: 16,384).
    pub max_width: u32,
    /// Maximum decoded image height in pixels (default: 16,384).
    pub max_height: u32,
    /// Maximum allocation allowed inside the `image` decoder (default: 256 MiB).
    pub max_decode_alloc_bytes: u64,
    /// Maximum number of ASCII output cells (`width * height`, default: 4,000,000).
    pub max_output_cells: usize,
}

impl Default for ImageLimits {
    fn default() -> Self {
        Self {
            max_file_bytes: 64 * 1024 * 1024,
            max_width: 16_384,
            max_height: 16_384,
            max_decode_alloc_bytes: 256 * 1024 * 1024,
            max_output_cells: 4_000_000,
        }
    }
}

impl ImageLimits {
    fn to_image_crate_limits(self) -> image::Limits {
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(self.max_width);
        limits.max_image_height = Some(self.max_height);
        limits.max_alloc = Some(self.max_decode_alloc_bytes);
        limits
    }
}

/// The result of an ASCII conversion — a grid of characters, optional
/// per-cell colour, and ready-made formatters.
///
/// # Output formats
///
/// * [`to_plain_text`](Self::to_plain_text) — newline-delimited UTF-8.
/// * [`to_ansi`](Self::to_ansi) — 24-bit truecolor terminal output.
/// * [`to_html_fragment`](Self::to_html_fragment) — inline HTML fragment suitable for embedding inside `<pre>`.
/// * [`to_html`](Self::to_html) — self-contained styled HTML document.
#[derive(Debug, Clone, PartialEq)]
pub struct AsciiResult {
    /// Width of the character grid.
    pub width: usize,
    /// Height of the character grid.
    pub height: usize,
    /// Row-major character buffer (`chars[y * width + x]`).
    pub chars: Vec<char>,
    /// Row-major per-pixel colour buffer, even when `colored` is `false`.
    pub colors: Vec<Rgb<u8>>,
    /// Whether the conversion was configured with `colored = true`.
    pub colored: bool,
}

impl AsciiResult {
    fn checked_cell_count(&self) -> usize {
        self.width
            .checked_mul(self.height)
            .map_or(0, |cells| cells.min(self.chars.len()))
    }

    fn bounded_capacity(cells: usize, bytes_per_cell: usize, extra: usize) -> usize {
        cells
            .saturating_mul(bytes_per_cell)
            .saturating_add(extra)
            .min(MAX_PREALLOC_BYTES)
    }

    /// Render the ASCII grid as plain UTF-8 text with newlines.
    ///
    /// Ignores colour information — use [`to_ansi`](Self::to_ansi) or
    /// [`to_html`](Self::to_html) for colour output.
    pub fn to_plain_text(&self) -> String {
        let total = self.checked_cell_count();
        if self.width == 0 || total == 0 {
            return String::new();
        }
        let rows = total / self.width;
        let mut result = String::with_capacity(Self::bounded_capacity(total, 1, rows));

        for y in 0..rows {
            let row_start = y * self.width;
            for &ch in &self.chars[row_start..row_start + self.width] {
                result.push(ch);
            }
            result.push('\n');
        }

        result
    }

    /// Render as ANSI-coloured terminal text.
    ///
    /// Always emits 24-bit truecolor ANSI escape sequences when `self.colored`
    /// is `true`, regardless of whether stdout is a terminal or `NO_COLOR` is
    /// set. If the conversion was not configured with `colored = true`, this
    /// falls back to plain text.
    pub fn to_ansi(&self) -> String {
        use std::fmt::Write;

        if !self.colored {
            return self.to_plain_text();
        }

        let total = self.checked_cell_count().min(self.colors.len());
        if self.width == 0 || total == 0 {
            return String::new();
        }
        let rows = total / self.width;

        // ~24 bytes per cell for "\x1b[38;2;255;255;255m" + char + "\x1b[0m"
        let mut result = String::with_capacity(Self::bounded_capacity(total, 24, rows));

        for y in 0..rows {
            let row_start = y * self.width;
            for x in 0..self.width {
                let i = row_start + x;
                let c = self.chars[i];
                let color = self.colors[i];
                let _ = write!(
                    result,
                    "\x1b[38;2;{};{};{}m{}\x1b[0m",
                    color[0], color[1], color[2], c
                );
            }
            result.push('\n');
        }

        result
    }

    /// Render the ASCII grid as an HTML fragment suitable for embedding
    /// inside a `<pre>` element.
    ///
    /// When `colored` is `true`, each character is wrapped in a `<span>` with
    /// an inline `color:rgb(…)` style and rows end with `<br>`. When `colored`
    /// is `false`, rows are newline-delimited HTML-escaped text.
    pub fn to_html_fragment(&self) -> String {
        use std::fmt::Write;

        if self.colored {
            let total = self.checked_cell_count().min(self.colors.len());
            if self.width == 0 || total == 0 {
                return String::new();
            }
            let rows = total / self.width;
            let mut out =
                String::with_capacity(Self::bounded_capacity(total, 48, rows.saturating_mul(4)));

            for y in 0..rows {
                let row_start = y * self.width;
                for x in 0..self.width {
                    let i = row_start + x;
                    let c = self.chars[i];
                    let color = self.colors[i];
                    let _ = write!(
                        out,
                        "<span style=\"color:rgb({},{},{})\">",
                        color[0], color[1], color[2]
                    );
                    push_html_escaped(&mut out, c);
                    out.push_str("</span>");
                }
                out.push_str("<br>");
            }
            out
        } else {
            let total = self.checked_cell_count();
            if self.width == 0 || total == 0 {
                return String::new();
            }
            let rows = total / self.width;
            let mut out = String::with_capacity(Self::bounded_capacity(total, 1, rows));

            for y in 0..rows {
                let row_start = y * self.width;
                for &ch in &self.chars[row_start..row_start + self.width] {
                    push_html_escaped(&mut out, ch);
                }
                out.push('\n');
            }
            out
        }
    }

    /// Render as a self-contained HTML document.
    ///
    /// Produces a complete `<html>` page with dark-background styling. When
    /// `colored` is `true`, each character is wrapped in a `<span>` with an
    /// inline `color:rgb(…)` style.
    pub fn to_html(&self) -> String {
        const HEADER: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>ASCII Art</title>
    <style>
        body {
            background-color: #1a1a2e;
            display: flex;
            justify-content: center;
            align-items: center;
            min-height: 100vh;
            margin: 0;
            padding: 20px;
            box-sizing: border-box;
        }
        pre {
            font-family: 'Courier New', Courier, monospace;
            font-size: 8px;
            line-height: 1;
            letter-spacing: 0.1em;
            background-color: #0f0f1a;
            padding: 20px;
            border-radius: 8px;
            box-shadow: 0 4px 20px rgba(0, 0, 0, 0.5);
        }
    </style>
</head>
<body>
    <pre>"#;
        const FOOTER: &str = r#"</pre>
</body>
</html>"#;

        let fragment = self.to_html_fragment();
        let mut result = String::with_capacity(HEADER.len() + fragment.len() + FOOTER.len());
        result.push_str(HEADER);
        result.push_str(&fragment);
        result.push_str(FOOTER);
        result
    }
}

fn push_html_escaped(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        '"' => out.push_str("&quot;"),
        '\'' => out.push_str("&#39;"),
        _ => out.push(c),
    }
}

#[inline]
fn get_brightness(r: u8, g: u8, b: u8) -> f32 {
    0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32
}

#[inline]
fn adjust_pixel(value: f32, contrast: f32, brightness: f32) -> f32 {
    let adjusted = (value - 128.0) * contrast + 128.0;
    let adjusted = adjusted * brightness;
    adjusted.clamp(0.0, 255.0)
}

/// Convert an image to an ASCII art grid using [`ImageLimits::default`].
///
/// Resizes the image according to `config.resolution`, optionally adjusts
/// contrast and brightness, applies the chosen dithering, and maps each
/// pixel to a character from the internal ramp (` .,:;i1tfLCG08@`).
///
/// # Errors
///
/// Returns [`ArtsciiImgError::Core`] if the config fails validation, the
/// scaled dimensions become zero, or the output exceeds [`ImageLimits::max_output_cells`].
pub fn convert_image(img: &DynamicImage, config: &ConvertConfig) -> Result<AsciiResult> {
    convert_image_with_limits(img, config, &ImageLimits::default())
}

/// Convert an image to an ASCII art grid while enforcing explicit [`ImageLimits`].
pub fn convert_image_with_limits(
    img: &DynamicImage,
    config: &ConvertConfig,
    limits: &ImageLimits,
) -> Result<AsciiResult> {
    config.validate()?;

    let (orig_width, orig_height) = img.dimensions();
    let new_width = ((orig_width as f32) * config.resolution).floor() as usize;
    let new_height = ((orig_height as f32) * config.resolution * 0.5).floor() as usize;

    if new_width < 1 || new_height < 1 {
        return Err(ArtsciiImgError::from(ArtsciiError::ImageTooSmall));
    }

    let total_cells = new_width.checked_mul(new_height).ok_or_else(|| {
        ArtsciiImgError::from(ArtsciiError::ResourceLimitExceeded(format!(
            "output grid {new_width}x{new_height} overflows usize"
        )))
    })?;
    if total_cells > limits.max_output_cells {
        return Err(ArtsciiImgError::from(ArtsciiError::ResourceLimitExceeded(
            format!(
                "output grid {new_width}x{new_height} ({total_cells} cells) exceeds limit of {}",
                limits.max_output_cells
            ),
        )));
    }

    let target_w = u32::try_from(new_width).map_err(|_| {
        ArtsciiImgError::from(ArtsciiError::ResourceLimitExceeded(format!(
            "output width {new_width} exceeds u32::MAX"
        )))
    })?;
    let target_h = u32::try_from(new_height).map_err(|_| {
        ArtsciiImgError::from(ArtsciiError::ResourceLimitExceeded(format!(
            "output height {new_height} exceeds u32::MAX"
        )))
    })?;

    let resized = img.resize_exact(target_w, target_h, image::imageops::FilterType::Lanczos3);
    let rgb_img = resized.to_rgb8();

    let mut grayscale: Vec<f32> = Vec::with_capacity(total_cells);
    let mut colors: Vec<Rgb<u8>> = Vec::with_capacity(total_cells);

    for y in 0..target_h {
        for x in 0..target_w {
            let pixel = rgb_img.get_pixel(x, y);
            let r = adjust_pixel(pixel[0] as f32, config.contrast, config.brightness) as u8;
            let g = adjust_pixel(pixel[1] as f32, config.contrast, config.brightness) as u8;
            let b = adjust_pixel(pixel[2] as f32, config.contrast, config.brightness) as u8;

            grayscale.push(get_brightness(r, g, b));
            colors.push(Rgb([r, g, b]));
        }
    }

    let chars: Vec<char> = if config.inverted {
        ASCII_CHARS_INVERTED.chars().collect()
    } else {
        ASCII_CHARS.chars().collect()
    };
    let char_count = chars.len();

    config
        .dithering
        .apply(&mut grayscale, new_width, new_height, char_count);

    let ascii_chars: Vec<char> = grayscale
        .iter()
        .map(|&brightness| {
            let index = ((brightness / 255.0) * (char_count - 1) as f32)
                .round()
                .clamp(0.0, (char_count - 1) as f32) as usize;
            chars[index]
        })
        .collect();

    Ok(AsciiResult {
        width: new_width,
        height: new_height,
        chars: ascii_chars,
        colors,
        colored: config.colored,
    })
}

/// Load an image from a file path using [`ImageLimits::default`] and
/// [`PathPolicy::AllowAll`].
pub fn load_image(path: &Path) -> Result<DynamicImage> {
    load_image_with_limits(path, &ImageLimits::default(), &PathPolicy::AllowAll)
}

/// Load an image from a file path while enforcing both a [`PathPolicy`] and
/// [`ImageLimits`].
pub fn load_image_with_limits(
    path: &Path,
    limits: &ImageLimits,
    policy: &PathPolicy,
) -> Result<DynamicImage> {
    let resolved = policy.resolve_read(path)?;
    let file = File::open(&resolved).map_err(ArtsciiError::from)?;
    load_image_from_reader_with_limits(file, limits)
}

/// Read and decode an image from any [`Read`] stream while capping both
/// compressed input bytes (`Read::take`) and decoded dimensions/allocations.
pub fn load_image_from_reader_with_limits<R: Read>(
    reader: R,
    limits: &ImageLimits,
) -> Result<DynamicImage> {
    let max_bytes = limits.max_file_bytes;
    let cap = usize::try_from(max_bytes)
        .unwrap_or(MAX_PREALLOC_BYTES)
        .min(MAX_PREALLOC_BYTES);
    let mut bytes = Vec::with_capacity(cap.min(64 * 1024));
    reader
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(ArtsciiError::from)?;

    if (bytes.len() as u64) > max_bytes {
        return Err(ArtsciiImgError::from(ArtsciiError::ResourceLimitExceeded(
            format!("image input exceeds maximum size of {max_bytes} bytes"),
        )));
    }

    load_image_from_bytes_with_limits(&bytes, limits)
}

/// Decode an in-memory image buffer while enforcing [`ImageLimits`].
pub fn load_image_from_bytes_with_limits(
    bytes: &[u8],
    limits: &ImageLimits,
) -> Result<DynamicImage> {
    if (bytes.len() as u64) > limits.max_file_bytes {
        return Err(ArtsciiImgError::from(ArtsciiError::ResourceLimitExceeded(
            format!(
                "image buffer ({} bytes) exceeds maximum size of {} bytes",
                bytes.len(),
                limits.max_file_bytes
            ),
        )));
    }

    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(ArtsciiError::from)?;
    reader.limits(limits.to_image_crate_limits());
    Ok(reader.decode()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_brightness_calculation() {
        assert!((get_brightness(0, 0, 0) - 0.0).abs() < 0.001);
        assert!((get_brightness(255, 255, 255) - 255.0).abs() < 0.001);
    }

    #[test]
    fn test_adjust_pixel_clamping() {
        assert!((adjust_pixel(0.0, 1.0, 1.0) - 0.0).abs() < 0.001);
        assert!((adjust_pixel(300.0, 1.0, 1.0) - 255.0).abs() < 0.001);
    }

    #[test]
    fn test_config_validation() {
        let mut config = ConvertConfig::default();
        assert!(config.validate().is_ok());

        config.resolution = 0.0;
        assert!(config.validate().is_err());

        config.resolution = 0.5;
        config.contrast = 0.0;
        assert!(config.validate().is_err());
    }

    #[test]
    fn test_to_ansi_emits_truecolor_escapes() {
        let result = AsciiResult {
            width: 2,
            height: 1,
            chars: vec!['#', '@'],
            colors: vec![Rgb([255, 0, 128]), Rgb([10, 20, 30])],
            colored: true,
        };

        assert_eq!(
            result.to_ansi(),
            "\x1b[38;2;255;0;128m#\x1b[0m\x1b[38;2;10;20;30m@\x1b[0m\n"
        );
    }

    #[test]
    fn test_to_ansi_plain_when_uncolored() {
        let result = AsciiResult {
            width: 2,
            height: 1,
            chars: vec!['#', '@'],
            colors: vec![Rgb([255, 0, 128]), Rgb([10, 20, 30])],
            colored: false,
        };

        let ansi = result.to_ansi();
        assert_eq!(ansi, result.to_plain_text());
        assert!(!ansi.contains('\x1b'));
    }

    #[test]
    fn test_to_html_fragment_plain_and_escaped() {
        let result = AsciiResult {
            width: 2,
            height: 2,
            chars: vec!['<', ':', '8', '@'],
            colors: vec![
                Rgb([255, 0, 0]),
                Rgb([0, 255, 0]),
                Rgb([0, 0, 255]),
                Rgb([1, 2, 3]),
            ],
            colored: false,
        };

        assert_eq!(result.to_html_fragment(), "&lt;:\n8@\n");
    }

    #[test]
    fn test_to_html_fragment_colored_wraps_spans() {
        let result = AsciiResult {
            width: 2,
            height: 1,
            chars: vec!['.', '@'],
            colors: vec![Rgb([255, 0, 0]), Rgb([0, 255, 0])],
            colored: true,
        };

        let html = result.to_html_fragment();
        assert_eq!(
            html,
            "<span style=\"color:rgb(255,0,0)\">.</span><span style=\"color:rgb(0,255,0)\">@</span><br>"
        );
        assert!(result.to_html().contains(&html));
    }

    #[test]
    fn formatters_never_panic_on_inconsistent_ascii_result() {
        let malformed = AsciiResult {
            width: usize::MAX,
            height: 2,
            chars: vec!['#'],
            colors: Vec::new(),
            colored: true,
        };
        assert_eq!(malformed.to_plain_text(), "");
        assert_eq!(malformed.to_ansi(), "");
        assert_eq!(malformed.to_html_fragment(), "");
    }

    #[test]
    fn load_image_from_bytes_rejects_oversized_input() {
        let limits = ImageLimits {
            max_file_bytes: 16,
            ..ImageLimits::default()
        };
        let err = load_image_from_bytes_with_limits(&[0u8; 32], &limits).unwrap_err();
        assert!(matches!(
            err,
            ArtsciiImgError::Core(ArtsciiError::ResourceLimitExceeded(_))
        ));
    }

    #[test]
    fn convert_image_enforces_output_cell_limit() {
        let img = DynamicImage::new_rgb8(100, 100);
        let config = ConvertConfig {
            resolution: 1.0,
            ..ConvertConfig::default()
        };
        let limits = ImageLimits {
            max_output_cells: 100,
            ..ImageLimits::default()
        };
        let err = convert_image_with_limits(&img, &config, &limits).unwrap_err();
        assert!(matches!(
            err,
            ArtsciiImgError::Core(ArtsciiError::ResourceLimitExceeded(_))
        ));
    }

    #[test]
    fn load_image_with_disabled_policy_is_rejected() {
        let err = load_image_with_limits(
            Path::new("image.jpg"),
            &ImageLimits::default(),
            &PathPolicy::Disabled,
        )
        .unwrap_err();
        assert!(matches!(
            err,
            ArtsciiImgError::Core(ArtsciiError::PathDenied(_))
        ));
    }
}
