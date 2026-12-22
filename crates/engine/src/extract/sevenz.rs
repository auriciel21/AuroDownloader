//! Extraction d'un 7z : l'en-tête de fin donne les blocs (« folders ») et les fichiers ;
//! chaque bloc se décode d'un bout à l'autre, une seule fois, et ses fichiers s'y suivent
//! dans l'ordre (archive « solide » ou non). Chaque fichier est contrôlé par son CRC, et
//! le bloc entier par le sien.
//!
//! Codeurs : Copy, LZMA, LZMA2, Deflate, BZip2, filtres BCJ (x86, ARM, ARM64, ARM Thumb,
//! PowerPC, SPARC, IA-64, RISC-V), BCJ2 (quatre entrées), Delta, et AES-256 avec le mot de
//! passe de l'extraction (SPEC §7.28, lot 2). Un bloc chiffré sans mot de passe, ou à un
//! autre codeur (PPMd, Deflate64…), voit ses fichiers sautés et comptés. AES de 7z n'a pas
//! de code d'authentification : dans un bloc chiffré, des données illisibles ou un CRC faux
//! donnent [`ArchiveError::BadPassword`] (« mot de passe faux ou fichier abîmé ») ; le mot
//! de passe a été vérifié avant l'écriture sur le premier fichier chiffré ([`verify`]).

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use super::{ExtractError, Sink, VERIFY_BYTES, bad_password_if_damaged, damaged, read_failed};
use crate::archive::crypto::{self, CbcReader, SevenZKeys};
use crate::archive::sevenz::{self, Folder, Header, Item, Streams};
use crate::archive::{ArchiveError, HEAD, LZMA_MEMORY_KB, Password, read_at};

/// En-tête décompressé au plus (comme la liste d'un fichier de la machine).
const MAX_HEADER: u64 = 64 << 20;
/// Codeurs d'un bloc au plus : 7-Zip n'en écrit jamais plus de quatre.
const MAX_CODERS: usize = 8;
/// Tampon de lecture de chaque flux compressé.
const PACK_BUFFER: usize = 64 * 1024;

const DEFLATE: &[u8] = &[0x04, 0x01, 0x08];
const BZIP2: &[u8] = &[0x04, 0x02, 0x02];
const DELTA: &[u8] = &[0x03];
const BCJ_X86: &[u8] = &[0x03, 0x03, 0x01, 0x03];
const BCJ2: &[u8] = &[0x03, 0x03, 0x01, 0x1B];
const BCJ_PPC: &[u8] = &[0x03, 0x03, 0x02, 0x05];
const BCJ_IA64: &[u8] = &[0x03, 0x03, 0x04, 0x01];
const BCJ_ARM: &[u8] = &[0x03, 0x03, 0x05, 0x01];
const BCJ_ARMT: &[u8] = &[0x03, 0x03, 0x07, 0x01];
const BCJ_SPARC: &[u8] = &[0x03, 0x03, 0x08, 0x05];
const BCJ_ARM64: &[u8] = &[0x0A];
const BCJ_RISCV: &[u8] = &[0x0B];

/// Pourquoi les fichiers d'un bloc ne s'extraient pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Skip {
    Encrypted,
    Method,
}

/// En-tête lu (et déchiffré avec `keys`) du 7z `path`, et ses flux compressés.
fn open<'a>(
    path: &'a Path,
    keys: Option<&mut SevenZKeys>,
) -> Result<(Header, Packs<'a>), ExtractError> {
    let file = File::open(path).map_err(|e| read_failed(ArchiveError::Io(e)))?;
    let len = file
        .metadata()
        .map_err(|e| read_failed(ArchiveError::Io(e)))?
        .len();
    let mut r = BufReader::new(file);
    let head = read_at(&mut r, 0, len.min(HEAD as u64)).map_err(read_failed)?;
    let Some(bytes) = sevenz::load(&mut r, &head, len, MAX_HEADER, keys)? else {
        return Err(ExtractError::PasswordNeeded);
    };
    drop(r);
    let header = sevenz::parse_header(&bytes)?;
    drop(bytes);
    let packs = Packs::new(path, len, &header.streams)?;
    check_sizes(&header.streams)?;
    Ok((header, packs))
}

