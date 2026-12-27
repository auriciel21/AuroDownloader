//! Extractions des archives dans le moteur (SPEC §7.28).
//!
//! La poignée juge l'archive (liste lue, bombe confirmée ou refusée) hors de la boucle,
//! puis la boucle note l'extraction (`queued`) et la lance quand une place se libère
//! ([`EXTRACTIONS`] à la fois) : `running` est noté avant de créer le dossier temporaire,
//! l'écriture se fait hors de la boucle (`extract::stage`), et sa fin revient à la boucle,
//! qui réserve le nom final, note `committing`, renomme, puis termine l'extraction dans la
//! transaction qui efface la réservation. Une erreur efface le dossier temporaire (hors de
//! la boucle, avant d'annoncer la fin).
//!
//! À l'arrêt du moteur, les extractions en cours s'arrêtent au morceau suivant et finissent
//! `interrupted`, comme celles en attente ; au démarrage ([`recover`]), avant la reprise des
//! réservations de noms, une extraction laissée en route par un arrêt brutal est finie si
//! son renommage était fait, sinon son dossier temporaire est effacé.
//!
//! Archive dans un document (SPEC §7.28, lot 5) : lue par l'hôte, extraite dans le dossier
//! d'attente de l'application, puis copiée dans l'arborescence de l'archive
//! (`export::tree`, hors de la boucle, à la même place parmi les [`EXTRACTIONS`]) sous un
//! dossier caché, qui prend son nom à la fin ; la copie est l'étape `committing`, et le
//! dossier caché qu'un arrêt laisse est effacé au démarrage.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::{ArchiveFile, Command, Engine, EngineError, Event, Scheduler};
use crate::archive::{ArchiveError, Listing, Password};
use crate::export::{Documents, Named};
use crate::extract::keep::{self, Outcome, Stamp};
use crate::extract::{self, ExtractError, Input, Staged};
use crate::store::extractions::{self, ExtractFailure, ExtractState, Extraction, NewExtraction};
use crate::store::{self, StoreError, history, tasks};

#[cfg(test)]
mod tests;

/// Extractions à la fois ; les suivantes attendent.
pub const EXTRACTIONS: usize = 2;
/// Extractions en attente au plus : chacune garde la liste de son archive en mémoire (audit
/// de la phase 10, Q6).
pub const MAX_WAITING: usize = 100;
/// Avancement annoncé au plus aussi souvent.
const PROGRESS_EVERY: Duration = Duration::from_millis(500);

/// L'archive à extraire : le fichier d'une tâche (ou d'un de ses fichiers, torrent), ou
/// celui d'une entrée de la bibliothèque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractSource {
    Task { id: String, file_index: Option<u32> },
    History(String),
}

/// Ce que demande une extraction à la demande (`extract.start`).
#[derive(Debug, Clone, Default)]
pub struct ExtractAsk {
    /// La bombe de décompression signalée par la liste est acceptée.
    pub confirm: bool,
    /// Mot de passe des fichiers chiffrés (SPEC §7.28, lot 2).
    pub password: Option<Password>,
    /// L'archive va à la corbeille après une extraction réussie (SPEC §7.28, lot 3) :
    /// canal local seulement, jamais un fichier d'un torrent.
    pub trash: bool,
}

/// L'archive d'une extraction : un fichier, ou un document de l'hôte (lot 5), avec son nom
/// affiché et l'arborescence où va le résultat.
#[derive(Debug, Clone)]
enum JobArchive {
    Path(PathBuf),
    Document {
        uri: String,
        name: String,
        tree: String,
    },
}

/// Ouvre l'archive à lire. Bloquant (l'hôte peut prendre son temps).
fn open_input(archive: &JobArchive, documents: Option<&Documents>) -> Result<Input, EngineError> {
    match archive {
        JobArchive::Path(path) => {
            if !path.is_file() {
                return Err(EngineError::FileMissing(path.clone()));
            }
            Ok(Input::Path(path.clone()))
        }
        JobArchive::Document { uri, name, .. } => {
            let missing = || EngineError::FileMissing(PathBuf::from(name));
            let Some(documents) = documents else {
                return Err(missing());
            };
            match documents.host.open_read(uri) {
                Ok(Some(file)) => Ok(Input::shared(file, name.clone())),
                Ok(None) => Err(EngineError::Archive(ArchiveError::Unsupported(
                    "document en ligne : seul un fichier sur l'appareil s'extrait".into(),
                ))),
                Err(e) => {
                    tracing::info!(erreur = %e.kind(), "document de l'archive illisible");
                    Err(missing())
                }
            }
        }
    }
}

/// Une extraction jugée par la poignée, à noter par la boucle.
#[derive(Debug)]
pub struct ExtractJob {
    task_id: Option<String>,
    history_id: Option<String>,
    file_index: Option<u32>,
    archive: JobArchive,
    listing: Listing,
    confirm: bool,
    /// Mot de passe (SPEC §7.28, lot 2) : en mémoire seulement, jamais au journal ;
    /// effacé avec l'extraction.
    password: Option<Password>,
    /// L'archive à la corbeille ensuite.
    trash: bool,
    /// L'archive telle qu'elle a été jugée.
    stamp: Option<Stamp>,
    /// Demandée par une connexion à jeton : archive sous le dossier des téléchargements.
    remote: bool,
}

/// Une extraction en attente, avec la liste lue par la poignée et son mot de passe.
struct Waiting {
    id: String,
    listing: Listing,
    password: Option<Password>,
    trash: Trash,
}

