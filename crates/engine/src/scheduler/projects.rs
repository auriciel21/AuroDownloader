//! Projets dans la boucle du moteur (SPEC §7.18 quater, F-44) : enregistrement, lancement à
//! la main ou à l'heure dite, occurrence manquée faite une fois au démarrage suivant,
//! occurrence sautée quand la tâche du projet tourne encore.
//!
//! Un projet a une tâche de copie, créée à son premier lancement et reprise aux suivants :
//! mise à jour sur place (`update_site`) d'une copie finie ou en échec, reprise d'une copie
//! en pause ; une copie annulée ou retirée en fait créer une nouvelle.
//!
//! Un flux (F-47, SPEC §7.23) n'a pas de tâche à lui : il est lu hors de la boucle, puis
//! chaque fichier de ses éléments nouveaux devient une tâche ordinaire, dans un sous-dossier
//! au nom du projet. Au premier passage, seuls ses `feed_first` éléments les plus récents
//! sont pris ; les autres sont notés vus. En mode vidéos (phase 9, étape 3), le lien de chaque
//! élément nouveau devient une tâche vidéo (yt-dlp), 10 au plus par passage.

use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

use super::{
    AddTask, Command, EngineError, Event, MediaRequest, Scheduler, SiteRequest, check_site,
    valid_languages,
};
use crate::feed;
use crate::net::filename::{NameRules, sanitize};
use crate::net::reach::LocalGuard;
use crate::store::projects::{
    self, FeedPass, Project, ProjectKind, ProjectSpec, Schedule, VideoFeed,
};
use crate::store::tasks::{self, TaskState, load_task};

/// Nom d'un projet au plus, en caractères.
pub const MAX_PROJECT_NAME: usize = 100;

/// Éléments nouveaux d'un flux pris en un passage, au plus ; les suivants attendent le
/// passage suivant (un flux dont les clés changent à chaque lecture ne télécharge pas tout
/// d'un coup).
pub const MAX_FEED_ITEMS_PER_PASS: usize = 100;

/// Vidéos d'un abonnement prises en un passage, au plus (garde contre un flux trop large :
/// celui de toute une instance, SPEC §7.23, « Abonnements vidéo », décision du 2026-12-15).
pub const MAX_VIDEOS_PER_PASS: u32 = 10;

/// Expression du titre d'un abonnement vidéo, au plus, en caractères.
const MAX_TITLE_FILTER: usize = 500;

/// Le filtre du titre d'un abonnement vidéo : sans casse.
fn title_regex(pattern: &str) -> Result<regex::Regex, regex::Error> {
    crate::rules::compile(&format!("(?i){pattern}"))
}

/// La copie que lance un projet. Une copie sans aucun filtre ne prend pas de fichier ; des
/// fichiers seuls sans filtre les prennent tous (comme `auro links` sans option).
pub(super) fn site_request(spec: &ProjectSpec) -> SiteRequest {
    let s = &spec.settings;
    let files_only = !spec.copy_site;
    SiteRequest {
        page_url: spec.page_url.clone(),
        depth: Some(s.depth),
        max_pages: Some(s.max_pages),
        max_bytes: Some(s.max_bytes),
        exclude: s.exclude.clone(),
        same_folder: s.same_folder,
        ignore_robots: s.ignore_robots,
        files: Vec::new(),
        files_only,
        keep_tree: spec.keep_tree,
        filters: (files_only || !spec.filters.is_empty()).then(|| spec.filters.clone()),
        new_only: spec.new_only,
    }
}

impl Scheduler {
    pub(super) fn projects(&self) -> Result<Vec<Project>, EngineError> {
        Ok(projects::list(&self.conn)?)
    }

