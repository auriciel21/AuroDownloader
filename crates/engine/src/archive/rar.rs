//! RAR 4 et RAR 5 : en-têtes seulement, de l'un au suivant en sautant les données, d'après
//! la description publiée du format ; rien n'est décompressé, aucun code de RARLAB n'est
//! repris (SPEC §7.25). En-têtes chiffrés : liste protégée.

use std::io::{Read, Seek, SeekFrom};

use super::{ArchiveError, Builder, Cursor, RawEntry, crc32, damaged, dos_time, unix_seconds};

pub(super) const SIGNATURE4: &[u8] = b"Rar!\x1A\x07\x00";
pub(super) const SIGNATURE5: &[u8] = b"Rar!\x1A\x07\x01\x00";
/// Taille au plus d'un en-tête RAR 5 (description du format : 2 Mio).
const MAX_HEADER5: u64 = 2 << 20;

/// Lit la liste ; `r` est au début du fichier de `len` octets.
pub(super) fn list<R: Read + Seek>(
    r: &mut R,
    len: u64,
    b: &mut Builder,
) -> Result<(), ArchiveError> {
    let mut sig = [0u8; 8];
    r.read_exact(&mut sig[..7])?;
    if sig[..7] == *SIGNATURE4 {
        return list4(r, len, b);
    }
    r.read_exact(&mut sig[7..])?;
    if sig == *SIGNATURE5 {
        return list5(r, len, b);
    }
    Err(ArchiveError::Unsupported("signature RAR inconnue".into()))
}

/// Lit exactement `n` octets ; `None` à la fin du fichier (archive coupée : volume suivant).
fn read_or_end<R: Read>(r: &mut R, n: usize) -> Result<Option<Vec<u8>>, ArchiveError> {
    let mut buf = vec![0u8; n];
    let mut got = 0;
    while got < n {
        match r.read(&mut buf[got..])? {
            0 => return Ok(None),
            k => got += k,
        }
    }
    Ok(Some(buf))
}

fn skip<R: Seek>(r: &mut R, n: u64, len: u64) -> Result<bool, ArchiveError> {
    let here = r.stream_position()?;
    match here.checked_add(n) {
        Some(next) if next <= len => {
            r.seek(SeekFrom::Start(next))?;
            Ok(true)
        }
        // Données au-delà de la fin : volume coupé, liste de ce volume finie.
        _ => Ok(false),
    }
}

fn list4<R: Read + Seek>(r: &mut R, len: u64, b: &mut Builder) -> Result<(), ArchiveError> {
    loop {
        let Some(base) = read_or_end(r, 7)? else {
            return Ok(());
        };
        let crc = u16::from_le_bytes([base[0], base[1]]);
        let kind = base[2];
        let flags = u16::from_le_bytes([base[3], base[4]]);
        let size = u16::from_le_bytes([base[5], base[6]]);
        if size < 7 {
            return Err(damaged("en-tête RAR"));
        }
        let Some(rest) = read_or_end(r, usize::from(size) - 7)? else {
            return Ok(());
        };
        let mut header = base[2..].to_vec();
        header.extend_from_slice(&rest);
        if kind != 0x73 && crc32(&header) as u16 != crc {
            return Err(damaged("en-tête RAR (CRC)"));
        }
        let mut c = Cursor::new(&rest);
        match kind {
            // Archive : volume, en-têtes chiffrés.
            0x73 => {
                if flags & 0x0001 != 0 {
                    b.multi_volume = true;
                }
                if flags & 0x0080 != 0 {
                    b.list_encrypted = true;
                    return Ok(());
                }
            }
            // Fichier.
            0x74 => {
                let mut packed = u64::from(c.u32()?);
                let mut size = u64::from(c.u32()?);
                let host = c.u8()?;
                let _crc = c.u32()?;
                let time = c.u32()?;
                let _version = c.u8()?;
                let _method = c.u8()?;
                let name_len = c.u16()?;
                let attributes = c.u32()?;
                if flags & 0x0100 != 0 {
                    packed |= u64::from(c.u32()?) << 32;
                    size |= u64::from(c.u32()?) << 32;
                }
                let raw = c.take(u64::from(name_len))?;
                let name = if flags & 0x0200 != 0 {
                    match raw.iter().position(|&x| x == 0) {
                        Some(z) => decode_unicode(&raw[..z], &raw[z + 1..]),
                        None => String::from_utf8_lossy(raw).into_owned(),
                    }
                } else {
                    legacy_name(raw, host)
                };
                // RAR 4 sépare les dossiers par `\`, quel que soit le système (WinRAR,
                // RAR pour Unix ; libarchive convertit de même).
                let name = name.replace('\\', "/");
                if flags & 0x0003 != 0 {
                    b.multi_volume = true;
                }
                let dir = flags & 0x00E0 == 0x00E0;
                let link = host == 3 && (attributes >> 12) & 0xF == 0xA;
                b.push(RawEntry {
                    path: name,
                    dir,
                    size: (!dir).then_some(size),
                    packed: (!dir && flags & 0x0003 == 0).then_some(packed),
                    modified: dos_time((time >> 16) as u16, time as u16),
                    encrypted: flags & 0x0004 != 0,
                    link,
                    local_time: true,
                });
                if !skip(r, packed, len)? {
                    return Ok(());
                }
                continue;
            }
            // Fin de l'archive.
            0x7B => return Ok(()),
            _ => {}
        }
        if flags & 0x8000 != 0 {
            // Bloc suivi de données : leur taille est le premier champ.
            let add = u64::from(Cursor::new(&rest).u32()?);
            if !skip(r, add, len)? {
                return Ok(());
            }
        }
    }
}

