//! ZIP (ZIP64 compris) : fin du répertoire central cherchée dans la fin du fichier, puis
//! répertoire central lu d'un bloc ; aucune donnée de fichier n'est lue. Le répertoire
//! est pris juste avant la fin du répertoire (ou l'enregistrement ZIP64) : un ZIP
//! précédé d'un programme (auto-extractible) se lit donc aussi.

use super::{ArchiveError, Builder, Cursor, RawEntry, damaged, dos_time, filetime, unix_seconds};

/// Fin du fichier lue pour chercher la fin du répertoire (22 octets, un commentaire de
/// 64 Kio au plus, le localisateur et l'enregistrement ZIP64).
pub(crate) const TAIL: u64 = 128 * 1024;
/// Taille de l'enregistrement ZIP64 de fin, sans données d'extension.
pub(crate) const ZIP64_RECORD: u64 = 56;

const END: u32 = 0x0605_4b50;
const LOCATOR: u32 = 0x0706_4b50;
const END64: u32 = 0x0606_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END_LEN: usize = 22;
const LOCATOR_LEN: usize = 20;

/// Place du répertoire central.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Directory {
    pub start: u64,
    pub len: u64,
    /// Nombre d'entrées annoncé.
    pub entries: u64,
    /// Volume d'une archive en plusieurs volumes.
    pub multi: bool,
    /// Position du répertoire que l'archive annonce : les positions des en-têtes locaux
    /// sont comptées depuis le début de l'archive, que précède parfois un programme
    /// (auto-extractible). Décalage : `start - declared`.
    pub declared: u64,
}

impl Directory {
    /// Octets avant le début de l'archive (programme d'un auto-extractible), à ajouter aux
    /// positions des en-têtes locaux.
    pub(crate) fn shift(&self) -> u64 {
        self.start.saturating_sub(self.declared)
    }
}

/// Ce que donne la fin du fichier.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum End {
    Ready(Directory),
    /// Enregistrement ZIP64 hors de la fin lue : à lire à cette position.
    Zip64(u64),
}

