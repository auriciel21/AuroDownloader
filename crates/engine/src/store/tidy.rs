//! Rangement selon l'âge en base (SPEC §7.33, table `tidy_files`, migration 40) : fichiers
//! notés à la fin de leur téléchargement, journal de l'action, bilan. Le passage lui-même
//! est dans `scheduler::tidy`.

use std::path::Path;
use std::time::UNIX_EPOCH;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use super::{StoreError, claims, new_id, to_i64};
use crate::rules::{AgeTo, Rule};

/// Bilan gardé ce temps (millisecondes).
pub const KEEP_REPORT_MS: i64 = 30 * 86_400_000;

/// Écart de date de modification qui ne compte pas comme un changement : un volume FAT
/// l'arrondit à 2 secondes, visible seulement une fois le volume remonté.
const SAME_DATE_NS: u64 = 2_000_000_000;

/// Ce que la règle fait du fichier ; noté à la fin du téléchargement, un changement de
/// sorte dans la règle ne vaut pas pour les fichiers déjà notés.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TidyAction {
    Move,
    Trash,
}

impl TidyAction {
    pub fn as_str(self) -> &'static str {
        match self {
            TidyAction::Move => "move",
            TidyAction::Trash => "trash",
        }
    }

    pub fn of(to: &AgeTo) -> TidyAction {
        match to {
            AgeTo::Folder(_) => TidyAction::Move,
            AgeTo::Trash => TidyAction::Trash,
        }
    }
}

/// Où en est un fichier noté.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TidyState {
    Waiting,
    Moving,
    Moved,
    Trashing,
    Done,
    Kept,
}

impl TidyState {
    pub fn as_str(self) -> &'static str {
        match self {
            TidyState::Waiting => "waiting",
            TidyState::Moving => "moving",
            TidyState::Moved => "moved",
            TidyState::Trashing => "trashing",
            TidyState::Done => "done",
            TidyState::Kept => "kept",
        }
    }

    fn parse(text: &str) -> Option<TidyState> {
        [
            TidyState::Waiting,
            TidyState::Moving,
            TidyState::Moved,
            TidyState::Trashing,
            TidyState::Done,
            TidyState::Kept,
        ]
        .into_iter()
        .find(|s| s.as_str() == text)
    }
}

/// Taille et date de modification d'un fichier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    pub size: u64,
    pub modified_ns: Option<i64>,
}

impl Mark {
    pub fn of(meta: &std::fs::Metadata) -> Mark {
        Mark {
            size: meta.len(),
            modified_ns: meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_nanos()).ok()),
        }
    }

    /// Le même fichier, pas changé entre-temps ?
    pub fn same(&self, other: &Mark) -> bool {
        self.size == other.size
            && match (self.modified_ns, other.modified_ns) {
                (Some(a), Some(b)) => a.abs_diff(b) <= SAME_DATE_NS,
                (None, None) => true,
                _ => false,
            }
    }
}

/// Un fichier noté.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TidyFile {
    pub id: String,
    pub group_id: String,
    pub task_id: Option<String>,
    pub history_id: Option<String>,
    pub rule_id: String,
    pub rule_name: String,
    pub action: TidyAction,
    pub path: String,
    pub base: String,
    pub mark: Mark,
    pub finished_at: i64,
    pub state: TidyState,
    pub reason: Option<String>,
    pub error: Option<String>,
    pub to_path: Option<String>,
    pub temp_path: Option<String>,
    pub acted_at: Option<i64>,
}

impl TidyFile {
    /// Le fichier du téléchargement, pas un sous-titre qui le suit.
    pub fn is_main(&self) -> bool {
        self.group_id == self.id
    }
}

const COLUMNS: &str = "id, group_id, task_id, history_id, rule_id, rule_name, action, path, base,
     size, modified_ns, finished_at, state, reason, error, to_path, temp_path, acted_at";

