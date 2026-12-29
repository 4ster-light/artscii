//! Rendering converted ASCII video frames to terminal, GIF, or MP4.

use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use artscii_core::fs::{ReservedTempPath, TempOutputFile};
use ffmpeg_next as ffmpeg;
use font8x8::UnicodeFonts;
use gif::{Encoder, Frame, Repeat};
use image::{ImageBuffer, Rgb, RgbImage};

use crate::error::{ArtsciiVideoError, Result};
use crate::{VideoConversion, VideoOutputMode, init_ffmpeg};

/// Which video codec was selected during MP4 encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoCodecUsed {
    /// H.264 (`libx264`, `libopenh264`, or hardware encoder).
    H264,
    /// MPEG-4 Part 2 fallback used when no H.264 encoder is linked.
    Mpeg4Fallback,
}

/// Diagnostic metadata returned after rendering a video.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderReport {
    /// Video codec selected when rendering MP4; `None` for terminal/GIF modes.
    pub codec: Option<VideoCodecUsed>,
}

/// Render a [`VideoConversion`] to the chosen output format.
///
/// Dispatches to terminal playback, GIF export, or MP4 export depending on the
/// conversion's [`VideoOutputMode`].
pub fn encode_video(conversion: &VideoConversion, output: Option<&Path>) -> Result<()> {
    encode_video_with_report(conversion, output).map(|_| ())
}

/// Render a [`VideoConversion`] to the chosen output format and return a
/// [`RenderReport`] with structured diagnostics (such as whether MP4 fell back
/// to MPEG-4 Part 2).
pub fn encode_video_with_report(
    conversion: &VideoConversion,
    output: Option<&Path>,
) -> Result<RenderReport> {
    match conversion.output_mode {
        VideoOutputMode::Terminal => {
            let mut stdout = io::stdout().lock();
            write_terminal_to(conversion, &mut stdout)?;
            Ok(RenderReport::default())
        }
        VideoOutputMode::Gif => {
            write_gif(conversion, output)?;
            Ok(RenderReport::default())
        }
        VideoOutputMode::Mp4 => {
            let codec = write_mp4(conversion, output)?;
            Ok(RenderReport { codec: Some(codec) })
        }
    }
}

#[cfg(feature = "audio")]
struct AudioThreadGuard {
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

#[cfg(feature = "audio")]
impl Drop for AudioThreadGuard {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Render frames in terminal mode to an arbitrary [`Write`] sink.
pub fn write_terminal_to<W: Write>(conversion: &VideoConversion, writer: &mut W) -> Result<()> {
    let frame_delay = frame_delay(conversion.frame_rate);

    // Audio playback needs cpal; without the `audio` feature, terminal output is
    // silent and `--preserve-audio` only affects MP4 output.
    #[cfg(feature = "audio")]
    let _audio_guard = if conversion.preserve_audio {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let thread_stop = std::sync::Arc::clone(&stop);
        let input = conversion.input.clone();
        let max_samples = crate::VideoLimits::default().max_audio_queue_samples;
        let handle = std::thread::spawn(move || {
            let _ = crate::audio::play_audio_with_cancel(&input, thread_stop, max_samples);
        });
        Some(AudioThreadGuard {
            stop,
            handle: Some(handle),
        })
    } else {
        None
    };

    for frame in &conversion.frames {
        write!(writer, "\x1b[2J\x1b[H{}", frame.ascii.to_plain_text())?;
        writer.flush()?;
        std::thread::sleep(frame_delay);
    }

    Ok(())
}

fn gif_dimensions(ascii_width: usize, ascii_height: usize) -> Result<(u16, u16)> {
    const CELL: u32 = 8;
    let w = u32::try_from(ascii_width)
        .ok()
        .and_then(|v| v.checked_mul(CELL))
        .and_then(|v| u16::try_from(v).ok())
        .filter(|&v| v > 0)
        .ok_or_else(|| {
            ArtsciiVideoError::InvalidDimensions(format!(
                "GIF width for {ascii_width} columns exceeds u16::MAX or is zero"
            ))
        })?;
    let h = u32::try_from(ascii_height)
        .ok()
        .and_then(|v| v.checked_mul(CELL))
        .and_then(|v| u16::try_from(v).ok())
        .filter(|&v| v > 0)
        .ok_or_else(|| {
            ArtsciiVideoError::InvalidDimensions(format!(
                "GIF height for {ascii_height} rows exceeds u16::MAX or is zero"
            ))
        })?;
    Ok((w, h))
}

fn write_gif(conversion: &VideoConversion, output: Option<&Path>) -> Result<()> {
    let path = output.ok_or(ArtsciiVideoError::MissingOutputPath("gif"))?;
    let first = conversion
        .frames
        .first()
        .ok_or(ArtsciiVideoError::NoFrames)?;

    let (width, height) = gif_dimensions(first.ascii.width, first.ascii.height)?;
    let pixel_count = usize::from(width)
        .checked_mul(usize::from(height))
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| {
            ArtsciiVideoError::InvalidDimensions("GIF frame buffer size overflows usize".into())
        })?;

