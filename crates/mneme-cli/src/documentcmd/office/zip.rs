//! Strict bounded pure-Rust ZIP container reader for Office Open XML archives.

use std::collections::BTreeMap;
use std::io::Read;

/// Maximum accepted compressed archive size (16 MiB).
pub(super) const MAX_ARCHIVE_BYTES: usize = 16 * 1024 * 1024;
/// Maximum accepted entry count in one Office archive.
pub(super) const MAX_ENTRIES: usize = 256;
/// Maximum total decompressed bytes across all entries in one Office archive (16 MiB).
pub(super) const MAX_TOTAL_UNCOMPRESSED_BYTES: usize = 16 * 1024 * 1024;

const EOCD_SIGNATURE: u32 = 0x0605_4b50;
const CD_SIGNATURE: u32 = 0x0201_4b50;
const LFH_SIGNATURE: u32 = 0x0403_4b50;

const EOCD_MIN_BYTES: usize = 22;
const CD_MIN_BYTES: usize = 46;
const LFH_MIN_BYTES: usize = 30;
const MAX_EOCD_SEARCH_BYTES: usize = EOCD_MIN_BYTES + 65_535;

const METHOD_STORED: u16 = 0;
const METHOD_DEFLATE: u16 = 8;

/// General-purpose bit flags for encryption: bit 0 (traditional), bit 6 (strong), bit 13 (CD).
const ENCRYPTION_FLAGS_MASK: u16 = 0x0001 | 0x0040 | 0x2000;
/// General-purpose bit flag for trailing data descriptor (bit 3).
const DATA_DESCRIPTOR_FLAG: u16 = 0x0008;

/// Validated, decompressed ZIP archive entries keyed by canonical relative path.
pub(super) struct ZipArchive {
    entries: BTreeMap<String, Vec<u8>>,
}

impl ZipArchive {
    /// Parse and validate an Office Open XML ZIP container, failing closed on
    /// corruption, path traversal, encryption, unsupported compression, or size bombs.
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.is_empty() {
            return Err("office archive is empty".to_owned());
        }
        if bytes.len() > MAX_ARCHIVE_BYTES {
            return Err(format!(
                "office archive exceeds maximum size of {MAX_ARCHIVE_BYTES} bytes"
            ));
        }
        let eocd = locate_eocd(bytes)?;
        let entries = read_all_entries(bytes, &eocd)?;
        Ok(Self { entries })
    }

    /// Look up one entry by canonical relative path.
    pub(super) fn get(&self, path: &str) -> Option<&[u8]> {
        self.entries.get(path).map(Vec::as_slice)
    }

    /// Iterate over all `(path, bytes)` entries in deterministic sorted path order.
    pub(super) fn iter(&self) -> impl Iterator<Item = (&str, &[u8])> {
        self.entries
            .iter()
            .map(|(name, data)| (name.as_str(), data.as_slice()))
    }
}

struct EocdRecord {
    entry_count: usize,
    cd_size: usize,
    cd_offset: usize,
}

struct CentralDirectoryEntry {
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    compressed_size: usize,
    uncompressed_size: usize,
    local_header_offset: usize,
    next_cd_offset: usize,
}

fn locate_eocd(bytes: &[u8]) -> Result<EocdRecord, String> {
    if bytes.len() < EOCD_MIN_BYTES {
        return Err("malformed ZIP archive: truncated end-of-central-directory".to_owned());
    }
    let min_offset = bytes.len().saturating_sub(MAX_EOCD_SEARCH_BYTES);
    let max_offset = bytes.len().saturating_sub(EOCD_MIN_BYTES);
    let mut found: Option<usize> = None;
    for offset in (min_offset..=max_offset).rev() {
        if read_u32_le(bytes, offset)? == EOCD_SIGNATURE {
            let comment_len = usize::from(read_u16_le(bytes, offset.saturating_add(20))?);
            let expected_end = offset
                .checked_add(EOCD_MIN_BYTES)
                .and_then(|value| value.checked_add(comment_len));
            if expected_end == Some(bytes.len()) {
                found = Some(offset);
                break;
            }
        }
    }
    let eocd_offset = found.ok_or_else(|| {
        "malformed ZIP archive: end-of-central-directory record not found".to_owned()
    })?;
    parse_eocd(bytes, eocd_offset)
}

