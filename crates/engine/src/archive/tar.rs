//! TAR (ustar, GNU, pax), en clair ou compressé (gzip, xz, bzip2, zstd) : lu du début à la
//! fin, décompressé en mémoire, rien n'est écrit. Un fichier compressé qui ne contient pas
//! de TAR donne une seule entrée, dont la taille se compte en lisant le flux. Lecture
//! bornée par [`super::STREAM_TIME`].

use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom};
use std::time::Instant;

use super::{
    ArchiveError, Builder, Format, HEAD, Kind, LZMA_MEMORY_KB, RawEntry, STREAM_TIME, damaged,
    unix_seconds,
};

const BLOCK: usize = 512;
/// Champ pax ou nom long GNU au plus.
const MAX_META: u64 = 1 << 20;

/// Le bloc ressemble à un en-tête TAR : somme de contrôle juste (ustar, GNU ou ancien).
pub(crate) fn is_header(block: &[u8]) -> bool {
    block.len() >= BLOCK && block[..BLOCK].iter().any(|&b| b != 0) && checksum_ok(block)
}

fn checksum_ok(block: &[u8]) -> bool {
    let Some(stored) = octal(&block[148..156]) else {
        return false;
    };
    let sum: u64 = block[..BLOCK]
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                32
            } else {
                u64::from(b)
            }
        })
        .sum();
    sum == stored
}

/// Nombre octal (espaces et zéros de fin tolérés), ou binaire GNU (bit haut du premier
/// octet).
fn octal(field: &[u8]) -> Option<u64> {
    if field.first().is_some_and(|&b| b & 0x80 != 0) {
        let mut value = u64::from(field[0] & 0x7F);
        for &b in &field[1..] {
            value = value.checked_mul(256)?.checked_add(u64::from(b))?;
        }
        return Some(value);
    }
    let text: Vec<u8> = field
        .iter()
        .copied()
        .skip_while(|&b| b == b' ')
        .take_while(|&b| b != 0 && b != b' ')
        .collect();
    if text.is_empty() {
        return Some(0);
    }
    let text = std::str::from_utf8(&text).ok()?;
    u64::from_str_radix(text, 8).ok()
}