/// L'archive à la corbeille après une extraction réussie, si elle est encore telle qu'elle
/// a été jugée.
#[derive(Debug, Clone, Copy, Default)]
struct Trash {
    wanted: bool,
    stamp: Option<Stamp>,
}

/// Fin d'une étape d'une extraction, rendue à la boucle.
pub(super) enum Finished {
    /// L'écriture dans le dossier temporaire.
    Staged(Result<Staged, ExtractError>),
    /// La copie dans l'arborescence d'un document, nom final pris (lot 5).
    Copied(Result<Named, ExtractError>),
}

type Done = (String, Finished);

/// Extractions en attente et en cours, tenues par la boucle.
pub(super) struct Extracts {
    /// En attente, dans l'ordre.
    waiting: VecDeque<Waiting>,
    running: HashMap<String, Live>,
    done: mpsc::UnboundedSender<Done>,
    done_rx: Option<mpsc::UnboundedReceiver<Done>>,
    next_progress: Instant,
}

/// Une extraction en cours.
struct Live {
    cancel: Arc<AtomicBool>,
    bytes: Arc<AtomicU64>,
    /// Octets annoncés la dernière fois.
    sent: u64,
    trash: Trash,
    /// Octets copiés vers l'arborescence (lot 5).
    copied: Arc<AtomicU64>,
    /// L'écriture est finie, la copie dans l'arborescence est en cours.
    copying: bool,
}

impl Live {
    /// L'avancement de l'étape en cours.
    fn current(&self) -> u64 {
        if self.copying {
            self.copied.load(Ordering::Relaxed)
        } else {
            self.bytes.load(Ordering::Relaxed)
        }
    }
}

impl Extracts {
    pub(super) fn new() -> Self {
        let (done, done_rx) = mpsc::unbounded_channel();
        Extracts {
            waiting: VecDeque::new(),
            running: HashMap::new(),
            done,
            done_rx: Some(done_rx),
            next_progress: Instant::now(),
        }
    }

    /// Le canal des fins, pris une fois par la boucle.
    pub(super) fn take_done(&mut self) -> mpsc::UnboundedReceiver<Done> {
        self.done_rx
            .take()
            .expect("la boucle ne tourne qu'une fois")
    }

    /// Aucune extraction n'écrit plus.
    pub(super) fn idle(&self) -> bool {
        self.running.is_empty()
    }

    /// Délai jusqu'à la prochaine annonce d'avancement, s'il y a une extraction en cours.
    pub(super) fn wake(&self, now: Instant) -> Option<Duration> {
        (!self.running.is_empty()).then(|| self.next_progress.saturating_duration_since(now))
    }
}

/// Erreur d'une extraction, pour le journal et le protocole.
pub(crate) fn failure(e: &ExtractError) -> ExtractFailure {
    let (code, cause) = e.code();
    ExtractFailure {
        code: code.to_owned(),
        cause: cause.map(str::to_owned),
        message: e.to_string(),
    }
}

impl Engine {
    /// Extrait une archive sans mot de passe : voir [`Engine::extract_with`].
    pub async fn extract(
        &self,
        source: ExtractSource,
        confirm: bool,
    ) -> Result<Extraction, EngineError> {
        let ask = ExtractAsk {
            confirm,
            ..ExtractAsk::default()
        };
        self.extract_with(source, ask).await
    }

    /// Extrait une archive (SPEC §7.28) : la lit et la juge (RAR, volumes, archive protégée
    /// sans `password`, mot de passe faux, bombe sans `confirm`), puis la met en attente ;
    /// rend l'extraction notée. Son avancement et sa fin s'annoncent par
    /// [`Event::Extract`]. Le mot de passe reste en mémoire le temps de l'extraction : un
    /// arrêt du moteur l'interrompt, à relancer. Avec `trash` (SPEC §7.28, lot 3), l'archive
    /// va ensuite à la corbeille : refusé à une connexion à jeton et pour un fichier d'un
    /// torrent ; un échec de la corbeille est noté dans le résultat (`trashError`).
    pub async fn extract_with(
        &self,
        source: ExtractSource,
        ask: ExtractAsk,
    ) -> Result<Extraction, EngineError> {
        let ExtractAsk {
            confirm,
            password,
            trash,
        } = ask;
        if trash && self.remote {
            return Err(EngineError::BadRequest(
                "trash : jamais par une connexion à jeton".into(),
            ));
        }
        let (task_id, history_id, file_index, file) = match source {
            ExtractSource::Task { id, file_index } => {
                let file = self.archive_file_of_task(&id, file_index).await?;
                (Some(id), None, file_index, file)
            }
            ExtractSource::History(id) => {
                let Some(entry) = self.history_entry(&id).await? else {
                    return Err(EngineError::BadRequest(format!(
                        "entrée de la bibliothèque inconnue : {id}"
                    )));
                };
                let Some(path) = entry.final_path else {
                    return Err(EngineError::BadRequest(
                        "entrée de la bibliothèque sans fichier".into(),
                    ));
                };
                let file = if path.starts_with("content://") {
                    ArchiveFile::Document {
                        uri: path,
                        name: entry.display_name,
                    }
                } else {
                    ArchiveFile::Path(PathBuf::from(path))
                };
                (None, Some(id), None, file)
            }
        };
        // Archive dans un document (SPEC §7.28, lot 5) : le résultat va dans son
        // arborescence, l'écriture dans le dossier d'attente.
        let archive = match file {
            ArchiveFile::Path(path) => JobArchive::Path(path),
            ArchiveFile::Document { uri, name } => {
                let Some(documents) = &self.documents else {
                    return Err(EngineError::FileMissing(PathBuf::from(name)));
                };
                let Some(tree) = documents.host.tree_of(&uri) else {
                    return Err(EngineError::BadRequest(
                        "arborescence de l'archive inconnue : extraction impossible".into(),
                    ));
                };
                JobArchive::Document { uri, name, tree }
            }
        };
        let (listing, stamp) = {
            let _slot = self
                .archive_reads
                .acquire()
                .await
                .map_err(|_| EngineError::Stopped)?;
            let documents = self.documents.clone();
            let free_dir = match &archive {
                JobArchive::Path(_) => None,
                JobArchive::Document { .. } => documents.as_ref().map(|d| d.staging.clone()),
            };
            let opts = extract::Options {
                confirm,
                password: password.clone(),
                free_dir,
                ..extract::Options::default()
            };
            let archive = archive.clone();
            tokio::task::spawn_blocking(move || {
                let input = open_input(&archive, documents.as_ref())?;
                // Avant la lecture : un fichier changé pendant elle a changé aussi.
                let stamp = input.stamp();
                let listing = extract::check_input(&input, &opts)?;
                Ok::<_, EngineError>((listing, stamp))
            })
            .await
            .map_err(|_| EngineError::Stopped)??
        };
        let job = ExtractJob {
            task_id,
            history_id,
            file_index,
            archive,
            listing,
            confirm,
            password,
            trash,
            stamp,
            remote: self.remote,
        };
        self.ask(|reply| Command::ExtractStart(Box::new(job), reply))
            .await
    }

