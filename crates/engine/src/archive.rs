//! Contenu des archives sans extraction (phase 9, SPEC §7.25) : liste des fichiers d'un
//! ZIP, d'un 7z, d'un RAR ou d'un TAR (compressé ou non), lue sur le disque, ou par plage
//! avant le téléchargement pour ZIP et 7z ; rien n'est extrait ni écrit. Les structures
//! sont lues par nos lecteurs (`zip`, `sevenz`, `rar`, `tar`), passés au fuzzing ; seuls
//! les décompresseurs viennent de crates (gzip, LZMA, xz, bzip2, zstd). Chaque entrée est
//! jugée (programme, chemin dangereux, chiffrée) et l'ensemble aussi (bombe de
//! décompression).

pub(crate) mod crypto;
mod rar;
mod remote;
pub(crate) mod sevenz;
pub(crate) mod tar;
#[cfg(test)]
mod tests;
pub(crate) mod zip;

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, Instant};

pub use crypto::Password;
pub use remote::list_remote;

use crate::net::NetError;

/// Entrées gardées au plus ; les suivantes sont comptées sans être gardées.
pub const MAX_ENTRIES: usize = 10_000;
/// Octets lus par plage au plus avant le téléchargement (répertoire, en-têtes).
pub const MAX_REMOTE_BYTES: u64 = 16 << 20;
/// Requêtes par plage au plus avant le téléchargement.
pub const MAX_REMOTE_REQUESTS: usize = 3;
/// Répertoire central d'un ZIP lu sur le disque, au plus.
pub(crate) const MAX_LOCAL_DIRECTORY: u64 = 64 << 20;
/// En-tête 7z : compressé, puis décompressé, au plus.
const MAX_7Z_HEADER: u64 = 16 << 20;
const MAX_7Z_UNPACKED: u64 = 64 << 20;
/// En-tête 7z compressé lu à distance, avant le téléchargement (audit de la phase 9, P5) :
/// sa taille décompressée borne aussi le dictionnaire LZMA, donc la mémoire d'une lecture ;
/// au-delà, le contenu se lit après le téléchargement.
pub const MAX_REMOTE_7Z_UNPACKED: u64 = 16 << 20;
/// Lecture d'un flux compressé (TAR compressé, `.gz` seul…), au plus.
pub const STREAM_TIME: Duration = Duration::from_secs(120);
/// Bombe de décompression : taux de l'ensemble, taux d'un fichier, et taille
/// décompressée en dessous de laquelle aucun taux n'alerte (de petits fichiers très
/// répétitifs ne menacent rien).
pub(crate) const BOMB_RATIO: u64 = 100;
const BOMB_ENTRY_RATIO: u64 = 1_000;
pub(crate) const BOMB_MIN: u64 = 256 << 20;
/// Mémoire au plus d'un décompresseur LZMA ou xz, en Kio.
pub(crate) const LZMA_MEMORY_KB: u32 = 256 * 1024;

/// Extensions de programmes, de scripts, d'installateurs, de raccourcis et d'images de
/// disque : recopiées de `files::EXECUTABLE` de l'application de bureau (SPEC §8.1),
/// comparées par un test.
pub const EXECUTABLE: &[&str] = &[
    "appimage",
    "application",
    "appref-ms",
    "appx",
    "appxbundle",
    "bat",
    "chm",
    "cmd",
    "com",
    "command",
    "cpl",
    "deb",
    "desktop",
    "diagcab",
    "exe",
    "gadget",
    "hta",
    "img",
    "inf",
    "ins",
    "iso",
    "isp",
    "jar",
    "jnlp",
    "js",
    "jse",
    "library-ms",
    "lnk",
    "msc",
    "msh",
    "msh1",
    "msh2",
    "mshxml",
    "msi",
    "msix",
    "msixbundle",
    "msp",
    "pif",
    "ps1",
    "ps1xml",
    "ps2",
    "ps2xml",
    "psc1",
    "psc2",
    "psd1",
    "psm1",
    "py",
    "pyc",
    "pyo",
    "pyw",
    "pyz",
    "pyzw",
    "reg",
    "rpm",
    "run",
    "scf",
    "scr",
    "sct",
    "search-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "sh",
    "shb",
    "shs",
    "url",
    "vb",
    "vbe",
    "vbs",
    "vhd",
    "vhdx",
    "website",
    "ws",
    "wsc",
    "wsf",
    "wsh",
    "xbap",
    "xll",
];