    /// Prochain lancement d'un programme, en millisecondes Unix, d'après l'heure locale du
    /// moteur (horloge des plages, réglable dans les tests). À intervalle : `last_run` (le
    /// dernier lancement) plus l'intervalle, s'il est encore à venir, sinon maintenant plus
    /// l'intervalle.
    /// Toujours à venir : pendant l'heure répétée du passage à l'heure d'hiver, l'heure
    /// locale suivante peut tomber, en UTC, avant maintenant ; c'est alors la suivante
    /// (audit G7).
    fn next_run_of(&self, schedule: Schedule, last_run: Option<i64>) -> i64 {
        let now = self.now_local();
        let (minute, days) = match schedule {
            Schedule::At { minute, days } => (minute, days),
            Schedule::Every { minutes } => {
                let every = i64::from(minutes) * 60_000;
                return last_run
                    .map(|at| at.saturating_add(every))
                    .filter(|&at| at > now.utc_ms)
                    .unwrap_or(now.utc_ms.saturating_add(every));
            }
        };
        let mut after = now.local_ms();
        let mut at = now.utc_ms;
        for _ in 0..3 {
            let local = crate::schedule::next_at(minute, days, after);
            at = now.utc_of(&self.conn, local);
            if at > now.utc_ms {
                break;
            }
            after = local;
        }
        at
    }