/// Extrait tous les fichiers du 7z `path` dans `sink`.
pub(super) fn extract(path: &Path, sink: &mut Sink<'_>) -> Result<(), ExtractError> {
    let mut keys = sink.opts.password.as_ref().map(SevenZKeys::new);
    let (header, packs) = open(path, keys.as_mut())?;
    let streams = &header.streams;
    let mut stream = 0usize;
    let mut current: Option<Block> = None;
    for item in &header.items {
        sink.entry()?;
        if !item.has_stream {
            empty_item(item, sink)?;
            continue;
        }
        let k = stream;
        stream += 1;
        let folder = *streams
            .folder_of
            .get(k)
            .ok_or_else(|| damaged("fichier sans flux"))?;
        let size = streams.sizes[k];
        let crc = streams.crcs.get(k).copied().flatten();
        // Dans un bloc chiffré, une erreur de lecture peut venir du mot de passe.
        let encrypted = streams.folders[folder].encrypted();
        let wrong = |e: ExtractError| {
            if encrypted {
                bad_password_if_damaged(e)
            } else {
                e
            }
        };
        if current.as_ref().is_none_or(|b| b.folder != folder) {
            if let Some(done) = current.take() {
                done.close()?;
            }
            current = Some(Block::open(&packs, streams, folder, keys.as_mut()).map_err(wrong)?);
        }
        let block = current.as_mut().expect("bloc ouvert");
        let reader = match &mut block.reader {
            Err(Skip::Encrypted) => {
                sink.report.skipped_encrypted += 1;
                continue;
            }
            Err(Skip::Method) => {
                sink.report.skipped_method += 1;
                continue;
            }
            Ok(reader) => reader,
        };
        let mut data = reader.by_ref().take(size);
        match sink.judge(&item.raw) {
            Some(components) if !components.is_empty() && !item.raw.dir => {
                sink.write_file(&item.raw, &components, &mut data, Some(size), crc)
                    .map_err(wrong)?;
            }
            _ => pass_over(&mut data, size, sink).map_err(wrong)?,
        }
    }
    if stream != streams.sizes.len() {
        return Err(damaged("fichiers et flux 7z en nombres différents"));
    }
    if let Some(done) = current {
        done.close()?;
    }
    Ok(())
}

/// Vérifie `password` sur le premier fichier d'un bloc chiffré, sans rien écrire : son
/// début décodé ([`VERIFY_BYTES`] au plus), son CRC s'il tient dedans (voir
/// [`super::verify_password`]). Une liste chiffrée l'a déjà été en se déchiffrant.
pub(super) fn verify(path: &Path, password: &Password) -> Result<(), ExtractError> {
    let mut keys = SevenZKeys::new(password);
    let (header, packs) = open(path, Some(&mut keys))?;
    let streams = &header.streams;
    let first = streams
        .folder_of
        .iter()
        .position(|&f| streams.folders.get(f).is_some_and(Folder::encrypted));
    let Some(k) = first else {
        return Ok(());
    };
    let folder = streams.folder_of[k];
    // Le premier fichier du bloc : celui qui le commence.
    let k = streams
        .folder_of
        .iter()
        .position(|&f| f == folder)
        .unwrap_or(k);
    let size = streams.sizes[k];
    let crc = streams.crcs.get(k).copied().flatten();
    let mut check = || -> Result<(), ExtractError> {
        let block = Block::open(&packs, streams, folder, Some(&mut keys))?;
        let Ok(mut reader) = block.reader else {
            // Bloc qui ne se décode pas ici (codeur inconnu) : rien à vérifier.
            return Ok(());
        };
        let want = size.min(VERIFY_BYTES);
        let mut hasher = flate2::Crc::new();
        let mut buf = vec![0u8; super::CHUNK];
        let mut limited = reader.by_ref().take(want);
        let mut done = 0u64;
        loop {
            match limited.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    hasher.update(&buf[..n]);
                    done += n as u64;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(damaged(format!("données illisibles : {e}"))),
            }
        }
        if done != want {
            return Err(damaged("fichier plus court qu'annoncé"));
        }
        if want == size && crc.is_some_and(|c| c != hasher.sum()) {
            return Err(damaged("CRC différent"));
        }
        Ok(())
    };
    check().map_err(bad_password_if_damaged)
}

