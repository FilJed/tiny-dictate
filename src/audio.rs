use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rubato::{FftFixedInOut, Resampler};
use std::fs::File;
use std::sync::mpsc::Sender;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Декодирует любой аудиофайл (mp3, wav, ogg, flac, m4a) в моно f32 16кГц
pub fn load_audio_16k(path: &str) -> Result<Vec<f32>> {
    let file = File::open(path).with_context(|| format!("Не открывается файл: {}", path))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let probed = symphonia::default::get_probe().format(
        &Hint::new(),
        mss,
        &FormatOptions::default(),
        &MetadataOptions::default(),
    )?;

    let mut format = probed.format;
    let track = format.default_track().context("Аудиодорожка не найдена")?;
    let sample_rate = track.codec_params.sample_rate.unwrap_or(16000);
    let channels = track.codec_params.channels.map(|c| c.count()).unwrap_or(1);

    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())?;

    let mut mono_samples = Vec::new();
    while let Ok(packet) = format.next_packet() {
        if let Ok(decoded) = decoder.decode(&packet) {
            let mut sample_buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, *decoded.spec());
            sample_buf.copy_interleaved_ref(decoded);
            for frame in sample_buf.samples().chunks(channels) {
                let sum: f32 = frame.iter().sum();
                mono_samples.push(sum / channels as f32);
            }
        }
    }

    if sample_rate == 16000 {
        return Ok(mono_samples);
    }
    resample_to_16k(&mono_samples, sample_rate)
}

fn resample_to_16k(input: &[f32], src_rate: u32) -> Result<Vec<f32>> {
    let mut resampler = FftFixedInOut::<f32>::new(src_rate as usize, 16000, 1024, 1)?;
    let mut output = Vec::with_capacity(input.len() * 16000 / src_rate as usize);
    let chunk_size = resampler.input_frames_next();

    for chunk in input.chunks(chunk_size) {
        let mut padded = chunk.to_vec();
        padded.resize(chunk_size, 0.0);
        let res = resampler.process(&[padded], None)?;
        output.extend_from_slice(&res[0]);
    }
    Ok(output)
}

/// Запускает запись с микрофона по умолчанию и шлет чанки по 16кГц в канал
pub fn start_mic_stream(tx: Sender<Vec<f32>>) -> Result<cpal::Stream> {
    let host = cpal::default_host();
    let device = host.default_input_device().context("Микрофон не найден")?;
    let config = device.default_input_config()?;
    let src_rate = config.sample_rate().0;
    let channels = config.channels() as usize;

    let stream = device.build_input_stream(
        &config.into(),
        move |data: &[f32], _: &cpal::InputCallbackInfo| {
            let mut mono = Vec::with_capacity(data.len() / channels);
            for frame in data.chunks(channels) {
                mono.push(frame.iter().sum::<f32>() / channels as f32);
            }
            // Простая линейная децимация для минимальной задержки в лайве (обычно 48кГц -> 16кГц)
            let pcm_16k = if src_rate == 16000 {
                mono
            } else {
                let ratio = src_rate as f32 / 16000.0;
                let out_len = (mono.len() as f32 / ratio) as usize;
                (0..out_len)
                    .map(|i| mono[(i as f32 * ratio) as usize])
                    .collect()
            };
            let _ = tx.send(pcm_16k);
        },

        |err| eprintln!("Ошибка аудиопотока: {}", err),
        None,
    )?;
    stream.play()?;
    Ok(stream)
}
