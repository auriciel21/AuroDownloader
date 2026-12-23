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

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::{ArchiveFile, Command, Engine, EngineError, Event, Scheduler};
use crate::archive::{Listing, Password};
use crate::extract::{self, ExtractError, Staged};
use crate::store::extractions::{self, ExtractFailure, ExtractState, Extraction, NewExtraction};
use crate::store::{self, StoreError, history, tasks};

#[cfg(test)]
mod tests;

/// Extractions à la fois ; les suivantes attendent.
pub const EXTRACTIONS: usize = 2;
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

/// Une extraction jugée par la poignée, à noter par la boucle.
#[derive(Debug)]
pub struct ExtractJob {
    task_id: Option<String>,
    history_id: Option<String>,
    file_index: Option<u32>,
    archive: PathBuf,
    listing: Listing,
    confirm: bool,
    /// Mot de passe (SPEC §7.28, lot 2) : en mémoire seulement, jamais au journal ;
    /// effacé avec l'extraction.
    password: Option<Password>,
    /// L'archive à la corbeille ensuite.
    trash: bool,
    /// Demandée par une connexion à jeton : archive sous le dossier des téléchargements.
    remote: bool,
}

/// Une extraction en attente, avec la liste lue par la poignée et son mot de passe.
struct Waiting {
    id: String,
    listing: Listing,
    password: Option<Password>,
    trash: bool,
}

/// Fin de l'écriture d'une extraction, rendue à la boucle.
type Done = (String, Result<Staged, ExtractError>);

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
    /// L'archive à la corbeille après une extraction réussie.
    trash: bool,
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
        let archive = match file {
            ArchiveFile::Path(path) => path,
            ArchiveFile::Document { .. } => {
                return Err(EngineError::BadRequest(
                    "archive copiée vers un document : pas encore d'extraction sur cet appareil"
                        .into(),
                ));
            }
        };
        if !archive.is_file() {
            return Err(EngineError::FileMissing(archive));
        }
        let listing = {
            let _slot = self
                .archive_reads
                .acquire()
                .await
                .map_err(|_| EngineError::Stopped)?;
            let path = archive.clone();
            let opts = extract::Options {
                confirm,
                password: password.clone(),
                ..extract::Options::default()
            };
            tokio::task::spawn_blocking(move || extract::check(&path, &opts))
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
        let dest_dir = job
            .archive
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .ok_or_else(|| EngineError::BadRequest("archive sans dossier".into()))?
            .to_string_lossy()
            .into_owned();
        if job.remote {
            self.check_within_downloads(&dest_dir)?;
        }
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
        let id = store::new_id();
        let staging = format!("{}{id}", extract::STAGING_PREFIX);
        let archive = job.archive.to_string_lossy().into_owned();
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
            },
        )?;
        tracing::info!(extraction = %id, "extraction en attente");
        self.extracts.waiting.push_back(Waiting {
            id: id.clone(),
            listing: job.listing,
            password: job.password,
            trash: job.trash,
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
        trash: bool,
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
            },
        );
        let row = Extraction {
            state: ExtractState::Running,
            ..row
        };
        self.announce_extraction(&row);
        tracing::info!(extraction = %id, "extraction commencée");
        let archive = PathBuf::from(&row.archive);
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
            let mut result = write(&archive, &listing, &staging, &opts, &cancel, &bytes, pace);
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
            let _ = done.send((id, result));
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
        let changed: Vec<(String, u64)> = self
            .extracts
            .running
            .iter_mut()
            .filter_map(|(id, live)| {
                let bytes = live.bytes.load(Ordering::Relaxed);
                (bytes != live.sent).then(|| {
                    live.sent = bytes;
                    (id.clone(), bytes)
                })
            })
            .collect();
        for (id, bytes) in changed {
            if let Ok(Some(row)) = extractions::get(&self.conn, &id) {
                self.announce_extraction(&Extraction {
                    done_bytes: bytes,
                    ..row
                });
            }
        }
    }

    /// Fin de l'écriture d'une extraction : nom final réservé, renommage, fin ; ou
    /// l'échec, l'annulation, l'arrêt.
    pub(super) fn extracted(&mut self, id: &str, result: Result<Staged, ExtractError>) {
        let live = self.extracts.running.remove(id);
        let trash = live.as_ref().is_some_and(|l| l.trash);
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
                    if trash {
                        self.trash_archive(id);
                    }
                }
                Err(failure) => {
                    tracing::warn!(extraction = %id, code = %failure.code, "extraction non nommée");
                    self.end_extract(id, ExtractState::Failed, bytes, Some(&failure));
                }
            },
            Err(ExtractError::Canceled) => {
                let state = if self.shutdown.is_some() {
                    ExtractState::Interrupted
                } else {
                    ExtractState::Canceled
                };
                tracing::info!(extraction = %id, etat = state.as_sql(), "extraction arrêtée");
                self.end_extract(id, state, bytes, None);
            }
            Err(e) => {
                let failure = failure(&e);
                tracing::info!(
                    extraction = %id,
                    code = %failure.code,
                    cause = failure.cause.as_deref().unwrap_or(""),
                    "extraction en échec"
                );
                self.end_extract(id, ExtractState::Failed, bytes, Some(&failure));
            }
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
    /// boucle ; le résultat (`trashed`, `trashError`) est noté par une connexion à part,
    /// puis annoncé.
    fn trash_archive(&self, id: &str) {
        let Ok(Some(row)) = extractions::get(&self.conn, id) else {
            return;
        };
        let recycle = self.config.transfer.recycle.clone();
        let db = self.config.db_path.clone();
        let (events, rev) = (self.events.clone(), Arc::clone(&self.rev));
        tokio::task::spawn_blocking(move || {
            let outcome = recycle.put(Path::new(&row.archive));
            match &outcome {
                Ok(()) => tracing::info!(extraction = %row.id, "archive mise à la corbeille"),
                Err(_) => tracing::warn!(extraction = %row.id, "archive non mise à la corbeille"),
            }
            let noted = store::open(&db).and_then(|conn| {
                extractions::set_trash(
                    &conn,
                    &row.id,
                    outcome.as_ref().map(|_| ()).map_err(String::as_str),
                )?;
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
    archive: &Path,
    listing: &Listing,
    staging: &Path,
    opts: &extract::Options,
    cancel: &AtomicBool,
    bytes: &AtomicU64,
    pace: Duration,
) -> Result<Staged, ExtractError> {
    // Un reste du même nom ne peut venir que d'un arrêt brutal avant la reprise : effacé.
    extract::discard(staging).map_err(|e| extract::write_failed(&e))?;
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
    extract::stage(archive, listing, staging, opts, &ctl)
}

/// Au démarrage, avant la reprise des réservations de noms : chaque extraction laissée en
/// route par un arrêt brutal est finie si son renommage était fait (nom final présent,
/// dossier temporaire vide ou absent), sinon son dossier temporaire est effacé et elle
/// finit `interrupted`. Puis le dossier temporaire encore présent d'une extraction finie
/// (effacement en échec, fichier tenu par un antivirus ; ou arrêt entre l'échec noté d'un
/// renommage et l'effacement) est effacé : seulement ceux que le journal désigne, jamais
/// celui d'une extraction de la CLI sans moteur ni d'une autre base. Rend le nombre
/// d'extractions reprises.
pub(crate) fn recover(conn: &mut Connection) -> Result<usize, StoreError> {
    let left = extractions::unfinished(conn)?;
    for row in &left {
        let staging = row.staging_path();
        let renamed = row.state == ExtractState::Committing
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
