//! 7z : en-tête de départ (32 octets : place de l'en-tête de fin), puis en-tête de fin,
//! le plus souvent compressé (LZMA ou LZMA2) ; décompressé en mémoire, puis lu. Aucune
//! donnée de fichier n'est lue. Un en-tête chiffré (AES) donne une liste protégée, lisible
//! avec le mot de passe (SPEC §7.28, lot 2).

use std::io::Read;

use super::crypto::{self, SevenZKeys};
use super::{
    ArchiveError, Builder, Cursor, LZMA_MEMORY_KB, MAX_7Z_HEADER, MAX_7Z_UNPACKED, RawEntry, crc32,
    damaged, filetime,
};

pub(crate) const SIGNATURE: &[u8] = &[b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C];
pub(crate) const START_LEN: u64 = 32;
/// En-têtes compressés l'un dans l'autre, au plus.
pub(super) const MAX_ENCODED_LEVELS: usize = 4;
/// Codeurs d'un en-tête compressé au plus (7-Zip : AES puis LZMA).
const MAX_HEADER_CODERS: usize = 4;

const END: u8 = 0x00;
const HEADER: u8 = 0x01;
const ARCHIVE_PROPERTIES: u8 = 0x02;
const ADDITIONAL_STREAMS: u8 = 0x03;
const MAIN_STREAMS: u8 = 0x04;
const FILES_INFO: u8 = 0x05;
const PACK_INFO: u8 = 0x06;
const UNPACK_INFO: u8 = 0x07;
const SUBSTREAMS_INFO: u8 = 0x08;
const SIZE: u8 = 0x09;
const CRC: u8 = 0x0A;
const FOLDER: u8 = 0x0B;
const CODERS_UNPACK_SIZE: u8 = 0x0C;
const NUM_UNPACK_STREAM: u8 = 0x0D;
const EMPTY_STREAM: u8 = 0x0E;
const EMPTY_FILE: u8 = 0x0F;
const NAME: u8 = 0x11;
const MTIME: u8 = 0x14;
const WIN_ATTRIBUTES: u8 = 0x15;
const ENCODED_HEADER: u8 = 0x17;
const DUMMY: u8 = 0x19;

pub(crate) const COPY: &[u8] = &[0x00];
pub(crate) const LZMA: &[u8] = &[0x03, 0x01, 0x01];
pub(crate) const LZMA2: &[u8] = &[0x21];

/// Nombre d'éléments au plus d'une liste de l'en-tête (fichiers, blocs, flux) : borne
/// les allocations d'un en-tête hostile.
const MAX_ITEMS: u64 = 1 << 22;

/// Place et taille de l'en-tête de fin, d'après l'en-tête de départ.
pub(super) fn start_header(head: &[u8], len: u64) -> Result<(u64, u64), ArchiveError> {
    if (head.len() as u64) < START_LEN {
        return Err(damaged("en-tête 7z tronqué"));
    }
    let mut c = Cursor::new(&head[8..32]);
    let crc = c.u32()?;
    if crc32(&head[12..32]) != crc {
        return Err(damaged("en-tête de départ 7z"));
    }
    let offset = c.u64()?;
    let size = c.u64()?;
    let at = START_LEN
        .checked_add(offset)
        .ok_or_else(|| damaged("place de l'en-tête 7z"))?;
    if size == 0 {
        return Err(damaged("archive 7z vide ou inachevée"));
    }
    if at.checked_add(size).is_none_or(|end| end > len) {
        return Err(ArchiveError::Unsupported(
            "archive 7z en plusieurs volumes (ou tronquée) : contenu non lisible volume par \
             volume"
                .into(),
        ));
    }
    if size > MAX_7Z_HEADER {
        return Err(damaged("en-tête 7z démesuré"));
    }
    Ok((at, size))
}