fn text(field: &[u8]) -> String {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

/// Source lue par le TAR : sauter des données se fait par position, ou en lisant.
pub(crate) trait Skip: Read {
    fn skip(&mut self, n: u64, deadline: Instant) -> Result<bool, ArchiveError> {
        let mut left = n;
        let mut buf = vec![0u8; 64 * 1024];
        while left > 0 {
            if Instant::now() > deadline {
                return Err(ArchiveError::Io(io::Error::from(io::ErrorKind::TimedOut)));
            }
            let want = usize::try_from(left.min(buf.len() as u64)).unwrap_or(buf.len());
            match self.read(&mut buf[..want])? {
                0 => return Ok(false),
                k => left -= k as u64,
            }
        }
        Ok(true)
    }
}

/// Fichier TAR en clair : les données se sautent par position.
pub(crate) struct Seekable<R>(pub R);

impl<R: Read> Read for Seekable<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl<R: Read + Seek> Skip for Seekable<R> {
    fn skip(&mut self, n: u64, _deadline: Instant) -> Result<bool, ArchiveError> {
        let here = self.0.stream_position()?;
        let end = self.0.seek(SeekFrom::End(0))?;
        match here.checked_add(n) {
            Some(next) if next <= end => {
                self.0.seek(SeekFrom::Start(next))?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}

/// Flux décompressé : les données se lisent pour être sautées.
pub(crate) struct Stream<R>(pub R);

impl<R: Read> Read for Stream<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl<R: Read> Skip for Stream<R> {}

/// Lit un bloc entier ; `None` à la fin du flux.
fn block<R: Read>(r: &mut R) -> Result<Option<[u8; BLOCK]>, ArchiveError> {
    let mut buf = [0u8; BLOCK];
    let mut got = 0;
    while got < BLOCK {
        match r.read(&mut buf[got..])? {
            0 if got == 0 => return Ok(None),
            0 => return Err(damaged("bloc TAR tronqué")),
            k => got += k,
        }
    }
    Ok(Some(buf))
}

pub(crate) fn padded(n: u64) -> u64 {
    n.div_ceil(BLOCK as u64) * BLOCK as u64
}

/// Lit les données d'un en-tête de métadonnées (nom long, pax), bornées.
fn meta<R: Read>(r: &mut R, size: u64) -> Result<Vec<u8>, ArchiveError> {
    if size > MAX_META {
        return Err(damaged("métadonnées TAR démesurées"));
    }
    let mut data = vec![0u8; usize::try_from(padded(size)).map_err(|_| damaged("taille"))?];
    r.read_exact(&mut data)
        .map_err(|_| damaged("TAR tronqué"))?;
    data.truncate(usize::try_from(size).map_err(|_| damaged("taille"))?);
    Ok(data)
}

/// Champs d'un en-tête pax (`longueur clé=valeur\n`).
fn pax(data: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut rest = data;
    while !rest.is_empty() {
        let Some(space) = rest.iter().position(|&b| b == b' ') else {
            break;
        };
        let Some(len) = std::str::from_utf8(&rest[..space])
            .ok()
            .and_then(|l| l.parse::<usize>().ok())
        else {
            break;
        };
        if len <= space + 1 || len > rest.len() {
            break;
        }
        let record = &rest[space + 1..len];
        let record = record.strip_suffix(b"\n").unwrap_or(record);
        if let Some(eq) = record.iter().position(|&b| b == b'=') {
            out.push((
                String::from_utf8_lossy(&record[..eq]).into_owned(),
                record[eq + 1..].to_vec(),
            ));
        }
        rest = &rest[len..];
    }
    out
}

/// Lit la liste d'un TAR. Temps dépassé : liste coupée.
pub(super) fn list<R: Skip>(
    r: &mut R,
    b: &mut Builder,
    deadline: Instant,
) -> Result<(), ArchiveError> {
    match list_inner(r, b, deadline) {
        Err(ArchiveError::Io(e)) if e.kind() == io::ErrorKind::TimedOut => {
            b.cut();
            Ok(())
        }
        other => other,
    }
}

fn list_inner<R: Skip>(r: &mut R, b: &mut Builder, deadline: Instant) -> Result<(), ArchiveError> {
    let mut walker = Walker::default();
    while let Some(h) = walker.next(r, deadline)? {
        let data = h.data;
        b.push(h.raw);
        if data > 0 && !r.skip(padded(data), deadline)? {
            return Ok(());
        }
    }
    Ok(())
}

/// Un en-tête d'entrée : ce que la liste montre, la sorte, et les octets de données qui
/// suivent (à lire ou sauter, puis le bourrage jusqu'au bloc : [`padded`]).
#[derive(Debug)]
pub(crate) struct Header {
    pub raw: RawEntry,
    /// Octet de sorte de l'en-tête (`0` fichier, `5` dossier, `2` lien…).
    pub kind: u8,
    /// Octets de données qui suivent l'en-tête.
    pub data: u64,
}

impl Header {
    /// Fichier ordinaire, dont les données sont le contenu.
    pub(crate) fn is_file(&self) -> bool {
        !self.raw.dir && !self.raw.link && matches!(self.kind, b'0' | 0 | b'7')
    }
}

/// Lecture des en-têtes un à un : les en-têtes de métadonnées (noms longs, pax) sont
/// rattachés à l'entrée suivante.
#[derive(Debug, Default)]
pub(crate) struct Walker {
    first_done: bool,
}

impl Walker {
    /// En-tête suivant, `None` à la fin de l'archive. Les données de l'entrée rendue
    /// restent à consommer par l'appelant avant l'appel suivant.
    pub(crate) fn next<R: Read>(
        &mut self,
        r: &mut R,
        deadline: Instant,
    ) -> Result<Option<Header>, ArchiveError> {
        let mut long_name: Option<String> = None;
        let mut long_link = false;
        let mut pax_path: Option<String> = None;
        let mut pax_size: Option<u64> = None;
        let mut pax_mtime: Option<i64> = None;
        loop {
            if Instant::now() > deadline {
                return Err(ArchiveError::Io(io::Error::from(io::ErrorKind::TimedOut)));
            }
            let Some(h) = block(r)? else {
                return Ok(None);
            };
            if h.iter().all(|&x| x == 0) {
                // Fin de l'archive (deux blocs nuls ; un seul suffit ici).
                return Ok(None);
            }
            if !checksum_ok(&h) {
                return Err(if self.first_done {
                    damaged("en-tête TAR (somme de contrôle)")
                } else {
                    ArchiveError::Unsupported("pas un TAR".into())
                });
            }
            self.first_done = true;
            let size = octal(&h[124..136]).ok_or_else(|| damaged("taille TAR"))?;
            let kind = h[156];
            match kind {
                // Nom long GNU, lien long GNU.
                b'L' => {
                    long_name = Some(text(&meta(r, size)?));
                    continue;
                }
                b'K' => {
                    meta(r, size)?;
                    long_link = true;
                    continue;
                }
                // En-tête pax de l'entrée suivante.
                b'x' => {
                    for (key, value) in pax(&meta(r, size)?) {
                        let value = String::from_utf8_lossy(&value).into_owned();
                        match key.as_str() {
                            "path" => pax_path = Some(value),
                            "size" => pax_size = value.parse().ok(),
                            "mtime" => {
                                pax_mtime = value
                                    .split('.')
                                    .next()
                                    .and_then(|s| s.parse::<i64>().ok())
                                    .and_then(unix_seconds);
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                // En-tête pax global, sans entrée.
                b'g' => {
                    meta(r, size)?;
                    continue;
                }
                _ => {}
            }
            let ustar = &h[257..262] == b"ustar";
            let mut name = text(&h[..100]);
            if ustar && h[345] != 0 && &h[257..263] == b"ustar\0" {
                let prefix = text(&h[345..500]);
                if !prefix.is_empty() {
                    name = format!("{prefix}/{name}");
                }
            }
            let name = pax_path.take().or(long_name.take()).unwrap_or(name);
            let size = pax_size.take().unwrap_or(size);
            let modified = pax_mtime
                .take()
                .or_else(|| octal(&h[136..148]).and_then(|t| unix_seconds(i64::try_from(t).ok()?)));
            let dir = kind == b'5' || (name.ends_with('/') && matches!(kind, b'0' | 0));
            let link = matches!(kind, b'1' | b'2') || std::mem::take(&mut long_link);
            // Liens, dossiers, périphériques : pas de données.
            let has_data = matches!(kind, b'0' | 0 | b'7' | b'S') || !kind.is_ascii_digit();
            return Ok(Some(Header {
                raw: RawEntry {
                    path: name,
                    dir,
                    size: (!dir && !link).then_some(if has_data { size } else { 0 }),
                    packed: None,
                    modified,
                    encrypted: false,
                    link,
                    local_time: false,
                },
                kind,
                data: if has_data { size } else { 0 },
            }));
        }
    }
}

/// Fichier compressé : TAR dedans, sinon une seule entrée.
pub(super) fn list_compressed<R: Read>(
    r: R,
    kind: Kind,
    name: &str,
    b: &mut Builder,
) -> Result<Format, ArchiveError> {
    let deadline = Instant::now() + STREAM_TIME;
    let mut r = BufReader::new(r);
    let (format, inner_name, mut stream): (Format, Option<String>, Box<dyn Read + '_>) = match kind
    {
        Kind::Gzip => {
            let original = gzip_name(r.fill_buf()?);
            (Format::Gzip, original, Box::new(Gzip::new(r)))
        }
        Kind::Xz => (
            Format::Xz,
            None,
            Box::new(lzma_rust2::XzReader::new_mem_limit(r, true, LZMA_MEMORY_KB)),
        ),
        Kind::Bzip2 => (
            Format::Bzip2,
            None,
            Box::new(bzip2::read::MultiBzDecoder::new(r)),
        ),
        Kind::Zstd => (Format::Zstd, None, Box::new(Zstd::new(r))),
        _ => return Err(ArchiveError::Unsupported("compression inconnue".into())),
    };
    // Premier bloc : un TAR dedans ?
    let mut head = Vec::with_capacity(HEAD);
    (&mut stream)
        .take(HEAD as u64)
        .read_to_end(&mut head)
        .map_err(|e| damaged(&format!("flux compressé illisible ({e})")))?;
    if is_header(&head) {
        let mut chained = Stream(io::Cursor::new(head).chain(stream));
        list(&mut chained, b, deadline).map_err(stream_error)?;
        return Ok(Format::Tar);
    }
    // Un seul fichier : sa taille se compte en lisant le flux.
    let mut size = head.len() as u64;
    let mut buf = vec![0u8; 64 * 1024];
    let mut complete = true;
    loop {
        if Instant::now() > deadline {
            complete = false;
            break;
        }
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(k) => size += k as u64,
            Err(e) => return Err(damaged(&format!("flux compressé illisible ({e})"))),
        }
    }
    b.push(RawEntry {
        path: inner_name.unwrap_or_else(|| strip_extension(name)),
        size: complete.then_some(size),
        ..RawEntry::default()
    });
    if !complete {
        b.cut();
    }
    Ok(format)
}

/// Nom d'origine d'un fichier gzip (champ `FNAME`), s'il est dans les premiers octets.
pub(crate) fn gzip_name(head: &[u8]) -> Option<String> {
    let flags = *head.get(3)?;
    if flags & 0x08 == 0 {
        return None;
    }
    let mut at = 10usize;
    if flags & 0x04 != 0 {
        let extra = usize::from(u16::from_le_bytes([*head.get(10)?, *head.get(11)?]));
        at = 12 + extra;
    }
    let rest = head.get(at..)?;
    let end = rest.iter().position(|&b| b == 0)?;
    // Latin-1, d'après la description du format.
    let name: String = rest[..end].iter().map(|&b| char::from(b)).collect();
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_owned();
    (!name.is_empty()).then_some(name)
}

fn stream_error(e: ArchiveError) -> ArchiveError {
    match e {
        ArchiveError::Io(e) if e.kind() != io::ErrorKind::TimedOut => {
            damaged(&format!("flux compressé illisible ({e})"))
        }
        other => other,
    }
}

/// Nom d'un fichier compressé sans son extension (`notes.txt.gz` → `notes.txt`).
pub(crate) fn strip_extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_owned(),
        _ => name.to_owned(),
    }
}

/// Plusieurs membres gzip à la suite (comme `gzip -c a b`). Après un membre complet (contrôlé
/// par son CRC et sa taille), seul ce qui commence comme un membre (`1f 8b`) se décode ; le
/// reste est ignoré, comme le font gzip et 7-Zip : l'image d'OpenWrt finit par un bloc de
/// métadonnées après le flux (essai réel du lot 6, 2026-12-23). Le premier membre, lui, doit
/// être un gzip valide.
pub(crate) struct Gzip<R: BufRead> {
    inner: Option<R>,
    member: Option<flate2::bufread::GzDecoder<R>>,
    first: bool,
}

impl<R: BufRead> Gzip<R> {
    pub(crate) fn new(inner: R) -> Self {
        Gzip {
            inner: Some(inner),
            member: None,
            first: true,
        }
    }
}

impl<R: BufRead> Read for Gzip<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if let Some(member) = &mut self.member {
                let n = member.read(buf)?;
                if n > 0 || buf.is_empty() {
                    return Ok(n);
                }
                let member = self.member.take().expect("membre");
                self.inner = Some(member.into_inner());
            }
            let Some(mut inner) = self.inner.take() else {
                return Ok(0);
            };
            let head = inner.fill_buf()?;
            if !self.first && !head.starts_with(&[0x1f, 0x8b]) {
                // Fin du flux, ou données ajoutées après lui : ignorées.
                return Ok(0);
            }
            self.first = false;
            self.member = Some(flate2::bufread::GzDecoder::new(inner));
        }
    }
}

/// Plusieurs trames zstd à la suite (comme `zstd -c a b`).
pub(crate) struct Zstd<R: BufRead> {
    inner: Option<R>,
    frame: Option<ruzstd::decoding::StreamingDecoder<R, ruzstd::decoding::FrameDecoder>>,
}

impl<R: BufRead> Zstd<R> {
    pub(crate) fn new(inner: R) -> Self {
        Zstd {
            inner: Some(inner),
            frame: None,
        }
    }
}

impl<R: BufRead> Read for Zstd<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            if let Some(frame) = &mut self.frame {
                let n = frame.read(buf)?;
                if n > 0 || buf.is_empty() {
                    return Ok(n);
                }
                let frame = self.frame.take().expect("trame");
                self.inner = Some(frame.into_inner());
            }
            let Some(mut inner) = self.inner.take() else {
                return Ok(0);
            };
            if inner.fill_buf()?.is_empty() {
                return Ok(0);
            }
            let frame = ruzstd::decoding::StreamingDecoder::new(inner)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
            self.frame = Some(frame);
        }
    }
}