fn read(r: &rusqlite::Row<'_>) -> rusqlite::Result<TidyFile> {
    let bad = |index: usize, text: String| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            rusqlite::types::Type::Text,
            format!("valeur inconnue {text}").into(),
        )
    };
    let action: String = r.get(6)?;
    let state: String = r.get(12)?;
    Ok(TidyFile {
        id: r.get(0)?,
        group_id: r.get(1)?,
        task_id: r.get(2)?,
        history_id: r.get(3)?,
        rule_id: r.get(4)?,
        rule_name: r.get(5)?,
        action: match action.as_str() {
            "move" => TidyAction::Move,
            "trash" => TidyAction::Trash,
            _ => return Err(bad(6, action)),
        },
        path: r.get(7)?,
        base: r.get(8)?,
        mark: Mark {
            size: r.get::<_, i64>(9)?.unsigned_abs(),
            modified_ns: r.get(10)?,
        },
        finished_at: r.get(11)?,
        state: TidyState::parse(&state).ok_or_else(|| bad(12, state))?,
        reason: r.get(13)?,
        error: r.get(14)?,
        to_path: r.get(15)?,
        temp_path: r.get(16)?,
        acted_at: r.get(17)?,
    })
}

fn select(
    conn: &Connection,
    rest: &str,
    values: impl rusqlite::Params,
) -> Result<Vec<TidyFile>, StoreError> {
    let mut stmt = conn.prepare(&format!("SELECT {COLUMNS} FROM tidy_files {rest}"))?;
    Ok(stmt
        .query_map(values, read)?
        .collect::<Result<Vec<_>, _>>()?)
}

/// Le fichier ordinaire à `path` ; `None` s'il n'existe pas, ou si c'est un lien ou un
/// dossier.
fn plain_file(path: &Path) -> Option<Mark> {
    if !path.is_absolute() {
        return None;
    }
    std::fs::symlink_metadata(path)
        .ok()
        .filter(|m| m.file_type().is_file())
        .map(|m| Mark::of(&m))
}

/// Fin d'un téléchargement, dans sa transaction : note son fichier si sa règle s'en occupe
/// plus tard. Seulement une tâche ajoutée sans dossier choisi (`rule_base`) et un fichier
/// seul ; les sous-titres d'une vidéo sont notés avec elle.
pub fn note_completed(
    conn: &Connection,
    task_id: &str,
    final_path: &str,
    now: i64,
) -> Result<(), StoreError> {
    forget_task(conn, task_id)?;
    let (Some(base), Some(rule_id), dest_dir) = conn.query_row(
        "SELECT rule_base, rule_id, dest_dir FROM tasks WHERE id = ?1",
        [task_id],
        |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
            ))
        },
    )?
    else {
        return Ok(());
    };
    let Some(rule) = super::rules::get(conn, &rule_id)?.filter(|r| r.enabled) else {
        return Ok(());
    };
    let Some(age) = &rule.actions.age else {
        return Ok(());
    };
    let Some(mark) = plain_file(Path::new(final_path)) else {
        return Ok(());
    };
    let history_id = super::history::id_for_task(conn, task_id)?;
    let group = new_id();
    let insert = |id: &str, path: &str, mark: Mark, history_id: Option<&str>| {
        conn.execute(
            "INSERT INTO tidy_files (id, group_id, task_id, history_id, rule_id, rule_name,
                                     action, path, base, size, modified_ns, finished_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                id,
                group,
                task_id,
                history_id,
                rule.id,
                rule.name,
                TidyAction::of(&age.to).as_str(),
                path,
                base,
                to_i64(mark.size, "taille")?,
                mark.modified_ns,
                now
            ],
        )?;
        Ok::<_, StoreError>(())
    };
    insert(&group, final_path, mark, history_id.as_deref())?;
    for stream in super::media::load_streams(conn, task_id)? {
        let path = Path::new(&dest_dir).join(&stream.file_name);
        if stream.is_subtitle()
            && stream.done
            && let Some(mark) = plain_file(&path)
        {
            insert(&new_id(), &path.to_string_lossy(), mark, None)?;
        }
    }
    Ok(())
}