/// L'en-tête de fin lu est celui que l'en-tête de départ annonce (CRC).
pub(super) fn check_next_header(head: &[u8], bytes: &[u8]) -> Result<(), ArchiveError> {
    let expected = u32::from_le_bytes([head[28], head[29], head[30], head[31]]);
    if crc32(bytes) != expected {
        return Err(damaged("en-tête de fin 7z"));
    }
    Ok(())
}

/// Nature de l'en-tête de fin.
#[derive(Debug)]
pub(super) enum Top {
    /// En-tête en clair : à lire par [`read_header`].
    Header,
    /// En-tête compressé : à décompresser.
    Encoded(Packed),
    /// En-tête chiffré : à déchiffrer avec le mot de passe, sinon liste protégée.
    Encrypted(Packed),
}

/// Flux compressé (et peut-être chiffré) d'un en-tête.
#[derive(Debug)]
pub(super) struct Packed {
    /// Place du flux, après l'en-tête de départ.
    pack_pos: u64,
    pack_size: u64,
    /// Codeurs dans l'ordre du décodage (le premier lit le flux, le dernier rend
    /// l'en-tête), chacun avec la taille de sa sortie.
    chain: Vec<(Coder, u64)>,
    crc: Option<u32>,
}

impl Packed {
    fn unpack_size(&self) -> u64 {
        self.chain.last().map_or(0, |(_, size)| *size)
    }

    /// Place et taille dans le fichier.
    pub(super) fn location(&self, len: u64) -> Result<(u64, u64), ArchiveError> {
        let at = START_LEN
            .checked_add(self.pack_pos)
            .ok_or_else(|| damaged("place de l'en-tête compressé"))?;
        if at.checked_add(self.pack_size).is_none_or(|e| e > len) {
            return Err(damaged("en-tête compressé hors du fichier"));
        }
        if self.pack_size > MAX_7Z_HEADER {
            return Err(damaged("en-tête 7z démesuré"));
        }
        Ok((at, self.pack_size))
    }

    /// L'en-tête décompressé tient-il en `max` octets ? Sinon (lecture à distance), le
    /// contenu se lit après le téléchargement.
    pub(super) fn fits(&self, max: u64) -> Result<(), ArchiveError> {
        let size = self.unpack_size();
        if size > max && size <= MAX_7Z_UNPACKED {
            return Err(ArchiveError::AfterDownload(
                "en-tête 7z trop grand pour une lecture à distance".into(),
            ));
        }
        Ok(())
    }

    /// Décompresse (et déchiffre, avec `keys`) l'en-tête. Un en-tête chiffré qui ne se
    /// décode pas, ou dont le contrôle est faux, donne [`ArchiveError::BadPassword`].
    pub(super) fn decode(
        &self,
        packed: &[u8],
        keys: Option<&mut SevenZKeys>,
    ) -> Result<Vec<u8>, ArchiveError> {
        let encrypted = self.chain.iter().any(|(c, _)| c.id == crypto::SEVENZ_AES);
        match self.decode_chain(packed, keys) {
            Ok(out) => Ok(out),
            Err(ArchiveError::Damaged(_)) if encrypted => Err(ArchiveError::BadPassword),
            Err(e) => Err(e),
        }
    }

    fn decode_chain(
        &self,
        packed: &[u8],
        mut keys: Option<&mut SevenZKeys>,
    ) -> Result<Vec<u8>, ArchiveError> {
        let mut data = packed.to_vec();
        for (coder, size) in &self.chain {
            if *size > MAX_7Z_UNPACKED {
                return Err(damaged("en-tête 7z démesuré"));
            }
            data = if coder.id == crypto::SEVENZ_AES {
                let Some(keys) = keys.as_deref_mut() else {
                    return Err(ArchiveError::BadPassword);
                };
                let mut out = crypto::cbc_decrypt_all(keys.decryptor(&coder.props)?, &data)?;
                if (out.len() as u64) < *size {
                    return Err(damaged("en-tête chiffré plus court qu'annoncé"));
                }
                out.truncate(usize::try_from(*size).map_err(|_| damaged("taille"))?);
                out
            } else {
                decode_one(coder, &data, *size)?
            };
        }
        if self.crc.is_some_and(|crc| crc32(&data) != crc) {
            return Err(damaged("en-tête 7z décompressé"));
        }
        Ok(data)
    }
}

