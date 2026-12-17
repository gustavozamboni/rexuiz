//! DarkPlaces' `shownetgraph` (`SCR_DrawNetGraph`, cl_screen.c): the
//! game connection's last packets, incoming and outgoing, as two graphs
//! 120 by 70 units above the bottom right corner.
//!
//! Each packet is recorded as `netgraphitem_t` is (netconn.c): when, and
//! its unreliable, reliable and acknowledgement bytes, each counting 28
//! more for the UDP and IP headers; a packet lost on the way (a gap in
//! the server's unreliable numbers) is a `NETGRAPH_LOSTPACKET`.
//!
//! The graph spans the last 4 seconds, right to left. DarkPlaces draws
//! lines from packet to packet; here each packet is a 1 unit wide column
//! of the same colours, its height the bytes at 1500 a graph's height:
//! orange the unreliable bytes, white the reliable ones, green the
//! acknowledgements, a red column a lost packet, and a yellow mark a
//! packet over the rate (`_cl_rate` bytes a second). The bytes of the
//! last second show below. DarkPlaces' blue rate-limit line
//! (`cleartime`) and the hosting server's graphs (`shownetgraph 2`) are
//! not drawn.

use glam::{Vec2, Vec3};

use crate::hud::{CONSOLE_HEIGHT, FILL, FONT, Pic, Region};

/// `NETGRAPH_PACKETS`.
pub const PACKETS: usize = 256;
/// The UDP and IP headers each packet counts.
pub const HEADERS: u32 = 28;

/// One packet (`netgraphitem_t`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Item {
    /// Seconds on the connection's clock; `None` for a slot not used yet.
    pub time: Option<f64>,
    pub unreliable: u32,
    pub reliable: u32,
    pub ack: u32,
    /// `NETGRAPH_LOSTPACKET`.
    pub lost: bool,
}

impl Item {
    pub fn bytes(&self) -> u32 {
        self.unreliable + self.reliable + self.ack
    }
}

/// A connection side's last [`PACKETS`] packets.
#[derive(Debug, Clone)]
pub struct Graph {
    items: Box<[Item; PACKETS]>,
    /// `packetcounter`: the newest's slot.
    counter: usize,
}

impl Default for Graph {
    fn default() -> Self {
        Self { items: Box::new([Item::default(); PACKETS]), counter: 0 }
    }
}

impl Graph {
    /// Start a packet at `time` and return it to count its bytes in.
    pub fn start(&mut self, time: f64) -> &mut Item {
        self.counter = (self.counter + 1) % PACKETS;
        self.items[self.counter] = Item { time: Some(time), ..Item::default() };
        &mut self.items[self.counter]
    }

    /// The newest packet, to add bytes sent in the same frame.
    pub fn last(&mut self) -> &mut Item {
        &mut self.items[self.counter]
    }

    /// `lost` packets missed at `time`, at most [`PACKETS`].
    pub fn lost(&mut self, time: f64, lost: u32) {
        for _ in 0..(lost as usize).min(PACKETS) {
            self.start(time).lost = true;
        }
    }

    /// The packets oldest first.
    pub fn items(&self) -> impl Iterator<Item = &Item> {
        (1..=PACKETS).map(move |i| &self.items[(self.counter + i) % PACKETS])
    }

    /// The bytes of the packets of the last second before `now`.
    pub fn bytes_last_second(&self, now: f64) -> u32 {
        self.items().filter(|i| !i.lost && i.time.is_some_and(|t| now - t < 1.0)).map(Item::bytes).sum()
    }
}

const WIDTH: f32 = 120.0;
const HEIGHT: f32 = 70.0;
const TEXT: f32 = 8.0;
/// `graphscale`: the bytes a graph's height shows.
const SCALE: f32 = 1500.0;