/// Oublie les fichiers en attente d'une tâche (retéléchargement).
pub fn forget_task(conn: &Connection, task_id: &str) -> Result<(), StoreError> {
    conn.execute(
        "DELETE FROM tidy_files WHERE task_id = ?1 AND state = 'waiting'",
        [task_id],
    )?;
    Ok(())
}

/// La règle qui s'occupe encore d'un fichier : activée, avec la même sorte d'action.
pub fn ruling<'a>(rules: &'a [Rule], file: &TidyFile) -> Option<&'a Rule> {
    rules.iter().find(|r| {
        r.id == file.rule_id
            && r.enabled
            && r.actions
                .age
                .as_ref()
                .is_some_and(|a| TidyAction::of(&a.to) == file.action)
    })
}

/// Règles changées : les fichiers en attente que plus aucune ne prend sont oubliés, dans la
/// transaction qui les enregistre.
pub fn forget_unruled(conn: &Connection, rules: &[Rule]) -> Result<(), StoreError> {
    for file in select(conn, "WHERE state = 'waiting'", [])? {
        if ruling(rules, &file).is_none() {
            conn.execute("DELETE FROM tidy_files WHERE id = ?1", [&file.id])?;
        }
    }
    Ok(())
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<TidyFile>, StoreError> {
    Ok(select(conn, "WHERE id = ?1", [id])?.pop())
}

/// Tous les fichiers notés : ceux qui attendent, puis le bilan, du plus récent au plus ancien.
pub fn list(conn: &Connection) -> Result<Vec<TidyFile>, StoreError> {
    select(
        conn,
        "ORDER BY acted_at IS NOT NULL, acted_at DESC, finished_at, rowid",
        [],
    )
}

/// Fichiers arrivés à l'âge de leur règle, `limit` au plus : ceux examinés il y a le plus
/// longtemps d'abord, pour qu'un volume absent n'en retienne pas d'autres. Un sous-titre ne
/// vient qu'une fois sa vidéo rangée. `day_ms` : un jour (plus court dans les essais).
pub fn due(
    conn: &Connection,
    rules: &[Rule],
    now: i64,
    day_ms: i64,
    limit: usize,
) -> Result<Vec<String>, StoreError> {
    let mut found: Vec<(i64, i64, String)> = Vec::new();
    let mut stmt = conn.prepare(
        "SELECT COALESCE(f.tried_at, 0), f.finished_at, f.id FROM tidy_files f
         WHERE f.state = 'waiting' AND f.rule_id = ?1 AND f.action = ?2 AND f.finished_at <= ?3
           AND (f.group_id = f.id
                OR EXISTS (SELECT 1 FROM tidy_files m
                           WHERE m.id = f.group_id AND m.state = 'done'))
         ORDER BY 1, 2 LIMIT ?4",
    )?;
    for rule in rules.iter().filter(|r| r.enabled) {
        let Some(age) = &rule.actions.age else {
            continue;
        };
        let before = now.saturating_sub(i64::from(age.days).saturating_mul(day_ms));
        let rows = stmt.query_map(
            params![
                rule.id,
                TidyAction::of(&age.to).as_str(),
                before,
                to_i64(limit as u64, "nombre")?
            ],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        for row in rows {
            found.push(row?);
        }
    }
    found.sort();
    found.truncate(limit);
    Ok(found.into_iter().map(|(_, _, id)| id).collect())
}

/// Sous-titres en attente de la vidéo `main`.
pub fn companions(conn: &Connection, main: &str) -> Result<Vec<String>, StoreError> {
    Ok(select(
        conn,
        "WHERE group_id = ?1 AND id <> ?1 AND state = 'waiting' ORDER BY rowid",
        [main],
    )?
    .into_iter()
    .map(|f| f.id)
    .collect())
}

/// Journal ouvert, avant de toucher au disque : le fichier et sa tâche sont pris.
pub fn begin(conn: &Connection, id: &str, rule_name: &str, now: i64) -> Result<bool, StoreError> {
    Ok(conn.execute(
        "UPDATE tidy_files
            SET state = CASE action WHEN 'move' THEN 'moving' ELSE 'trashing' END,
                rule_name = ?2, tried_at = ?3, reason = NULL, error = NULL
          WHERE id = ?1 AND state = 'waiting'",
        params![id, rule_name, now],
    )? == 1)
}

/// Destination choisie (nom réservé), et copie temporaire s'il en faut une ; avant de les
/// créer.
pub fn set_target(
    conn: &Connection,
    id: &str,
    to_path: &str,
    temp_path: Option<&str>,
) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE tidy_files SET to_path = ?2, temp_path = ?3 WHERE id = ?1 AND state = 'moving'",
        params![id, to_path, temp_path],
    )?;
    Ok(())
}