/// Décompresse `packed` par le codeur `coder` (Copy, LZMA, LZMA2), en `size` octets.
fn decode_one(coder: &Coder, packed: &[u8], size: u64) -> Result<Vec<u8>, ArchiveError> {
    let unpack_size = size;
    let size = usize::try_from(size).map_err(|_| damaged("taille"))?;
    let unsupported =
        || ArchiveError::Unsupported("méthode de compression de l'en-tête 7z inconnue".into());
    let mut out = Vec::with_capacity(size);
    let bad = |_| damaged("en-tête 7z compressé illisible");
    match coder.id.as_slice() {
        COPY => out.extend_from_slice(packed.get(..size).ok_or_else(|| damaged("taille"))?),
        LZMA => {
            let props = coder.props.as_slice();
            if props.len() < 5 {
                return Err(damaged("propriétés LZMA"));
            }
            // Un dictionnaire plus grand que la sortie ne sert à rien : borné par elle.
            let dict = u32::from_le_bytes([props[1], props[2], props[3], props[4]])
                .min(u32::try_from(size.max(4096)).unwrap_or(u32::MAX));
            let memory = lzma_rust2::lzma_get_memory_usage_by_props(dict, props[0])
                .map_err(|_| damaged("propriétés LZMA"))?;
            if memory > LZMA_MEMORY_KB {
                return Err(damaged("dictionnaire LZMA démesuré"));
            }
            let reader =
                lzma_rust2::LzmaReader::new_with_props(packed, unpack_size, props[0], dict, None)
                    .map_err(|_| damaged("propriétés LZMA"))?;
            reader
                .take(unpack_size)
                .read_to_end(&mut out)
                .map_err(bad)?;
        }
        LZMA2 => {
            let p = *coder.props.first().ok_or_else(|| damaged("LZMA2"))?;
            if p > 40 {
                return Err(damaged("propriétés LZMA2"));
            }
            let dict = if p == 40 {
                u32::MAX
            } else {
                (2 | u32::from(p & 1)) << (p / 2 + 11)
            };
            let dict = dict.min(u32::try_from(size.max(4096)).unwrap_or(u32::MAX));
            let reader = lzma_rust2::Lzma2Reader::new_mem_limit(packed, dict, LZMA_MEMORY_KB, None)
                .map_err(|_| damaged("dictionnaire LZMA2 démesuré"))?;
            reader
                .take(unpack_size)
                .read_to_end(&mut out)
                .map_err(bad)?;
        }
        _ => return Err(unsupported()),
    }
    if out.len() != size {
        return Err(damaged("en-tête 7z compressé plus court qu'annoncé"));
    }
    Ok(out)
}

/// Entier de taille variable de 7z.
fn number(c: &mut Cursor<'_>) -> Result<u64, ArchiveError> {
    let first = c.u8()?;
    let mut mask = 0x80u8;
    let mut value = 0u64;
    for i in 0..8 {
        if first & mask == 0 {
            let high = u64::from(first & mask.wrapping_sub(1));
            return Ok(value | (high << (8 * i)));
        }
        value |= u64::from(c.u8()?) << (8 * i);
        mask >>= 1;
    }
    Ok(value)
}

fn count(c: &mut Cursor<'_>) -> Result<u64, ArchiveError> {
    let n = number(c)?;
    if n > MAX_ITEMS {
        return Err(damaged("liste démesurée dans l'en-tête 7z"));
    }
    Ok(n)
}

fn to_usize(n: u64) -> Result<usize, ArchiveError> {
    usize::try_from(n).map_err(|_| damaged("nombre démesuré"))
}