/// Nom RAR 4 sans forme Unicode : page de code OEM sous MS-DOS et Windows (WinRAR ajoute la
/// forme Unicode dès qu'un caractère n'est pas ASCII) ; ailleurs, UTF-8 s'il est valide
/// (archives faites sous Unix), sinon Latin-1.
fn legacy_name(raw: &[u8], host: u8) -> String {
    if matches!(host, 0 | 2) {
        return super::zip::cp437(raw);
    }
    match std::str::from_utf8(raw) {
        Ok(name) => name.to_owned(),
        Err(_) => raw.iter().map(|&x| char::from(x)).collect(),
    }
}

/// Nom Unicode d'un en-tête RAR 4 : forme compacte décrite par le format (octet haut
/// commun, drapeaux de deux bits, reprise du nom ASCII).
pub(super) fn decode_unicode(ascii: &[u8], enc: &[u8]) -> String {
    let mut out: Vec<u16> = Vec::new();
    let Some((&high, mut rest)) = enc.split_first() else {
        return String::from_utf8_lossy(ascii).into_owned();
    };
    let high = u16::from(high) << 8;
    let (mut flags, mut flag_bits) = (0u8, 0u8);
    let next = |rest: &mut &[u8]| -> Option<u8> {
        let (&x, r) = rest.split_first()?;
        *rest = r;
        Some(x)
    };
    while !rest.is_empty() && out.len() < 0x1_0000 {
        if flag_bits == 0 {
            let Some(f) = next(&mut rest) else { break };
            flags = f;
            flag_bits = 8;
        }
        match flags >> 6 {
            0 => {
                let Some(x) = next(&mut rest) else { break };
                out.push(u16::from(x));
            }
            1 => {
                let Some(x) = next(&mut rest) else { break };
                out.push(u16::from(x) | high);
            }
            2 => {
                let (Some(lo), Some(hi)) = (next(&mut rest), next(&mut rest)) else {
                    break;
                };
                out.push(u16::from_le_bytes([lo, hi]));
            }
            _ => {
                let Some(n) = next(&mut rest) else { break };
                if n & 0x80 != 0 {
                    let Some(correction) = next(&mut rest) else {
                        break;
                    };
                    for _ in 0..(n & 0x7F) + 2 {
                        let Some(&a) = ascii.get(out.len()) else {
                            break;
                        };
                        out.push(u16::from(a.wrapping_add(correction)) | high);
                    }
                } else {
                    for _ in 0..n + 2 {
                        let Some(&a) = ascii.get(out.len()) else {
                            break;
                        };
                        out.push(u16::from(a));
                    }
                }
            }
        }
        flags <<= 2;
        flag_bits -= 2;
    }
    String::from_utf16_lossy(&out)
}

/// Entier de taille variable de RAR 5 (7 bits par octet, au plus 10 octets).
fn vint(c: &mut Cursor<'_>) -> Result<u64, ArchiveError> {
    let mut value = 0u64;
    for i in 0..10 {
        let byte = c.u8()?;
        value |= u64::from(byte & 0x7F) << (7 * i);
        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }
    Err(damaged("entier RAR 5"))
}

