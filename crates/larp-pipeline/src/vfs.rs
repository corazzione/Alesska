//! A keyed, append-only store on a VODKAPAK container.
//!
//! [`VfsStore`] is the shared entry point: it owns the optional
//! [`VfsWriter`] and a read-only index of the container's newest published
//! table of contents. Reads never take the writer lock: they clone the
//! current [`VfsReader`] (an `Arc` over an open file handle and the parsed
//! index), verify the entry (metadata words, bounds, CRC32) and forget what
//! fails, so a damaged entry is a cache miss, never runtime data.
//!
//! Writes go to the writer thread and are also kept in a small pending map
//! until the TOC publishes them, so a reader sees its own write before the
//! next flush. The pending map is bounded by [`MAX_PENDING_BYTES`]: past it,
//! an insert waits for a flush.
//!
//! The container is read with positional reads (`seek_read`/`read_at`), not
//! a memory mapping: this workspace has no mmap dependency, so payloads are
//! copied into owned buffers ([`VfsStats::allocated_read_buffers`]) and
//! [`VfsStats::zero_copy_reads`] stays zero. The footer is found in a
//! bounded tail window ([`FOOTER_SCAN_WINDOW`]), never by reading a whole
//! multi-gigabyte container into memory.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use crate::pak_format::{
    FOOTER_SIZE, HEADER_SIZE, Integrity, PakEntry, PakError, PakFooter, decode_entry,
    find_latest_footer_in, parse_toc, payload_crc32, validate_header,
};
use crate::vfs_writer::{PakWrite, VacuumOutcome, VfsError, VfsWriter, read_exact_at};

/// Bytes of the container's tail scanned for the newest intact footer.
pub const FOOTER_SCAN_WINDOW: usize = 4 * 1024 * 1024;

/// Pending payload bytes held in memory before an insert waits for a flush.
pub const MAX_PENDING_BYTES: u64 = 64 * 1024 * 1024;

/// Reads the header, the newest intact footer and the TOC of an open file.
///
/// Only the footer window and the TOC are read: payloads stay in the file
/// and are read entry by entry. Every offset is bounds-checked against
/// `file_len` before it is used.
pub(crate) fn read_index(
    file: &File,
    file_len: u64,
) -> Result<(PakFooter, Vec<PakEntry>), VfsError> {
    let mut header = [0u8; HEADER_SIZE];
    read_exact_at(file, &mut header, 0)?;
    validate_header(&header)?;
    if file_len < (HEADER_SIZE + FOOTER_SIZE) as u64 {
        return Err(PakError::TooShort {
            what: "pak footer",
            need: FOOTER_SIZE,
            have: (file_len as usize).saturating_sub(HEADER_SIZE),
        }
        .into());
    }
    let window = file_len.min(FOOTER_SCAN_WINDOW as u64) as usize;
    let window_start = file_len - window as u64;
    let mut tail = vec![0u8; window];
    read_exact_at(file, &mut tail, window_start)?;
    let (_pos, footer) =
        find_latest_footer_in(&tail, file_len).ok_or(PakError::BadMagic)?;
    footer.validate()?;
    footer.validate_index(file_len)?;
    let index_size = usize::try_from(footer.index_size).map_err(|_| PakError::IndexOutOfBounds {
        offset: footer.index_offset,
        size: footer.index_size,
        file_len,
    })?;
    if u64::from(footer.entry_count) * crate::pak_format::ENTRY_SIZE as u64 != footer.index_size {
        return Err(PakError::TocTruncated {
            entry_count: footer.entry_count,
            need: footer.entry_count as usize * crate::pak_format::ENTRY_SIZE,
            have: index_size,
        }
        .into());
    }
    let mut toc = vec![0u8; index_size];
    read_exact_at(file, &mut toc, footer.index_offset)?;
    let entries = parse_toc(&toc, footer.entry_count)?;
    Ok((footer, entries))
}

/// One open read-only view of the container.
struct VfsReader {
    file: File,
    len: u64,
    entries: HashMap<u64, PakEntry>,
}

/// The current view and the writer generation it came from.
struct ReaderState {
    generation: u64,
    reader: Option<Arc<VfsReader>>,
}

/// An entry queued for the writer and not yet published in the TOC.
struct Pending {
    meta: [u64; 2],
    payload: Arc<Vec<u8>>,
    seq: u64,
}

