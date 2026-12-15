//! Regroupement des événements et plafond par destination (SPEC §7.24) : sans horloge
//! propre, l'heure est donnée à chaque appel.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use super::Happening;
use crate::store::notify::NotifyEvent;

/// Fenêtre glissante du plafond de messages.
pub const HOUR: Duration = Duration::from_secs(3600);

/// Événements gardés au plus par destination en attente de place : au-delà, les plus
/// récents sont oubliés (le résumé les compte comme « autres »).
pub const MAX_BACKLOG: usize = 1000;

/// Événements en attente et messages déjà envoyés, par destination.
#[derive(Debug, Default)]
pub struct Batcher {
    /// Événements de la fenêtre en cours, pas encore répartis.
    pending: Vec<Happening>,
    /// Arrivée du premier d'entre eux.
    since: Option<Instant>,
    lanes: HashMap<String, Lane>,
}

#[derive(Debug, Default)]
struct Lane {
    /// Heures des messages envoyés dans l'heure.
    sent: VecDeque<Instant>,
    /// Événements qui attendent une place sous le plafond.
    backlog: Vec<Happening>,
    /// Événements oubliés au-delà de [`MAX_BACKLOG`].
    dropped: u32,
}

/// Une destination, pour la répartition : son identifiant et ses événements.
pub struct Route<'a> {
    pub id: &'a str,
    pub events: &'a [NotifyEvent],
}

/// Un message à envoyer : ses événements, et ceux oubliés faute de place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Batch {
    pub target_id: String,
    pub items: Vec<Happening>,
    pub dropped: u32,
}

impl Batcher {
    /// Note un événement arrivé à `now`.
    pub fn push(&mut self, happening: Happening, now: Instant) {
        self.pending.push(happening);
        self.since.get_or_insert(now);
    }

    /// Prochain instant où [`Batcher::take`] aura quelque chose à rendre : la fin de la
    /// fenêtre en cours, ou la place libérée sous le plafond d'une destination en attente.
    pub fn next_wake(&self, window: Duration, per_hour: usize) -> Option<Instant> {
        let window_end = self.since.map(|since| since + window);
        let freed = self
            .lanes
            .values()
            .filter(|lane| !lane.backlog.is_empty() && lane.sent.len() >= per_hour)
            .filter_map(|lane| lane.sent.front().map(|first| *first + HOUR));
        window_end.into_iter().chain(freed).min()
    }

    /// Répartit entre les destinations les événements d'une fenêtre finie (ou de la
    /// fenêtre en cours si `force`), et rend les messages qui ont leur place sous le
    /// plafond. Les destinations absentes de `routes` sont oubliées.
    pub fn take(
        &mut self,
        now: Instant,
        window: Duration,
        per_hour: usize,
        routes: &[Route<'_>],
        force: bool,
    ) -> Vec<Batch> {
        let ready = self
            .since
            .is_some_and(|since| force || now.saturating_duration_since(since) >= window);
        let fresh = if ready {
            self.since = None;
            std::mem::take(&mut self.pending)
        } else {
            Vec::new()
        };
        self.lanes
            .retain(|id, _| routes.iter().any(|route| route.id == id));
        let mut out = Vec::new();
        for route in routes {
            let lane = self.lanes.entry(route.id.to_owned()).or_default();
            while lane
                .sent
                .front()
                .is_some_and(|at| now.saturating_duration_since(*at) >= HOUR)
            {
                lane.sent.pop_front();
            }
            for happening in fresh.iter().filter(|h| route.events.contains(&h.event)) {
                if lane.backlog.len() < MAX_BACKLOG {
                    lane.backlog.push(happening.clone());
                } else {
                    lane.dropped = lane.dropped.saturating_add(1);
                }
            }
            if lane.backlog.is_empty() || lane.sent.len() >= per_hour {
                continue;
            }
            lane.sent.push_back(now);
            out.push(Batch {
                target_id: route.id.to_owned(),
                items: std::mem::take(&mut lane.backlog),
                dropped: std::mem::take(&mut lane.dropped),
            });
        }
        out
    }

    /// Des événements attendent-ils la fin de leur fenêtre ?
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
}