    /// Annule une extraction en attente ou en cours : son dossier temporaire est effacé,
    /// rien ne prend de nom. Une extraction déjà finie ne change pas.
    pub async fn cancel_extract(&self, id: &str) -> Result<(), EngineError> {
        let id = id.to_owned();
        self.ask(|reply| Command::ExtractCancel(id, reply)).await
    }

    /// Extractions en attente et en cours, avec leur avancement.
    pub async fn extractions(&self) -> Result<Vec<Extraction>, EngineError> {
        self.ask(Command::Extractions).await
    }

    /// Une extraction, avec son avancement si elle est en cours.
    pub async fn extraction(&self, id: &str) -> Result<Option<Extraction>, EngineError> {
        let id = id.to_owned();
        self.ask(|reply| Command::Extraction(id, reply)).await
    }

    /// Dernière extraction de chaque source, avec son avancement : d'une tâche (toutes ses
    /// archives confondues, `file_index` ignoré), ou d'une entrée de la bibliothèque.
    pub async fn latest_extractions(
        &self,
        sources: Vec<ExtractSource>,
    ) -> Result<Vec<Option<Extraction>>, EngineError> {
        if sources.is_empty() {
            return Ok(Vec::new());
        }
        self.ask(|reply| Command::LatestExtractions(sources, reply))
            .await
    }
}

impl Scheduler {
    /// Note une extraction en attente (`Command::ExtractStart`) et l'annonce.
    pub(super) fn extract_start(&mut self, job: ExtractJob) -> Result<Extraction, EngineError> {
        let (archive, dest_dir, dest_tree, archive_name) = match &job.archive {
            JobArchive::Path(path) => {
                let dest_dir = path
                    .parent()
                    .filter(|d| !d.as_os_str().is_empty())
                    .ok_or_else(|| EngineError::BadRequest("archive sans dossier".into()))?
                    .to_string_lossy()
                    .into_owned();
                if job.remote {
                    self.check_within_downloads(&dest_dir)?;
                }
                (path.to_string_lossy().into_owned(), dest_dir, None, None)
            }
            JobArchive::Document { uri, name, tree } => {
                if job.remote {
                    return Err(EngineError::BadRequest(
                        "archive dans un document : jamais par une connexion à jeton".into(),
                    ));
                }
                let Some(documents) = &self.config.transfer.documents else {
                    return Err(EngineError::FileMissing(PathBuf::from(name)));
                };
                std::fs::create_dir_all(&documents.staging).map_err(|e| {
                    EngineError::BadRequest(format!("dossier d'attente impossible à créer : {e}"))
                })?;
                (
                    uri.clone(),
                    documents.staging.to_string_lossy().into_owned(),
                    Some(tree.clone()),
                    Some(name.clone()),
                )
            }
        };
        // Tâche et entrée de la bibliothèque liées l'une à l'autre : le résultat se voit
        // depuis les deux.
        let mut task_id = job.task_id;
        let mut history_id = job.history_id;
        if let (Some(task), None) = (&task_id, &history_id) {
            history_id = history::id_for_task(&self.conn, task)?;
        }
        let entry = match &history_id {
            Some(entry) => history::get(&self.conn, entry)?,
            None => None,
        };
        if let (None, Some(entry)) = (&task_id, &entry) {
            task_id.clone_from(&entry.task_id);
        }
        // Jamais un fichier d'un torrent à la corbeille : il se partage encore, ou se
        // partagera (SPEC §7.28, lot 3).
        if job.trash {
            let of_torrent = match &task_id {
                Some(task) => tasks::load_task(&self.conn, task)
                    .map(|t| t.kind == tasks::TaskKind::Torrent)
                    .unwrap_or(false),
                None => false,
            } || entry
                .as_ref()
                .is_some_and(|e| e.kind.as_deref() == Some("torrent"));
            if of_torrent {
                return Err(EngineError::BadRequest(
                    "trash : jamais un fichier d'un torrent".into(),
                ));
            }
        }
        if extractions::busy(&self.conn, &archive)? {
            return Err(EngineError::ExtractBusy(
                "une extraction de cette archive est déjà en cours".into(),
            ));
        }
        if self.extracts.waiting.len() >= MAX_WAITING {
            return Err(EngineError::ExtractBusy(format!(
                "{MAX_WAITING} extractions attendent déjà : réessayer plus tard"
            )));
        }
        let id = store::new_id();
        let staging = format!("{}{id}", extract::STAGING_PREFIX);
        extractions::insert(
            &self.conn,
            &NewExtraction {
                id: &id,
                task_id: task_id.as_deref(),
                history_id: history_id.as_deref(),
                file_index: job.file_index,
                archive: &archive,
                dest_dir: &dest_dir,
                staging: &staging,
                by_rule: false,
                confirm: job.confirm,
                total_bytes: job.listing.total_size,
                dest_tree: dest_tree.as_deref(),
                archive_name: archive_name.as_deref(),
            },
        )?;
        tracing::info!(extraction = %id, "extraction en attente");
        self.extracts.waiting.push_back(Waiting {
            id: id.clone(),
            listing: job.listing,
            password: job.password,
            trash: Trash {
                wanted: job.trash,
                stamp: job.stamp,
            },
        });
        let row = extractions::get(&self.conn, &id)?
            .ok_or_else(|| EngineError::BadRequest("extraction perdue".into()))?;
        self.announce_extraction(&row);
        Ok(row)
    }