/// Dossier ou fichier vide.
fn empty_item(item: &Item, sink: &mut Sink<'_>) -> Result<(), ExtractError> {
    let Some(components) = sink.judge(&item.raw) else {
        return Ok(());
    };
    if components.is_empty() {
        return Ok(());
    }
    if item.raw.dir {
        sink.dir(&components)?;
    } else {
        sink.write_file(&item.raw, &components, &mut io::empty(), Some(0), None)?;
    }
    Ok(())
}

/// Lit sans l'écrire le contenu d'un fichier qui ne s'extrait pas (chemin dangereux,
/// lien) : le suivant est derrière lui dans le bloc.
fn pass_over(data: &mut dyn Read, size: u64, sink: &Sink<'_>) -> Result<(), ExtractError> {
    let mut buf = vec![0u8; super::CHUNK];
    let mut done = 0u64;
    loop {
        sink.check_cancel()?;
        match data.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => done += n as u64,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(damaged(format!("données illisibles : {e}"))),
        }
    }
    if done != size {
        return Err(damaged("fichier plus court qu'annoncé"));
    }
    Ok(())
}

/// Les fichiers d'un bloc remplissent exactement sa sortie.
fn check_sizes(streams: &Streams) -> Result<(), ExtractError> {
    // Somme des fichiers de chaque bloc, `None` pour un bloc sans fichier.
    let mut sums: Vec<Option<u64>> = vec![None; streams.folders.len()];
    for (&f, &size) in streams.folder_of.iter().zip(&streams.sizes) {
        let sum = sums.get_mut(f).ok_or_else(|| damaged("bloc 7z inconnu"))?;
        *sum = Some(
            sum.unwrap_or(0)
                .checked_add(size)
                .ok_or_else(|| damaged("tailles des fichiers 7z"))?,
        );
    }
    for (sum, f) in sums.iter().zip(&streams.folders) {
        if sum.is_some_and(|s| s != f.unpack_size()) {
            return Err(damaged(
                "tailles des fichiers 7z et de leur bloc différentes",
            ));
        }
    }
    Ok(())
}

/// Flux compressés du fichier : place et taille de chacun, premier flux de chaque bloc.
struct Packs<'a> {
    path: &'a Path,
    at: Vec<(u64, u64)>,
    first: Vec<usize>,
}

impl<'a> Packs<'a> {
    fn new(path: &'a Path, len: u64, streams: &Streams) -> Result<Self, ExtractError> {
        let mut at = Vec::with_capacity(streams.pack_sizes.len());
        let mut pos = sevenz::START_LEN
            .checked_add(streams.pack_pos)
            .ok_or_else(|| damaged("place des flux 7z"))?;
        for &size in &streams.pack_sizes {
            let end = pos
                .checked_add(size)
                .filter(|&end| end <= len)
                .ok_or_else(|| damaged("flux 7z hors du fichier"))?;
            at.push((pos, size));
            pos = end;
        }
        let mut first = Vec::with_capacity(streams.folders.len());
        let mut next = 0usize;
        for f in &streams.folders {
            first.push(next);
            next = usize::try_from(f.packed_streams)
                .ok()
                .and_then(|n| next.checked_add(n))
                .filter(|&n| n <= at.len())
                .ok_or_else(|| damaged("flux compressés des blocs 7z"))?;
        }
        Ok(Packs { path, at, first })
    }