    let mut temp = TempOutputFile::create_sibling(path)?;
    {
        let mut encoder = Encoder::new(temp.file_mut(), width, height, &[])?;
        encoder.set_repeat(Repeat::Infinite)?;

        for frame in &conversion.frames {
            let rgb = render_ascii_frame(&frame.ascii)?;
            let mut buffer = Vec::with_capacity(pixel_count);
            for px in rgb.pixels() {
                buffer.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            let mut gif_frame = Frame::from_rgba_speed(width, height, &mut buffer, 10);
            gif_frame.delay = gif_delay(conversion.frame_rate);
            encoder.write_frame(&gif_frame)?;
        }
    }
    temp.persist()?;

    Ok(())
}

/// Clear `codec_tag` on an output stream's `AVCodecParameters` so FFmpeg picks
/// a container-appropriate tag when remuxing an audio stream.
#[allow(unsafe_code)]
fn clear_codec_tag(stream: &mut ffmpeg::StreamMut<'_>) {
    // SAFETY: `stream` is mutably borrowed and owns a valid `AVCodecParameters`
    // for the duration of this call; `as_mut_ptr` yields the underlying FFmpeg
    // pointer, we verify it is non-null before dereferencing, and `codec_tag`
    // is a plain `u32` field with no aliasing Rust references.
    unsafe {
        let ptr = stream.parameters().as_mut_ptr();
        if !ptr.is_null() {
            (*ptr).codec_tag = 0;
        }
    }
}

fn mp4_dimensions(ascii_width: usize, ascii_height: usize) -> Result<(u32, u32)> {
    const CELL: u32 = 8;
    let w = u32::try_from(ascii_width)
        .ok()
        .and_then(|v| v.checked_mul(CELL))
        .filter(|&v| v > 0)
        .ok_or_else(|| {
            ArtsciiVideoError::InvalidDimensions(format!(
                "MP4 width for {ascii_width} columns overflows u32 or is zero"
            ))
        })?;
    let h = u32::try_from(ascii_height)
        .ok()
        .and_then(|v| v.checked_mul(CELL))
        .filter(|&v| v > 0)
        .ok_or_else(|| {
            ArtsciiVideoError::InvalidDimensions(format!(
                "MP4 height for {ascii_height} rows overflows u32 or is zero"
            ))
        })?;
    Ok((w, h))
}

fn write_mp4(conversion: &VideoConversion, output: Option<&Path>) -> Result<VideoCodecUsed> {
    let path = output.ok_or(ArtsciiVideoError::MissingOutputPath("mp4"))?;
    let first = conversion
        .frames
        .first()
        .ok_or(ArtsciiVideoError::NoFrames)?;

    init_ffmpeg()?;

    let (width, height) = mp4_dimensions(first.ascii.width, first.ascii.height)?;
    let (fps_num, fps_den) = conversion
        .frame_rate
        .filter(|&(num, den)| num > 0 && den > 0)
        .unwrap_or((30, 1));

    let temp = ReservedTempPath::create_sibling(path)?;
    let codec_used = {
        let mut octx = ffmpeg::format::output(temp.path()).map_err(|source| {
            ArtsciiVideoError::CreateOutput {
                path: path.to_path_buf(),
                source,
            }
        })?;
        let global_header = octx
            .format()
            .flags()
            .contains(ffmpeg::format::Flags::GLOBAL_HEADER);
        // Prefer H.264 (libx264/openh264 when the ffmpeg build has them) and fall
        // back to MPEG-4 Part 2, which every ffmpeg ships. The portable static
        // builds link no external encoder libraries, so they take the fallback.
        let (codec, codec_used) = match ffmpeg::encoder::find(ffmpeg::codec::Id::H264) {
            Some(codec) => (codec, VideoCodecUsed::H264),
            None => (
                ffmpeg::encoder::find(ffmpeg::codec::Id::MPEG4)
                    .ok_or(ArtsciiVideoError::NoVideoEncoder)?,
                VideoCodecUsed::Mpeg4Fallback,
            ),
        };
        let mut encoder = ffmpeg::codec::context::Context::new_with_codec(codec)
            .encoder()
            .video()?;
        encoder.set_width(width);
        encoder.set_height(height);
        encoder.set_format(ffmpeg::format::Pixel::YUV420P);
        encoder.set_time_base((fps_den, fps_num));
        encoder.set_max_b_frames(0);
        if global_header {
            encoder.set_flags(ffmpeg::codec::Flags::GLOBAL_HEADER);
        }
        let mut encoder = encoder.open_as(codec)?;
        let video_tb = ffmpeg::Rational::new(fps_den, fps_num);
        let video_stream_index;
        {
            let mut video_stream = octx.add_stream(codec)?;
            video_stream.set_parameters(&encoder);
            video_stream.set_time_base(video_tb);
            video_stream_index = video_stream.index();
        }

        let mut audio_stream_index = None;
        let mut input_audio_time_base = None;
        if conversion.preserve_audio {
            let ictx = ffmpeg::format::input(&conversion.input).map_err(|source| {
                ArtsciiVideoError::OpenInput {
                    path: conversion.input.clone(),
                    source,
                }
            })?;
            if let Some(istream) = ictx.streams().best(ffmpeg::media::Type::Audio) {
                input_audio_time_base = Some(istream.time_base());
                let output_audio_index;
                {
                    let mut ostream = octx.add_stream(None)?;
                    ostream.set_parameters(istream.parameters());
                    clear_codec_tag(&mut ostream);
                    ostream.set_time_base(istream.time_base());
                    output_audio_index = ostream.index();
                }
                audio_stream_index = Some((istream.index(), output_audio_index));
            }
        }

        octx.write_header()?;

        let video_ost_tb = octx
            .stream(video_stream_index)
            .ok_or(ArtsciiVideoError::MissingOutputStream("video"))?
            .time_base();

        let mut scaler = ffmpeg::software::scaling::Context::get(
            ffmpeg::format::Pixel::RGB24,
            width,
            height,
            ffmpeg::format::Pixel::YUV420P,
            width,
            height,
            ffmpeg::software::scaling::Flags::BILINEAR,
        )?;

        for (frame_pts, frame) in (0_i64..).zip(conversion.frames.iter()) {
            let rgb = render_ascii_frame(&frame.ascii)?;
            let mut input =
                ffmpeg::util::frame::Video::new(ffmpeg::format::Pixel::RGB24, width, height);
            copy_rgb_to_ffmpeg(&rgb, &mut input)?;
            let mut yuv =
                ffmpeg::util::frame::Video::new(ffmpeg::format::Pixel::YUV420P, width, height);
            scaler.run(&input, &mut yuv)?;
            yuv.set_pts(Some(frame_pts));
            encoder.send_frame(&yuv)?;

            let mut packet = ffmpeg::Packet::empty();
            while encoder.receive_packet(&mut packet).is_ok() {
                packet.set_stream(video_stream_index);
                packet.set_time_base(video_tb);
                packet.rescale_ts(video_tb, video_ost_tb);
                packet.write_interleaved(&mut octx)?;
            }
        }

        encoder.send_eof()?;
        let mut packet = ffmpeg::Packet::empty();
        while encoder.receive_packet(&mut packet).is_ok() {
            packet.set_stream(video_stream_index);
            packet.set_time_base(video_tb);
            packet.rescale_ts(video_tb, video_ost_tb);
            packet.write_interleaved(&mut octx)?;
        }

        if let (Some((input_audio_index, output_audio_index)), Some(input_tb)) =
            (audio_stream_index, input_audio_time_base)
        {
            let mut ictx = ffmpeg::format::input(&conversion.input).map_err(|source| {
                ArtsciiVideoError::OpenInput {
                    path: conversion.input.clone(),
                    source,
                }
            })?;
            let audio_ost_tb = octx
                .stream(output_audio_index)
                .ok_or(ArtsciiVideoError::MissingOutputStream("audio"))?
                .time_base();
            for (stream, mut packet) in ictx.packets() {
                if stream.index() != input_audio_index {
                    continue;
                }
                packet.set_time_base(input_tb);
                packet.set_position(-1);
                packet.set_stream(output_audio_index);
                packet.rescale_ts(input_tb, audio_ost_tb);
                packet.write_interleaved(&mut octx)?;
            }
        }

        octx.write_trailer()?;
        codec_used
    };

    temp.persist()?;
    Ok(codec_used)
}

fn frame_delay(frame_rate: Option<(i32, i32)>) -> Duration {
    let fps = frame_rate
        .filter(|&(num, den)| num > 0 && den > 0)
        .map(|(num, den)| f64::from(num) / f64::from(den))
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(30.0)
        .max(1.0);
    Duration::from_secs_f64(1.0 / fps)
}

fn gif_delay(frame_rate: Option<(i32, i32)>) -> u16 {
    let fps = frame_rate
        .filter(|&(num, den)| num > 0 && den > 0)
        .map(|(num, den)| f64::from(num) / f64::from(den))
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(30.0)
        .max(1.0);
    let centiseconds = (100.0 / fps).round().clamp(1.0, f64::from(u16::MAX));
    centiseconds as u16
}

fn render_ascii_frame(ascii: &artscii_img::AsciiResult) -> Result<RgbImage> {
    let (img_w, img_h) = mp4_dimensions(ascii.width, ascii.height)?;
    let cell_w = 8u32;
    let cell_h = 8u32;
    let mut image = ImageBuffer::from_pixel(img_w, img_h, Rgb([0, 0, 0]));

    for y in 0..ascii.height {
        for x in 0..ascii.width {
            let Some(i) = y.checked_mul(ascii.width).and_then(|r| r.checked_add(x)) else {
                continue;
            };
            let Some(&ch) = ascii.chars.get(i) else {
                continue;
            };
            let rgb = ascii.colors.get(i).copied().unwrap_or(Rgb([255, 255, 255]));
            let fg = if ascii.colored {
                rgb
            } else {
                let gray =
                    (0.299 * rgb[0] as f32 + 0.587 * rgb[1] as f32 + 0.114 * rgb[2] as f32) as u8;
                image::Rgb([gray, gray, gray])
            };
            draw_glyph(&mut image, x as u32 * cell_w, y as u32 * cell_h, ch, fg);
        }
    }

    Ok(image)
}

fn draw_glyph(image: &mut RgbImage, x: u32, y: u32, ch: char, color: Rgb<u8>) {
    let glyph = font8x8::BASIC_FONTS.get(ch).unwrap_or([0; 8]);
    for (row, bits) in glyph.iter().enumerate() {
        for col in 0..8 {
            if (bits >> col) & 1 == 1 {
                let px = x + col;
                let py = y + row as u32;
                if px < image.width() && py < image.height() {
                    image.put_pixel(px, py, color);
                }
            }
        }
    }
}

fn copy_rgb_to_ffmpeg(src: &RgbImage, dst: &mut ffmpeg::util::frame::Video) -> Result<()> {
    let stride = dst.stride(0);
    let data = dst.data_mut(0);
    let row_bytes = (src.width() as usize).checked_mul(3).ok_or_else(|| {
        ArtsciiVideoError::InvalidFrameBuffer("RGB row byte width overflows usize".into())
    })?;
    if stride < row_bytes {
        return Err(ArtsciiVideoError::InvalidFrameBuffer(format!(
            "FFmpeg frame stride ({stride}) smaller than row width ({row_bytes})"
        )));
    }
    let raw = src.as_raw();
    for y in 0..src.height() as usize {
        let src_start = y * row_bytes;
        let dst_start = y * stride;
        let Some(src_row) = raw.get(src_start..src_start + row_bytes) else {
            return Err(ArtsciiVideoError::InvalidFrameBuffer(
                "RGB source row out of bounds".into(),
            ));
        };
        let Some(dst_row) = data.get_mut(dst_start..dst_start + row_bytes) else {
            return Err(ArtsciiVideoError::InvalidFrameBuffer(
                "FFmpeg destination row out of bounds".into(),
            ));
        };
        dst_row.copy_from_slice(src_row);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use artscii_img::AsciiResult;

    use super::*;
    use crate::FrameConversion;

    #[test]
    fn gif_dimensions_reject_zero_and_u16_overflow() {
        assert!(gif_dimensions(0, 10).is_err());
        assert!(gif_dimensions(10, 0).is_err());
        // 8192 * 8 == 65536 > u16::MAX (65535)
        assert!(gif_dimensions(8192, 10).is_err());
        assert_eq!(gif_dimensions(8191, 10).unwrap(), (65528, 80));
    }

    #[test]
    fn frame_and_gif_delay_handle_invalid_rates() {
        assert_eq!(gif_delay(Some((0, 1))), 3);
        assert_eq!(gif_delay(Some((-30, 1))), 3);
        assert_eq!(gif_delay(Some((25, 1))), 4);
        assert!(frame_delay(Some((-1, 1))) > Duration::ZERO);
    }

    #[test]
    fn write_terminal_to_writes_frames_to_custom_writer() {
        let mut conv = VideoConversion::new();
        conv.frame_rate = Some((1000, 1));
        conv.frames.push(FrameConversion {
            frame_index: 0,
            ascii: AsciiResult {
                width: 2,
                height: 1,
                chars: vec!['.', '@'],
                colors: vec![Rgb([0, 0, 0]), Rgb([255, 255, 255])],
                colored: false,
            },
        });
        let mut out = Vec::new();
        write_terminal_to(&conv, &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "\x1b[2J\x1b[H.@\n");
    }

    #[test]
    fn write_gif_writes_atomically_and_rejects_missing_path() {
        let conv = VideoConversion {
            output_mode: VideoOutputMode::Gif,
            ..VideoConversion::new()
        };
        assert!(matches!(
            encode_video(&conv, None),
            Err(ArtsciiVideoError::MissingOutputPath("gif"))
        ));

        let mut conv_with_frame = VideoConversion::new();
        conv_with_frame.output_mode = VideoOutputMode::Gif;
        conv_with_frame.frames.push(FrameConversion {
            frame_index: 0,
            ascii: AsciiResult {
                width: 2,
                height: 2,
                chars: vec!['.', ':', '8', '@'],
                colors: vec![
                    Rgb([255, 0, 0]),
                    Rgb([0, 255, 0]),
                    Rgb([0, 0, 255]),
                    Rgb([255, 255, 255]),
                ],
                colored: true,
            },
        });

        let dir =
            std::env::temp_dir().join(format!("artscii-video-gif-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("out.gif");

        encode_video(&conv_with_frame, Some(&target)).unwrap();
        let bytes = std::fs::read(&target).unwrap();
        assert!(bytes.starts_with(b"GIF89a") || bytes.starts_with(b"GIF87a"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
