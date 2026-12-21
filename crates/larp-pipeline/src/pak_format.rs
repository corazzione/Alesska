//! On-disk layout of the VODKAPAK containers.
//!
//! A container is append-only during normal operation:
//!
//! ```text
//! [ file header ][ entry data ][ padding ][ entry data ][ ... ][ table of contents ][ footer ]
//! ```
//!
//! The file starts with a 16-byte header ([`HEADER_SIZE`]) holding the magic,
//! the layout version and a reserved word. Every entry payload starts at a
//! 64-byte aligned offset ([`DATA_ALIGN`]). The table of contents (TOC) is a
//! run of fixed 48-byte [`PakEntry`] records and the [`PakFooter`] at the end
//! of the file describes where it is, how many records it holds and how many
//! bytes are dead space.
//!
//! Every integer is serialized little-endian with explicit
//! `to_le_bytes`/`from_le_bytes`: mapped or positionally read bytes are never
//! transmuted into records, so an unaligned or short read cannot become
//! undefined behavior.
//!
//! ## Integrity
//!
//! Each entry carries the CRC32 (IEEE, the polynomial zlib uses) of its
//! *uncompressed* payload. One 32-bit field therefore protects the stored
//! bytes, the TOC record that points at them and the decompressor's output at
//! once. A version-1 entry written before the checksum existed has the flag
//! clear and is served unchecked; a flag byte that is neither 0 nor 1 makes
//! the entry [`Integrity::Corrupt`], never a silent legacy entry.
//!
//! The footer carries a checksum of its own fields (the first 40 bytes,
//! [`PakFooter::computed_checksum`]) so a torn append is recognized and the
//! previous intact footer can be recovered by [`find_latest_footer`].
//!
//! ## Deviations from the original design notes, and why
//!
//! - **Footer checksum**: the notes sketched XXH3. This workspace has no
//!   XXH3 dependency, and adding external crates needs approval, so the
//!   checksum is the first 8 bytes of a BLAKE3 hash of the footer fields
//!   (`blake3` is already used by this crate). It is an integrity check, not
//!   a cryptographic authentication of the file.
//! - **Compression**: the notes sketched LZ4. It is now the preferred method
//!   ([`COMPRESSION_LZ4`], `lz4_flex`), with zlib ([`COMPRESSION_ZLIB`])
//!   tried after it and kept readable for entries of earlier builds, and
//!   [`COMPRESSION_NONE`] when neither shrinks the payload.

use std::collections::HashMap;

/// Magic of the file header and of the footer: `VODKAPAK`.
pub const PAK_MAGIC: [u8; 8] = *b"VODKAPAK";

/// Version of the layout this build writes and reads.
pub const PAK_VERSION: u32 = 1;

/// Bytes at the start of the file: magic, version, reserved.
pub const HEADER_SIZE: usize = 16;

/// Size of one [`PakEntry`] on disk.
pub const ENTRY_SIZE: usize = 48;

/// Size of the [`PakFooter`] on disk.
pub const FOOTER_SIZE: usize = 48;

/// Alignment of every entry payload.
pub const DATA_ALIGN: u64 = 64;

/// Entry payload stored as-is.
pub const COMPRESSION_NONE: u8 = 0;

/// Entry payload stored as a zlib stream (`zlib-rs`).
pub const COMPRESSION_ZLIB: u8 = 1;

/// Entry payload stored as an LZ4 block (`lz4_flex`).
pub const COMPRESSION_LZ4: u8 = 2;

/// Entry holding a translated shader.
pub const KIND_SHADER: u8 = 0;

/// Entry holding a compiled pipeline blob.
pub const KIND_PIPELINE: u8 = 1;

/// Entry of a store that names no kind of its own.
pub const KIND_OTHER: u8 = 2;

// Compatibility contracts with the footer search and older readers: a field
// change must be a deliberate format version, never a silent resize.
const _: () = assert!(HEADER_SIZE == 16);
const _: () = assert!(ENTRY_SIZE == 48);
const _: () = assert!(FOOTER_SIZE == 48);

/// Errors of the VODKAPAK layout.
#[derive(Debug)]
pub enum PakError {
    /// Not enough bytes for a record.
    TooShort {
        what: &'static str,
        need: usize,
        have: usize,
    },
    /// The header or footer magic does not match.
    BadMagic,
    /// A version from another build.
    UnsupportedVersion(u32),
    /// The footer's own checksum does not match its fields.
    FooterChecksum { stored: u64, computed: u64 },
    /// The TOC or a payload lies outside the file.
    IndexOutOfBounds {
        offset: u64,
        size: u64,
        file_len: u64,
    },
    /// The TOC is shorter than its footer says.
    TocTruncated {
        entry_count: u32,
        need: usize,
        have: usize,
    },
    /// The header's magic is right but its version is not.
    HeaderVersion(u32),
    /// An I/O error.
    Io(std::io::Error),
}