/// Vecteur de bits, du bit de poids fort au plus faible.
fn bits(c: &mut Cursor<'_>, n: usize) -> Result<Vec<bool>, ArchiveError> {
    let bytes = c.take(n.div_ceil(8) as u64)?;
    Ok((0..n)
        .map(|i| bytes[i / 8] & (0x80 >> (i % 8)) != 0)
        .collect())
}

/// Bits précédés de « tous définis ».
fn defined(c: &mut Cursor<'_>, n: usize) -> Result<Vec<bool>, ArchiveError> {
    if c.u8()? != 0 {
        Ok(vec![true; n])
    } else {
        bits(c, n)
    }
}

/// Un codeur d'un bloc : entrées (côté compressé) et sorties (côté décompressé).
#[derive(Debug, Clone, Default)]
pub(crate) struct Coder {
    pub(crate) id: Vec<u8>,
    pub(crate) props: Vec<u8>,
    pub(crate) ins: u64,
    pub(crate) outs: u64,
}

/// Un bloc (« folder ») : codeurs, liaisons, tailles de sortie, CRC.
#[derive(Debug, Clone, Default)]
pub(crate) struct Folder {
    pub(crate) coders: Vec<Coder>,
    /// Taille de chaque sortie de codeur, dans l'ordre des codeurs.
    pub(crate) unpack_sizes: Vec<u64>,
    /// Liaisons (entrée, sortie) : l'entrée numéro `entrée` du bloc lit la sortie numéro
    /// `sortie`. Sortie du bloc : celle qui n'est liée à aucune entrée.
    pub(crate) binds: Vec<(u64, u64)>,
    /// Première sortie liée à aucune entrée.
    main_out: Option<usize>,
    pub(crate) packed_streams: u64,
    /// Entrées lues dans les flux compressés du fichier, dans l'ordre de ces flux.
    pub(crate) packed: Vec<u64>,
    pub(crate) crc: Option<u32>,
}

impl Folder {
    pub(crate) fn unpack_size(&self) -> u64 {
        self.main_out
            .and_then(|i| self.unpack_sizes.get(i).copied())
            .unwrap_or(0)
    }

    pub(crate) fn encrypted(&self) -> bool {
        self.coders.iter().any(|c| c.id == crypto::SEVENZ_AES)
    }
}

fn read_folder(c: &mut Cursor<'_>) -> Result<Folder, ArchiveError> {
    let n = number(c)?;
    if n == 0 || n > 64 {
        return Err(damaged("codeurs d'un bloc 7z"));
    }
    let mut folder = Folder::default();
    let (mut ins, mut outs) = (0u64, 0u64);
    for _ in 0..n {
        let flags = c.u8()?;
        let id = c.take(u64::from(flags & 0x0F))?.to_vec();
        let (ci, co) = if flags & 0x10 != 0 {
            (number(c)?, number(c)?)
        } else {
            (1, 1)
        };
        if ci > 64 || co > 64 {
            return Err(damaged("codeurs d'un bloc 7z"));
        }
        let props = if flags & 0x20 != 0 {
            let len = number(c)?;
            c.take(len)?.to_vec()
        } else {
            Vec::new()
        };
        if flags & 0x80 != 0 {
            return Err(ArchiveError::Unsupported("codeurs 7z alternatifs".into()));
        }
        ins += ci;
        outs += co;
        folder.coders.push(Coder {
            id,
            props,
            ins: ci,
            outs: co,
        });
    }
    if outs == 0 {
        return Err(damaged("bloc 7z sans sortie"));
    }
    // Au plus 64 × 64 entrées et sorties : marquées une fois (jamais de recherche dans la
    // liste des liaisons pour chacune, quadratique sur un en-tête hostile).
    let mut bound_ins = vec![false; to_usize(ins)?];
    let mut bound_outs = vec![false; to_usize(outs)?];
    for _ in 0..outs - 1 {
        let in_index = number(c)?;
        let out_index = number(c)?;
        folder.binds.push((in_index, out_index));
        for (marks, i) in [(&mut bound_ins, in_index), (&mut bound_outs, out_index)] {
            if let Some(m) = usize::try_from(i).ok().and_then(|i| marks.get_mut(i)) {
                *m = true;
            }
        }
    }
    folder.main_out = bound_outs.iter().position(|b| !b);
    folder.packed_streams = ins
        .checked_sub(outs - 1)
        .ok_or_else(|| damaged("liaisons d'un bloc 7z"))?;
    if folder.packed_streams > 1 {
        for _ in 0..folder.packed_streams {
            folder.packed.push(number(c)?);
        }
    } else if folder.packed_streams == 1 {
        // La seule entrée sans liaison.
        folder
            .packed
            .extend(bound_ins.iter().position(|b| !b).map(|i| i as u64));
    }
    Ok(folder)
}