/// Lit l'en-tête suivant d'un RAR 5 : CRC, taille, puis le reste. `None` à la fin.
fn header5<R: Read>(r: &mut R) -> Result<Option<Vec<u8>>, ArchiveError> {
    let Some(crc) = read_or_end(r, 4)? else {
        return Ok(None);
    };
    let crc = u32::from_le_bytes([crc[0], crc[1], crc[2], crc[3]]);
    let mut size_bytes = Vec::new();
    loop {
        let Some(byte) = read_or_end(r, 1)? else {
            return Ok(None);
        };
        size_bytes.push(byte[0]);
        if byte[0] & 0x80 == 0 {
            break;
        }
        if size_bytes.len() >= 3 {
            return Err(damaged("taille d'un en-tête RAR 5"));
        }
    }
    let size = vint(&mut Cursor::new(&size_bytes))?;
    if size == 0 || size > MAX_HEADER5 {
        return Err(damaged("taille d'un en-tête RAR 5"));
    }
    let Some(body) = read_or_end(r, usize::try_from(size).map_err(|_| damaged("taille"))?)? else {
        return Ok(None);
    };
    let mut checked = size_bytes;
    checked.extend_from_slice(&body);
    if crc32(&checked) != crc {
        return Err(damaged("en-tête RAR 5 (CRC)"));
    }
    Ok(Some(body))
}

fn list5<R: Read + Seek>(r: &mut R, len: u64, b: &mut Builder) -> Result<(), ArchiveError> {
    while let Some(body) = header5(r)? {
        let mut c = Cursor::new(&body);
        let kind = vint(&mut c)?;
        let flags = vint(&mut c)?;
        let extra_size = if flags & 0x0001 != 0 {
            vint(&mut c)?
        } else {
            0
        };
        let data_size = if flags & 0x0002 != 0 {
            vint(&mut c)?
        } else {
            0
        };
        if flags & 0x0018 != 0 {
            b.multi_volume = true;
        }
        match kind {
            // Archive : volume.
            1 => {
                if vint(&mut c)? & 0x0001 != 0 {
                    b.multi_volume = true;
                }
            }
            // Fichier (2) ; les en-têtes de service (3) ne sont pas des fichiers.
            2 => {
                let file_flags = vint(&mut c)?;
                let size = vint(&mut c)?;
                let attributes = vint(&mut c)?;
                let mtime = if file_flags & 0x0002 != 0 {
                    unix_seconds(i64::from(c.u32()?))
                } else {
                    None
                };
                if file_flags & 0x0004 != 0 {
                    c.u32()?;
                }
                let _compression = vint(&mut c)?;
                let host = vint(&mut c)?;
                let name_len = vint(&mut c)?;
                let name = String::from_utf8_lossy(c.take(name_len)?).into_owned();
                // Zone d'extension, à la fin de l'en-tête.
                let extra_at = body
                    .len()
                    .checked_sub(usize::try_from(extra_size).map_err(|_| damaged("taille"))?)
                    .ok_or_else(|| damaged("zone d'extension RAR 5"))?;
                let (mut encrypted, mut link) = (false, false);
                let mut e = Cursor::new(&body[extra_at..]);
                while e.left() > 0 {
                    let record = vint(&mut e)?;
                    let mut d = Cursor::new(e.take(record)?);
                    match vint(&mut d)? {
                        0x01 => encrypted = true,
                        0x05 => link = true,
                        _ => {}
                    }
                }
                let dir = file_flags & 0x0001 != 0;
                // Unix : type de fichier dans le mode.
                link |= host == 1 && attributes & 0o170_000 == 0o120_000;
                b.push(RawEntry {
                    path: name,
                    dir,
                    size: (!dir && file_flags & 0x0008 == 0).then_some(size),
                    packed: (!dir && flags & 0x0018 == 0).then_some(data_size),
                    modified: mtime,
                    encrypted,
                    link,
                    local_time: false,
                });
            }
            // En-têtes chiffrés : la suite est illisible sans le mot de passe.
            4 => {
                b.list_encrypted = true;
                return Ok(());
            }
            // Fin de l'archive.
            5 => return Ok(()),
            _ => {}
        }
        if !skip(r, data_size, len)? {
            return Ok(());
        }
    }
    Ok(())
}