    /// Lance les extractions en attente, tant qu'il y a de la place.
    pub(super) fn start_extracts(&mut self) {
        while self.extracts.running.len() < EXTRACTIONS {
            let Some(Waiting {
                id,
                listing,
                password,
                trash,
            }) = self.extracts.waiting.pop_front()
            else {
                return;
            };
            if let Err(e) = self.launch_extract(&id, listing, password, trash) {
                tracing::error!(extraction = %id, erreur = %e, "extraction non lancée");
                let failure = ExtractFailure {
                    code: "INTERNAL_ERROR".into(),
                    cause: None,
                    message: e.to_string(),
                };
                self.end_extract(&id, ExtractState::Failed, None, Some(&failure));
            }
        }
    }

    fn launch_extract(
        &mut self,
        id: &str,
        listing: Listing,
        password: Option<Password>,
        trash: Trash,
    ) -> Result<(), EngineError> {
        let row = extractions::get(&self.conn, id)?
            .ok_or_else(|| EngineError::BadRequest("extraction perdue".into()))?;
        // Noté avant de créer le dossier temporaire : un arrêt brutal le fera effacer.
        extractions::set_running(&self.conn, id)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let bytes = Arc::new(AtomicU64::new(0));
        self.extracts.running.insert(
            id.to_owned(),
            Live {
                cancel: Arc::clone(&cancel),
                bytes: Arc::clone(&bytes),
                sent: 0,
                trash,
                copied: Arc::new(AtomicU64::new(0)),
                copying: false,
            },
        );
        let row = Extraction {
            state: ExtractState::Running,
            ..row
        };
        self.announce_extraction(&row);
        tracing::info!(extraction = %id, "extraction commencée");
        let archive = match (&row.dest_tree, &row.archive_label) {
            (Some(tree), Some(name)) => JobArchive::Document {
                uri: row.archive.clone(),
                name: name.clone(),
                tree: tree.clone(),
            },
            _ => JobArchive::Path(PathBuf::from(&row.archive)),
        };
        let documents = self.config.transfer.documents.clone();
        let staging = row.staging_path();
        let opts = extract::Options {
            confirm: row.confirm,
            password,
            ..extract::Options::default()
        };
        let done = self.extracts.done.clone();
        let pace = self.config.transfer.extract_pace;
        let commit_pace = self.config.transfer.extract_commit_pace;
        let id = id.to_owned();
        tokio::task::spawn_blocking(move || {
            let mut result = open_input(&archive, documents.as_ref())
                .map_err(|e| extract::failed(extract::Cause::Io, e.to_string()))
                .and_then(|input| write(&input, &listing, &staging, &opts, &cancel, &bytes, pace));
            if !commit_pace.is_zero() {
                std::thread::sleep(commit_pace);
            }
            // Annulée après le dernier morceau (vidage d'un gros fichier : plusieurs secondes,
            // essai de l'interface du 2026-12-22) : rien n'est gardé, comme pendant l'écriture.
            if result.is_ok() && cancel.load(Ordering::Relaxed) {
                result = Err(ExtractError::Canceled);
            }
            if result.is_err()
                && let Err(e) = extract::discard(&staging)
            {
                tracing::warn!(extraction = %id, erreur = %e, "dossier temporaire laissé");
            }
            let _ = done.send((id, Finished::Staged(result)));
        });
        Ok(())
    }

    /// Annonce l'avancement des extractions en cours, au plus toutes les
    /// [`PROGRESS_EVERY`].
    pub(super) fn extract_progress(&mut self) {
        let now = Instant::now();
        if self.extracts.running.is_empty() || now < self.extracts.next_progress {
            return;
        }
        self.extracts.next_progress = now + PROGRESS_EVERY;
        let changed: Vec<(String, bool, u64)> = self
            .extracts
            .running
            .iter_mut()
            .filter_map(|(id, live)| {
                let now = live.current();
                (now != live.sent).then(|| {
                    live.sent = now;
                    (id.clone(), live.copying, now)
                })
            })
            .collect();
        for (id, copying, now) in changed {
            if let Ok(Some(row)) = extractions::get(&self.conn, &id) {
                let row = if copying {
                    Extraction {
                        copied_bytes: Some(now),
                        ..row
                    }
                } else {
                    Extraction {
                        done_bytes: now,
                        ..row
                    }
                };
                self.announce_extraction(&row);
            }
        }
    }

