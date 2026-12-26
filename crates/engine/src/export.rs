//! Destination document (SPEC §7.5 bis, Android, conception du 2026-12-13).
//!
//! Un dossier du sélecteur de stockage d'Android qui ne se traduit pas en chemin écrivable
//! (carte SD, Nextcloud, Drive…) devient une destination document : la tâche se télécharge
//! dans le dossier d'attente de l'application, comme une autre, puis, en `post_processing`,
//! le moteur copie le fichier dans un document que l'hôte crée ([`DocumentHost`]). Le moteur
//! n'ouvre jamais un document lui-même.
//!
//! Le journal est la ligne `task_exports` (`store::exports`) : l'adresse du document y est
//! écrite avant la première écriture ; la copie faite s'enregistre avec la fin de la tâche ;
//! le fichier d'attente n'est effacé qu'ensuite ([`recover`] finit cet effacement après un
//! arrêt). Un document partiel (arrêt, échec) est effacé avant de recommencer la copie,
//! depuis le début. Seule fenêtre sans journal : un arrêt entre la création du document et
//! l'enregistrement de son adresse laisse un document vide, que la copie suivante ne
//! connaît pas (elle en crée un autre, « (1) » ajouté par le fournisseur).
//!
//! Relecture (décision du 2026-12-14) : sur le stockage de l'appareil, le document copié est
//! relu, cache du système oublié, et son SHA-256 comparé à celui de la copie ; une carte
//! défectueuse (essai de l'étape C : carte contrefaite) donne un échec, pas un fichier abîmé.

use std::fmt;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rusqlite::Connection;
use tokio::sync::watch;

use crate::store::StoreError;
use crate::store::exports::{self, ExportState, MAX_LABEL, MAX_TREE_URI};
use crate::store::tasks::{Change, TaskState, change_state, load_task};
use crate::transfer::{Outcome, Progress, TransferError};

/// Code d'échec d'une copie vers une destination document (SPEC §6.8).
pub const FAILED: &str = "EXPORT_FAILED";

/// Morceau lu puis écrit d'un seul flux.
const CHUNK: usize = 1 << 20;

/// Intervalle des avancements annoncés pendant la copie.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

/// Intervalle des octets copiés notés en base (indication pour l'affichage).
const SAVE_EVERY: Duration = Duration::from_secs(2);

/// Un document créé par l'hôte, ouvert en écriture.
pub struct Created {
    /// Adresse du document (`content://…`).
    pub uri: String,
    /// Son nom réel : le fournisseur ajoute « (1) » si le nom demandé est pris.
    pub name: String,
    /// Descripteur ouvert en écriture, au début d'un document vide. Écrit d'un seul flux :
    /// la plupart des fournisseurs refusent l'écriture positionnée.
    pub file: File,
}