/// Atomic counters of a store.
#[derive(Default)]
struct Counters {
    hits: AtomicU64,
    misses: AtomicU64,
    corruptions: AtomicU64,
    crc32_checks: AtomicU64,
    crc32_failures: AtomicU64,
    bytes_read: AtomicU64,
    bytes_written: AtomicU64,
    writes: AtomicU64,
    vacuums: AtomicU64,
    backend_errors: AtomicU64,
    allocated_read_buffers: AtomicU64,
    rejected_writes: AtomicU64,
}

/// Snapshot of a store's counters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VfsStats {
    /// Lookups served.
    pub hits: u64,
    /// Lookups that found nothing usable.
    pub misses: u64,
    /// Entries rejected for corruption (bad bounds, CRC, flags or decode).
    pub corruptions: u64,
    /// Payload CRC32 checks performed.
    pub crc32_checks: u64,
    /// CRC32 checks that failed.
    pub crc32_failures: u64,
    /// Uncompressed bytes served.
    pub bytes_read: u64,
    /// Payload bytes handed to the writer.
    pub bytes_written: u64,
    /// Entries handed to the writer.
    pub writes: u64,
    /// Compactions requested through this store.
    pub vacuums: u64,
    /// Entries currently in the published index.
    pub entries: u64,
    /// Entries in the pending map.
    pub pending: u64,
    /// I/O or writer errors surfaced to callers.
    pub backend_errors: u64,
    /// Reads served without a copy (always zero with positional reads).
    pub zero_copy_reads: u64,
    /// Buffers allocated to read payloads.
    pub allocated_read_buffers: u64,
    /// Writes refused without blocking.
    pub rejected_writes: u64,
}

/// A keyed store over one VODKAPAK container.
pub struct VfsStore {
    path: PathBuf,
    writer: Option<VfsWriter>,
    reader: RwLock<ReaderState>,
    pending: RwLock<HashMap<u64, Pending>>,
    pending_bytes: AtomicU64,
    next_seq: AtomicU64,
    forgotten: Mutex<HashSet<u64>>,
    counters: Counters,
}

impl std::fmt::Debug for VfsStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VfsStore")
            .field("path", &self.path)
            .field("writable", &self.writer.is_some())
            .finish()
    }
}

