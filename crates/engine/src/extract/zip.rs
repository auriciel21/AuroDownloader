//! Extraction d'un ZIP (ZIP64 compris, auto-extractible compris) : le répertoire central
//! donne chaque entrée ; ses données suivent son en-tête local. Méthodes : stockée,
//! Deflate, BZip2, LZMA, XZ, Zstandard ; les autres (Deflate64, PPMd…) sont sautées.
//!
//! Fichiers chiffrés (SPEC §7.28, lot 2) : ZipCrypto et AES de WinZip, avec le mot de passe
//! de l'extraction ; sans lui, sautés et comptés. Un fichier dont la valeur de contrôle ne
//! va pas (chiffré par un autre mot de passe) est sauté et compté ; le premier a été vérifié
//! avant l'écriture ([`verify`]). AES : code d'authentification de chaque fichier contrôlé.
//! ZipCrypto, sans code : des données illisibles ou un CRC faux donnent
//! [`ArchiveError::BadPassword`] (« mot de passe faux ou fichier abîmé »).

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::{ExtractError, Sink, bad_password_if_damaged, damaged, read_failed};
use crate::archive::crypto::{
    WINZIP_AES_METHOD, WINZIP_MAC, WinZipKeys, WinZipReader, ZIPCRYPTO_HEADER, ZipCrypto,
    ZipCryptoReader,
};
use crate::archive::{
    ArchiveError, LZMA_MEMORY_KB, MAX_LOCAL_DIRECTORY, Password, RawEntry, read_at, zip,
};

const LOCAL: u32 = 0x0403_4b50;
const LOCAL_LEN: u64 = 30;

const STORED: u16 = 0;
const DEFLATE: u16 = 8;
const BZIP2: u16 = 12;
const LZMA: u16 = 14;
const ZSTD: u16 = 93;
const XZ: u16 = 95;

/// Drapeaux d'une entrée : chiffrée ; CRC après les données ; chiffrement fort de PKWARE
/// (non pris en charge).
const ENCRYPTED: u16 = 1;
const DESCRIPTOR: u16 = 1 << 3;
const STRONG: u16 = 1 << 6;

fn supported(method: u16) -> bool {
    matches!(method, STORED | DEFLATE | BZIP2 | LZMA | ZSTD | XZ)
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Un ZIP ouvert : son répertoire central lu.
struct Opened {
    r: BufReader<File>,
    len: u64,
    entries: Vec<zip::CentralEntry>,
    /// Octets avant l'archive (programme d'un auto-extractible).
    shift: u64,
}

fn open(path: &Path) -> Result<Opened, ExtractError> {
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
    let mut entries = Vec::new();
    zip::for_each_entry(&cd, dir.entries, |e| {
        entries.push(e);
        Ok(())
    })?;
    Ok(Opened {
        r,
        len,
        entries,
        shift: dir.shift(),
    })
}

impl Opened {
    /// Place le lecteur au début des données de `e` (après son en-tête local).
    fn seek_data(&mut self, e: &zip::CentralEntry) -> Result<(), ExtractError> {
        let packed = e.raw.packed.unwrap_or(0);
        let at = e
            .local_at
            .checked_add(self.shift)
            .ok_or_else(|| damaged("position d'un en-tête local"))?;
        let head = read_at(&mut self.r, at, LOCAL_LEN).map_err(read_failed)?;
        if le32(&head, 0) != LOCAL {
            return Err(damaged("en-tête local attendu"));
        }
        let skip = u64::from(le16(&head, 26)) + u64::from(le16(&head, 28));
        let data_at = at + LOCAL_LEN + skip;
        if data_at.checked_add(packed).is_none_or(|end| end > self.len) {
            return Err(damaged("données hors du fichier"));
        }
        self.r
            .seek(SeekFrom::Start(data_at))
            .map_err(|e| read_failed(ArchiveError::Io(e)))?;
        Ok(())
    }
}

fn is_encrypted(e: &zip::CentralEntry) -> bool {
    e.flags & ENCRYPTED != 0 || e.method == WINZIP_AES_METHOD
}

/// Méthode de compression des données (celle du champ AES pour un fichier AES de WinZip) ;
/// `None` pour un fichier AES sans ce champ.
fn real_method(e: &zip::CentralEntry) -> Option<u16> {
    if e.method == WINZIP_AES_METHOD {
        e.aes.map(|a| a.method)
    } else {
        Some(e.method)
    }
}

/// Le fichier chiffré `e` se déchiffre-t-il ici (avec un mot de passe) ? Non : chiffrement
/// fort de PKWARE, force AES inconnue.
fn decryptable(e: &zip::CentralEntry) -> bool {
    e.flags & STRONG == 0 && e.aes.is_none_or(|a| a.salt_len().is_some())
}

/// Données d'une entrée, déchiffrées s'il le faut.
enum Source<R> {
    Plain(R),
    ZipCrypto(ZipCryptoReader<R>),
    Aes(Box<WinZipReader<R>>),
}

impl<R: Read> Read for Source<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Source::Plain(r) => r.read(buf),
            Source::ZipCrypto(r) => r.read(buf),
            Source::Aes(r) => r.read(buf),
        }
    }
}