impl std::fmt::Display for PakError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PakError::TooShort { what, need, have } => {
                write!(f, "not enough bytes for {what}: need {need}, have {have}")
            }
            PakError::BadMagic => write!(f, "not a VODKAPAK container (bad magic)"),
            PakError::UnsupportedVersion(v) => {
                write!(f, "unsupported pak version {v} (this build reads {PAK_VERSION})")
            }
            PakError::HeaderVersion(v) => {
                write!(f, "unsupported header version {v} (this build reads {PAK_VERSION})")
            }
            PakError::FooterChecksum { stored, computed } => write!(
                f,
                "footer checksum mismatch: stored {stored:#018x}, computed {computed:#018x}"
            ),
            PakError::IndexOutOfBounds {
                offset,
                size,
                file_len,
            } => write!(
                f,
                "pak index out of bounds: offset {offset}, size {size}, file length {file_len}"
            ),
            PakError::TocTruncated {
                entry_count,
                need,
                have,
            } => write!(
                f,
                "toc truncated: {entry_count} entries need {need} bytes, have {have}"
            ),
            PakError::Io(e) => write!(f, "io error: {e}"),
        }
    }
}

impl std::error::Error for PakError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            PakError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<std::io::Error> for PakError {
    fn from(e: std::io::Error) -> Self {
        PakError::Io(e)
    }
}

/// The 16 bytes every VODKAPAK file starts with.
pub fn header_bytes() -> [u8; HEADER_SIZE] {
    let mut out = [0u8; HEADER_SIZE];
    out[..8].copy_from_slice(&PAK_MAGIC);
    out[8..12].copy_from_slice(&PAK_VERSION.to_le_bytes());
    // out[12..16] is reserved and stays zero.
    out
}

/// Checks a file header.
pub fn validate_header(bytes: &[u8]) -> Result<(), PakError> {
    if bytes.len() < HEADER_SIZE {
        return Err(PakError::TooShort {
            what: "pak header",
            need: HEADER_SIZE,
            have: bytes.len(),
        });
    }
    if bytes[..8] != PAK_MAGIC {
        return Err(PakError::BadMagic);
    }
    let version = u32::from_le_bytes(bytes[8..12].try_into().expect("four bytes"));
    if version != PAK_VERSION {
        return Err(PakError::HeaderVersion(version));
    }
    Ok(())
}

/// Trailer of a VODKAPAK file, at the very end of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PakFooter {
    /// [`PAK_MAGIC`].
    pub magic: [u8; 8],
    /// Layout version: [`PAK_VERSION`].
    pub version: u32,
    /// Number of [`PakEntry`] records in the TOC.
    pub entry_count: u32,
    /// File offset of the TOC.
    pub index_offset: u64,
    /// Size of the TOC in bytes (`entry_count * ENTRY_SIZE`).
    pub index_size: u64,
    /// Bytes of the file no live entry refers to (the auto-vacuum trigger).
    pub dead_bytes: u64,
    /// [`Self::computed_checksum`] at the time the footer was written.
    pub footer_checksum: u64,
}

impl PakFooter {
    /// A footer for `entry_count` entries at `index_offset`, checksummed.
    pub fn new(entry_count: u32, index_offset: u64, index_size: u64, dead_bytes: u64) -> Self {
        let mut footer = PakFooter {
            magic: PAK_MAGIC,
            version: PAK_VERSION,
            entry_count,
            index_offset,
            index_size,
            dead_bytes,
            footer_checksum: 0,
        };
        footer.footer_checksum = footer.computed_checksum();
        footer
    }

    /// The checksum of every field but `footer_checksum`, in layout order.
    pub fn computed_checksum(&self) -> u64 {
        let mut buf = [0u8; FOOTER_SIZE - 8];
        buf[0..8].copy_from_slice(&self.magic);
        buf[8..12].copy_from_slice(&self.version.to_le_bytes());
        buf[12..16].copy_from_slice(&self.entry_count.to_le_bytes());
        buf[16..24].copy_from_slice(&self.index_offset.to_le_bytes());
        buf[24..32].copy_from_slice(&self.index_size.to_le_bytes());
        buf[32..40].copy_from_slice(&self.dead_bytes.to_le_bytes());
        let digest = blake3::hash(&buf);
        u64::from_le_bytes(digest.as_bytes()[..8].try_into().expect("eight bytes"))
    }