/// Rien n'a bougé : le fichier attend le passage suivant.
pub fn postpone(
    conn: &Connection,
    id: &str,
    reason: Option<&str>,
    now: i64,
) -> Result<(), StoreError> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE tidy_files SET state = 'waiting', reason = ?2, tried_at = ?3, to_path = NULL,
                               temp_path = NULL
          WHERE id = ?1",
        params![id, reason, now],
    )?;
    claims::release(&tx, id)?;
    tx.commit()?;
    Ok(())
}

/// Laissé en place pour de bon, sous-titres compris.
pub fn keep(
    conn: &Connection,
    id: &str,
    reason: &str,
    error: Option<&str>,
    now: i64,
) -> Result<(), StoreError> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE tidy_files SET state = 'kept', reason = ?2, error = ?3, acted_at = ?4,
                               to_path = NULL, temp_path = NULL
          WHERE id = ?1",
        params![id, reason, error, now],
    )?;
    tx.execute(
        "DELETE FROM tidy_files WHERE group_id = ?1 AND id <> ?1 AND state = 'waiting'",
        [id],
    )?;
    claims::release(&tx, id)?;
    tx.commit()?;
    Ok(())
}

/// Le fichier est à sa nouvelle place : la tâche et la bibliothèque le suivent, dans la même
/// transaction. `copied` : l'original reste à effacer (`moved`, puis [`finish`]).
pub fn commit_move(
    conn: &mut Connection,
    id: &str,
    copied: bool,
    now: i64,
) -> Result<TidyFile, StoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let file = get(&tx, id)?
        .ok_or_else(|| StoreError::BadValue(format!("rangement {id} : ligne perdue")))?;
    let to = file
        .to_path
        .clone()
        .ok_or_else(|| StoreError::BadValue(format!("rangement {id} : sans destination")))?;
    let (Some(dir), Some(name)) = (
        Path::new(&to).parent().map(|d| d.to_string_lossy()),
        Path::new(&to).file_name().map(|n| n.to_string_lossy()),
    ) else {
        return Err(StoreError::BadValue(format!(
            "rangement {id} : destination sans dossier"
        )));
    };
    if let Some(task_id) = &file.task_id {
        if file.is_main() {
            let at: Option<(String, Option<String>)> = tx
                .query_row(
                    "SELECT dest_dir, file_name FROM tasks WHERE id = ?1 AND state = 'completed'",
                    [task_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            if let Some((old_dir, Some(old_name))) = at
                && Path::new(&old_dir).join(&old_name) == Path::new(&file.path)
            {
                // `rule_base` reste : un retéléchargement est rangé de nouveau comme la
                // première fois.
                tx.execute(
                    "UPDATE tasks SET dest_dir = ?2, file_name = ?3,
                       display_name = CASE WHEN display_name = ?4 THEN ?3 ELSE display_name END,
                       updated_at = ?5
                     WHERE id = ?1",
                    params![task_id, dir, name, old_name, now],
                )?;
            }
        } else if let Some(old_name) = Path::new(&file.path).file_name() {
            tx.execute(
                "UPDATE media_streams SET file_name = ?3
                  WHERE task_id = ?1 AND file_name = ?2 AND language IS NOT NULL",
                params![task_id, old_name.to_string_lossy(), name],
            )?;
        }
    }
    if let Some(entry) = &file.history_id {
        tx.execute(
            "UPDATE history SET final_path = ?3 WHERE id = ?1 AND final_path = ?2",
            params![entry, file.path, to],
        )?;
    }
    tx.execute(
        "UPDATE tidy_files SET state = ?2, temp_path = NULL, acted_at = ?3 WHERE id = ?1",
        params![id, if copied { "moved" } else { "done" }, now],
    )?;
    claims::release(&tx, id)?;
    tx.commit()?;
    Ok(file)
}

/// Original d'une copie effacé (ou laissé, s'il a changé) : action finie.
pub fn finish(conn: &Connection, id: &str) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE tidy_files SET state = 'done' WHERE id = ?1 AND state = 'moved'",
        [id],
    )?;
    Ok(())
}