fn parse_eocd(bytes: &[u8], eocd_offset: usize) -> Result<EocdRecord, String> {
    let disk_num = read_u16_le(bytes, eocd_offset.saturating_add(4))?;
    let cd_start_disk = read_u16_le(bytes, eocd_offset.saturating_add(6))?;
    let disk_entries = read_u16_le(bytes, eocd_offset.saturating_add(8))?;
    let total_entries = read_u16_le(bytes, eocd_offset.saturating_add(10))?;
    let cd_size_raw = read_u32_le(bytes, eocd_offset.saturating_add(12))?;
    let cd_offset_raw = read_u32_le(bytes, eocd_offset.saturating_add(16))?;

    if disk_num != 0 || cd_start_disk != 0 || disk_entries != total_entries {
        return Err("multi-disk ZIP archives are not supported".to_owned());
    }
    if total_entries == u16::MAX || cd_size_raw == u32::MAX || cd_offset_raw == u32::MAX {
        return Err("ZIP64 archives are not supported".to_owned());
    }
    let entry_count = usize::from(total_entries);
    if entry_count == 0 {
        return Err("ZIP archive contains no entries".to_owned());
    }
    if entry_count > MAX_ENTRIES {
        return Err(format!(
            "ZIP archive entry count {entry_count} exceeds maximum of {MAX_ENTRIES}"
        ));
    }
    let cd_size = usize::try_from(cd_size_raw)
        .map_err(|_| "ZIP central directory size overflow".to_owned())?;
    let cd_offset = usize::try_from(cd_offset_raw)
        .map_err(|_| "ZIP central directory offset overflow".to_owned())?;
    let cd_end = cd_offset
        .checked_add(cd_size)
        .ok_or_else(|| "ZIP central directory range overflow".to_owned())?;
    if cd_end > eocd_offset {
        return Err("malformed ZIP archive: central directory exceeds archive bounds".to_owned());
    }
    Ok(EocdRecord {
        entry_count,
        cd_size,
        cd_offset,
    })
}

fn read_all_entries(bytes: &[u8], eocd: &EocdRecord) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let cd_end = eocd
        .cd_offset
        .checked_add(eocd.cd_size)
        .ok_or_else(|| "ZIP central directory end overflow".to_owned())?;
    let mut cursor = eocd.cd_offset;
    let mut entries = BTreeMap::new();
    let mut total_uncompressed: usize = 0;

    for _ in 0..eocd.entry_count {
        let entry = parse_cd_entry(bytes, cursor, cd_end)?;
        cursor = entry.next_cd_offset;

        let is_directory = entry.name.ends_with('/');
        validate_entry_path(&entry.name)?;
        if entries.contains_key(&entry.name) {
            return Err(format!("duplicate ZIP entry path {:?}", entry.name));
        }

        let remaining_budget = MAX_TOTAL_UNCOMPRESSED_BYTES
            .checked_sub(total_uncompressed)
            .ok_or_else(|| "decompressed archive size exceeds limit".to_owned())?;
        if entry.uncompressed_size > remaining_budget {
            return Err(format!(
                "ZIP archive decompressed size exceeds maximum of {MAX_TOTAL_UNCOMPRESSED_BYTES} bytes"
            ));
        }

        let payload = read_local_payload(bytes, &entry, eocd.cd_offset)?;
        let decompressed = decompress_entry(&entry, payload, remaining_budget)?;
        if is_directory {
            if !decompressed.is_empty() {
                return Err(format!(
                    "ZIP directory entry {:?} contains unexpected payload bytes",
                    entry.name
                ));
            }
            continue;
        }
        total_uncompressed = total_uncompressed
            .checked_add(decompressed.len())
            .ok_or_else(|| "decompressed archive size overflow".to_owned())?;
        if total_uncompressed > MAX_TOTAL_UNCOMPRESSED_BYTES {
            return Err(format!(
                "ZIP archive decompressed size exceeds maximum of {MAX_TOTAL_UNCOMPRESSED_BYTES} bytes"
            ));
        }
        entries.insert(entry.name, decompressed);
    }

    if cursor != cd_end {
        return Err("malformed ZIP archive: trailing bytes in central directory".to_owned());
    }
    Ok(entries)
}

