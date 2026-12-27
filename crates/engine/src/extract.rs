//! Extraction des archives (F-33, phase 10, SPEC §7.28) : une archive téléchargée devient un
//! dossier neuf à côté d'elle (ou un fichier, pour un fichier compressé seul), sans jamais
//! remplacer un fichier.
//!
//! Tout ou rien : l'archive s'extrait dans un dossier temporaire caché à côté de la
//! destination ([`staging_dir`]), chaque fichier contrôlé (taille annoncée, CRC), puis vidé
//! sur le disque ; le dossier ne prend son nom ([`commit`]) qu'à la fin. Une erreur laisse
//! le dossier temporaire à effacer ([`discard`]) : jamais de dossier à moitié extrait sous
//! le nom final.
//!
//! Les garde-fous de la section 7.25 s'appliquent à l'écriture : chemins dangereux et
//! liens jamais écrits, bombe de décompression refusée sans confirmation, et arrêt si un
//! fichier dépasse la taille que l'archive annonce, si le total dépasse le total annoncé,
//! ou si la place libre tombe sous [`MIN_FREE`]. Chaque nom passe par
//! [`sanitize`](crate::net::filename::sanitize) (points de tête gardés) ; deux entrées au
//! même nom une fois nettoyées sont numérotées. Sous Windows, chaque fichier reçoit la
//! marque du Web, comme le téléchargement (SPEC §8.1).
//!
//! Cette partie ne connaît ni la base ni le moteur : le moteur y ajoute le journal et les
//! réservations de noms, la CLI s'en sert telle quelle pour un fichier de la machine.

pub mod input;
pub mod keep;
mod sevenz;
mod tar;
#[cfg(test)]
pub(crate) mod tests;
mod zip;

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use crate::archive::{self, ArchiveError, Bomb, Format, Listing, Password, RawEntry};
use crate::io::{available_name_as, mark_from_internet};
use crate::net::filename::{NameRules, sanitize};
pub use input::Input;

/// Entrées au plus (au-delà : [`Cause::Entries`]).
pub const MAX_ENTRIES: u64 = 1_000_000;
/// Place libre gardée sur le volume de la destination.
pub const MIN_FREE: u64 = 64 << 20;
/// Octets écrits entre deux mesures de la place libre.
const SPACE_EVERY: u64 = 16 << 20;
/// Morceau copié d'un coup.
const CHUNK: usize = 256 * 1024;
/// Début du nom du dossier temporaire, caché.
pub const STAGING_PREFIX: &str = ".auro-extract-";

/// Un seul vidage du système de fichiers à la fin (`syncfs`) plutôt qu'un par fichier :
/// une archive de sources compte des dizaines de milliers de fichiers.
const SYNC_EACH_FILE: bool = !cfg!(target_os = "linux");

/// Cause d'un échec de l'extraction (`EXTRACT_FAILED`, `data.cause`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// Données abîmées : CRC, taille, flux compressé illisible.
    Damaged,
    /// Plus d'octets que l'archive n'en annonce (bombe de décompression).
    Size,
    /// Place libre sous [`MIN_FREE`], ou disque plein.
    DiskFull,
    /// Plus de [`MAX_ENTRIES`] entrées.
    Entries,
    /// Écriture refusée par le système.
    Io,
}

impl Cause {
    pub fn as_str(self) -> &'static str {
        match self {
            Cause::Damaged => "damaged",
            Cause::Size => "size",
            Cause::DiskFull => "disk_full",
            Cause::Entries => "entries",
            Cause::Io => "io",
        }
    }
}

impl std::fmt::Display for Cause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Échec de l'extraction.
#[derive(Debug, thiserror::Error)]
pub enum ExtractError {
    /// L'archive ne se lit pas (format, structure), ou ne s'extrait pas (RAR, volumes).
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error("extraction impossible ({cause}) : {detail}")]
    Failed { cause: Cause, detail: String },
    /// Bombe de décompression : extraction seulement après confirmation.
    #[error("bombe de décompression ({}) : confirmation demandée", .0.as_str())]
    Confirm(Bomb),
    /// Liste chiffrée, ou tous les fichiers chiffrés : rien ne s'extrait sans le mot de
    /// passe.
    #[error("archive protégée par mot de passe")]
    PasswordNeeded,
    #[error("extraction annulée")]
    Canceled,
}

