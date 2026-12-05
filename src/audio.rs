use anyhow::{Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ogg::reading::PacketReader;
use opusic_sys::{
    opus_decode_float, opus_decoder_create, opus_decoder_destroy, OPUS_APPLICATION_VOIP, OPUS_OK,
};
use rubato::{FftFixedInOut, Resampler};
use std::fs::File;
use std::sync::mpsc::Sender;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Декодирует аудиофайл в моно f32 16кГц (нативный libopus для .ogg/.opus + symphonia для остальных)
pub fn load_audio_16k(path: &str) -> Result<Vec<f32>> {
    let _ = OPUS_APPLICATION_VOIP;
    let lower = path.to_lowercase();
    if lower.ends_with(".opus") {
        return decode_ogg_opus_16k(path);
    }
    if lower.ends_with(".ogg") {
        if let Ok(pcm) = decode_ogg_opus_16k(path) {
            if !pcm.is_empty() {
                return Ok(pcm);
            }
        }
    }
    decode_symphonia_16k(path)
}

fn decode_ogg_opus_16k(path: &str) -> Result<Vec<f32>> {
    let file = File::open(path).with_context(|| format!("Не открывается файл: {}", path))?;
    let mut reader = PacketReader::new(file);

    let mut err: i32 = 0;
    let decoder = unsafe { opus_decoder_create(16000, 1, &mut err) };
    if decoder.is_null() || err != OPUS_OK {
        anyhow::bail!("Ошибка инициализации libopus (код {})", err);
    }

    struct DecoderGuard(*mut opusic_sys::OpusDecoder);
    impl Drop for DecoderGuard {
        fn drop(&mut self) {
            unsafe { opus_decoder_destroy(self.0) };
        }
    }
    let _guard = DecoderGuard(decoder);

    let mut pcm_out = Vec::new();
    let mut frame_buf = vec![0.0f32; 5760];
    let mut pre_skip: usize = 0;

    while let Some(packet) = reader.read_packet()? {
        let data = &packet.data;
        if data.starts_with(b"OpusHead") {
            if data.len() >= 12 {
                let skip_48k = u16::from_le_bytes([data[10], data[11]]) as usize;
                pre_skip = skip_48k / 3;
            }
            continue;
        }
        if data.starts_with(b"OpusTags") || data.is_empty() {
            continue;
        }

        let decoded_samples = unsafe {
            opus_decode_float(
                decoder,
                data.as_ptr(),
                data.len() as i32,
                frame_buf.as_mut_ptr(),
                frame_buf.len() as i32,
                0,
            )
        };
        if decoded_samples > 0 {
            pcm_out.extend_from_slice(&frame_buf[..decoded_samples as usize]);
        }
    }

    if pcm_out.is_empty() {
        anyhow::bail!("В OGG-контейнере не найдены пакеты Opus");
    }
    if pre_skip > 0 && pre_skip < pcm_out.len() {
        pcm_out.drain(..pre_skip);
    }
    Ok(pcm_out)
}

fn decode_symphonia_16k(path: &str) -> Result<Vec<f32>> {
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