fn parse_cd_entry(
    bytes: &[u8],
    offset: usize,
    cd_end: usize,
) -> Result<CentralDirectoryEntry, String> {
    let header_end = offset
        .checked_add(CD_MIN_BYTES)
        .ok_or_else(|| "ZIP central directory header overflow".to_owned())?;
    if header_end > cd_end {
        return Err("malformed ZIP archive: truncated central directory entry".to_owned());
    }
    if read_u32_le(bytes, offset)? != CD_SIGNATURE {
        return Err("malformed ZIP archive: invalid central directory signature".to_owned());
    }
    let flags = read_u16_le(bytes, offset.saturating_add(8))?;
    if flags & ENCRYPTION_FLAGS_MASK != 0 {
        return Err("encrypted ZIP entries are not supported".to_owned());
    }
    let method = read_u16_le(bytes, offset.saturating_add(10))?;
    if method != METHOD_STORED && method != METHOD_DEFLATE {
        return Err(format!("unsupported ZIP compression method {method}"));
    }
    let crc = read_u32_le(bytes, offset.saturating_add(16))?;
    let compressed_raw = read_u32_le(bytes, offset.saturating_add(20))?;
    let uncompressed_raw = read_u32_le(bytes, offset.saturating_add(24))?;
    let name_len = usize::from(read_u16_le(bytes, offset.saturating_add(28))?);
    let extra_len = usize::from(read_u16_le(bytes, offset.saturating_add(30))?);
    let comment_len = usize::from(read_u16_le(bytes, offset.saturating_add(32))?);
    let disk_start = read_u16_le(bytes, offset.saturating_add(34))?;
    let local_offset_raw = read_u32_le(bytes, offset.saturating_add(42))?;

    if disk_start != 0 {
        return Err("multi-disk ZIP entries are not supported".to_owned());
    }
    if compressed_raw == u32::MAX || uncompressed_raw == u32::MAX || local_offset_raw == u32::MAX {
        return Err("ZIP64 entries are not supported".to_owned());
    }

    let name_end = header_end
        .checked_add(name_len)
        .ok_or_else(|| "ZIP entry name range overflow".to_owned())?;
    let next_cd_offset = name_end
        .checked_add(extra_len)
        .and_then(|value| value.checked_add(comment_len))
        .ok_or_else(|| "ZIP central directory entry length overflow".to_owned())?;
    if next_cd_offset > cd_end {
        return Err("malformed ZIP archive: central directory entry exceeds directory".to_owned());
    }
    let name_bytes = bytes
        .get(header_end..name_end)
        .ok_or_else(|| "malformed ZIP archive: entry name out of bounds".to_owned())?;
    let name = std::str::from_utf8(name_bytes)
        .map_err(|_| "malformed ZIP archive: entry name is not valid UTF-8".to_owned())?
        .to_owned();

    let compressed_size =
        usize::try_from(compressed_raw).map_err(|_| "ZIP compressed size overflow".to_owned())?;
    let uncompressed_size = usize::try_from(uncompressed_raw)
        .map_err(|_| "ZIP uncompressed size overflow".to_owned())?;
    let local_header_offset = usize::try_from(local_offset_raw)
        .map_err(|_| "ZIP local header offset overflow".to_owned())?;

    Ok(CentralDirectoryEntry {
        name,
        flags,
        method,
        crc,
        compressed_size,
        uncompressed_size,
        local_header_offset,
        next_cd_offset,
    })
}

