//! Audio decoding and playback via FFmpeg and `cpal`.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ffmpeg_next as ffmpeg;

use crate::error::{ArtsciiVideoError, Result};

/// Play the audio track of the given video file through the default audio device.
///
/// Uses `ffmpeg` to decode the audio stream and `cpal` for playback.
/// Returns after the decoded audio has been consumed.
pub fn play_audio(input: &std::path::Path) -> Result<()> {
    ffmpeg::init().map_err(|err| ArtsciiVideoError::FfmpegInit(err.to_string()))?;

    let mut ictx = ffmpeg::format::input(input).map_err(|source| ArtsciiVideoError::OpenInput {
        path: input.to_path_buf(),
        source,
    })?;
    let audio_stream = ictx
        .streams()
        .best(ffmpeg::media::Type::Audio)
        .ok_or(ArtsciiVideoError::NoAudioStream)?;
    let audio_stream_index = audio_stream.index();

    let context = ffmpeg::codec::context::Context::from_parameters(audio_stream.parameters())?;
    let mut decoder = context.decoder().audio()?;

    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| ArtsciiVideoError::Audio("no output audio device available".to_string()))?;
    let supported = device
        .default_output_config()
        .map_err(|err| ArtsciiVideoError::Audio(err.to_string()))?;
    let config: cpal::StreamConfig = supported.into();

    let mut resampler = ffmpeg::software::resampling::Context::get(
        decoder.format(),
        decoder.channel_layout(),
        decoder.rate(),
        ffmpeg::format::Sample::F32(ffmpeg::format::sample::Type::Packed),
        decoder.channel_layout(),
        config.sample_rate,
    )?;

    let queue: Arc<Mutex<VecDeque<f32>>> = Arc::new(Mutex::new(VecDeque::new()));
    let stream_errored = Arc::new(AtomicBool::new(false));
    let err_flag = Arc::clone(&stream_errored);
    let err_fn = move |_err| {
        err_flag.store(true, Ordering::Relaxed);
    };
    let stream = match supported.sample_format() {
        cpal::SampleFormat::F32 => {
            let queue = Arc::clone(&queue);
            device
                .build_output_stream(
                    config,
                    move |data: &mut [f32], _| fill_f32(data, &queue),
                    err_fn,
                    None,
                )
                .map_err(|err| ArtsciiVideoError::Audio(err.to_string()))?
        }
        cpal::SampleFormat::I16 => {
            let queue = Arc::clone(&queue);
            device
                .build_output_stream(
                    config,
                    move |data: &mut [i16], _| fill_i16(data, &queue),
                    err_fn,
                    None,
                )
                .map_err(|err| ArtsciiVideoError::Audio(err.to_string()))?
        }
        cpal::SampleFormat::U16 => {
            let queue = Arc::clone(&queue);
            device
                .build_output_stream(
                    config,
                    move |data: &mut [u16], _| fill_u16(data, &queue),
                    err_fn,
                    None,
                )
                .map_err(|err| ArtsciiVideoError::Audio(err.to_string()))?
        }
        _ => {
            return Err(ArtsciiVideoError::Audio(
                "unsupported output sample format".to_string(),
            ));
        }
    };
    stream
        .play()
        .map_err(|err| ArtsciiVideoError::Audio(err.to_string()))?;

    let mut decoded = ffmpeg::util::frame::Audio::empty();
    let mut converted = ffmpeg::util::frame::Audio::empty();

    for (packet_stream, packet) in ictx.packets() {
        if stream_errored.load(Ordering::Relaxed) {
            break;
        }
        if packet_stream.index() != audio_stream_index {
            continue;
        }

        if decoder.send_packet(&packet).is_err() {
            break;
        }

        while decoder.receive_frame(&mut decoded).is_ok() {
            if resampler.run(&decoded, &mut converted).is_ok() {
                let data = converted.data(0);
                let mut samples = Vec::with_capacity(data.len() / 4);
                for chunk in data.as_chunks::<4>().0 {
                    samples.push(f32::from_ne_bytes(*chunk));
                }
                if let Ok(mut q) = queue.lock() {
                    q.extend(samples);
                } else {
                    return Ok(());
                }
            }
        }
    }

    while !stream_errored.load(Ordering::Relaxed)
        && queue.lock().map(|q| !q.is_empty()).unwrap_or(false)
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    Ok(())
}

fn fill_f32(data: &mut [f32], queue: &Arc<Mutex<VecDeque<f32>>>) {
    if let Ok(mut q) = queue.lock() {
        for sample in data.iter_mut() {
            *sample = q.pop_front().unwrap_or(0.0);
        }
    } else {
        data.fill(0.0);
    }
}

fn fill_i16(data: &mut [i16], queue: &Arc<Mutex<VecDeque<f32>>>) {
    if let Ok(mut q) = queue.lock() {
        for sample in data.iter_mut() {
            *sample = (q.pop_front().unwrap_or(0.0) * i16::MAX as f32) as i16;
        }
    } else {
        data.fill(0);
    }
}

fn fill_u16(data: &mut [u16], queue: &Arc<Mutex<VecDeque<f32>>>) {
    if let Ok(mut q) = queue.lock() {
        for sample in data.iter_mut() {
            let v = q.pop_front().unwrap_or(0.0).clamp(-1.0, 1.0);
            *sample = ((v + 1.0) * 0.5 * u16::MAX as f32) as u16;
        }
    } else {
        data.fill(u16::MAX / 2);
    }
}
