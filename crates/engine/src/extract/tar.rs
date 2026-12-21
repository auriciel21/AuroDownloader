//! Extraction d'un TAR (ustar, GNU, pax), en clair ou compressé (gzip, xz, bzip2, zstd), lu
//! du début à la fin ; et d'un fichier compressé seul, qui devient un fichier.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, Instant};

use super::{ExtractError, Sink, damaged, read_failed};
use crate::archive::tar::{self as tar_list, Header, Walker, padded};
use crate::archive::{ArchiveError, Format, HEAD, Kind, LZMA_MEMORY_KB, RawEntry, sniff};

/// Pas de limite de temps à l'extraction (la liste en a une).
fn no_deadline() -> Instant {
    let now = Instant::now();
    now.checked_add(Duration::from_secs(100 * 365 * 24 * 3600))
        .unwrap_or(now)
}

/// Extrait `path` dans `sink`. Rend le nom du fichier écrit pour un fichier compressé
/// seul (`format` est alors celui de sa compression), `None` pour un TAR. `single_name` :
/// nom que la liste a donné à ce fichier seul.
pub(super) fn extract(
    path: &Path,
    format: Format,
    single_name: Option<String>,
    sink: &mut Sink<'_>,
) -> Result<Option<String>, ExtractError> {
    let file = File::open(path).map_err(|e| read_failed(ArchiveError::Io(e)))?;
    let mut r = BufReader::new(file);
    let head = {
        let mut head = Vec::with_capacity(HEAD);
        (&mut r)
            .take(HEAD as u64)
            .read_to_end(&mut head)
            .map_err(|e| read_failed(ArchiveError::Io(e)))?;
        r.seek(SeekFrom::Start(0))
            .map_err(|e| read_failed(ArchiveError::Io(e)))?;
        head
    };
    let kind = sniff(&head);
    if kind == Kind::Tar {
        walk(&mut r, sink)?;
        return Ok(None);
    }
    let mut stream: Box<dyn Read> = decoder(kind, r)?;
    let mut first = Vec::with_capacity(HEAD);
    (&mut stream)
        .take(HEAD as u64)
        .read_to_end(&mut first)
        .map_err(|e| damaged(format!("flux compressé illisible ({e})")))?;
    let mut chained = io::Cursor::new(first).chain(stream);
    if format == Format::Tar {
        walk(&mut chained, sink)?;
        return Ok(None);
    }
    // Un seul fichier, au nom que la liste lui a trouvé.
    sink.entry()?;
    let name = single_name
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "fichier".into());
    let raw = RawEntry {
        path: name.clone(),
        ..RawEntry::default()
    };
    let written = sink.write_file(&raw, &[name], &mut chained, None, None)?;
    Ok(Some(written))
}

/// Décompresseur d'un fichier compressé.
fn decoder(kind: Kind, r: BufReader<File>) -> Result<Box<dyn Read>, ExtractError> {
    Ok(match kind {
        Kind::Gzip => Box::new(flate2::read::MultiGzDecoder::new(r)),
        Kind::Xz => Box::new(lzma_rust2::XzReader::new_mem_limit(r, true, LZMA_MEMORY_KB)),
        Kind::Bzip2 => Box::new(bzip2::read::MultiBzDecoder::new(r)),
        Kind::Zstd => Box::new(tar_list::Zstd::new(r)),
        _ => return Err(ArchiveError::Unsupported("compression inconnue".into()).into()),
    })
}

/// Lit `n` octets de `r` sans les garder ; faux si le flux finit avant.
fn consume<R: Read>(r: &mut R, n: u64) -> Result<(), ExtractError> {
    let read = io::copy(&mut r.take(n), &mut io::sink())
        .map_err(|e| damaged(format!("flux illisible ({e})")))?;
    if read != n {
        return Err(damaged("TAR tronqué"));
    }
    Ok(())
}

/// Chaque entrée du TAR `r`.
fn walk<R: Read>(r: &mut R, sink: &mut Sink<'_>) -> Result<(), ExtractError> {
    let deadline = no_deadline();
    let mut walker = Walker::default();
    while let Some(h) = walker.next(r, deadline).map_err(read_failed)? {
        sink.entry()?;
        let Header { raw, kind, data } = &h;
        let mut used = false;
        if let Some(components) = sink.judge(raw)
            && !components.is_empty()
        {
            if raw.dir {
                sink.dir(&components)?;
            } else if h.is_file() {
                let mut part = r.by_ref().take(*data);
                sink.write_file(raw, &components, &mut part, Some(*data), None)?;
                used = true;
            } else if matches!(kind, b'3' | b'4' | b'6') {
                // Périphériques et tubes : jamais écrits.
                sink.report.skipped_unsafe += 1;
            } else {
                // Fichier creux GNU, sortes inconnues : sautés.
                sink.report.skipped_method += 1;
            }
        }
        if !used {
            consume(r, *data)?;
        }
        consume(r, padded(*data) - data)?;
    }
    Ok(())
}
