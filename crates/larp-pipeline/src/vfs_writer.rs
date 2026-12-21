//! Background writer of a VODKAPAK container.
//!
//! One dedicated thread owns the file. Foreground threads hand it
//! [`PakWrite`] payloads through a bounded channel and get
//! [`WriterCommand::Flush`] acknowledgements when they need the bytes on
//! disk. The writer batches entries (32 entries or 500 ms, whichever comes
//! first), deduplicates keys within a batch (keeping the latest write),
//! compresses each payload with zlib when that shrinks it, appends the
//! payloads over the previous TOC and rewrites the TOC plus
//! [`crate::pak_format::PakFooter`] after them.
//!
//! When dead space grows past a quarter of the file, the writer compacts
//! the container into a sibling temporary file, keeps only live payloads and
//! atomically renames it over the old file. The [`VfsWriter::generation`]
//! counter is bumped at that point so readers know to reopen.
//!
//! One writer owns a container at a time: opening takes an exclusive lock on
//! `<pak>.lock`, so a second process (or handle) fails with
//! [`VfsError::Busy`] instead of interleaving appends. Readers do not take
//! the lock: they only read and validate the footer.
//!
//! The queue between the foreground and the writer is bounded twice: by
//! [`COMMAND_CAPACITY`] commands and by [`MAX_QUEUED_BYTES`] payload bytes, so
//! a burst of large blobs cannot queue gigabytes.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use crate::pak_format::{
    COMPRESSION_LZ4, COMPRESSION_NONE, COMPRESSION_ZLIB, FOOTER_SIZE, HEADER_SIZE, PakEntry,
    PakError, PakFooter,
    align_up_64, header_bytes, payload_crc32, serialize_toc,
};

/// Commands the writer thread consumes.
#[derive(Debug)]
pub enum WriterCommand {
    /// Append one entry at the next batch flush.
    Write(PakWrite),
    /// Flush the pending batch, then acknowledge.
    Flush(std::sync::mpsc::Sender<Result<(), VfsError>>),
    /// Flush, then compact the file, then acknowledge.
    Vacuum(std::sync::mpsc::Sender<Result<VacuumOutcome, VfsError>>),
    /// Flush, keep only these keys, compact the file, then acknowledge.
    Prune(BTreeSet<u64>, std::sync::mpsc::Sender<Result<VacuumOutcome, VfsError>>),
    /// Flush, close the file and end the thread.
    Shutdown(std::sync::mpsc::Sender<Result<(), VfsError>>),
}

/// One payload handed to the writer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PakWrite {
    /// Content key of the entry.
    pub key: u64,
    /// Opaque metadata words stored with the entry and validated on read.
    pub meta: [u64; 2],
    /// What the payload is ([`crate::pak_format::KIND_SHADER`], ...).
    pub kind: u8,
    /// Uncompressed bytes to store.
    pub payload: Vec<u8>,
}

/// Result of an atomic compaction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VacuumOutcome {
    /// Entries copied to the new file.
    pub entries_kept: u32,
    /// File size before compaction.
    pub bytes_before: u64,
    /// File size after compaction.
    pub bytes_after: u64,
    /// [`VfsWriter::generation`] after the rename.
    pub generation: u64,
}

/// Counters shared between the writer thread and its handle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WriterStats {
    /// Entries accepted since the writer opened.
    pub entries: u64,
    /// Batches written to disk.
    pub flushes: u64,
    /// Compactions performed.
    pub vacuums: u64,
    /// Payload bytes written (compressed).
    pub bytes_written: u64,
    /// Dead bytes currently in the file.
    pub dead_bytes: u64,
    /// Writes discarded because a later write of the same key was in the
    /// same batch.
    pub coalesced_writes: u64,
}

/// Errors of the VFS.
#[derive(Debug)]
pub enum VfsError {
    /// The container layout.
    Pak(PakError),
    /// An I/O error.
    Io(std::io::Error),
    /// The writer is no longer running.
    Stopped,
    /// The writer thread panicked.
    WorkerPanicked,
    /// Another writer owns the container.
    Busy { path: PathBuf },
    /// The store was opened read-only (another writer owns the file).
    ReadOnly,
    /// A queued entry was refused without blocking.
    WouldBlock,
    /// An entry failed validation and was not served.
    CorruptEntry { key: u64, reason: String },
    /// A path inside the repository was refused.
    Policy(larp_core::PolicyError),
}