fn le32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn le16(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

/// Cherche la fin du répertoire dans `tail` (qui commence à `tail_at` d'un fichier de
/// `len` octets) ; la dernière dont le commentaire finit le fichier, sinon la dernière
/// qui tient.
pub(crate) fn find_end(tail: &[u8], tail_at: u64, len: u64) -> Result<End, ArchiveError> {
    if tail.len() < END_LEN {
        return Err(ArchiveError::Unsupported("pas de répertoire ZIP".into()));
    }
    let candidates = (0..=tail.len() - END_LEN)
        .rev()
        .filter(|&p| le32(tail, p) == END)
        .filter(|&p| p + END_LEN + usize::from(le16(tail, p + 20)) <= tail.len());
    let mut best = None;
    for p in candidates {
        let exact = p + END_LEN + usize::from(le16(tail, p + 20)) == tail.len();
        if exact {
            best = Some(p);
            break;
        }
        best.get_or_insert(p);
    }
    let Some(p) = best else {
        return Err(ArchiveError::Unsupported("pas de répertoire ZIP".into()));
    };
    let disk = le16(tail, p + 4);
    let cd_disk = le16(tail, p + 6);
    let on_disk = le16(tail, p + 8);
    let total = le16(tail, p + 10);
    let cd_len = le32(tail, p + 12);
    let cd_offset = le32(tail, p + 16);
    let multi = disk != 0 || cd_disk != 0 || on_disk != total;
    let end_at = tail_at + p as u64;
    let wants64 = total == u16::MAX || cd_len == u32::MAX || cd_offset == u32::MAX;
    if p >= LOCATOR_LEN && le32(tail, p - LOCATOR_LEN) == LOCATOR {
        let l = p - LOCATOR_LEN;
        let record_at = u64::from_le_bytes(tail[l + 8..l + 16].try_into().expect("8 octets"));
        let disks = le32(tail, l + 16);
        // Enregistrement juste avant le localisateur (le cas courant) : déjà lu.
        if let Some(r) = l.checked_sub(ZIP64_RECORD as usize)
            && le32(tail, r) == END64
        {
            let mut dir = zip64_directory(&tail[r..l], tail_at + r as u64)?;
            dir.multi |= multi || disks > 1;
            return Ok(End::Ready(dir));
        }
        if record_at.checked_add(ZIP64_RECORD).is_none_or(|e| e > len) {
            return Err(damaged("enregistrement ZIP64 hors du fichier"));
        }
        return Ok(End::Zip64(record_at));
    }
    if wants64 {
        return Err(damaged("localisateur ZIP64 manquant"));
    }
    let start = end_at
        .checked_sub(u64::from(cd_len))
        .ok_or_else(|| damaged("répertoire central plus grand que le fichier"))?;
    if multi && cd_disk != disk {
        return Err(ArchiveError::Unsupported(
            "volume d'une archive ZIP en plusieurs volumes, sans le répertoire".into(),
        ));
    }
    Ok(End::Ready(Directory {
        start,
        len: u64::from(cd_len),
        entries: u64::from(total),
        multi,
        declared: u64::from(cd_offset),
    }))
}

/// Répertoire décrit par l'enregistrement ZIP64 de fin, lu à `at`.
pub(crate) fn zip64_directory(record: &[u8], at: u64) -> Result<Directory, ArchiveError> {
    let mut c = Cursor::new(record);
    if c.u32()? != END64 {
        return Err(damaged("enregistrement ZIP64 introuvable"));
    }
    let _size = c.u64()?;
    let _made_by = c.u16()?;
    let _needed = c.u16()?;
    let disk = c.u32()?;
    let cd_disk = c.u32()?;
    let on_disk = c.u64()?;
    let total = c.u64()?;
    let cd_len = c.u64()?;
    let cd_offset = c.u64()?;
    let multi = disk != 0 || cd_disk != 0 || on_disk != total;
    if multi && cd_disk != disk {
        return Err(ArchiveError::Unsupported(
            "volume d'une archive ZIP en plusieurs volumes, sans le répertoire".into(),
        ));
    }
    let start = at
        .checked_sub(cd_len)
        .ok_or_else(|| damaged("répertoire central plus grand que le fichier"))?;
    Ok(Directory {
        start,
        len: cd_len,
        entries: total,
        multi,
        declared: cd_offset,
    })
}

/// Une entrée du répertoire central, avec ce qu'il faut pour en lire les données.
#[derive(Debug)]
pub(crate) struct CentralEntry {
    pub raw: RawEntry,
    pub flags: u16,
    pub method: u16,
    pub crc: u32,
    /// Heure MS-DOS brute : valeur de contrôle de ZipCrypto quand le CRC suit les données.
    pub dos_time: u16,
    /// Champ `0x9901` d'un fichier chiffré par AES de WinZip.
    pub aes: Option<super::crypto::WinZipAes>,
    /// Position de l'en-tête local, comptée depuis le début de l'archive (voir
    /// [`Directory::shift`]).
    pub local_at: u64,
}

/// Lit les entrées du répertoire central `cd` (au plus `announced`, et pas au-delà de ses
/// octets).
pub(super) fn read_directory(
    cd: &[u8],
    announced: u64,
    b: &mut Builder,
) -> Result<(), ArchiveError> {
    for_each_entry(cd, announced, |e| {
        b.push(e.raw);
        Ok(())
    })
}

/// Chaque entrée du répertoire central `cd`, dans l'ordre (au plus `announced`).
pub(crate) fn for_each_entry(
    cd: &[u8],
    announced: u64,
    mut each: impl FnMut(CentralEntry) -> Result<(), ArchiveError>,
) -> Result<(), ArchiveError> {
    let mut c = Cursor::new(cd);
    let mut read = 0u64;
    while c.left() >= 4 && read < announced {
        if c.u32()? != CENTRAL {
            return Err(damaged("entrée du répertoire central attendue"));
        }
        let made_by = c.u16()?;
        let _needed = c.u16()?;
        let flags = c.u16()?;
        let method = c.u16()?;
        let time = c.u16()?;
        let date = c.u16()?;
        let crc = c.u32()?;
        let mut packed = u64::from(c.u32()?);
        let mut size = u64::from(c.u32()?);
        let name_len = c.u16()?;
        let extra_len = c.u16()?;
        let comment_len = c.u16()?;
        let _disk = c.u16()?;
        let _internal = c.u16()?;
        let external = c.u32()?;
        let mut local_at = u64::from(c.u32()?);
        let raw_name = c.take(u64::from(name_len))?;
        let extra = c.take(u64::from(extra_len))?;
        c.take(u64::from(comment_len))?;

        let mut name = if flags & 0x0800 != 0 {
            String::from_utf8_lossy(raw_name).into_owned()
        } else {
            cp437(raw_name)
        };
        let mut modified = dos_time(date, time);
        let mut local_time = modified.is_some();
        let mut aes = None;
        // Champs d'extension : ZIP64, nom Unicode, dates précises.
        let mut e = Cursor::new(extra);
        while e.left() >= 4 {
            let id = e.u16()?;
            let size_field = e.u16()?;
            let Ok(data) = e.take(u64::from(size_field)) else {
                break;
            };
            let mut d = Cursor::new(data);
            match id {
                // Dans cet ordre, seulement les champs saturés de l'entrée.
                0x0001 => {
                    if size == u64::from(u32::MAX) {
                        size = d.u64()?;
                    }
                    if packed == u64::from(u32::MAX) {
                        packed = d.u64()?;
                    }
                    if local_at == u64::from(u32::MAX) {
                        local_at = d.u64()?;
                    }
                }
                0x9901 => aes = super::crypto::WinZipAes::parse(data),
                0x7075 if d.u8()? == 1 => {
                    let _crc = d.u32()?;
                    name = String::from_utf8_lossy(&data[5..]).into_owned();
                }
                0x5455 => {
                    if d.u8()? & 1 != 0
                        && let Ok(t) = d.u32()
                    {
                        modified = unix_seconds(i64::from(t));
                        local_time = false;
                    }
                }
                0x000A => {
                    let _reserved = d.u32()?;
                    while d.left() >= 4 {
                        let tag = d.u16()?;
                        let n = d.u16()?;
                        let mut t = Cursor::new(d.take(u64::from(n))?);
                        if tag == 1
                            && let Some(ntfs) = filetime(t.u64()?)
                        {
                            modified = Some(ntfs);
                            local_time = false;
                        }
                    }
                }
                _ => {}
            }
        }
        let host = made_by >> 8;
        let mode = external >> 16;
        let unix = matches!(host, 3 | 19);
        let dir = name.ends_with('/')
            || name.ends_with('\\')
            || (host == 0 && external & 0x10 != 0)
            || (unix && mode & 0o170_000 == 0o040_000);
        let link = unix && mode & 0o170_000 == 0o120_000;
        each(CentralEntry {
            raw: RawEntry {
                path: name,
                dir,
                size: Some(size),
                packed: Some(packed),
                modified,
                encrypted: flags & 1 != 0,
                link,
                local_time,
            },
            flags,
            method,
            crc,
            dos_time: time,
            aes,
            local_at,
        })?;
        read += 1;
    }
    if read < announced && read == 0 {
        return Err(damaged("répertoire central vide"));
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn cp437_for_tests(bytes: &[u8]) -> String {
    cp437(bytes)
}

/// Page de code 437 (noms ZIP sans le drapeau UTF-8, noms RAR 4 de MS-DOS et Windows).
pub(crate) fn cp437(bytes: &[u8]) -> String {
    const HIGH: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{A0}";
    let high: Vec<char> = HIGH.chars().collect();
    bytes
        .iter()
        .map(|&b| {
            if b < 0x80 {
                char::from(b)
            } else {
                high[usize::from(b - 0x80)]
            }
        })
        .collect()
}