/// Flux d'un en-tête : places, blocs, sous-flux.
#[derive(Debug, Default)]
pub(crate) struct Streams {
    /// Place du premier flux compressé, après l'en-tête de départ.
    pub(crate) pack_pos: u64,
    pub(crate) pack_sizes: Vec<u64>,
    pub(crate) folders: Vec<Folder>,
    /// Tailles des fichiers non vides, dans l'ordre.
    pub(crate) sizes: Vec<u64>,
    /// Bloc de chacun d'eux.
    pub(crate) folder_of: Vec<usize>,
    /// CRC de chacun d'eux, s'il est connu.
    pub(crate) crcs: Vec<Option<u32>>,
}

fn skip_digests(c: &mut Cursor<'_>, n: usize) -> Result<Vec<Option<u32>>, ArchiveError> {
    let present = defined(c, n)?;
    present
        .into_iter()
        .map(|p| if p { c.u32().map(Some) } else { Ok(None) })
        .collect()
}

fn read_streams(c: &mut Cursor<'_>) -> Result<Streams, ArchiveError> {
    let mut s = Streams::default();
    let mut unpack_counts: Option<Vec<u64>> = None;
    loop {
        match c.u8()? {
            END => break,
            PACK_INFO => {
                s.pack_pos = number(c)?;
                let n = to_usize(count(c)?)?;
                loop {
                    match c.u8()? {
                        END => break,
                        SIZE => {
                            s.pack_sizes = (0..n).map(|_| number(c)).collect::<Result<_, _>>()?;
                        }
                        CRC => {
                            skip_digests(c, n)?;
                        }
                        _ => return Err(damaged("informations des flux 7z")),
                    }
                }
            }
            UNPACK_INFO => {
                if c.u8()? != FOLDER {
                    return Err(damaged("blocs 7z attendus"));
                }
                let n = to_usize(count(c)?)?;
                if c.u8()? != 0 {
                    return Err(ArchiveError::Unsupported("blocs 7z externes".into()));
                }
                s.folders = (0..n).map(|_| read_folder(c)).collect::<Result<_, _>>()?;
                if c.u8()? != CODERS_UNPACK_SIZE {
                    return Err(damaged("tailles des blocs 7z attendues"));
                }
                for f in &mut s.folders {
                    let outs: u64 = f.coders.iter().map(|c| c.outs).sum();
                    f.unpack_sizes = (0..outs).map(|_| number(c)).collect::<Result<_, _>>()?;
                }
                loop {
                    match c.u8()? {
                        END => break,
                        CRC => {
                            let crcs = skip_digests(c, s.folders.len())?;
                            for (f, crc) in s.folders.iter_mut().zip(crcs) {
                                f.crc = crc;
                            }
                        }
                        _ => return Err(damaged("informations des blocs 7z")),
                    }
                }
            }
            SUBSTREAMS_INFO => {
                let mut counts = vec![1u64; s.folders.len()];
                let mut id = c.u8()?;
                if id == NUM_UNPACK_STREAM {
                    for n in &mut counts {
                        *n = count(c)?;
                    }
                    id = c.u8()?;
                }
                let total: u64 = counts.iter().sum();
                if total > MAX_ITEMS {
                    return Err(damaged("sous-flux 7z démesurés"));
                }
                let mut sizes = Vec::new();
                let mut folder_of = Vec::new();
                for (i, (&n, f)) in counts.iter().zip(&s.folders).enumerate() {
                    if n == 0 {
                        continue;
                    }
                    let mut sum = 0u64;
                    for _ in 1..n {
                        let size = if id == SIZE { number(c)? } else { 0 };
                        sum = sum.saturating_add(size);
                        sizes.push(size);
                        folder_of.push(i);
                    }
                    sizes.push(f.unpack_size().saturating_sub(sum));
                    folder_of.push(i);
                }
                if id == SIZE {
                    id = c.u8()?;
                }
                // Un sous-flux seul dans un bloc au CRC connu a ce CRC ; les autres ont le
                // leur dans la liste qui suit, s'il y en a une.
                let mut crcs: Vec<Option<u32>> = Vec::with_capacity(sizes.len());
                let mut listed = Vec::new();
                for (&n, f) in counts.iter().zip(&s.folders) {
                    let own = n == 1 && f.crc.is_some();
                    for _ in 0..n {
                        if own {
                            crcs.push(f.crc);
                        } else {
                            listed.push(crcs.len());
                            crcs.push(None);
                        }
                    }
                }
                while id != END {
                    if id != CRC {
                        return Err(damaged("sous-flux 7z"));
                    }
                    let digests = skip_digests(c, listed.len())?;
                    for (&at, crc) in listed.iter().zip(digests) {
                        crcs[at] = crc;
                    }
                    id = c.u8()?;
                }
                s.sizes = sizes;
                s.folder_of = folder_of;
                s.crcs = crcs;
                unpack_counts = Some(counts);
            }
            _ => return Err(damaged("flux 7z")),
        }
    }
    if unpack_counts.is_none() {
        // Sans sous-flux : un fichier par bloc.
        s.sizes = s.folders.iter().map(Folder::unpack_size).collect();
        s.folder_of = (0..s.folders.len()).collect();
        s.crcs = s.folders.iter().map(|f| f.crc).collect();
    }
    Ok(s)
}

