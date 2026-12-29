//! Image-to-ASCII conversion and output formatters.

use image::{DynamicImage, GenericImageView, Rgb};

use artscii_core::ConvertConfig;

use crate::error::{ArtsciiImgError, Result};

const ASCII_CHARS: &str = " .,:;i1tfLCG08@";
const ASCII_CHARS_INVERTED: &str = "@80GCLft1i;:,. ";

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
    /// Render the ASCII grid as plain UTF-8 text with newlines.
    ///
    /// Ignores colour information — use [`to_ansi`](Self::to_ansi) or
    /// [`to_html`](Self::to_html) for colour output.
    pub fn to_plain_text(&self) -> String {
        let mut result = String::with_capacity(self.width * self.height + self.height);

        for y in 0..self.height {
            for x in 0..self.width {
                result.push(self.chars[y * self.width + x]);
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

        // ~24 bytes per cell for "\x1b[38;2;255;255;255m" + char + "\x1b[0m"
        let mut result = String::with_capacity(self.width * self.height * 24 + self.height);

        for y in 0..self.height {
            for x in 0..self.width {
                let i = y * self.width + x;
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

        let per_char = if self.colored { 48 } else { 1 };
        let mut out =
            String::with_capacity(self.chars.len().saturating_mul(per_char) + self.height);

        if self.colored {
            for y in 0..self.height {
                for x in 0..self.width {
                    let i = y * self.width + x;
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
        } else {
            for y in 0..self.height {
                for x in 0..self.width {
                    push_html_escaped(&mut out, self.chars[y * self.width + x]);
                }
                out.push('\n');
            }
        }

        out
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

/// Convert an image to an ASCII art grid.
///
/// Resizes the image according to `config.resolution`, optionally adjusts
/// contrast and brightness, applies the chosen dithering, and maps each
/// pixel to a character from the internal ramp (` .,:;i1tfLCG08@`).
///
/// # Errors
///
/// Returns [`ArtsciiImgError::Core`] if the config fails validation or the
/// scaled dimensions become zero.
pub fn convert_image(img: &DynamicImage, config: &ConvertConfig) -> Result<AsciiResult> {
    config.validate()?;

    let (orig_width, orig_height) = img.dimensions();
    let new_width = ((orig_width as f32) * config.resolution).floor() as usize;
    let new_height = ((orig_height as f32) * config.resolution * 0.5).floor() as usize;

    if new_width < 1 || new_height < 1 {
        return Err(ArtsciiImgError::from(
            artscii_core::ArtsciiError::ImageTooSmall,
        ));
    }

    let resized = img.resize_exact(
        new_width as u32,
        new_height as u32,
        image::imageops::FilterType::Lanczos3,
    );

    let rgb_img = resized.to_rgb8();

    let mut grayscale: Vec<f32> = Vec::with_capacity(new_width * new_height);
    let mut colors: Vec<Rgb<u8>> = Vec::with_capacity(new_width * new_height);

    for y in 0..new_height {
        for x in 0..new_width {
            let pixel = rgb_img.get_pixel(x as u32, y as u32);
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

/// Load an image from a file path.
///
/// This is a thin convenience wrapper around [`image::open`] that returns
/// an [`ArtsciiImgError::ImageLoad`] on failure.
pub fn load_image(path: &std::path::Path) -> Result<DynamicImage> {
    let img = image::open(path)?;
    Ok(img)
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
}
