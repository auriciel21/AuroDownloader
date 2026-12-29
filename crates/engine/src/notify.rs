//! Notifications du moteur (SPEC §7.24, phase 9, étape 4) : le moteur prévient lui-même un
//! service (ntfy, Gotify, webhook) quand un événement choisi arrive.
//!
//! Un abonné interne aux événements du moteur ([`run`]), hors de la boucle du
//! planificateur : une notification ne retarde jamais un téléchargement. Les événements
//! d'une fenêtre sont regroupés ([`batch`]), mis en mots ([`message`]) puis envoyés par
//! `net::Client` (proxy compris, jamais de redirection suivie), trois essais au plus. Rien
//! n'est gardé en base que le résultat du dernier envoi. Un message ne contient jamais
//! d'adresse ni de chemin ; le jeton reste au coffre et ne paraît dans aucun journal.

pub mod batch;
pub mod message;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use reqwest::Url;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use serde_json::json;
use tokio::sync::{broadcast, watch};

use crate::net::{self, NetError};
use crate::scheduler::tidy::TidyReport;
use crate::scheduler::{Engine, Event, WeakEngine};
use crate::store::notify::{NotifyEvent, TargetKind, TargetRow};
use crate::store::tasks::TaskState;
use batch::{Batcher, Route};
use message::Rendered;

/// Longueur maximale d'un nom de destination, en caractères.
pub const MAX_NAME: usize = 100;
/// Longueur maximale d'une adresse, en octets.
pub const MAX_URL: usize = 2048;
/// Longueur maximale d'un jeton, en octets.
pub const MAX_TOKEN: usize = 1024;

/// Rythme des notifications (SPEC §7.24) ; plus court dans les tests.
#[derive(Debug, Clone)]
pub struct Timing {
    /// Les événements arrivés dans ce délai après le premier font un seul message.
    pub window: Duration,
    /// Messages au plus par destination et par heure.
    pub per_hour: usize,
    /// Attentes avant le deuxième et le troisième essai.
    pub retries: [Duration; 2],
    /// `Retry-After` suivi jusqu'à cette durée.
    pub max_retry_after: Duration,
    /// Délai d'une requête entière.
    pub timeout: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            window: Duration::from_secs(30),
            per_hour: 30,
            retries: [Duration::from_secs(10), Duration::from_secs(60)],
            max_retry_after: Duration::from_secs(60),
            timeout: Duration::from_secs(15),
        }
    }
}

/// Longueur du détail d'un échec dans un message, en caractères.
pub const MAX_DETAIL: usize = 200;

/// Détail d'un échec prêt à sortir de la machine (SPEC §7.24, décision du 2026-12-15) :
/// nettoyé comme le diagnostic (`logs::scrub_text` : adresses réduites à leur protocole,
/// chemins, nom de l'utilisateur et jetons masqués), sur une ligne, coupé à
/// [`MAX_DETAIL`] caractères ; `None` s'il ne reste rien.
pub fn clean_detail(text: &str, masks: &crate::logs::Masks) -> Option<String> {
    let clean = crate::logs::scrub_text(text, masks);
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.is_empty() {
        return None;
    }
    if clean.chars().count() <= MAX_DETAIL {
        return Some(clean);
    }
    let mut cut: String = clean.chars().take(MAX_DETAIL - 1).collect();
    cut.push('…');
    Some(cut)
}

/// Un événement, tel qu'un message le montre : jamais d'adresse ni de chemin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Happening {
    pub event: NotifyEvent,
    /// Nom du fichier (ou de la vidéo, du torrent, de la copie de site) ; nom du projet
    /// pour [`NotifyEvent::NewItems`].
    pub name: Option<String>,
    pub size: Option<u64>,
    /// Éléments nouveaux ([`NotifyEvent::NewItems`]).
    pub count: u32,
    /// Code d'erreur d'un échec (SPEC §6.8).
    pub error: Option<String>,
    /// Détail d'un échec, ou nom de la menace d'un fichier suspect, nettoyé par
    /// [`clean_detail`].
    pub detail: Option<String>,
    /// Bilan d'un passage ([`NotifyEvent::Tidied`]).
    pub tidy: Option<TidyReport>,
}

impl Happening {
    fn of(event: NotifyEvent, name: Option<String>) -> Happening {
        Happening {
            event,
            name,
            size: None,
            count: 0,
            error: None,
            detail: None,
            tidy: None,
        }
    }
}

