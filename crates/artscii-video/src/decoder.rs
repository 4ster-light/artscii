//! Video decoding via FFmpeg and frame-to-ASCII conversion.

use artscii_core::ConvertConfig;
use artscii_img::{AsciiResult, convert_image};
use ffmpeg_next as ffmpeg;
use image::{DynamicImage, RgbImage};

use crate::error::{ArtsciiVideoError, Result};
use crate::{FrameConversion, VideoConfig, VideoConversion, init_ffmpeg};

/// Decode a video file using `ffmpeg` and convert every frame to ASCII.
///
/// Initialises the ffmpeg library, opens the input (subject to
/// [`VideoConfig::path_policy`]), finds the best video stream, decodes it
/// frame-by-frame into RGB within [`VideoConfig::limits`], and passes each
/// frame through [`artscii_img::convert_image`]. Returns a [`VideoConversion`]
/// with all the converted frames.
pub fn decode_video(config: &VideoConfig) -> Result<VideoConversion> {
    config.validate()?;
    let resolved_input = config.path_policy.resolve_read(&config.input)?;

    init_ffmpeg()?;

    let mut ictx =
        ffmpeg::format::input(&resolved_input).map_err(|source| ArtsciiVideoError::OpenInput {
            path: resolved_input.clone(),
            source,
        })?;

    let input_stream = ictx
        .streams()
        .best(ffmpeg::media::Type::Video)
        .ok_or(ArtsciiVideoError::NoVideoStream)?;

    let source_rate = config
        .frame_rate
        .and_then(fps_to_rational)
        .or_else(|| rational_pair(input_stream.avg_frame_rate()))
        .or_else(|| rational_pair(input_stream.rate()));

    let stream_index = input_stream.index();
    let context = ffmpeg::codec::context::Context::from_parameters(input_stream.parameters())?;
    let mut decoder = context.decoder().video()?;

    let dec_w = decoder.width();
    let dec_h = decoder.height();
    if dec_w == 0
        || dec_h == 0
        || dec_w > config.limits.max_frame_width
        || dec_h > config.limits.max_frame_height
    {
        return Err(ArtsciiVideoError::InvalidDimensions(format!(
            "decoded video frame {dec_w}x{dec_h} is empty or exceeds {}x{}",
            config.limits.max_frame_width, config.limits.max_frame_height
        )));
    }

    let mut scaler = ffmpeg::software::scaling::Context::get(
        decoder.format(),
        dec_w,
        dec_h,
        ffmpeg::format::Pixel::RGB24,
        dec_w,
        dec_h,
        ffmpeg::software::scaling::Flags::BILINEAR,
    )?;

    let max_frames = config.limits.max_frames;
    let mut frames = Vec::new();
    let mut decoded = ffmpeg::util::frame::Video::empty();
    let mut rgb_frame = ffmpeg::util::frame::Video::empty();
    let convert = config.convert.clone();

    for (stream, packet) in ictx.packets() {
        if stream.index() != stream_index {
            continue;
        }

        decoder.send_packet(&packet)?;
        while decoder.receive_frame(&mut decoded).is_ok() {
            if frames.len() >= max_frames {
                return Err(ArtsciiVideoError::FrameLimitExceeded { max_frames });
            }
            scaler.run(&decoded, &mut rgb_frame)?;
            let ascii = frame_to_ascii(&rgb_frame, &convert)?;
            frames.push(FrameConversion {
                frame_index: frames.len(),
                ascii,
            });
        }
    }

    decoder.send_eof()?;
    while decoder.receive_frame(&mut decoded).is_ok() {
        if frames.len() >= max_frames {
            return Err(ArtsciiVideoError::FrameLimitExceeded { max_frames });
        }
        scaler.run(&decoded, &mut rgb_frame)?;
        let ascii = frame_to_ascii(&rgb_frame, &convert)?;
        frames.push(FrameConversion {
            frame_index: frames.len(),
            ascii,
        });
    }

    let mut conversion = VideoConversion::new();
    conversion.input = resolved_input;
    conversion.frames = frames;
    conversion.output_mode = config.mode;
    conversion.preserve_audio = config.preserve_audio;
    conversion.frame_rate = source_rate;
    Ok(conversion)
}

fn frame_to_ascii(
    frame: &ffmpeg::util::frame::Video,
    config: &ConvertConfig,
) -> Result<AsciiResult> {
    let width = frame.width() as usize;
    let height = frame.height() as usize;
    let stride = frame.stride(0);
    let data = frame.data(0);

    let row_bytes = width.checked_mul(3).ok_or_else(|| {
        ArtsciiVideoError::InvalidFrameBuffer("frame row byte width overflows usize".to_string())
    })?;
    if stride < row_bytes {
        return Err(ArtsciiVideoError::InvalidFrameBuffer(format!(
            "frame stride ({stride}) is smaller than row byte width ({row_bytes})"
        )));
    }
    let required_bytes = height
        .checked_sub(1)
        .and_then(|last_row| last_row.checked_mul(stride))
        .and_then(|offset| offset.checked_add(row_bytes))
        .unwrap_or(0);
    if data.len() < required_bytes {
        return Err(ArtsciiVideoError::InvalidFrameBuffer(format!(
            "frame buffer ({} bytes) smaller than required ({required_bytes} bytes)",
            data.len()
        )));
    }

    let mut img = RgbImage::new(frame.width(), frame.height());
    let raw = img.as_mut();

    for y in 0..height {
        let src_start = y * stride;
        let dst_start = y * row_bytes;
        let Some(src) = data.get(src_start..src_start + row_bytes) else {
            return Err(ArtsciiVideoError::InvalidFrameBuffer(
                "source row slice out of bounds".to_string(),
            ));
        };
        let Some(dst) = raw.get_mut(dst_start..dst_start + row_bytes) else {
            return Err(ArtsciiVideoError::InvalidFrameBuffer(
                "destination row slice out of bounds".to_string(),
            ));
        };
        dst.copy_from_slice(src);
    }

    let dynamic = DynamicImage::ImageRgb8(img);
    Ok(convert_image(&dynamic, config)?)
}

fn rational_pair(value: ffmpeg::Rational) -> Option<(i32, i32)> {
    let num = value.numerator();
    let den = value.denominator();
    if num <= 0 || den <= 0 {
        None
    } else {
        Some((num, den))
    }
}

fn fps_to_rational(fps: f64) -> Option<(i32, i32)> {
    if !fps.is_finite() || fps <= 0.0 || fps > 1_000.0 {
        return None;
    }
    let scaled = (fps * 1000.0).round();
    if scaled >= 1.0 && scaled <= f64::from(i32::MAX) {
        Some((scaled as i32, 1000))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_pair_rejects_zero_and_negative_values() {
        assert_eq!(rational_pair(ffmpeg::Rational::new(0, 1)), None);
        assert_eq!(rational_pair(ffmpeg::Rational::new(30, 0)), None);
        assert_eq!(rational_pair(ffmpeg::Rational::new(-30, 1)), None);
        assert_eq!(rational_pair(ffmpeg::Rational::new(30, -1)), None);
        assert_eq!(rational_pair(ffmpeg::Rational::new(24, 1)), Some((24, 1)));
    }

    #[test]
    fn fps_to_rational_converts_valid_rates() {
        assert_eq!(fps_to_rational(29.97), Some((29_970, 1000)));
        assert_eq!(fps_to_rational(0.0), None);
        assert_eq!(fps_to_rational(-5.0), None);
        assert_eq!(fps_to_rational(f64::NAN), None);
    }
}