impl VfsStore {
    /// Opens the container at `path`, creating it when possible.
    ///
    /// When another writer owns it, the store opens read-only instead of
    /// failing: callers can then fall back to the legacy directory cache.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, VfsError> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            larp_core::ensure_outside_repo(parent)?;
        }
        let writer = match VfsWriter::open(&path) {
            Ok(writer) => Some(writer),
            Err(VfsError::Busy { .. }) => None,
            Err(e) => return Err(e),
        };
        let store = VfsStore {
            path,
            writer,
            reader: RwLock::new(ReaderState {
                generation: u64::MAX,
                reader: None,
            }),
            pending: RwLock::new(HashMap::new()),
            pending_bytes: AtomicU64::new(0),
            next_seq: AtomicU64::new(0),
            forgotten: Mutex::new(HashSet::new()),
            counters: Counters::default(),
        };
        store.refresh()?;
        Ok(store)
    }

    /// The container this store reads and writes.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether this process owns the writer.
    pub fn is_writable(&self) -> bool {
        self.writer.is_some()
    }

    /// The writer's generation: changes after every vacuum.
    pub fn generation(&self) -> u64 {
        self.writer.as_ref().map_or(0, VfsWriter::generation)
    }

    /// A snapshot of the counters.
    pub fn stats(&self) -> VfsStats {
        let count = |counter: &AtomicU64| counter.load(Ordering::Relaxed);
        let (entries, pending) = {
            let entries = self
                .reader
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .reader
                .as_ref()
                .map_or(0, |r| r.entries.len() as u64);
            let pending = self
                .pending
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .len() as u64;
            (entries, pending)
        };
        VfsStats {
            hits: count(&self.counters.hits),
            misses: count(&self.counters.misses),
            corruptions: count(&self.counters.corruptions),
            crc32_checks: count(&self.counters.crc32_checks),
            crc32_failures: count(&self.counters.crc32_failures),
            bytes_read: count(&self.counters.bytes_read),
            bytes_written: count(&self.counters.bytes_written),
            writes: count(&self.counters.writes),
            vacuums: count(&self.counters.vacuums),
            entries,
            pending,
            backend_errors: count(&self.counters.backend_errors),
            zero_copy_reads: 0,
            allocated_read_buffers: count(&self.counters.allocated_read_buffers),
            rejected_writes: count(&self.counters.rejected_writes),
        }
    }

    /// The published records, for callers that rebuild an index.
    pub fn entries(&self) -> Vec<PakEntry> {
        let _ = self.ensure_fresh();
        let state = self.reader.read().unwrap_or_else(|e| e.into_inner());
        state
            .reader
            .as_ref()
            .map_or_else(Vec::new, |reader| reader.entries.values().copied().collect())
    }

    /// Whether the published index (or a pending write) holds `key`.
    pub fn contains(&self, key: u64) -> bool {
        if self.pending(key).is_some() {
            return true;
        }
        self.entry(key).is_some()
    }

    /// The pending write of `key`, if any.
    pub fn pending(&self, key: u64) -> Option<([u64; 2], Vec<u8>)> {
        let pending = self.pending.read().unwrap_or_else(|e| e.into_inner());
        pending
            .get(&key)
            .map(|p| (p.meta, p.payload.as_ref().clone()))
    }

    /// The published record of `key`, if any.
    pub fn entry(&self, key: u64) -> Option<PakEntry> {
        self.ensure_fresh().ok()?;
        if self.forgotten.lock().unwrap_or_else(|e| e.into_inner()).contains(&key) {
            return None;
        }
        let reader = {
            let state = self.reader.read().unwrap_or_else(|e| e.into_inner());
            state.reader.clone()?
        };
        reader.entries.get(&key).copied()
    }

    /// Reads `key` when its metadata words match `meta`.
    ///
    /// A damaged entry (bad flags, bounds, decompression or CRC) is forgotten
    /// and counted, and the lookup returns `Ok(None)`: corruption is a cache
    /// miss, not an error.
    pub fn get(&self, key: u64, meta: [u64; 2]) -> Result<Option<Vec<u8>>, VfsError> {
        let mut out = Vec::new();
        match self.get_into(key, meta, &mut out)? {
            true => Ok(Some(out)),
            false => Ok(None),
        }
    }

    /// [`Self::get`] into a reusable buffer.
    pub fn get_into(
        &self,
        key: u64,
        meta: [u64; 2],
        out: &mut Vec<u8>,
    ) -> Result<bool, VfsError> {
        out.clear();
        {
            let pending = self.pending.read().unwrap_or_else(|e| e.into_inner());
            if let Some(p) = pending.get(&key) {
                if p.meta == meta {
                    out.extend_from_slice(&p.payload);
                    self.counters.hits.fetch_add(1, Ordering::Relaxed);
                    return Ok(true);
                }
                self.counters.misses.fetch_add(1, Ordering::Relaxed);
                return Ok(false);
            }
        }
        if self.forgotten.lock().unwrap_or_else(|e| e.into_inner()).contains(&key) {
            self.counters.misses.fetch_add(1, Ordering::Relaxed);
            return Ok(false);
        }
        self.ensure_fresh()?;
        let reader = {
            let state = self.reader.read().unwrap_or_else(|e| e.into_inner());
            state.reader.clone()
        };
        let Some(reader) = reader else {
            self.counters.misses.fetch_add(1, Ordering::Relaxed);
            return Ok(false);
        };
        let Some(entry) = reader.entries.get(&key).copied() else {
            self.counters.misses.fetch_add(1, Ordering::Relaxed);
            return Ok(false);
        };
        if [entry.meta0, entry.meta1] != meta {
            self.counters.misses.fetch_add(1, Ordering::Relaxed);
            return Ok(false);
        }
        match self.read_entry(&reader, key, &entry, out) {
            Ok(true) => {
                self.counters.hits.fetch_add(1, Ordering::Relaxed);
                Ok(true)
            }
            Ok(false) => {
                self.counters.misses.fetch_add(1, Ordering::Relaxed);
                Ok(false)
            }
            Err(e) => {
                self.counters.backend_errors.fetch_add(1, Ordering::Relaxed);
                Err(e)
            }
        }
    }

    /// Reads, validates and decodes one entry into `out`.
    fn read_entry(
        &self,
        reader: &VfsReader,
        key: u64,
        entry: &PakEntry,
        out: &mut Vec<u8>,
    ) -> Result<bool, VfsError> {
        if entry.validate_data(reader.len).is_err() {
            self.reject(key, "payload outside the file");
            return Ok(false);
        }
        let mut stored = vec![0u8; entry.stored_size as usize];
        self.counters
            .allocated_read_buffers
            .fetch_add(1, Ordering::Relaxed);
        read_exact_at(&reader.file, &mut stored, entry.data_offset)?;
        if let Err(reason) = decode_entry(entry, &stored, out) {
            self.reject(key, &reason);
            return Ok(false);
        }
        match entry.integrity() {
            Integrity::Corrupt => {
                self.reject(key, "damaged integrity flags");
                return Ok(false);
            }
            Integrity::Checked(expected) => {
                self.counters.crc32_checks.fetch_add(1, Ordering::Relaxed);
                let actual = payload_crc32(out);
                if actual != expected {
                    self.counters.crc32_failures.fetch_add(1, Ordering::Relaxed);
                    self.reject(
                        key,
                        &format!("crc32 mismatch: stored {expected:#010x}, computed {actual:#010x}"),
                    );
                    return Ok(false);
                }
            }
            Integrity::Legacy => {}
        }
        self.counters
            .bytes_read
            .fetch_add(out.len() as u64, Ordering::Relaxed);
        Ok(true)
    }

    /// Drops a damaged key from the pending map and from serving until the
    /// next refresh.
    fn reject(&self, key: u64, reason: &str) {
        self.counters.corruptions.fetch_add(1, Ordering::Relaxed);
        self.forgotten
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key);
        if let Some(p) = self
            .pending
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&key)
        {
            self.pending_bytes
                .fetch_sub(p.payload.len() as u64, Ordering::Relaxed);
        }
        tracing::warn!(key, reason, "vfs: dropping a corrupt entry");
    }

    /// Stops serving `key` until the next refresh.
    pub fn forget(&self, key: u64) {
        self.forgotten
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key);
    }

    /// Queues one entry, waiting while the writer's queue is full.
    pub fn insert(
        &self,
        key: u64,
        meta: [u64; 2],
        kind: u8,
        payload: Vec<u8>,
    ) -> Result<(), VfsError> {
        let Some(writer) = &self.writer else {
            return Err(VfsError::ReadOnly);
        };
        let seq = self.next_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let bytes = payload.len() as u64;
        writer.write(PakWrite {
            key,
            meta,
            kind,
            payload: payload.clone(),
        })?;
        {
            let mut pending = self.pending.write().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = pending.insert(
                key,
                Pending {
                    meta,
                    payload: Arc::new(payload),
                    seq,
                },
            ) {
                self.pending_bytes
                    .fetch_sub(old.payload.len() as u64, Ordering::Relaxed);
            }
        }
        self.pending_bytes.fetch_add(bytes, Ordering::Relaxed);
        self.counters.writes.fetch_add(1, Ordering::Relaxed);
        self.counters.bytes_written.fetch_add(bytes, Ordering::Relaxed);
        if self.pending_bytes.load(Ordering::Relaxed) > MAX_PENDING_BYTES {
            self.flush()?;
        }
        Ok(())
    }

    /// [`Self::insert`] without waiting: [`VfsError::WouldBlock`] when the
    /// writer's queue is full or over budget.
    pub fn try_insert(
        &self,
        key: u64,
        meta: [u64; 2],
        kind: u8,
        payload: Vec<u8>,
    ) -> Result<(), VfsError> {
        let Some(writer) = &self.writer else {
            return Err(VfsError::ReadOnly);
        };
        let seq = self.next_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let bytes = payload.len() as u64;
        match writer.try_write(PakWrite {
            key,
            meta,
            kind,
            payload: payload.clone(),
        }) {
            Ok(()) => {}
            Err(e) => {
                self.counters.rejected_writes.fetch_add(1, Ordering::Relaxed);
                return Err(e);
            }
        }
        {
            let mut pending = self.pending.write().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = pending.insert(
                key,
                Pending {
                    meta,
                    payload: Arc::new(payload),
                    seq,
                },
            ) {
                self.pending_bytes
                    .fetch_sub(old.payload.len() as u64, Ordering::Relaxed);
            }
        }
        self.pending_bytes.fetch_add(bytes, Ordering::Relaxed);
        self.counters.writes.fetch_add(1, Ordering::Relaxed);
        self.counters.bytes_written.fetch_add(bytes, Ordering::Relaxed);
        Ok(())
    }

    /// Waits until everything queued before this call is on disk, then
    /// publishes the new TOC and drops the settled pending entries.
    pub fn flush(&self) -> Result<(), VfsError> {
        let Some(writer) = &self.writer else {
            return Ok(());
        };
        let seq = self.next_seq.load(Ordering::Acquire);
        writer.flush()?;
        self.refresh()?;
        self.drop_published(seq);
        Ok(())
    }

    /// Publishes what the writer already put on disk and drops settled
    /// pending entries.
    pub fn settle(&self) -> Result<(), VfsError> {
        self.refresh()?;
        self.drop_published(u64::MAX);
        Ok(())
    }

    /// Removes pending entries up to `seq` that the TOC now holds.
    fn drop_published(&self, seq: u64) {
        let published = {
            let state = self.reader.read().unwrap_or_else(|e| e.into_inner());
            state.reader.clone()
        };
        let mut pending = self.pending.write().unwrap_or_else(|e| e.into_inner());
        pending.retain(|key, p| {
            let settled = p.seq <= seq
                && published.as_ref().and_then(|r| r.entries.get(key)).is_some_and(
                    |entry| [entry.meta0, entry.meta1] == p.meta,
                );
            if settled {
                self.pending_bytes
                    .fetch_sub(p.payload.len() as u64, Ordering::Relaxed);
            }
            !settled
        });
    }

    /// Re-reads the index (after a vacuum, or when another generation was
    /// published).
    pub fn refresh(&self) -> Result<(), VfsError> {
        let mut state = self.reader.write().unwrap_or_else(|e| e.into_inner());
        self.refresh_locked(&mut state)
    }

    fn refresh_locked(&self, state: &mut ReaderState) -> Result<(), VfsError> {
        let generation = self.generation();
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                state.generation = generation;
                state.reader = None;
                return Ok(());
            }
            Err(e) => return Err(e.into()),
        };
        let len = file.metadata()?.len();
        match read_index(&file, len) {
            Ok((_footer, entries)) => {
                state.reader = Some(Arc::new(VfsReader {
                    file,
                    len,
                    entries: entries.into_iter().map(|e| (e.key, e)).collect(),
                }));
            }
            // No intact footer yet: an empty store, not an error.
            Err(VfsError::Pak(_)) => state.reader = None,
            Err(e) => return Err(e),
        }
        state.generation = generation;
        self.forgotten
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        Ok(())
    }

    /// Re-reads the index when the writer published a new generation.
    fn ensure_fresh(&self) -> Result<(), VfsError> {
        let generation = self.generation();
        if self
            .reader
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .generation
            == generation
        {
            return Ok(());
        }
        self.refresh()
    }

    /// Compacts the container now and re-reads the index.
    pub fn vacuum(&self) -> Result<VacuumOutcome, VfsError> {
        let Some(writer) = &self.writer else {
            return Err(VfsError::ReadOnly);
        };
        let outcome = writer.vacuum()?;
        self.counters.vacuums.fetch_add(1, Ordering::Relaxed);
        self.refresh()?;
        Ok(outcome)
    }

    /// Keeps only `keep`, compacts and re-reads the index.
    pub fn prune(&self, keep: &BTreeSet<u64>) -> Result<VacuumOutcome, VfsError> {
        let Some(writer) = &self.writer else {
            return Err(VfsError::ReadOnly);
        };
        let outcome = writer.prune(keep.clone())?;
        {
            let mut pending = self.pending.write().unwrap_or_else(|e| e.into_inner());
            pending.retain(|key, p| {
                let kept = keep.contains(key);
                if !kept {
                    self.pending_bytes
                        .fetch_sub(p.payload.len() as u64, Ordering::Relaxed);
                }
                kept
            });
        }
        self.counters.vacuums.fetch_add(1, Ordering::Relaxed);
        self.refresh()?;
        Ok(outcome)
    }

    /// Flushes, ends the writer and joins its thread.
    pub fn shutdown(self) -> Result<(), VfsError> {
        match self.writer {
            Some(writer) => writer.shutdown(),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pak_format::{KIND_PIPELINE, KIND_SHADER, open_toc};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "vodka-vfs-store-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }

        fn pak(&self) -> PathBuf {
            self.0.join("shader.pak")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn round_trip_through_pending_and_published() {
        let dir = TempDir::new();
        let store = VfsStore::open(dir.pak()).unwrap();
        assert!(store.is_writable());
        store.insert(1, [2, 3], KIND_SHADER, b"one".to_vec()).unwrap();
        // Readable from the pending map before the writer flushes.
        assert_eq!(store.get(1, [2, 3]).unwrap(), Some(b"one".to_vec()));
        store.flush().unwrap();
        // And from the container afterwards.
        assert_eq!(store.get(1, [2, 3]).unwrap(), Some(b"one".to_vec()));
        assert_eq!(store.get(2, [0, 0]).unwrap(), None);
        // A different metadata word is a miss, never another entry's bytes.
        assert_eq!(store.get(1, [2, 4]).unwrap(), None);
        let stats = store.stats();
        assert_eq!(stats.hits, 2);
        assert!(stats.misses >= 2);
        assert_eq!(stats.pending, 0, "the flush settled the pending entry");
        store.shutdown().unwrap();
    }

    #[test]
    fn a_second_store_is_read_only_and_serves_the_published_entries() {
        let dir = TempDir::new();
        let owner = VfsStore::open(dir.pak()).unwrap();
        owner.insert(9, [0, 0], KIND_SHADER, b"kept".to_vec()).unwrap();
        owner.flush().unwrap();

        let reader = VfsStore::open(dir.pak()).unwrap();
        assert!(!reader.is_writable());
        assert_eq!(reader.get(9, [0, 0]).unwrap(), Some(b"kept".to_vec()));
        assert!(matches!(
            reader.insert(10, [0, 0], KIND_SHADER, b"no".to_vec()),
            Err(VfsError::ReadOnly)
        ));
        drop(reader);
        owner.shutdown().unwrap();
    }

    #[test]
    fn a_corrupted_payload_is_a_miss_and_is_forgotten() {
        let dir = TempDir::new();
        let store = VfsStore::open(dir.pak()).unwrap();
        store.insert(5, [0, 0], KIND_SHADER, b"payload to protect".to_vec()).unwrap();
        store.flush().unwrap();
        store.shutdown().unwrap();

        // Flip one byte of the stored payload.
        let data = std::fs::read(dir.pak()).unwrap();
        let (_, entries) = open_toc(&data).unwrap();
        let entry = entries.iter().find(|e| e.key == 5).unwrap();
        let at = entry.data_offset as usize + 2;
        let mut damaged = data.clone();
        damaged[at] ^= 0xff;
        std::fs::write(dir.pak(), &damaged).unwrap();

        let store = VfsStore::open(dir.pak()).unwrap();
        assert_eq!(store.get(5, [0, 0]).unwrap(), None, "corruption is a miss");
        let stats = store.stats();
        assert_eq!(stats.corruptions, 1);
        assert_eq!(stats.crc32_failures, 1);
        // Forgotten: the next lookup does not even try again.
        assert_eq!(store.get(5, [0, 0]).unwrap(), None);
        assert_eq!(store.stats().corruptions, 1);
        drop(store);
    }

    #[test]
    fn a_damaged_integrity_flag_is_never_served_as_legacy() {
        let dir = TempDir::new();
        let store = VfsStore::open(dir.pak()).unwrap();
        store.insert(6, [0, 0], KIND_SHADER, b"bytes".to_vec()).unwrap();
        store.flush().unwrap();
        store.shutdown().unwrap();

        let data = std::fs::read(dir.pak()).unwrap();
        let (footer, entries) = open_toc(&data).unwrap();
        let entry = entries.iter().find(|e| e.key == 6).unwrap();
        // The TOC record is at the footer's index; find the record by key.
        let toc = &data[footer.index_offset as usize..][..footer.index_size as usize];
        let record = toc
            .chunks_exact(crate::pak_format::ENTRY_SIZE)
            .position(|chunk| PakEntry::from_bytes(chunk).unwrap().key == 6)
            .expect("record of key 6");
        let at = footer.index_offset as usize + record * crate::pak_format::ENTRY_SIZE;
        let mut damaged = data.clone();
        damaged[at + 46] = 2; // flags: neither legacy nor checked
        std::fs::write(dir.pak(), &damaged).unwrap();
        let _ = entry;

        let store = VfsStore::open(dir.pak()).unwrap();
        assert_eq!(store.get(6, [0, 0]).unwrap(), None);
        assert_eq!(store.stats().corruptions, 1);
        drop(store);
    }

    #[test]
    fn vacuum_is_visible_to_the_reader() {
        let dir = TempDir::new();
        let store = VfsStore::open(dir.pak()).unwrap();
        for key in 0..16u64 {
            store
                .insert(key, [key, 0], KIND_PIPELINE, vec![0x33; 256])
                .unwrap();
        }
        store.flush().unwrap();
        for key in 0..8u64 {
            store.insert(key, [key, 1], KIND_PIPELINE, vec![0x33; 256]).unwrap();
        }
        let outcome = store.vacuum().unwrap();
        assert_eq!(outcome.entries_kept, 16);
        for key in 0..8u64 {
            assert_eq!(store.get(key, [key, 1]).unwrap(), Some(vec![0x33; 256]));
        }
        assert_eq!(store.stats().vacuums, 1);
        store.shutdown().unwrap();
    }

    #[test]
    fn concurrent_writers_and_readers_agree() {
        let dir = TempDir::new();
        let store = Arc::new(VfsStore::open(dir.pak()).unwrap());
        let threads: Vec<_> = (0..4u64)
            .map(|t| {
                let store = Arc::clone(&store);
                std::thread::spawn(move || {
                    for i in 0..32u64 {
                        let key = t * 32 + i;
                        let payload = format!("entry {key}");
                        store.insert(key, [t, i], KIND_SHADER, payload.into_bytes()).unwrap();
                        assert_eq!(
                            store.get(key, [t, i]).unwrap(),
                            Some(format!("entry {key}").into_bytes())
                        );
                    }
                    store.flush().unwrap();
                })
            })
            .collect();
        for thread in threads {
            thread.join().unwrap();
        }
        for t in 0..4u64 {
            for i in 0..32u64 {
                let key = t * 32 + i;
                assert_eq!(
                    store.get(key, [t, i]).unwrap(),
                    Some(format!("entry {key}").into_bytes())
                );
            }
        }
        let store = Arc::try_unwrap(store).expect("one owner");
        store.shutdown().unwrap();
    }

    #[test]
    fn prune_keeps_only_the_given_keys() {
        let dir = TempDir::new();
        let store = VfsStore::open(dir.pak()).unwrap();
        for key in 0..8u64 {
            store.insert(key, [0, 0], KIND_SHADER, b"x".to_vec()).unwrap();
        }
        store.flush().unwrap();
        let keep: BTreeSet<u64> = [2, 5].into_iter().collect();
        let outcome = store.prune(&keep).unwrap();
        assert_eq!(outcome.entries_kept, 2);
        assert!(store.get(2, [0, 0]).unwrap().is_some());
        assert!(store.get(5, [0, 0]).unwrap().is_some());
        assert!(store.get(0, [0, 0]).unwrap().is_none());
        store.shutdown().unwrap();
    }

    #[test]
    fn a_legacy_entry_without_a_crc_is_served() {
        let dir = TempDir::new();
        // Build a version-1-style entry by hand: flag 0, no CRC.
        let payload = b"legacy".to_vec();
        let entry = PakEntry {
            key: 3,
            data_offset: 64,
            stored_size: payload.len() as u32,
            raw_size: payload.len() as u32,
            ..PakEntry::default()
        };
        let mut image = crate::pak_format::header_bytes().to_vec();
        image.resize(64, 0);
        image.extend_from_slice(&payload);
        let toc = crate::pak_format::serialize_toc(&[entry]);
        let footer = PakFooter::new(1, image.len() as u64, toc.len() as u64, 0);
        image.extend_from_slice(&toc);
        image.extend_from_slice(&footer.to_bytes());
        std::fs::write(dir.pak(), &image).unwrap();

        let store = VfsStore::open(dir.pak()).unwrap();
        assert_eq!(store.get(3, [0, 0]).unwrap(), Some(payload));
        assert_eq!(store.stats().crc32_checks, 0, "legacy entries are unchecked");
        store.shutdown().unwrap();
    }
}
