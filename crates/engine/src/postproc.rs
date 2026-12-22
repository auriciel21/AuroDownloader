//! Commande de fin d'une tâche (F-34, SPEC §7.21).
//!
//! La règle retenue à la préparation (`tasks.rule_id`) peut porter une commande : un
//! programme et ses arguments, lancés sans shell quand le fichier est à son nom. La tâche
//! l'attend en `post_processing`, état durable : un arrêt du moteur pendant la commande la
//! relance au démarrage. Un code de sortie non nul ou un délai dépassé met la tâche en
//! `failed`, code `POSTPROCESS_FAILED`, le fichier gardé ; la relancer relance la commande.
//!
//! Rien de la commande ne va aux journaux (ni arguments, ni sorties) : seulement son
//! issue, avec l'identifiant de la tâche.
//!
//! L'analyse antivirus du fichier (SPEC §7.26) passe avant la commande, dans le même état :
//! son verdict est enregistré, jamais un échec de la tâche ; arrêtée avec le moteur, elle
//! se refait au démarrage. Sur un fichier jugé suspect, la commande n'est pas lancée.
//!
//! L'action « Extraire l'archive » d'une règle (SPEC §7.28, lot 3) se place entre les
//! deux ([`extract`]) : analyse de l'archive, extraction, analyse du résultat, commande
//! (`{extrait}`, `AURO_EXTRACTED`), puis l'archive à la corbeille si la règle le demande.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::Connection;
use tokio::sync::watch;

use crate::rules::{Actions, COMMAND_VARIABLES, Command, substitute};
use crate::store::StoreError;
use crate::store::tasks::{Change, TaskState, change_state, complete_task, load_task};
use crate::transfer::{Outcome, TransferError};

pub mod extract;

/// Code d'échec d'une commande de fin (SPEC §6.8).
pub const FAILED: &str = "POSTPROCESS_FAILED";
/// Code d'échec d'une extraction par une règle (SPEC §7.28, lot 3).
pub const EXTRACT_FAILED: &str = "EXTRACT_FAILED";

/// Les actions de fin d'une tâche : celles de sa règle, si la règle existe encore et est
/// activée.
fn actions(conn: &Connection, task_id: &str) -> Result<Option<Actions>, StoreError> {
    let Some(rule_id) = crate::store::rules::task_rule(conn, task_id)? else {
        return Ok(None);
    };
    Ok(crate::store::rules::get(conn, &rule_id)?
        .filter(|r| r.enabled)
        .map(|r| r.actions))
}

/// La commande de fin d'une tâche : celle de sa règle, si la règle existe encore et est
/// activée.
pub fn pending(conn: &Connection, task_id: &str) -> Result<Option<Command>, StoreError> {
    Ok(actions(conn, task_id)?.and_then(|a| a.command))
}

/// Reste-t-il une analyse antivirus (SPEC §7.26), une extraction (SPEC §7.28) ou une
/// commande de fin à lancer avant la suite (partage d'un torrent, copie vers un document,
/// fin) ?
pub fn needed(conn: &Connection, task_id: &str) -> Result<bool, StoreError> {
    if crate::store::scan::due(conn, task_id)? {
        return Ok(true);
    }
    let Some(actions) = actions(conn, task_id)? else {
        return Ok(false);
    };
    Ok(
        actions.command.is_some()
            || (actions.extract.is_some() && extract::applies(conn, task_id)?),
    )
}

/// Fin du téléchargement d'une tâche, fichier à son nom : terminée, ou en
/// `post_processing` si son fichier est à analyser (SPEC §7.26), si sa règle a une
/// commande, ou si elle a une copie à faire vers une destination document (SPEC §7.5 bis),
/// que l'exécution lance ensuite ([`run`], puis `export::run`). Rend vrai dans ce second
/// cas.
pub fn finish(
    conn: &mut Connection,
    task_id: &str,
    final_path: &Path,
    total: u64,
) -> Result<bool, StoreError> {
    if !needed(conn, task_id)? && !crate::store::exports::pending(conn, task_id)? {
        complete_task(conn, task_id, &final_path.to_string_lossy(), total)?;
        return Ok(false);
    }
    enter(conn, task_id, total)?;
    Ok(true)
}