    /// Fin d'une étape d'une extraction.
    pub(super) fn extracted(&mut self, id: &str, finished: Finished) {
        match finished {
            Finished::Staged(result) => self.staged(id, result),
            Finished::Copied(result) => self.copied(id, result),
        }
    }

    /// État d'une extraction arrêtée : `interrupted` à l'arrêt du moteur, sinon `canceled`.
    fn stop_state(&self) -> ExtractState {
        if self.shutdown.is_some() {
            ExtractState::Interrupted
        } else {
            ExtractState::Canceled
        }
    }

    /// Fin de l'écriture d'une extraction : nom final réservé, renommage, fin (ou copie dans
    /// l'arborescence d'un document, lot 5) ; ou l'échec, l'annulation, l'arrêt.
    fn staged(&mut self, id: &str, result: Result<Staged, ExtractError>) {
        let canceled = self
            .extracts
            .running
            .get(id)
            .is_some_and(|l| l.cancel.load(Ordering::Relaxed));
        // Archive dans un document : la copie garde sa place parmi les extractions en cours.
        if !canceled
            && let Ok(staged) = &result
            && let Ok(Some(row)) = extractions::get(&self.conn, id)
            && row.in_documents()
        {
            if let Err(failure) = self.start_copy(&row, staged) {
                tracing::warn!(extraction = %id, code = %failure.code, "copie non commencée");
                let bytes = self
                    .extracts
                    .running
                    .remove(id)
                    .map(|l| l.bytes.load(Ordering::Relaxed));
                let staging = row.staging_path();
                tokio::task::spawn_blocking(move || {
                    let _ = extract::discard(&staging);
                });
                self.end_extract(id, ExtractState::Failed, bytes, Some(&failure));
            }
            return;
        }
        let live = self.extracts.running.remove(id);
        let trash = live.as_ref().map(|l| l.trash).unwrap_or_default();
        // Annulée entre la fin de l'écriture et ici (par l'utilisateur, ou par l'arrêt du
        // moteur, qui lève le même drapeau) : le dossier temporaire est effacé, rien ne prend
        // de nom ; finie `canceled`, ou `interrupted` à l'arrêt, comme pendant l'écriture.
        let canceled = live
            .as_ref()
            .is_some_and(|l| l.cancel.load(Ordering::Relaxed));
        let bytes = live.map(|l| l.bytes.load(Ordering::Relaxed));
        let result = match result {
            Ok(_) if canceled => {
                if let Ok(Some(row)) = extractions::get(&self.conn, id) {
                    let staging = row.staging_path();
                    tokio::task::spawn_blocking(move || {
                        let _ = extract::discard(&staging);
                    });
                }
                Err(ExtractError::Canceled)
            }
            other => other,
        };
        match result {
            Ok(staged) => match self.commit_extract(id, &staged) {
                Ok(()) => {
                    tracing::info!(extraction = %id, "extraction finie");
                    self.end_extract(id, ExtractState::Done, None, None);
                    if trash.wanted {
                        self.trash_archive(id, trash.stamp);
                    }
                }
                Err(failure) => {
                    tracing::warn!(extraction = %id, code = %failure.code, "extraction non nommée");
                    self.end_extract(id, ExtractState::Failed, bytes, Some(&failure));
                }
            },
            Err(e) => self.stopped_or_failed(id, &e, bytes),
        }
    }

    /// Une extraction arrêtée (annulée, ou à l'arrêt du moteur) ou en échec.
    fn stopped_or_failed(&mut self, id: &str, e: &ExtractError, bytes: Option<u64>) {
        if matches!(e, ExtractError::Canceled) {
            let state = self.stop_state();
            tracing::info!(extraction = %id, etat = state.as_sql(), "extraction arrêtée");
            self.end_extract(id, state, bytes, None);
            return;
        }
        let failure = failure(e);
        tracing::info!(
            extraction = %id,
            code = %failure.code,
            cause = failure.cause.as_deref().unwrap_or(""),
            "extraction en échec"
        );
        self.end_extract(id, ExtractState::Failed, bytes, Some(&failure));
    }

    /// Archive dans un document (lot 5) : note la copie, puis la lance hors de la boucle ;
    /// le dossier d'attente est effacé à sa fin, quelle qu'elle soit.
    fn start_copy(&mut self, row: &Extraction, staged: &Staged) -> Result<(), ExtractFailure> {
        let Some(documents) = self.config.transfer.documents.clone() else {
            return Err(internal("cet appareil n'ouvre pas les documents".into()));
        };
        let Some(tree) = row.dest_tree.clone() else {
            return Err(internal("extraction sans arborescence".into()));
        };
        // Noté avant de toucher à l'arborescence : un arrêt fera effacer le dossier caché.
        extractions::set_copying(
            &self.conn,
            &row.id,
            staged.is_file(),
            staged.report.bytes,
            &staged.report.to_json(),
        )
        .map_err(|e| internal(e.to_string()))?;
        let Some(live) = self.extracts.running.get_mut(&row.id) else {
            return Err(internal("extraction perdue".into()));
        };
        live.copying = true;
        live.sent = 0;
        let (cancel, copied) = (Arc::clone(&live.cancel), Arc::clone(&live.copied));
        let staging = row.staging_path();
        let source = staged.source(&staging);
        let hidden = row.staging.clone();
        let wanted = staged.wanted_name(row.archive_name());
        let is_file = staged.is_file();
        let pace = Some(self.config.transfer.extract_pace).filter(|p| !p.is_zero());
        let done = self.extracts.done.clone();
        let id = row.id.clone();
        let db = self.config.db_path.clone();
        tracing::info!(extraction = %id, "copie de l'extraction commencée");
        tokio::task::spawn_blocking(move || {
            // Nom final noté avant le renommage, par une connexion à part (hors de la boucle).
            let note = |name: &str| {
                store::open(&db)
                    .and_then(|conn| extractions::set_dest_name(&conn, &id, name))
                    .map_err(|e| std::io::Error::other(e.to_string()))
            };
            let result = crate::export::tree::copy_into(&crate::export::tree::Copy {
                host: &*documents.host,
                tree: &tree,
                hidden: &hidden,
                source: &source,
                is_file,
                wanted: &wanted,
                cancel: &cancel,
                copied: &copied,
                pace,
                note: &note,
            });
            if let Err(e) = extract::discard(&staging) {
                tracing::warn!(extraction = %id, erreur = %e, "dossier temporaire laissé");
            }
            let result = result.map_err(|e| {
                if e.kind() == std::io::ErrorKind::Interrupted {
                    ExtractError::Canceled
                } else {
                    extract::write_failed(&e)
                }
            });
            let _ = done.send((id, Finished::Copied(result)));
        });
        if let Ok(Some(row)) = extractions::get(&self.conn, &row.id) {
            self.announce_extraction(&Extraction {
                copied_bytes: Some(0),
                ..row
            });
        }
        Ok(())
    }