/// Lit le premier octet de l'en-tête de fin, et, s'il est compressé ou chiffré, ce qu'il
/// faut pour le décoder.
pub(super) fn read_top(bytes: &[u8]) -> Result<Top, ArchiveError> {
    let mut c = Cursor::new(bytes);
    match c.u8()? {
        HEADER => Ok(Top::Header),
        ENCODED_HEADER => {
            let s = read_streams(&mut c)?;
            let folder = s
                .folders
                .first()
                .ok_or_else(|| damaged("en-tête compressé"))?;
            let unknown = || {
                ArchiveError::Unsupported("méthode de compression de l'en-tête 7z inconnue".into())
            };
            // Une suite de codeurs à une entrée et une sortie (AES, puis LZMA par exemple) :
            // la sortie du codeur `k` porte le numéro `k`, son entrée aussi.
            if folder.coders.len() > MAX_HEADER_CODERS
                || folder.coders.iter().any(|c| c.ins != 1 || c.outs != 1)
            {
                return Err(unknown());
            }
            let mut chain = Vec::new();
            let mut k = folder
                .main_out
                .ok_or_else(|| damaged("en-tête compressé"))? as u64;
            loop {
                let index = usize::try_from(k).map_err(|_| damaged("en-tête compressé"))?;
                let coder = folder
                    .coders
                    .get(index)
                    .ok_or_else(|| damaged("en-tête compressé"))?;
                let size = *folder
                    .unpack_sizes
                    .get(index)
                    .ok_or_else(|| damaged("en-tête compressé"))?;
                chain.push((coder.clone(), size));
                if chain.len() > folder.coders.len() {
                    return Err(damaged("liaisons de l'en-tête compressé"));
                }
                match folder.binds.iter().find(|b| b.0 == k) {
                    Some(&(_, out)) => k = out,
                    None => break,
                }
            }
            if folder.packed != [k] {
                return Err(damaged("flux de l'en-tête compressé"));
            }
            chain.reverse();
            let packed = Packed {
                pack_pos: s.pack_pos,
                pack_size: *s
                    .pack_sizes
                    .first()
                    .ok_or_else(|| damaged("en-tête compressé"))?,
                chain,
                crc: folder.crc,
            };
            if folder.encrypted() {
                Ok(Top::Encrypted(packed))
            } else {
                Ok(Top::Encoded(packed))
            }
        }
        _ => Err(damaged("en-tête de fin 7z")),
    }
}

