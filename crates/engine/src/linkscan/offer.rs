//! Liens de la page ouverte, envoyés par l'extension (SPEC §7.30, phase 10, étape 5) : le
//! HTML de la page et de ses cadres, tel que le navigateur le montre, lu par le même lecteur
//! que la page lue par le moteur ([`super::from_html`]) ; l'envoi est gardé en mémoire
//! seulement (jamais sur disque ni dans un journal), le temps que l'application le prenne.
//!
//! Décisions de l'utilisateur (2026-12-24) : la page et tous ses cadres, ou la sélection ;
//! l'application ouverte par le relais si personne n'écoute ; la page en `Referer` et le
//! `User-Agent` du navigateur, jamais de cookies.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::Url;

use super::{Link, LinkKind, MAX_LINKS};

/// Taille d'un document envoyé, au plus : au-delà, il est coupé (comme une page lue par le
/// moteur, [`super::MAX_INPUT`]).
pub const MAX_DOCUMENT: usize = super::MAX_INPUT;
/// Taille de tous les documents d'un envoi, au plus.
pub const MAX_TOTAL: usize = 16 << 20;
/// Documents d'un envoi (la page et ses cadres), au plus.
pub const MAX_DOCUMENTS: usize = 64;
/// Envois gardés à la fois : un de plus fait oublier le plus ancien.
pub const MAX_OFFERS: usize = 5;
/// Durée de vie d'un envoi non pris.
pub const LIFETIME: Duration = Duration::from_secs(10 * 60);
/// Longueur d'un titre gardé, au plus (caractères).
const MAX_TITLE: usize = 300;
/// Longueur d'un `User-Agent` gardé, au plus (octets).
const MAX_USER_AGENT: usize = 512;

/// Un document envoyé : la page, un de ses cadres, ou le fragment d'une sélection.
#[derive(Debug, Clone)]
pub struct Document {
    /// Adresse du document, base de ses liens relatifs (une balise `<base href>` la
    /// remplace) et `Referer` de ses liens.
    pub url: Url,
    pub html: String,
}

/// Un lien d'un envoi, avec le `Referer` à envoyer pour lui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferLink {
    pub link: Link,
    /// Ce qu'un navigateur enverrait en suivant ce lien depuis son document (règle par
    /// défaut `strict-origin-when-cross-origin`) ; `None` : rien (lien magnet, passage de
    /// HTTPS à HTTP).
    pub referer: Option<String>,
}

/// Résumé d'un envoi, annoncé aux sessions qui écoutent (`linkscan.offered`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summary {
    pub id: String,
    pub page_url: String,
    pub title: Option<String>,
    pub count: usize,
    /// Les liens d'une sélection seulement.
    pub selection: bool,
    /// Des documents, ou une part d'un document, ont été laissés (limites).
    pub cut: bool,
}

/// Un envoi gardé.
#[derive(Debug, Clone)]
pub struct Offer {
    pub summary: Summary,
    pub links: Vec<OfferLink>,
    pub user_agent: Option<String>,
    at: Instant,
}

/// Ce que l'extension envoie, avant lecture.
#[derive(Debug, Clone, Default)]
pub struct Incoming {
    pub page_url: String,
    pub title: Option<String>,
    pub documents: Vec<(String, String)>,
    pub selection: bool,
    pub user_agent: Option<String>,
    /// L'extension a déjà laissé des documents (ses propres limites).
    pub cut: bool,
}

/// Envoi refusé.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum OfferError {
    #[error("pageUrl : adresse HTTP(S) attendue")]
    BadPage,
    #[error("documents : au moins un document attendu")]
    NoDocument,
}

/// Lit un envoi : les liens de chaque document, mis bout à bout dans l'ordre des documents,
/// sans doublon (le premier trouvé garde son `Referer`), [`MAX_LINKS`] au plus.
pub fn read(incoming: Incoming) -> Result<(Summary, Vec<OfferLink>, Option<String>), OfferError> {
    let page = Url::parse(&incoming.page_url)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
        .ok_or(OfferError::BadPage)?;
    if incoming.documents.is_empty() {
        return Err(OfferError::NoDocument);
    }
    let mut cut = incoming.cut || incoming.documents.len() > MAX_DOCUMENTS;
    let mut total = 0usize;
    let mut seen = HashSet::new();
    let mut links = Vec::new();
    for (address, html) in incoming.documents.iter().take(MAX_DOCUMENTS) {
        if total >= MAX_TOTAL {
            cut = true;
            break;
        }
        let room = MAX_DOCUMENT.min(MAX_TOTAL - total);
        let html = if html.len() > room {
            cut = true;
            &html[..floor_char_boundary(html, room)]
        } else {
            html.as_str()
        };
        total += html.len();
        // Un cadre sans adresse web (`about:blank`, `srcdoc`, `blob:`) : celle de la page.
        let base = Url::parse(address)
            .ok()
            .filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some())
            .unwrap_or_else(|| page.clone());
        for link in super::from_html(html, &base) {
            if links.len() >= MAX_LINKS {
                break;
            }
            if seen.insert(link.url.clone()) {
                let referer = referer_for(&base, &link);
                links.push(OfferLink { link, referer });
            }
        }
    }
    let title = incoming
        .title
        .map(|t| clean_text(&t, MAX_TITLE))
        .filter(|t| !t.is_empty());
    let user_agent = incoming
        .user_agent
        .map(|ua| clean_text(&ua, MAX_USER_AGENT))
        .filter(|ua| !ua.is_empty());
    let mut page_url = page;
    page_url.set_fragment(None);
    let summary = Summary {
        id: String::new(),
        page_url: page_url.to_string(),
        title,
        count: links.len(),
        selection: incoming.selection,
        cut,
    };
    Ok((summary, links, user_agent))
}