    /// Crée (sans `project_id`) ou remplace un projet, vérifié comme la copie qu'il lancera ;
    /// `remote` : par une connexion à jeton (dossier sous celui des téléchargements, réseau
    /// public seulement pour un projet qu'elle crée).
    pub(super) fn set_project(
        &mut self,
        project_id: Option<String>,
        mut spec: ProjectSpec,
        sub_dir: &[String],
        remote: bool,
        public_only: bool,
        paused: Option<bool>,
    ) -> Result<String, EngineError> {
        spec.name = spec.name.trim().to_owned();
        if spec.name.is_empty() || spec.name.chars().count() > MAX_PROJECT_NAME {
            return Err(EngineError::BadRequest(format!(
                "projet : un nom de 1 à {MAX_PROJECT_NAME} caractères"
            )));
        }
        if projects::name_taken(&self.conn, &spec.name, project_id.as_deref())? {
            return Err(EngineError::ProjectExists(spec.name));
        }
        if let Some(Schedule::Every { minutes }) = spec.schedule
            && !(projects::MIN_EVERY..=projects::MAX_EVERY).contains(&minutes)
        {
            return Err(EngineError::BadRequest(format!(
                "projet : un intervalle de {} minutes à {} jours",
                projects::MIN_EVERY,
                projects::MAX_EVERY / (24 * 60)
            )));
        }
        if spec.kind == ProjectKind::Feed {
            if spec.copy_site {
                return Err(EngineError::BadRequest(
                    "projet : un flux ne copie pas de site".into(),
                ));
            }
            if spec.feed_first > projects::MAX_FEED_FIRST {
                return Err(EngineError::BadRequest(format!(
                    "projet : de 0 à {} éléments au premier passage",
                    projects::MAX_FEED_FIRST
                )));
            }
            // Chaque élément n'est pris qu'une fois : « nouveaux seulement » n'a pas de sens.
            spec.new_only = false;
            spec.keep_tree = false;
            if let Some(video) = &mut spec.video {
                if self.tools.is_none() {
                    return Err(EngineError::BadRequest(
                        "projet : vidéos seulement sous Windows et Linux (SPEC §7.17)".into(),
                    ));
                }
                if !spec.filters.is_empty() {
                    return Err(EngineError::BadRequest(
                        "projet : un flux de vidéos n'a que le filtre du titre".into(),
                    ));
                }
                if spec.feed_first > projects::MAX_VIDEO_FIRST {
                    return Err(EngineError::BadRequest(format!(
                        "projet : de 0 à {} vidéos au premier passage",
                        projects::MAX_VIDEO_FIRST
                    )));
                }
                if !valid_languages(&video.subtitles) {
                    return Err(EngineError::BadRequest(
                        "projet : au plus 20 codes de langue de sous-titres".into(),
                    ));
                }
                video.title_filter = video
                    .title_filter
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_owned);
                if let Some(pattern) = &video.title_filter
                    && (pattern.chars().count() > MAX_TITLE_FILTER || title_regex(pattern).is_err())
                {
                    return Err(EngineError::BadRequest(
                        "projet : expression du titre invalide".into(),
                    ));
                }
            }
        } else if spec.video.is_some() {
            return Err(EngineError::BadRequest(
                "projet : seul un flux prend des vidéos".into(),
            ));
        }
        let checked = check_site(&site_request(&spec))?;
        spec.page_url = checked.page.to_string();
        spec.settings = checked.settings;
        if let Some(filters) = checked.filters {
            spec.filters = filters;
        }
        // Dossier et file : vérifiés maintenant, gardés tels quels (un dossier absent suit
        // le réglage des téléchargements à chaque lancement). Un sous-dossier est créé
        // maintenant, et son chemin devient le dossier du projet.
        if sub_dir.is_empty() {
            self.destination(spec.dest_dir.clone(), spec.queue_id.clone(), remote)?;
        } else {
            spec.dest_dir = Some(self.resolve_sub_dir(
                spec.dest_dir.clone(),
                spec.queue_id.clone(),
                remote,
                sub_dir,
            )?);
        }
        let previous = match &project_id {
            Some(id) => projects::get(&self.conn, id)?,
            None => None,
        };
        // Un projet modifié garde le compte de son intervalle depuis son dernier lancement,
        // et sa pause, sauf si elle est donnée (SPEC §7.27) ; en pause, rien n'est prévu.
        let last_run = previous.as_ref().and_then(|p| p.last_run_at);
        let paused = paused.unwrap_or_else(|| previous.as_ref().is_some_and(|p| p.paused));
        let next = spec
            .schedule
            .filter(|_| !paused)
            .map(|s| self.next_run_of(s, last_run));
        let id = match project_id {
            Some(id) => {
                if !projects::replace(&self.conn, &id, &spec, next, paused)? {
                    return Err(EngineError::ProjectNotFound(id));
                }
                // Un autre flux, ou plus un flux : ce qu'il a vu ne vaut plus.
                if previous.is_some_and(|p| {
                    p.spec.kind == ProjectKind::Feed
                        && (spec.kind != ProjectKind::Feed || p.spec.page_url != spec.page_url)
                }) {
                    projects::forget_feed(&self.conn, &id)?;
                }
                id
            }
            None => projects::create(&self.conn, &spec, next, public_only, paused)?,
        };
        self.projects_due = None;
        self.project_changed(&id);
        Ok(id)
    }

    /// Met un projet en pause, ou le reprend (SPEC §7.27) : en pause, son prochain lancement
    /// s'efface et son programme reste ; repris, son prochain lancement est recalculé (à
    /// intervalle : depuis son dernier lancement).
    pub(super) fn pause_project(
        &mut self,
        project_id: &str,
        paused: bool,
    ) -> Result<(), EngineError> {
        let project = projects::get(&self.conn, project_id)?
            .ok_or_else(|| EngineError::ProjectNotFound(project_id.to_owned()))?;
        let next = project
            .spec
            .schedule
            .filter(|_| !paused)
            .map(|s| self.next_run_of(s, project.last_run_at));
        projects::set_paused(&self.conn, project_id, paused, next)?;
        self.projects_due = None;
        self.project_changed(project_id);
        Ok(())
    }

    /// Supprime un projet ; sa tâche et ses fichiers restent.
    pub(super) fn delete_project(&mut self, project_id: &str) -> Result<(), EngineError> {
        if !projects::delete(&self.conn, project_id)? {
            return Err(EngineError::ProjectNotFound(project_id.to_owned()));
        }
        self.projects_due = None;
        let project_id = project_id.to_owned();
        self.emit(|rev| Event::ProjectChanged {
            rev,
            project_id,
            project: None,
        });
        Ok(())
    }

    /// Lance un projet : sa copie mise à jour, reprise, ou créée, et rend sa tâche ; ou la
    /// lecture de son flux, sans tâche. Une copie qui tourne encore, ou un flux en cours de
    /// lecture, est refusé (`INVALID_STATE`).
    pub(super) fn run_project(&mut self, project_id: &str) -> Result<Option<String>, EngineError> {
        let project = projects::get(&self.conn, project_id)?
            .ok_or_else(|| EngineError::ProjectNotFound(project_id.to_owned()))?;
        let task_id = match project.spec.kind {
            ProjectKind::Site => Some(self.run_copy(&project)?),
            ProjectKind::Feed => {
                self.read_feed(&project)?;
                None
            }
        };
        let now = self.now_local().utc_ms;
        projects::mark_run(&self.conn, project_id, task_id.as_deref(), now)?;
        // À intervalle, compté depuis ce lancement, même fait à la main ; en pause, rien
        // n'est prévu (SPEC §7.27).
        if let Some(every @ Schedule::Every { .. }) = project.spec.schedule
            && !project.paused
        {
            projects::set_next_run(
                &self.conn,
                project_id,
                Some(self.next_run_of(every, Some(now))),
            )?;
            self.projects_due = None;
        }
        self.project_changed(project_id);
        Ok(task_id)
    }

    /// La copie d'un projet : mise à jour, reprise, ou créée.
    fn run_copy(&mut self, project: &Project) -> Result<String, EngineError> {
        let task = match &project.task_id {
            Some(id) => load_task(&self.conn, id).ok(),
            None => None,
        };
        let task_id = match task {
            Some(task)
                if self.running.contains_key(&task.id)
                    || !matches!(
                        task.state,
                        TaskState::Paused
                            | TaskState::Completed
                            | TaskState::Failed
                            | TaskState::Cancelled
                    ) =>
            {
                return Err(Self::invalid(&task, "lancement du projet"));
            }
            Some(task) if task.state == TaskState::Paused => {
                self.resume(&task.id)?;
                task.id
            }
            Some(task)
                if matches!(task.state, TaskState::Completed | TaskState::Failed)
                    && task.file_name.is_some()
                    && self.same_copy(&task.id, &project.spec)? =>
            {
                // Les réglages du projet, peut-être changés depuis, valent pour ce lancement.
                let request = site_request(&project.spec);
                let checked = check_site(&request)?;
                crate::store::site::set_settings(
                    &self.conn,
                    &task.id,
                    &checked.settings,
                    checked.filters.as_ref(),
                    project.spec.keep_tree,
                    project.spec.new_only,
                )?;
                self.update_site(&task.id)?;
                task.id
            }
            // Jamais lancé, retiré, annulé, ou en échec avant d'avoir son dossier : une
            // nouvelle copie.
            _ => self.add_site(
                AddTask {
                    site: Some(site_request(&project.spec)),
                    dest_dir: project.spec.dest_dir.clone(),
                    queue_id: project.spec.queue_id.clone(),
                    remote: project.public_only,
                    public_only: project.public_only,
                    ..AddTask::default()
                },
                tasks::Start::default(),
            )?,
        };
        Ok(task_id)
    }

    /// Lit le flux d'un projet hors de la boucle ; le résultat revient par
    /// `Command::FeedRead`.
    fn read_feed(&mut self, project: &Project) -> Result<(), EngineError> {
        if self.feeds_reading.contains(&project.id) {
            return Err(EngineError::ProjectBusy(project.id.clone()));
        }
        let url = crate::net::parse_url(&project.spec.page_url)?;
        let client = if project.public_only {
            self.config.client.restricted().map_err(EngineError::Url)?
        } else {
            self.config.client.clone()
        };
        let (etag, modified) = (
            project.feed.etag.clone(),
            project.feed.last_modified.clone(),
        );
        let (id, read_url, done) = (
            project.id.clone(),
            project.spec.page_url.clone(),
            self.feeds_done.clone(),
        );
        let (public_only, start_public) =
            (project.public_only, self.config.transfer.site_start_public);
        self.feeds_reading.insert(project.id.clone());
        tokio::spawn(async move {
            // Garde du réseau local (audit S1) : un flux public ne fait pas lire le réseau
            // local ; un projet à jeton a déjà le client restreint.
            let guard = LocalGuard::new(&url, public_only, start_public).await;
            let result = feed::read(
                &client,
                &url,
                etag.as_deref(),
                modified.as_deref(),
                guard.as_ref(),
            )
            .await;
            if let Some(commands) = done.upgrade() {
                let _ = commands
                    .send(Command::FeedRead(id, read_url, Box::new(result)))
                    .await;
            }
        });
        Ok(())
    }

    /// Fin de la lecture d'un flux : ses éléments nouveaux deviennent des tâches, le passage
    /// s'enregistre et s'annonce. Le résultat d'un projet supprimé, ou dont l'adresse a
    /// changé pendant la lecture, est oublié.
    pub(super) fn feed_read(
        &mut self,
        project_id: &str,
        read_url: &str,
        result: Result<feed::Read, feed::ReadError>,
    ) {
        self.feeds_reading.remove(project_id);
        let Ok(Some(project)) = projects::get(&self.conn, project_id) else {
            return;
        };
        if project.spec.kind != ProjectKind::Feed || project.spec.page_url != read_url {
            return;
        }
        let at = self.now_local().utc_ms;
        let saved = match result {
            Err(e) => {
                tracing::warn!(projet = %project_id, erreur = %e, "flux non lu");
                let error = e.to_string();
                projects::save_feed_pass(
                    &self.conn,
                    project_id,
                    &FeedPass {
                        announced: None,
                        validators: None,
                        found: 0,
                        error: Some(&error),
                        at,
                        title: None,
                    },
                )
            }
            Ok(feed::Read::NotModified) => projects::save_feed_pass(
                &self.conn,
                project_id,
                &FeedPass {
                    announced: None,
                    validators: None,
                    found: 0,
                    error: None,
                    at,
                    title: None,
                },
            ),
            Ok(feed::Read::Feed {
                feed,
                etag,
                last_modified,
                announced,
                refused,
            }) => {
                let (found, error) = match &project.spec.video {
                    Some(video) => self.take_feed_videos(&project, video, &feed, &refused),
                    None => self.take_feed_items(&project, &feed, &refused),
                };
                let announced = announced.map(|u| u.to_string());
                projects::save_feed_pass(
                    &self.conn,
                    project_id,
                    &FeedPass {
                        announced: announced.as_deref(),
                        validators: Some((etag.as_deref(), last_modified.as_deref())),
                        found,
                        error: error.as_deref(),
                        at,
                        title: feed.title.as_deref(),
                    },
                )
            }
        };
        if let Err(e) = saved {
            tracing::warn!(projet = %project_id, erreur = %e, "passage du flux non enregistré");
        }
        self.project_changed(project_id);
    }

    /// Les éléments nouveaux d'un flux en tâches, puis notés vus ; rend leur nombre, et la
    /// première erreur d'ajout (l'élément n'est alors pas noté : il revient au passage
    /// suivant, ses fichiers déjà ajoutés retrouvés par leur clé d'idempotence). Un fichier
    /// d'un hôte de `refused` n'est pas pris, et l'erreur le dit (audit S1).
    fn take_feed_items(
        &mut self,
        project: &Project,
        read: &feed::Feed,
        refused: &HashMap<String, feed::Refusal>,
    ) -> (u32, Option<String>) {
        let items = feed::newest_first(&read.items);
        let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
        let seen = projects::feed_seen_any(&self.conn, &project.id)
            .and_then(|any| Ok((any, projects::feed_seen(&self.conn, &project.id, &keys)?)));
        let (first, seen) = match seen {
            Ok(found) => (!found.0, found.1),
            Err(e) => return (0, Some(e.to_string())),
        };
        let filters = &project.spec.filters;
        let regex = filters
            .regex
            .as_deref()
            .and_then(|r| crate::rules::compile(r).ok());
        let today = self.today();
        let folder = feed_folder(project);
        let mut handled = std::collections::HashSet::new();
        let fresh = items
            .into_iter()
            .filter(|i| !seen.contains(&i.key) && handled.insert(i.key.as_str()));
        let mut marks: Vec<(&str, bool)> = Vec::new();
        let (mut found, mut error) = (0u32, None);
        for (n, item) in fresh.enumerate() {
            if first && n >= project.spec.feed_first as usize {
                marks.push((&item.key, false));
                continue;
            }
            if n >= MAX_FEED_ITEMS_PER_PASS {
                break;
            }
            let mut added = 0;
            let mut failed = false;
            let picks = feed::picks(item, filters, regex.as_ref(), today);
            for (i, pick) in picks.iter().enumerate() {
                // Hôte refusé par la garde du réseau local (audit S1) : fichier non pris,
                // l'élément est noté vu (décision de l'utilisateur du 2026-12-05).
                if let Some(refusal) = pick.url.host_str().and_then(|h| refused.get(h)) {
                    tracing::warn!(projet = %project.id, erreur = %refusal, "fichier d'un flux non pris");
                    error.get_or_insert_with(|| refusal.to_string());
                    continue;
                }
                let task = AddTask {
                    url: pick.url.to_string(),
                    dest_dir: project.spec.dest_dir.clone(),
                    queue_id: project.spec.queue_id.clone(),
                    file_name: pick.name.clone(),
                    sub_dir: vec![folder.clone()],
                    idempotency_key: Some(feed_task_key(&project.id, &item.key, i)),
                    remote: project.public_only,
                    public_only: project.public_only,
                    ..AddTask::default()
                };
                match self.add(task) {
                    Ok(_) => added += 1,
                    Err(e) => {
                        tracing::warn!(projet = %project.id, erreur = %e, "fichier d'un flux non ajouté");
                        error.get_or_insert_with(|| e.to_string());
                        failed = true;
                    }
                }
            }
            if failed {
                continue;
            }
            if added > 0 {
                found += 1;
            }
            marks.push((&item.key, added > 0));
        }
        let at = self.now_local().utc_ms;
        if let Err(e) = projects::mark_feed_items(&mut self.conn, &project.id, &marks, at) {
            error.get_or_insert_with(|| e.to_string());
        }
        (found, error)
    }

    /// Les éléments nouveaux d'un abonnement vidéo en tâches vidéo, puis notés vus (SPEC
    /// §7.23, « Abonnements vidéo ») : même premier passage et même reprise que
    /// [`Self::take_feed_items`], le lien de l'élément confié à yt-dlp, [`MAX_VIDEOS_PER_PASS`]
    /// au plus. Sans les outils, rien n'est noté vu : les éléments reviennent au premier
    /// passage après leur installation.
    fn take_feed_videos(
        &mut self,
        project: &Project,
        video: &VideoFeed,
        read: &feed::Feed,
        refused: &HashMap<String, feed::Refusal>,
    ) -> (u32, Option<String>) {
        let items = feed::newest_first(&read.items);
        let keys: Vec<&str> = items.iter().map(|i| i.key.as_str()).collect();
        let seen = projects::feed_seen_any(&self.conn, &project.id)
            .and_then(|any| Ok((any, projects::feed_seen(&self.conn, &project.id, &keys)?)));
        let (first, seen) = match seen {
            Ok(found) => (!found.0, found.1),
            Err(e) => return (0, Some(e.to_string())),
        };
        let mut handled = std::collections::HashSet::new();
        let fresh: Vec<&feed::Item> = items
            .into_iter()
            .filter(|i| !seen.contains(&i.key) && handled.insert(i.key.as_str()))
            .collect();
        if fresh.is_empty() {
            return (0, None);
        }
        if !self.tools.as_ref().is_some_and(|t| t.status().ready()) {
            return (
                0,
                Some(
                    "outils vidéo manquants : yt-dlp, ffmpeg ou ffprobe n'est pas installé".into(),
                ),
            );
        }
        let regex = video
            .title_filter
            .as_deref()
            .and_then(|r| title_regex(r).ok());
        let today = self.today();
        let folder = feed_folder(project);
        let mut marks: Vec<(&str, bool)> = Vec::new();
        let (mut found, mut error) = (0u32, None);
        for (n, item) in fresh.into_iter().enumerate() {
            if first && n >= project.spec.feed_first as usize {
                marks.push((&item.key, false));
                continue;
            }
            // Au premier passage, `feed_first` (10 au plus) borne déjà les vidéos prises.
            if n >= MAX_FEED_ITEMS_PER_PASS || (!first && found >= MAX_VIDEOS_PER_PASS) {
                break;
            }
            let title = item.title.as_deref().unwrap_or_default();
            if regex.as_ref().is_some_and(|r| !r.is_match(title)) {
                marks.push((&item.key, false));
                continue;
            }
            let Some(link) = item
                .link
                .as_ref()
                .filter(|u| matches!(u.scheme(), "http" | "https"))
            else {
                error.get_or_insert_with(|| "élément sans lien vers sa page : ignoré".into());
                marks.push((&item.key, false));
                continue;
            };
            // Hôte refusé par la garde du réseau local (audit S1) : noté vu, comme un fichier.
            if let Some(refusal) = link.host_str().and_then(|h| refused.get(h)) {
                tracing::warn!(projet = %project.id, erreur = %refusal, "vidéo d'un flux non prise");
                error.get_or_insert_with(|| refusal.to_string());
                marks.push((&item.key, false));
                continue;
            }
            let task = AddTask {
                url: link.to_string(),
                media: Some(MediaRequest {
                    page_url: link.to_string(),
                    format: video.quality.format(),
                    container: None,
                    subtitles: video.subtitles.clone(),
                    title: Some(feed::video_title(item, today)),
                }),
                dest_dir: project.spec.dest_dir.clone(),
                queue_id: project.spec.queue_id.clone(),
                sub_dir: vec![folder.clone()],
                idempotency_key: Some(feed_task_key(&project.id, &item.key, 0)),
                remote: project.public_only,
                public_only: project.public_only,
                ..AddTask::default()
            };
            match self.add(task) {
                Ok(_) => {
                    found += 1;
                    marks.push((&item.key, true));
                }
                Err(e) => {
                    tracing::warn!(projet = %project.id, erreur = %e, "vidéo d'un flux non ajoutée");
                    error.get_or_insert_with(|| e.to_string());
                }
            }
        }
        let at = self.now_local().utc_ms;
        if let Err(e) = projects::mark_feed_items(&mut self.conn, &project.id, &marks, at) {
            error.get_or_insert_with(|| e.to_string());
        }
        (found, error)
    }

    /// Le jour local du moteur : celui d'un élément sans date.
    fn today(&self) -> feed::Day {
        let local = self.now_local().local_ms();
        let date = time::OffsetDateTime::from_unix_timestamp(local.div_euclid(1000))
            .map_or(time::Date::MIN, |d| d.date());
        feed::Day {
            year: date.year(),
            month: u8::from(date.month()),
            day: date.day(),
        }
    }

    /// Annonce un projet tel qu'il est maintenant.
    fn project_changed(&self, project_id: &str) {
        let project = projects::get(&self.conn, project_id)
            .ok()
            .flatten()
            .map(Box::new);
        let project_id = project_id.to_owned();
        self.emit(|rev| Event::ProjectChanged {
            rev,
            project_id,
            project,
        });
    }

    /// La copie `task_id` est-elle celle que le projet lancerait : même page, même mode ?
    /// Sinon (projet modifié), une nouvelle copie.
    fn same_copy(&self, task_id: &str, spec: &ProjectSpec) -> Result<bool, EngineError> {
        let job = crate::store::site::load_job(&self.conn, task_id)?;
        let mode = if spec.copy_site {
            crate::store::site::Mode::Copy
        } else {
            crate::store::site::Mode::Files
        };
        Ok(job.page_url == spec.page_url && job.mode == mode)
    }

    /// Lance les projets dus (une seule fois chacun, même après plusieurs occurrences
    /// manquées), puis prévoit leur occurrence suivante ; une occurrence dont la copie tourne
    /// encore est sautée. Rien tant que le réseau est dit inutilisable (Android : moteur
    /// démarré en arrière-plan, « Wi-Fi seulement », SPEC §4.4 et §7.15) : les projets dus
    /// partent quand il le redevient ; sur le bureau, il l'est toujours.
    pub(super) fn check_projects(&mut self) {
        if !self.network_usable {
            return;
        }
        let now = self.now_local().utc_ms;
        if self.projects_due.is_none() {
            self.projects_due = Some(projects::next_due(&self.conn).ok().flatten());
        }
        if !self.projects_due.flatten().is_some_and(|at| at <= now) {
            return;
        }
        let due = projects::due(&self.conn, now).unwrap_or_default();
        for project in due {
            match self.run_project(&project.id) {
                Ok(_) => {}
                Err(EngineError::InvalidState { .. } | EngineError::ProjectBusy(_)) => {
                    let _ = projects::mark_skipped(&self.conn, &project.id, now);
                    tracing::info!(projet = %project.id, "projet encore en cours : occurrence sautée");
                }
                Err(e) => {
                    tracing::warn!(projet = %project.id, erreur = %e, "projet non lancé");
                }
            }
            // Une seule fois : le programme s'efface ; sinon l'occurrence suivante (à
            // intervalle : depuis maintenant, lancé ou sauté).
            let next = project
                .spec
                .schedule
                .filter(|s| !matches!(s, Schedule::At { days: 0, .. }))
                .map(|s| self.next_run_of(s, Some(now)));
            let _ = projects::set_next_run(&self.conn, &project.id, next);
            self.project_changed(&project.id);
        }
        self.projects_due = Some(projects::next_due(&self.conn).ok().flatten());
    }

    /// Délai jusqu'au prochain lancement prévu d'un projet ; sans réseau, aucun (le retour
    /// du réseau, une commande, réveille la boucle).
    pub(super) fn projects_wake(&self, _now: Instant) -> Duration {
        if !self.network_usable {
            return Duration::MAX;
        }
        match self.projects_due {
            None => Duration::ZERO,
            Some(None) => Duration::MAX,
            Some(Some(at)) => {
                let now = self.now_local().utc_ms;
                Duration::from_millis(u64::try_from(at.saturating_sub(now)).unwrap_or(0))
            }
        }
    }
}

/// Sous-dossier des tâches d'un flux : le nom du projet, nettoyé.
fn feed_folder(project: &Project) -> String {
    match sanitize(&project.spec.name, NameRules::native()) {
        name if name.is_empty() || name == "." || name == ".." => "Flux".to_owned(),
        name => name,
    }
}

/// Clé d'idempotence du `n`-ième fichier d'un élément d'un flux : un passage repris après
/// un arrêt ne l'ajoute pas deux fois.
fn feed_task_key(project_id: &str, item_key: &str, n: usize) -> String {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(item_key.as_bytes());
    let hex: String = digest[..12].iter().map(|b| format!("{b:02x}")).collect();
    format!("feed:{project_id}:{hex}:{n}")
}

#[cfg(test)]
mod tests;