/// Les documents de l'hôte : l'application Android, par JNI (`auro-android`), ou un dossier
/// ordinaire dans les tests ([`FolderHost`]). Appelé hors de la boucle du planificateur
/// (fils bloquants) : un fournisseur en ligne peut prendre son temps.
pub trait DocumentHost: Send + Sync {
    /// Crée dans l'arbre `tree_uri` (ou dans un dossier de l'arbre, adresse rendue par
    /// [`DocumentHost::create_dir`]) un document au nom `name`, sans jamais en écraser un
    /// autre.
    fn create(&self, tree_uri: &str, name: &str) -> io::Result<Created>;
    /// Crée dans l'arbre ou le dossier `parent` un dossier au nom `name` (extraction,
    /// SPEC §7.28, lot 5) : rend son adresse et son nom réel. Nom pris : erreur
    /// `AlreadyExists` ou nom changé par le fournisseur, jamais un dossier existant rendu.
    fn create_dir(&self, parent: &str, name: &str) -> io::Result<Named>;
    /// Renomme un document ou un dossier : rend sa nouvelle adresse et son nom réel. Nom
    /// pris : erreur `AlreadyExists` ou nom changé par le fournisseur, jamais un autre
    /// document remplacé.
    fn rename(&self, document_uri: &str, name: &str) -> io::Result<Named>;
    /// Adresse de l'enfant `name` de l'arbre ou du dossier `parent`, s'il existe.
    fn find(&self, parent: &str, name: &str) -> io::Result<Option<String>>;
    /// Efface un document, ou un dossier avec son contenu ; un document déjà absent n'est
    /// pas une erreur.
    fn delete(&self, document_uri: &str) -> io::Result<()>;
    /// Taille d'un document ; `None` quand le fournisseur ne la donne pas de façon sûre.
    fn size(&self, document_uri: &str) -> io::Result<Option<u64>>;
    /// Ouvre un document en lecture, pour la relecture après la copie ; `None` quand le
    /// fournisseur ne le relit pas de façon sûre (en ligne : le fichier part après la
    /// fermeture). Seul le stockage de l'appareil est relu.
    fn open_read(&self, document_uri: &str) -> io::Result<Option<File>>;
    /// Le document existe-t-il encore (`present` de la bibliothèque, phase 10) ? `None` quand
    /// le fournisseur ne le dit pas de façon sûre.
    fn exists(&self, document_uri: &str) -> io::Result<Option<bool>>;
    /// L'arbre qui contient le document, d'après son adresse (où va son extraction,
    /// SPEC §7.28, lot 5) : `content://<fournisseur>/tree/<arbre>/document/<document>` →
    /// `content://<fournisseur>/tree/<arbre>`. `None` pour une autre adresse.
    fn tree_of(&self, document_uri: &str) -> Option<String> {
        let (tree, document) = document_uri.split_once("/document/")?;
        (tree.starts_with("content://") && tree.contains("/tree/") && !document.is_empty())
            .then(|| tree.to_owned())
    }
}

/// Un document ou un dossier nommé par l'hôte : son adresse et son nom réel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub uri: String,
    pub name: String,
}

/// Ce que l'hôte offre aux destinations documents : ses documents et le dossier d'attente.
#[derive(Clone)]
pub struct Documents {
    pub host: Arc<dyn DocumentHost>,
    /// Dossier d'attente des téléchargements (`<dossier de l'application>/attente`).
    pub staging: PathBuf,
    /// Essais seulement : pause après chaque morceau copié, pour que les arrêts du banc de
    /// reprise tombent pendant la copie (`aurod --fake-documents-pace-ms`).
    pub pace: Option<Duration>,
}

impl fmt::Debug for Documents {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Documents")
            .field("staging", &self.staging)
            .field("pace", &self.pace)
            .finish_non_exhaustive()
    }
}

/// Vérifie une destination document de `task.add` : une adresse `content://` d'arbre, et un
/// nom lisible de 1 à 200 caractères, sans caractère de contrôle.
pub fn check_destination(tree_uri: &str, label: &str) -> Result<(), String> {
    if !tree_uri.starts_with("content://")
        || tree_uri.len() > MAX_TREE_URI
        || tree_uri.chars().any(char::is_control)
    {
        return Err(format!(
            "destTree : une adresse content:// de {MAX_TREE_URI} octets au plus"
        ));
    }
    let chars = label.chars().count();
    if chars == 0 || chars > MAX_LABEL || label.chars().any(char::is_control) {
        return Err(format!("destLabel : de 1 à {MAX_LABEL} caractères"));
    }
    Ok(())
}

/// Ce que la copie a donné.
#[derive(Debug)]
pub enum Copied {
    /// Copie faite, tâche `completed`.
    Done(Outcome),
    /// Échec enregistré : tâche `failed`, `EXPORT_FAILED`, fichier gardé dans le dossier
    /// d'attente.
    Failed(Outcome),
    /// Arrêt du moteur : tâche toujours `post_processing`, copie refaite au démarrage.
    Stopped,
}

