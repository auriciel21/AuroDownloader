//! Lien neuf attendu du navigateur (SPEC §7.13 bis, phase 11, étape 2) : l'utilisateur
//! demande de remplacer un lien expiré, sa page d'origine s'ouvre, et le prochain
//! téléchargement que l'extension confie au relais prend la place de l'ancienne adresse.
//!
//! Une attente à la fois, en mémoire seulement, 10 minutes au plus. Rien n'est changé dans la
//! tâche avant que la nouvelle adresse ait répondu avec le même fichier (taille, et morceaux
//! déjà reçus) ; un autre fichier devient un téléchargement à part, en pause, et l'attente
//! continue.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{AddTask, Command, Engine, EngineError, Event, SourceFacts};
use crate::net;
use crate::store;
use crate::store::tasks::{TaskKind, TaskState};
use crate::transfer;

/// Durée d'une attente.
pub const WAIT: Duration = Duration::from_secs(10 * 60);

/// L'attente en cours, telle que les clients la voient.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub task_id: String,
    /// Page d'origine à ouvrir ; `None` : inconnue.
    pub page_url: Option<String>,
    /// Fin de l'attente, en millisecondes Unix.
    pub until: i64,
}

/// Ce qui arrive à une attente, annoncé par [`Event::Refresh`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Commencée.
    Waiting,
    /// La tâche a sa nouvelle adresse et reprend : attente finie.
    Taken,
    /// Autre fichier, ajouté à part en pause ; l'attente continue. `found` : sa taille
    /// (inconnue : `None`) ; égale à `expected`, c'est son contenu qui diffère.
    Mismatch {
        added: String,
        expected: u64,
        found: Option<u64>,
    },
    /// Le moteur n'a pas pu lire l'adresse, laissée au navigateur ; l'attente continue.
    Unreachable,
    Cancelled,
    Expired,
}

impl Step {
    pub fn as_str(&self) -> &'static str {
        match self {
            Step::Waiting => "waiting",
            Step::Taken => "taken",
            Step::Mismatch { .. } => "mismatch",
            Step::Unreachable => "unreachable",
            Step::Cancelled => "cancelled",
            Step::Expired => "expired",
        }
    }
}

/// Un lien confié par l'extension.
#[derive(Debug, Clone, Default)]
pub struct Offered {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub page_url: Option<String>,
    /// Clé d'idempotence du téléchargement à part (fichier d'une autre taille).
    pub idempotency_key: Option<String>,
}

/// Ce que le moteur a fait d'un lien confié.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Rien n'attendait ce lien : à ajouter comme d'habitude.
    NotWaiting,
    /// Pris par la tâche qui attendait.
    Taken(String),
    /// Autre fichier : ajouté à part, en pause.
    Added(String),
}

#[derive(Debug)]
struct Pending {
    generation: u64,
    view: View,
    /// Un lien est en cours de vérification : les suivants s'ajoutent comme d'habitude.
    checking: bool,
}

/// L'attente du moteur, partagée par ses copies.
#[derive(Debug, Default)]
pub(super) struct Waits {
    pending: Mutex<Option<Pending>>,
    next: AtomicU64,
}

impl Waits {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Pending>> {
        self.pending
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Commence une attente ; rend son numéro et la tâche de celle qu'elle remplace.
    fn start(&self, view: View) -> (u64, Option<String>) {
        let generation = self.next.fetch_add(1, Ordering::SeqCst) + 1;
        let old = self.lock().replace(Pending {
            generation,
            view,
            checking: false,
        });
        (generation, old.map(|p| p.view.task_id))
    }

    fn view(&self) -> Option<View> {
        self.lock().as_ref().map(|p| p.view.clone())
    }

    /// Prend l'attente pour vérifier un lien.
    fn claim(&self) -> Option<(u64, String)> {
        let mut pending = self.lock();
        let p = pending.as_mut().filter(|p| !p.checking)?;
        p.checking = true;
        Some((p.generation, p.view.task_id.clone()))
    }

    /// Rend l'attente après une vérification sans suite ; faux si elle a fini entre-temps.
    fn release(&self, generation: u64) -> bool {
        match self.lock().as_mut() {
            Some(p) if p.generation == generation => {
                p.checking = false;
                true
            }
            _ => false,
        }
    }

    fn is_current(&self, generation: u64) -> bool {
        self.lock()
            .as_ref()
            .is_some_and(|p| p.generation == generation)
    }