impl std::fmt::Display for VfsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VfsError::Pak(e) => write!(f, "{e}"),
            VfsError::Io(e) => write!(f, "io error: {e}"),
            VfsError::Stopped => write!(f, "vfs writer is no longer running"),
            VfsError::WorkerPanicked => write!(f, "vfs writer thread panicked"),
            VfsError::Busy { path } => write!(f, "another writer owns {}", path.display()),
            VfsError::ReadOnly => write!(f, "the vfs was opened read-only"),
            VfsError::WouldBlock => write!(f, "the vfs queue is full"),
            VfsError::CorruptEntry { key, reason } => {
                write!(f, "corrupt entry {key:#018x}: {reason}")
            }
            VfsError::Policy(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for VfsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            VfsError::Pak(e) => Some(e),
            VfsError::Io(e) => Some(e),
            VfsError::Policy(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for VfsError {
    fn from(e: std::io::Error) -> Self {
        VfsError::Io(e)
    }
}

impl From<PakError> for VfsError {
    fn from(e: PakError) -> Self {
        VfsError::Pak(e)
    }
}

impl From<larp_core::PolicyError> for VfsError {
    fn from(e: larp_core::PolicyError) -> Self {
        VfsError::Policy(e)
    }
}

/// Commands that may wait in the channel.
pub const COMMAND_CAPACITY: usize = 1024;

/// Payload bytes that may wait in the channel.
pub const MAX_QUEUED_BYTES: u64 = 256 * 1024 * 1024;

/// Writes collected before a batch is committed.
const BATCH_ENTRIES: usize = 32;

/// How long the first buffered write waits for the batch to fill.
const BATCH_WAIT: Duration = Duration::from_millis(500);

/// Reads exactly `buf.len()` bytes at `offset` without moving the file
/// cursor.
#[cfg(windows)]
pub(crate) fn read_exact_at(file: &File, mut buf: &mut [u8], mut offset: u64) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        match file.seek_read(buf, offset) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "short read",
                ));
            }
            Ok(n) => {
                buf = &mut buf[n..];
                offset += n as u64;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// See the Windows version: reads exactly `buf.len()` bytes at `offset`.
#[cfg(unix)]
pub(crate) fn read_exact_at(file: &File, mut buf: &mut [u8], mut offset: u64) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    while !buf.is_empty() {
        match file.read_at(buf, offset) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "short read",
                ));
            }
            Ok(n) => {
                buf = &mut buf[n..];
                offset += n as u64;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The byte budget of the queue: producers reserve a payload's length and
/// the writer releases it once consumed.
struct ByteBudget {
    state: Mutex<BudgetState>,
    room: Condvar,
}

#[derive(Default)]
struct BudgetState {
    bytes: u64,
    closed: bool,
}

impl ByteBudget {
    fn new() -> Self {
        Self {
            state: Mutex::new(BudgetState::default()),
            room: Condvar::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BudgetState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reserves `bytes`, waiting while the queue is over budget. One write
    /// larger than the whole budget is admitted when the queue is empty.
    fn reserve(&self, bytes: u64) -> Result<(), VfsError> {
        let mut state = self.lock();
        while !state.closed && state.bytes > 0 && state.bytes.saturating_add(bytes) > MAX_QUEUED_BYTES {
            state = self.room.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        if state.closed {
            return Err(VfsError::Stopped);
        }
        state.bytes = state.bytes.saturating_add(bytes);
        Ok(())
    }

    /// [`Self::reserve`] without waiting.
    fn try_reserve(&self, bytes: u64) -> Result<(), VfsError> {
        let mut state = self.lock();
        if state.closed {
            return Err(VfsError::Stopped);
        }
        if state.bytes > 0 && state.bytes.saturating_add(bytes) > MAX_QUEUED_BYTES {
            return Err(VfsError::WouldBlock);
        }
        state.bytes = state.bytes.saturating_add(bytes);
        Ok(())
    }

    fn release(&self, bytes: u64) {
        let mut state = self.lock();
        state.bytes = state.bytes.saturating_sub(bytes);
        drop(state);
        self.room.notify_all();
    }

    fn close(&self) {
        self.lock().closed = true;
        self.room.notify_all();
    }
}

/// Handle of the writer thread, shared by every caller of a store.
pub struct VfsWriter {
    path: PathBuf,
    tx: SyncSender<WriterCommand>,
    budget: Arc<ByteBudget>,
    generation: Arc<AtomicU64>,
    stats: Arc<Mutex<WriterStats>>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// The exclusive `<pak>.lock` handle: released when the writer drops.
    _lock: File,
}

impl std::fmt::Debug for VfsWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VfsWriter").field("path", &self.path).finish()
    }
}

impl VfsWriter {
    /// Opens (or creates) the container at `path` and starts its writer
    /// thread. Fails with [`VfsError::Busy`] when another writer owns it.
    pub fn open(path: impl Into<PathBuf>) -> Result<Self, VfsError> {
        let path = path.into();
        if let Some(parent) = path.parent() {
            larp_core::ensure_outside_repo(parent)?;
            std::fs::create_dir_all(parent)?;
        }
        let lock_path = lock_path(&path);
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(VfsError::Busy {
                    path: path.clone(),
                });
            }
            Err(TryLockError::Error(e)) => return Err(VfsError::Io(e)),
        }
        remove_stale_temporaries(&path);
        let mut state = WriterState::open(path.clone())?;
        let (tx, rx) = sync_channel(COMMAND_CAPACITY);
        let budget = Arc::new(ByteBudget::new());
        let generation = Arc::new(AtomicU64::new(0));
        let stats = Arc::new(Mutex::new(WriterStats::default()));
        state.generation = Arc::clone(&generation);
        state.stats = Arc::clone(&stats);
        let worker_budget = Arc::clone(&budget);
        let thread = std::thread::Builder::new()
            .name("vfs-writer".to_owned())
            .spawn(move || run(state, rx, worker_budget))
            .map_err(VfsError::Io)?;
        Ok(VfsWriter {
            path,
            tx,
            budget,
            generation,
            stats,
            thread: Some(thread),
            _lock: lock,
        })
    }

    /// The container this writer owns.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Bumped after every successful vacuum: readers holding an older
    /// value must reopen.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// A snapshot of the writer's counters.
    pub fn stats(&self) -> WriterStats {
        *self.stats.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Queues one payload, waiting while the queue is full or over budget.
    pub fn write(&self, write: PakWrite) -> Result<(), VfsError> {
        let bytes = write.payload.len() as u64;
        self.budget.reserve(bytes)?;
        match self.tx.send(WriterCommand::Write(write)) {
            Ok(()) => Ok(()),
            Err(_) => {
                self.budget.release(bytes);
                Err(VfsError::Stopped)
            }
        }
    }

    /// [`Self::write`] without waiting: [`VfsError::WouldBlock`] when the
    /// queue is full or over budget.
    pub fn try_write(&self, write: PakWrite) -> Result<(), VfsError> {
        let bytes = write.payload.len() as u64;
        self.budget.try_reserve(bytes)?;
        match self.tx.try_send(WriterCommand::Write(write)) {
            Ok(()) => Ok(()),
            Err(std::sync::mpsc::TrySendError::Full(_)) => {
                self.budget.release(bytes);
                Err(VfsError::WouldBlock)
            }
            Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                self.budget.release(bytes);
                Err(VfsError::Stopped)
            }
        }
    }

    /// Waits until every queued payload is on disk (one `sync_data`).
    pub fn flush(&self) -> Result<(), VfsError> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx
            .send(WriterCommand::Flush(tx))
            .map_err(|_| VfsError::Stopped)?;
        rx.recv().map_err(|_| VfsError::WorkerPanicked)?
    }

    /// Flushes and compacts the container.
    pub fn vacuum(&self) -> Result<VacuumOutcome, VfsError> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx
            .send(WriterCommand::Vacuum(tx))
            .map_err(|_| VfsError::Stopped)?;
        rx.recv().map_err(|_| VfsError::WorkerPanicked)?
    }

    /// Flushes, keeps only `keep` and compacts.
    pub fn prune(&self, keep: BTreeSet<u64>) -> Result<VacuumOutcome, VfsError> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx
            .send(WriterCommand::Prune(keep, tx))
            .map_err(|_| VfsError::Stopped)?;
        rx.recv().map_err(|_| VfsError::WorkerPanicked)?
    }

    /// Flushes what is queued, ends the writer thread and joins it.
    pub fn shutdown(mut self) -> Result<(), VfsError> {
        let result = self.stop();
        self.join();
        result
    }

    fn stop(&self) -> Result<(), VfsError> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.tx
            .send(WriterCommand::Shutdown(tx))
            .map_err(|_| VfsError::Stopped)?;
        rx.recv().map_err(|_| VfsError::WorkerPanicked)?
    }

    fn join(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for VfsWriter {
    fn drop(&mut self) {
        if self.thread.is_some() {
            let _ = self.stop();
            self.join();
        }
        self.budget.close();
    }
}

/// `<pak>.lock` beside the container.
pub(crate) fn lock_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".lock");
    path.with_file_name(name)
}