impl ExtractError {
    /// Code du protocole (SPEC §7.28) et, pour `EXTRACT_FAILED`, sa cause.
    pub fn code(&self) -> (&'static str, Option<&'static str>) {
        match self {
            ExtractError::Archive(ArchiveError::Damaged(_)) => ("ARCHIVE_DAMAGED", None),
            ExtractError::Archive(ArchiveError::Io(e)) if e.kind() == io::ErrorKind::NotFound => {
                ("FILE_MISSING", None)
            }
            ExtractError::Archive(ArchiveError::Io(_)) => ("EXTRACT_FAILED", Some("io")),
            ExtractError::Archive(ArchiveError::BadPassword) => ("EXTRACT_BAD_PASSWORD", None),
            ExtractError::Archive(_) => ("ARCHIVE_UNSUPPORTED", None),
            ExtractError::Failed { cause, .. } => ("EXTRACT_FAILED", Some(cause.as_str())),
            ExtractError::Confirm(_) => ("EXTRACT_CONFIRM", None),
            ExtractError::PasswordNeeded => ("EXTRACT_PASSWORD_NEEDED", None),
            ExtractError::Canceled => ("EXTRACT_CANCELED", None),
        }
    }
}

pub(crate) fn failed(cause: Cause, detail: impl Into<String>) -> ExtractError {
    ExtractError::Failed {
        cause,
        detail: detail.into(),
    }
}

/// Données illisibles pendant la lecture d'une entrée.
fn damaged(detail: impl Into<String>) -> ExtractError {
    failed(Cause::Damaged, detail)
}

/// Écriture refusée par le système : disque plein, ou autre.
pub(crate) fn write_failed(e: &io::Error) -> ExtractError {
    if e.kind() == io::ErrorKind::StorageFull {
        failed(Cause::DiskFull, "disque plein")
    } else {
        failed(Cause::Io, e.to_string())
    }
}

/// Lecture de la structure pendant l'extraction : une archive qui se lisait à la liste
/// et plus maintenant est abîmée.
fn read_failed(e: ArchiveError) -> ExtractError {
    match e {
        ArchiveError::Io(e) => damaged(format!("lecture : {e}")),
        ArchiveError::Damaged(what) => damaged(what),
        other => ExtractError::Archive(other),
    }
}

/// Réglages d'une extraction.
#[derive(Debug, Clone)]
pub struct Options {
    /// La bombe de décompression signalée par la liste est acceptée.
    pub confirm: bool,
    /// Marque du Web sur chaque fichier (Windows).
    pub mark: bool,
    /// Place libre gardée.
    pub min_free: u64,
    /// Mot de passe des fichiers chiffrés (SPEC §7.28, lot 2), gardé en mémoire le temps de
    /// l'extraction seulement. Sans lui, les fichiers chiffrés sont sautés et comptés.
    pub password: Option<Password>,
    /// Dossier dont la place libre juge la bombe (alerte de la liste) : celui de l'archive
    /// par défaut ; le dossier d'attente pour un document (SPEC §7.28, lot 5).
    pub free_dir: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            confirm: false,
            mark: true,
            min_free: MIN_FREE,
            password: None,
            free_dir: None,
        }
    }
}

/// Arrêt et avancement, vus de l'extérieur.
pub struct Control<'a> {
    /// Mis à vrai : l'extraction s'arrête au morceau suivant ([`ExtractError::Canceled`]).
    pub cancel: &'a AtomicBool,
    /// Octets écrits depuis le début.
    pub progress: &'a (dyn Fn(u64) + Sync),
}

/// Ce que l'extraction a fait.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    /// Chemins dangereux, liens, fichiers spéciaux d'un TAR : jamais écrits.
    pub skipped_unsafe: u64,
    /// Fichiers chiffrés sans le mot de passe.
    pub skipped_encrypted: u64,
    /// Méthode de compression non prise en charge.
    pub skipped_method: u64,
    /// Noms changés par le nettoyage ou numérotés.
    pub renamed: u64,
    /// Programmes extraits.
    pub executables: u64,
}