    /// Finit cette attente ; rend sa tâche, ou `None` si elle est déjà finie.
    fn finish(&self, generation: u64) -> Option<String> {
        let mut pending = self.lock();
        if pending.as_ref().is_some_and(|p| p.generation == generation) {
            return pending.take().map(|p| p.view.task_id);
        }
        None
    }
}

/// Rend l'attente si la vérification est abandonnée (connexion fermée).
struct Checking<'a>(&'a Waits, u64);

impl Drop for Checking<'_> {
    fn drop(&mut self) {
        self.0.release(self.1);
    }
}

/// La page donnée avec un ajout ou un lien : HTTP(S), sans ancre, nom ni mot de passe.
pub fn clean_page(page: &str) -> Option<String> {
    let mut url = reqwest::Url::parse(page).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    url.set_fragment(None);
    url.set_username("").ok()?;
    url.set_password(None).ok()?;
    Some(url.to_string())
}

impl Engine {
    fn announce_refresh(&self, task_id: String, step: Step) {
        let _ = self.events.send(Event::Refresh {
            rev: self.rev(),
            task_id,
            step,
        });
    }

    /// Page d'origine d'une tâche (`task.get`, SPEC §7.13 bis), comme dans la bibliothèque.
    pub async fn origin_page(&self, task_id: &str) -> Result<Option<String>, EngineError> {
        let id = task_id.to_owned();
        self.ask(|reply| Command::OriginPage(id, reply)).await
    }

    /// Attend du navigateur le lien neuf d'une tâche arrêtée ; remplace l'attente en cours.
    pub async fn start_refresh(&self, task_id: &str) -> Result<View, EngineError> {
        self.start_refresh_for(task_id, WAIT).await
    }

