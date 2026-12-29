//! Audio decoding and bounded-queue playback via FFmpeg and `cpal`.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ffmpeg_next as ffmpeg;

use crate::error::{ArtsciiVideoError, Result};
use crate::{VideoLimits, init_ffmpeg};

struct BoundedAudioQueue {
    queue: Mutex<VecDeque<f32>>,
    space_available: Condvar,
    max_samples: usize,
}

impl BoundedAudioQueue {
    fn new(max_samples: usize) -> Self {
        let cap = max_samples.max(4_096);
        Self {
            queue: Mutex::new(VecDeque::with_capacity(cap.min(65_536))),
            space_available: Condvar::new(),
            max_samples: cap,
        }
    }

    fn push_samples(&self, samples: &[f32], stop: &AtomicBool) -> bool {
        let mut offset = 0;
        while offset < samples.len() {
            if stop.load(Ordering::Acquire) {
                return false;
            }
            let Ok(mut guard) = self.queue.lock() else {
                return false;
            };
            while guard.len() >= self.max_samples {
                if stop.load(Ordering::Acquire) {
                    return false;
                }
                let Ok((next, _)) = self
                    .space_available
                    .wait_timeout(guard, Duration::from_millis(20))
                else {
                    return false;
                };
                guard = next;
            }
            let available = self.max_samples - guard.len();
            let take = available.min(samples.len() - offset);
            guard.extend(&samples[offset..offset + take]);
            offset += take;
        }
        true
    }

    fn is_empty(&self) -> bool {
        self.queue.lock().map(|q| q.is_empty()).unwrap_or(true)
    }
}

/// Play the audio track of the given video file through the default audio device.
///
/// Uses `ffmpeg` to decode the audio stream and `cpal` for playback with a
/// bounded PCM queue. Returns after the decoded audio has been consumed.
pub fn play_audio(input: &Path) -> Result<()> {
    play_audio_with_cancel(
        input,
        Arc::new(AtomicBool::new(false)),
        VideoLimits::default().max_audio_queue_samples,
    )
}

/// Play the audio track of `input` until EOF or until `stop` is set to `true`.
///
/// Bounds the in-memory PCM queue to `max_queue_samples` to prevent unbounded
/// memory accumulation on long videos.
pub fn play_audio_with_cancel(
    input: &Path,
    stop: Arc<AtomicBool>,
    max_queue_samples: usize,
) -> Result<()> {
    init_ffmpeg()?;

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

    let queue = Arc::new(BoundedAudioQueue::new(max_queue_samples));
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
    let mut samples = Vec::new();

    for (packet_stream, packet) in ictx.packets() {
        if stop.load(Ordering::Acquire) || stream_errored.load(Ordering::Relaxed) {
            break;
        }
        if packet_stream.index() != audio_stream_index {
            continue;
        }

        if decoder.send_packet(&packet).is_err() {
            break;
        }

        while decoder.receive_frame(&mut decoded).is_ok() {
            if stop.load(Ordering::Acquire) || stream_errored.load(Ordering::Relaxed) {
                break;
            }
            if resampler.run(&decoded, &mut converted).is_ok() {
                let data = converted.data(0);
                samples.clear();
                samples.reserve(data.len() / 4);
                for chunk in data.as_chunks::<4>().0 {
                    samples.push(f32::from_ne_bytes(*chunk));
                }
                if !queue.push_samples(&samples, &stop) {
                    return Ok(());
                }
            }
        }
    }

    while !stop.load(Ordering::Acquire)
        && !stream_errored.load(Ordering::Relaxed)
        && !queue.is_empty()
    {
        std::thread::sleep(Duration::from_millis(20));
    }

    Ok(())
}

fn fill_f32(data: &mut [f32], queue: &BoundedAudioQueue) {
    if let Ok(mut q) = queue.queue.try_lock() {
        for sample in data.iter_mut() {
            *sample = q.pop_front().unwrap_or(0.0);
        }
        queue.space_available.notify_one();
    } else {
        data.fill(0.0);
    }
}

fn fill_i16(data: &mut [i16], queue: &BoundedAudioQueue) {
    if let Ok(mut q) = queue.queue.try_lock() {
        for sample in data.iter_mut() {
            *sample = (q.pop_front().unwrap_or(0.0) * i16::MAX as f32) as i16;
        }
        queue.space_available.notify_one();
    } else {
        data.fill(0);
    }
}

fn fill_u16(data: &mut [u16], queue: &BoundedAudioQueue) {
    if let Ok(mut q) = queue.queue.try_lock() {
        for sample in data.iter_mut() {
            let v = q.pop_front().unwrap_or(0.0).clamp(-1.0, 1.0);
            *sample = ((v + 1.0) * 0.5 * u16::MAX as f32) as u16;
        }
        queue.space_available.notify_one();
    } else {
        data.fill(u16::MAX / 2);
    }
}