/// Passe la tâche en `post_processing` (déjà là pour une vidéo fusionnée), avec sa taille.
pub fn enter(conn: &mut Connection, task_id: &str, total: u64) -> Result<(), StoreError> {
    if load_task(conn, task_id)?.state != TaskState::PostProcessing {
        change_state(conn, task_id, &Change::to(TaskState::PostProcessing))?;
    }
    crate::store::tasks::set_finished_size(conn, task_id, total)
}

/// Ce que l'analyse et la commande ont donné.
#[derive(Debug)]
pub enum Ran {
    /// Code de sortie nul (ou plus de commande à lancer) ; l'analyse, s'il y en avait une,
    /// a son verdict.
    Done,
    /// Échec enregistré : tâche `failed`, `POSTPROCESS_FAILED`.
    Failed(Outcome),
    /// Arrêt du moteur : commande tuée, tâche toujours `post_processing`, relancée au
    /// démarrage.
    Stopped,
}

/// Chemin final d'une tâche : fichier, ou dossier d'un torrent à plusieurs fichiers.
pub fn final_path(conn: &Connection, task_id: &str) -> Result<PathBuf, StoreError> {
    let task = load_task(conn, task_id)?;
    Ok(Path::new(&task.dest_dir).join(task.file_name.as_deref().unwrap_or_default()))
}

/// Analyse le fichier d'une tâche en `post_processing` s'il est à analyser (SPEC §7.26),
/// puis lance la commande de fin et l'attend, dans la limite de son délai ; `stop` (arrêt
/// du moteur) les tue. N'enregistre que le verdict et l'échec de la commande : la suite
/// (terminée, ou partage d'un torrent) revient à l'appelant.
pub async fn run(
    conn: &mut Connection,
    task_id: &str,
    ctx: &extract::Context<'_>,
    stop: &mut watch::Receiver<bool>,
) -> Result<Ran, TransferError> {
    if !scan(conn, task_id, stop).await? {
        return Ok(Ran::Stopped);
    }
    // Règle retirée ou désactivée depuis : plus rien à faire.
    let Some(actions) = actions(conn, task_id)? else {
        return Ok(Ran::Done);
    };
    // Extraction (SPEC §7.28, lot 3) : jamais d'une archive jugée suspecte.
    let extracted = match actions.extract {
        Some(_) if crate::store::scan::is_suspect(conn, task_id)? => {
            tracing::info!(tache = %task_id, "extraction par la règle non faite : fichier suspect");
            None
        }
        Some(_) => match extract::run(conn, task_id, ctx, stop).await? {
            extract::Chain::Done(extracted) => Some(extracted),
            extract::Chain::Failed(detail) => {
                return fail_with(conn, task_id, EXTRACT_FAILED, detail);
            }
            extract::Chain::Stopped => return Ok(Ran::Stopped),
        },
        None => None,
    };
    // Le résultat analysé une fois (dossier ou fichier) : suspect, la tâche l'est.
    if let Some(extracted) = &extracted
        && !scan_results(conn, task_id, &extracted.results, stop).await?
    {
        return Ok(Ran::Stopped);
    }
    // Fichier jugé suspect (SPEC §7.26, audit de la phase 9, P4) : la commande n'est pas
    // lancée sur lui, et la tâche finit « Suspect » ; vaut aussi pour une commande relancée
    // après un échec.
    let suspect = crate::store::scan::is_suspect(conn, task_id)?;
    let refused = extracted.as_ref().is_some_and(|e| e.refused);
    if let Some(command) = &actions.command {
        if suspect {
            tracing::info!(tache = %task_id, "commande de fin non lancée : fichier suspect");
        } else if refused {
            tracing::info!(tache = %task_id, "commande de fin non lancée : archive refusée");
        } else {
            match launch(conn, task_id, command, extracted.as_ref(), stop).await? {
                Ran::Done => {}
                other => return Ok(other),
            }
        }
    }
    // Corbeille (SPEC §7.28, lot 3) : l'archive d'un téléchargement direct, extraite, après
    // la commande ; jamais un fichier d'un torrent, ni une archive suspecte.
    if let (Some(action), Some(extracted)) = (actions.extract, &extracted)
        && action.trash
        && !suspect
        && !refused
        && load_task(conn, task_id)?.kind == crate::store::tasks::TaskKind::Http
    {
        for (id, archive) in &extracted.done {
            extract::trash(conn, ctx, task_id, id, archive).await?;
        }
    }
    Ok(Ran::Done)
}

