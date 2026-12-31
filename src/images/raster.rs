//! Lossless copies for the small covers that reappear after a restart.
//! Each slot holds at most 192² premultiplied RGBA pixels (<19 MiB total).
//! The original artwork loader still owns freshness, eviction and fetching.
//! A collision, damaged entry or different source always falls back to scaling.
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use egui::ColorImage;
use sha2::{Digest, Sha256};

const SIDE: usize = 192;
const HEADER: usize = 32 + 4 + 32;
const MAX_FILE: usize = HEADER + SIDE * SIDE * 4;
const BATCH_BYTES: usize = 768 * 1024;

pub(super) struct Cache {
    dir: PathBuf,
    generation: AtomicU64,
    gate: Mutex<()>,
}

impl Cache {
    pub(super) fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            generation: AtomicU64::default(),
            gate: Mutex::default(),
        }
    }

    pub(super) fn begin_clear(&self) -> MutexGuard<'_, ()> {
        let gate = self.gate.lock().unwrap_or_else(|p| p.into_inner());
        self.generation.fetch_add(1, Ordering::Release);
        gate
    }
}

pub(super) struct Key {
    path: PathBuf,
    id: [u8; 32],
    side: usize,
}

impl Key {
    pub(super) fn read(&self) -> Option<Arc<ColorImage>> {
        let mut file = std::fs::File::open(&self.path)
            .ok()?
            .take(MAX_FILE as u64 + 1);
        let mut header = [0; HEADER];
        file.read_exact(&mut header).ok()?;
        if header[..32] != self.id {
            return None;
        }
        let width = usize::from(u16::from_le_bytes([header[32], header[33]]));
        let height = usize::from(u16::from_le_bytes([header[34], header[35]]));
        if width == 0 || height == 0 || width.max(height) > self.side {
            return None;
        }
        // The on-disk pixel format is already premultiplied RGBA.
        let mut image = ColorImage::filled([width, height], egui::Color32::TRANSPARENT);
        file.read_exact(image.as_raw_mut()).ok()?;
        let checksum = Sha256::new()
            .chain_update(&header[..36])
            .chain_update(image.as_raw())
            .finalize();
        if checksum[..] != header[36..] || file.read(&mut [0]).ok()? != 0 {
            return None;
        }
        Some(Arc::new(image))
    }

    fn encode(&self, image: &ColorImage) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEADER + std::mem::size_of_val(image.pixels()));
        bytes.extend(self.id);
        for n in image.resolution() {
            bytes.extend((n as u16).to_le_bytes());
        }
        bytes.resize(HEADER, 0);
        bytes.extend_from_slice(image.as_raw());
        let checksum = Sha256::new()
            .chain_update(&bytes[..36])
            .chain_update(&bytes[HEADER..])
            .finalize();
        bytes[36..HEADER].copy_from_slice(&checksum);
        bytes
    }
}

pub(super) struct Batch<'a> {
    cache: Option<&'a Cache>,
    generation: u64,
    held: usize,
    pending: Vec<(Key, Arc<ColorImage>)>,
}

impl<'a> Batch<'a> {
    pub(super) fn new(cache: Option<&'a Cache>) -> Self {
        let generation = cache.map_or(0, |c| c.generation.load(Ordering::Acquire));
        Self {
            cache,
            generation,
            held: 0,
            pending: Vec::new(),
        }
    }

    pub(super) fn key(&self, uri: &str, bytes: &[u8], pixels: u32) -> Option<Key> {
        let cache = self.cache?;
        if !uri.starts_with("https://") || !(1..=SIDE as u32).contains(&pixels) {
            return None;
        }
        // Bump the pipeline tag if scaling or pixel conversion ever changes.
        let id: [u8; 32] = Sha256::new()
            .chain_update(b"rustifly-lanczos3-rgba-v1")
            .chain_update(pixels.to_le_bytes())
            .chain_update(bytes)
            .finalize()
            .into();
        Some(Key {
            path: cache.dir.join(format!("pixels-{:02x}", id[0] & 127)),
            id,
            side: pixels as usize,
        })
    }

    pub(super) fn push(&mut self, key: Key, image: &Arc<ColorImage>) {
        let cost = std::mem::size_of_val(image.pixels());
        if cost + self.held <= BATCH_BYTES && image.width().max(image.height()) <= key.side {
            self.held += cost;
            self.pending.push((key, image.clone()));
        }
    }