    /// Checks magic, version and checksum.
    pub fn validate(&self) -> Result<(), PakError> {
        if self.magic != PAK_MAGIC {
            return Err(PakError::BadMagic);
        }
        if self.version != PAK_VERSION {
            return Err(PakError::UnsupportedVersion(self.version));
        }
        let computed = self.computed_checksum();
        if computed != self.footer_checksum {
            return Err(PakError::FooterChecksum {
                stored: self.footer_checksum,
                computed,
            });
        }
        Ok(())
    }

    /// Checks that the TOC lies inside a file of `file_len` bytes.
    pub fn validate_index(&self, file_len: u64) -> Result<(), PakError> {
        let end = self.index_offset.checked_add(self.index_size).ok_or(
            PakError::IndexOutOfBounds {
                offset: self.index_offset,
                size: self.index_size,
                file_len,
            },
        )?;
        if end > file_len {
            return Err(PakError::IndexOutOfBounds {
                offset: self.index_offset,
                size: self.index_size,
                file_len,
            });
        }
        Ok(())
    }

    /// The footer as bytes, ready to append.
    pub fn to_bytes(&self) -> [u8; FOOTER_SIZE] {
        let mut out = [0u8; FOOTER_SIZE];
        out[0..8].copy_from_slice(&self.magic);
        out[8..12].copy_from_slice(&self.version.to_le_bytes());
        out[12..16].copy_from_slice(&self.entry_count.to_le_bytes());
        out[16..24].copy_from_slice(&self.index_offset.to_le_bytes());
        out[24..32].copy_from_slice(&self.index_size.to_le_bytes());
        out[32..40].copy_from_slice(&self.dead_bytes.to_le_bytes());
        out[40..48].copy_from_slice(&self.footer_checksum.to_le_bytes());
        out
    }

    /// Reads a footer from `bytes` (may be unaligned).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PakError> {
        if bytes.len() < FOOTER_SIZE {
            return Err(PakError::TooShort {
                what: "pak footer",
                need: FOOTER_SIZE,
                have: bytes.len(),
            });
        }
        let word = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"));
        let long = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
        Ok(PakFooter {
            magic: bytes[0..8].try_into().expect("eight bytes"),
            version: long(8),
            entry_count: long(12),
            index_offset: word(16),
            index_size: word(24),
            dead_bytes: word(32),
            footer_checksum: word(40),
        })
    }

    /// Whether `dead_bytes` is more than a quarter of a file of `file_len`.
    pub fn vacuum_needed(&self, file_len: u64) -> bool {
        self.dead_bytes > file_len / 4
    }
}

/// One file in the container's table of contents.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PakEntry {
    /// Content key of the entry.
    pub key: u64,
    /// First opaque metadata word (a shader's feature mask, a blob identity's
    /// head, ...). Callers validate it on read.
    pub meta0: u64,
    /// Second opaque metadata word (a compiler stamp, a blob identity's tail).
    pub meta1: u64,
    /// 64-byte aligned offset of the payload.
    pub data_offset: u64,
    /// Bytes stored at `data_offset`.
    pub stored_size: u32,
    /// Bytes after decompression.
    pub raw_size: u32,
    /// [`COMPRESSION_NONE`], [`COMPRESSION_ZLIB`] or [`COMPRESSION_LZ4`].
    pub compression: u8,
    /// What the entry holds ([`KIND_SHADER`], [`KIND_PIPELINE`], ...).
    pub kind: u8,
    /// CRC32 of the uncompressed payload (valid when `flags & 1 != 0`).
    pub crc32: u32,
    /// Integrity flags: bit 0 = the CRC is present.
    pub flags: u8,
    /// Reserved, must be zero.
    pub reserved: u8,
}

/// What the integrity slot of an entry says about its payload.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integrity {
    /// Written before the checksum: no CRC, served unchecked.
    Legacy,
    /// The CRC32 of the uncompressed payload, verified after decompression.
    Checked(u32),
    /// Neither legacy nor protected: a flag byte is damaged, so the entry
    /// must not be served at all.
    Corrupt,
}

/// CRC32 (IEEE, as zlib uses) of `bytes`.
pub fn payload_crc32(bytes: &[u8]) -> u32 {
    zlib_rs::crc32::crc32(0, bytes)
}

