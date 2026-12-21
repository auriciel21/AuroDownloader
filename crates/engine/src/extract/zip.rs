//! Extraction d'un ZIP (ZIP64 compris, auto-extractible compris) : le répertoire central
//! donne chaque entrée ; ses données suivent son en-tête local. Méthodes : stockée,
//! Deflate, BZip2, LZMA, XZ, Zstandard ; les autres (Deflate64, PPMd…) sont sautées.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::{ExtractError, Sink, damaged, read_failed};
use crate::archive::{ArchiveError, LZMA_MEMORY_KB, MAX_LOCAL_DIRECTORY, read_at, zip};

const LOCAL: u32 = 0x0403_4b50;
const LOCAL_LEN: u64 = 30;

const STORED: u16 = 0;
const DEFLATE: u16 = 8;
const BZIP2: u16 = 12;
const LZMA: u16 = 14;
const ZSTD: u16 = 93;
const XZ: u16 = 95;

fn supported(method: u16) -> bool {
    matches!(method, STORED | DEFLATE | BZIP2 | LZMA | ZSTD | XZ)
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Extrait toutes les entrées du ZIP `path` dans `sink`.
pub(super) fn extract(path: &Path, sink: &mut Sink<'_>) -> Result<(), ExtractError> {
    let file = File::open(path).map_err(|e| read_failed(ArchiveError::Io(e)))?;
    let len = file
        .metadata()
        .map_err(|e| read_failed(ArchiveError::Io(e)))?
        .len();
    let mut r = BufReader::new(file);
    let tail_at = len.saturating_sub(zip::TAIL);
    let tail = read_at(&mut r, tail_at, len - tail_at).map_err(read_failed)?;
    let dir = match zip::find_end(&tail, tail_at, len)? {
        zip::End::Ready(dir) => dir,
        zip::End::Zip64(at) => zip::zip64_directory(
            &read_at(&mut r, at, zip::ZIP64_RECORD).map_err(read_failed)?,
            at,
        )?,
    };
    if dir.len > MAX_LOCAL_DIRECTORY {
        return Err(damaged("répertoire central démesuré"));
    }
    if dir.multi {
        return Err(ArchiveError::Unsupported(
            "archive en plusieurs volumes : non prise en charge".into(),
        )
        .into());
    }
    let cd = read_at(&mut r, dir.start, dir.len).map_err(read_failed)?;
    let shift = dir.shift();
    let mut entries = Vec::new();
    zip::for_each_entry(&cd, dir.entries, |e| {
        entries.push(e);
        Ok(())
    })?;
    drop(cd);
    for e in entries {
        sink.entry()?;
        let Some(components) = sink.judge(&e.raw) else {
            continue;
        };
        if components.is_empty() {
            continue;
        }
        if e.raw.dir {
            sink.dir(&components)?;
            continue;
        }
        if e.flags & 1 != 0 {
            sink.report.skipped_encrypted += 1;
            continue;
        }
        if !supported(e.method) {
            sink.report.skipped_method += 1;
            continue;
        }
        let packed = e.raw.packed.unwrap_or(0);
        let at = e
            .local_at
            .checked_add(shift)
            .ok_or_else(|| damaged("position d'un en-tête local"))?;
        let head = read_at(&mut r, at, LOCAL_LEN).map_err(read_failed)?;
        if le32(&head, 0) != LOCAL {
            return Err(damaged("en-tête local attendu"));
        }
        let skip = u64::from(le16(&head, 26)) + u64::from(le16(&head, 28));
        let data_at = at + LOCAL_LEN + skip;
        if data_at.checked_add(packed).is_none_or(|end| end > len) {
            return Err(damaged("données hors du fichier"));
        }
        r.seek(SeekFrom::Start(data_at))
            .map_err(|e| read_failed(ArchiveError::Io(e)))?;
        let mut limited = (&mut r).take(packed);
        let mut data: Box<dyn Read + '_> = match e.method {
            STORED => Box::new(limited),
            DEFLATE => Box::new(flate2::read::DeflateDecoder::new(limited)),
            BZIP2 => Box::new(bzip2::read::BzDecoder::new(limited)),
            ZSTD => Box::new(crate::archive::tar::Zstd::new(BufReader::new(limited))),
            XZ => Box::new(lzma_rust2::XzReader::new_mem_limit(
                limited,
                true,
                LZMA_MEMORY_KB,
            )),
            LZMA => {
                // Version (2 octets), taille des propriétés (2), propriétés (5).
                let mut h = [0u8; 9];
                limited
                    .read_exact(&mut h)
                    .map_err(|_| damaged("en-tête LZMA tronqué"))?;
                if le16(&h, 2) != 5 {
                    return Err(damaged("propriétés LZMA"));
                }
                let props = h[4];
                let dict = le32(&h, 5);
                let fits = lzma_rust2::lzma_get_memory_usage_by_props(dict, props)
                    .is_ok_and(|kb| kb <= LZMA_MEMORY_KB);
                if !fits {
                    sink.report.skipped_method += 1;
                    continue;
                }
                let size = e.raw.size.unwrap_or(0);
                Box::new(
                    lzma_rust2::LzmaReader::new_with_props(limited, size, props, dict, None)
                        .map_err(|e| damaged(format!("flux LZMA : {e}")))?,
                )
            }
            _ => unreachable!("méthode vérifiée"),
        };
        sink.write_file(&e.raw, &components, &mut data, e.raw.size, Some(e.crc))?;
    }
    Ok(())
}