/// Copie le fichier d'une tâche en `post_processing` vers sa destination document, puis la
/// termine. N'enregistre que l'échec et la fin.
pub async fn run(
    conn: &mut Connection,
    documents: Option<&Documents>,
    task_id: &str,
    stop: &mut watch::Receiver<bool>,
    on_progress: &mut (dyn FnMut(Progress) + Send),
) -> Result<Copied, TransferError> {
    let task = load_task(conn, task_id)?;
    let Some(export) = task.export.clone() else {
        return Err(
            StoreError::BadValue(format!("tâche {task_id} : aucune destination document")).into(),
        );
    };
    let Some(documents) = documents else {
        return fail(
            conn,
            task_id,
            "cet appareil n'ouvre pas les documents".into(),
        );
    };
    let host = Arc::clone(&documents.host);
    // Document partiel d'une copie interrompue : effacé avant de recommencer.
    if export.state == ExportState::Copying {
        if let Some(uri) = export.document_uri.clone() {
            let deleted = blocking({
                let host = Arc::clone(&host);
                move || host.delete(&uri)
            })
            .await;
            if let Err(e) = deleted {
                return fail(
                    conn,
                    task_id,
                    format!("document partiel impossible à effacer : {e}"),
                );
            }
        }
        exports::reset(conn, task_id)?;
    }
    let path = crate::postproc::final_path(conn, task_id)?;
    let name = task.file_name.clone().unwrap_or_default();
    let total = match std::fs::metadata(&path) {
        Ok(m) if m.is_file() => m.len(),
        Ok(_) => {
            return fail(
                conn,
                task_id,
                "le fichier d'attente n'est pas un fichier".into(),
            );
        }
        Err(e) => return fail(conn, task_id, format!("fichier d'attente illisible : {e}")),
    };
    exports::begin(conn, task_id)?;
    let created = blocking({
        let (host, tree, name) = (Arc::clone(&host), export.tree_uri.clone(), name.clone());
        move || host.create(&tree, &name)
    })
    .await;
    let Created {
        uri,
        name: real_name,
        file,
    } = match created {
        Ok(created) => created,
        Err(e) => {
            exports::reset(conn, task_id)?;
            return fail(
                conn,
                task_id,
                format!("création du document impossible : {e}"),
            );
        }
    };
    // Le journal avant la première écriture.
    exports::set_document(conn, task_id, &uri, &real_name)?;
    tracing::info!(tache = %task_id, octets = total, "copie vers le document");

    let done = Arc::new(AtomicU64::new(0));
    let cancel = Arc::new(AtomicBool::new(false));
    let pace = documents.pace;
    let mut work = tokio::task::spawn_blocking({
        let (done, cancel) = (Arc::clone(&done), Arc::clone(&cancel));
        move || copy(&path, file, 0, &done, &cancel, pace)
    });
    let report = |copied: u64| Progress {
        received: total,
        total: Some(total),
        connections: 0,
        segments: Arc::from([]),
        verified: None,
        uploaded: None,
        upload_bps: None,
        seeding: false,
        merging: false,
        site: None,
        exported: Some(copied),
        seeded_ms: None,
    };
    on_progress(report(0));
    let mut saved = Instant::now();
    let mut tick = tokio::time::interval(PROGRESS_EVERY);
    tick.tick().await;
    let copied = loop {
        tokio::select! {
            result = &mut work => break result.unwrap_or_else(|e| Err(io::Error::other(e))),
            _ = tick.tick() => {
                let now = done.load(Ordering::Relaxed);
                on_progress(report(now));
                if saved.elapsed() >= SAVE_EVERY {
                    saved = Instant::now();
                    exports::set_done_bytes(conn, task_id, now)?;
                }
            }
            () = stopped(stop) => {
                cancel.store(true, Ordering::Relaxed);
                let _ = (&mut work).await;
                forget_partial(conn, &host, task_id, &uri).await?;
                tracing::info!(tache = %task_id, "copie arrêtée avec le moteur");
                return Ok(Copied::Stopped);
            }
        }
    };
    let (copied, digest) = match copied {
        Ok(copied) => copied,
        Err(e) => {
            forget_partial(conn, &host, task_id, &uri).await?;
            return fail(conn, task_id, format!("copie impossible : {e}"));
        }
    };
    if copied != total {
        forget_partial(conn, &host, task_id, &uri).await?;
        return fail(
            conn,
            task_id,
            format!(
                "le fichier d'attente a changé pendant la copie ({copied} octets lus sur {total})"
            ),
        );
    }
    // Contrôle de la taille, quand le fournisseur la donne.
    let size = blocking({
        let (host, uri) = (Arc::clone(&host), uri.clone());
        move || host.size(&uri)
    })
    .await;
    match size {
        Ok(Some(size)) if size != total => {
            forget_partial(conn, &host, task_id, &uri).await?;
            return fail(
                conn,
                task_id,
                format!("le document fait {size} octets au lieu de {total}"),
            );
        }
        Ok(_) => {}
        Err(e) => tracing::warn!(tache = %task_id, erreur = %e, "taille du document illisible"),
    }
    on_progress(report(total));
    // Relecture du document (stockage de l'appareil seulement) : son empreinte face à
    // celle de la copie.
    let opened = blocking({
        let (host, uri) = (Arc::clone(&host), uri.clone());
        move || host.open_read(&uri)
    })
    .await;
    match opened {
        Ok(Some(document)) => {
            let mut reread = tokio::task::spawn_blocking({
                let cancel = Arc::clone(&cancel);
                move || hash(document, &cancel)
            });
            let reread = tokio::select! {
                result = &mut reread => result.unwrap_or_else(|e| Err(io::Error::other(e))),
                () = stopped(stop) => {
                    cancel.store(true, Ordering::Relaxed);
                    let _ = (&mut reread).await;
                    forget_partial(conn, &host, task_id, &uri).await?;
                    tracing::info!(tache = %task_id, "relecture arrêtée avec le moteur");
                    return Ok(Copied::Stopped);
                }
            };
            let detail = match reread {
                Ok((read, again)) if read == total && again == digest => None,
                Ok((read, _)) if read != total => Some(format!(
                    "le document relu fait {read} octets au lieu de {total}"
                )),
                Ok(_) => Some(
                    "le document relu diffère du fichier copié : support défectueux ?".to_owned(),
                ),
                Err(e) => Some(format!("relecture du document impossible : {e}")),
            };
            if let Some(detail) = detail {
                forget_partial(conn, &host, task_id, &uri).await?;
                return fail(conn, task_id, detail);
            }
            tracing::info!(tache = %task_id, "document relu, empreinte juste");
        }
        Ok(None) => {}
        Err(e) => {
            forget_partial(conn, &host, task_id, &uri).await?;
            return fail(
                conn,
                task_id,
                format!("relecture du document impossible : {e}"),
            );
        }
    }
    exports::finish(conn, task_id, total)?;
    tracing::info!(tache = %task_id, "copie vers le document faite");
    // Après la fin enregistrée : la tâche désigne désormais le document.
    remove_staged(&crate::postproc::final_path(conn, task_id)?);
    Ok(Copied::Done(Outcome::Completed(PathBuf::from(uri))))
}