/// Removes temporaries a dead writer left behind; runs only under the lock.
fn remove_stale_temporaries(path: &Path) {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let prefix = format!("{}.tmp-", name.to_string_lossy());
    let Ok(dir) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in dir.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Renames `tmp` over `path`, retrying while a mapped reader or an
/// antivirus/indexer holds the destination.
fn replace_file(tmp: &Path, path: &Path) -> std::io::Result<()> {
    const ATTEMPTS: u32 = 20;
    const BACKOFF: Duration = Duration::from_millis(25);
    /// `ERROR_SHARING_VIOLATION`, reported as `Other` on Windows.
    const SHARING_VIOLATION: i32 = 32;
    let mut attempt = 0;
    loop {
        match std::fs::rename(tmp, path) {
            Ok(()) => return Ok(()),
            Err(e)
                if (e.kind() == std::io::ErrorKind::PermissionDenied
                    || e.raw_os_error() == Some(SHARING_VIOLATION))
                    && attempt < ATTEMPTS =>
            {
                attempt += 1;
                std::thread::sleep(BACKOFF);
            }
            Err(e) => return Err(e),
        }
    }
}

/// Writes `len` zero bytes at the current position (`len < 64`).
fn write_padding(file: &mut File, len: u64) -> std::io::Result<()> {
    const ZEROS: [u8; 64] = [0; 64];
    if len > 0 {
        file.write_all(&ZEROS[..len as usize])?;
    }
    Ok(())
}

/// The stored form of one payload: LZ4 when that shrinks it, else zlib when
/// that shrinks it, else as-is. LZ4 is the primary codec; zlib stays for the
/// payloads it cannot shrink and for entries written by earlier builds.
fn compress_payload(payload: &[u8]) -> (Vec<u8>, u8) {
    if payload.is_empty() {
        return (Vec::new(), COMPRESSION_NONE);
    }
    if let Some(stored) = lz4_payload(payload) {
        return (stored, COMPRESSION_LZ4);
    }
    if let Some(stored) = zlib_payload(payload) {
        return (stored, COMPRESSION_ZLIB);
    }
    (payload.to_vec(), COMPRESSION_NONE)
}

/// The payload as an LZ4 block, when that is smaller.
fn lz4_payload(payload: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0u8; lz4_flex::block::get_maximum_output_size(payload.len())];
    let written = lz4_flex::block::compress_into(payload, &mut out).ok()?;
    if written >= payload.len() {
        return None;
    }
    out.truncate(written);
    Some(out)
}