fn read_local_payload<'a>(
    bytes: &'a [u8],
    entry: &CentralDirectoryEntry,
    cd_offset: usize,
) -> Result<&'a [u8], String> {
    let lfh_offset = entry.local_header_offset;
    let lfh_fixed_end = lfh_offset
        .checked_add(LFH_MIN_BYTES)
        .ok_or_else(|| "ZIP local header offset overflow".to_owned())?;
    if lfh_fixed_end > cd_offset {
        return Err(format!(
            "malformed ZIP archive: local header for {:?} exceeds archive bounds",
            entry.name
        ));
    }
    if read_u32_le(bytes, lfh_offset)? != LFH_SIGNATURE {
        return Err(format!(
            "malformed ZIP archive: invalid local header signature for {:?}",
            entry.name
        ));
    }
    let local_flags = read_u16_le(bytes, lfh_offset.saturating_add(6))?;
    if local_flags & ENCRYPTION_FLAGS_MASK != 0 {
        return Err("encrypted ZIP entries are not supported".to_owned());
    }
    let local_method = read_u16_le(bytes, lfh_offset.saturating_add(8))?;
    if local_method != entry.method {
        return Err(format!(
            "malformed ZIP archive: compression method mismatch for {:?}",
            entry.name
        ));
    }
    let local_crc = read_u32_le(bytes, lfh_offset.saturating_add(14))?;
    let local_compressed = read_u32_le(bytes, lfh_offset.saturating_add(18))?;
    let local_uncompressed = read_u32_le(bytes, lfh_offset.saturating_add(22))?;
    let uses_descriptor = (local_flags | entry.flags) & DATA_DESCRIPTOR_FLAG != 0;
    validate_local_sizes(
        entry,
        LocalSizes {
            crc: local_crc,
            compressed: local_compressed,
            uncompressed: local_uncompressed,
            uses_descriptor,
        },
    )?;

    let local_name_len = usize::from(read_u16_le(bytes, lfh_offset.saturating_add(26))?);
    let local_extra_len = usize::from(read_u16_le(bytes, lfh_offset.saturating_add(28))?);
    let local_name_end = lfh_fixed_end
        .checked_add(local_name_len)
        .ok_or_else(|| "ZIP local filename range overflow".to_owned())?;
    let data_start = local_name_end
        .checked_add(local_extra_len)
        .ok_or_else(|| "ZIP local extra range overflow".to_owned())?;
    let data_end = data_start
        .checked_add(entry.compressed_size)
        .ok_or_else(|| "ZIP entry payload range overflow".to_owned())?;
    if data_end > cd_offset {
        return Err(format!(
            "malformed ZIP archive: payload for {:?} overlaps central directory",
            entry.name
        ));
    }
    let local_name = bytes
        .get(lfh_fixed_end..local_name_end)
        .ok_or_else(|| "malformed ZIP archive: local entry name out of bounds".to_owned())?;
    if local_name != entry.name.as_bytes() {
        return Err(format!(
            "malformed ZIP archive: local and central directory filenames differ for {:?}",
            entry.name
        ));
    }
    bytes
        .get(data_start..data_end)
        .ok_or_else(|| "malformed ZIP archive: entry payload out of bounds".to_owned())
}

struct LocalSizes {
    crc: u32,
    compressed: u32,
    uncompressed: u32,
    uses_descriptor: bool,
}

