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
}

/// Opens the default output device at its own rate and format, and the
/// mixer that feeds it. `None` (after a message) without one.
pub fn open(settings: Settings) -> Option<(Arc<Mutex<Mixer>>, Output)> {
    #[cfg(feature = "sound")]
    {
        match device::open(settings) {
            Ok(opened) => Some(opened),
            Err(e) => {
                eprintln!("no sound: {e}");
                None
            }
        }
    }
    #[cfg(not(feature = "sound"))]
    {
        let _ = settings;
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

    pub fn open(settings: Settings) -> Result<(Arc<Mutex<Mixer>>, Output)> {
        let host = cpal::default_host();
        let device = host.default_output_device().context("no output device")?;
        let supported = device.default_output_config()?;
        let format = supported.sample_format();
        let mut config: StreamConfig = supported.into();
        if config.sample_rate == 0 {
            config.sample_rate = SPEED;
        }
        let mixer = Arc::new(Mutex::new(Mixer::new(config.sample_rate, settings)));
        let stream = match format {
            SampleFormat::F32 => stream::<f32>(&device, &config, mixer.clone())?,
            SampleFormat::I16 => stream::<i16>(&device, &config, mixer.clone())?,
            SampleFormat::U16 => stream::<u16>(&device, &config, mixer.clone())?,
            SampleFormat::I32 => stream::<i32>(&device, &config, mixer.clone())?,
            other => anyhow::bail!("unsupported sample format {other}"),
        };
        stream.play()?;
        Ok((mixer, Output { _stream: stream }))
    }

    /// Each callback mixes the frames asked for in stereo, then gives the
    /// device's first channel the left side, its second the right, and
    /// silence to the others (a mono device gets their mean).
    fn stream<T>(device: &cpal::Device, config: &StreamConfig, mixer: Arc<Mutex<Mixer>>) -> Result<cpal::Stream>
    where
        T: SizedSample + FromSample<f32>,
    {
        let channels = config.channels.max(1) as usize;
        let mut stereo = Vec::new();
        let stream = device.build_output_stream(
            *config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let frames = data.len() / channels;
                stereo.clear();
                stereo.resize(frames * 2, 0.0f32);
                if let Ok(mut m) = mixer.lock() {
                    m.mix(&mut stereo);
                }
                for (f, frame) in data.chunks_mut(channels).enumerate() {
                    let (l, r) = (stereo[f * 2], stereo[f * 2 + 1]);
                    for (c, out) in frame.iter_mut().enumerate() {
                        let v = match (channels, c) {
                            (1, _) => (l + r) * 0.5,
                            (_, 0) => l,
                            (_, 1) => r,
                            _ => 0.0,
                        };
                        *out = T::from_sample(v);
                    }
                }
            },
            |e| eprintln!("sound: {e}"),
            None,
        )?;
        Ok(stream)
    }
}