/// Ce que l'abonné demande au moteur d'une tâche qui vient de changer d'état.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskNote {
    /// Tâche interne (flux d'une vidéo, fichier coché d'une copie de site) : jamais
    /// notifiée.
    pub internal: bool,
    pub name: String,
    pub size: Option<u64>,
    pub error_code: Option<String>,
    /// Détail de l'échec, tel que le moteur l'a enregistré : nettoyé avant d'être envoyé.
    pub error_detail: Option<String>,
    /// Copie de site d'un projet : son nom et les fichiers copiés à ce lancement.
    pub project: Option<(String, u64)>,
}

/// Échec d'un envoi : son code (SPEC §6.8), le statut HTTP s'il y en a un.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SendFailure {
    pub code: &'static str,
    pub status: Option<u16>,
    retryable: bool,
    retry_after: Option<Duration>,
}

impl SendFailure {
    fn net(error: &NetError) -> SendFailure {
        SendFailure {
            code: error.error_code().unwrap_or("NET_UNREACHABLE"),
            status: None,
            retryable: error.retryable(),
            retry_after: None,
        }
    }

    fn status(status: u16, retry_after: Option<Duration>) -> SendFailure {
        SendFailure {
            code: "HTTP_STATUS",
            status: Some(status),
            retryable: matches!(status, 408 | 429) || (500..600).contains(&status),
            retry_after,
        }
    }

    fn secret() -> SendFailure {
        SendFailure {
            code: "SECRET_UNAVAILABLE",
            status: None,
            retryable: false,
            retry_after: None,
        }
    }

    /// Texte enregistré et montré : « HTTP 401 », ou le code.
    pub fn text(&self) -> String {
        match self.status {
            Some(status) => format!("HTTP {status}"),
            None => self.code.to_owned(),
        }
    }
}