/// Empreinte SHA-256.
pub(crate) type Digest = [u8; 32];

fn sha256() -> aws_lc_rs::digest::Context {
    aws_lc_rs::digest::Context::new(&aws_lc_rs::digest::SHA256)
}

fn finish_sha256(context: aws_lc_rs::digest::Context) -> Digest {
    let mut digest = [0u8; 32];
    digest.copy_from_slice(context.finish().as_ref());
    digest
}

/// Copie `from` dans `to`, d'un seul flux, puis vide et ferme le document. Rend les octets
/// lus et leur SHA-256 ; s'arrête sur `cancel`. `done` reçoit `base` plus les octets copiés. `pace` : pause après chaque morceau
/// (essais).
pub(crate) fn copy(
    from: &Path,
    mut to: File,
    base: u64,
    done: &AtomicU64,
    cancel: &AtomicBool,
    pace: Option<Duration>,
) -> io::Result<(u64, Digest)> {
    let mut source = File::open(from)?;
    let mut buffer = vec![0u8; CHUNK];
    let mut copied = 0u64;
    let mut context = sha256();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "copie arrêtée"));
        }
        let n = match source.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        to.write_all(&buffer[..n])?;
        context.update(&buffer[..n]);
        copied += n as u64;
        done.store(base + copied, Ordering::Relaxed);
        if let Some(pace) = pace {
            std::thread::sleep(pace);
        }
    }
    to.flush()?;
    // Un fournisseur en ligne donne un tube, qu'on ne vide pas : sa fermeture suffit.
    match to.sync_all() {
        Ok(()) => {}
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::Unsupported
            ) => {}
        Err(e) => return Err(e),
    }
    drop(to);
    Ok((copied, finish_sha256(context)))
}

