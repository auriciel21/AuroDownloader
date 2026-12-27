//! Extraction de l'archive d'une tâche par sa règle (SPEC §7.28, lot 3).
//!
//! Dans la fin d'une tâche (`post_processing`), après l'analyse antivirus de l'archive et
//! avant la commande de fin : chaque archive de la tâche (son fichier, ou chaque fichier
//! choisi d'un torrent), reconnue par ses premiers octets, s'extrait à côté d'elle-même.
//! Une archive qu'une règle ne peut pas extraire seule (bombe, archive protégée par mot de
//! passe, RAR, volume) est notée `refused` sans rien écrire ; une erreur d'extraction fait
//! échouer la tâche (`EXTRACT_FAILED`), les extractions déjà faites restant.
//!
//! Chaque extraction a sa ligne au journal `extractions` (`origin` `rule`), écrite avant de
//! toucher au disque, comme une extraction à la demande ; le nom final se prend par
//! [`commit_named`], commun avec elles. Un arrêt du moteur pendant l'écriture efface le
//! dossier temporaire (`interrupted`) ; la relance de la fin reprend les extractions déjà
//! finies (`done`, `refused`) et refait les autres depuis le début.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use tokio::sync::watch;

use crate::archive::{self, Kind};
use crate::extract::keep::{self, Outcome, Stamp};
use crate::extract::{self, ExtractError};
use crate::scheduler::extracts::{commit_named, failure, write};
use crate::store::extractions::{self, ExtractFailure, ExtractState, NewExtraction};
use crate::store::tasks::{TaskKind, TaskRow, load_task};
use crate::store::{self, StoreError};
use crate::transfer::TransferError;

/// Ce que l'exécution de la tâche donne à l'extraction.
pub struct Context<'a> {
    /// Corbeille des archives extraites.
    pub recycle: &'a crate::recycle::Recycle,
    /// Essais seulement : pause après chaque morceau écrit (`transfer::Options::extract_pace`).
    pub pace: Duration,
    /// Une extraction a changé d'état (notée, en cours, finie) : la boucle l'annonce.
    pub noted: &'a (dyn Fn(&str) + Sync),
}

/// Une archive possible de la tâche.
struct Candidate {
    archive: PathBuf,
    /// Fichier d'un torrent à plusieurs fichiers.
    file_index: Option<u32>,
}

/// Les extractions de la tâche, finies.
#[derive(Debug, Default)]
pub struct Extracted {
    /// Résultats (dossier, ou fichier d'un fichier compressé seul), dans l'ordre.
    pub results: Vec<PathBuf>,
    /// Extractions réussies, avec leur archive (corbeille).
    pub done: Vec<DoneArchive>,
    /// Une archive au moins refusée : la commande de fin n'est pas lancée.
    pub refused: bool,
}

/// Une archive extraite.
#[derive(Debug)]
pub struct DoneArchive {
    /// L'extraction.
    pub id: String,
    pub archive: PathBuf,
    /// L'archive telle qu'elle a été lue ; inconnu quand l'extraction date d'un passage
    /// d'avant (relance de la fin).
    pub stamp: Option<Stamp>,
}

/// Issue de l'extraction des archives d'une tâche.
#[derive(Debug)]
pub enum Chain {
    Done(Extracted),
    /// Une extraction en échec : la tâche échoue (`EXTRACT_FAILED`), avec ce détail.
    Failed(String),
    /// Arrêt du moteur : à refaire à la relance.
    Stopped,
}

/// Issue d'une archive.
enum One {
    /// Pas une archive (ou un type de fichier jamais extrait par une règle).
    Skipped,
    Done(String, PathBuf, Option<Stamp>),
    Refused,
    Failed(String),
    Stopped,
}