impl PakEntry {
    /// The entry as bytes.
    pub fn to_bytes(&self) -> [u8; ENTRY_SIZE] {
        let mut out = [0u8; ENTRY_SIZE];
        out[0..8].copy_from_slice(&self.key.to_le_bytes());
        out[8..16].copy_from_slice(&self.meta0.to_le_bytes());
        out[16..24].copy_from_slice(&self.meta1.to_le_bytes());
        out[24..32].copy_from_slice(&self.data_offset.to_le_bytes());
        out[32..36].copy_from_slice(&self.stored_size.to_le_bytes());
        out[36..40].copy_from_slice(&self.raw_size.to_le_bytes());
        out[40] = self.compression;
        out[41] = self.kind;
        out[42..46].copy_from_slice(&self.crc32.to_le_bytes());
        out[46] = self.flags;
        out[47] = self.reserved;
        out
    }

    /// Reads an entry from `bytes` (may be unaligned).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PakError> {
        if bytes.len() < ENTRY_SIZE {
            return Err(PakError::TooShort {
                what: "pak entry",
                need: ENTRY_SIZE,
                have: bytes.len(),
            });
        }
        let word = |at: usize| u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"));
        let long = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
        Ok(PakEntry {
            key: word(0),
            meta0: word(8),
            meta1: word(16),
            data_offset: word(24),
            stored_size: long(32),
            raw_size: long(36),
            compression: bytes[40],
            kind: bytes[41],
            crc32: long(42),
            flags: bytes[46],
            reserved: bytes[47],
        })
    }

    /// Range of the stored payload in the file, or `None` when the record's
    /// offset and size overflow a `u64` (a corrupt record).
    pub fn data_range(&self) -> Option<std::ops::Range<u64>> {
        let end = self.data_offset.checked_add(u64::from(self.stored_size))?;
        Some(self.data_offset..end)
    }

    /// Checks that the payload lies inside a file of `file_len` bytes.
    pub fn validate_data(&self, file_len: u64) -> Result<(), PakError> {
        match self.data_range() {
            Some(range) if range.end <= file_len => Ok(()),
            _ => Err(PakError::IndexOutOfBounds {
                offset: self.data_offset,
                size: u64::from(self.stored_size),
                file_len,
            }),
        }
    }

    /// The integrity state of this entry.
    ///
    /// `flags == 0` is a legacy entry, served unchecked. `flags == 1` carries
    /// a CRC. Anything else is a damaged record and must not be served: a
    /// flipped flag byte never silently downgrades a protected entry.
    pub fn integrity(&self) -> Integrity {
        match (self.flags, self.reserved) {
            (0, 0) => Integrity::Legacy,
            (1, 0) => Integrity::Checked(self.crc32),
            _ => Integrity::Corrupt,
        }
    }

    /// Stores the CRC32 of the uncompressed payload (sets the flag).
    pub fn set_crc32(&mut self, crc: u32) {
        self.crc32 = crc;
        self.flags = 1;
        self.reserved = 0;
    }
}

/// Rounds `value` up to the next multiple of [`DATA_ALIGN`].
pub const fn align_up_64(value: u64) -> u64 {
    value.next_multiple_of(DATA_ALIGN)
}

