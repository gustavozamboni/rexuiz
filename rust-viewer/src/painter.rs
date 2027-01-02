//! Painting textures in players' colours on a thread of its own: done
//! between two frames, it froze the picture 10 to 110 ms each time a
//! weapon or a player first showed in new colours.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, mpsc};

use rexuiz_assets::colormap;
use rexuiz_assets::image::Image;

/// An image and the colours to paint it in.
#[derive(Clone)]
pub struct Paint {
    pub base: Image,
    pub shirt: Option<Image>,
    pub pants: Option<Image>,
    /// The shirt's and the pants' colour; `None` for the image as it is.
    pub colors: Option<([f32; 3], [f32; 3])>,
    /// The light it gives off, added as it is (`_glow`).
    pub glow: Option<Image>,
}

/// What tells two painted textures apart: the image's pixels (kept alive
/// by the [`Painted`] or the job that holds them), the colours' bits and
/// how many times it is halved.
pub type Key = (usize, Option<[u32; 6]>, u32);

impl Paint {
    pub fn key(&self, picmip: u32) -> Key {
        let bits = self.colors.map(|(s, p)| [s[0], s[1], s[2], p[0], p[1], p[2]].map(f32::to_bits));
        (Arc::as_ptr(&self.base.rgba) as usize, bits, picmip)
    }

    /// The image painted.
    pub fn image(&self) -> Image {
        match self.colors {
            Some((shirt, pants)) => colormap::apply(&self.base, self.shirt.as_ref(), self.pants.as_ref(), shirt, pants),
            None => self.base.clone(),
        }
    }
}

/// A painted texture `T`, and the image it was painted from.
pub struct Painted<T> {
    pub texture: T,
    _base: Image,
}

/// The jobs waiting, and whether the painter is gone.
type Queue = Arc<(Mutex<(VecDeque<(Key, Paint)>, bool)>, Condvar)>;

/// The painted images kept at most: enough for every player's colours on
/// the models a game shows (bodies, weapons, gibs).
const KEPT: usize = 256;

/// The thread that paints, and what it painted. `W` names what wears a
/// texture (a model's part).
pub struct Painter<W, T> {
    queue: Queue,
    done: mpsc::Receiver<(Key, Painted<T>)>,
    kept: HashMap<Key, Painted<T>>,
    /// What waits for its texture, and which: the last one asked.
    wanted: HashMap<W, Key>,
}

impl<W: Copy + Eq + std::hash::Hash, T: Send + 'static> Painter<W, T> {
    /// A painter whose textures `upload` makes, from an image and its
    /// halvings, on the painter's thread.
    pub fn new(upload: impl Fn(&Image, u32) -> T + Send + 'static) -> Self {
        let queue: Queue = Default::default();
        let (tx, done) = mpsc::channel();
        let jobs = queue.clone();
        std::thread::spawn(move || {
            loop {
                let (key, paint) = {
                    let Ok(mut q) = jobs.0.lock() else { return };
                    loop {
                        if q.1 {
                            return;
                        }
                        if let Some(job) = q.0.pop_front() {
                            break job;
                        }
                        q = match jobs.1.wait(q) {
                            Ok(q) => q,
                            Err(_) => return,
                        };
                    }
                };
                let texture = upload(&paint.image(), key.2);
                if tx.send((key, Painted { texture, _base: paint.base })).is_err() {
                    return;
                }
            }
        });
        Self { queue, done, kept: HashMap::new(), wanted: HashMap::new() }
    }

    /// The texture of `paint` for `wearer`, if it is painted; else `None`:
    /// it is painted next and comes from [`Painter::ready`], unless the
    /// wearer asks for another before.
    pub fn ask(&mut self, wearer: W, paint: &Paint, picmip: u32) -> Option<&Painted<T>> {
        let key = paint.key(picmip);
        if self.kept.contains_key(&key) {
            self.wanted.remove(&wearer);
            return self.kept.get(&key);
        }
        let asked = self.wanted.values().any(|k| *k == key);
        self.wanted.insert(wearer, key);
        if !asked && let Ok(mut q) = self.queue.0.lock() {
            q.0.push_back((key, paint.clone()));
            self.queue.1.notify_one();
        }
        None
    }

    /// `wearer` has a texture from elsewhere: forget what it waited for.
    pub fn forget(&mut self, wearer: W) {
        self.wanted.remove(&wearer);
    }

    /// Give each texture painted since the last call to those waiting.
    pub fn ready(&mut self, mut wear: impl FnMut(W, &Painted<T>)) {
        while let Ok((key, painted)) = self.done.try_recv() {
            self.wanted.retain(|w, k| {
                let it = *k == key;
                if it {
                    wear(*w, &painted);
                }
                !it
            });
            if self.kept.len() >= KEPT {
                self.kept.clear();
            }
            self.kept.insert(key, painted);
        }
    }
}

impl<W, T> Drop for Painter<W, T> {
    fn drop(&mut self) {
        if let Ok(mut q) = self.queue.0.lock() {
            q.1 = true;
        }
        self.queue.1.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(v: u8) -> Image {
        Image { width: 1, height: 1, rgba: Arc::new(vec![v, v, v, 255]), compressed: None }
    }

    /// Wait for the textures of `n` wearers.
    fn wait(p: &mut Painter<u32, u8>, n: usize) -> Vec<(u32, u8)> {
        let mut got = Vec::new();
        for _ in 0..500 {
            p.ready(|w, t| got.push((w, t.texture)));
            if got.len() >= n {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        got.sort();
        got
    }

    #[test]
    fn what_is_asked_comes_painted_and_is_kept() {
        let uploads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = uploads.clone();
        let mut p = Painter::new(move |i: &Image, _| {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            i.rgba[0]
        });
        let red = Paint { base: grey(10), shirt: Some(grey(255)), pants: None, colors: Some(([0.5, 0.0, 0.0], [0.0; 3])), glow: None };
        // Two wearers, one painting.
        assert!(p.ask(1, &red, 0).is_none());
        assert!(p.ask(2, &red, 0).is_none());
        assert_eq!(wait(&mut p, 2), [(1, 138), (2, 138)]);
        assert_eq!(uploads.load(std::sync::atomic::Ordering::Relaxed), 1);
        // Kept: at once the next time.
        assert_eq!(p.ask(3, &red, 0).map(|t| t.texture), Some(138));
        // Halved, or without colours, it is another texture.
        assert!(p.ask(3, &red, 1).is_none());
        assert!(p.ask(4, &Paint { colors: None, ..red.clone() }, 0).is_none());
        assert_eq!(wait(&mut p, 2), [(3, 138), (4, 10)]);
    }

    #[test]
    fn the_last_look_asked_wins() {
        let mut p = Painter::new(|i: &Image, _| i.rgba[0]);
        let paint = |v| Paint { base: grey(v), shirt: None, pants: None, colors: None, glow: None };
        let (a, b, c) = (paint(1), paint(2), paint(3));
        p.ask(1, &a, 0);
        p.ask(1, &b, 0);
        p.ask(2, &c, 0);
        p.forget(2);
        p.ask(3, &c, 0);
        assert_eq!(wait(&mut p, 2), [(1, 2), (3, 3)]);
    }
}