/// Le `Referer` d'un lien suivi depuis `from`, comme le navigateur par défaut
/// (`strict-origin-when-cross-origin`) : l'adresse entière sur la même origine, l'origine
/// seule ailleurs, rien de HTTPS vers HTTP ; jamais l'ancre ni des identifiants.
fn referer_for(from: &Url, link: &Link) -> Option<String> {
    if link.kind == LinkKind::Magnet {
        return None;
    }
    let to = Url::parse(&link.url).ok()?;
    if from.scheme() == "https" && to.scheme() != "https" {
        return None;
    }
    let mut referer = from.clone();
    referer.set_fragment(None);
    let _ = referer.set_username("");
    let _ = referer.set_password(None);
    if from.origin() != to.origin() {
        referer.set_path("/");
        referer.set_query(None);
    }
    Some(referer.to_string())
}

/// Texte d'une seule ligne, sans caractère de contrôle, `max` octets au plus.
fn clean_text(text: &str, max: usize) -> String {
    let flat: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let flat = flat.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.len() <= max {
        return flat;
    }
    flat[..floor_char_boundary(&flat, max)].to_owned()
}

/// Le plus grand indice `<= max` qui tombe entre deux caractères de `text`.
fn floor_char_boundary(text: &str, max: usize) -> usize {
    let mut end = max.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// Les envois en attente, partagés par les copies du moteur ; et le nombre de sessions qui
/// les écoutent (sujet `links`).
#[derive(Debug, Default)]
pub struct Offers {
    pending: Mutex<VecDeque<Offer>>,
    listeners: AtomicUsize,
    next: AtomicU64,
}

impl Offers {
    /// Garde un envoi lu ; rend son résumé, identifiant compris. Oublie les envois trop
    /// vieux, puis le plus ancien s'il y en a trop.
    pub fn put(
        &self,
        mut summary: Summary,
        links: Vec<OfferLink>,
        user_agent: Option<String>,
    ) -> Summary {
        self.put_at(&mut summary, links, user_agent, Instant::now());
        summary
    }

    fn put_at(
        &self,
        summary: &mut Summary,
        links: Vec<OfferLink>,
        user_agent: Option<String>,
        now: Instant,
    ) {
        summary.id = format!("o{}", self.next.fetch_add(1, Ordering::Relaxed) + 1);
        let mut pending = self.pending.lock().expect("envois");
        forget_old(&mut pending, now);
        while pending.len() >= MAX_OFFERS {
            pending.pop_front();
        }
        pending.push_back(Offer {
            summary: summary.clone(),
            links,
            user_agent,
            at: now,
        });
    }

    /// Prend un envoi (le plus récent sans identifiant) : il est oublié.
    pub fn take(&self, id: Option<&str>) -> Option<Offer> {
        self.take_at(id, Instant::now())
    }

    fn take_at(&self, id: Option<&str>, now: Instant) -> Option<Offer> {
        let mut pending = self.pending.lock().expect("envois");
        forget_old(&mut pending, now);
        let index = match id {
            Some(id) => pending.iter().position(|o| o.summary.id == id)?,
            None => pending.len().checked_sub(1)?,
        };
        pending.remove(index)
    }

    /// Sessions abonnées au sujet `links`.
    pub fn listeners(&self) -> usize {
        self.listeners.load(Ordering::SeqCst)
    }

    /// Compte une session qui écoute, jusqu'à ce que la garde soit lâchée.
    pub fn listen(self: &Arc<Self>) -> Listener {
        self.listeners.fetch_add(1, Ordering::SeqCst);
        Listener(Arc::clone(self))
    }
}

fn forget_old(pending: &mut VecDeque<Offer>, now: Instant) {
    pending.retain(|o| now.saturating_duration_since(o.at) < LIFETIME);
}

/// Une session qui écoute les envois ; lâchée, elle ne compte plus.
#[derive(Debug)]
pub struct Listener(Arc<Offers>);

impl Drop for Listener {
    fn drop(&mut self) {
        self.0.listeners.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests;
