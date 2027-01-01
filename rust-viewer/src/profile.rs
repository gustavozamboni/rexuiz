//! A frame profiler for slow frames: with the environment variable
//! `REXUIZ_FRAME_PROFILE=1`, the viewer prints once a second, to its
//! standard output, the average and worst milliseconds of each part of
//! a frame, and counts (particles, dynamic lights, draw calls), e.g.
//!
//! ```text
//! frame profile, 143 frames: update 0.41/2.10 ms, entities 0.20/0.35 ms, ...
//! ```
//!
//! Without the variable it measures nothing.

use std::time::{Duration, Instant};

/// The parts of a frame, timed one after the other.
#[derive(Debug, Default)]
pub struct Profile {
    enabled: bool,
    /// The window's start and its frames.
    start: Option<Instant>,
    frames: u32,
    /// `REXUIZ_FRAME_PROFILE=2`: every frame's parts on a line of its own,
    /// kept until the second ends.
    each: bool,
    trace: Vec<(&'static str, Duration)>,
    lines: Vec<String>,
    last_end: Option<Instant>,
    /// The frames among them whose GPU times came back.
    timed: u32,
    /// Each part: name, total and worst time this window.
    parts: Vec<(&'static str, Duration, Duration)>,
    /// Counts: name, total and largest this window.
    counts: Vec<(&'static str, u64, u64)>,
    /// When the part being timed began.
    mark: Option<Instant>,
}

impl Profile {
    /// On when `REXUIZ_FRAME_PROFILE` is set to anything but `0`.
    pub fn from_env() -> Self {
        Self { enabled: std::env::var("REXUIZ_FRAME_PROFILE").is_ok_and(|v| v != "0" && !v.is_empty()), each: std::env::var("REXUIZ_FRAME_PROFILE").is_ok_and(|v| v == "2"), ..Self::default() }
    }

    /// Whether frames are timed, for what costs something to measure.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// A frame begins: the next [`Profile::part`] times from here.
    pub fn begin(&mut self) {
        if self.enabled {
            self.mark = Some(Instant::now());
        }
    }

    /// This frame brought GPU times.
    pub fn timed(&mut self) {
        self.timed += 1;
    }

    /// The part `name` ends here (it began at the last mark).
    pub fn part(&mut self, name: &'static str) {
        let Some(mark) = self.mark else { return };
        let now = Instant::now();
        self.add(name, now - mark);
        self.mark = Some(now);
    }

    /// Add a time measured elsewhere to `name`.
    pub fn add(&mut self, name: &'static str, time: Duration) {
        if self.each {
            self.trace.push((name, time));
        }
        if !self.enabled {
            return;
        }
        match self.parts.iter_mut().find(|p| p.0 == name) {
            Some(p) => {
                p.1 += time;
                p.2 = p.2.max(time);
            }
            None => self.parts.push((name, time, time)),
        }
    }

    /// Count `n` of `name` this frame.
    pub fn count(&mut self, name: &'static str, n: usize) {
        if !self.enabled {
            return;
        }
        let n = n as u64;
        match self.counts.iter_mut().find(|c| c.0 == name) {
            Some(c) => {
                c.1 += n;
                c.2 = c.2.max(n);
            }
            None => self.counts.push((name, n, n)),
        }
    }

    /// The frame ends: once a second, print the window's line and start
    /// another.
    pub fn end(&mut self) {
        if !self.enabled {
            return;
        }
        self.frames += 1;
        if self.each {
            let now = Instant::now();
            let whole = self.last_end.replace(now).map_or(0.0, |t| (now - t).as_secs_f64() * 1000.0);
            let parts: Vec<String> = self.trace.drain(..).map(|(name, t)| format!("{name}={:.2}", t.as_secs_f64() * 1000.0)).collect();
            self.lines.push(format!("frame {whole:.2} ms: {}", parts.join(", ")));
        }
        let start = *self.start.get_or_insert_with(Instant::now);
        if start.elapsed() < Duration::from_secs(1) {
            return;
        }
        for line in self.lines.drain(..) {
            println!("{line}");
        }
        if let Some(line) = self.line() {
            println!("{line}");
        }
        self.start = Some(Instant::now());
        self.frames = 0;
        self.timed = 0;
        self.parts.clear();
        self.counts.clear();
    }

    /// The window's line: each part's average/worst ms, each count's
    /// average/largest.
    fn line(&self) -> Option<String> {
        let n = self.frames.max(1);
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let parts: Vec<String> = self.parts.iter().map(|(name, total, worst)| format!("{name} {:.2}/{:.2} ms", ms(*total) / f64::from(if name.starts_with("GPU") { self.timed.max(1) } else { n }), ms(*worst))).collect();
        let counts: Vec<String> = self.counts.iter().map(|(name, total, max)| format!("{name} {}/{max}", total / u64::from(n))).collect();
        (self.frames > 0).then(|| format!("frame profile, {} frames: {}; {}", self.frames, parts.join(", "), counts.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_profile_averages_and_keeps_the_worst() {
        let mut p = Profile { enabled: true, ..Profile::default() };
        p.frames = 2;
        p.add("draw", Duration::from_millis(2));
        p.add("draw", Duration::from_millis(6));
        p.count("particles", 10);
        p.count("particles", 30);
        assert_eq!(p.line().unwrap(), "frame profile, 2 frames: draw 4.00/6.00 ms; particles 20/30");
        // Off: nothing is kept.
        let mut off = Profile::default();
        off.add("draw", Duration::from_millis(2));
        assert!(off.parts.is_empty());
    }
}