/// En-tête de fin du fichier : en clair, après décompression de ses niveaux ; `None` s'il
/// est chiffré et que `keys` manque. `max_header` : taille décompressée au-delà de laquelle
/// le contenu attend le téléchargement (lecture à distance). Mot de passe faux :
/// [`ArchiveError::BadPassword`].
pub(crate) fn load<R: std::io::Read + std::io::Seek>(
    r: &mut R,
    head: &[u8],
    len: u64,
    max_header: u64,
    mut keys: Option<&mut SevenZKeys>,
) -> Result<Option<Vec<u8>>, ArchiveError> {
    let (at, size) = start_header(head, len)?;
    let mut bytes = super::read_at(r, at, size)?;
    check_next_header(head, &bytes)?;
    for _ in 0..MAX_ENCODED_LEVELS {
        let (packed, encrypted) = match read_top(&bytes)? {
            Top::Header => return Ok(Some(bytes)),
            Top::Encrypted(_) if keys.is_none() => return Ok(None),
            Top::Encrypted(packed) => (packed, true),
            Top::Encoded(packed) => (packed, false),
        };
        packed.fits(max_header)?;
        let (at, size) = packed.location(len)?;
        bytes = packed.decode(&super::read_at(r, at, size)?, keys.as_deref_mut())?;
        // Sans contrôle (CRC absent), un en-tête mal déchiffré se voit à son premier octet.
        if encrypted && !matches!(bytes.first(), Some(&HEADER | &ENCODED_HEADER)) {
            return Err(ArchiveError::BadPassword);
        }
    }
    Err(damaged("en-tête 7z compressé trop de fois"))
}

/// Un élément de la liste des fichiers.
#[derive(Debug)]
pub(crate) struct Item {
    pub(crate) raw: RawEntry,
    /// Des données dans un flux (sinon dossier ou fichier vide).
    pub(crate) has_stream: bool,
}

/// En-tête en clair lu : flux et fichiers, dans l'ordre de l'archive.
#[derive(Debug)]
pub(crate) struct Header {
    pub(crate) streams: Streams,
    pub(crate) items: Vec<Item>,
}

/// Ajoute à la liste les entrées de l'en-tête en clair.
pub(super) fn read_header(bytes: &[u8], b: &mut Builder) -> Result<(), ArchiveError> {
    let header = parse_header(bytes)?;
    let streams = &header.streams;
    for (i, f) in streams.folders.iter().enumerate() {
        let packed = streams.pack_sizes.get(i).copied().unwrap_or(0);
        if f.packed_streams == 1 {
            b.block_ratio(f.unpack_size(), packed);
        }
    }
    for item in header.items {
        b.push(item.raw);
    }
    Ok(())
}

