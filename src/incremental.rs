//! Disposable cache. Every entry is only a hint; sharing still requires two byte comparisons.
use crate::{
    dedup::{BLOCK, MAX_KEYS, Progress},
    token,
};
use anyhow::{Result, ensure};
use blake2::{Blake2b512, Digest};
use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    os::unix::{
        fs::{FileExt, MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::{Path, PathBuf},
    sync::atomic::Ordering::Relaxed,
};

// Native endian, matching td_stamp in docker/td_dirty.h. A mismatch forces a full scan.
type Stamp = [u8; 48];
fn stamp(file: &File) -> Result<Stamp> {
    let m = file.metadata()?;
    let mut out = [0; 48];
    for (slot, value) in out.chunks_exact_mut(8).zip([
        m.ino(),
        m.len(),
        m.ctime() as u64,
        m.ctime_nsec() as u64,
        m.mtime() as u64,
        m.mtime_nsec() as u64,
    ]) {
        slot.copy_from_slice(&value.to_ne_bytes());
    }
    Ok(out)
}

fn open(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = file.metadata()?;
    ensure!(
        m.is_file() && m.nlink() == 1 && m.uid() == unsafe { libc::geteuid() },
        "Unsafe cache file"
    );
    Ok(file)
}

fn changes(path: &Path, old: &[u8], file: &File) -> Result<Vec<u8>> {
    let current = stamp(file)?;
    ensure!(old[..16] == current[..16], "Disk replaced or resized");
    if old == current && !path.try_exists()? {
        return Ok(Vec::new());
    }
    let mut input = open(path)?;
    let bytes = file.metadata()?.len().div_ceil(8 * BLOCK);
    ensure!(
        input.metadata()?.len() == 104 + bytes,
        "Incomplete change map"
    );
    let mut sum = [0; 8];
    let mut data = vec![0; 96 + bytes as usize];
    input.read_exact(&mut sum)?;
    input.read_exact(&mut data)?;
    let hash = data.iter().fold(14695981039346656037u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(1099511628211)
    });
    ensure!(
        sum == hash.to_ne_bytes() && &data[..48] == old && data[48..96] == current,
        "Stale change map"
    );
    data.drain(..96);
    Ok(data)
}

fn marked(bits: &[u8], block: u64) -> bool {
    bits.get((block / 8) as usize)
        .is_some_and(|b| b & (1 << (block % 8)) != 0)
}

// Each disk has its own records and checksum. A common run ID means the disks
// have already been compared with each other, even if some are now connected.
struct DiskCache {
    owner: i64,
    key: String,
    path: PathBuf,
    dirty: PathBuf,
}

struct Baseline {
    run: [u8; 16],
    stamp: Stamp,
    bytes: u64,
    input: BufReader<File>,
}

impl DiskCache {
    fn baseline(&self) -> Result<Baseline> {
        let mut input = BufReader::new(open(&self.path)?);
        let bytes = input.seek(SeekFrom::End(-160))?;
        ensure!(bytes.is_multiple_of(16), "Invalid fingerprint length");
        let mut key = [0; 32];
        let mut stamp = [0; 48];
        let mut run = [0; 16];
        input.read_exact(&mut key)?;
        ensure!(self.key.as_bytes() == key, "Different disk");
        input.read_exact(&mut stamp)?;
        input.read_exact(&mut run)?;
        Ok(Baseline {
            run,
            stamp,
            bytes,
            input,
        })
    }