/// Une adresse du réseau local, reconnue à l'écriture (SPEC §7.24) : IP privée, de
/// bouclage ou de lien local, nom en `.local`, `.lan`, `.home.arpa` ou `.localhost`, ou
/// nom sans point.
pub fn is_local(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let bare = net::dial::bare(host);
    if let Ok(ip) = bare.parse::<std::net::IpAddr>() {
        return !net::reach::is_public(ip);
    }
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    !name.contains('.')
        || [".local", ".lan", ".home.arpa", ".localhost"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
}

/// Sujet ntfy : lettres, chiffres, `-` et `_`, 64 au plus.
fn valid_topic(topic: &str) -> bool {
    (1..=64).contains(&topic.len())
        && topic
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Un jeton : caractères ASCII visibles, sans espace, [`MAX_TOKEN`] octets au plus.
pub fn valid_token(token: &str) -> bool {
    (1..=MAX_TOKEN).contains(&token.len()) && token.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

/// Vérifie l'adresse d'une destination : HTTP(S), sans identifiants écrits dedans, un
/// sujet pour ntfy, sans paramètres pour Gotify (le jeton n'y va jamais) ; avec un jeton,
/// `https://` hors du réseau local.
pub fn check_target(kind: TargetKind, text: &str, has_token: bool) -> Result<Url, String> {
    if text.len() > MAX_URL {
        return Err(format!("adresse : {MAX_URL} octets au plus"));
    }
    let url = Url::parse(text.trim()).map_err(|_| "adresse illisible".to_owned())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("adresse : http:// ou https:// attendu".into());
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err("adresse sans hôte".into());
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err("adresse : pas d'identifiants écrits dedans (le jeton à part)".into());
    }
    if url.fragment().is_some() {
        return Err("adresse : pas de fragment (#…)".into());
    }
    match kind {
        TargetKind::Ntfy => {
            let segments: Vec<&str> = url
                .path_segments()
                .map(|s| s.filter(|s| !s.is_empty()).collect())
                .unwrap_or_default();
            if url.query().is_some() || segments.last().is_none_or(|t| !valid_topic(t)) {
                return Err(
                    "ntfy : adresse du sujet attendue (https://ntfy.sh/mon-sujet ; lettres, \
                     chiffres, - et _)"
                        .into(),
                );
            }
        }
        TargetKind::Gotify => {
            if url.query().is_some() {
                return Err(
                    "Gotify : adresse du serveur, sans paramètres (le jeton à part)".into(),
                );
            }
        }
        TargetKind::Webhook => {}
    }
    if has_token && url.scheme() == "http" && !is_local(&url) {
        return Err(
            "un jeton ne part en http:// que vers le réseau local : utiliser https://".into(),
        );
    }
    Ok(url)
}

/// La requête d'un message vers une destination : adresse, en-têtes, corps JSON.
fn request(
    target: &TargetRow,
    token: Option<&str>,
    rendered: &Rendered,
) -> Result<(Url, HeaderMap, Vec<u8>), SendFailure> {
    let bad = || SendFailure {
        code: "INTERNAL",
        status: None,
        retryable: false,
        retry_after: None,
    };
    let mut url = Url::parse(&target.url).map_err(|_| bad())?;
    let mut headers = HeaderMap::new();
    let mut secret = |name: HeaderName, value: String| -> Result<(), SendFailure> {
        let mut value = HeaderValue::from_str(&value).map_err(|_| bad())?;
        value.set_sensitive(true);
        headers.insert(name, value);
        Ok(())
    };
    let body = match target.kind {
        TargetKind::Ntfy => {
            // Publication en JSON à la racine du serveur : le sujet va dans le corps.
            let topic = url
                .path_segments()
                .and_then(|mut s| s.rfind(|s| !s.is_empty()))
                .map(str::to_owned)
                .ok_or_else(bad)?;
            url.path_segments_mut()
                .map_err(|()| bad())?
                .pop_if_empty()
                .pop()
                .push("");
            if let Some(token) = token {
                secret(AUTHORIZATION, format!("Bearer {token}"))?;
            }
            json!({
                "topic": topic,
                "title": rendered.title,
                "message": rendered.message,
                "priority": if rendered.problem { 4 } else { 3 },
                "tags": [if rendered.problem { "warning" } else { "arrow_down" }],
            })
        }
        TargetKind::Gotify => {
            url.path_segments_mut()
                .map_err(|()| bad())?
                .pop_if_empty()
                .push("message");
            if let Some(token) = token {
                secret(HeaderName::from_static("x-gotify-key"), token.to_owned())?;
            }
            json!({
                "title": rendered.title,
                "message": rendered.message,
                "priority": if rendered.problem { 8 } else { 5 },
            })
        }
        TargetKind::Webhook => {
            if let Some(token) = token {
                secret(AUTHORIZATION, format!("Bearer {token}"))?;
            }
            rendered.webhook.clone()
        }
    };
    let body = serde_json::to_vec(&body).map_err(|_| bad())?;
    Ok((url, headers, body))
}

/// Envoie un message à une destination ; `retry` : trois essais au plus (SPEC §7.24),
/// sinon un seul (`notify.test`).
pub(crate) async fn deliver(
    engine: &Engine,
    target: &TargetRow,
    rendered: &Rendered,
    timing: &Timing,
    retry: bool,
) -> Result<(), SendFailure> {
    let (client, vault) = engine.notify_kit();
    let token = match target.secret_ref.clone() {
        None => None,
        Some(id) => match tokio::task::spawn_blocking(move || vault.get(&id)).await {
            Ok(Ok(Some(token))) => Some(token),
            _ => return Err(SendFailure::secret()),
        },
    };
    let client = client
        .reaching(target.public_only)
        .map_err(|e| SendFailure::net(&e))?;
    let (url, headers, body) = request(target, token.as_deref(), rendered)?;
    let mut attempt = 0;
    loop {
        let result = match client
            .post_json(&url, headers.clone(), body.clone(), timing.timeout)
            .await
        {
            Ok((status, _)) if (200..300).contains(&status) => return Ok(()),
            Ok((status, retry_after)) => SendFailure::status(status, retry_after),
            Err(e) => SendFailure::net(&e),
        };
        if !retry || !result.retryable || attempt >= timing.retries.len() {
            return Err(result);
        }
        let wait = result.retry_after.map_or(timing.retries[attempt], |asked| {
            asked.min(timing.max_retry_after)
        });
        tokio::time::sleep(wait).await;
        attempt += 1;
    }
}

/// L'abonné : suit les événements du moteur jusqu'à son arrêt. `signal` change quand les
/// destinations changent.
pub(crate) async fn run(
    engine: WeakEngine,
    mut events: broadcast::Receiver<Event>,
    timing: Timing,
    mut signal: watch::Receiver<u64>,
) {
    use tokio::sync::broadcast::error::RecvError;
    let mut stopped = engine.stopped();
    let mut notifier = Notifier {
        engine,
        timing,
        targets: Vec::new(),
        known: HashMap::new(),
        had_end: false,
        disk_told: HashSet::new(),
        batch: Batcher::default(),
    };
    notifier.reload().await;
    if let Some(handle) = notifier.engine.upgrade()
        && let Ok(projects) = handle.projects().await
    {
        notifier.known = projects
            .into_iter()
            .filter_map(|p| p.feed.checked_at.map(|at| (p.id, at)))
            .collect();
    }
    loop {
        let wake = notifier
            .batch
            .next_wake(notifier.timing.window, notifier.timing.per_hour);
        let sleep = async {
            match wake {
                Some(at) => tokio::time::sleep_until(at.into()).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = stopped.changed() => break,
            changed = signal.changed() => {
                if changed.is_err() {
                    break;
                }
                notifier.reload().await;
            }
            event = events.recv() => match event {
                Ok(event) => notifier.on_event(event).await,
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            },
            () = sleep => notifier.flush(false),
        }
    }
}

struct Notifier {
    engine: WeakEngine,
    timing: Timing,
    /// Destinations activées.
    targets: Vec<TargetRow>,
    /// Fin du dernier passage connu de chaque flux.
    known: HashMap<String, i64>,
    /// Une tâche a fini depuis la dernière annonce de [`NotifyEvent::QueueDone`].
    had_end: bool,
    /// Tâches déjà annoncées en pause faute de place, jusqu'à leur fin.
    disk_told: HashSet<String>,
    batch: Batcher,
}

impl Notifier {
    async fn reload(&mut self) {
        let Some(handle) = self.engine.upgrade() else {
            return;
        };
        match handle.notify_targets().await {
            Ok(all) => self.targets = all.into_iter().filter(|t| t.enabled).collect(),
            Err(e) => tracing::warn!(erreur = %e, "destinations des notifications illisibles"),
        }
    }

    fn wants(&self, event: NotifyEvent) -> bool {
        self.targets.iter().any(|t| t.events.contains(&event))
    }

    /// Ce que le détail d'un échec ne doit jamais montrer : dossiers de cette machine, nom
    /// de l'utilisateur (comme le diagnostic, `logs::Masks::of_machine`).
    async fn masks(&self) -> crate::logs::Masks {
        let Some(handle) = self.engine.upgrade() else {
            return crate::logs::Masks::default();
        };
        let download_dir = handle.download_dir().await.ok().flatten();
        crate::logs::Masks::of_machine(Some(handle.data_dir()), download_dir.as_deref())
    }

    async fn note(&self, task_id: &str) -> Option<TaskNote> {
        let handle = self.engine.upgrade()?;
        handle
            .notify_task(task_id)
            .await
            .ok()
            .flatten()
            .filter(|note| !note.internal)
    }

    async fn on_event(&mut self, event: Event) {
        match event {
            Event::StateChanged {
                task_id,
                from,
                to,
                pause_reason,
                error_code,
                ..
            } => {
                self.on_state(&task_id, from, to, pause_reason.as_deref(), error_code)
                    .await;
            }
            // Fichier jugé suspect par l'antivirus (SPEC §7.26), à la fin ou à la demande ;
            // fichiers cochés d'une copie de site compris.
            Event::Scanned {
                task_id,
                scan: Some(scan),
                ..
            } if scan.state == "suspect" && self.wants(NotifyEvent::Suspect) => {
                let Some(handle) = self.engine.upgrade() else {
                    return;
                };
                let Ok(Some(note)) = handle.notify_task(&task_id).await else {
                    return;
                };
                let mut happening = Happening::of(NotifyEvent::Suspect, Some(note.name));
                happening.size = note.size;
                if let Some(threat) = &scan.detail {
                    happening.detail = clean_detail(threat, &self.masks().await);
                }
                self.batch.push(happening, Instant::now());
            }
            // Rangement selon l'âge (SPEC §7.33) : ce qui a bougé, ou que la corbeille n'a pas
            // pris ; pas un fichier que l'utilisateur a lui-même changé ou déplacé.
            Event::Tidied { report, .. }
                if report.moved + report.trashed + report.refused > 0
                    && self.wants(NotifyEvent::Tidied) =>
            {
                let mut happening = Happening::of(NotifyEvent::Tidied, None);
                happening.tidy = Some(*report);
                self.batch.push(happening, Instant::now());
            }
            Event::Removed { task_id, .. } => {
                self.disk_told.remove(&task_id);
                self.check_idle().await;
            }
            Event::ProjectChanged {
                project_id,
                project,
                ..
            } => match project {
                None => {
                    self.known.remove(&project_id);
                }
                Some(project) => {
                    let Some(at) = project.feed.checked_at else {
                        return;
                    };
                    let known = self.known.insert(project_id, at);
                    if known.is_some_and(|before| before >= at) {
                        return;
                    }
                    let found = project.feed.found.unwrap_or(0);
                    if found > 0 && self.wants(NotifyEvent::NewItems) {
                        let mut happening =
                            Happening::of(NotifyEvent::NewItems, Some(project.spec.name.clone()));
                        happening.count = found;
                        self.batch.push(happening, Instant::now());
                    }
                }
            },
            _ => {}
        }
    }

    async fn on_state(
        &mut self,
        task_id: &str,
        from: TaskState,
        to: TaskState,
        pause_reason: Option<&str>,
        error_code: Option<String>,
    ) {
        if self.targets.is_empty() {
            return;
        }
        // Un torrent a fini de télécharger quand il commence à partager : la fin de son
        // partage n'est pas une nouvelle fin.
        let completed =
            to == TaskState::Seeding || (to == TaskState::Completed && from != TaskState::Seeding);
        let disk_full = to == TaskState::Paused && pause_reason == Some("disk_full");
        if completed || to == TaskState::Failed {
            self.disk_told.remove(task_id);
            let wanted = [
                NotifyEvent::Completed,
                NotifyEvent::Failed,
                NotifyEvent::NewItems,
                NotifyEvent::QueueDone,
            ];
            if !wanted.into_iter().any(|e| self.wants(e)) {
                return;
            }
            let Some(note) = self.note(task_id).await else {
                return;
            };
            self.had_end = true;
            let now = Instant::now();
            if completed {
                if self.wants(NotifyEvent::Completed) {
                    let mut happening = Happening::of(NotifyEvent::Completed, Some(note.name));
                    happening.size = note.size;
                    self.batch.push(happening, now);
                }
                if let Some((project, files)) = note.project
                    && files > 0
                    && self.wants(NotifyEvent::NewItems)
                {
                    let mut happening = Happening::of(NotifyEvent::NewItems, Some(project));
                    happening.count = u32::try_from(files).unwrap_or(u32::MAX);
                    self.batch.push(happening, now);
                }
            } else if self.wants(NotifyEvent::Failed) {
                let mut happening = Happening::of(NotifyEvent::Failed, Some(note.name));
                happening.error = error_code.or(note.error_code);
                if let Some(detail) = &note.error_detail {
                    happening.detail = clean_detail(detail, &self.masks().await);
                }
                self.batch.push(happening, now);
            }
            self.check_idle().await;
        } else if disk_full {
            if self.wants(NotifyEvent::DiskFull)
                && !self.disk_told.contains(task_id)
                && let Some(note) = self.note(task_id).await
            {
                self.disk_told.insert(task_id.to_owned());
                self.batch.push(
                    Happening::of(NotifyEvent::DiskFull, Some(note.name)),
                    Instant::now(),
                );
            }
            self.check_idle().await;
        } else if matches!(to, TaskState::Paused | TaskState::Cancelled) {
            self.check_idle().await;
        }
    }

    /// Plus rien à télécharger depuis une fin : [`NotifyEvent::QueueDone`], une fois, avec
    /// les événements de la fenêtre en cours.
    async fn check_idle(&mut self) {
        if !self.had_end || !self.wants(NotifyEvent::QueueDone) {
            return;
        }
        let Some(handle) = self.engine.upgrade() else {
            return;
        };
        if let Ok(0) = handle.pending_count().await {
            self.had_end = false;
            self.batch
                .push(Happening::of(NotifyEvent::QueueDone, None), Instant::now());
            self.flush(true);
        }
    }

    /// Envoie les messages prêts ; `force` : sans attendre la fin de la fenêtre.
    fn flush(&mut self, force: bool) {
        let routes: Vec<Route<'_>> = self
            .targets
            .iter()
            .map(|t| Route {
                id: &t.id,
                events: &t.events,
            })
            .collect();
        let batches = self.batch.take(
            Instant::now(),
            self.timing.window,
            self.timing.per_hour,
            &routes,
            force,
        );
        if batches.is_empty() {
            return;
        }
        let Some(handle) = self.engine.upgrade() else {
            return;
        };
        for batch in batches {
            let Some(target) = self.targets.iter().find(|t| t.id == batch.target_id) else {
                continue;
            };
            let rendered = message::render(
                &batch.items,
                batch.dropped,
                target.language,
                target.discreet,
            );
            let (handle, target, timing) = (handle.clone(), target.clone(), self.timing.clone());
            tokio::spawn(async move {
                let result = deliver(&handle, &target, &rendered, &timing, true).await;
                let error = result.err().map(|f| f.text());
                match &error {
                    Some(e) => {
                        tracing::warn!(destination = %target.id, erreur = %e, "notification non envoyée");
                    }
                    None => tracing::debug!(destination = %target.id, "notification envoyée"),
                }
                let _ = handle.notify_record(&target.id, error).await;
            });
        }
    }
}
