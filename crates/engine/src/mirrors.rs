//! Miroirs d'une tâche HTTP (SPEC §7.7, phase 6, étape 1) : validation d'un miroir face à
//! la source de référence, en-têtes envoyés à chaque source.
//!
//! Décision de l'utilisateur du 2026-11-10 : un miroir est accepté s'il accepte les plages,
//! annonce la même taille que la référence et rend les mêmes octets sur 3 morceaux de
//! 16 Kio tirés au hasard (tout le fichier s'il est plus petit). Les validateurs (`ETag`,
//! date) diffèrent d'un serveur à l'autre : ils ne servent qu'à la reprise sur chaque source.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use crate::net::auth::Auth;
use crate::net::{Client, NetError, RangeRequest};

/// Taille d'un échantillon comparé.
pub const SAMPLE_BYTES: u64 = 16 * 1024;
/// Nombre d'échantillons comparés.
pub const SAMPLES: usize = 3;

/// Une source vue par la validation : son adresse, ses en-têtes, ses identifiants, et le
/// validateur `If-Range` à présenter (celui mémorisé pour la référence).
pub struct Side<'a> {
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    pub auth: Option<&'a Auth>,
    pub if_range: Option<&'a str>,
}

/// Ce qu'un miroir accepté a montré : ses validateurs, pour la reprise sur lui.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_length: u64,
}

/// Issue de la validation d'un miroir.
#[derive(Debug)]
pub enum Verdict {
    Accepted(Facts),
    /// Pas le même fichier, ou pas de plages : jamais utilisé.
    Refused(String),
    /// Injoignable pour l'instant : à revalider plus tard.
    Unreachable(NetError),
    /// La référence elle-même ne répond pas comme prévu (fichier changé, injoignable) : le
    /// miroir n'est pas en cause.
    Reference(NetError),
}

/// Valide le miroir `mirror` face à `reference`, pour un fichier de `total` octets.
pub async fn validate(
    client: &Client,
    reference: &Side<'_>,
    mirror: &Side<'_>,
    total: u64,
) -> Verdict {
    let probe = match client
        .probe_as(mirror.url, mirror.headers, mirror.auth)
        .await
    {
        Ok(probe) => probe,
        Err(e) if e.retryable() => return Verdict::Unreachable(e),
        Err(e) => return Verdict::Refused(format!("le miroir répond : {e}")),
    };
    if probe.total_bytes != Some(total) {
        return Verdict::Refused(match probe.total_bytes {
            Some(found) => format!("taille différente : {found} octets au lieu de {total}"),
            None => "taille inconnue".to_owned(),
        });
    }
    if !probe.accepts_ranges {
        return Verdict::Refused("le miroir n'accepte pas les requêtes par plage".to_owned());
    }
    let mirror_if_range = crate::net::headers::if_range_validator(
        probe.etag.as_deref(),
        probe.last_modified.as_deref(),
    );
    for (first, last) in sample_ranges(total, random()) {
        let expected = match read_range(client, reference, first, last, total).await {
            Ok(bytes) => bytes,
            Err(e) => return Verdict::Reference(e),
        };
        let mirror_side = Side {
            if_range: mirror_if_range.as_deref(),
            ..*mirror
        };
        let found = match read_range(client, &mirror_side, first, last, total).await {
            Ok(bytes) => bytes,
            Err(e) if e.retryable() => return Verdict::Unreachable(e),
            Err(e) => return Verdict::Refused(format!("le miroir répond : {e}")),
        };
        if found != expected {
            return Verdict::Refused(format!(
                "contenu différent de la référence (octets {first} à {last})"
            ));
        }
    }
    Verdict::Accepted(Facts {
        etag: probe.etag,
        last_modified: probe.last_modified,
        content_length: total,
    })
}

