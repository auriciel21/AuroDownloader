//! L'archive après son extraction (SPEC §7.28, audit de la phase 10, Q1 et Q5) : elle ne va
//! à la corbeille que si toutes ses entrées ont été extraites, et si le fichier est encore
//! celui qui a été lu.

use std::fs::Metadata;
use std::path::Path;
use std::time::SystemTime;

/// Taille et date de modification d'un fichier, notées avant de le lire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    pub fn of(meta: &Metadata) -> Self {
        Stamp {
            len: meta.len(),
            modified: meta.modified().ok(),
        }
    }

    /// `None` si le fichier n'est pas lisible.
    pub fn of_path(path: &Path) -> Option<Self> {
        std::fs::metadata(path).ok().map(|m| Stamp::of(&m))
    }
}

/// Pourquoi l'archive reste en place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// Des entrées n'ont pas été extraites (nombre) : elles n'existent que dans l'archive.
    Skipped(u64),
    /// Le fichier a changé depuis le début de l'extraction.
    Changed,
}

impl Kept {
    /// `trashKept` du protocole.
    pub fn as_str(self) -> &'static str {
        match self {
            Kept::Skipped(_) => "skipped",
            Kept::Changed => "changed",
        }
    }
}

impl std::fmt::Display for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Kept::Skipped(n) => write!(f, "{n} entrée(s) non extraite(s)"),
            Kept::Changed => f.write_str("elle a changé depuis le début de l'extraction"),
        }
    }
}

/// Entrées laissées de côté, d'après le bilan de l'extraction ([`super::Report::to_json`]).
fn skipped(report: &serde_json::Value) -> u64 {
    ["skippedUnsafe", "skippedEncrypted", "skippedMethod"]
        .iter()
        .filter_map(|field| report[*field].as_u64())
        .sum()
}

/// Faut-il garder l'archive ? `before` : l'état du fichier avant sa lecture (inconnu pour
/// une extraction par une règle reprise après un arrêt du moteur) ; `now` : son état actuel
/// (`None` : introuvable, ce que dira la mise à la corbeille).
pub fn kept(
    report: Option<&serde_json::Value>,
    before: Option<Stamp>,
    now: Option<Stamp>,
) -> Option<Kept> {
    match report.map_or(0, skipped) {
        0 => {}
        n => return Some(Kept::Skipped(n)),
    }
    match (before, now) {
        (Some(before), Some(now)) if before != now => Some(Kept::Changed),
        _ => None,
    }
}

/// Ce qu'est devenue l'archive (bilan de l'extraction : `trashed`, `trashError`,
/// `trashKept`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// À la corbeille (supprimée sous Android).
    Trashed,
    /// Gardée exprès.
    Kept(Kept),
    /// La corbeille l'a refusée.
    Failed(String),
}

impl From<Result<(), String>> for Outcome {
    fn from(result: Result<(), String>) -> Self {
        match result {
            Ok(()) => Outcome::Trashed,
            Err(e) => Outcome::Failed(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_archive_is_kept_when_incomplete_or_changed() {
        let stamp = |len| {
            Some(Stamp {
                len,
                modified: Some(SystemTime::UNIX_EPOCH),
            })
        };
        let full = json!({"files": 2, "skippedUnsafe": 0, "skippedEncrypted": 0});
        assert_eq!(kept(Some(&full), stamp(1), stamp(1)), None);
        assert_eq!(kept(Some(&full), stamp(1), stamp(2)), Some(Kept::Changed));
        let later = Some(Stamp {
            len: 1,
            modified: Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1)),
        });
        assert_eq!(kept(Some(&full), stamp(1), later), Some(Kept::Changed));
        // Introuvable, ou état d'avant inconnu : la mise à la corbeille en décide.
        assert_eq!(kept(Some(&full), stamp(1), None), None);
        assert_eq!(kept(Some(&full), None, stamp(1)), None);
        let left = json!({"skippedUnsafe": 1, "skippedEncrypted": 2, "skippedMethod": 4});
        assert_eq!(
            kept(Some(&left), stamp(1), stamp(1)),
            Some(Kept::Skipped(7))
        );
    }
}