/// Le fichier est à la corbeille : la bibliothèque le dit.
pub fn commit_trash(conn: &mut Connection, id: &str, now: i64) -> Result<(), StoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE tidy_files SET state = 'done', acted_at = ?2 WHERE id = ?1",
        params![id, now],
    )?;
    tx.execute(
        "UPDATE history SET trashed_at = ?2, trashed_rule = f.rule_name
           FROM (SELECT history_id, path, rule_name FROM tidy_files WHERE id = ?1) AS f
          WHERE history.id = f.history_id AND history.final_path = f.path",
        params![id, now],
    )?;
    tx.commit()?;
    Ok(())
}

/// « Garder ce fichier » : les fichiers en attente de la tâche ne sont plus suivis. Rend
/// leur nombre.
pub fn release_task(conn: &Connection, task_id: &str, now: i64) -> Result<usize, StoreError> {
    let mains = select(
        conn,
        "WHERE task_id = ?1 AND state = 'waiting' AND group_id = id",
        [task_id],
    )?;
    for file in &mains {
        keep(conn, &file.id, "user", None, now)?;
    }
    Ok(mains.len())
}

/// « Garder ce fichier », par l'identifiant du fichier noté (sa tâche a pu quitter la
/// liste) ; faux s'il n'attend plus.
pub fn release(conn: &Connection, id: &str, now: i64) -> Result<bool, StoreError> {
    let waiting = get(conn, id)?.is_some_and(|f| f.is_main() && f.state == TidyState::Waiting);
    if waiting {
        keep(conn, id, "user", None, now)?;
    }
    Ok(waiting)
}

/// Le fichier noté à la dernière fin de la tâche, s'il y en a un ; rien d'un téléchargement
/// d'avant.
pub fn of_task(conn: &Connection, task_id: &str) -> Result<Option<TidyFile>, StoreError> {
    Ok(select(
        conn,
        "WHERE task_id = ?1 AND group_id = id
           AND finished_at = (SELECT finished_at FROM tasks WHERE id = ?1)
         ORDER BY rowid",
        [task_id],
    )?
    .pop())
}

/// Actions qu'un arrêt a interrompues.
pub fn interrupted(conn: &Connection) -> Result<Vec<TidyFile>, StoreError> {
    select(
        conn,
        "WHERE state IN ('moving', 'moved', 'trashing') ORDER BY rowid",
        [],
    )
}

/// Efface le bilan trop ancien, sauf d'une vidéo dont un sous-titre attend encore.
pub fn purge(conn: &Connection, now: i64) -> Result<usize, StoreError> {
    Ok(conn.execute(
        "DELETE FROM tidy_files
          WHERE state IN ('done', 'kept') AND acted_at < ?1
            AND NOT EXISTS (SELECT 1 FROM tidy_files f
                            WHERE f.group_id = tidy_files.id AND f.id <> tidy_files.id
                              AND f.state NOT IN ('done', 'kept'))",
        [now.saturating_sub(KEEP_REPORT_MS)],
    )?)
}