    /// Le flux compressé `index` du fichier, lu par un accès à lui.
    fn open(&self, index: usize) -> Result<Box<dyn Read>, ExtractError> {
        let &(at, size) = self
            .at
            .get(index)
            .ok_or_else(|| damaged("flux 7z inconnu"))?;
        let mut file = File::open(self.path).map_err(|e| read_failed(ArchiveError::Io(e)))?;
        file.seek(SeekFrom::Start(at))
            .map_err(|e| read_failed(ArchiveError::Io(e)))?;
        Ok(Box::new(
            BufReader::with_capacity(PACK_BUFFER, file).take(size),
        ))
    }
}

/// Un bloc en cours de lecture.
struct Block {
    folder: usize,
    /// Sortie du bloc, CRC compté au fil de la lecture ; ou la raison de le sauter.
    reader: Result<Counted, Skip>,
    size: u64,
    crc: Option<u32>,
}

/// Lecteur qui compte les octets rendus et leur CRC (`flate2::Crc` compte sur 32 bits).
struct Counted {
    inner: Box<dyn Read>,
    crc: flate2::Crc,
    amount: u64,
}

impl Read for Counted {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.crc.update(&buf[..n]);
        self.amount += n as u64;
        Ok(n)
    }
}

impl Block {
    fn open(
        packs: &Packs<'_>,
        streams: &Streams,
        folder: usize,
        keys: Option<&mut SevenZKeys>,
    ) -> Result<Self, ExtractError> {
        let f = &streams.folders[folder];
        let reader = match judge(f, keys.is_some()) {
            Err(skip) => Err(skip),
            Ok(()) => Ok(Counted {
                inner: Chain::new(packs, folder, f, keys).build()?,
                crc: flate2::Crc::new(),
                amount: 0,
            }),
        };
        Ok(Block {
            folder,
            reader,
            size: f.unpack_size(),
            crc: f.crc,
        })
    }

    /// Le bloc est fini : toute sa sortie lue, et son CRC juste.
    fn close(self) -> Result<(), ExtractError> {
        let Ok(reader) = self.reader else {
            return Ok(());
        };
        if reader.amount != self.size {
            return Err(damaged("bloc 7z lu en partie"));
        }
        if self.crc.is_some_and(|want| want != reader.crc.sum()) {
            return Err(damaged("CRC d'un bloc 7z différent"));
        }
        Ok(())
    }
}

/// Le bloc se décode-t-il ? Chiffré sans mot de passe (`keys`), codeur inconnu,
/// dictionnaire trop grand : non.
fn judge(f: &Folder, keys: bool) -> Result<(), Skip> {
    if f.encrypted() && !keys {
        return Err(Skip::Encrypted);
    }
    if f.coders.is_empty() || f.coders.len() > MAX_CODERS {
        return Err(Skip::Method);
    }
    for (k, c) in f.coders.iter().enumerate() {
        if c.outs != 1 {
            return Err(Skip::Method);
        }
        let size = f.unpack_sizes.get(k).copied().unwrap_or(0);
        let fits = match c.id.as_slice() {
            BCJ2 => c.ins == 4,
            _ if c.ins != 1 => false,
            crypto::SEVENZ_AES => keys,
            sevenz::LZMA => lzma_dict(c.props.as_slice(), size).is_some_and(|(props, dict)| {
                lzma_rust2::lzma_get_memory_usage_by_props(dict, props)
                    .is_ok_and(|kb| kb <= LZMA_MEMORY_KB)
            }),
            sevenz::LZMA2 => lzma2_dict(c.props.as_slice(), size)
                .is_some_and(|dict| lzma_rust2::lzma2_get_memory_usage(dict) <= LZMA_MEMORY_KB),
            DELTA => c.props.len() == 1,
            sevenz::COPY
            | DEFLATE
            | BZIP2
            | BCJ_X86
            | BCJ_PPC
            | BCJ_IA64
            | BCJ_ARM
            | BCJ_ARMT
            | BCJ_SPARC
            | BCJ_ARM64
            | BCJ_RISCV => true,
            _ => false,
        };
        if !fits {
            return Err(Skip::Method);
        }
    }
    Ok(())
}