    fn verified(
        &self,
        file: &File,
        budget: &mut usize,
        progress: &Progress,
    ) -> Result<(Baseline, Vec<u8>)> {
        let mut old = self.baseline()?;
        let bits = changes(&self.dirty, &old.stamp, file)?;
        ensure!(bits.len() <= *budget, "Change maps exceed memory budget");
        old.input.rewind()?;
        let mut digest = Blake2b512::new();
        let mut buf = [0; 65536];
        let mut remaining = old.bytes + 96;
        while remaining > 0 {
            progress.check()?;
            let n = remaining.min(buf.len() as u64) as usize;
            old.input.read_exact(&mut buf[..n])?;
            digest.update(&buf[..n]);
            remaining -= n as u64;
        }
        let mut expected = [0; 64];
        old.input.read_exact(&mut expected)?;
        ensure!(
            digest.finalize()[..] == expected,
            "Fingerprint checksum mismatch"
        );
        old.input.rewind()?;
        *budget -= bits.len();
        Ok((old, bits))
    }
}

pub struct Cache {
    legacy: PathBuf,
    disks: Vec<DiskCache>,
}

impl Cache {
    pub fn new(root: &Path, location: &str, keys: Vec<(i64, String)>) -> Self {
        Self {
            legacy: root.join(format!("blocks-v1-{location}")),
            disks: keys
                .into_iter()
                .map(|(owner, key)| DiskCache {
                    owner,
                    path: root.join(format!("blocks-v2-{key}")),
                    dirty: root.join(format!("dirty-{key}")),
                    key,
                })
                .collect(),
        }
    }

    // Idle preflight only: read fixed-size footers, never trust these to share data.
    pub fn needs_work(&self, files: &[File]) -> Result<bool> {
        let mut run = None;
        for (disk, file) in self.disks.iter().zip(files) {
            let Ok(old) = disk.baseline() else {
                return Ok(true);
            };
            if old.stamp != stamp(file)?
                || disk.dirty.try_exists()?
                || run.is_some_and(|r| r != old.run)
            {
                return Ok(true);
            }
            run = Some(old.run);
        }
        Ok(false)
    }
}

struct Pending {
    path: PathBuf,
    out: BufWriter<File>,
    digest: Blake2b512,
    count: usize,
}
impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
impl Pending {
    fn create(cache: &DiskCache) -> Result<Self> {
        let path = cache.path.with_extension(token());
        let out = BufWriter::new(File::create_new(&path)?);
        Ok(Self {
            path,
            out,
            digest: Blake2b512::new(),
            count: 0,
        })
    }
    fn append(&mut self, data: &[u8]) -> Result<()> {
        if self.count.is_multiple_of(1 << 20) {
            let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
            ensure!(
                unsafe { libc::fstatvfs(self.out.get_ref().as_raw_fd(), info.as_mut_ptr()) } == 0,
                "Cache capacity unknown"
            );
            let info = unsafe { info.assume_init() };
            ensure!(info.f_bavail * info.f_frsize > 64 << 20, "Low cache space");
        }
        self.out.write_all(data)?;
        self.digest.update(data);
        self.count += data.len();
        Ok(())
    }
    fn finish(
        mut self,
        cache: &DiskCache,
        file: &File,
        run: &[u8; 16],
        progress: &Progress,
    ) -> Result<()> {
        self.append(cache.key.as_bytes())?;
        self.append(&stamp(file)?)?;
        self.append(run)?;
        self.out.write_all(&self.digest.finalize_reset())?;
        self.out.flush()?;
        self.out.get_ref().sync_all()?;
        progress.check()?;
        fs::rename(&self.path, &cache.path)?;
        let _ = fs::remove_file(&cache.dirty);
        Ok(())
    }
}

#[derive(Default)]
pub struct Index {
    pub seen: HashMap<u64, (usize, u64)>,
    dirty: Vec<Option<Vec<u8>>>,
    pending: Vec<Option<Pending>>,
}