/// L'adresse `side` sert-elle le fichier dont `part` porte déjà les plages `written`
/// (SPEC §7.13) ? Compare jusqu'à [`SAMPLES`] morceaux écrits sur le disque, le premier reçu
/// d'abord : la taille seule laisserait passer un autre fichier de même taille (volumes d'une
/// archive), dont les octets se mélangeraient aux premiers. Rien à comparer (aucun octet reçu,
/// `.part` absent : le téléchargement repartira du début) : vrai.
pub async fn matches_part(
    client: &Client,
    side: &Side<'_>,
    part: &Path,
    written: &[(u64, u64)],
    total: u64,
) -> Result<bool, NetError> {
    let (path, ranges) = (part.to_owned(), written.to_vec());
    let samples = tokio::task::spawn_blocking(move || disk_samples(&path, &ranges, random()))
        .await
        .unwrap_or_default();
    for (first, expected) in samples {
        let last = first + expected.len() as u64 - 1;
        if read_range(client, side, first, last, total).await? != expected {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Positions essayées au plus pour trouver des morceaux qui distinguent deux fichiers.
const SAMPLE_TRIES: usize = 24;

/// Jusqu'à [`SAMPLES`] morceaux des plages écrites `(premier, dernier)` : position et octets.
/// Un morceau fait d'un seul octet répété (zéros d'une image de disque) ne distingue rien : il
/// ne sert que faute d'un autre.
fn disk_samples(part: &Path, written: &[(u64, u64)], seed: u64) -> Vec<(u64, Vec<u8>)> {
    let Ok(mut file) = std::fs::File::open(part) else {
        return Vec::new();
    };
    let mut ranges: Vec<(u64, u64)> = written.iter().copied().filter(|(a, b)| a <= b).collect();
    ranges.sort_unstable();
    let received: u64 = ranges.iter().map(|(a, b)| b - a + 1).sum();
    if received == 0 {
        return Vec::new();
    }
    let mut state = seed | 1;
    let (mut telling, mut plain) = (Vec::new(), Vec::new());
    for attempt in 0..SAMPLE_TRIES {
        // Rang parmi les octets reçus, puis sa place dans le fichier.
        let mut rank = 0;
        if attempt > 0 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            rank = state % received;
        }
        let mut chosen = None;
        for &(first, last) in &ranges {
            let len = last - first + 1;
            if rank < len {
                // Un morceau entier s'il tient dans la plage.
                let at = (first + rank).min((last + 1).saturating_sub(SAMPLE_BYTES).max(first));
                chosen = Some((at, (last - at + 1).min(SAMPLE_BYTES)));
                break;
            }
            rank -= len;
        }
        let Some((at, len)) = chosen else { continue };
        if telling.iter().chain(&plain).any(|(a, _)| *a == at) {
            continue;
        }
        let mut bytes = vec![0; usize::try_from(len).unwrap_or(0)];
        // Fichier raccourci entre-temps : la reprise le verra.
        if file.seek(SeekFrom::Start(at)).is_err() || file.read_exact(&mut bytes).is_err() {
            continue;
        }
        if bytes.iter().any(|b| *b != bytes[0]) {
            telling.push((at, bytes));
            if telling.len() == SAMPLES {
                return telling;
            }
        } else {
            plain.push((at, bytes));
        }
    }
    let missing = SAMPLES - telling.len();
    telling.extend(plain.into_iter().take(missing));
    telling
}

fn random() -> u64 {
    RandomState::new().build_hasher().finish()
}

/// Morceaux comparés : tout le fichier s'il tient dans les échantillons, sinon
/// [`SAMPLES`] morceaux de [`SAMPLE_BYTES`] à des positions tirées de `seed`, le premier
/// au début du fichier (là où un autre fichier de même taille diffère presque toujours).
pub fn sample_ranges(total: u64, seed: u64) -> Vec<(u64, u64)> {
    if total == 0 {
        return Vec::new();
    }
    if total <= SAMPLE_BYTES * SAMPLES as u64 {
        return vec![(0, total - 1)];
    }
    let span = total - SAMPLE_BYTES + 1;
    let mut state = seed;
    let mut ranges = vec![(0, SAMPLE_BYTES - 1)];
    for _ in 1..SAMPLES {
        // xorshift : assez pour tirer des positions, pas pour de la cryptographie.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let first = state % span;
        ranges.push((first, first + SAMPLE_BYTES - 1));
    }
    ranges
}

/// Octets `first..=last` d'une source, en mémoire.
async fn read_range(
    client: &Client,
    side: &Side<'_>,
    first: u64,
    last: u64,
    total: u64,
) -> Result<Vec<u8>, NetError> {
    let want = last - first + 1;
    let mut bytes = Vec::with_capacity(usize::try_from(want).unwrap_or(0));
    // Un `206` peut porter moins que demandé (RFC 9110) : la suite se redemande, au lieu
    // d'écarter le miroir pour toujours (audit T13). Chaque réponse doit avancer.
    for _ in 0..MAX_PARTIALS {
        let request = RangeRequest {
            first: first + bytes.len() as u64,
            last,
            total,
            if_range: side.if_range,
        };
        let mut body = client
            .get_range_as(side.url, side.headers, &request, side.auth)
            .await?;
        let before = bytes.len();
        while let Some(chunk) = body.chunk().await? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() as u64 > want {
                return Err(NetError::BadResponse("plage plus longue que demandée"));
            }
        }
        if bytes.len() as u64 == want {
            return Ok(bytes);
        }
        if bytes.len() == before {
            break;
        }
    }
    Err(NetError::BadResponse("plage incomplète"))
}

/// Réponses partielles au plus pour lire un échantillon.
const MAX_PARTIALS: usize = 16;

/// En-têtes de la tâche envoyés à une source (SPEC §7.7) : tous vers la même origine que la
/// référence (protocole, hôte, port) ; ailleurs, le seul `User-Agent` (ni cookie, ni
/// `Referer`, ni `Authorization` ne partent ailleurs, ni en clair, audit T6).
pub fn headers_for(
    task_headers: &[(String, String)],
    reference_url: &str,
    url: &str,
) -> Vec<(String, String)> {
    let same_host = crate::net::same_origin(reference_url, url);
    task_headers
        .iter()
        .filter(|(name, _)| same_host || name.eq_ignore_ascii_case("user-agent"))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests;
