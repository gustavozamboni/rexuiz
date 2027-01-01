//! What a frame's passes cost on the GPU, for the frame profile
//! (`REXUIZ_FRAME_PROFILE`, [`crate::profile`]): the GPU writes its clock
//! between them, and the times of a frame are read back a few frames
//! later. One frame in flight at a time, so some frames are not timed.
//! Uploads, which run before the first pass, are not counted.

use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Clock readings a frame at most.
const MARKS: u32 = 8;

/// What timing needs of the GPU; without it nothing is timed.
pub const FEATURES: wgpu::Features = wgpu::Features::TIMESTAMP_QUERY.union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS);

pub struct GpuTimes {
    set: wgpu::QuerySet,
    resolved: wgpu::Buffer,
    read: wgpu::Buffer,
    /// Nanoseconds of one tick.
    period: f32,
    names: Vec<&'static str>,
    /// Between [`Self::begin`] and [`Self::sent`].
    recording: bool,
    /// The readings of the frame sent last, once back.
    back: Arc<Mutex<Option<Vec<u64>>>>,
    in_flight: bool,
}

impl GpuTimes {
    /// `None` when the device was not opened with [`FEATURES`].
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Option<Self> {
        if !device.features().contains(FEATURES) {
            return None;
        }
        let size = u64::from(MARKS) * 8;
        let buffer = |usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some("GPU times"), size, usage, mapped_at_creation: false });
        Some(Self {
            set: device.create_query_set(&wgpu::QuerySetDescriptor { label: Some("GPU times"), ty: wgpu::QueryType::Timestamp, count: MARKS }),
            resolved: buffer(wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC),
            read: buffer(wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ),
            period: queue.get_timestamp_period(),
            names: Vec::new(),
            recording: false,
            back: Arc::default(),
            in_flight: false,
        })
    }

    /// A frame begins. Returns the last timed frame's parts when they
    /// came back since.
    pub fn begin(&mut self, encoder: &mut wgpu::CommandEncoder) -> Vec<(&'static str, Duration)> {
        let mut parts = Vec::new();
        if let Some(ticks) = self.back.lock().unwrap().take() {
            self.in_flight = false;
            for (pair, name) in ticks.windows(2).zip(&self.names) {
                parts.push((*name, Duration::from_nanos((pair[1].saturating_sub(pair[0]) as f64 * f64::from(self.period)) as u64)));
            }
        }
        self.recording = !self.in_flight;
        if self.recording {
            self.names.clear();
            encoder.write_timestamp(&self.set, 0);
        }
        parts
    }

    /// The passes since the last mark were `name`.
    pub fn mark(&mut self, encoder: &mut wgpu::CommandEncoder, name: &'static str) {
        if self.recording && self.names.len() + 1 < MARKS as usize {
            self.names.push(name);
            encoder.write_timestamp(&self.set, self.names.len() as u32);
        }
    }

    /// All passes are recorded: have the readings copied out.
    pub fn end(&self, encoder: &mut wgpu::CommandEncoder) {
        if self.recording {
            encoder.resolve_query_set(&self.set, 0..self.names.len() as u32 + 1, &self.resolved, 0);
            encoder.copy_buffer_to_buffer(&self.resolved, 0, &self.read, 0, self.read.size());
        }
    }

    /// The frame was submitted: ask for its readings.
    pub fn sent(&mut self) {
        if !std::mem::take(&mut self.recording) {
            return;
        }
        self.in_flight = true;
        let (back, read, count) = (self.back.clone(), self.read.clone(), self.names.len() + 1);
        self.read.slice(..).map_async(wgpu::MapMode::Read, move |result| {
            let ticks = match result {
                Ok(()) => {
                    let ticks = read.slice(..).get_mapped_range().map(|m| m.chunks_exact(8).take(count).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect()).unwrap_or_default();
                    read.unmap();
                    ticks
                }
                Err(_) => Vec::new(),
            };
            *back.lock().unwrap() = Some(ticks);
        });
    }
}