/// The payload as a zlib stream, when that is smaller.
fn zlib_payload(payload: &[u8]) -> Option<Vec<u8>> {
    let bound = zlib_rs::compress_bound(payload.len());
    let mut out = vec![0u8; bound];
    let config = zlib_rs::DeflateConfig::default();
    let (written_len, code) = {
        let (written, code) = zlib_rs::compress_slice(&mut out, payload, config);
        (written.len(), code)
    };
    if !matches!(
        code,
        zlib_rs::ReturnCode::Ok | zlib_rs::ReturnCode::StreamEnd
    ) || written_len >= payload.len()
    {
        return None;
    }
    out.truncate(written_len);
    Some(out)
}

/// The writer thread's own state.
struct WriterState {
    path: PathBuf,
    file: File,
    entries: BTreeMap<u64, PakEntry>,
    file_len: u64,
    live_bytes: u64,
    dead_bytes: u64,
    generation: Arc<AtomicU64>,
    stats: Arc<Mutex<WriterStats>>,
    /// First error of a batch that had no acknowledgement of its own.
    error: Option<String>,
}

impl WriterState {
    fn open(path: PathBuf) -> Result<Self, VfsError> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)?;
        let mut file_len = file.metadata()?.len();
        // A new container starts with its header: payloads are appended
        // after it, never over it.
        if file_len == 0 {
            file.write_all(&header_bytes())?;
            file_len = HEADER_SIZE as u64;
        }
        let (entries, dead_bytes) = match crate::vfs::read_index(&file, file_len) {
            Ok((footer, entries)) => {
                let map: BTreeMap<u64, PakEntry> =
                    entries.into_iter().map(|entry| (entry.key, entry)).collect();
                (map, footer.dead_bytes)
            }
            Err(_) if file_len == 0 => (BTreeMap::new(), 0),
            // A file without an intact footer is kept, never truncated: its
            // bytes become dead space and the next auto-vacuum rewrites only
            // live entries.
            Err(_) => (BTreeMap::new(), file_len),
        };
        let live_bytes = entries.values().map(|e| u64::from(e.stored_size)).sum();
        Ok(WriterState {
            path,
            file,
            entries,
            file_len,
            live_bytes,
            dead_bytes,
            generation: Arc::new(AtomicU64::new(0)),
            stats: Arc::new(Mutex::new(WriterStats::default())),
            error: None,
        })
    }

    fn stats(&self) -> std::sync::MutexGuard<'_, WriterStats> {
        self.stats.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Appends the batch's payloads and publishes a fresh TOC and footer.
    fn commit(&mut self, batch: &mut Vec<PakWrite>) -> Result<(), VfsError> {
        if batch.is_empty() {
            self.file.sync_data()?;
            if self.dead_bytes > self.file_len / 4 {
                self.vacuum(None)?;
            }
            return Ok(());
        }
        let mut latest: BTreeMap<u64, PakWrite> = BTreeMap::new();
        let mut coalesced = 0u64;
        for write in batch.drain(..) {
            if latest.insert(write.key, write).is_some() {
                coalesced += 1;
            }
        }
        let accepted = latest.len() as u64;
        let mut written = 0u64;
        for (key, write) in latest {
            let (stored, compression) = compress_payload(&write.payload);
            let offset = align_up_64(self.file_len);
            let pad = offset - self.file_len;
            self.file.seek(SeekFrom::Start(self.file_len))?;
            write_padding(&mut self.file, pad)?;
            self.file.write_all(&stored)?;
            let mut entry = PakEntry {
                key,
                meta0: write.meta[0],
                meta1: write.meta[1],
                data_offset: offset,
                stored_size: stored.len() as u32,
                raw_size: write.payload.len() as u32,
                compression,
                kind: write.kind,
                ..PakEntry::default()
            };
            entry.set_crc32(payload_crc32(&write.payload));
            if let Some(old) = self.entries.insert(key, entry) {
                self.live_bytes = self.live_bytes.saturating_sub(u64::from(old.stored_size));
            }
            self.live_bytes += stored.len() as u64;
            written += stored.len() as u64;
            self.file_len = offset + stored.len() as u64;
        }
        let index_offset = self.file_len;
        let toc = serialize_toc(&self.entries.values().copied().collect::<Vec<_>>());
        self.file.seek(SeekFrom::Start(index_offset))?;
        self.file.write_all(&toc)?;
        let dead = index_offset.saturating_sub(self.live_bytes);
        let footer = PakFooter::new(self.entries.len() as u32, index_offset, toc.len() as u64, dead);
        self.file.write_all(&footer.to_bytes())?;
        self.file_len = index_offset + toc.len() as u64 + FOOTER_SIZE as u64;
        self.dead_bytes = dead;
        self.file.sync_data()?;
        {
            let mut stats = self.stats();
            stats.entries += accepted;
            stats.flushes += 1;
            stats.bytes_written += written;
            stats.dead_bytes = dead;
            stats.coalesced_writes += coalesced;
        }
        if footer.vacuum_needed(self.file_len) {
            self.vacuum(None)?;
        }
        Ok(())
    }

    /// Rewrites the container with only live (and, with `keep`, kept)
    /// entries, then atomically replaces it.
    fn vacuum(&mut self, keep: Option<&BTreeSet<u64>>) -> Result<VacuumOutcome, VfsError> {
        let bytes_before = self.file_len;
        let tmp = self.path.with_file_name(format!(
            "{}.tmp-{}",
            self.path.file_name().unwrap_or_default().to_string_lossy(),
            std::process::id()
        ));
        let result = (|| -> Result<(BTreeMap<u64, PakEntry>, u64, u64), VfsError> {
            let mut out = File::create(&tmp)?;
            out.write_all(&header_bytes())?;
            let mut len = HEADER_SIZE as u64;
            let mut kept = BTreeMap::new();
            let mut stored = Vec::new();
            for (&key, entry) in &self.entries {
                if keep.is_some_and(|keys| !keys.contains(&key)) {
                    continue;
                }
                stored.resize(entry.stored_size as usize, 0);
                read_exact_at(&self.file, &mut stored, entry.data_offset)?;
                let offset = align_up_64(len);
                write_padding(&mut out, offset - len)?;
                out.write_all(&stored)?;
                let mut moved = *entry;
                moved.data_offset = offset;
                kept.insert(key, moved);
                len = offset + stored.len() as u64;
            }
            let toc = serialize_toc(&kept.values().copied().collect::<Vec<_>>());
            out.write_all(&toc)?;
            let footer = PakFooter::new(kept.len() as u32, len, toc.len() as u64, 0);
            out.write_all(&footer.to_bytes())?;
            out.sync_data()?;
            let bytes_after = len + toc.len() as u64 + FOOTER_SIZE as u64;
            Ok((kept, bytes_after, footer.entry_count as u64))
        })();
        let (kept, bytes_after, count) = match result {
            Ok(done) => done,
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
        };
        replace_file(&tmp, &self.path)?;
        // Reopen: the old handle refers to the replaced file.
        self.file = OpenOptions::new().read(true).write(true).open(&self.path)?;
        self.entries = kept;
        self.live_bytes = self.entries.values().map(|e| u64::from(e.stored_size)).sum();
        self.file_len = bytes_after;
        self.dead_bytes = 0;
        let generation = self.generation.fetch_add(1, Ordering::Release) + 1;
        {
            let mut stats = self.stats();
            stats.vacuums += 1;
            stats.dead_bytes = 0;
        }
        tracing::debug!(
            path = %self.path.display(),
            kept = count,
            before = bytes_before,
            after = bytes_after,
            generation,
            "vfs: container compacted"
        );
        Ok(VacuumOutcome {
            entries_kept: count as u32,
            bytes_before,
            bytes_after,
            generation,
        })
    }
}