/// Un dictionnaire plus grand que la sortie ne sert à rien : borné par elle.
fn clamp(dict: u32, size: u64) -> u32 {
    dict.min(u32::try_from(size.max(4096)).unwrap_or(u32::MAX))
}

/// Propriétés et dictionnaire d'un codeur LZMA.
fn lzma_dict(props: &[u8], size: u64) -> Option<(u8, u32)> {
    let p: &[u8; 5] = props.get(..5)?.try_into().ok()?;
    let dict = u32::from_le_bytes([p[1], p[2], p[3], p[4]]);
    Some((p[0], clamp(dict, size)))
}

/// Dictionnaire d'un codeur LZMA2.
fn lzma2_dict(props: &[u8], size: u64) -> Option<u32> {
    let p = *props.first()?;
    if p > 40 {
        return None;
    }
    let dict = if p == 40 {
        u32::MAX
    } else {
        (2 | u32::from(p & 1)) << (p / 2 + 11)
    };
    Some(clamp(dict, size))
}

/// Position de départ d'un filtre BCJ (propriété facultative de 4 octets).
fn start_pos(props: &[u8]) -> usize {
    match props.get(..4) {
        Some(p) => u32::from_le_bytes([p[0], p[1], p[2], p[3]]) as usize,
        None => 0,
    }
}

/// Assemblage des codeurs d'un bloc : chaque entrée lit un flux compressé ou la sortie
/// d'un autre codeur, chacun une seule fois.
struct Chain<'p, 'f, 'k> {
    packs: &'p Packs<'p>,
    folder: usize,
    f: &'f Folder,
    /// Clés AES de l'archive, avec le mot de passe.
    keys: Option<&'k mut SevenZKeys>,
    /// Première entrée de chaque codeur, dans la numérotation du bloc.
    first_in: Vec<u64>,
    used_coders: Vec<bool>,
    used_packs: Vec<bool>,
}

impl<'p, 'f, 'k> Chain<'p, 'f, 'k> {
    fn new(
        packs: &'p Packs<'p>,
        folder: usize,
        f: &'f Folder,
        keys: Option<&'k mut SevenZKeys>,
    ) -> Self {
        let mut first_in = Vec::with_capacity(f.coders.len());
        let mut next = 0u64;
        for c in &f.coders {
            first_in.push(next);
            next += c.ins;
        }
        Chain {
            packs,
            folder,
            f,
            keys,
            first_in,
            used_coders: vec![false; f.coders.len()],
            used_packs: vec![false; f.packed.len()],
        }
    }

    /// Sortie du bloc : celle d'aucune liaison (un codeur, une sortie : numéro du codeur).
    fn build(mut self) -> Result<Box<dyn Read>, ExtractError> {
        let mut outs =
            (0..self.f.coders.len() as u64).filter(|o| !self.f.binds.iter().any(|b| b.1 == *o));
        let (Some(main), None) = (outs.next(), outs.next()) else {
            return Err(damaged("sortie d'un bloc 7z"));
        };
        self.coder(main)
    }

