//! Rangement selon l'âge (SPEC §7.33) : un passage par jour au plus déplace vers un dossier,
//! ou met à la corbeille, les fichiers arrivés à l'âge de leur règle.
//!
//! La boucle choisit un fichier à la fois et vérifie en base que rien d'autre ne s'en sert ;
//! le journal (`store::tidy::begin`) prend le fichier et sa tâche, puis le disque se touche
//! hors de la boucle ([`act`]). La fin revient à la boucle, qui enregistre le résultat. Au
//! démarrage, [`recover`] finit ou annule ce qu'un arrêt a interrompu. Dans le doute, le
//! fichier reste où il est : rien n'est jamais écrasé ni effacé pour de bon.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use tokio::sync::mpsc;
use tokio::time::Instant;

use super::{Command, Engine, EngineError, Event, Scheduler, now_ms};
use crate::claims::ClaimError;
use crate::recycle::Recycle;
use crate::rules::AgeTo;
use crate::store::tidy::{self, Mark, TidyFile, TidyState};
use crate::store::{self, StoreError, settings, tasks};

#[cfg(test)]
mod tests;

/// Fichiers examinés au plus par passage ; le reste au suivant.
pub const PASS_LIMIT: usize = 200;
/// Noms gardés pour l'annonce d'un passage.
const NAMES: usize = 20;
/// Dernier passage, en millisecondes Unix.
const LAST_PASS: &str = "rules.lastTidy";

/// Rythme des passages ; plus court dans les essais.
#[derive(Debug, Clone)]
pub struct Timing {
    /// Jamais plus tôt après le démarrage du moteur.
    pub first: Duration,
    /// Entre deux passages, d'un lancement du moteur à l'autre.
    pub every: Duration,
    /// Entre deux recherches de fichiers arrivés à l'âge de leur règle.
    pub check: Duration,
    /// Un jour, pour l'âge des fichiers.
    pub day: Duration,
    /// Essais seulement : pause à chaque étape, pour y arrêter le moteur.
    pub pace: Duration,
    /// Essais seulement : déplace toujours par une copie, comme vers un autre volume.
    pub copy: bool,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            first: Duration::from_secs(600),
            every: Duration::from_secs(86_400),
            check: Duration::from_secs(600),
            day: Duration::from_secs(86_400),
            pace: Duration::ZERO,
            copy: false,
        }
    }
}

/// Bilan d'un passage, pour l'annonce.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TidyReport {
    pub moved: u32,
    pub trashed: u32,
    /// Laissés en place pour de bon.
    pub kept: u32,
    /// Dont ceux que la corbeille n'a pas pris.
    pub refused: u32,
    /// Repoussés au passage suivant.
    pub postponed: u32,
    /// Octets déplacés ou mis à la corbeille.
    pub bytes: u64,
    /// Noms des premiers fichiers déplacés ou mis à la corbeille.
    pub names: Vec<String>,
}

/// Un fichier noté, avec ce que sa règle prévoit aujourd'hui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TidyView {
    pub file: TidyFile,
    /// Jour où il a l'âge voulu (millisecondes Unix) ; `None` s'il n'attend plus.
    pub due_at: Option<i64>,
    /// Dossier où il ira ; `None` : à la corbeille, ou il n'attend plus.
    pub folder: Option<PathBuf>,
}