impl Report {
    /// Résultat du protocole (`extract.updated`, champ `extract` des tâches).
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "files": self.files,
            "dirs": self.dirs,
            "bytes": self.bytes,
            "skippedUnsafe": self.skipped_unsafe,
            "skippedEncrypted": self.skipped_encrypted,
            "skippedMethod": self.skipped_method,
            "renamed": self.renamed,
            "executables": self.executables,
        })
    }
}

/// Dossier du fichier (le dossier courant pour un nom seul).
fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    }
}

/// Lit la liste et juge l'archive avant d'écrire quoi que ce soit : RAR et volumes
/// refusés, bombe sans confirmation ; mots de passe (SPEC §7.28, lot 2) : sans lui, liste
/// chiffrée ou tous les fichiers chiffrés refusés ([`ExtractError::PasswordNeeded`]) ; avec
/// lui, liste déchiffrée et mot de passe vérifié sur le premier fichier chiffré
/// ([`verify_password`]).
pub fn check(archive: &Path, opts: &Options) -> Result<Listing, ExtractError> {
    check_input(&Input::Path(archive.to_owned()), opts)
}

/// [`check`] d'une archive désignée par son chemin ou ouverte par l'hôte.
pub fn check_input(archive: &Input, opts: &Options) -> Result<Listing, ExtractError> {
    let free_dir = match (&opts.free_dir, archive.path()) {
        (Some(dir), _) => Some(dir.as_path()),
        (None, Some(path)) => Some(parent_dir(path)),
        (None, None) => None,
    };
    let free = free_dir.and_then(|dir| crate::io::free_space(dir).ok());
    let listing = {
        let r = archive.open().map_err(ArchiveError::Io)?;
        let len = r.len();
        archive::list_reader_with(r, len, &archive.name(), free, opts.password.as_ref())?
    };
    if listing.format == Format::Rar {
        return Err(ArchiveError::Unsupported("les archives RAR ne s'extraient pas".into()).into());
    }
    if listing.multi_volume {
        return Err(ArchiveError::Unsupported(
            "archive en plusieurs volumes : non prise en charge".into(),
        )
        .into());
    }
    match &opts.password {
        None if listing.list_encrypted || all_encrypted(&listing) => {
            return Err(ExtractError::PasswordNeeded);
        }
        None => {}
        Some(password) => verify_input(archive, listing.format, password)?,
    }
    if let Some(bomb) = listing.alerts.bomb
        && !opts.confirm
    {
        return Err(ExtractError::Confirm(bomb));
    }
    Ok(listing)
}

/// Tous les fichiers de l'archive sont chiffrés (et il y en a) : sans mot de passe, rien
/// ne s'extrairait.
fn all_encrypted(listing: &Listing) -> bool {
    listing.files > 0 && listing.alerts.encrypted >= listing.files
}

/// Vérifie `password` sur le premier fichier chiffré de l'archive, sans rien écrire : en-tête
/// de ZipCrypto, valeur de contrôle d'AES de WinZip, début du premier fichier d'un bloc
/// chiffré d'un 7z (son CRC s'il tient en [`VERIFY_BYTES`]). Faux :
/// [`ArchiveError::BadPassword`]. Rien de chiffré : rien à vérifier. Bloquant.
pub fn verify_password(
    archive: &Path,
    format: Format,
    password: &Password,
) -> Result<(), ExtractError> {
    verify_input(&Input::Path(archive.to_owned()), format, password)
}

/// [`verify_password`] d'une archive désignée par son chemin ou ouverte par l'hôte.
pub fn verify_input(
    archive: &Input,
    format: Format,
    password: &Password,
) -> Result<(), ExtractError> {
    match format {
        Format::Zip => zip::verify(archive, password),
        Format::SevenZ => sevenz::verify(archive, password),
        _ => Ok(()),
    }
}

/// Octets décodés au plus pour vérifier le mot de passe d'un 7z.
pub const VERIFY_BYTES: u64 = 16 << 20;

/// Une erreur de lecture dans des données chiffrées : sans code d'authentification
/// (ZipCrypto, 7z), un mot de passe faux et un fichier abîmé ne se distinguent pas.
fn bad_password_if_damaged(e: ExtractError) -> ExtractError {
    match e {
        ExtractError::Failed {
            cause: Cause::Damaged | Cause::Size,
            ..
        }
        | ExtractError::Archive(ArchiveError::Damaged(_)) => ArchiveError::BadPassword.into(),
        other => other,
    }
}