/// Serializes a TOC: the entries concatenated in file order.
pub fn serialize_toc(entries: &[PakEntry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(entries.len() * ENTRY_SIZE);
    for entry in entries {
        out.extend_from_slice(&entry.to_bytes());
    }
    out
}

/// Parses `entry_count` entries from a TOC of `bytes`.
pub fn parse_toc(bytes: &[u8], entry_count: u32) -> Result<Vec<PakEntry>, PakError> {
    let need = entry_count as usize * ENTRY_SIZE;
    if bytes.len() < need {
        return Err(PakError::TocTruncated {
            entry_count,
            need,
            have: bytes.len(),
        });
    }
    let mut entries = Vec::with_capacity(entry_count as usize);
    for chunk in bytes[..need].chunks_exact(ENTRY_SIZE) {
        entries.push(PakEntry::from_bytes(chunk)?);
    }
    Ok(entries)
}

/// Finds the newest valid footer in `data`.
///
/// The normal case is the footer at the end. After a crash mid-append the
/// last footer may be torn: the scan walks backwards looking for an earlier
/// intact footer whose checksum and index still validate against the file
/// length. Callers bound the window they pass (the reader reads only a tail
/// window, [`super::vfs::FOOTER_SCAN_WINDOW`]), so recovery is bounded.
pub fn find_latest_footer(data: &[u8]) -> Option<(usize, PakFooter)> {
    find_latest_footer_in(data, data.len() as u64)
}

/// [`find_latest_footer`] over a window of a file of `file_len` bytes.
///
/// `data` is the whole file in the common case, or its trailing window: the
/// footer's index is validated against the real `file_len`, and the returned
/// position is relative to `data`. A footer that starts before the window is
/// not recovered (the scan is bounded on purpose).
pub fn find_latest_footer_in(data: &[u8], file_len: u64) -> Option<(usize, PakFooter)> {
    if data.len() < FOOTER_SIZE {
        return None;
    }
    let last = data.len() - FOOTER_SIZE;
    if let Some(footer) = valid_footer(&data[last..], file_len) {
        return Some((last, footer));
    }
    for pos in (0..last).rev() {
        if data[pos..pos + 8] != PAK_MAGIC {
            continue;
        }
        if let Some(footer) = valid_footer(&data[pos..], file_len) {
            return Some((pos, footer));
        }
    }
    None
}

fn valid_footer(bytes: &[u8], file_len: u64) -> Option<PakFooter> {
    let footer = PakFooter::from_bytes(bytes).ok()?;
    footer.validate().ok()?;
    footer.validate_index(file_len).ok()?;
    Some(footer)
}

/// Reads the header, newest footer and table of contents from a whole image.
pub fn open_toc(data: &[u8]) -> Result<(PakFooter, Vec<PakEntry>), PakError> {
    validate_header(data)?;
    let file_len = data.len() as u64;
    let Some((_, footer)) = find_latest_footer(data) else {
        return Err(if data.len() < FOOTER_SIZE {
            PakError::TooShort {
                what: "pak footer",
                need: FOOTER_SIZE,
                have: data.len(),
            }
        } else {
            PakError::BadMagic
        });
    };
    footer.validate()?;
    footer.validate_index(file_len)?;
    let start = footer.index_offset as usize;
    let end = start
        .checked_add(footer.index_size as usize)
        .ok_or(PakError::IndexOutOfBounds {
            offset: footer.index_offset,
            size: footer.index_size,
            file_len,
        })?;
    let toc = data.get(start..end).ok_or(PakError::IndexOutOfBounds {
        offset: footer.index_offset,
        size: footer.index_size,
        file_len,
    })?;
    let entries = parse_toc(toc, footer.entry_count)?;
    Ok((footer, entries))
}

/// Indexes entries by content key. Later records win over earlier ones.
pub fn entry_map(entries: &[PakEntry]) -> HashMap<u64, PakEntry> {
    let mut map = HashMap::with_capacity(entries.len());
    for entry in entries {
        map.insert(entry.key, *entry);
    }
    map
}

/// Borrows the payload of `entry` out of the image, without copying.
pub fn entry_payload<'a>(data: &'a [u8], entry: &PakEntry) -> Result<&'a [u8], PakError> {
    let file_len = data.len() as u64;
    entry.validate_data(file_len)?;
    let range = entry.data_range().expect("validate_data accepted it");
    let start = range.start as usize;
    let end = range.end as usize;
    data.get(start..end).ok_or(PakError::IndexOutOfBounds {
        offset: entry.data_offset,
        size: u64::from(entry.stored_size),
        file_len,
    })
}

/// Checks that every entry's payload lies inside a file of `file_len` bytes.
pub fn validate_entries(entries: &[PakEntry], file_len: u64) -> Result<(), PakError> {
    entries.iter().try_for_each(|entry| entry.validate_data(file_len))
}