    pub(super) async fn start_refresh_for(
        &self,
        task_id: &str,
        wait: Duration,
    ) -> Result<View, EngineError> {
        let task = self.get(task_id).await?;
        if task.kind != TaskKind::Http {
            return Err(EngineError::BadRequest(
                "lien neuf : seulement pour le téléchargement d'un fichier".into(),
            ));
        }
        if !waits_for_link(task.state) {
            return Err(EngineError::InvalidState {
                task_id: task_id.to_owned(),
                state: task.state.as_sql(),
                action: "attendre un lien neuf",
            });
        }
        let view = View {
            task_id: task_id.to_owned(),
            page_url: self.origin_page(task_id).await?,
            until: store::now_ms() + i64::try_from(wait.as_millis()).unwrap_or(i64::MAX / 2),
        };
        let (generation, replaced) = self.waits.start(view.clone());
        if let Some(old) = replaced.filter(|old| old != task_id) {
            self.announce_refresh(old, Step::Cancelled);
        }
        self.announce_refresh(task_id.to_owned(), Step::Waiting);
        // Fin de l'attente, hors de la boucle et sans garder de poignée du moteur.
        let mut stopped = self.stopped.clone();
        let (waits, events, rev) = (
            Arc::clone(&self.waits),
            self.events.clone(),
            Arc::clone(&self.rev),
        );
        tokio::spawn(async move {
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                _ = stopped.changed() => return,
            }
            if let Some(task_id) = waits.finish(generation) {
                let _ = events.send(Event::Refresh {
                    rev: rev.load(Ordering::SeqCst),
                    task_id,
                    step: Step::Expired,
                });
            }
        });
        Ok(view)
    }

    /// L'attente en cours.
    pub fn refresh_wait(&self) -> Option<View> {
        self.waits.view()
    }

    /// Finit l'attente de cette tâche ; faux si elle n'attendait pas.
    pub fn cancel_refresh(&self, task_id: &str) -> bool {
        {
            let mut pending = self.waits.lock();
            if pending.as_ref().is_none_or(|p| p.view.task_id != task_id) {
                return false;
            }
            *pending = None;
        }
        self.announce_refresh(task_id.to_owned(), Step::Cancelled);
        true
    }

    /// Un téléchargement capté par l'extension, proposé à la tâche qui attend un lien neuf.
    /// Une adresse illisible par le moteur est une erreur : le navigateur, qui sait
    /// peut-être la lire, garde son téléchargement.
    pub async fn offer_refresh(&self, offered: Offered) -> Result<Outcome, EngineError> {
        if net::check_url(&offered.url).is_err() {
            return Ok(Outcome::NotWaiting);
        }
        let Some((generation, task_id)) = self.waits.claim() else {
            return Ok(Outcome::NotWaiting);
        };
        let _checking = Checking(&self.waits, generation);
        net::check_task_headers(&offered.headers)
            .map_err(|e| EngineError::BadRequest(e.to_string()))?;
        // Tâche retirée, repartie ou finie entre-temps : elle n'attend plus rien.
        let gone = |engine: &Engine| {
            if let Some(task_id) = engine.waits.finish(generation) {
                engine.announce_refresh(task_id, Step::Cancelled);
            }
            Ok(Outcome::NotWaiting)
        };
        match self.get(&task_id).await {
            Ok(task) if waits_for_link(task.state) => {}
            Ok(_) | Err(EngineError::Store(store::StoreError::TaskNotFound { .. })) => {
                return gone(self);
            }
            Err(e) => return Err(e),
        }
        let (id, url) = (task_id.clone(), offered.url.clone());
        let check = match self
            .ask(|reply| Command::CheckSource {
                task_id: id,
                url,
                link_headers: false,
                reply,
            })
            .await
        {
            Ok(check) => check,
            Err(_) => return gone(self),
        };
        let facts = match check.expect_bytes {
            // Jamais préparée : aucune taille à comparer, la préparation dira le reste.
            None => None,
            Some(expected) => {
                let auth = transfer::reveal_auth(check.login, &self.vault).await?;
                let probe = match self
                    .client
                    .probe_as(&offered.url, &offered.headers, auth.as_ref())
                    .await
                {
                    Ok(probe) => probe,
                    Err(e) => {
                        if self.waits.is_current(generation) {
                            self.announce_refresh(task_id, Step::Unreachable);
                        }
                        return Err(EngineError::SourceUnreachable(e));
                    }
                };
                // Même taille : les octets déjà reçus doivent s'y retrouver (audit R1).
                let same = if probe.total_bytes == Some(expected) {
                    self.same_content(
                        &offered.url,
                        &offered.headers,
                        auth.as_ref(),
                        &probe,
                        &check.received,
                    )
                    .await
                } else {
                    Ok(false)
                };
                let same = match same {
                    Ok(same) => same,
                    Err(e) => {
                        if self.waits.is_current(generation) {
                            self.announce_refresh(task_id, Step::Unreachable);
                        }
                        return Err(EngineError::SourceUnreachable(e));
                    }
                };
                if !same {
                    if !self.waits.is_current(generation) {
                        return Ok(Outcome::NotWaiting);
                    }
                    let added = self
                        .add(AddTask {
                            url: offered.url,
                            headers: offered.headers,
                            page_url: offered.page_url,
                            idempotency_key: offered.idempotency_key,
                            start_paused: true,
                            ..AddTask::default()
                        })
                        .await?;
                    self.announce_refresh(
                        task_id,
                        Step::Mismatch {
                            added: added.clone(),
                            expected,
                            found: probe.total_bytes,
                        },
                    );
                    return Ok(Outcome::Added(added));
                }
                Some(SourceFacts {
                    total_bytes: expected,
                    received: check.received,
                    accepts_ranges: probe.accepts_ranges,
                    etag: probe.etag,
                    last_modified: probe.last_modified,
                })
            }
        };
        // Attente finie pendant la vérification (annulée, remplacée) : un ajout ordinaire.
        if !self.waits.is_current(generation) {
            return Ok(Outcome::NotWaiting);
        }
        let id = task_id.clone();
        let taken = self
            .ask(|reply| Command::TakeLink {
                task_id: id,
                url: offered.url,
                facts,
                headers: offered.headers,
                page_url: offered.page_url,
                reply,
            })
            .await;
        if taken.is_err() {
            return gone(self);
        }
        self.waits.finish(generation);
        // Déjà en file, elle repart seule.
        if let Err(e) = self.resume(&task_id).await {
            tracing::debug!(tache = %task_id, detail = %e, "reprise après un lien neuf");
        }
        self.announce_refresh(task_id.clone(), Step::Taken);
        Ok(Outcome::Taken(task_id))
    }
}

/// États d'une tâche qui peut attendre un lien neuf : ni en cours, ni finie.
fn waits_for_link(state: TaskState) -> bool {
    matches!(
        state,
        TaskState::Queued | TaskState::RetryWait | TaskState::Paused | TaskState::Failed
    )
}

#[cfg(test)]
mod tests;