/// Lit l'en-tête en clair : flux, puis fichiers.
pub(crate) fn parse_header(bytes: &[u8]) -> Result<Header, ArchiveError> {
    let mut c = Cursor::new(bytes);
    if c.u8()? != HEADER {
        return Err(damaged("en-tête 7z"));
    }
    let mut id = c.u8()?;
    if id == ARCHIVE_PROPERTIES {
        loop {
            let t = c.u8()?;
            if t == END {
                break;
            }
            let n = number(&mut c)?;
            c.take(n)?;
        }
        id = c.u8()?;
    }
    if id == ADDITIONAL_STREAMS {
        read_streams(&mut c)?;
        id = c.u8()?;
    }
    let mut streams = Streams::default();
    if id == MAIN_STREAMS {
        streams = read_streams(&mut c)?;
        id = c.u8()?;
    }
    if id == END {
        return Ok(Header {
            streams,
            items: Vec::new(),
        });
    }
    if id != FILES_INFO {
        return Err(damaged("liste des fichiers 7z attendue"));
    }
    let n = to_usize(count(&mut c)?)?;
    let mut empty_stream = vec![false; n];
    let mut empty_file: Vec<bool> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut mtimes: Vec<Option<i64>> = vec![None; n];
    let mut attributes: Vec<Option<u32>> = vec![None; n];
    loop {
        let t = c.u8()?;
        if t == END {
            break;
        }
        let size = number(&mut c)?;
        let mut p = Cursor::new(c.take(size)?);
        match t {
            EMPTY_STREAM => empty_stream = bits(&mut p, n)?,
            EMPTY_FILE => {
                let empties = empty_stream.iter().filter(|e| **e).count();
                empty_file = bits(&mut p, empties)?;
            }
            NAME => {
                if p.u8()? != 0 {
                    return Err(ArchiveError::Unsupported("noms 7z externes".into()));
                }
                let raw = p.take(p.left() as u64)?;
                let units: Vec<u16> = raw
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|&u| u16::from_le_bytes(u))
                    .collect();
                names = units
                    .split(|&u| u == 0)
                    .take(n)
                    .map(String::from_utf16_lossy)
                    .collect();
            }
            MTIME => {
                let present = defined(&mut p, n)?;
                if p.u8()? != 0 {
                    return Err(ArchiveError::Unsupported("dates 7z externes".into()));
                }
                for (i, here) in present.into_iter().enumerate() {
                    if here {
                        mtimes[i] = filetime(p.u64()?);
                    }
                }
            }
            WIN_ATTRIBUTES => {
                let present = defined(&mut p, n)?;
                if p.u8()? != 0 {
                    return Err(ArchiveError::Unsupported("attributs 7z externes".into()));
                }
                for (i, here) in present.into_iter().enumerate() {
                    if here {
                        attributes[i] = Some(p.u32()?);
                    }
                }
            }
            DUMMY => {}
            _ => {}
        }
    }
    let mut stream = 0usize;
    let mut empty_index = 0usize;
    let mut items = Vec::new();
    for i in 0..n {
        let attr = attributes[i];
        let (dir, size, encrypted) = if empty_stream[i] {
            let is_file = empty_file.get(empty_index).copied().unwrap_or(false);
            empty_index += 1;
            let dir = !is_file || attr.is_some_and(|a| a & 0x10 != 0);
            (dir, Some(0), false)
        } else {
            let size = streams.sizes.get(stream).copied();
            let encrypted = streams
                .folder_of
                .get(stream)
                .and_then(|&f| streams.folders.get(f))
                .is_some_and(Folder::encrypted);
            stream += 1;
            (attr.is_some_and(|a| a & 0x10 != 0), size, encrypted)
        };
        // Attributs Unix dans les 16 bits hauts (bit 0x8000).
        let link = attr.is_some_and(|a| {
            (a & 0x8000 != 0 && (a >> 16) & 0o170_000 == 0o120_000) || a & 0x400 != 0
        });
        items.push(Item {
            raw: RawEntry {
                path: names.get(i).cloned().unwrap_or_default(),
                dir,
                size: if dir { None } else { size },
                packed: None,
                modified: mtimes[i],
                encrypted,
                link,
                local_time: false,
            },
            has_stream: !empty_stream[i],
        });
    }
    Ok(Header { streams, items })
}