/// Analyse antivirus des résultats d'une extraction par la règle (SPEC §7.28 : le dossier
/// extrait, une fois), si les fichiers finis s'analysent ; seul un verdict « suspect » est
/// enregistré, sur la tâche. Rend faux si le moteur s'arrête pendant l'analyse (refaite à
/// la relance).
async fn scan_results(
    conn: &mut Connection,
    task_id: &str,
    results: &[PathBuf],
    stop: &mut watch::Receiver<bool>,
) -> Result<bool, TransferError> {
    if results.is_empty() || !crate::store::scan::wanted(conn, task_id)? {
        return Ok(true);
    }
    let settings = crate::store::scan::settings(conn)?;
    let Some(antivirus) = settings.antivirus else {
        return Ok(true);
    };
    for path in results {
        tracing::info!(tache = %task_id, "analyse antivirus de l'extraction lancée");
        let Some(verdict) = crate::scan::scan(&settings, path, stop).await else {
            tracing::info!(tache = %task_id, "analyse antivirus arrêtée avec le moteur");
            return Ok(false);
        };
        tracing::info!(
            tache = %task_id,
            verdict = verdict.state(),
            "analyse antivirus de l'extraction finie"
        );
        if matches!(verdict, crate::scan::Verdict::Suspect(_)) {
            crate::store::scan::save_task(
                conn,
                task_id,
                &verdict,
                antivirus,
                crate::store::now_ms(),
            )?;
            break;
        }
    }
    Ok(true)
}