    /// Fin de la copie dans l'arborescence d'un document (lot 5). Une annulation reçue
    /// pendant la copie ou le renommage y a déjà tout effacé ; reçue après, elle arrive
    /// sur une extraction finie, qui ne change pas.
    fn copied(&mut self, id: &str, result: Result<Named, ExtractError>) {
        let live = self.extracts.running.remove(id);
        let trash = live.as_ref().map(|l| l.trash).unwrap_or_default();
        let bytes = live.map(|l| l.bytes.load(Ordering::Relaxed));
        match result {
            Ok(named) => {
                if let Err(e) = extractions::set_named(&self.conn, id, &named.name, &named.uri) {
                    tracing::error!(extraction = %id, erreur = %e, "nom de la copie non noté");
                }
                tracing::info!(extraction = %id, "extraction copiée et finie");
                self.end_extract(id, ExtractState::Done, None, None);
                if trash.wanted {
                    self.trash_archive(id, trash.stamp);
                }
            }
            Err(e) => self.stopped_or_failed(id, &e, bytes),
        }
    }

    /// Réserve le nom final, note `committing`, puis renomme. Un échec efface le dossier
    /// temporaire (hors de la boucle).
    fn commit_extract(&mut self, id: &str, staged: &Staged) -> Result<(), ExtractFailure> {
        let row = match extractions::get(&self.conn, id) {
            Ok(Some(row)) => row,
            Ok(None) => return Err(internal("extraction perdue".into())),
            Err(e) => return Err(internal(e.to_string())),
        };
        let result = commit_named(&mut self.conn, &row, staged).map(|_| ());
        if result.is_err() {
            let staging = row.staging_path();
            tokio::task::spawn_blocking(move || {
                let _ = extract::discard(&staging);
            });
        }
        result
    }

    /// Met l'archive d'une extraction finie à la corbeille (SPEC §7.28, lot 3), hors de la
    /// boucle ; gardée si des entrées n'ont pas été extraites ou si elle n'est plus telle
    /// qu'elle a été jugée (`stamp`, [`keep::kept`]) ; le résultat est noté par une connexion à part,
    /// puis annoncé.
    fn trash_archive(&self, id: &str, stamp: Option<Stamp>) {
        let Ok(Some(row)) = extractions::get(&self.conn, id) else {
            return;
        };
        let recycle = self.config.transfer.recycle.clone();
        let documents = self.config.transfer.documents.clone();
        let db = self.config.db_path.clone();
        let (events, rev) = (self.events.clone(), Arc::clone(&self.rev));
        tokio::task::spawn_blocking(move || {
            let outcome = finish_archive(&row, stamp, documents.as_ref(), &recycle);
            match &outcome {
                Outcome::Trashed => {
                    tracing::info!(extraction = %row.id, "archive mise à la corbeille");
                }
                Outcome::Kept(kept) => {
                    tracing::info!(extraction = %row.id, raison = kept.as_str(), "archive gardée");
                }
                Outcome::Failed(_) => {
                    tracing::warn!(extraction = %row.id, "archive non mise à la corbeille");
                }
            }
            let noted = store::open(&db).and_then(|conn| {
                extractions::set_trash(&conn, &row.id, &outcome)?;
                extractions::get(&conn, &row.id)
            });
            match noted {
                Ok(Some(row)) => {
                    let _ = events.send(Event::Extract {
                        rev: rev.load(Ordering::SeqCst),
                        extraction: Box::new(row),
                    });
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::error!(extraction = %row.id, erreur = %e, "corbeille non notée");
                }
            }
        });
    }

    /// Termine une extraction (journal, réservations) et l'annonce.
    fn end_extract(
        &mut self,
        id: &str,
        state: ExtractState,
        bytes: Option<u64>,
        failure: Option<&ExtractFailure>,
    ) {
        if let Err(e) = extractions::finish(&mut self.conn, id, state, bytes, failure) {
            tracing::error!(extraction = %id, erreur = %e, "fin d'une extraction non notée");
        }
        if let Ok(Some(row)) = extractions::get(&self.conn, id) {
            self.announce_extraction(&row);
        }
    }