/// Format reconnu, à ses octets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    SevenZ,
    Rar,
    Tar,
    /// Fichier compressé seul (pas de TAR dedans) ; un TAR compressé est `Tar`.
    Gzip,
    Xz,
    Bzip2,
    Zstd,
}

impl Format {
    /// Nom du protocole.
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
            Format::Rar => "rar",
            Format::Tar => "tar",
            Format::Gzip => "gzip",
            Format::Xz => "xz",
            Format::Bzip2 => "bzip2",
            Format::Zstd => "zstd",
        }
    }
}

/// Une entrée de l'archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Chemin tel que l'archive le donne, caractères de contrôle et de sens d'écriture
    /// remplacés.
    pub path: String,
    pub dir: bool,
    /// Taille décompressée, si le format la donne.
    pub size: Option<u64>,
    /// Taille compressée, si le format la donne par fichier.
    pub packed: Option<u64>,
    /// Date de modification, en millisecondes depuis 1970.
    pub modified: Option<i64>,
    pub encrypted: bool,
    /// Lien symbolique, ou lien physique d'un TAR.
    pub link: bool,
    pub executable: bool,
    /// Sortirait du dossier à l'extraction (ou y écrirait ailleurs : lien).
    pub unsafe_path: bool,
}

/// Raison d'une alerte de bombe de décompression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bomb {
    /// Plus de 100 fois la taille de l'archive.
    Ratio,
    /// Un fichier à plus de 1 000 fois sa taille compressée.
    EntryRatio,
    /// Plus grand que la place libre de la destination.
    FreeSpace,
}

impl Bomb {
    pub fn as_str(self) -> &'static str {
        match self {
            Bomb::Ratio => "ratio",
            Bomb::EntryRatio => "entryRatio",
            Bomb::FreeSpace => "freeSpace",
        }
    }
}

/// Alertes de l'ensemble.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Alerts {
    pub executables: u64,
    pub unsafe_paths: u64,
    pub encrypted: u64,
    pub bomb: Option<Bomb>,
}

/// Le contenu d'une archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listing {
    pub format: Format,
    pub archive_size: u64,
    /// Nombre d'entrées, `None` si la lecture n'est pas allée au bout.
    pub entry_count: Option<u64>,
    /// Taille décompressée totale, `None` si une taille manque.
    pub total_size: Option<u64>,
    /// Les [`MAX_ENTRIES`] premières.
    pub entries: Vec<Entry>,
    /// Liste coupée (limite d'entrées, temps de lecture).
    pub truncated: bool,
    /// Liste protégée par mot de passe (en-têtes chiffrés) : aucune entrée lisible.
    pub list_encrypted: bool,
    /// Volume d'une archive en plusieurs volumes : liste incomplète.
    pub multi_volume: bool,
    pub alerts: Alerts,
    /// Fichiers (ni dossiers ni liens) comptés, au-delà des entrées gardées : tous chiffrés
    /// quand `alerts.encrypted` les égale (SPEC §7.28, lot 2).
    pub files: u64,
}

impl Listing {
    /// Réponse de `archive.list` (SPEC §7.25) : `limit` entrées au plus.
    pub fn to_json(&self, limit: usize) -> serde_json::Value {
        let l = self;
        let entries: Vec<serde_json::Value> = l
            .entries
            .iter()
            .take(limit)
            .map(|e| {
                serde_json::json!({
                    "path": e.path,
                    "dir": e.dir,
                    "size": e.size,
                    "packedSize": e.packed,
                    "modified": e.modified,
                    "encrypted": e.encrypted,
                    "link": e.link,
                    "executable": e.executable,
                    "unsafePath": e.unsafe_path,
                })
            })
            .collect();
        serde_json::json!({
            "format": l.format.as_str(),
            "archiveSize": l.archive_size,
            "entryCount": l.entry_count,
            "totalSize": l.total_size,
            "truncated": l.truncated || entries.len() < l.entries.len(),
            "entries": entries,
            "listEncrypted": l.list_encrypted,
            "multiVolume": l.multi_volume,
            "alerts": {
                "executables": l.alerts.executables,
                "unsafePaths": l.alerts.unsafe_paths,
                "encrypted": l.alerts.encrypted,
                "bomb": l.alerts.bomb.map(Bomb::as_str),
            },
        })
    }
}

