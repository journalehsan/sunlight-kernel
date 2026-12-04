use super::*;
use alloc::{boxed::Box, collections::VecDeque, rc::Rc};
use core::mem::size_of;
#[derive(Default, Debug, Copy, Clone)]
pub struct Stats {
    pub hits: u64,
    pub misses: u64,
    pub bytes: usize,
}
struct Lru<K, V> {
    items: VecDeque<(K, Rc<V>, usize)>,
    stats: Stats,
}
impl<K, V> Default for Lru<K, V> {
    fn default() -> Self {
        Self {
            items: VecDeque::with_capacity(64),
            stats: Stats::default(),
        }
    }
}
impl<K, V> Lru<K, V> {
    fn get(&mut self, matches: impl Fn(&K) -> bool) -> Option<Rc<V>> {
        if let Some(i) = self.items.iter().position(|(k, _, _)| matches(k)) {
            let entry = self.items.remove(i)?;
            let value = entry.1.clone();
            self.items.push_back(entry);
            self.stats.hits += 1;
            Some(value)
        } else {
            self.stats.misses += 1;
            None
        }
    }
    fn insert(&mut self, key: K, value: V, bytes: usize, budget: usize) -> Rc<V> {
        let bytes = bytes + size_of::<V>() + 2 * size_of::<usize>();
        let value = Rc::new(value);
        if bytes <= budget {
            while self.items.len() == 64 || self.stats.bytes + bytes > budget {
                self.stats.bytes -= self.items.pop_front().unwrap().2;
            }
            self.items.push_back((key, value.clone(), bytes));
            self.stats.bytes += bytes;
        }
        value
    }
}
pub struct FontCache<'a> {
    faces: Vec<RegisteredFace<'a>>,
    lines: Lru<(Box<str>, u8, usize), Line>,
    masks: Lru<(usize, u16, u8), (Metrics, Vec<u8>)>,
}
impl<'a> FontCache<'a> {
    pub fn new(bytes: &[&'a [u8]]) -> Option<Self> {
        if bytes.is_empty()
            || bytes.len() > 8
            || bytes
                .iter()
                .try_fold(0usize, |n, b| n.checked_add(b.len()))?
                > 16 * 1024 * 1024
        {
            return None;
        }
        Some(Self {
            faces: bytes
                .iter()
                .map(|b| RegisteredFace::load(b))
                .collect::<Option<_>>()?,
            lines: Lru::default(),
            masks: Lru::default(),
        })
    }
    pub fn faces(&self) -> &[RegisteredFace<'a>] {
        &self.faces
    }
    pub fn line(&mut self, text: &str, size: u8, first: usize) -> Option<Rc<Line>> {
        if let Some(line) = self
            .lines
            .get(|(t, s, f)| t.as_ref() == text && *s == size && *f == first)
        {
            return Some(line);
        }
        let mut line = layout(text, self.faces.get(first..)?, size)?;
        for g in &mut line.glyphs {
            g.face += first;
        }
        let bytes = text.len()
            + line.glyphs.capacity() * size_of::<Glyph>()
            + line.spans.capacity() * size_of::<(usize, usize, f32, f32)>()
            + line.carets.capacity() * size_of::<Caret>();
        Some(
            self.lines
                .insert((text.into(), size, first), line, bytes, 128 * 1024),
        )
    }
    pub fn mask(&mut self, face: usize, id: u16, size: u8) -> Option<Rc<(Metrics, Vec<u8>)>> {
        let key = (face, id, size);
        if let Some(mask) = self.masks.get(|k| *k == key) {
            return Some(mask);
        }
        let mask = self.faces.get(face)?.rasterize(id, size)?;
        let bytes = mask.1.capacity();
        Some(self.masks.insert(key, mask, bytes, 128 * 1024))
    }
    pub fn stats(&self) -> (Stats, Stats) {
        (self.lines.stats, self.masks.stats)
    }
}
