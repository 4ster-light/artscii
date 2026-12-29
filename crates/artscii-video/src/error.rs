//! Typed error handling for `artscii-video`.

use std::path::PathBuf;

use thiserror::Error;

/// Errors that can occur during video decoding, conversion, audio playback,
/// or encoding.
#[derive(Error, Debug)]
pub enum ArtsciiVideoError {
    /// An error from `artscii-core` (validation or shared I/O error).
    #[error(transparent)]
    Core(#[from] artscii_core::ArtsciiError),

    /// An error from `artscii-img` while converting a frame.
    #[error(transparent)]
    Image(#[from] artscii_img::ArtsciiImgError),

    /// A filesystem or stream I/O error.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// An error returned by FFmpeg.
    #[error("FFmpeg error: {0}")]
    Ffmpeg(#[from] ffmpeg_next::Error),

    /// Failed to initialize FFmpeg.
    #[error("Failed to initialize FFmpeg: {0}")]
    FfmpegInit(String),

    /// An error returned while encoding a GIF.
    #[error("GIF encoding error: {0}")]
    Gif(#[from] gif::EncodingError),

    /// Failed to open the input media file.
    #[error("Failed to open input video '{}': {source}", path.display())]
    OpenInput {
        /// Path that failed to open.
        path: PathBuf,
        /// Underlying FFmpeg error.
        #[source]
        source: ffmpeg_next::Error,
    },

    /// Failed to create the output media file.
    #[error("Failed to create output video '{}': {source}", path.display())]
    CreateOutput {
        /// Destination path that could not be created.
        path: PathBuf,
        /// Underlying FFmpeg error.
        #[source]
        source: ffmpeg_next::Error,
    },

    /// No video stream was found in the input container.
    #[error("No video stream found in input")]
    NoVideoStream,

    /// No audio stream was found in the input container.
    #[error("No audio stream found in input")]
    NoAudioStream,

    /// The decoded video produced zero frames to export.
    #[error("Video had no frames to export")]
    NoFrames,

    /// The chosen output mode requires an explicit output path.
    #[error("{0} output path is required")]
    MissingOutputPath(&'static str),

    /// No supported MP4 video encoder (H.264 or MPEG-4 Part 2) was found.
    #[error("No MP4 video encoder available (tried h264 and mpeg4)")]
    NoVideoEncoder,

    /// An expected output stream was missing from the muxer context.
    #[error("Missing output {0} stream")]
    MissingOutputStream(&'static str),

    /// Frame or export dimensions overflowed or were invalid.
    #[error("Invalid video dimensions: {0}")]
    InvalidDimensions(String),

    /// Decoded frame buffer layout did not match its reported dimensions.
    #[error("Invalid frame buffer layout: {0}")]
    InvalidFrameBuffer(String),

    /// Video frame count exceeded the configured resource bound.
    #[error("Video exceeded maximum allowed frame count ({max_frames})")]
    FrameLimitExceeded {
        /// Configured upper bound on decoded frames.
        max_frames: usize,
    },

    /// Audio output device or playback failure.
    #[cfg(feature = "audio")]
    #[error("Audio playback error: {0}")]
    Audio(String),
}

/// Convenience alias for results returned by `artscii-video`.
pub type Result<T> = std::result::Result<T, ArtsciiVideoError>;