/// Échec de la lecture.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("pas une archive reconnue : {0}")]
    Unsupported(String),
    #[error("archive abîmée : {0}")]
    Damaged(String),
    /// Avant le téléchargement : format sans liste rangée en un seul endroit, serveur sans
    /// plages, répertoire trop grand.
    #[error("le contenu sera visible après le téléchargement : {0}")]
    AfterDownload(String),
    #[error("lecture du fichier : {0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Net(NetError),
    /// Mot de passe faux (liste chiffrée d'un 7z, premier fichier chiffré), ou fichier
    /// chiffré abîmé quand le format ne permet pas de les distinguer (SPEC §7.28, lot 2).
    #[error("mot de passe faux (ou fichier chiffré abîmé)")]
    BadPassword,
}

pub(crate) fn damaged(what: &str) -> ArchiveError {
    ArchiveError::Damaged(what.to_owned())
}

/// Une entrée lue par un format, avant le jugement.
#[derive(Debug, Default)]
pub(crate) struct RawEntry {
    pub path: String,
    pub dir: bool,
    pub size: Option<u64>,
    pub packed: Option<u64>,
    pub modified: Option<i64>,
    pub encrypted: bool,
    pub link: bool,
    /// `modified` est une heure MS-DOS, sans fuseau : celle du créateur, convertie depuis
    /// l'heure locale de la machine.
    pub local_time: bool,
}

impl RawEntry {
    /// Date de modification en UTC (heure MS-DOS convertie par `clock`).
    pub(crate) fn modified_utc(&self, clock: &mut Clock) -> Option<i64> {
        match self.modified {
            Some(m) if self.local_time => Some(clock.local_to_utc(m)),
            other => other,
        }
    }
}

/// Conversion des heures locales de la machine (heures MS-DOS) en UTC, par SQLite
/// (changements d'heure compris), ouverte au premier besoin ; décalage gardé par heure.
#[derive(Debug, Default)]
pub(crate) struct Clock {
    conn: Option<rusqlite::Connection>,
    offsets: std::collections::HashMap<i64, i64>,
}

impl Clock {
    /// Une heure locale (millisecondes « comme UTC ») en UTC ; inchangée si SQLite ne sait
    /// pas.
    pub(crate) fn local_to_utc(&mut self, naive: i64) -> i64 {
        let hour = naive.div_euclid(3_600_000);
        if let Some(offset) = self.offsets.get(&hour) {
            return naive + offset;
        }
        if self.conn.is_none() {
            self.conn = rusqlite::Connection::open_in_memory().ok();
        }
        let seconds = naive.div_euclid(1000);
        let utc: Option<i64> = self.conn.as_ref().and_then(|c| {
            c.query_row(
                "SELECT CAST(strftime('%s', ?1, 'unixepoch', 'utc') AS INTEGER)",
                [seconds],
                |r| r.get(0),
            )
            .ok()
        });
        let offset = utc.map_or(0, |utc| (utc - seconds) * 1000);
        self.offsets.insert(hour, offset);
        naive + offset
    }
}

/// Rassemble les entrées, juge chacune, compte au-delà de la limite.
#[derive(Debug)]
struct Builder {
    entries: Vec<Entry>,
    count: u64,
    total: Option<u64>,
    alerts: Alerts,
    entry_ratio: bool,
    truncated: bool,
    complete: bool,
    list_encrypted: bool,
    multi_volume: bool,
    clock: Clock,
    files: u64,
}

impl Builder {
    fn new() -> Self {
        Builder {
            entries: Vec::new(),
            count: 0,
            total: Some(0),
            alerts: Alerts::default(),
            entry_ratio: false,
            truncated: false,
            complete: true,
            list_encrypted: false,
            multi_volume: false,
            clock: Clock::default(),
            files: 0,
        }
    }