/// Lance la commande de fin et l'attend, dans la limite de son délai.
async fn launch(
    conn: &mut Connection,
    task_id: &str,
    command: &Command,
    extracted: Option<&extract::Extracted>,
    stop: &mut watch::Receiver<bool>,
) -> Result<Ran, TransferError> {
    let task = load_task(conn, task_id)?;
    let path = final_path(conn, task_id)?;
    let size = task.total_bytes.unwrap_or(task.done_bytes);
    let wants_sha256 = command.args.iter().any(|a| a.contains("{sha256}"));
    let known = crate::store::tasks::file_sha256(conn, task_id)?;
    let sha256 = match (&task.checksum, wants_sha256) {
        // SHA-256 du fichier calculée à la fin (SPEC §7.23) : déjà connue.
        _ if known.is_some() => known,
        // Empreinte SHA-256 vérifiée avant le renommage (F-11) : déjà connue.
        (Some(c), _) if c.algo() == crate::io::checksum::Algo::Sha256 => Some(c.value().to_owned()),
        (_, true) if path.is_file() => match hash(&path, stop).await {
            Some(Ok(digest)) => Some(digest),
            Some(Err(e)) => return fail(conn, task_id, format!("empreinte du fichier : {e}")),
            None => return Ok(Ran::Stopped),
        },
        _ => None,
    };
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // Résultat de l'extraction par la règle (SPEC §7.28, lot 3) : le seul, sinon le dossier
    // du torrent ; vide sans extraction.
    let results = extracted.map(|e| e.results.as_slice()).unwrap_or_default();
    let extracted_value = match results {
        [] => String::new(),
        [one] => one.to_string_lossy().into_owned(),
        _ => path.to_string_lossy().into_owned(),
    };
    let value = |var: &str| -> Option<String> {
        Some(match var {
            "chemin" | "path" => path.to_string_lossy().into_owned(),
            "dossier" | "dir" => dir.to_string_lossy().into_owned(),
            "nom" | "name" => name.clone(),
            "taille" | "size" => size.to_string(),
            "sha256" => sha256.clone().unwrap_or_default(),
            "id" => task_id.to_owned(),
            "extrait" | "extracted" => extracted_value.clone(),
            _ => return None,
        })
    };
    debug_assert!(COMMAND_VARIABLES.iter().all(|v| value(v).is_some()));
    let args = match command
        .args
        .iter()
        .map(|a| substitute(a, value))
        .collect::<Option<Vec<_>>>()
    {
        Some(args) => args,
        None => return fail(conn, task_id, "variable inconnue dans un argument".into()),
    };

    let mut process = tokio::process::Command::new(&command.program);
    process
        .args(&args)
        .current_dir(if dir.is_dir() { &dir } else { Path::new(".") })
        .env("AURO_PATH", &path)
        .env("AURO_DIR", &dir)
        .env("AURO_NAME", &name)
        .env("AURO_SIZE", size.to_string())
        .env("AURO_TASK_ID", task_id)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    match &sha256 {
        Some(digest) => process.env("AURO_SHA256", digest),
        None => process.env_remove("AURO_SHA256"),
    };
    if results.is_empty() {
        process.env_remove("AURO_EXTRACTED");
    } else {
        let lines: Vec<String> = results
            .iter()
            .map(|r| r.to_string_lossy().into_owned())
            .collect();
        process.env("AURO_EXTRACTED", lines.join("\n"));
    }
    #[cfg(windows)]
    // CREATE_NO_WINDOW : pas de fenêtre de console.
    process.creation_flags(0x0800_0000);
    crate::media::process::prepare(&mut process);
    let (mut child, tree) = match crate::media::process::spawn(&mut process) {
        Ok(spawned) => spawned,
        Err(e) => {
            return fail(
                conn,
                task_id,
                format!("lancement de la commande impossible : {e}"),
            );
        }
    };
    tracing::info!(tache = %task_id, "commande de fin lancée");
    let limit = Duration::from_secs(u64::from(command.timeout_s));
    // L'arbre entier meurt avec le garde, même si le premier processus a fini : avant sa
    // libération (audit V19), ou dès l'abandon de l'attente (délai, arrêt).
    enum Waited {
        Ended(std::io::Result<std::process::ExitStatus>),
        Late,
        Stopped,
    }
    let waited = tokio::select! {
        status = crate::media::process::wait(&mut child, tree) => Waited::Ended(status),
        () = tokio::time::sleep(limit) => Waited::Late,
        () = stopped(stop) => Waited::Stopped,
    };
    let ended = match waited {
        Waited::Ended(status) => Some(status),
        Waited::Late => None,
        Waited::Stopped => {
            let _ = child.wait().await;
            tracing::info!(tache = %task_id, "commande de fin arrêtée avec le moteur");
            return Ok(Ran::Stopped);
        }
    };
    match ended {
        Some(Ok(status)) if status.success() => {
            tracing::info!(tache = %task_id, "commande de fin réussie");
            Ok(Ran::Done)
        }
        Some(Ok(status)) => {
            let detail = match status.code() {
                Some(code) => format!("la commande a rendu le code {code}"),
                None => "la commande a été arrêtée par un signal".into(),
            };
            fail(conn, task_id, detail)
        }
        Some(Err(e)) => fail(conn, task_id, format!("attente de la commande : {e}")),
        None => {
            let _ = child.wait().await;
            fail(
                conn,
                task_id,
                format!(
                    "délai de {} s dépassé : commande arrêtée",
                    command.timeout_s
                ),
            )
        }
    }
}

/// Analyse antivirus du fichier final (SPEC §7.26), si elle est due ; le verdict est
/// enregistré, jamais un échec. Rend faux si le moteur s'arrête pendant l'analyse (tâche
/// toujours `post_processing`, analyse refaite au démarrage).
async fn scan(
    conn: &mut Connection,
    task_id: &str,
    stop: &mut watch::Receiver<bool>,
) -> Result<bool, TransferError> {
    if !crate::store::scan::due(conn, task_id)? {
        return Ok(true);
    }
    analyse(conn, task_id, stop).await
}

/// Analyse le fichier coché d'une copie de site qui vient de finir, s'il est à analyser
/// (SPEC §7.26), avant que la copie ne le compte. `Ok(true)` : rien à faire ou verdict
/// enregistré (la tâche n'en change pas d'état) ; `Ok(false)` : arrêt du moteur pendant
/// l'analyse, refaite au prochain lancement de la copie.
pub async fn scan_site_file(
    conn: &mut Connection,
    task_id: &str,
    stop: &mut watch::Receiver<bool>,
) -> Result<bool, TransferError> {
    if !crate::store::scan::site_file_due(conn, task_id)? {
        return Ok(true);
    }
    analyse(conn, task_id, stop).await
}

