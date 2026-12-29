//! Video conversion configuration types and resource bounds.

use std::path::PathBuf;

use artscii_core::{ConvertConfig, DitheringStrategy, PathPolicy};

use crate::error::{ArtsciiVideoError, Result};

/// The format to render the converted video to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoOutputMode {
    /// Play back frame-by-frame in the terminal.
    #[default]
    Terminal,
    /// Export as an animated GIF.
    Gif,
    /// Export as an MP4 (H.264 or MPEG-4 Part 2 fallback) video file.
    Mp4,
}

/// Resource bounds applied when decoding and playing back videos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoLimits {
    /// Maximum number of frames decoded into memory (default: 36,000 — 10 min at 60 fps).
    pub max_frames: usize,
    /// Maximum decoded video frame width in pixels (default: 7,680 / 8K).
    pub max_frame_width: u32,
    /// Maximum decoded video frame height in pixels (default: 4,320 / 8K).
    pub max_frame_height: u32,
    /// Maximum buffered PCM audio samples for terminal playback (default: ~4 s stereo @ 48 kHz).
    pub max_audio_queue_samples: usize,
}

impl Default for VideoLimits {
    fn default() -> Self {
        Self {
            max_frames: 36_000,
            max_frame_width: 7_680,
            max_frame_height: 4_320,
            max_audio_queue_samples: 48_000 * 2 * 4,
        }
    }
}

/// Configuration for a video-to-ASCII conversion.
///
/// Holds the input path, output mode, optional audio preservation,
/// resource bounds, path policy, and the shared image-conversion settings.
#[derive(Debug, Clone)]
pub struct VideoConfig {
    /// Path to the input video file.
    pub input: PathBuf,
    /// Optional output path (required for GIF and MP4 modes).
    pub output: Option<PathBuf>,
    /// The output mode — terminal, GIF, or MP4.
    pub mode: VideoOutputMode,
    /// When `true`, copy the original audio track into MP4 output (or play back in terminal).
    pub preserve_audio: bool,
    /// Override the detected frame rate (`None` means auto-detect).
    pub frame_rate: Option<f64>,
    /// Image-conversion settings applied to every frame.
    pub convert: ConvertConfig,
    /// Resource bounds enforced during decoding and playback.
    pub limits: VideoLimits,
    /// Filesystem confinement policy for reading inputs.
    pub path_policy: PathPolicy,
}

impl VideoConfig {
    /// Create a new config for the given input file with all defaults.
    pub fn new(input: impl Into<PathBuf>) -> Self {
        Self {
            input: input.into(),
            output: None,
            mode: VideoOutputMode::Terminal,
            preserve_audio: false,
            frame_rate: None,
            convert: ConvertConfig::default(),
            limits: VideoLimits::default(),
            path_policy: PathPolicy::AllowAll,
        }
    }

    /// Set the image-conversion settings (builder pattern).
    pub fn with_convert(mut self, convert: ConvertConfig) -> Self {
        self.convert = convert;
        self
    }

    /// Set the output path (builder pattern).
    pub fn with_output(mut self, output: impl Into<PathBuf>) -> Self {
        self.output = Some(output.into());
        self
    }

    /// Set custom resource bounds (builder pattern).
    pub fn with_limits(mut self, limits: VideoLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Set the filesystem confinement policy (builder pattern).
    pub fn with_path_policy(mut self, policy: PathPolicy) -> Self {
        self.path_policy = policy;
        self
    }

    /// Validate the embedded [`ConvertConfig`] and video-specific settings.
    ///
    /// Returns an error if any parameter is non-finite or out of range.
    pub fn validate(&self) -> Result<()> {
        self.convert.validate()?;
        if let Some(fps) = self.frame_rate
            && (!fps.is_finite() || fps <= 0.0 || fps > 1_000.0)
        {
            return Err(ArtsciiVideoError::InvalidDimensions(format!(
                "invalid frame rate override: {fps} (must be finite and in (0, 1000])"
            )));
        }
        Ok(())
    }

    /// Convenience setter for the dithering algorithm.
    pub fn set_dithering(&mut self, dithering: DitheringStrategy) {
        self.convert.dithering = dithering;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_frame_rate_override() {
        let mut cfg = VideoConfig::new("clip.mp4");
        assert!(cfg.validate().is_ok());

        cfg.frame_rate = Some(24.0);
        assert!(cfg.validate().is_ok());

        cfg.frame_rate = Some(0.0);
        assert!(cfg.validate().is_err());

        cfg.frame_rate = Some(-10.0);
        assert!(cfg.validate().is_err());

        cfg.frame_rate = Some(f64::NAN);
        assert!(cfg.validate().is_err());
    }
}