/// La tâche est-elle de celles dont une règle extrait l'archive : un téléchargement direct
/// ou un torrent, pas une tâche interne (jamais une vidéo ni une copie de site) ?
pub fn applies(conn: &Connection, task_id: &str) -> Result<bool, StoreError> {
    use rusqlite::OptionalExtension;
    Ok(conn
        .query_row(
            "SELECT 1 FROM tasks
              WHERE id = ?1 AND kind IN ('http', 'torrent') AND parent_id IS NULL",
            [task_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Extrait les archives de la tâche (voir le module).
pub async fn run(
    conn: &mut Connection,
    task_id: &str,
    ctx: &Context<'_>,
    stop: &mut watch::Receiver<bool>,
) -> Result<Chain, TransferError> {
    let mut out = Extracted::default();
    if !applies(conn, task_id)? {
        return Ok(Chain::Done(out));
    }
    let task = load_task(conn, task_id)?;
    for candidate in candidates(conn, &task)? {
        match one(conn, task_id, &candidate, ctx, stop).await? {
            One::Skipped => {}
            One::Done(id, result, stamp) => {
                out.results.push(result);
                out.done.push(DoneArchive {
                    id,
                    archive: candidate.archive,
                    stamp,
                });
            }
            One::Refused => out.refused = true,
            One::Failed(detail) => return Ok(Chain::Failed(detail)),
            One::Stopped => return Ok(Chain::Stopped),
        }
    }
    Ok(Chain::Done(out))
}

/// Le fichier d'un téléchargement direct ; les fichiers choisis d'un torrent (le fichier
/// lui-même pour un torrent d'un seul fichier).
fn candidates(conn: &Connection, task: &TaskRow) -> Result<Vec<Candidate>, StoreError> {
    let Some(name) = task.file_name.as_deref() else {
        return Ok(Vec::new());
    };
    let top = Path::new(&task.dest_dir).join(name);
    if task.kind != TaskKind::Torrent {
        return Ok(vec![Candidate {
            archive: top,
            file_index: None,
        }]);
    }
    let files = store::torrents::load_files(conn, &task.id)?;
    if files.len() <= 1 {
        return Ok(vec![Candidate {
            archive: top,
            file_index: None,
        }]);
    }
    Ok(files
        .into_iter()
        .filter(|f| f.selected)
        .map(|f| {
            let mut archive = top.clone();
            for part in f.path.split('/') {
                archive.push(part);
            }
            Candidate {
                archive,
                file_index: Some(f.index),
            }
        })
        .collect())
}

/// Types de fichier (d'après l'extension) jamais extraits par une règle, même s'ils sont
/// des ZIP : un `.docx`, un `.epub`, un `.apk`, un `.jar`, un `.odt` en sont.
const NEVER: [&str; 5] = ["documents", "images", "music", "programs", "video"];

/// Une archive : reprise d'une extraction déjà finie, sinon jugée puis extraite.
async fn one(
    conn: &mut Connection,
    task_id: &str,
    candidate: &Candidate,
    ctx: &Context<'_>,
    stop: &mut watch::Receiver<bool>,
) -> Result<One, TransferError> {
    // Relance de la fin (commande en échec, arrêt du moteur) : une extraction finie reste
    // faite, l'archive a pu aller à la corbeille depuis.
    if let Some(last) = extractions::latest_by_rule(conn, task_id, candidate.file_index)? {
        match last.state {
            ExtractState::Done if last.result_path().is_some_and(|p| p.exists()) => {
                let result = last.result_path().unwrap_or_default();
                return Ok(One::Done(last.id, result, None));
            }
            ExtractState::Refused => return Ok(One::Refused),
            _ => {}
        }
    }
    let name = candidate
        .archive
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    if NEVER.contains(&crate::rules::category(&name)) {
        return Ok(One::Skipped);
    }
    let path = candidate.archive.clone();
    let stamp = Stamp::of_path(&path);
    let judged = tokio::task::spawn_blocking(move || {
        let kind = archive::sniff_file(&path)
            .map_err(|e| ExtractError::Archive(crate::archive::ArchiveError::Io(e)))?;
        if kind == Kind::Unknown {
            return Ok(None);
        }
        // Jamais de confirmation ni de mot de passe : une règle ne les a pas.
        extract::check(&path, &extract::Options::default()).map(Some)
    })
    .await?;
    let listing = match judged {
        Ok(None) => return Ok(One::Skipped),
        Ok(Some(listing)) => listing,
        Err(e) => {
            let refused = match &e {
                ExtractError::Confirm(bomb) => Some(ExtractFailure {
                    // `data.bomb` du protocole : la sorte de bombe.
                    cause: Some(bomb.as_str().to_owned()),
                    ..failure(&e)
                }),
                ExtractError::PasswordNeeded => Some(failure(&e)),
                ExtractError::Archive(_) if e.code().0 == "ARCHIVE_UNSUPPORTED" => {
                    Some(failure(&e))
                }
                _ => None,
            };
            let id = note(conn, task_id, candidate, None)?;
            let (state, failed) = match refused {
                Some(f) => (ExtractState::Refused, f),
                None => (ExtractState::Failed, failure(&e)),
            };
            tracing::info!(
                tache = %task_id,
                extraction = %id,
                etat = state.as_sql(),
                code = %failed.code,
                "extraction par la règle non faite"
            );
            extractions::finish(conn, &id, state, None, Some(&failed))?;
            (ctx.noted)(&id);
            return Ok(match state {
                ExtractState::Refused => One::Refused,
                _ => One::Failed(failed.message),
            });
        }
    };
    let id = note(conn, task_id, candidate, listing.total_size)?;
    let row = extractions::get(conn, &id)?
        .ok_or_else(|| StoreError::BadValue("extraction perdue".into()))?;
    // Noté avant de créer le dossier temporaire : un arrêt brutal le fera effacer.
    extractions::set_running(conn, &id)?;
    (ctx.noted)(&id);
    tracing::info!(tache = %task_id, extraction = %id, "extraction par la règle commencée");
    let staging = row.staging_path();
    let cancel = Arc::new(AtomicBool::new(false));
    let bytes = Arc::new(AtomicU64::new(0));
    let mut work = tokio::task::spawn_blocking({
        let (archive, staging) = (candidate.archive.clone(), staging.clone());
        let (cancel, bytes, pace) = (Arc::clone(&cancel), Arc::clone(&bytes), ctx.pace);
        move || {
            let opts = extract::Options::default();
            let archive = extract::Input::Path(archive);
            write(&archive, &listing, &staging, &opts, &cancel, &bytes, pace)
        }
    });
    let written = tokio::select! {
        done = &mut work => done,
        () = super::stopped(stop) => {
            cancel.store(true, Ordering::Relaxed);
            work.await
        }
    }?;
    let done_bytes = Some(bytes.load(Ordering::Relaxed));
    let staged = match written {
        Ok(staged) => staged,
        Err(e) => {
            let staging = staging.clone();
            let _ = tokio::task::spawn_blocking(move || extract::discard(&staging)).await;
            if matches!(e, ExtractError::Canceled) {
                tracing::info!(tache = %task_id, extraction = %id, "extraction arrêtée avec le moteur");
                extractions::finish(conn, &id, ExtractState::Interrupted, done_bytes, None)?;
                (ctx.noted)(&id);
                return Ok(One::Stopped);
            }
            return failed(conn, ctx, task_id, &id, done_bytes, &failure(&e));
        }
    };
    match commit_named(conn, &row, &staged) {
        Ok(result) => {
            extractions::finish(conn, &id, ExtractState::Done, None, None)?;
            (ctx.noted)(&id);
            tracing::info!(tache = %task_id, extraction = %id, "extraction par la règle finie");
            Ok(One::Done(id, result, stamp))
        }
        Err(f) => {
            let staging = staging.clone();
            let _ = tokio::task::spawn_blocking(move || extract::discard(&staging)).await;
            failed(conn, ctx, task_id, &id, done_bytes, &f)
        }
    }
}

/// Note une extraction par la règle (`queued`).
fn note(
    conn: &Connection,
    task_id: &str,
    candidate: &Candidate,
    total_bytes: Option<u64>,
) -> Result<String, StoreError> {
    let id = store::new_id();
    let staging = format!("{}{id}", extract::STAGING_PREFIX);
    let dest_dir = candidate
        .archive
        .parent()
        .map(|d| d.to_string_lossy().into_owned())
        .unwrap_or_default();
    extractions::insert(
        conn,
        &NewExtraction {
            id: &id,
            task_id: Some(task_id),
            history_id: None,
            file_index: candidate.file_index,
            archive: &candidate.archive.to_string_lossy(),
            dest_dir: &dest_dir,
            staging: &staging,
            by_rule: true,
            confirm: false,
            total_bytes,
            dest_tree: None,
            archive_name: None,
        },
    )?;
    Ok(id)
}

fn failed(
    conn: &mut Connection,
    ctx: &Context<'_>,
    task_id: &str,
    id: &str,
    done_bytes: Option<u64>,
    f: &ExtractFailure,
) -> Result<One, TransferError> {
    tracing::warn!(
        tache = %task_id,
        extraction = %id,
        code = %f.code,
        cause = f.cause.as_deref().unwrap_or(""),
        "extraction par la règle en échec"
    );
    extractions::finish(conn, id, ExtractState::Failed, done_bytes, Some(f))?;
    (ctx.noted)(id);
    Ok(One::Failed(f.message.clone()))
}

/// Met l'archive d'une extraction réussie à la corbeille (SPEC §7.28, lot 3), une seule
/// fois ; gardée si des entrées n'ont pas été extraites ou si elle a changé depuis
/// ([`keep::kept`]) ; un échec est noté dans le résultat, jamais un échec de la tâche.
pub async fn trash(
    conn: &mut Connection,
    ctx: &Context<'_>,
    task_id: &str,
    done: &DoneArchive,
) -> Result<(), StoreError> {
    let id = done.id.as_str();
    let Some(row) = extractions::get(conn, id)? else {
        return Ok(());
    };
    if extractions::trashed(&row) {
        return Ok(());
    }
    let (recycle, file) = (ctx.recycle.clone(), done.archive.clone());
    let (report, stamp) = (row.report, done.stamp);
    let outcome = tokio::task::spawn_blocking(move || {
        match keep::kept(report.as_ref(), stamp, Stamp::of_path(&file)) {
            Some(kept) => Outcome::Kept(kept),
            None => recycle.put(&file).into(),
        }
    })
    .await
    .unwrap_or_else(|e| Outcome::Failed(e.to_string()));
    match &outcome {
        Outcome::Trashed => {
            tracing::info!(tache = %task_id, extraction = %id, "archive mise à la corbeille")
        }
        Outcome::Kept(kept) => tracing::info!(
            tache = %task_id,
            extraction = %id,
            raison = kept.as_str(),
            "archive gardée"
        ),
        Outcome::Failed(_) => tracing::warn!(
            tache = %task_id,
            extraction = %id,
            "archive non mise à la corbeille"
        ),
    }
    extractions::set_trash(conn, id, &outcome)?;
    (ctx.noted)(id);
    Ok(())
}

#[cfg(test)]
mod tests;
