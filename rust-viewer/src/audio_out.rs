//! The sound output: the system's default device, fed by
//! [`crate::audio::Mixer`] from its own thread (`snd_sdl.c`'s role). With
//! the `sound` feature off, or without a device, there is no output and
//! the viewer runs silently, as DarkPlacesRM does with `-nosound`.

use std::sync::{Arc, Mutex};

use crate::audio::{Mixer, Settings};

/// `snd_speed`: the rate asked for when the device accepts any.
#[cfg_attr(not(feature = "sound"), allow(dead_code))]
const SPEED: u32 = 48000;

/// The playing stream; sound stops when it is dropped.
pub struct Output {
    #[cfg(feature = "sound")]
    _stream: cpal::Stream,
    /// `snd_channels` when it opened, to reopen when it changes.
    pub requested: u8,
}

/// Opens the default output device and the mixer that feeds it. `None`
/// (after a message) without one. See [`reopen`].
pub fn open(settings: Settings) -> Option<(Arc<Mutex<Mixer>>, Output)> {
    let mixer = Arc::new(Mutex::new(Mixer::new(SPEED, settings)));
    let output = reopen(mixer.clone(), settings.channels)?;
    Some((mixer, output))
}

/// Opens the default output device for `mixer`, at the device's rate,
/// with `channels` (`snd_channels`) when it takes that many, else its
/// own count; the mixer is told the rate and the channels. A running
/// game keeps its mixer: the old output is to be dropped first. `None`
/// (after a message) without a device.
pub fn reopen(mixer: Arc<Mutex<Mixer>>, channels: u8) -> Option<Output> {
    #[cfg(feature = "sound")]
    {
        match device::start(mixer, channels) {
            Ok(stream) => Some(Output { _stream: stream, requested: channels }),
            Err(e) => {
                eprintln!("no sound: {e}");
                None
            }
        }
    }
    #[cfg(not(feature = "sound"))]
    {
        let _ = (mixer, channels);
        eprintln!("no sound: built without the `sound` feature");
        None
    }
}

#[cfg(feature = "sound")]
mod device {
    use super::*;
    use anyhow::{Context, Result};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};

    const FORMATS: [SampleFormat; 4] = [SampleFormat::F32, SampleFormat::I16, SampleFormat::U16, SampleFormat::I32];

    pub fn start(mixer: Arc<Mutex<Mixer>>, channels: u8) -> Result<cpal::Stream> {
        let host = cpal::default_host();
        let device = host.default_output_device().context("no output device")?;
        let default = device.default_output_config()?;
        let rate = if default.sample_rate() == 0 { SPEED } else { default.sample_rate() };
        let wanted = u16::from(channels.max(1));
        // The default configuration when it has the channels; else the
        // smallest count of at least `wanted` at the same rate (a sound
        // server offers 8 channels on a card set up for 7.1).
        let supported = if default.channels() >= wanted {
            default
        } else {
            device
                .supported_output_configs()?
                .filter(|r| r.channels() >= wanted && FORMATS.contains(&r.sample_format()) && r.min_sample_rate() <= rate && rate <= r.max_sample_rate())
                .min_by_key(|r| (r.channels(), r.sample_format() != SampleFormat::F32))
                .map_or(default, |r| r.with_sample_rate(rate))
        };
        let format = supported.sample_format();
        let mut config: StreamConfig = supported.into();
        if config.sample_rate == 0 {
            config.sample_rate = SPEED;
        }
        if let Ok(mut m) = mixer.lock() {
            m.set_rate(config.sample_rate);
            m.device_channels = config.channels.max(1) as usize;
            eprintln!("sound: {} device channels, {} speakers mixed, {} Hz", config.channels, m.speakers().len(), config.sample_rate);
        }
        let stream = match format {
            SampleFormat::F32 => stream::<f32>(&device, &config, mixer)?,
            SampleFormat::I16 => stream::<i16>(&device, &config, mixer)?,
            SampleFormat::U16 => stream::<u16>(&device, &config, mixer)?,
            SampleFormat::I32 => stream::<i32>(&device, &config, mixer)?,
            other => anyhow::bail!("unsupported sample format {other}"),
        };
        stream.play()?;
        Ok(stream)
    }

    /// Each callback mixes the frames asked for over the mixer's
    /// speakers, then gives each its device channel
    /// ([`crate::audio::device_order`]); the others are silent. A mono
    /// mix goes to the first two channels.
    fn stream<T>(device: &cpal::Device, config: &StreamConfig, mixer: Arc<Mutex<Mixer>>) -> Result<cpal::Stream>
    where
        T: SizedSample + FromSample<f32>,
    {
        let channels = config.channels.max(1) as usize;
        let mut mixed = Vec::new();
        let stream = device.build_output_stream(
            *config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let frames = data.len() / channels;
                let (mut n, mut order) = (1, [0; crate::audio::MAX_SPEAKERS]);
                mixed.clear();
                if let Ok(mut m) = mixer.lock() {
                    n = m.speakers().len();
                    order = crate::audio::device_order(n, m.settings.channel_layout);
                    mixed.resize(frames * n, 0.0f32);
                    m.mix(&mut mixed);
                } else {
                    mixed.resize(frames, 0.0f32);
                }
                for (f, frame) in data.chunks_mut(channels).enumerate() {
                    let mut out = [0.0f32; crate::audio::MAX_SPEAKERS];
                    let speakers = &mixed[f * n..(f + 1) * n];
                    if n == 1 {
                        out[0] = speakers[0];
                        out[1] = speakers[0];
                    } else {
                        for (i, &v) in speakers.iter().enumerate() {
                            out[order[i]] = v;
                        }
                    }
                    for (c, sample) in frame.iter_mut().enumerate() {
                        *sample = T::from_sample(out.get(c).copied().unwrap_or(0.0));
                    }
                }
            },
            |e| eprintln!("sound: {e}"),
            None,
        )?;
        Ok(stream)
    }
}