impl Index {
    pub fn start(cache: Option<&Cache>, files: &[File], progress: &Progress) -> Result<Self> {
        let mut index = Self::default();
        let Some(cache) = cache else { return Ok(index) };
        let mut budget = 128 << 20;
        let mut runs = Vec::new();
        let mut inputs = Vec::new();
        for (disk, file) in cache.disks.iter().zip(files) {
            progress.check()?;
            match disk.verified(file, &mut budget, progress) {
                Ok((old, bits)) => {
                    progress.reused.lock().unwrap().insert(disk.owner);
                    runs.push(Some(old.run));
                    inputs.push(Some(old));
                    index.dirty.push(Some(bits));
                }
                Err(_) => {
                    progress.check()?;
                    runs.push(None);
                    inputs.push(None);
                    index.dirty.push(None);
                }
            }
        }
        if index
            .dirty
            .iter()
            .all(|b| b.as_ref().is_some_and(Vec::is_empty))
            && runs.windows(2).all(|p| p[0] == p[1])
        {
            return Ok(index);
        }
        let mut data = vec![0; BLOCK as usize];
        let mut other = data.clone();
        for (i, old) in inputs.into_iter().enumerate() {
            progress.check()?;
            let writer = Pending::create(&cache.disks[i]).ok();
            if writer.is_none() {
                progress.cache_failed.store(true, Relaxed);
            }
            index.pending.push(writer);
            let Some(mut old) = old else { continue };
            let size = files[i].metadata()?.len();
            for n in 0..old.bytes / 16 {
                if n % 1024 == 0 {
                    progress.check()?;
                }
                let mut record = [0; 16];
                old.input.read_exact(&mut record)?;
                let offset = u64::from_ne_bytes(record[..8].try_into()?);
                ensure!(
                    offset.is_multiple_of(BLOCK) && offset / BLOCK < size / BLOCK,
                    "Invalid block offset"
                );
                if marked(index.dirty[i].as_ref().unwrap(), offset / BLOCK) {
                    continue;
                }
                let hash = u64::from_ne_bytes(record[8..].try_into()?);
                // Disks optimized apart can have matches even with two clean bitmaps.
                if let Some(&(src, from)) = index.seen.get(&hash)
                    && runs[src] != runs[i]
                {
                    progress.check()?;
                    files[i].read_exact_at(&mut data, offset)?;
                    files[src].read_exact_at(&mut other, from)?;
                    if data == other {
                        progress.check()?;
                        crate::dedup::share(&files[src], from, &files[i], offset)?;
                        progress.matched.fetch_add(BLOCK, Relaxed);
                    }
                }
                index.add(i, offset, hash, progress);
            }
        }
        Ok(index)
    }

    pub fn add(&mut self, i: usize, offset: u64, hash: u64, progress: &Progress) {
        if self.seen.len() < MAX_KEYS {
            self.seen.entry(hash).or_insert((i, offset));
        } else if !self.seen.contains_key(&hash) {
            progress.limited.store(true, Relaxed);
        }
        if let Some(Some(writer)) = self.pending.get_mut(i) {
            let mut record = [0; 16];
            record[..8].copy_from_slice(&offset.to_ne_bytes());
            record[8..].copy_from_slice(&hash.to_ne_bytes());
            if writer.append(&record).is_err() {
                self.pending[i] = None;
                progress.cache_failed.store(true, Relaxed);
            }
        }
    }

    pub fn next(
        &self,
        i: usize,
        pos: u64,
        end: u64,
        progress: &Progress,
    ) -> Result<Option<(u64, u64)>> {
        progress.check()?;
        let Some(Some(bits)) = self.dirty.get(i) else {
            return Ok((pos < end).then_some((pos, end)));
        };
        let mut block = pos / BLOCK;
        while block < (bits.len() * 8) as u64 && !marked(bits, block) {
            if block.is_multiple_of(1 << 18) {
                progress.check()?;
            }
            block += if block.is_multiple_of(8) && bits[block as usize / 8] == 0 {
                8
            } else {
                1
            };
        }
        let start = block * BLOCK;
        while marked(bits, block) {
            if block.is_multiple_of(1 << 18) {
                progress.check()?;
            }
            block += 1;
        }
        Ok((start < block * BLOCK && start < end).then_some((start, end.min(block * BLOCK))))
    }