/// Ce qu'est devenu un fichier.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Acted {
    /// À sa nouvelle place ; `copied` : l'original reste à effacer.
    Moved {
        copied: bool,
    },
    Trashed,
    /// Laissé en place pour de bon.
    Kept(&'static str, Option<String>),
    /// Rien n'a bougé, à réessayer.
    Later(&'static str),
    /// Arrêt du moteur, rien n'a bougé.
    Stopped,
    /// Interrompu on ne sait où : le journal reste, le prochain démarrage finit.
    Lost,
}

type Done = (String, Acted);

/// L'action en cours.
struct Live {
    id: String,
    stop: Arc<AtomicBool>,
    /// Copie vers un autre volume : l'arrêt du moteur ne l'attend pas.
    copying: Arc<AtomicBool>,
}

pub(super) struct Tidy {
    /// Fichiers du passage en cours, encore à examiner.
    queue: VecDeque<String>,
    report: Option<TidyReport>,
    running: Option<Live>,
    next_check: Instant,
    done: mpsc::UnboundedSender<Done>,
    done_rx: Option<mpsc::UnboundedReceiver<Done>>,
}

impl Tidy {
    pub(super) fn new(timing: &Timing) -> Self {
        let (done, done_rx) = mpsc::unbounded_channel();
        Tidy {
            queue: VecDeque::new(),
            report: None,
            running: None,
            next_check: Instant::now() + timing.first,
            done,
            done_rx: Some(done_rx),
        }
    }

    pub(super) fn take_done(&mut self) -> mpsc::UnboundedReceiver<Done> {
        self.done_rx
            .take()
            .expect("la boucle ne tourne qu'une fois")
    }

    /// L'arrêt du moteur peut se finir : rien en cours, ou une copie, que la reprise annule.
    pub(super) fn idle(&self) -> bool {
        self.running
            .as_ref()
            .is_none_or(|l| l.copying.load(Ordering::SeqCst))
    }

    pub(super) fn stop(&mut self) {
        self.queue.clear();
        if let Some(live) = &self.running {
            live.stop.store(true, Ordering::SeqCst);
        }
    }

    /// Prochaine recherche ; pendant une action, c'est sa fin qui réveille la boucle.
    pub(super) fn wake(&self, now: Instant) -> Duration {
        if self.running.is_some() {
            return Duration::MAX;
        }
        self.next_check.saturating_duration_since(now)
    }
}

/// Une action à faire sur le disque.
struct Job {
    file: TidyFile,
    /// Nouveau dossier ; `None` : à la corbeille.
    folder: Option<PathBuf>,
    /// Nom voulu à la destination.
    wanted: String,
    recycle: Recycle,
    db: PathBuf,
    pace: Duration,
    copy: bool,
    stop: Arc<AtomicBool>,
    copying: Arc<AtomicBool>,
}

impl Job {
    fn pause(&self) {
        if !self.pace.is_zero() {
            std::thread::sleep(self.pace);
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Le fichier est-il encore celui du téléchargement ? `Some` : ne pas y toucher.
    fn obstacle(&self) -> Option<Acted> {
        let path = Path::new(&self.file.path);
        let meta = match std::fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // Dossier absent aussi : volume débranché, sans doute.
                return Some(match path.parent() {
                    Some(dir) if dir.is_dir() => Acted::Kept("missing", None),
                    _ => Acted::Later("volume"),
                });
            }
            Err(_) => return Some(Acted::Later("volume")),
        };
        if !meta.file_type().is_file() {
            return Some(Acted::Kept("not_a_file", None));
        }
        (!self.file.mark.same(&Mark::of(&meta))).then_some(Acted::Kept("changed", None))
    }
}

/// Agit sur le disque, hors de la boucle. Ce qu'un arrêt brutal laisse est repris par
/// [`recover`].
fn act(job: &Job) -> Acted {
    job.pause();
    if let Some(obstacle) = job.obstacle() {
        return obstacle;
    }
    let Some(folder) = &job.folder else {
        if job.stopped() {
            return Acted::Stopped;
        }
        let path = Path::new(&job.file.path);
        let result = job.recycle.put(path);
        let acted = match result {
            Ok(()) => Acted::Trashed,
            // La corbeille a pris le fichier malgré son erreur.
            Err(_) if gone(path) => Acted::Trashed,
            Err(e) => Acted::Kept("trash_refused", Some(e)),
        };
        job.pause();
        return acted;
    };
    match move_to(job, folder) {
        Ok(acted) => acted,
        Err(e) => {
            tracing::warn!(rangement = %job.file.id, erreur = %e, "fichier non déplacé");
            Acted::Later("disk")
        }
    }
}

/// Le fichier n'est plus là, son dossier si.
fn gone(path: &Path) -> bool {
    matches!(path.try_exists(), Ok(false)) && path.parent().is_some_and(Path::is_dir)
}

fn move_to(job: &Job, folder: &Path) -> Result<Acted, ClaimError> {
    let from = Path::new(&job.file.path);
    let here = from.parent().unwrap_or(from);
    std::fs::create_dir_all(folder)?;
    let same_dir = match (std::fs::canonicalize(here), std::fs::canonicalize(folder)) {
        (Ok(a), Ok(b)) => a == b,
        _ => here == folder,
    };
    if same_dir {
        return Ok(Acted::Kept("already_there", None));
    }
    let conn = store::open(&job.db)?;
    let id = &job.file.id;
    let reserved = tasks::reserved_names(&conn, &folder.to_string_lossy(), "")?;
    let name = crate::claims::reserve(&conn, folder, &job.wanted, &reserved, true, id)?;
    let to = folder.join(name);
    tidy::set_target(&conn, id, &to.to_string_lossy(), None)?;
    job.pause();
    // Vu juste avant d'agir : le fichier a pu changer pendant l'attente.
    if let Some(obstacle) = job.obstacle() {
        return Ok(obstacle);
    }
    if job.stopped() {
        return Ok(Acted::Stopped);
    }
    if !job.copy {
        match crate::moves::rename(from, &to) {
            Ok(false) => {}
            // Renommé, mais le dossier n'a pas pu être vidé sur disque : le fichier est bien
            // à sa nouvelle place, la base doit le dire.
            Err(e) if !(gone(from) && to.exists()) => return Err(e.into()),
            _ => {
                job.pause();
                return Ok(Acted::Moved { copied: false });
            }
        }
    }
    let temp = crate::moves::temp_for(&to);
    if temp.exists() {
        return Ok(Acted::Later("disk"));
    }
    tidy::set_target(
        &conn,
        id,
        &to.to_string_lossy(),
        Some(&temp.to_string_lossy()),
    )?;
    job.copying.store(true, Ordering::SeqCst);
    let copied = crate::moves::copy_to_temp(from, &temp);
    job.pause();
    job.copying.store(false, Ordering::SeqCst);
    // Lu après `copying` : une boucle qui n'attendait plus la copie avait déjà demandé
    // l'arrêt, et la copie ne prend alors jamais son nom.
    let blocked = match copied {
        Err(e) => {
            crate::moves::remove_quietly(&temp, "copie abandonnée");
            return Err(e.into());
        }
        Ok(()) if job.stopped() => Some(Acted::Stopped),
        // L'original a changé pendant la copie : elle ne vaut plus rien.
        Ok(()) => job.obstacle(),
    };
    if let Some(blocked) = blocked {
        crate::moves::remove_quietly(&temp, "copie abandonnée");
        return Ok(blocked);
    }
    if let Err(e) = crate::moves::place_temp(&temp, &to)
        // Nommée, mais le dossier n'a pas pu être vidé sur disque : elle est en place.
        && (temp.exists() || !same_file(&job.file, &to))
    {
        crate::moves::remove_quietly(&temp, "copie abandonnée");
        return Err(e.into());
    }
    job.pause();
    Ok(Acted::Moved { copied: true })
}

/// Le fichier du téléchargement, inchangé, est à `path`.
fn same_file(file: &TidyFile, path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|m| m.file_type().is_file() && file.mark.same(&Mark::of(&m)))
}