fn validate_local_sizes(entry: &CentralDirectoryEntry, local: LocalSizes) -> Result<(), String> {
    let expected_compressed = u32::try_from(entry.compressed_size)
        .map_err(|_| "ZIP compressed size exceeds u32".to_owned())?;
    let expected_uncompressed = u32::try_from(entry.uncompressed_size)
        .map_err(|_| "ZIP uncompressed size exceeds u32".to_owned())?;
    if local.uses_descriptor && local.crc == 0 && local.compressed == 0 && local.uncompressed == 0 {
        return Ok(());
    }
    if local.crc != entry.crc
        || local.compressed != expected_compressed
        || local.uncompressed != expected_uncompressed
    {
        return Err(format!(
            "malformed ZIP archive: local header size/CRC mismatch for {:?}",
            entry.name
        ));
    }
    Ok(())
}

fn decompress_entry(
    entry: &CentralDirectoryEntry,
    payload: &[u8],
    remaining_budget: usize,
) -> Result<Vec<u8>, String> {
    let decompressed = match entry.method {
        METHOD_STORED => {
            if entry.compressed_size != entry.uncompressed_size {
                return Err(format!(
                    "malformed ZIP archive: stored entry {:?} size mismatch",
                    entry.name
                ));
            }
            payload.to_vec()
        }
        METHOD_DEFLATE => {
            let cap = entry.uncompressed_size.min(remaining_budget);
            let limit = u64::try_from(cap.saturating_add(1))
                .map_err(|_| "ZIP decompression limit overflow".to_owned())?;
            let mut decoder = flate2::read::DeflateDecoder::new(payload).take(limit);
            let mut out = Vec::new();
            decoder.read_to_end(&mut out).map_err(|error| {
                format!(
                    "malformed ZIP archive: deflate decode failed for {:?}: {error}",
                    entry.name
                )
            })?;
            if out.len() > cap {
                return Err(format!(
                    "ZIP entry {:?} decompressed size exceeds allowed bound (possible zip bomb)",
                    entry.name
                ));
            }
            if out.len() != entry.uncompressed_size {
                return Err(format!(
                    "malformed ZIP archive: entry {:?} decompressed length {} != declared {}",
                    entry.name,
                    out.len(),
                    entry.uncompressed_size
                ));
            }
            out
        }
        other => return Err(format!("unsupported ZIP compression method {other}")),
    };

    let mut crc = flate2::Crc::new();
    crc.update(&decompressed);
    if crc.sum() != entry.crc {
        return Err(format!(
            "malformed ZIP archive: CRC-32 mismatch for {:?}",
            entry.name
        ));
    }
    Ok(decompressed)
}

fn validate_entry_path(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("ZIP entry has empty path".to_owned());
    }
    if path.contains('\0') {
        return Err(format!("ZIP entry path {path:?} contains NUL byte"));
    }
    if path.contains('\\') {
        return Err(format!(
            "ZIP entry path {path:?} contains disallowed backslash"
        ));
    }
    if path.starts_with('/') {
        return Err(format!("ZIP entry path {path:?} is absolute (disallowed)"));
    }
    let trimmed = path.strip_suffix('/').unwrap_or(path);
    if trimmed.is_empty() {
        return Err(format!("ZIP entry path {path:?} is invalid"));
    }
    for (index, segment) in trimmed.split('/').enumerate() {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!(
                "ZIP entry path {path:?} contains disallowed path traversal segment"
            ));
        }
        if index == 0 && segment.contains(':') {
            return Err(format!(
                "ZIP entry path {path:?} contains disallowed drive prefix"
            ));
        }
    }
    Ok(())
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, String> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| "ZIP integer offset overflow".to_owned())?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| "malformed ZIP archive: unexpected EOF".to_owned())?;
    let array: [u8; 2] = slice
        .try_into()
        .map_err(|_| "malformed ZIP archive: short u16 read".to_owned())?;
    Ok(u16::from_le_bytes(array))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, String> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| "ZIP integer offset overflow".to_owned())?;
    let slice = bytes
        .get(offset..end)
        .ok_or_else(|| "malformed ZIP archive: unexpected EOF".to_owned())?;
    let array: [u8; 4] = slice
        .try_into()
        .map_err(|_| "malformed ZIP archive: short u32 read".to_owned())?;
    Ok(u32::from_le_bytes(array))
}