    /// Annule une extraction (`Command::ExtractCancel`).
    pub(super) fn cancel_extract(&mut self, id: &str) -> Result<(), EngineError> {
        if let Some(at) = self.extracts.waiting.iter().position(|w| w.id == id) {
            self.extracts.waiting.remove(at);
            tracing::info!(extraction = %id, "extraction annulée avant de commencer");
            self.end_extract(id, ExtractState::Canceled, None, None);
            return Ok(());
        }
        if let Some(live) = self.extracts.running.get(id) {
            live.cancel.store(true, Ordering::Relaxed);
            return Ok(());
        }
        match extractions::get(&self.conn, id)? {
            Some(_) => Ok(()),
            None => Err(EngineError::ExtractNotFound(id.to_owned())),
        }
    }

    /// Une extraction, avec son avancement en mémoire si elle est en cours.
    pub(super) fn extraction(&self, id: &str) -> Result<Option<Extraction>, EngineError> {
        Ok(extractions::get(&self.conn, id)?.map(|row| self.with_progress(row)))
    }

    /// Extractions en attente et en cours.
    pub(super) fn extractions(&self) -> Result<Vec<Extraction>, EngineError> {
        Ok(extractions::unfinished(&self.conn)?
            .into_iter()
            .map(|row| self.with_progress(row))
            .collect())
    }

    /// Dernière extraction de chaque source (`Command::LatestExtractions`).
    pub(super) fn latest_extractions(
        &self,
        sources: &[ExtractSource],
    ) -> Result<Vec<Option<Extraction>>, EngineError> {
        sources
            .iter()
            .map(|source| {
                let row = match source {
                    ExtractSource::Task { id, .. } => extractions::latest_for_task(&self.conn, id)?,
                    ExtractSource::History(id) => extractions::latest_for_history(&self.conn, id)?,
                };
                Ok(row.map(|row| self.with_progress(row)))
            })
            .collect()
    }

    fn with_progress(&self, row: Extraction) -> Extraction {
        match self.extracts.running.get(&row.id) {
            Some(live) if live.copying => Extraction {
                copied_bytes: Some(live.copied.load(Ordering::Relaxed)),
                ..row
            },
            Some(live) => Extraction {
                done_bytes: live.bytes.load(Ordering::Relaxed),
                ..row
            },
            None => row,
        }
    }

    /// À l'arrêt du moteur : celles en cours s'arrêtent au morceau suivant (leur fin
    /// arrive par le canal, `interrupted`), celles en attente finissent `interrupted`.
    pub(super) fn stop_extracts(&mut self) {
        for live in self.extracts.running.values() {
            live.cancel.store(true, Ordering::Relaxed);
        }
        while let Some(Waiting { id, .. }) = self.extracts.waiting.pop_front() {
            self.end_extract(&id, ExtractState::Interrupted, None, None);
        }
    }

    /// Annonce une extraction avec la révision courante, sans l'augmenter : les extractions
    /// ne font pas partie de l'instantané des tâches et des files (SPEC §6.10), qu'un client
    /// ne recharge pas pour elles.
    pub(super) fn announce_extraction(&self, row: &Extraction) {
        let _ = self.events.send(Event::Extract {
            rev: self.current_rev(),
            extraction: Box::new(row.clone()),
        });
    }
}

/// L'archive d'une extraction finie : gardée ([`keep::kept`]), sinon à la corbeille.
/// Bloquant.
fn finish_archive(
    row: &Extraction,
    stamp: Option<Stamp>,
    documents: Option<&Documents>,
    recycle: &crate::recycle::Recycle,
) -> Outcome {
    let report = row.report.as_ref();
    if !row.in_documents() {
        let file = Path::new(&row.archive);
        return match keep::kept(report, stamp, Stamp::of_path(file)) {
            Some(kept) => Outcome::Kept(kept),
            None => recycle.put(file).into(),
        };
    }
    // Archive dans un document (lot 5) : effacée par l'hôte, pour de bon (pas de corbeille
    // sous Android), donc seulement si l'hôte peut encore la montrer telle qu'elle était.
    let Some(documents) = documents else {
        return Outcome::Failed("cet appareil n'ouvre pas les documents".into());
    };
    let now = match documents.host.open_read(&row.archive) {
        Ok(Some(file)) => file.metadata().ok().map(|m| Stamp::of(&m)),
        Ok(None) => None,
        Err(e) => return Outcome::Failed(format!("archive illisible : {e}")),
    };
    if now.is_none() {
        return Outcome::Failed("archive illisible".into());
    }
    match keep::kept(report, stamp, now) {
        Some(kept) => Outcome::Kept(kept),
        None => documents
            .host
            .delete(&row.archive)
            .map_err(|e| format!("suppression impossible : {e}"))
            .into(),
    }
}

fn internal(message: String) -> ExtractFailure {
    ExtractFailure {
        code: "INTERNAL_ERROR".into(),
        cause: None,
        message,
    }
}

/// Réserve le nom final de l'extraction `row`, note `committing`, puis renomme : commun aux
/// extractions à la demande (boucle) et par une règle (exécution de la tâche, SPEC §7.28,
/// lot 3). Rend le chemin du résultat ; le dossier temporaire d'un échec reste à effacer
/// par l'appelant.
pub(crate) fn commit_named(
    conn: &mut Connection,
    row: &Extraction,
    staged: &Staged,
) -> Result<PathBuf, ExtractFailure> {
    let staging = row.staging_path();
    // Réservation et `committing` dans une même transaction : un nom réservé l'est
    // toujours par une extraction en train d'être nommée (arrêt brutal entre les deux,
    // vu par le banc `crash_extract` sous Linux le 2026-12-22).
    let named = (|| {
        let dir = Path::new(&row.dest_dir);
        let wanted = staged.wanted_name(row.archive_name());
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let reserved = tasks::reserved_names(&tx, &row.dest_dir, "")?;
        let name = crate::claims::reserve(&tx, dir, &wanted, &reserved, staged.is_file(), &row.id)
            .map_err(|e| StoreError::BadValue(e.to_string()))?;
        extractions::set_committing(
            &tx,
            &row.id,
            &name,
            staged.is_file(),
            staged.report.bytes,
            &staged.report.to_json(),
        )?;
        tx.commit()?;
        Ok::<_, StoreError>(dir.join(name))
    })();
    match named {
        Ok(dest) => extract::commit(&staging, staged, &dest)
            .map(|()| dest)
            .map_err(|e| failure(&e)),
        Err(e) => Err(internal(e.to_string())),
    }
}