/// Efface l'original d'une copie enregistrée, sauf s'il a changé depuis.
fn remove_original(file: &TidyFile) {
    let from = Path::new(&file.path);
    if same_file(file, from) {
        crate::moves::remove_quietly(from, "fin d'un rangement");
    }
}

/// Au démarrage, avant la reprise des noms réservés et toute exécution : finit ou annule les
/// actions qu'un arrêt a interrompues.
///
/// - `moved` : la base désigne la copie ; l'original est effacé ;
/// - `trashing` : fichier parti de son dossier, l'action est faite ; sinon il attend ;
/// - `moving`, copie temporaire : effacée ;
/// - `moving`, le fichier n'est plus qu'à destination, sans qu'une copie ait commencé : le
///   renommage a eu lieu, même si un autre fichier a pris l'ancien nom ;
/// - `moving`, les deux existent après une copie, de mêmes taille et date : la copie était
///   complète ;
/// - sinon le fichier n'a pas bougé : il attend le passage suivant.
pub(super) fn recover(conn: &mut Connection) -> Result<(), StoreError> {
    let now = now_ms();
    for file in tidy::interrupted(conn)? {
        let from = Path::new(&file.path);
        let finished = match (file.state, file.to_path.as_deref().map(Path::new)) {
            (TidyState::Moved, Some(to)) => {
                if to.exists() {
                    remove_original(&file);
                }
                tidy::finish(conn, &file.id)?;
                true
            }
            (TidyState::Trashing, _) if gone(from) => {
                tidy::commit_trash(conn, &file.id, now)?;
                true
            }
            (TidyState::Moving, Some(to)) => {
                if let Some(temp) = &file.temp_path {
                    crate::moves::remove_quietly(Path::new(temp), "copie interrompue");
                }
                let arrived = same_file(&file, to);
                // Reconnu à destination et plus à l'ancienne place : le renommage a eu lieu, même
                // si un autre fichier a pris l'ancien nom (audit R6). Reconnu aux deux : dans le
                // doute, l'original.
                let renamed = file.temp_path.is_none() && !same_file(&file, from);
                if arrived && (renamed || gone(from)) {
                    tidy::commit_move(conn, &file.id, false, now)?;
                    true
                } else if file.temp_path.is_some() && arrived && same_file(&file, from) {
                    tidy::commit_move(conn, &file.id, true, now)?;
                    remove_original(&file);
                    tidy::finish(conn, &file.id)?;
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if !finished {
            tidy::postpone(conn, &file.id, None, now)?;
        }
        tracing::info!(
            rangement = %file.id,
            issue = if finished { "terminé" } else { "annulé, le fichier n'a pas bougé" },
            "rangement interrompu"
        );
    }
    Ok(())
}

impl Engine {
    /// Fichiers que les règles rangeront plus tard, puis bilan des 30 derniers jours.
    pub async fn tidy_files(&self) -> Result<Vec<TidyFile>, EngineError> {
        self.ask(Command::TidyFiles).await
    }

    /// « Garder ce fichier » : le fichier de la tâche n'est plus suivi ; faux s'il ne l'était
    /// pas.
    pub async fn tidy_keep(&self, task_id: &str) -> Result<bool, EngineError> {
        let id = task_id.to_owned();
        self.ask(|reply| Command::TidyKeep(id, reply)).await
    }

    /// « Garder ce fichier », par l'identifiant du fichier noté.
    pub async fn tidy_keep_file(&self, id: &str) -> Result<bool, EngineError> {
        let id = id.to_owned();
        self.ask(|reply| Command::TidyKeepFile(id, reply)).await
    }

    /// Fichiers notés, sans les sous-titres qui suivent leur vidéo : à venir du premier au
    /// dernier jour prévu, puis les derniers rangements, du plus récent au plus ancien.
    pub async fn tidy_views(&self) -> Result<Vec<TidyView>, EngineError> {
        self.ask(|reply| Command::TidyViews(None, reply)).await
    }

    /// Le fichier noté à la dernière fin de la tâche.
    pub async fn tidy_of_task(&self, task_id: &str) -> Result<Option<TidyView>, EngineError> {
        let id = Some(task_id.to_owned());
        let found = self.ask(|reply| Command::TidyViews(id, reply)).await?;
        Ok(found.into_iter().next())
    }
}

impl Scheduler {
    /// Fichiers notés tels que les clients les voient ; `task` : celui de cette tâche.
    pub(super) fn tidy_views(&self, task: Option<&str>) -> Result<Vec<TidyView>, StoreError> {
        let files = match task {
            Some(id) => tidy::of_task(&self.conn, id)?.into_iter().collect(),
            None => tidy::list(&self.conn)?,
        };
        let rules = store::rules::list(&self.conn)?;
        let day = millis(self.config.planning.tidy.day);
        let mut views: Vec<TidyView> = files
            .into_iter()
            .filter(TidyFile::is_main)
            .map(|file| {
                let age = (file.state == TidyState::Waiting)
                    .then(|| tidy::ruling(&rules, &file))
                    .flatten()
                    .and_then(|rule| rule.actions.age.as_ref());
                TidyView {
                    due_at: age.map(|a| {
                        file.finished_at
                            .saturating_add(i64::from(a.days).saturating_mul(day))
                    }),
                    folder: age.and_then(|a| match &a.to {
                        AgeTo::Folder(f) => {
                            Some(crate::rules::folder_dir(Path::new(&file.base), f))
                        }
                        AgeTo::Trash => None,
                    }),
                    file,
                }
            })
            .collect();
        // Tri stable : le bilan garde son ordre, après ce qui est à venir.
        views.sort_by_key(|v| match v.file.acted_at {
            None => (0, v.due_at.unwrap_or(i64::MIN)),
            Some(_) => (1, 0),
        });
        Ok(views)
    }

    /// Avance le rangement : fichier suivant du passage, ou nouveau passage s'il est dû.
    pub(super) fn tidy_step(&mut self) {
        while self.tidy.running.is_none() {
            if let Some(id) = self.tidy.queue.pop_front() {
                if let Err(e) = self.tidy_launch(&id) {
                    tracing::warn!(rangement = %id, erreur = %e, "rangement non commencé");
                }
                continue;
            }
            self.end_pass();
            let now = Instant::now();
            if now < self.tidy.next_check {
                return;
            }
            self.tidy.next_check = now + self.config.planning.tidy.check;
            if let Err(e) = self.open_pass() {
                tracing::warn!(erreur = %e, "rangement selon l'âge impossible");
            }
            if self.tidy.queue.is_empty() {
                return;
            }
        }
    }

    /// Ouvre un passage si le dernier est assez ancien et qu'un fichier a l'âge voulu.
    fn open_pass(&mut self) -> Result<(), StoreError> {
        let timing = &self.config.planning.tidy;
        let (every, day) = (millis(timing.every), millis(timing.day));
        let now = now_ms();
        tidy::purge(&self.conn, now)?;
        let rules = store::rules::list(&self.conn)?;
        let due = tidy::due(&self.conn, &rules, now, day, PASS_LIMIT)?;
        if due.is_empty() {
            return Ok(());
        }
        let last = settings::get(&self.conn, LAST_PASS)?.and_then(|v| v.as_i64());
        if let Some(last) = last {
            // Horloge revenue en arrière : le délai repart d'ici, au lieu d'attendre la date
            // du dernier passage.
            if last > now {
                return settings::set(&self.conn, LAST_PASS, &now.into());
            }
            if now - last < every {
                return Ok(());
            }
        }
        settings::set(&self.conn, LAST_PASS, &now.into())?;
        tracing::info!(
            fichiers = due.len(),
            "rangement selon l'âge : passage commencé"
        );
        self.tidy.queue = due.into();
        self.tidy.report = Some(TidyReport::default());
        Ok(())
    }

    /// Annonce le passage fini, s'il y en avait un et qu'il a fait quelque chose.
    fn end_pass(&mut self) {
        let Some(report) = self.tidy.report.take() else {
            return;
        };
        tracing::info!(
            deplaces = report.moved,
            corbeille = report.trashed,
            gardes = report.kept,
            repousses = report.postponed,
            "rangement selon l'âge : passage fini"
        );
        if report.moved + report.trashed + report.kept > 0 {
            // Hors de l'instantané : révision courante, sans l'augmenter. Un fichier déplacé a
            // déjà annoncé sa tâche.
            let _ = self.events.send(Event::Tidied {
                rev: self.rev.load(Ordering::SeqCst),
                report: Box::new(report),
            });
        }
    }

    /// Vérifie en base que le fichier peut être rangé, puis lance l'action.
    fn tidy_launch(&mut self, id: &str) -> Result<(), EngineError> {
        let Some(file) = tidy::get(&self.conn, id)?.filter(|f| f.state == TidyState::Waiting)
        else {
            return Ok(());
        };
        let rules = store::rules::list(&self.conn)?;
        let Some((rule, age)) = tidy::ruling(&rules, &file)
            .and_then(|rule| rule.actions.age.as_ref().map(|age| (rule, age)))
        else {
            return Ok(());
        };
        // Jours augmentés depuis le début du passage : il n'a plus l'âge voulu (audit R2). Un
        // sous-titre suit sa vidéo, déjà rangée.
        let day = millis(self.config.planning.tidy.day);
        let due = file
            .finished_at
            .saturating_add(i64::from(age.days).saturating_mul(day));
        if file.is_main() && due > now_ms() {
            return Ok(());
        }
        if let Some(acted) = self.tidy_refusal(&file)? {
            self.tidy_record(&file, acted);
            return Ok(());
        }
        let folder = match &age.to {
            AgeTo::Trash => None,
            AgeTo::Folder(folder) => Some(crate::rules::folder_dir(Path::new(&file.base), folder)),
        };
        let wanted = self.tidy_name(&file)?;
        if !tidy::begin(&self.conn, id, &rule.name, now_ms())? {
            return Ok(());
        }
        let (stop, copying) = (Arc::<AtomicBool>::default(), Arc::<AtomicBool>::default());
        let timing = &self.config.planning.tidy;
        let job = Job {
            file,
            folder,
            wanted,
            recycle: self.config.transfer.recycle.clone(),
            db: self.config.db_path.clone(),
            pace: timing.pace,
            copy: timing.copy,
            stop: Arc::clone(&stop),
            copying: Arc::clone(&copying),
        };
        self.tidy.running = Some(Live {
            id: id.to_owned(),
            stop,
            copying,
        });
        let done = self.tidy.done.clone();
        tokio::task::spawn_blocking(move || {
            // Une panique ne doit pas laisser la boucle attendre une fin qui ne viendra pas.
            let acted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| act(&job)))
                .unwrap_or(Acted::Lost);
            let _ = done.send((job.file.id, acted));
        });
        Ok(())
    }

    /// Ce que la base sait déjà : fichier encore employé, déplacé par l'utilisateur, ou
    /// suspect.
    fn tidy_refusal(&self, file: &TidyFile) -> Result<Option<Acted>, EngineError> {
        let path = Path::new(&file.path);
        let task = match &file.task_id {
            Some(id) => match tasks::load_task(&self.conn, id) {
                Ok(task) => Some(task),
                Err(StoreError::TaskNotFound { .. }) => None,
                Err(e) => return Err(e.into()),
            },
            None => None,
        };
        if let Some(task) = &task {
            if task.state != tasks::TaskState::Completed
                || task.moving
                || self.running.contains_key(&task.id)
            {
                return Ok(Some(Acted::Later("in_use")));
            }
            let here = task
                .file_name
                .as_ref()
                .is_some_and(|name| Path::new(&task.dest_dir).join(name) == path);
            if file.is_main() && !here {
                return Ok(Some(Acted::Kept("moved", None)));
            }
        }
        if store::extractions::busy(&self.conn, &file.path)? {
            return Ok(Some(Acted::Later("in_use")));
        }
        if store::scan::path_is_suspect(&self.conn, path)? {
            return Ok(Some(Acted::Kept("suspect", None)));
        }
        if file.action == tidy::TidyAction::Trash
            && !matches!(
                self.config.transfer.recycle,
                Recycle::System | Recycle::Folder(_)
            )
        {
            // Jamais d'effacement définitif.
            return Ok(Some(Acted::Kept("trash_refused", None)));
        }
        Ok(None)
    }

    /// Nom voulu à la destination : celui du fichier ; un sous-titre suit le nom qu'y a pris
    /// sa vidéo (« Film (1).mp4 », « Film (1).fr.vtt »).
    fn tidy_name(&self, file: &TidyFile) -> Result<String, EngineError> {
        let name = file_name(&file.path);
        if file.is_main() {
            return Ok(name);
        }
        let Some(main) = tidy::get(&self.conn, &file.group_id)? else {
            return Ok(name);
        };
        let Some(to) = &main.to_path else {
            return Ok(name);
        };
        let (old, new) = (file_name(&main.path), file_name(to));
        let (old, new) = (
            crate::rules::split_name(&old).0,
            crate::rules::split_name(&new).0,
        );
        Ok(match name.strip_prefix(old) {
            Some(rest) if rest.starts_with('.') => format!("{new}{rest}"),
            _ => name,
        })
    }

    /// Fin d'une action : la base suit le disque.
    pub(super) fn tidied(&mut self, id: &str, acted: Acted) {
        if self.tidy.running.as_ref().is_some_and(|l| l.id == id) {
            self.tidy.running = None;
        }
        if let Ok(Some(file)) = tidy::get(&self.conn, id) {
            self.tidy_record(&file, acted);
        }
    }

    fn tidy_record(&mut self, file: &TidyFile, acted: Acted) {
        let (id, now) = (file.id.as_str(), now_ms());
        let report = self.tidy.report.get_or_insert_default();
        let mut count = |counter: fn(&mut TidyReport) -> &mut u32, acted: bool| {
            // Un sous-titre ne compte pas à part.
            if !file.is_main() {
                return;
            }
            *counter(report) += 1;
            if acted {
                report.bytes += file.mark.size;
                if report.names.len() < NAMES {
                    report.names.push(file_name(&file.path));
                }
            }
        };
        let saved = match acted {
            Acted::Moved { copied } => {
                count(|r| &mut r.moved, true);
                tidy::commit_move(&mut self.conn, id, copied, now).and_then(|_| {
                    if copied {
                        remove_original(file);
                        tidy::finish(&self.conn, id)?;
                    }
                    self.queue_companions(id)
                })
            }
            Acted::Trashed => {
                count(|r| &mut r.trashed, true);
                tidy::commit_trash(&mut self.conn, id, now).and_then(|()| self.queue_companions(id))
            }
            Acted::Kept(reason, error) => {
                count(|r| &mut r.kept, false);
                if reason == "trash_refused" {
                    count(|r| &mut r.refused, false);
                }
                tracing::info!(rangement = %id, raison = reason, "fichier laissé en place");
                tidy::keep(&self.conn, id, reason, error.as_deref(), now)
            }
            Acted::Later(reason) => {
                count(|r| &mut r.postponed, false);
                tracing::info!(rangement = %id, raison = reason, "rangement repoussé");
                tidy::postpone(&self.conn, id, Some(reason), now)
            }
            Acted::Stopped => tidy::postpone(&self.conn, id, None, now),
            Acted::Lost => {
                tracing::error!(rangement = %id, "rangement interrompu : repris au démarrage");
                return;
            }
        };
        if let Err(e) = saved {
            // Le journal reste : la tâche reste prise, et le démarrage suivant finit.
            tracing::error!(rangement = %id, erreur = %e, "rangement non enregistré");
        }
        // La tâche n'est plus prise : son emplacement, nouveau ou non, est annoncé.
        if file.is_main()
            && file.state != TidyState::Waiting
            && let Some(task_id) = &file.task_id
        {
            let _ = self.relocated(task_id, None);
        }
    }

    /// Les sous-titres d'une vidéo rangée viennent aussitôt après elle.
    fn queue_companions(&mut self, main: &str) -> Result<(), StoreError> {
        if self.shutdown.is_none() {
            for id in tidy::companions(&self.conn, main)?.into_iter().rev() {
                self.tidy.queue.push_front(id);
            }
        }
        Ok(())
    }
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}