/// The writer thread's loop.
fn run(mut state: WriterState, rx: Receiver<WriterCommand>, budget: Arc<ByteBudget>) {
    let mut batch = Vec::new();
    loop {
        let command = if batch.is_empty() {
            match rx.recv() {
                Ok(command) => command,
                Err(_) => break,
            }
        } else {
            match rx.recv_timeout(BATCH_WAIT) {
                Ok(command) => command,
                Err(RecvTimeoutError::Timeout) => {
                    state.error = state.commit(&mut batch).err().map(|e| e.to_string());
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        };
        match command {
            WriterCommand::Write(write) => {
                budget.release(write.payload.len() as u64);
                batch.push(write);
                if batch.len() >= BATCH_ENTRIES {
                    state.error = state.commit(&mut batch).err().map(|e| e.to_string());
                }
            }
            WriterCommand::Flush(ack) => {
                let committed = state.commit(&mut batch);
                let result = match (committed, state.error.take()) {
                    (Err(e), _) => Err(e),
                    (Ok(()), Some(error)) => Err(VfsError::Io(std::io::Error::other(error))),
                    (Ok(()), None) => Ok(()),
                };
                let _ = ack.send(result);
            }
            WriterCommand::Vacuum(ack) => {
                let result = state.commit(&mut batch).and_then(|()| state.vacuum(None));
                let _ = ack.send(result);
            }
            WriterCommand::Prune(keep, ack) => {
                let result = state.commit(&mut batch).and_then(|()| state.vacuum(Some(&keep)));
                let _ = ack.send(result);
            }
            WriterCommand::Shutdown(ack) => {
                let result = state.commit(&mut batch);
                let _ = ack.send(result);
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pak_format::{Integrity, decode_entry, entry_map, open_toc};

    fn temp_pak(name: &str) -> PathBuf {
        let mut dir = std::env::temp_dir();
        dir.push(format!("vodka-vfs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("cache.pak")
    }

    fn write_entry(writer: &VfsWriter, key: u64, meta: [u64; 2], payload: &[u8]) {
        writer
            .write(PakWrite {
                key,
                meta,
                kind: crate::pak_format::KIND_SHADER,
                payload: payload.to_vec(),
            })
            .unwrap();
    }

    /// Reads the container from disk and returns its entries with decoded payloads.
    fn contents(path: &Path) -> (PakFooter, BTreeMap<u64, (PakEntry, Vec<u8>)>) {
        let data = std::fs::read(path).unwrap();
        let (footer, entries) = open_toc(&data).unwrap();
        let map = entry_map(&entries);
        let mut out = BTreeMap::new();
        for (key, entry) in map {
            let stored = crate::pak_format::entry_payload(&data, &entry).unwrap();
            let mut payload = Vec::new();
            decode_entry(&entry, stored, &mut payload).unwrap();
            if let Integrity::Checked(crc) = entry.integrity() {
                assert_eq!(crc, payload_crc32(&payload), "CRC of key {key}");
            }
            out.insert(key, (entry, payload));
        }
        (footer, out)
    }

    #[test]
    fn entries_round_trip_through_the_pak() {
        let path = temp_pak("round-trip");
        let writer = VfsWriter::open(&path).unwrap();
        write_entry(&writer, 1, [10, 20], b"one");
        write_entry(&writer, 2, [30, 40], &b"two".repeat(1000));
        writer.flush().unwrap();
        let (footer, entries) = contents(&path);
        assert_eq!(footer.entry_count, 2);
        assert_eq!(entries[&1].1, b"one");
        assert_eq!(entries[&2].1, b"two".repeat(1000));
        assert_eq!(entries[&2].0.meta0, 30);
        assert_eq!(entries[&2].0.meta1, 40);
        writer.shutdown().unwrap();
    }

    #[test]
    fn one_writer_per_pak() {
        let path = temp_pak("one-writer");
        let first = VfsWriter::open(&path).unwrap();
        match VfsWriter::open(&path) {
            Err(VfsError::Busy { .. }) => {}
            other => panic!("expected Busy, got {other:?}"),
        }
        drop(first);
        // The lock is released with the writer.
        let again = VfsWriter::open(&path).unwrap();
        again.shutdown().unwrap();
    }

    #[test]
    fn a_key_written_twice_in_one_batch_keeps_the_last_payload() {
        let path = temp_pak("dedup");
        let writer = VfsWriter::open(&path).unwrap();
        write_entry(&writer, 7, [1, 2], b"first");
        write_entry(&writer, 7, [3, 4], b"second");
        writer.flush().unwrap();
        let (_, entries) = contents(&path);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[&7].1, b"second");
        assert_eq!(writer.stats().coalesced_writes, 1);
        writer.shutdown().unwrap();
    }

    #[test]
    fn a_reopened_pak_keeps_its_entries_and_accepts_new_ones() {
        let path = temp_pak("reopen");
        let writer = VfsWriter::open(&path).unwrap();
        write_entry(&writer, 1, [0, 0], b"kept");
        writer.shutdown().unwrap();

        let writer = VfsWriter::open(&path).unwrap();
        write_entry(&writer, 2, [0, 0], b"new");
        writer.flush().unwrap();
        let (footer, entries) = contents(&path);
        assert_eq!(footer.entry_count, 2);
        assert_eq!(entries[&1].1, b"kept");
        assert_eq!(entries[&2].1, b"new");
        writer.shutdown().unwrap();
    }

    #[test]
    fn vacuum_keeps_live_entries_and_shrinks_the_file() {
        let path = temp_pak("vacuum");
        // Incompressible payloads: the stored sizes stay close to the raw
        // ones, so the dead space is predictable and stays below the
        // automatic vacuum's quarter.
        let noise = |seed: u64| {
            let mut x = seed | 1;
            (0..1024)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    x as u8
                })
                .collect::<Vec<u8>>()
        };
        let writer = VfsWriter::open(&path).unwrap();
        for key in 0..8u64 {
            write_entry(&writer, key, [key, 0], &noise(key));
        }
        writer.flush().unwrap();
        // Overwrite two of them: their old payloads become dead space.
        for key in 0..2u64 {
            write_entry(&writer, key, [key, 1], &noise(key));
        }
        let outcome = writer.vacuum().unwrap();
        assert_eq!(outcome.entries_kept, 8);
        assert!(
            outcome.bytes_after < outcome.bytes_before,
            "vacuum must shrink: before {}, after {}",
            outcome.bytes_before,
            outcome.bytes_after
        );
        let (_, entries) = contents(&path);
        assert_eq!(entries.len(), 8);
        assert_eq!(entries[&0].0.meta1, 1, "the newest record survived");
        assert_eq!(entries[&0].1, noise(0));
        assert!(writer.generation() >= outcome.generation);
        writer.shutdown().unwrap();
    }

    #[test]
    fn prune_keeps_only_the_given_keys() {
        let path = temp_pak("prune");
        let writer = VfsWriter::open(&path).unwrap();
        for key in 0..10u64 {
            write_entry(&writer, key, [0, 0], b"payload");
        }
        writer.flush().unwrap();
        let keep: BTreeSet<u64> = [1, 3, 9].into_iter().collect();
        let outcome = writer.prune(keep).unwrap();
        assert_eq!(outcome.entries_kept, 3);
        let (_, entries) = contents(&path);
        assert_eq!(entries.keys().copied().collect::<Vec<_>>(), vec![1, 3, 9]);
        writer.shutdown().unwrap();
    }

    #[test]
    fn shutdown_flushes_the_last_batch() {
        let path = temp_pak("shutdown");
        let writer = VfsWriter::open(&path).unwrap();
        write_entry(&writer, 5, [0, 0], b"last");
        writer.shutdown().unwrap();
        let (_, entries) = contents(&path);
        assert_eq!(entries[&5].1, b"last");
    }

    #[test]
    fn a_torn_tail_is_recovered_on_reopen() {
        let path = temp_pak("torn");
        let writer = VfsWriter::open(&path).unwrap();
        write_entry(&writer, 1, [0, 0], b"good");
        writer.shutdown().unwrap();
        // A crash mid-append leaves bytes after the intact footer.
        let mut data = std::fs::read(&path).unwrap();
        data.extend_from_slice(&[0xa5; 100]);
        std::fs::write(&path, &data).unwrap();
        let writer = VfsWriter::open(&path).unwrap();
        // The old entry is still indexed and the file is usable.
        write_entry(&writer, 2, [0, 0], b"after");
        writer.flush().unwrap();
        let (footer, entries) = contents(&path);
        assert_eq!(footer.entry_count, 2);
        assert_eq!(entries[&1].1, b"good");
        assert_eq!(entries[&2].1, b"after");
        writer.shutdown().unwrap();
    }

    #[test]
    fn incompressible_payloads_are_stored_uncompressed() {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let noise: Vec<u8> = (0..4096)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect();
        let (stored, compression) = compress_payload(&noise);
        assert_eq!(compression, COMPRESSION_NONE);
        assert_eq!(stored, noise);
        // LZ4 is the primary codec.
        let (stored, compression) = compress_payload(&vec![0u8; 4096]);
        assert_eq!(compression, COMPRESSION_LZ4);
        assert!(stored.len() < 4096);
    }
}