/// One graph at `pos`: its half-black back, its columns at `now`, and its
/// `label` and bytes of the last second below; `limit` is the rate.
fn graph(pics: &mut Vec<Pic>, pos: Vec2, label: &str, g: &Graph, now: f64, limit: f32) {
    let fill = |pics: &mut Vec<Pic>, at: Vec2, size: Vec2, color: Vec3| {
        pics.push(Pic { name: FILL.into(), pos: at, size, color, alpha: 1.0, additive: false, region: Region::Whole });
    };
    pics.push(Pic { name: FILL.into(), pos, size: Vec2::new(WIDTH, HEIGHT + TEXT * 2.0), color: Vec3::ZERO, alpha: 0.5, additive: false, region: Region::Whole });
    let mut previous: Option<f64> = None;
    for item in g.items() {
        let Some(time) = item.time else { continue };
        let x = 1.0 - 0.25 * (now - time) as f32;
        let gap = previous.map(|p| time - p);
        previous = Some(time);
        if !(0.0..=1.0).contains(&x) {
            continue;
        }
        let x = pos.x + WIDTH * x;
        if item.lost {
            fill(pics, Vec2::new(x, pos.y), Vec2::new(1.0, HEIGHT), Vec3::X);
            continue;
        }
        // Bottom up: unreliable, reliable, acknowledgement bytes.
        let mut y = pos.y + HEIGHT;
        for (bytes, color) in [(item.unreliable, Vec3::new(1.0, 0.5, 0.0)), (item.reliable, Vec3::ONE), (item.ack, Vec3::Y)] {
            let h = (bytes as f32 / SCALE * HEIGHT).min(y - pos.y);
            if h > 0.0 {
                y -= h;
                fill(pics, Vec2::new(x, y), Vec2::new(1.0, h), color);
            }
        }
        // Over the rate since the packet before: a yellow mark on top.
        if gap.is_some_and(|gap| gap > 0.0 && item.bytes() as f64 >= f64::from(limit) * gap) {
            fill(pics, Vec2::new(x, pos.y), Vec2::new(1.0, 2.0), Vec3::new(1.0, 1.0, 0.0));
        }
    }
    let total = g.bytes_last_second(now).to_string();
    for (row, text) in [label, total.as_str()].into_iter().enumerate() {
        for (i, ch) in text.bytes().enumerate() {
            let at = pos + Vec2::new(TEXT * i as f32, HEIGHT + TEXT * row as f32);
            pics.push(Pic { name: FONT.into(), pos: at, size: Vec2::splat(TEXT), color: Vec3::ONE, alpha: 1.0, additive: false, region: Region::Glyph { ch, width: 1.0 } });
        }
    }
}

/// Both graphs at `now` on a console `width` wide, the incoming one left,
/// for a rate of `limit` bytes a second (`_cl_rate`).
pub fn draw(incoming: &Graph, outgoing: &Graph, now: f64, limit: f32, width: f32) -> Vec<Pic> {
    let (separator1, separator2) = (2.0, 4.0);
    let x = (width + separator2) - (WIDTH * 2.0 + separator1 + separator2);
    let y = (CONSOLE_HEIGHT - 48.0 + separator2) - (HEIGHT + TEXT + separator2);
    let mut pics = Vec::new();
    graph(&mut pics, Vec2::new(x, y), "incoming", incoming, now, limit);
    graph(&mut pics, Vec2::new(x + WIDTH + separator1, y), "outgoing", outgoing, now, limit);
    pics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_fill_a_ring_and_count_the_last_second() {
        let mut g = Graph::default();
        for i in 0..300 {
            g.start(f64::from(i) * 0.01).unreliable = 100;
        }
        assert_eq!(g.items().filter(|i| i.time.is_some()).count(), PACKETS);
        // 2.995 s now: the packets after 1.995 s, 2.00 to 2.99.
        assert_eq!(g.bytes_last_second(2.995), 100 * 100);
        // Lost packets count no bytes; 3.005 s: 2.01 to 2.99.
        g.lost(3.0, 2);
        assert!(g.items().last().unwrap().lost);
        assert_eq!(g.bytes_last_second(3.005), 99 * 100);
    }

    #[test]
    fn the_graphs_sit_above_the_bottom_right() {
        let mut incoming = Graph::default();
        incoming.start(9.5).unreliable = 750;
        incoming.lost(9.9, 1);
        let pics = draw(&incoming, &Graph::default(), 10.0, 128000.0, 800.0);
        assert_eq!(pics[0].pos, Vec2::new(558.0, 474.0));
        // The 750 bytes: half the height, orange, 1/8 of the way from
        // the right edge.
        let bar = pics.iter().find(|p| p.color == Vec3::new(1.0, 0.5, 0.0)).unwrap();
        assert_eq!((bar.pos.x, bar.size.y), (558.0 + 120.0 * 0.875, 35.0));
        assert!(pics.iter().any(|p| p.color == Vec3::X && p.size.y == HEIGHT));
    }
}