/// Decompresses a stored payload into `out` (cleared first).
///
/// For [`COMPRESSION_NONE`] the stored bytes are the payload. For
/// [`COMPRESSION_ZLIB`] and [`COMPRESSION_LZ4`] the declared
/// [`PakEntry::raw_size`] bounds the output buffer before the decompressor
/// runs: the stored stream is unverified input and must never drive an
/// unbounded allocation.
pub fn decode_entry(entry: &PakEntry, stored: &[u8], out: &mut Vec<u8>) -> Result<(), String> {
    out.clear();
    match entry.compression {
        COMPRESSION_NONE => {
            if stored.len() != entry.raw_size as usize {
                return Err(format!(
                    "stored size {} disagrees with the entry's {}",
                    stored.len(),
                    entry.raw_size
                ));
            }
            out.extend_from_slice(stored);
        }
        COMPRESSION_LZ4 => {
            out.resize(entry.raw_size as usize, 0);
            match lz4_flex::block::decompress_into(stored, out) {
                Ok(written) if written == entry.raw_size as usize => {}
                Ok(written) => {
                    out.clear();
                    return Err(format!(
                        "LZ4 block wrote {written} bytes, the entry declares {}",
                        entry.raw_size
                    ));
                }
                Err(e) => {
                    out.clear();
                    return Err(format!("LZ4 block rejected: {e}"));
                }
            }
        }
        COMPRESSION_ZLIB => {
            out.resize(entry.raw_size as usize, 0);
            let config = zlib_rs::InflateConfig::default();
            let (written, code) = zlib_rs::decompress_slice(out, stored, config);
            if !matches!(
                code,
                zlib_rs::ReturnCode::Ok | zlib_rs::ReturnCode::StreamEnd
            ) {
                out.clear();
                return Err(format!("zlib stream rejected: {code:?}"));
            }
            let written = written.len();
            if written != entry.raw_size as usize {
                out.clear();
                return Err(format!(
                    "zlib stream wrote {written} bytes, the entry declares {}",
                    entry.raw_size
                ));
            }
        }
        other => return Err(format!("unknown compression {other}")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a valid image (header, aligned payloads, TOC, footer).
    fn build_pak(payloads: &[&[u8]]) -> (Vec<u8>, Vec<PakEntry>) {
        let mut data = header_bytes().to_vec();
        let mut entries = Vec::new();
        for (i, payload) in payloads.iter().enumerate() {
            let offset = align_up_64(data.len() as u64);
            data.resize(offset as usize, 0);
            data.extend_from_slice(payload);
            entries.push(PakEntry {
                key: i as u64,
                data_offset: offset,
                stored_size: payload.len() as u32,
                raw_size: payload.len() as u32,
                ..PakEntry::default()
            });
        }
        let index_offset = data.len() as u64;
        let toc = serialize_toc(&entries);
        data.extend_from_slice(&toc);
        let footer = PakFooter::new(entries.len() as u32, index_offset, toc.len() as u64, 0);
        data.extend_from_slice(&footer.to_bytes());
        (data, entries)
    }

    #[test]
    fn header_round_trips_and_rejects_other_versions() {
        let header = header_bytes();
        validate_header(&header).unwrap();
        assert_eq!(&header[..8], b"VODKAPAK");

        let mut future = header;
        future[8..12].copy_from_slice(&(PAK_VERSION + 1).to_le_bytes());
        assert!(matches!(
            validate_header(&future),
            Err(PakError::HeaderVersion(v)) if v == PAK_VERSION + 1
        ));

        let mut bad = header;
        bad[0] = 0;
        assert!(matches!(validate_header(&bad), Err(PakError::BadMagic)));
        assert!(matches!(
            validate_header(&header[..8]),
            Err(PakError::TooShort { .. })
        ));
    }

    #[test]
    fn footer_round_trips_and_validates() {
        let footer = PakFooter::new(3, 0, 3 * ENTRY_SIZE as u64, 0);
        let bytes = footer.to_bytes();
        let read = PakFooter::from_bytes(&bytes).unwrap();
        assert_eq!(footer, read);
        read.validate().unwrap();

        let mut data = header_bytes().to_vec();
        data.extend_from_slice(&vec![0u8; 3 * ENTRY_SIZE]);
        data.extend_from_slice(&bytes);
        let (pos, found) = find_latest_footer(&data).unwrap();
        assert_eq!(pos, HEADER_SIZE + 3 * ENTRY_SIZE);
        assert_eq!(found, footer);
    }

    #[test]
    fn a_corrupt_footer_does_not_validate() {
        let footer = PakFooter::new(1, 0, ENTRY_SIZE as u64, 0);
        let mut bytes = footer.to_bytes();
        bytes[20] ^= 0xff;
        let read = PakFooter::from_bytes(&bytes).unwrap();
        assert!(read.validate().is_err());
    }

    #[test]
    fn entries_round_trip_and_bounds_are_checked() {
        let entry = PakEntry {
            key: 7,
            meta0: 9,
            meta1: 0b101,
            data_offset: 64,
            stored_size: 12,
            raw_size: 40,
            compression: COMPRESSION_ZLIB,
            kind: KIND_SHADER,
            ..PakEntry::default()
        };
        assert_eq!(PakEntry::from_bytes(&entry.to_bytes()).unwrap(), entry);
        assert_eq!(entry.data_range(), Some(64..76));
        entry.validate_data(76).unwrap();
        assert!(entry.validate_data(75).is_err());

        let overflowing = PakEntry {
            data_offset: u64::MAX - 4,
            stored_size: u32::MAX,
            ..PakEntry::default()
        };
        assert_eq!(overflowing.data_range(), None);
        assert!(overflowing.validate_data(u64::MAX).is_err());
    }

    #[test]
    fn crc32_matches_the_known_vector() {
        // The standard CRC-32 check value: "123456789" -> 0xCBF43926.
        assert_eq!(payload_crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(payload_crc32(b""), 0);
    }

    #[test]
    fn integrity_states_round_trip_and_damaged_flags_are_corrupt() {
        let legacy = PakEntry::default();
        assert_eq!(legacy.integrity(), Integrity::Legacy);

        let mut entry = PakEntry {
            key: 3,
            stored_size: 5,
            ..PakEntry::default()
        };
        entry.set_crc32(0xDEAD_BEEF);
        assert_eq!(entry.integrity(), Integrity::Checked(0xDEAD_BEEF));
        let read = PakEntry::from_bytes(&entry.to_bytes()).unwrap();
        assert_eq!(read, entry);
        assert_eq!(read.integrity(), Integrity::Checked(0xDEAD_BEEF));

        let mut stale = entry;
        stale.flags = 0;
        assert_eq!(stale.integrity(), Integrity::Legacy);

        let mut unknown_flag = entry;
        unknown_flag.flags = 2;
        assert_eq!(unknown_flag.integrity(), Integrity::Corrupt);
        let mut reserved = entry;
        reserved.reserved = 1;
        assert_eq!(reserved.integrity(), Integrity::Corrupt);
    }

    #[test]
    fn zlib_entries_decode_and_a_lying_stream_is_rejected() {
        let raw = b"the quick brown fox jumps over the lazy dog".repeat(8);
        let bound = zlib_rs::compress_bound(raw.len());
        let mut compressed = vec![0u8; bound];
        let config = zlib_rs::DeflateConfig::default();
        let (written, code) = zlib_rs::compress_slice(&mut compressed, &raw, config);
        assert!(matches!(
            code,
            zlib_rs::ReturnCode::Ok | zlib_rs::ReturnCode::StreamEnd
        ));
        let stored = written.to_vec();

        let entry = PakEntry {
            stored_size: stored.len() as u32,
            raw_size: raw.len() as u32,
            compression: COMPRESSION_ZLIB,
            ..PakEntry::default()
        };
        let mut out = Vec::new();
        decode_entry(&entry, &stored, &mut out).unwrap();
        assert_eq!(out, raw);

        // A stream that expands to more than the record declares is refused.
        let lying = PakEntry {
            raw_size: 4,
            ..entry
        };
        assert!(decode_entry(&lying, &stored, &mut out).is_err());
        assert!(out.is_empty());

        // Malformed bytes are refused too.
        assert!(decode_entry(&entry, b"not a zlib stream", &mut out).is_err());
    }

    #[test]
    fn lz4_entries_decode_and_a_truncated_block_is_rejected() {
        let raw = b"the quick brown fox jumps over the lazy dog".repeat(8);
        let mut stored = vec![0u8; lz4_flex::block::get_maximum_output_size(raw.len())];
        let written = lz4_flex::block::compress_into(&raw, &mut stored).unwrap();
        stored.truncate(written);
        let entry = PakEntry {
            stored_size: stored.len() as u32,
            raw_size: raw.len() as u32,
            compression: COMPRESSION_LZ4,
            ..PakEntry::default()
        };
        let mut out = Vec::new();
        decode_entry(&entry, &stored, &mut out).unwrap();
        assert_eq!(out, raw);

        // A size the block does not fill is refused.
        let lying = PakEntry {
            raw_size: raw.len() as u32 + 1,
            ..entry
        };
        assert!(decode_entry(&lying, &stored, &mut out).is_err());
        assert!(out.is_empty());

        // Malformed bytes are refused too.
        stored.truncate(stored.len() / 2);
        assert!(decode_entry(&entry, &stored, &mut out).is_err());
        assert!(out.is_empty());
    }

    #[test]
    fn toc_round_trips() {
        let entries: Vec<_> = (0..4)
            .map(|i| PakEntry {
                key: i,
                ..PakEntry::default()
            })
            .collect();
        let toc = serialize_toc(&entries);
        assert_eq!(parse_toc(&toc, 4).unwrap(), entries);
        assert!(parse_toc(&toc, 5).is_err());
    }

    #[test]
    fn image_round_trips_through_open_toc() {
        let (data, entries) = build_pak(&[b"alpha", b"beta"]);
        let (footer, parsed) = open_toc(&data).unwrap();
        assert_eq!(footer.entry_count, entries.len() as u32);
        assert_eq!(parsed, entries);
        assert_eq!(entry_payload(&data, &parsed[0]).unwrap(), b"alpha");
        assert_eq!(entry_payload(&data, &parsed[1]).unwrap(), b"beta");
        validate_entries(&parsed, data.len() as u64).unwrap();
    }

    #[test]
    fn corrupt_trailing_footer_recovers_previous_footer() {
        let (mut data, mut entries) = build_pak(&[b"first!!!", b"second!!"]);
        let first_pos = data.len() - FOOTER_SIZE;
        let first_footer = PakFooter::from_bytes(&data[first_pos..]).unwrap();

        // Append a third payload and a fresh TOC + footer, as the writer does.
        let offset = align_up_64(data.len() as u64);
        data.resize(offset as usize, 0);
        data.extend_from_slice(b"third!!!");
        entries.push(PakEntry {
            key: 2,
            data_offset: offset,
            stored_size: 8,
            raw_size: 8,
            ..PakEntry::default()
        });
        let index_offset = data.len() as u64;
        let toc = serialize_toc(&entries);
        data.extend_from_slice(&toc);
        let second = PakFooter::new(entries.len() as u32, index_offset, toc.len() as u64, 0);
        data.extend_from_slice(&second.to_bytes());
        assert_eq!(find_latest_footer(&data).unwrap().1, second);

        // Tear the trailing footer's checksum: recovery finds the older one.
        let last = data.len() - 1;
        data[last] ^= 0xff;
        let (pos, footer) = find_latest_footer(&data).expect("previous footer");
        assert_eq!(pos, first_pos);
        assert_eq!(footer, first_footer);

        let (opened, parsed) = open_toc(&data).unwrap();
        assert_eq!(opened, first_footer);
        assert_eq!(parsed.len(), 2);
    }

    #[test]
    fn truncated_file_has_no_footer() {
        let (data, _) = build_pak(&[b"hello!!!"]);
        let truncated = &data[..data.len() - 4];
        assert!(find_latest_footer(truncated).is_none());
        assert!(open_toc(truncated).is_err());
        let short = &data[..FOOTER_SIZE - 1];
        assert!(find_latest_footer(short).is_none());
        assert!(matches!(open_toc(short), Err(PakError::TooShort { .. })));
        assert!(find_latest_footer(&[]).is_none());
        assert!(matches!(open_toc(&[]), Err(PakError::TooShort { .. })));
    }

    #[test]
    fn index_out_of_bounds_is_rejected() {
        let footer = PakFooter::new(1, 4096, ENTRY_SIZE as u64, 0);
        assert!(footer.validate_index(256).is_err());
        assert!(footer.validate_index(4096 + ENTRY_SIZE as u64).is_ok());

        let huge = PakFooter::new(1, u64::MAX - 4, ENTRY_SIZE as u64, 0);
        assert!(huge.validate_index(1024).is_err());
    }

    #[test]
    fn entry_payload_is_bounds_checked() {
        let data = [7u8; 16];
        let good = PakEntry {
            data_offset: 8,
            stored_size: 8,
            ..PakEntry::default()
        };
        assert_eq!(entry_payload(&data, &good).unwrap(), &[7u8; 8]);

        let past_end = PakEntry {
            data_offset: 8,
            stored_size: 9,
            ..PakEntry::default()
        };
        assert!(entry_payload(&data, &past_end).is_err());

        let overflowing = PakEntry {
            data_offset: u64::MAX,
            stored_size: u32::MAX,
            ..PakEntry::default()
        };
        assert!(entry_payload(&data, &overflowing).is_err());
    }

    #[test]
    fn entry_map_keeps_the_last_record() {
        let first = PakEntry {
            key: 1,
            stored_size: 1,
            ..PakEntry::default()
        };
        let second = PakEntry {
            key: 1,
            stored_size: 2,
            ..PakEntry::default()
        };
        let third = PakEntry {
            key: 2,
            ..PakEntry::default()
        };
        let map = entry_map(&[first, second, third]);
        assert_eq!(map.len(), 2);
        assert_eq!(map[&1], second);
        assert_eq!(map[&2], third);
    }

    #[test]
    fn magic_garbage_is_not_a_footer() {
        let mut data = header_bytes().to_vec();
        data.extend_from_slice(&PAK_MAGIC);
        data.extend_from_slice(&[0xa5; 64]);
        assert!(find_latest_footer(&data).is_none());
        assert!(open_toc(&data).is_err());
        assert!(find_latest_footer(&PAK_MAGIC).is_none());
    }

    #[test]
    fn alignment() {
        assert_eq!(align_up_64(0), 0);
        assert_eq!(align_up_64(1), 64);
        assert_eq!(align_up_64(64), 64);
        assert_eq!(align_up_64(65), 128);
    }
}