/// L'analyse du fichier d'une tâche : `pending` d'abord (durable), puis le verdict.
async fn analyse(
    conn: &mut Connection,
    task_id: &str,
    stop: &mut watch::Receiver<bool>,
) -> Result<bool, TransferError> {
    let settings = crate::store::scan::settings(conn)?;
    let Some(antivirus) = settings.antivirus else {
        return Ok(true);
    };
    crate::store::scan::mark_pending(conn, task_id, antivirus)?;
    let path = final_path(conn, task_id)?;
    tracing::info!(tache = %task_id, antivirus = antivirus.as_str(), "analyse antivirus lancée");
    let Some(verdict) = crate::scan::scan(&settings, &path, stop).await else {
        tracing::info!(tache = %task_id, "analyse antivirus arrêtée avec le moteur");
        return Ok(false);
    };
    tracing::info!(
        tache = %task_id,
        verdict = verdict.state(),
        raison = ?matches!(verdict, crate::scan::Verdict::Error(_)).then(|| verdict.detail()),
        "analyse antivirus finie"
    );
    crate::store::scan::save_task(conn, task_id, &verdict, antivirus, crate::store::now_ms())?;
    Ok(true)
}

/// Termine une tâche dont la commande a réussi (pas un torrent qui partage ensuite).
pub fn complete(conn: &mut Connection, task_id: &str) -> Result<Outcome, TransferError> {
    let task = load_task(conn, task_id)?;
    let path = final_path(conn, task_id)?;
    complete_at(
        conn,
        task_id,
        &path,
        task.total_bytes.unwrap_or(task.done_bytes),
    )?;
    Ok(Outcome::Completed(path))
}

/// Termine une tâche dont les fichiers sont à `final_path`, sa commande de fin passée ou
/// absente : fin du partage d'un torrent (SPEC §7.16). Toute fin passe par ce module
/// (audit V25).
pub fn complete_at(
    conn: &mut Connection,
    task_id: &str,
    final_path: &Path,
    total: u64,
) -> Result<(), StoreError> {
    complete_task(conn, task_id, &final_path.to_string_lossy(), total)
}

fn fail(conn: &mut Connection, task_id: &str, detail: String) -> Result<Ran, TransferError> {
    fail_with(conn, task_id, FAILED, detail)
}

/// Échec de la fin : tâche `failed` avec `code` (commande de fin, extraction), fichier
/// gardé ; la relancer relance sa fin.
fn fail_with(
    conn: &mut Connection,
    task_id: &str,
    code: &'static str,
    detail: String,
) -> Result<Ran, TransferError> {
    tracing::warn!(tache = %task_id, code, "fin de la tâche en échec");
    let change = Change {
        error: Some((code, &detail)),
        ..Change::to(TaskState::Failed)
    };
    change_state(conn, task_id, &change)?;
    Ok(Ran::Failed(Outcome::Failed { code, detail }))
}

/// Attend une demande d'arrêt ; jamais si l'émetteur a disparu.
async fn stopped(stop: &mut watch::Receiver<bool>) {
    if stop.wait_for(|s| *s).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// SHA-256 du fichier, hors de la boucle ; `None` si l'arrêt est demandé avant la fin.
pub(crate) async fn hash(
    path: &Path,
    stop: &mut watch::Receiver<bool>,
) -> Option<std::io::Result<String>> {
    let cancel = Arc::new(AtomicBool::new(false));
    let (path, flag) = (path.to_path_buf(), Arc::clone(&cancel));
    let mut work = tokio::task::spawn_blocking(move || {
        crate::io::checksum::hash_file(&path, crate::io::checksum::Algo::Sha256, |_| {
            !flag.load(Ordering::Relaxed)
        })
    });
    tokio::select! {
        done = &mut work => match done {
            Ok(Ok(Some(digest))) => Some(Ok(digest)),
            Ok(Ok(None)) => None,
            Ok(Err(e)) => Some(Err(e)),
            Err(e) => Some(Err(std::io::Error::other(e))),
        },
        () = stopped(stop) => {
            cancel.store(true, Ordering::Relaxed);
            let _ = work.await;
            None
        }
    }
}

#[cfg(test)]
mod tests;