impl<R: Read> Source<R> {
    /// Fin du fichier : code d'authentification d'AES contrôlé.
    fn finish(&mut self) -> Result<(), ExtractError> {
        match self {
            Source::Aes(r) => r
                .finish()
                .map_err(|e| damaged(format!("fichier chiffré par AES : {e}"))),
            _ => Ok(()),
        }
    }
}

/// Ouvre les `packed` octets chiffrés de `e` (lus par `inner`) avec `password` : en-tête de
/// ZipCrypto, ou sel et valeur de contrôle d'AES, contrôlés. `None` : valeur de contrôle
/// fausse (autre mot de passe).
fn unlock<R: Read>(
    e: &zip::CentralEntry,
    mut inner: R,
    password: &Password,
) -> Result<Option<Source<R>>, ExtractError> {
    let packed = e.raw.packed.unwrap_or(0);
    let short = || damaged("fichier chiffré plus court que son en-tête");
    match e.aes {
        None => {
            if packed < ZIPCRYPTO_HEADER {
                return Err(short());
            }
            let mut head = [0u8; ZIPCRYPTO_HEADER as usize];
            inner.read_exact(&mut head).map_err(|_| short())?;
            let crc_check = (e.crc >> 24) as u8;
            let time_check = (e.dos_time >> 8) as u8;
            // CRC après les données : l'heure sert de contrôle (Info-ZIP) ; certains
            // programmes gardent le CRC.
            let checks: &[u8] = if e.flags & DESCRIPTOR != 0 {
                &[time_check, crc_check]
            } else {
                &[crc_check]
            };
            let mut state = ZipCrypto::new(password);
            if !state.header(head, checks) {
                return Ok(None);
            }
            Ok(Some(Source::ZipCrypto(ZipCryptoReader::new(inner, state))))
        }
        Some(aes) => {
            let salt_len = aes
                .salt_len()
                .ok_or_else(|| damaged("force AES inconnue"))?;
            let overhead = salt_len as u64 + 2 + WINZIP_MAC;
            let len = packed.checked_sub(overhead).ok_or_else(short)?;
            let mut head = vec![0u8; salt_len + 2];
            inner.read_exact(&mut head).map_err(|_| short())?;
            let keys = WinZipKeys::derive(password, aes, &head[..salt_len])
                .ok_or_else(|| damaged("sel AES"))?;
            if keys.verifier() != head[salt_len..] {
                return Ok(None);
            }
            Ok(Some(Source::Aes(Box::new(WinZipReader::new(
                inner, &keys, len,
            )))))
        }
    }
}