/// Dossier temporaire de l'extraction `id`, à côté de la destination (même volume : le
/// renommage final est atomique).
pub fn staging_dir(dest_dir: &Path, id: &str) -> PathBuf {
    dest_dir.join(format!("{STAGING_PREFIX}{id}"))
}

/// Contenu extrait dans le dossier temporaire, avant de prendre son nom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Staged {
    pub report: Report,
    /// Fichier compressé seul : son nom dans le dossier temporaire.
    single_file: Option<String>,
    /// Un seul dossier de tête : il devient le dossier neuf (pas de `photos/photos`).
    root_dir: Option<String>,
}

impl Staged {
    /// Ce qui prend le nom final : le fichier seul, le dossier de tête, ou le dossier
    /// temporaire lui-même.
    pub fn source(&self, staging: &Path) -> PathBuf {
        match (&self.single_file, &self.root_dir) {
            (Some(file), _) => staging.join(file),
            (None, Some(dir)) => staging.join(dir),
            (None, None) => staging.to_owned(),
        }
    }

    /// Un fichier (compressé seul), pas un dossier.
    pub fn is_file(&self) -> bool {
        self.single_file.is_some()
    }

    /// Nom voulu à côté de l'archive, avant numérotation.
    pub fn wanted_name(&self, archive_name: &str) -> String {
        match (&self.single_file, &self.root_dir) {
            (Some(file), _) => file.clone(),
            (None, Some(dir)) => dir.clone(),
            (None, None) => folder_name(archive_name),
        }
    }
}

/// Extensions d'archive retirées pour nommer le dossier ; les doubles d'abord.
const ARCHIVE_SUFFIXES: &[&str] = &[
    ".tar.gz",
    ".tar.xz",
    ".tar.bz2",
    ".tar.zst",
    ".tar.zstd",
    ".tgz",
    ".txz",
    ".tbz2",
    ".tbz",
    ".tzst",
    ".tar",
];

/// Nom du dossier tiré du nom de l'archive : sans son extension (`linux-6.8.tar.xz` →
/// `linux-6.8`), nettoyé.
pub fn folder_name(archive_name: &str) -> String {
    let lower = archive_name.to_lowercase();
    let stem = ARCHIVE_SUFFIXES
        .iter()
        .find(|s| lower.ends_with(*s) && lower.len() > s.len())
        // Les suffixes sont en ASCII : même longueur en minuscules.
        .map(|s| &archive_name[..archive_name.len() - s.len()])
        .or_else(|| {
            archive_name
                .rsplit_once('.')
                .map(|(stem, _)| stem)
                .filter(|stem| !stem.is_empty())
        })
        .unwrap_or(archive_name);
    clean_component(stem)
}

/// Extrait `archive` (déjà jugée par [`check`]) dans `staging`, dossier vide créé par
/// l'appelant. Bloquant : à lancer hors de la boucle. En cas d'erreur, `staging` reste à
/// effacer par [`discard`].
pub fn stage(
    archive: &Path,
    listing: &Listing,
    staging: &Path,
    opts: &Options,
    ctl: &Control<'_>,
) -> Result<Staged, ExtractError> {
    stage_input(
        &Input::Path(archive.to_owned()),
        listing,
        staging,
        opts,
        ctl,
    )
}

/// [`stage`] d'une archive désignée par son chemin ou ouverte par l'hôte.
pub fn stage_input(
    archive: &Input,
    listing: &Listing,
    staging: &Path,
    opts: &Options,
    ctl: &Control<'_>,
) -> Result<Staged, ExtractError> {
    let mut sink = Sink::new(staging, listing, opts, ctl)?;
    let single_file = match listing.format {
        Format::Zip => {
            zip::extract(archive, &mut sink)?;
            None
        }
        Format::Tar | Format::Gzip | Format::Xz | Format::Bzip2 | Format::Zstd => {
            let single_name = listing.entries.first().map(|e| e.path.clone());
            tar::extract(archive, listing.format, single_name, &mut sink)?
        }
        Format::SevenZ => {
            sevenz::extract(archive, &mut sink)?;
            None
        }
        Format::Rar => {
            return Err(
                ArchiveError::Unsupported("les archives RAR ne s'extraient pas".into()).into(),
            );
        }
    };
    let report = sink.finish()?;
    let root_dir = match single_file {
        Some(_) => None,
        None => only_dir(staging)?,
    };
    Ok(Staged {
        report,
        single_file,
        root_dir,
    })
}