/// Relit un document en entier : octets lus et leur SHA-256 ; s'arrête sur `cancel`. Le
/// système oublie d'abord les pages du document en cache (vidées sur disque par la copie),
/// pour lire le support plutôt que la mémoire.
pub(crate) fn hash(mut document: File, cancel: &AtomicBool) -> io::Result<(u64, Digest)> {
    forget_cache(&document);
    let mut buffer = vec![0u8; CHUNK];
    let mut read = 0u64;
    let mut context = sha256();
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "relecture arrêtée",
            ));
        }
        let n = match document.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        context.update(&buffer[..n]);
        read += n as u64;
    }
    Ok((read, finish_sha256(context)))
}

/// Demande au système d'oublier les pages en cache du fichier (`POSIX_FADV_DONTNEED`) ;
/// sans effet ailleurs qu'Unix. Un refus n'empêche pas la relecture.
fn forget_cache(file: &File) {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: descripteur ouvert, gardé par `file` pendant l'appel ; aucun pointeur.
        let code =
            unsafe { libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
        if code != 0 {
            tracing::debug!(code, "cache du document non oublié");
        }
    }
    #[cfg(not(unix))]
    let _ = file;
}

/// Efface le document partiel et remet la copie à faire ; si l'hôte ne peut pas l'effacer,
/// la ligne garde son adresse, et la copie suivante (ou le retrait) réessaiera.
async fn forget_partial(
    conn: &mut Connection,
    host: &Arc<dyn DocumentHost>,
    task_id: &str,
    uri: &str,
) -> Result<(), StoreError> {
    let deleted = blocking({
        let (host, uri) = (Arc::clone(host), uri.to_owned());
        move || host.delete(&uri)
    })
    .await;
    match deleted {
        Ok(()) => exports::reset(conn, task_id),
        Err(e) => {
            tracing::warn!(tache = %task_id, erreur = %e, "document partiel impossible à effacer");
            Ok(())
        }
    }
}

/// Efface le fichier d'attente d'une copie faite (et son `.part`, s'il en reste un).
fn remove_staged(path: &Path) {
    for path in [path.to_path_buf(), crate::io::part_path(path)] {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                tracing::warn!(chemin = %path.display(), erreur = %e, "fichier d'attente impossible à effacer")
            }
        }
    }
}

/// Fichiers d'attente des tâches dont la copie est faite, laissés par un arrêt entre la fin
/// enregistrée et leur effacement : effacés au démarrage, avant toute exécution.
pub fn recover(conn: &Connection) -> Result<(), StoreError> {
    for task_id in exports::done_tasks(conn)? {
        let task = load_task(conn, &task_id)?;
        if let Some(name) = &task.file_name {
            remove_staged(&Path::new(&task.dest_dir).join(name));
        }
    }
    Ok(())
}

/// Efface les fichiers d'attente d'une tâche qui part ou repart de zéro (retrait,
/// retéléchargement) : ce ne sont jamais des fichiers de l'utilisateur.
pub fn remove_staging_files(task: &crate::store::tasks::TaskRow) {
    if let (Some(_), Some(name)) = (&task.export, &task.file_name) {
        remove_staged(&Path::new(&task.dest_dir).join(name));
    }
}