/// L'écriture d'une extraction, hors de la boucle : dossier temporaire créé, puis rempli.
pub(crate) fn write(
    archive: &Input,
    listing: &Listing,
    staging: &Path,
    opts: &extract::Options,
    cancel: &AtomicBool,
    bytes: &AtomicU64,
    pace: Duration,
) -> Result<Staged, ExtractError> {
    // Un reste du même nom ne peut venir que d'un arrêt brutal avant la reprise : effacé.
    extract::discard(staging).map_err(|e| extract::write_failed(&e))?;
    if let Some(parent) = staging.parent() {
        std::fs::create_dir_all(parent).map_err(|e| extract::write_failed(&e))?;
    }
    std::fs::create_dir(staging).map_err(|e| extract::write_failed(&e))?;
    let progress = |n: u64| {
        bytes.store(n, Ordering::Relaxed);
        if !pace.is_zero() {
            std::thread::sleep(pace);
        }
    };
    let ctl = extract::Control {
        cancel,
        progress: &progress,
    };
    extract::stage_input(archive, listing, staging, opts, &ctl)
}

/// Une copie dans l'arborescence laissée par un arrêt (lot 5) : renommage faite (nom final
/// noté présent, dossier caché absent), rend l'adresse du résultat ; sinon efface le
/// dossier caché et rend `None`. Bloquant.
fn recover_copy(
    row: &Extraction,
    tree: &str,
    documents: &Documents,
) -> std::io::Result<Option<String>> {
    let host = &*documents.host;
    let hidden = host.find(tree, &row.staging)?;
    if hidden.is_none()
        && let Some(name) = &row.dest_name
        && let Some(uri) = host.find(tree, name)?
    {
        return Ok(Some(uri));
    }
    if let Some(uri) = hidden {
        host.delete(&uri)?;
    }
    Ok(None)
}

/// Au démarrage, avant la reprise des réservations de noms : chaque extraction laissée en
/// route par un arrêt brutal est finie si son renommage était fait (nom final présent,
/// dossier temporaire vide ou absent), sinon son dossier temporaire est effacé et elle
/// finit `interrupted`. Puis le dossier temporaire encore présent d'une extraction finie
/// (effacement en échec, fichier tenu par un antivirus ; ou arrêt entre l'échec noté d'un
/// renommage et l'effacement) est effacé : seulement ceux que le journal désigne, jamais
/// celui d'une extraction de la CLI sans moteur ni d'une autre base. Archive dans un
/// document (lot 5) : le dossier caché que la copie a laissé dans l'arborescence est
/// retrouvé par son nom et effacé par l'hôte ; l'extraction finit `interrupted`. Rend le
/// nombre d'extractions reprises.
pub(crate) fn recover(
    conn: &mut Connection,
    documents: Option<&Documents>,
) -> Result<usize, StoreError> {
    let left = extractions::unfinished(conn)?;
    for row in &left {
        let staging = row.staging_path();
        if let (ExtractState::Committing, Some(tree), Some(documents)) =
            (row.state, &row.dest_tree, documents)
        {
            match recover_copy(row, tree, documents) {
                Ok(Some(uri)) => {
                    // Renommage fait avant l'arrêt : l'extraction est finie.
                    if let Err(e) = extract::discard(&staging) {
                        tracing::warn!(extraction = %row.id, erreur = %e, "dossier temporaire laissé");
                    }
                    let name = row.dest_name.as_deref().unwrap_or_default();
                    extractions::set_named(conn, &row.id, name, &uri)?;
                    tracing::info!(extraction = %row.id, etat = "done", "extraction reprise au démarrage");
                    extractions::finish(conn, &row.id, ExtractState::Done, None, None)?;
                    continue;
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(extraction = %row.id, erreur = %e.kind(), "dossier caché laissé");
                }
            }
        }
        let renamed = row.state == ExtractState::Committing
            && !row.in_documents()
            && row.result_path().is_some_and(|p| p.exists())
            && match std::fs::read_dir(&staging) {
                Ok(mut entries) => entries.next().is_none(),
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            };
        let state = if renamed {
            let _ = std::fs::remove_dir(&staging);
            ExtractState::Done
        } else {
            if let Err(e) = extract::discard(&staging) {
                tracing::warn!(extraction = %row.id, erreur = %e, "dossier temporaire laissé");
            }
            ExtractState::Interrupted
        };
        tracing::info!(
            extraction = %row.id,
            etat = state.as_sql(),
            "extraction reprise au démarrage"
        );
        extractions::finish(conn, &row.id, state, None, None)?;
    }
    for row in extractions::finished(conn)? {
        let staging = row.staging_path();
        if !staging.exists() {
            continue;
        }
        match extract::discard(&staging) {
            Ok(()) => tracing::info!(extraction = %row.id, "dossier temporaire laissé effacé"),
            Err(e) => {
                tracing::warn!(extraction = %row.id, erreur = %e, "dossier temporaire laissé");
            }
        }
    }
    Ok(left.len())
}