    fn push(&mut self, raw: RawEntry) {
        let modified = raw.modified_utc(&mut self.clock);
        let unsafe_path = raw.link || is_unsafe_path(&raw.path);
        let executable = !raw.dir && is_executable(&raw.path);
        self.count += 1;
        self.alerts.executables += u64::from(executable);
        self.alerts.unsafe_paths += u64::from(unsafe_path);
        self.alerts.encrypted += u64::from(raw.encrypted && !raw.dir);
        // Un lien ne s'extrait pas en données : seuls les fichiers ordinaires comptent.
        if !raw.dir && !raw.link {
            self.files += 1;
            self.total = match (self.total, raw.size) {
                (Some(total), Some(size)) => Some(total.saturating_add(size)),
                _ => None,
            };
        }
        if let (Some(size), Some(packed)) = (raw.size, raw.packed) {
            self.block_ratio(size, packed);
        }
        if self.entries.len() < MAX_ENTRIES {
            self.entries.push(Entry {
                path: clean_name(&raw.path),
                dir: raw.dir,
                size: raw.size,
                packed: raw.packed,
                modified,
                encrypted: raw.encrypted,
                link: raw.link,
                executable,
                unsafe_path,
            });
        } else {
            self.truncated = true;
        }
    }

    /// Taux d'un fichier, ou d'un bloc d'un 7z (plusieurs fichiers compressés ensemble).
    fn block_ratio(&mut self, size: u64, packed: u64) {
        if size >= BOMB_MIN && size / packed.max(1) > BOMB_ENTRY_RATIO {
            self.entry_ratio = true;
        }
    }

    /// Lecture arrêtée avant la fin (temps) : nombre et total inconnus.
    fn cut(&mut self) {
        self.truncated = true;
        self.complete = false;
        self.total = None;
    }

    fn finish(mut self, format: Format, archive_size: u64, free_space: Option<u64>) -> Listing {
        // Liste chiffrée : rien de lu, total inconnu.
        let total = self
            .total
            .filter(|_| !(self.list_encrypted && self.count == 0));
        self.alerts.bomb = match total {
            Some(t) if free_space.is_some_and(|free| t > free) => Some(Bomb::FreeSpace),
            Some(t) if t >= BOMB_MIN && t / archive_size.max(1) > BOMB_RATIO => Some(Bomb::Ratio),
            _ if self.entry_ratio => Some(Bomb::EntryRatio),
            _ => None,
        };
        Listing {
            format,
            archive_size,
            entry_count: self.complete.then_some(self.count),
            total_size: total,
            entries: self.entries,
            truncated: self.truncated,
            list_encrypted: self.list_encrypted,
            multi_volume: self.multi_volume,
            alerts: self.alerts,
            files: self.files,
        }
    }
}

/// Chemin absolu, lettre de lecteur, chemin UNC ou composant `..`.
pub(crate) fn is_unsafe_path(path: &str) -> bool {
    let path = path.replace('\\', "/");
    let bytes = path.as_bytes();
    path.starts_with('/')
        || (bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic())
        || path.split('/').any(|c| c == "..")
}

/// L'extension du dernier composant désigne un programme ou un script.
pub(crate) fn is_executable(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    !stem.is_empty() && EXECUTABLE.contains(&ext.trim_end().to_ascii_lowercase().as_str())
}

/// Caractères de contrôle et de sens d'écriture (un nom « fdp.exe » écrit à l'envers)
/// remplacés par U+FFFD.
pub(crate) fn clean_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            let bidi = matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}');
            if c.is_control() || bidi {
                '\u{FFFD}'
            } else {
                c
            }
        })
        .collect()
}

/// Ce que les premiers octets annoncent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Zip,
    SevenZ,
    Rar4,
    Rar5,
    Tar,
    Gzip,
    Xz,
    Bzip2,
    Zstd,
    /// Rien de reconnu au début : peut-être un ZIP précédé d'un programme (auto-extractible).
    Unknown,
}

/// Octets du début regardés par [`sniff`].
pub(crate) const HEAD: usize = 512;

pub(crate) fn sniff(head: &[u8]) -> Kind {
    if head.starts_with(sevenz::SIGNATURE) {
        Kind::SevenZ
    } else if head.starts_with(rar::SIGNATURE5) {
        Kind::Rar5
    } else if head.starts_with(rar::SIGNATURE4) {
        Kind::Rar4
    } else if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
        Kind::Zip
    } else if head.starts_with(&[0x1F, 0x8B, 0x08]) {
        Kind::Gzip
    } else if head.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0x00]) {
        Kind::Xz
    } else if head.len() >= 4 && head.starts_with(b"BZh") && (b'1'..=b'9').contains(&head[3]) {
        Kind::Bzip2
    } else if head.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        Kind::Zstd
    } else if tar::is_header(head) {
        Kind::Tar
    } else {
        Kind::Unknown
    }
}