/// Le seul élément de `dir`, si c'est un dossier.
fn only_dir(dir: &Path) -> Result<Option<String>, ExtractError> {
    let mut entries = fs::read_dir(dir).map_err(|e| write_failed(&e))?;
    let Some(first) = entries.next() else {
        return Ok(None);
    };
    if entries.next().is_some() {
        return Ok(None);
    }
    let first = first.map_err(|e| write_failed(&e))?;
    let is_dir = first.file_type().map_err(|e| write_failed(&e))?.is_dir();
    Ok(is_dir.then(|| first.file_name().to_string_lossy().into_owned()))
}

/// Donne au contenu extrait son nom final `dest` (pris par l'appelant, libre) : un
/// renommage, puis le dossier temporaire vide effacé.
pub fn commit(staging: &Path, staged: &Staged, dest: &Path) -> Result<(), ExtractError> {
    // Le moteur est seul à écrire dans ses dossiers de destination, et réserve le nom ; la
    // fenêtre entre ce test et le renommage ne concerne qu'un autre programme.
    if dest.try_exists().map_err(|e| write_failed(&e))? {
        return Err(failed(Cause::Io, "destination déjà prise"));
    }
    let source = staged.source(staging);
    fs::rename(&source, dest).map_err(|e| write_failed(&e))?;
    if source != staging {
        match fs::remove_dir(staging) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                tracing::warn!(erreur = %e, "dossier temporaire de l'extraction laissé");
            }
            _ => {}
        }
    }
    crate::io::sync_parent_dir(dest).map_err(|e| failed(Cause::Io, e.to_string()))?;
    Ok(())
}

/// Nom libre à côté de l'archive puis [`commit`] : pour la CLI, sans réservation en base.
pub fn place(
    staging: &Path,
    staged: &Staged,
    dest_dir: &Path,
    archive_name: &str,
) -> Result<PathBuf, ExtractError> {
    let name = staged.wanted_name(archive_name);
    let dest = dest_dir.join(available_name_as(dest_dir, &name, &[], staged.is_file()));
    commit(staging, staged, &dest)?;
    Ok(dest)
}

/// Efface le dossier temporaire d'une extraction ratée ou interrompue.
pub fn discard(staging: &Path) -> io::Result<()> {
    match fs::remove_dir_all(staging) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

/// Un composant de chemin de l'archive, nettoyé comme un nom venu d'un serveur, sauf ses
/// points de tête (`.gitignore` reste `.gitignore`).
fn clean_component(component: &str) -> String {
    let rest = component.trim_start_matches('.');
    let dots = &component[..component.len() - rest.len()];
    if rest.is_empty() || dots.is_empty() {
        return sanitize(component, NameRules::native());
    }
    let cleaned = sanitize(rest, NameRules::native());
    format!("{dots}{cleaned}")
}

/// Où et comment s'écrit le contenu : noms, dossiers, bornes, comptes.
struct Sink<'a> {
    root: PathBuf,
    /// Dossier de l'archive (chemin d'origine, nettoyé et replié) → dossier écrit.
    dirs: HashMap<String, PathBuf>,
    report: Report,
    clock: archive::Clock,
    opts: Options,
    ctl: &'a Control<'a>,
    /// Total annoncé par la liste, s'il est connu.
    limit: Option<u64>,
    /// Liste sans total (lecture coupée) et bombe non confirmée : borne par le taux.
    ratio_cap: Option<u64>,
    written: u64,
    since_space: u64,
    entries: u64,
}

