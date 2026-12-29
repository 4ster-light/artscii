//! Image loading and ASCII conversion for ArtSCII.
//!
//! This is the main library entry-point for the workspace. It re-exports
//! the configuration types from [`artscii_core`] so depending on this crate
//! alone is enough for most image-to-ASCII use cases.
//!
//! # Quick start
//!
//! ```rust,no_run
//! use artscii_img::{convert_image, load_image, ConvertConfig};
//!
//! let img = load_image("photo.png".as_ref())?;
//! let result = convert_image(&img, &ConvertConfig::default())?;
//! println!("{}", result.to_plain_text());
//! # Ok::<(), artscii_img::ArtsciiImgError>(())
//! ```

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod converter;
pub mod error;

pub use artscii_core::{ArtsciiError, ConvertConfig, DitheringStrategy, PathPolicy};
pub use converter::{
    AsciiResult, ImageLimits, convert_image, convert_image_with_limits, load_image,
    load_image_from_bytes_with_limits, load_image_from_reader_with_limits, load_image_with_limits,
};
pub use error::{ArtsciiImgError, Result};