/// Efface un document par l'hôte, hors de la boucle, sans attendre : retrait avec les
/// fichiers, retéléchargement avec les fichiers.
pub fn delete_later(documents: Option<&Documents>, task_id: &str, document_uri: String) {
    let Some(documents) = documents else {
        return;
    };
    let host = Arc::clone(&documents.host);
    let task_id = task_id.to_owned();
    tokio::task::spawn_blocking(move || {
        if let Err(e) = host.delete(&document_uri) {
            tracing::warn!(tache = %task_id, erreur = %e, "document impossible à effacer");
        }
    });
}

fn fail(conn: &mut Connection, task_id: &str, detail: String) -> Result<Copied, TransferError> {
    tracing::warn!(tache = %task_id, code = FAILED, "copie vers le document en échec");
    let change = Change {
        error: Some((FAILED, &detail)),
        ..Change::to(TaskState::Failed)
    };
    change_state(conn, task_id, &change)?;
    Ok(Copied::Failed(Outcome::Failed {
        code: FAILED,
        detail,
    }))
}

/// Un appel bloquant à l'hôte, hors du fil asynchrone.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|e| Err(io::Error::other(e)))
}

/// Attend une demande d'arrêt ; jamais si l'émetteur a disparu.
async fn stopped(stop: &mut watch::Receiver<bool>) {
    if stop.wait_for(|s| *s).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Préfixe des adresses de [`FolderHost`].
pub const FOLDER_SCHEME: &str = "content://auro.dossier/";

/// Hôte de documents fait d'un dossier ordinaire : tests, et `aurod --fake-documents` du banc
/// de reprise. L'arbre `content://auro.dossier/<chemin>` est le dossier `<racine>/<chemin>`.
#[derive(Debug)]
pub struct FolderHost {
    root: PathBuf,
    /// Pannes simulées (tests).
    pub faults: std::sync::Mutex<Faults>,
}

/// Pannes simulées de [`FolderHost`].
#[derive(Debug, Default, Clone)]
pub struct Faults {
    /// Création refusée.
    pub create: bool,
    /// Document rendu en lecture seule : la première écriture échoue.
    pub write: bool,
    /// Effacement refusé.
    pub delete: bool,
    /// Taille annoncée à la place de la vraie.
    pub size: Option<u64>,
    /// Fournisseur en ligne : pas de relecture.
    pub online: bool,
    /// Support défectueux : le premier octet du document est changé avant sa relecture.
    pub damage: bool,
    /// Renommage refusé.
    pub rename: bool,
}

impl FolderHost {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        FolderHost {
            root: root.into(),
            faults: std::sync::Mutex::default(),
        }
    }

    /// Adresse de l'arbre du sous-dossier `relative` de la racine.
    pub fn tree(relative: &str) -> String {
        format!("{FOLDER_SCHEME}{relative}")
    }

    fn faults(&self) -> Faults {
        self.faults.lock().map(|f| f.clone()).unwrap_or_default()
    }

    /// Chemin d'une adresse, sous la racine seulement.
    pub fn path(&self, uri: &str) -> io::Result<PathBuf> {
        let relative = uri
            .strip_prefix(FOLDER_SCHEME)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "adresse inconnue"))?;
        let mut path = self.root.clone();
        for part in relative.split('/').filter(|p| !p.is_empty()) {
            if part == "." || part == ".." || part.contains('\\') {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "adresse refusée",
                ));
            }
            path.push(part);
        }
        Ok(path)
    }
}