/// Extrait toutes les entrées du ZIP `path` dans `sink`.
pub(super) fn extract(path: &Path, sink: &mut Sink<'_>) -> Result<(), ExtractError> {
    let mut z = open(path)?;
    let password = sink.opts.password.clone();
    for e in std::mem::take(&mut z.entries) {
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
        let Some(method) = real_method(&e) else {
            sink.report.skipped_method += 1;
            continue;
        };
        let encrypted = is_encrypted(&e);
        let password = match &password {
            Some(p) if encrypted && decryptable(&e) => Some(p),
            _ if encrypted => {
                sink.report.skipped_encrypted += 1;
                continue;
            }
            _ => None,
        };
        if !supported(method) {
            sink.report.skipped_method += 1;
            continue;
        }
        z.seek_data(&e)?;
        let limited = (&mut z.r).take(e.raw.packed.unwrap_or(0));
        let mut source = match password {
            None => Source::Plain(limited),
            Some(p) => match unlock(&e, limited, p)? {
                Some(source) => source,
                None => {
                    sink.report.skipped_encrypted += 1;
                    continue;
                }
            },
        };
        // AE-2 n'écrit pas de CRC : le code d'authentification le remplace.
        let crc = e.aes.is_none_or(|a| a.has_crc()).then_some(e.crc);
        let zipcrypto = matches!(source, Source::ZipCrypto(_));
        let written =
            write_entry(&e.raw, method, &components, &mut source, crc, sink).and_then(|written| {
                if written {
                    source.finish()?;
                }
                Ok(())
            });
        match written {
            Err(e) if zipcrypto => return Err(bad_password_if_damaged(e)),
            other => other?,
        }
    }
    Ok(())
}

/// Décompresse les données de `source` et écrit le fichier ; `false` si la méthode ne
/// s'extrait pas (dictionnaire LZMA trop grand : compté).
fn write_entry(
    raw: &RawEntry,
    method: u16,
    components: &[String],
    source: &mut dyn Read,
    crc: Option<u32>,
    sink: &mut Sink<'_>,
) -> Result<bool, ExtractError> {
    let mut data: Box<dyn Read + '_> = match method {
        STORED => Box::new(source),
        DEFLATE => Box::new(flate2::read::DeflateDecoder::new(source)),
        BZIP2 => Box::new(bzip2::read::BzDecoder::new(source)),
        ZSTD => Box::new(crate::archive::tar::Zstd::new(BufReader::new(source))),
        XZ => Box::new(lzma_rust2::XzReader::new_mem_limit(
            source,
            true,
            LZMA_MEMORY_KB,
        )),
        LZMA => {
            // Version (2 octets), taille des propriétés (2), propriétés (5).
            let mut h = [0u8; 9];
            source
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
                return Ok(false);
            }
            let size = raw.size.unwrap_or(0);
            Box::new(
                lzma_rust2::LzmaReader::new_with_props(source, size, props, dict, None)
                    .map_err(|e| damaged(format!("flux LZMA : {e}")))?,
            )
        }
        _ => unreachable!("méthode vérifiée"),
    };
    sink.write_file(raw, components, &mut data, raw.size, crc)?;
    Ok(true)
}

/// Vérifie `password` sur le premier fichier chiffré qui se déchiffre ici, sans rien
/// écrire (voir [`super::verify_password`]).
pub(super) fn verify(path: &Path, password: &Password) -> Result<(), ExtractError> {
    let mut z = open(path)?;
    let first = std::mem::take(&mut z.entries).into_iter().find(|e| {
        !e.raw.dir && is_encrypted(e) && decryptable(e) && real_method(e).is_some_and(supported)
    });
    let Some(e) = first else {
        return Ok(());
    };
    z.seek_data(&e)?;
    let limited = (&mut z.r).take(e.raw.packed.unwrap_or(0));
    match unlock(&e, limited, password)? {
        Some(_) => Ok(()),
        None => Err(ArchiveError::BadPassword.into()),
    }
}