    pub fn finish(self, cache: Option<&Cache>, files: &[File], progress: &Progress) {
        let Some(cache) = cache else { return };
        let run = uuid::Uuid::new_v4();
        for (i, writer) in self.pending.into_iter().enumerate() {
            if progress.check().is_err() {
                return;
            }
            if let Some(writer) = writer
                && let Err(err) =
                    writer.finish(&cache.disks[i], &files[i], run.as_bytes(), progress)
                && progress.check().is_ok()
            {
                eprintln!("Could not save fingerprint cache: {err:#}");
                progress.cache_failed.store(true, Relaxed);
            }
        }
        if !progress.cache_failed.load(Relaxed) && progress.check().is_ok() {
            let _ = fs::remove_file(&cache.legacy);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reuse_only_verified_unchanged_ranges() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let files = [tempfile::tempfile()?, tempfile::tempfile()?];
        for f in &files {
            f.set_len(16 * BLOCK)?;
        }
        let cache = Cache::new(
            dir.path(),
            "default",
            vec![(1, "a".repeat(32)), (2, "b".repeat(32))],
        );
        let progress = Progress::default();
        let mut first = Index::start(Some(&cache), &files, &progress)?;
        assert_eq!(
            first.next(0, 0, 16 * BLOCK, &progress)?,
            Some((0, 16 * BLOCK))
        );
        first.add(0, 7 * BLOCK, 11, &progress);
        first.add(1, 0, 22, &progress);
        first.finish(Some(&cache), &files, &progress);
        assert!(!progress.cache_failed.load(Relaxed));
        assert_eq!(
            Index::start(Some(&cache), &files, &progress)?.next(1, 0, 16 * BLOCK, &progress)?,
            None
        );
        let subset = Cache::new(dir.path(), "default", vec![(2, "b".repeat(32))]);
        assert!(!subset.needs_work(&files[1..])?);
        let single = Index::start(Some(&subset), &files[1..], &progress)?;
        assert!(single.dirty[0].as_ref().unwrap().is_empty());

        let before = stamp(&files[0])?;
        files[0].write_all_at(&[1, 2], 8 * BLOCK - 1)?;
        let mut map = before.to_vec();
        map.extend(stamp(&files[0])?);
        map.extend([0x80, 0x11]);
        let sum = map.iter().fold(14695981039346656037u64, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(1099511628211)
        });
        let path = &cache.disks[0].dirty;
        fs::write(path, [sum.to_ne_bytes().as_slice(), &map].concat())?;
        let previous = fs::read(&cache.disks[0].path)?;
        assert!(cache.needs_work(&files)?);
        let updated = Index::start(Some(&cache), &files, &progress)?;
        assert_eq!(
            updated.next(0, 0, 16 * BLOCK, &progress)?,
            Some((7 * BLOCK, 9 * BLOCK))
        );
        assert_eq!(
            updated.next(0, 9 * BLOCK, 16 * BLOCK, &progress)?,
            Some((12 * BLOCK, 13 * BLOCK))
        );
        assert_eq!(updated.next(0, 13 * BLOCK, 16 * BLOCK, &progress)?, None);
        assert!(!updated.seen.contains_key(&11));
        assert_eq!(updated.seen.get(&22), Some(&(1, 0)));
        drop(updated); // Cancellation must not promote the pending index or consume changes.
        assert_eq!(fs::read(&cache.disks[0].path)?, previous);
        assert!(path.exists());
        File::options()
            .write(true)
            .open(path)?
            .write_all_at(&[0], 104)?;
        let damaged = Index::start(Some(&cache), &files, &progress)?;
        assert!(damaged.dirty[0].is_none() && damaged.dirty[1].is_some());
        fs::remove_file(path)?;
        files[0].set_len(BLOCK)?;
        let resized = Index::start(Some(&cache), &files, &progress)?;
        assert!(resized.dirty[0].is_none() && resized.dirty[1].is_some());
        Ok(())
    }
}