    /// Sortie du codeur `k`.
    fn coder(&mut self, k: u64) -> Result<Box<dyn Read>, ExtractError> {
        let index = usize::try_from(k).map_err(|_| damaged("codeur 7z"))?;
        let used = self
            .used_coders
            .get_mut(index)
            .ok_or_else(|| damaged("codeur 7z inconnu"))?;
        if std::mem::replace(used, true) {
            return Err(damaged("codeur 7z lu deux fois"));
        }
        let c = &self.f.coders[index];
        let first = self.first_in[index];
        let mut inputs = Vec::with_capacity(4);
        for i in first..first + c.ins {
            inputs.push(self.input(i)?);
        }
        let size = self.f.unpack_sizes.get(index).copied().unwrap_or(0);
        let props = c.props.as_slice();
        let bad = |e: io::Error| damaged(format!("codeur 7z : {e}"));
        let reader: Box<dyn Read> = match c.id.as_slice() {
            BCJ2 => {
                Box::new(lzma_rust2::filter::bcj2::Bcj2Reader::try_new(inputs, size).map_err(bad)?)
            }
            id => {
                let input = inputs
                    .pop()
                    .ok_or_else(|| damaged("codeur 7z sans entrée"))?;
                match id {
                    sevenz::COPY => input,
                    crypto::SEVENZ_AES => {
                        let keys = self
                            .keys
                            .as_deref_mut()
                            .ok_or_else(|| damaged("bloc chiffré sans mot de passe"))?;
                        Box::new(CbcReader::new(input, keys.decryptor(props)?))
                    }
                    sevenz::LZMA => {
                        let (p, dict) = lzma_dict(props, size).ok_or_else(|| damaged("LZMA"))?;
                        Box::new(
                            lzma_rust2::LzmaReader::new_with_props(input, size, p, dict, None)
                                .map_err(bad)?,
                        )
                    }
                    sevenz::LZMA2 => {
                        let dict = lzma2_dict(props, size).ok_or_else(|| damaged("LZMA2"))?;
                        Box::new(
                            lzma_rust2::Lzma2Reader::new_mem_limit(
                                input,
                                dict,
                                LZMA_MEMORY_KB,
                                None,
                            )
                            .map_err(bad)?,
                        )
                    }
                    DEFLATE => Box::new(flate2::read::DeflateDecoder::new(input)),
                    BZIP2 => Box::new(bzip2::read::BzDecoder::new(input)),
                    DELTA => Box::new(lzma_rust2::filter::delta::DeltaReader::new(
                        input,
                        usize::from(props[0]) + 1,
                    )),
                    _ => bcj(id, input, start_pos(props))
                        .ok_or_else(|| damaged("codeur 7z inconnu"))?,
                }
            }
        };
        // Jamais plus que la taille annoncée, quoi que rende le décodeur.
        Ok(Box::new(reader.take(size)))
    }

    /// Ce que lit l'entrée `i` du bloc.
    fn input(&mut self, i: u64) -> Result<Box<dyn Read>, ExtractError> {
        if let Some(&(_, out)) = self.f.binds.iter().find(|b| b.0 == i) {
            return self.coder(out);
        }
        let p = self
            .f
            .packed
            .iter()
            .position(|&x| x == i)
            .ok_or_else(|| damaged("entrée d'un codeur 7z sans flux"))?;
        if std::mem::replace(&mut self.used_packs[p], true) {
            return Err(damaged("flux 7z lu deux fois"));
        }
        self.packs.open(self.packs.first[self.folder] + p)
    }
}

/// Filtre BCJ de l'architecture `id`.
fn bcj(id: &[u8], input: Box<dyn Read>, start: usize) -> Option<Box<dyn Read>> {
    use lzma_rust2::filter::bcj::BcjReader;
    Some(match id {
        BCJ_X86 => Box::new(BcjReader::new_x86(input, start)),
        BCJ_PPC => Box::new(BcjReader::new_ppc(input, start)),
        BCJ_IA64 => Box::new(BcjReader::new_ia64(input, start)),
        BCJ_ARM => Box::new(BcjReader::new_arm(input, start)),
        BCJ_ARMT => Box::new(BcjReader::new_arm_thumb(input, start)),
        BCJ_SPARC => Box::new(BcjReader::new_sparc(input, start)),
        BCJ_ARM64 => Box::new(BcjReader::new_arm64(input, start)),
        BCJ_RISCV => Box::new(BcjReader::new_riscv(input, start)),
        _ => return None,
    })
}