    // Only the existing scaling workers write, after delivering all requested
    // textures. Never queue another worker or wait for disk on a render pass.
    pub(super) fn finish(self) {
        let Some(cache) = self.cache else { return };
        for (key, image) in self.pending {
            let bytes = key.encode(&image);
            let _writing = cache.gate.lock().unwrap_or_else(|p| p.into_inner());
            if cache.generation.load(Ordering::Acquire) != self.generation {
                return;
            }
            // The original artwork remains the durable copy. Flushes for
            // every small thumbnail stall the next batch on Windows. Use a
            // new file rather than truncating in place. A concurrent reader
            // either has the old handle or rejects a short/checksum mismatch.
            let _ = std::fs::remove_file(&key.path);
            if let Ok(mut file) = std::fs::File::create_new(&key.path) {
                let _ = file.write_all(&bytes);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const URL: &str = "https://example.test/cover";

    struct TestCache(Cache);
    impl std::ops::Deref for TestCache {
        type Target = Cache;
        fn deref(&self) -> &Cache {
            &self.0
        }
    }
    impl Drop for TestCache {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0.dir);
        }
    }

    fn temporary() -> TestCache {
        let path = std::env::temp_dir().join(format!(
            "rustifly-pixels-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir(&path).unwrap();
        TestCache(Cache::new(path))
    }

    #[test]
    fn raster_io_probe() {
        let cache = temporary();
        let key = Batch::new(Some(&cache))
            .key(URL, b"source", SIDE as u32)
            .unwrap();
        let source = super::super::scaled(&artwork(), SIDE as u32);
        let encoded = key.encode(&source);
        fs::write(&key.path, &encoded).unwrap();
        assert_eq!(key.read().unwrap().pixels(), source.pixels());
        for _ in 0..3 {
            let begin = std::time::Instant::now();
            for _ in 0..50 {
                std::hint::black_box(key.read().unwrap());
            }
            let read = begin.elapsed();
            let begin = std::time::Instant::now();
            for _ in 0..50 {
                std::hint::black_box(key.encode(&source));
            }
            eprintln!(
                "raster probe 50 covers · read {} us · encode {} us",
                read.as_micros(),
                begin.elapsed().as_micros()
            );
        }
    }

    fn artwork() -> image::DynamicImage {
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(255, 213, |x, y| {
            image::Rgba([x as u8, y as u8, (x ^ y) as u8, (x + y) as u8])
        }))
    }

    #[test]
    fn exact_pixels_including_transparency_and_changed_source() {
        let cache = temporary();
        let original = artwork();
        for size in [32, 96, 192] {
            let mut batch = Batch::new(Some(&cache));
            let scaled = Arc::new(super::super::scaled(&original, size));
            let key = batch.key(URL, b"source", size).unwrap();
            assert!(key.read().is_none());
            batch.push(batch.key(URL, b"source", size).unwrap(), &scaled);
            batch.finish();
            assert!(key.read().unwrap() == scaled);
            let fresh = Batch::new(Some(&cache));
            for (bytes, side) in [(b"change", size), (b"source", size - 1)] {
                let mut other = fresh.key(URL, bytes, side).unwrap();
                // Force the same slot even for keys that normally don't collide.
                other.path.clone_from(&key.path);
                assert!(other.read().is_none());
            }
            fs::remove_file(key.path).unwrap();
        }
        assert!(fs::read_dir(&cache.dir).unwrap().next().is_none());
    }

    #[test]
    fn partial_corrupt_or_unexpected_pixels_are_ignored() {
        let cache = temporary();
        let batch = Batch::new(Some(&cache));
        let key = batch.key(URL, b"source", 64).unwrap();
        let encoded = key.encode(&super::super::scaled(&artwork(), 64));
        for n in [0, HEADER - 1, HEADER, encoded.len() - 1] {
            fs::write(&key.path, &encoded[..n]).unwrap();
            assert!(key.read().is_none());
        }
        for i in [0, 33, 35, 36, HEADER, encoded.len() - 1] {
            let mut damaged = encoded.clone();
            damaged[i] ^= 0xff;
            fs::write(&key.path, damaged).unwrap();
            assert!(key.read().is_none());
        }
        fs::write(&key.path, [encoded.as_slice(), &[1]].concat()).unwrap();
        assert!(key.read().is_none());
        fs::remove_file(key.path).unwrap();
        assert!(fs::read_dir(&cache.dir).unwrap().next().is_none());
    }

    #[test]
    fn clear_cancels_pending_writes_and_batches_are_bounded() {
        let cache = temporary();
        let mut batch = Batch::new(Some(&cache));
        assert!(batch.key("file:///cover", b"file", 32).is_none());
        assert!(batch.key(URL, b"source", 193).is_none());
        assert!(batch.key(URL, b"source", 0).is_none());
        let scaled = Arc::new(super::super::scaled(&artwork(), 192));
        for n in 0..32 {
            batch.push(batch.key(URL, &[n], 192).unwrap(), &scaled);
        }
        assert!(!batch.pending.is_empty() && batch.pending.len() < 32);
        assert!(batch.held <= BATCH_BYTES);
        drop(cache.begin_clear());
        batch.finish();
        assert!(fs::read_dir(&cache.dir).unwrap().next().is_none());
    }
}
