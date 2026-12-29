//! CLI argument definitions and conversion to core/video configurations.

use clap::{Parser, ValueEnum};
use std::path::PathBuf;

use artscii_core::DitheringStrategy;
#[cfg(feature = "video")]
use artscii_video::{VideoConfig, VideoOutputMode};

/// Output format for image-to-ASCII conversion.
///
/// When not specified explicitly, the format is inferred from the output
/// file extension (`.html` → Html, `.txt` → Text) or defaults to
/// [`OutputFormat::Terminal`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    /// Print to stdout with optional ANSI colours.
    #[default]
    Terminal,
    /// Plain UTF-8 text (with ANSI escapes if `--color` is set).
    Text,
    /// Self-contained styled HTML document.
    Html,
}

/// Video output mode — determines how the converted frames are rendered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum VideoFormat {
    /// Play back in the terminal (frame-by-frame with ASCII).
    #[default]
    Terminal,
    /// Export as an animated GIF.
    Gif,
    /// Export as an MP4 video file.
    Mp4,
}

/// CLI-layer wrapper around [`DitheringStrategy`] so `artscii-core` stays
/// decoupled from `clap`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, ValueEnum)]
pub enum DitheringArg {
    /// No dithering — raw brightness-to-character mapping.
    #[default]
    None,
    /// Floyd–Steinberg error diffusion.
    FloydSteinberg,
    /// Atkinson dithering.
    Atkinson,
    /// Riemersma dithering.
    Riemersma,
}

impl From<DitheringArg> for DitheringStrategy {
    fn from(value: DitheringArg) -> Self {
        match value {
            DitheringArg::None => Self::None,
            DitheringArg::FloydSteinberg => Self::FloydSteinberg,
            DitheringArg::Atkinson => Self::Atkinson,
            DitheringArg::Riemersma => Self::Riemersma,
        }
    }
}

/// Parsed command-line arguments for the `artscii` binary.
#[derive(Parser, Debug)]
#[command(
    name = "artscii",
    author,
    version,
    about = "Convert images to beautiful ASCII art",
    long_about = None,
    after_help = "Examples:\n  artscii image.png                      # Display in terminal\n  artscii image.png -c                   # Display with colors\n  artscii image.png -c -o art.txt        # Save ANSI-colored text\n  artscii image.png -o art.txt           # Save as plain text\n  artscii image.png -o art.html -c       # Save as colored HTML\n  artscii image.png -r 0.5 -d atkinson   # Higher resolution with Atkinson dithering"
)]
pub struct Cli {
    /// Path to the input image or video file.
    #[arg(value_name = "IMAGE")]
    pub input: PathBuf,

    /// Optional destination path (defaults to stdout for images).
    #[arg(short, long, value_name = "FILE")]
    pub output: Option<PathBuf>,

    /// Explicit image output format (inferred from `--output` extension when omitted).
    #[arg(short, long, value_enum, value_name = "FORMAT")]
    pub format: Option<OutputFormat>,

    /// Scale factor for output dimensions (0.01–1.0).
    #[arg(short, long, default_value = "0.3", value_name = "SCALE")]
    pub resolution: f32,

    /// Contrast multiplier (0.1–3.0).
    #[arg(long, default_value = "1.0", value_name = "VALUE")]
    pub contrast: f32,

    /// Brightness multiplier (0.1–3.0).
    #[arg(short, long, default_value = "1.0", value_name = "VALUE")]
    pub brightness: f32,

    /// Invert character brightness mapping (for light backgrounds).
    #[arg(short, long)]
    pub invert: bool,

    /// Emit 24-bit color in ANSI or HTML output.
    #[arg(short, long)]
    pub color: bool,

    /// Dithering algorithm to apply before character mapping.
    #[arg(
        short,
        long,
        value_enum,
        default_value = "none",
        value_name = "ALGORITHM"
    )]
    pub dithering: DitheringArg,

    /// Enable video conversion mode.
    #[arg(long)]
    pub video: bool,

    /// Video output mode (`terminal`, `gif`, or `mp4`).
    #[arg(long, value_enum, default_value = "terminal")]
    pub video_format: VideoFormat,

    /// Keep original audio track in MP4 output (or play during terminal playback).
    #[arg(long)]
    pub preserve_audio: bool,

    /// Suppress informational messages on stderr.
    #[arg(short, long)]
    pub quiet: bool,
}

impl Cli {
    /// Determine the output format, respecting explicit `--format` first,
    /// then falling back to the output file extension, then to
    /// [`OutputFormat::Terminal`].
    pub fn determine_format(&self) -> OutputFormat {
        if let Some(format) = self.format {
            return format;
        }

        if let Some(ref path) = self.output
            && let Some(ext) = path.extension()
        {
            return match ext.to_str().unwrap_or("").to_lowercase().as_str() {
                "html" | "htm" => OutputFormat::Html,
                "txt" | "text" | "ascii" => OutputFormat::Text,
                _ => OutputFormat::Terminal,
            };
        }

        OutputFormat::Terminal
    }

    /// Build a [`VideoConfig`] from the CLI arguments.
    #[cfg(feature = "video")]
    pub fn to_video_config(&self) -> VideoConfig {
        let mut config = VideoConfig::new(&self.input);
        config.output = self.output.clone();
        config.mode = match self.video_format {
            VideoFormat::Terminal => VideoOutputMode::Terminal,
            VideoFormat::Gif => VideoOutputMode::Gif,
            VideoFormat::Mp4 => VideoOutputMode::Mp4,
        };
        config.preserve_audio = self.preserve_audio;
        config.convert = self.to_convert_config();
        config
    }

    /// Build a [`artscii_core::ConvertConfig`] from the CLI arguments.
    pub fn to_convert_config(&self) -> artscii_core::ConvertConfig {
        artscii_core::ConvertConfig {
            resolution: self.resolution,
            contrast: self.contrast,
            brightness: self.brightness,
            inverted: self.invert,
            colored: self.color,
            dithering: self.dithering.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_cli(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap()
    }

    #[test]
    fn dithering_arg_converts_to_core_strategy() {
        assert_eq!(
            DitheringStrategy::from(DitheringArg::None),
            DitheringStrategy::None
        );
        assert_eq!(
            DitheringStrategy::from(DitheringArg::FloydSteinberg),
            DitheringStrategy::FloydSteinberg
        );
        assert_eq!(
            DitheringStrategy::from(DitheringArg::Atkinson),
            DitheringStrategy::Atkinson
        );
        assert_eq!(
            DitheringStrategy::from(DitheringArg::Riemersma),
            DitheringStrategy::Riemersma
        );
    }

    #[test]
    fn format_inferred_from_output_extension_and_overridden_by_flag() {
        let html = parse_cli(&["artscii", "photo.png", "-o", "out.HTML"]);
        assert_eq!(html.determine_format(), OutputFormat::Html);

        let txt = parse_cli(&["artscii", "photo.png", "-o", "out.txt"]);
        assert_eq!(txt.determine_format(), OutputFormat::Text);

        let overridden = parse_cli(&["artscii", "photo.png", "-o", "out.html", "-f", "text"]);
        assert_eq!(overridden.determine_format(), OutputFormat::Text);

        let default = parse_cli(&["artscii", "photo.png"]);
        assert_eq!(default.determine_format(), OutputFormat::Terminal);
    }
}