impl DocumentHost for FolderHost {
    fn create(&self, tree_uri: &str, name: &str) -> io::Result<Created> {
        if self.faults().create {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "permission perdue",
            ));
        }
        let dir = self.path(tree_uri)?;
        if !dir.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "dossier absent"));
        }
        let (stem, ext) = match name.rsplit_once('.') {
            Some((stem, ext)) if !stem.is_empty() => (stem, format!(".{ext}")),
            _ => (name, String::new()),
        };
        for n in 0..1000 {
            let candidate = if n == 0 {
                name.to_owned()
            } else {
                format!("{stem} ({n}){ext}")
            };
            let path = dir.join(&candidate);
            match File::options().write(true).create_new(true).open(&path) {
                Ok(file) => {
                    let file = if self.faults().write {
                        drop(file);
                        File::open(&path)?
                    } else {
                        file
                    };
                    let uri = format!("{}/{candidate}", tree_uri.trim_end_matches('/'));
                    return Ok(Created {
                        uri,
                        name: candidate,
                        file,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "trop de documents de ce nom",
        ))
    }

    fn create_dir(&self, parent: &str, name: &str) -> io::Result<Named> {
        if self.faults().create {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "permission perdue",
            ));
        }
        check_child_name(name)?;
        let dir = self.path(parent)?;
        if !dir.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "dossier absent"));
        }
        std::fs::create_dir(dir.join(name))?;
        Ok(Named {
            uri: child_uri(parent, name),
            name: name.to_owned(),
        })
    }

    fn rename(&self, document_uri: &str, name: &str) -> io::Result<Named> {
        if self.faults().rename {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "renommage refusé",
            ));
        }
        check_child_name(name)?;
        let from = self.path(document_uri)?;
        let parent = self
            .tree_of(document_uri)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "adresse sans dossier"))?;
        let to = self.path(&parent)?.join(name);
        // Jamais un autre document remplacé (le renommage d'un fichier le remplacerait).
        if to.try_exists()? {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "nom pris"));
        }
        std::fs::rename(&from, &to)?;
        Ok(Named {
            uri: child_uri(&parent, name),
            name: name.to_owned(),
        })
    }

    fn find(&self, parent: &str, name: &str) -> io::Result<Option<String>> {
        check_child_name(name)?;
        let path = self.path(parent)?.join(name);
        Ok(path.try_exists()?.then(|| child_uri(parent, name)))
    }

    fn delete(&self, document_uri: &str) -> io::Result<()> {
        if self.faults().delete {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "effacement refusé",
            ));
        }
        let path = self.path(document_uri)?;
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match removed {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }

    fn size(&self, document_uri: &str) -> io::Result<Option<u64>> {
        if let Some(size) = self.faults().size {
            return Ok(Some(size));
        }
        Ok(Some(std::fs::metadata(self.path(document_uri)?)?.len()))
    }

    fn open_read(&self, document_uri: &str) -> io::Result<Option<File>> {
        let faults = self.faults();
        if faults.online {
            return Ok(None);
        }
        let path = self.path(document_uri)?;
        if faults.damage {
            let mut file = File::options().read(true).write(true).open(&path)?;
            let mut first = [0u8; 1];
            if file.read(&mut first)? == 1 {
                use std::io::{Seek, SeekFrom};
                file.seek(SeekFrom::Start(0))?;
                file.write_all(&[first[0] ^ 0xff])?;
            }
        }
        File::open(path).map(Some)
    }

    fn exists(&self, document_uri: &str) -> io::Result<Option<bool>> {
        if self.faults().online {
            return Ok(None);
        }
        Ok(Some(self.path(document_uri)?.is_file()))
    }

    /// Le dossier qui contient le document : son adresse sans le dernier composant.
    fn tree_of(&self, document_uri: &str) -> Option<String> {
        let relative = document_uri.strip_prefix(FOLDER_SCHEME)?;
        let (dir, name) = relative.trim_end_matches('/').rsplit_once('/')?;
        (!name.is_empty() && !dir.is_empty()).then(|| format!("{FOLDER_SCHEME}{dir}"))
    }
}

/// Adresse de l'enfant `name` d'une adresse de [`FolderHost`].
fn child_uri(parent: &str, name: &str) -> String {
    format!("{}/{name}", parent.trim_end_matches('/'))
}

/// Un nom d'enfant de [`FolderHost`] : un seul composant.
fn check_child_name(name: &str) -> io::Result<()> {
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "nom refusé"));
    }
    Ok(())
}

pub mod tree;

#[cfg(test)]
mod tests;