/// Ce que les premiers octets du fichier `path` annoncent (extraction par une règle, SPEC
/// §7.28, lot 3 : jamais d'après l'extension seule). Bloquant.
pub(crate) fn sniff_file(path: &Path) -> std::io::Result<Kind> {
    let mut head = Vec::with_capacity(HEAD);
    File::open(path)?.take(HEAD as u64).read_to_end(&mut head)?;
    Ok(sniff(&head))
}

/// Lit `len` octets à `at`, au plus ce que le fichier contient.
pub(crate) fn read_at<R: Read + Seek>(
    r: &mut R,
    at: u64,
    len: u64,
) -> Result<Vec<u8>, ArchiveError> {
    r.seek(SeekFrom::Start(at))?;
    let mut buf = Vec::with_capacity(usize::try_from(len.min(1 << 20)).unwrap_or(0));
    r.by_ref().take(len).read_to_end(&mut buf)?;
    if (buf.len() as u64) < len {
        return Err(damaged("fin du fichier inattendue"));
    }
    Ok(buf)
}

/// Contenu d'un fichier sur le disque. `name` sert au nom d'un fichier compressé seul ;
/// `free_space` à l'alerte de place libre. Bloquant : à lancer hors de la boucle.
pub fn list_file(path: &Path, free_space: Option<u64>) -> Result<Listing, ArchiveError> {
    list_file_with(path, free_space, None)
}

/// [`list_file`], avec le mot de passe d'une liste chiffrée (7z, SPEC §7.28, lot 2) : la
/// liste se déchiffre ; mot de passe faux : [`ArchiveError::BadPassword`]. Le mot de passe
/// des fichiers eux-mêmes se vérifie à part (`extract::verify_password`).
pub fn list_file_with(
    path: &Path,
    free_space: Option<u64>,
    password: Option<&Password>,
) -> Result<Listing, ArchiveError> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    list_open_file_with(File::open(path)?, &name, free_space, password)
}

/// Contenu d'une archive lue par position (accès de `extract::Input`) : `len` octets, au
/// nom `name`, avec les bornes d'un fichier de l'appareil.
pub fn list_reader_with<R: Read + Seek>(
    r: R,
    len: u64,
    name: &str,
    free_space: Option<u64>,
    password: Option<&Password>,
) -> Result<Listing, ArchiveError> {
    list_seekable_with(
        BufReader::new(r),
        len,
        name,
        free_space,
        MAX_LOCAL_DIRECTORY,
        MAX_7Z_UNPACKED,
        password,
    )
}

/// Contenu d'un fichier déjà ouvert : un fichier du disque, ou un document que l'hôte a
/// ouvert (SPEC §7.25, destinations documents d'Android). Bloquant, comme [`list_file`].
pub fn list_open_file(
    file: File,
    name: &str,
    free_space: Option<u64>,
) -> Result<Listing, ArchiveError> {
    list_open_file_with(file, name, free_space, None)
}

/// [`list_open_file`], avec le mot de passe d'une liste chiffrée.
pub fn list_open_file_with(
    file: File,
    name: &str,
    free_space: Option<u64>,
    password: Option<&Password>,
) -> Result<Listing, ArchiveError> {
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(ArchiveError::Unsupported("ce n'est pas un fichier".into()));
    }
    list_seekable_with(
        BufReader::new(file),
        metadata.len(),
        name,
        free_space,
        MAX_LOCAL_DIRECTORY,
        MAX_7Z_UNPACKED,
        password,
    )
}

/// Contenu d'une archive entière accessible par position (fichier, ou petit fichier
/// distant lu en une fois). `max_7z_header` : taille décompressée d'un en-tête 7z au-delà
/// de laquelle le contenu attend le téléchargement (lecture à distance).
fn list_seekable<R: Read + Seek>(
    r: R,
    len: u64,
    name: &str,
    free_space: Option<u64>,
    max_directory: u64,
    max_7z_header: u64,
) -> Result<Listing, ArchiveError> {
    list_seekable_with(r, len, name, free_space, max_directory, max_7z_header, None)
}