impl<'a> Sink<'a> {
    fn new(
        root: &Path,
        listing: &Listing,
        opts: &Options,
        ctl: &'a Control<'a>,
    ) -> Result<Self, ExtractError> {
        let limit = listing.total_size.filter(|_| listing.entry_count.is_some());
        let ratio_cap = (limit.is_none() && !opts.confirm).then(|| {
            listing
                .archive_size
                .saturating_mul(archive::BOMB_RATIO)
                .max(archive::BOMB_MIN)
        });
        let sink = Sink {
            root: root.to_owned(),
            dirs: HashMap::new(),
            report: Report::default(),
            clock: archive::Clock::default(),
            opts: opts.clone(),
            ctl,
            limit,
            ratio_cap,
            written: 0,
            since_space: 0,
            entries: 0,
        };
        // Ce qui ne tiendra pas : refusé avant d'écrire.
        if let (Some(total), Ok(free)) = (limit, crate::io::free_space(root))
            && total.saturating_add(opts.min_free) > free
        {
            return Err(failed(Cause::DiskFull, "place libre insuffisante"));
        }
        sink.check_space()?;
        Ok(sink)
    }

    fn check_space(&self) -> Result<(), ExtractError> {
        match crate::io::free_space(&self.root) {
            Ok(free) if free < self.opts.min_free => {
                Err(failed(Cause::DiskFull, "place libre insuffisante"))
            }
            _ => Ok(()),
        }
    }

    fn check_cancel(&self) -> Result<(), ExtractError> {
        if self.ctl.cancel.load(Ordering::Relaxed) {
            return Err(ExtractError::Canceled);
        }
        Ok(())
    }

    /// Une entrée de plus.
    fn entry(&mut self) -> Result<(), ExtractError> {
        self.check_cancel()?;
        self.entries += 1;
        if self.entries > MAX_ENTRIES {
            return Err(failed(Cause::Entries, "trop d'entrées"));
        }
        Ok(())
    }

    /// Chemin d'une entrée en composants, ou `None` si elle ne s'écrit pas (chemin
    /// dangereux, lien : comptée) ; vide pour la racine (`./`).
    fn judge(&mut self, raw: &RawEntry) -> Option<Vec<String>> {
        if raw.link || archive::is_unsafe_path(&raw.path) {
            self.report.skipped_unsafe += 1;
            return None;
        }
        Some(
            raw.path
                .split(['/', '\\'])
                .filter(|c| !c.is_empty() && *c != ".")
                .map(str::to_owned)
                .collect(),
        )
    }

    /// Clé d'un dossier de l'archive : ses composants, repliés là où la casse ne compte pas.
    fn key(components: &[String]) -> String {
        crate::io::fold_name(&components.join("/"))
    }