fn list_seekable_with<R: Read + Seek>(
    mut r: R,
    len: u64,
    name: &str,
    free_space: Option<u64>,
    max_directory: u64,
    max_7z_header: u64,
    password: Option<&Password>,
) -> Result<Listing, ArchiveError> {
    let head = read_at(&mut r, 0, len.min(HEAD as u64))?;
    let mut b = Builder::new();
    let format = match sniff(&head) {
        Kind::Zip | Kind::Unknown => {
            let tail_at = len.saturating_sub(zip::TAIL);
            let tail = read_at(&mut r, tail_at, len - tail_at)?;
            let dir = match zip::find_end(&tail, tail_at, len) {
                Ok(zip::End::Ready(dir)) => dir,
                Ok(zip::End::Zip64(at)) => {
                    zip::zip64_directory(&read_at(&mut r, at, zip::ZIP64_RECORD)?, at)?
                }
                Err(ArchiveError::Unsupported(_)) if sniff(&head) == Kind::Unknown => {
                    return Err(ArchiveError::Unsupported("format inconnu".into()));
                }
                Err(e) => return Err(e),
            };
            if dir.len > max_directory {
                return Err(damaged("répertoire central démesuré"));
            }
            b.multi_volume = dir.multi;
            let cd = read_at(&mut r, dir.start, dir.len)?;
            zip::read_directory(&cd, dir.entries, &mut b)?;
            Format::Zip
        }
        Kind::SevenZ => {
            let mut keys = password.map(crypto::SevenZKeys::new);
            match sevenz::load(&mut r, &head, len, max_7z_header, keys.as_mut())? {
                Some(bytes) => sevenz::read_header(&bytes, &mut b)?,
                None => b.list_encrypted = true,
            }
            Format::SevenZ
        }
        Kind::Rar4 | Kind::Rar5 => {
            r.seek(SeekFrom::Start(0))?;
            rar::list(&mut r, len, &mut b)?;
            Format::Rar
        }
        Kind::Tar => {
            r.seek(SeekFrom::Start(0))?;
            let deadline = Instant::now() + STREAM_TIME;
            tar::list(&mut tar::Seekable(r), &mut b, deadline)?;
            Format::Tar
        }
        kind @ (Kind::Gzip | Kind::Xz | Kind::Bzip2 | Kind::Zstd) => {
            r.seek(SeekFrom::Start(0))?;
            tar::list_compressed(r, kind, name, &mut b)?
        }
    };
    Ok(b.finish(format, len, free_space))
}

/// Jours depuis 1970 d'une date du calendrier grégorien.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Date et heure MS-DOS (ZIP, RAR 4), sans fuseau : millisecondes « comme UTC », à
/// convertir depuis l'heure locale (`RawEntry::local_time`).
fn dos_time(date: u16, time: u16) -> Option<i64> {
    let day = u32::from(date & 0x1F);
    let month = u32::from((date >> 5) & 0x0F);
    let year = 1980 + i64::from(date >> 9);
    let (hour, minute, second) = (
        i64::from(time >> 11),
        i64::from((time >> 5) & 0x3F),
        i64::from(time & 0x1F) * 2,
    );
    if day == 0 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(((days_from_civil(year, month, day) * 24 + hour) * 60 + minute) * 60_000 + second * 1000)
}

/// Date Windows (centaines de nanosecondes depuis 1601).
fn filetime(value: u64) -> Option<i64> {
    let ms = i64::try_from(value / 10_000).ok()?;
    let unix = ms - 11_644_473_600_000;
    (value != 0).then_some(unix)
}

/// Secondes depuis 1970, en millisecondes.
fn unix_seconds(value: i64) -> Option<i64> {
    value.checked_mul(1000)
}

/// CRC-32 (ZIP, 7z, RAR).
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(bytes);
    crc.sum()
}

/// Lecteur d'octets d'un en-tête, sans jamais dépasser sa fin.
#[derive(Debug, Clone)]
struct Cursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Cursor { buf, pos: 0 }
    }

    fn left(&self) -> usize {
        self.buf.len() - self.pos
    }

    fn take(&mut self, n: u64) -> Result<&'a [u8], ArchiveError> {
        let n = usize::try_from(n).map_err(|_| damaged("longueur démesurée"))?;
        if n > self.left() {
            return Err(damaged("en-tête plus court qu'annoncé"));
        }
        let out = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, ArchiveError> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> Result<u16, ArchiveError> {
        let b = self.take(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }

    fn u32(&mut self) -> Result<u32, ArchiveError> {
        let b = self.take(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn u64(&mut self) -> Result<u64, ArchiveError> {
        let b = self.take(8)?;
        let mut a = [0; 8];
        a.copy_from_slice(b);
        Ok(u64::from_le_bytes(a))
    }
}