    /// Le dossier écrit pour les composants `components` de l'archive, créé au besoin
    /// (et ses parents) ; numéroté si son nom est déjà pris par autre chose.
    fn dir(&mut self, components: &[String]) -> Result<PathBuf, ExtractError> {
        let mut parent = self.root.clone();
        for i in 0..components.len() {
            let key = Self::key(&components[..=i]);
            if let Some(done) = self.dirs.get(&key) {
                parent = done.clone();
                continue;
            }
            let wanted = clean_component(&components[i]);
            let mut renamed = wanted != components[i];
            let mut path = parent.join(&wanted);
            match fs::create_dir(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    let free = available_name_as(&parent, &wanted, &[], false);
                    path = parent.join(free);
                    fs::create_dir(&path).map_err(|e| write_failed(&e))?;
                    renamed = true;
                }
                Err(e) => return Err(write_failed(&e)),
            }
            self.report.dirs += 1;
            self.report.renamed += u64::from(renamed);
            self.dirs.insert(key, path.clone());
            parent = path;
        }
        Ok(parent)
    }

    /// Crée le fichier des composants `components` (le dernier est son nom), numéroté si
    /// le nom est pris : rien n'est remplacé.
    fn create(&mut self, components: &[String]) -> Result<(PathBuf, File), ExtractError> {
        let (name, dirs) = components.split_last().expect("au moins un composant");
        let parent = self.dir(dirs)?;
        let wanted = clean_component(name);
        let mut renamed = &wanted != name;
        let open = |path: &Path| OpenOptions::new().write(true).create_new(true).open(path);
        let mut path = parent.join(&wanted);
        let file = match open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                path = parent.join(available_name_as(&parent, &wanted, &[], true));
                renamed = true;
                open(&path).map_err(|e| write_failed(&e))?
            }
            Err(e) => return Err(write_failed(&e)),
        };
        self.report.renamed += u64::from(renamed);
        Ok((path, file))
    }

    /// Octets écrits de plus : bornes, place libre, avancement.
    fn add(&mut self, n: u64) -> Result<(), ExtractError> {
        self.written += n;
        if self.limit.is_some_and(|l| self.written > l) {
            return Err(failed(
                Cause::Size,
                "plus d'octets que l'archive n'en annonce",
            ));
        }
        if self.ratio_cap.is_some_and(|c| self.written > c) {
            return Err(failed(Cause::Size, "bombe de décompression"));
        }
        self.since_space += n;
        if self.since_space >= SPACE_EVERY {
            self.since_space = 0;
            self.check_space()?;
        }
        (self.ctl.progress)(self.written);
        Ok(())
    }

    /// Écrit un fichier depuis `data` : `expected` octets s'ils sont annoncés (ni plus ni
    /// moins), CRC-32 contrôlé s'il est donné. Rend son nom final.
    fn write_file(
        &mut self,
        raw: &RawEntry,
        components: &[String],
        data: &mut dyn Read,
        expected: Option<u64>,
        crc: Option<u32>,
    ) -> Result<String, ExtractError> {
        let (path, mut file) = self.create(components)?;
        let mut hasher = crc.map(|_| flate2::Crc::new());
        let mut buf = vec![0u8; CHUNK];
        let mut done = 0u64;
        loop {
            self.check_cancel()?;
            let n = match data.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(damaged(format!("données illisibles : {e}"))),
            };
            done += n as u64;
            if expected.is_some_and(|e| done > e) {
                return Err(failed(Cause::Size, "fichier plus grand qu'annoncé"));
            }
            if let Some(h) = &mut hasher {
                h.update(&buf[..n]);
            }
            file.write_all(&buf[..n]).map_err(|e| write_failed(&e))?;
            self.add(n as u64)?;
        }
        if expected.is_some_and(|e| done != e) {
            return Err(damaged("fichier plus court qu'annoncé"));
        }
        if let (Some(h), Some(want)) = (hasher, crc)
            && h.sum() != want
        {
            return Err(damaged("CRC différent"));
        }
        if SYNC_EACH_FILE {
            file.sync_data().map_err(|e| write_failed(&e))?;
        }
        drop(file);
        if self.opts.mark {
            mark_from_internet(&path);
        }
        // La date après la marque, dont l'écriture la changerait.
        if let Some(ms) = raw.modified_utc(&mut self.clock)
            && let Ok(ms) = u64::try_from(ms)
        {
            let when = UNIX_EPOCH + Duration::from_millis(ms);
            if let Err(e) = OpenOptions::new()
                .write(true)
                .open(&path)
                .and_then(|f| f.set_modified(when))
            {
                tracing::debug!(erreur = %e, "date d'un fichier extrait non posée");
            }
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.report.files += 1;
        self.report.bytes += done;
        self.report.executables += u64::from(archive::is_executable(&name));
        Ok(name)
    }

    /// Tout est écrit : vidé sur le disque.
    fn finish(self) -> Result<Report, ExtractError> {
        sync_tree(&self.root)?;
        Ok(self.report)
    }
}

/// Vide sur le disque tout ce que contient `root` : sous Linux, un `syncfs` du volume
/// (fichiers et dossiers) ; sous les autres Unix (Android), les fichiers l'ont été un à
/// un, puis chaque dossier ici ; sous Windows, le système journalise les dossiers.
fn sync_tree(root: &Path) -> Result<(), ExtractError> {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let dir = File::open(root).map_err(|e| write_failed(&e))?;
        // SAFETY : descripteur ouvert, tenu par `dir` pendant l'appel.
        if unsafe { libc::syncfs(dir.as_raw_fd()) } != 0 {
            return Err(write_failed(&io::Error::last_os_error()));
        }
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        fn walk(dir: &Path) -> io::Result<()> {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                if entry.file_type()?.is_dir() {
                    walk(&entry.path())?;
                }
            }
            File::open(dir)?.sync_all()
        }
        walk(root).map_err(|e| write_failed(&e))?;
    }
    #[cfg(windows)]
    let _ = root;
    Ok(())
}
