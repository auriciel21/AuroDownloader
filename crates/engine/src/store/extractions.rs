//! Journal des extractions d'archives (SPEC §7.28, migration 36).
//!
//! Chaque extraction a sa ligne, écrite avant de toucher au disque : `queued`, puis
//! `running` (le dossier temporaire `staging` existe ou va exister), puis `committing`
//! (nom final choisi et réservé dans `name_claims` au nom de l'extraction, renommage à
//! faire), enfin un état final. La transaction qui la termine efface ses réservations
//! ([`finish`]) et les extractions finies plus anciennes de la même archive : seule la
//! dernière est gardée.
//!
//! Archive dans un document (lot 5, migration 37) : l'extraction s'écrit dans le dossier
//! d'attente de l'application, puis `committing` est l'étape de la copie dans
//! l'arborescence `dest_tree`, sous un dossier caché au nom de `staging`, renommé à la fin
//! ([`set_copying`], [`set_named`]).

use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};

use super::{StoreError, now_ms};
use crate::extract::keep::Outcome;

/// Étape d'une extraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtractState {
    /// En attente d'une place (2 à la fois).
    Queued,
    /// Écriture dans le dossier temporaire.
    Running,
    /// Nom final réservé, renommage en cours ; archive dans un document : copie dans
    /// l'arborescence, puis renommage (lot 5).
    Committing,
    Done,
    Failed,
    /// Annulée par l'utilisateur.
    Canceled,
    /// Arrêtée par l'arrêt du moteur : à relancer.
    Interrupted,
    /// Refusée par une règle (bombe), sans rien écrire (lot 3).
    Refused,
}

impl ExtractState {
    pub fn as_sql(self) -> &'static str {
        match self {
            ExtractState::Queued => "queued",
            ExtractState::Running => "running",
            ExtractState::Committing => "committing",
            ExtractState::Done => "done",
            ExtractState::Failed => "failed",
            ExtractState::Canceled => "canceled",
            ExtractState::Interrupted => "interrupted",
            ExtractState::Refused => "refused",
        }
    }

    fn from_sql(text: &str) -> Option<Self> {
        Some(match text {
            "queued" => ExtractState::Queued,
            "running" => ExtractState::Running,
            "committing" => ExtractState::Committing,
            "done" => ExtractState::Done,
            "failed" => ExtractState::Failed,
            "canceled" => ExtractState::Canceled,
            "interrupted" => ExtractState::Interrupted,
            "refused" => ExtractState::Refused,
            _ => return None,
        })
    }

    /// Finie : plus rien ne change.
    pub fn is_final(self) -> bool {
        !matches!(
            self,
            ExtractState::Queued | ExtractState::Running | ExtractState::Committing
        )
    }
}

/// Erreur d'une extraction finie en échec : code du protocole, cause, message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractFailure {
    pub code: String,
    pub cause: Option<String>,
    pub message: String,
}

/// Une extraction, telle qu'enregistrée.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extraction {
    pub id: String,
    pub task_id: Option<String>,
    pub history_id: Option<String>,
    /// Fichier d'un torrent.
    pub file_index: Option<u32>,
    /// Chemin de l'archive.
    pub archive: String,
    /// Dossier de l'archive, où va le résultat.
    pub dest_dir: String,
    /// Nom du dossier temporaire, dans `dest_dir`.
    pub staging: String,
    pub state: ExtractState,
    /// Lancée par une règle (lot 3), sinon à la demande.
    pub by_rule: bool,
    /// Bombe acceptée par l'utilisateur.
    pub confirm: bool,
    /// Nom final, dans `dest_dir` (dès `committing`).
    pub dest_name: Option<String>,
    /// Résultat : un fichier (fichier compressé seul), sinon un dossier.
    pub is_file: bool,
    /// Total annoncé par l'archive, s'il est connu.
    pub total_bytes: Option<u64>,
    /// Octets écrits (en cours : tenu en mémoire par le moteur, enregistré à la fin).
    pub done_bytes: u64,
    /// Résultat (`extract::Report::to_json`), une fois finie.
    pub report: Option<serde_json::Value>,
    pub error: Option<ExtractFailure>,
    pub created_at: i64,
    pub finished_at: Option<i64>,
    /// Archive dans un document (lot 5) : l'arborescence où va le résultat ; `dest_dir` est
    /// alors le dossier d'attente de l'application.
    pub dest_tree: Option<String>,
    /// Nom affiché de l'archive d'un document (son adresse ne finit pas toujours par lui).
    pub archive_label: Option<String>,
    /// Adresse du résultat dans l'arborescence, une fois nommé (lot 5).
    pub result_uri: Option<String>,
    /// Octets copiés vers l'arborescence pendant la copie (lot 5) : tenu en mémoire par le
    /// moteur, jamais enregistré ; `None` hors de la copie.
    pub copied_bytes: Option<u64>,
}

impl Extraction {
    /// Nom de l'archive : son nom affiché (document), sinon le dernier composant de son
    /// chemin.
    pub fn archive_name(&self) -> &str {
        if let Some(label) = &self.archive_label {
            return label;
        }
        self.archive
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(self.archive.as_str())
    }

    /// L'archive est un document de l'hôte : le résultat se copie dans `dest_tree`.
    pub fn in_documents(&self) -> bool {
        self.dest_tree.is_some()
    }

    /// Chemin du résultat, une fois nommé.
    pub fn result_path(&self) -> Option<std::path::PathBuf> {
        self.dest_name
            .as_ref()
            .map(|name| std::path::Path::new(&self.dest_dir).join(name))
    }

    /// Chemin du dossier temporaire.
    pub fn staging_path(&self) -> std::path::PathBuf {
        std::path::Path::new(&self.dest_dir).join(&self.staging)
    }
}

/// Une extraction à noter, avant de toucher au disque.
#[derive(Debug, Clone)]
pub struct NewExtraction<'a> {
    pub id: &'a str,
    pub task_id: Option<&'a str>,
    pub history_id: Option<&'a str>,
    pub file_index: Option<u32>,
    pub archive: &'a str,
    pub dest_dir: &'a str,
    pub staging: &'a str,
    pub by_rule: bool,
    pub confirm: bool,
    pub total_bytes: Option<u64>,
    /// Archive dans un document (lot 5) : l'arborescence du résultat.
    pub dest_tree: Option<&'a str>,
    /// Nom affiché de l'archive d'un document.
    pub archive_name: Option<&'a str>,
}

const COLUMNS: &str = "id, task_id, history_id, file_index, archive, dest_dir, staging, state, \
                       origin, confirm, dest_name, is_file, total_bytes, done_bytes, report, \
                       error_code, error_cause, error_message, created_at, finished_at, \
                       dest_tree, archive_name, result_uri";

fn read(r: &Row<'_>) -> rusqlite::Result<Extraction> {
    let state: String = r.get(7)?;
    let origin: String = r.get(8)?;
    let report: Option<String> = r.get(14)?;
    let code: Option<String> = r.get(15)?;
    let bad = |what: String| {
        rusqlite::Error::FromSqlConversionFailure(
            7,
            rusqlite::types::Type::Text,
            Box::new(StoreError::BadValue(what)),
        )
    };
    Ok(Extraction {
        id: r.get(0)?,
        task_id: r.get(1)?,
        history_id: r.get(2)?,
        file_index: r
            .get::<_, Option<i64>>(3)?
            .and_then(|i| u32::try_from(i).ok()),
        archive: r.get(4)?,
        dest_dir: r.get(5)?,
        staging: r.get(6)?,
        state: ExtractState::from_sql(&state)
            .ok_or_else(|| bad(format!("extraction : état {state}")))?,
        by_rule: origin == "rule",
        confirm: r.get::<_, i64>(9)? != 0,
        dest_name: r.get(10)?,
        is_file: r.get::<_, i64>(11)? != 0,
        total_bytes: r
            .get::<_, Option<i64>>(12)?
            .and_then(|n| u64::try_from(n).ok()),
        done_bytes: u64::try_from(r.get::<_, i64>(13)?).unwrap_or(0),
        report: report.and_then(|text| serde_json::from_str(&text).ok()),
        error: match code {
            Some(code) => Some(ExtractFailure {
                code,
                cause: r.get(16)?,
                message: r.get::<_, Option<String>>(17)?.unwrap_or_default(),
            }),
            None => None,
        },
        created_at: r.get(18)?,
        finished_at: r.get(19)?,
        dest_tree: r.get(20)?,
        archive_label: r.get(21)?,
        result_uri: r.get(22)?,
        copied_bytes: None,
    })
}

fn as_sql_int(n: Option<u64>) -> Option<i64> {
    n.map(|n| i64::try_from(n).unwrap_or(i64::MAX))
}

/// Note une extraction en attente.
pub fn insert(conn: &Connection, new: &NewExtraction<'_>) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO extractions (id, task_id, history_id, file_index, archive, dest_dir,
                                  staging, state, origin, confirm, total_bytes, created_at,
                                  dest_tree, archive_name)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'queued', ?8, ?9, ?10, ?11, ?12, ?13)",
        params![
            new.id,
            new.task_id,
            new.history_id,
            new.file_index.map(i64::from),
            new.archive,
            new.dest_dir,
            new.staging,
            if new.by_rule { "rule" } else { "manual" },
            i64::from(new.confirm),
            as_sql_int(new.total_bytes),
            now_ms(),
            new.dest_tree,
            new.archive_name,
        ],
    )?;
    Ok(())
}

/// Une extraction.
pub fn get(conn: &Connection, id: &str) -> Result<Option<Extraction>, StoreError> {
    let sql = format!("SELECT {COLUMNS} FROM extractions WHERE id = ?1");
    Ok(conn.query_row(&sql, [id], read).optional()?)
}

/// Extractions pas encore finies, des plus anciennes aux plus récentes.
pub fn unfinished(conn: &Connection) -> Result<Vec<Extraction>, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM extractions
         WHERE state IN ('queued', 'running', 'committing')
         ORDER BY created_at, id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Extractions finies (reprise du démarrage : dossiers temporaires laissés).
pub fn finished(conn: &Connection) -> Result<Vec<Extraction>, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM extractions
         WHERE state NOT IN ('queued', 'running', 'committing')
         ORDER BY created_at, id"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], read)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Une extraction de l'archive `archive` est-elle en attente ou en cours ?
pub fn busy(conn: &Connection, archive: &str) -> Result<bool, StoreError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM extractions
                         WHERE archive = ?1 AND state IN ('queued', 'running', 'committing'))",
        [archive],
        |r| r.get(0),
    )?)
}

/// Dernière extraction de la tâche `task_id`.
pub fn latest_for_task(conn: &Connection, task_id: &str) -> Result<Option<Extraction>, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM extractions WHERE task_id = ?1
         ORDER BY created_at DESC, rowid DESC LIMIT 1"
    );
    Ok(conn.query_row(&sql, [task_id], read).optional()?)
}

/// Dernière extraction de l'entrée de la bibliothèque `history_id`.
pub fn latest_for_history(
    conn: &Connection,
    history_id: &str,
) -> Result<Option<Extraction>, StoreError> {
    // Une extraction par une règle (SPEC §7.28, lot 3) se fait avant la fin de la tâche,
    // donc avant son entrée : elle se retrouve par la tâche de l'entrée.
    let sql = format!(
        "SELECT {COLUMNS} FROM extractions
         WHERE history_id = ?1
            OR (history_id IS NULL
                AND task_id = (SELECT task_id FROM history WHERE id = ?1))
         ORDER BY created_at DESC, rowid DESC LIMIT 1"
    );
    Ok(conn.query_row(&sql, [history_id], read).optional()?)
}

/// Dernière extraction par une règle de l'archive d'une tâche (`file_index` : fichier d'un
/// torrent), reprise par une relance de sa fin (SPEC §7.28, lot 3).
pub fn latest_by_rule(
    conn: &Connection,
    task_id: &str,
    file_index: Option<u32>,
) -> Result<Option<Extraction>, StoreError> {
    let sql = format!(
        "SELECT {COLUMNS} FROM extractions
         WHERE task_id = ?1 AND file_index IS ?2 AND origin = 'rule'
         ORDER BY created_at DESC, rowid DESC LIMIT 1"
    );
    Ok(conn
        .query_row(&sql, params![task_id, file_index.map(i64::from)], read)
        .optional()?)
}

/// Note dans le résultat d'une extraction finie ce qu'a donné la mise à la corbeille de son
/// archive (SPEC §7.28, lot 3) : `trashed`, le message d'un échec (`trashError`), et la
/// raison d'une archive gardée exprès (`trashKept`, que `trashError` dit aussi en clair).
pub fn set_trash(conn: &Connection, id: &str, outcome: &Outcome) -> Result<(), StoreError> {
    let (trashed, error, kept) = match outcome {
        Outcome::Trashed => ("true", None, None),
        Outcome::Failed(e) => ("false", Some(e.clone()), None),
        Outcome::Kept(kept) => ("false", Some(kept.to_string()), Some(kept.as_str())),
    };
    conn.execute(
        "UPDATE extractions
            SET report = json_set(COALESCE(report, '{}'), '$.trashed', json(?2),
                                  '$.trashError', ?3, '$.trashKept', ?4)
          WHERE id = ?1",
        params![id, trashed, error, kept],
    )?;
    Ok(())
}

/// L'archive de cette extraction est-elle déjà allée à la corbeille ?
pub fn trashed(row: &Extraction) -> bool {
    row.report
        .as_ref()
        .and_then(|r| r.get("trashed"))
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

/// Passe à `running` : le dossier temporaire va être créé.
pub fn set_running(conn: &Connection, id: &str) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE extractions SET state = 'running' WHERE id = ?1 AND state = 'queued'",
        [id],
    )?;
    Ok(())
}

/// Passe à `committing` : nom final (déjà réservé au nom de l'extraction), résultat.
pub fn set_committing(
    conn: &Connection,
    id: &str,
    dest_name: &str,
    is_file: bool,
    done_bytes: u64,
    report: &serde_json::Value,
) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE extractions SET state = 'committing', dest_name = ?2, is_file = ?3,
                done_bytes = ?4, report = ?5
         WHERE id = ?1 AND state = 'running'",
        params![
            id,
            dest_name,
            i64::from(is_file),
            as_sql_int(Some(done_bytes)),
            report.to_string(),
        ],
    )?;
    Ok(())
}

/// Archive dans un document (lot 5) : passe à `committing` pour la copie dans
/// l'arborescence, avec le résultat de l'extraction ; noté avant de toucher à
/// l'arborescence.
pub fn set_copying(
    conn: &Connection,
    id: &str,
    is_file: bool,
    done_bytes: u64,
    report: &serde_json::Value,
) -> Result<(), StoreError> {
    let changed = conn.execute(
        "UPDATE extractions SET state = 'committing', is_file = ?2, done_bytes = ?3, report = ?4
         WHERE id = ?1 AND state = 'running' AND dest_tree IS NOT NULL",
        params![
            id,
            i64::from(is_file),
            as_sql_int(Some(done_bytes)),
            report.to_string(),
        ],
    )?;
    if changed == 0 {
        return Err(StoreError::BadValue(format!(
            "extraction {id} : pas de copie à commencer"
        )));
    }
    Ok(())
}

/// Archive dans un document (lot 5) : nom final `dest_name` noté avant le renommage du
/// dossier caché copié ; après un arrêt, ce nom présent et le dossier caché absent disent
/// le renommage fait.
pub fn set_dest_name(conn: &Connection, id: &str, dest_name: &str) -> Result<(), StoreError> {
    let changed = conn.execute(
        "UPDATE extractions SET dest_name = ?2
         WHERE id = ?1 AND state = 'committing' AND dest_tree IS NOT NULL",
        params![id, dest_name],
    )?;
    if changed == 0 {
        return Err(StoreError::BadValue(format!(
            "extraction {id} : pas de copie en cours"
        )));
    }
    Ok(())
}

/// Archive dans un document (lot 5) : le dossier caché copié a pris son nom `dest_name`, à
/// l'adresse `result_uri`.
pub fn set_named(
    conn: &Connection,
    id: &str,
    dest_name: &str,
    result_uri: &str,
) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE extractions SET dest_name = ?2, result_uri = ?3
         WHERE id = ?1 AND state = 'committing'",
        params![id, dest_name, result_uri],
    )?;
    Ok(())
}

/// Termine une extraction dans l'état `state` (final), avec son échec s'il y en a un, dans
/// une transaction qui efface ses réservations de noms et les extractions finies plus
/// anciennes de la même archive.
pub fn finish(
    conn: &mut Connection,
    id: &str,
    state: ExtractState,
    done_bytes: Option<u64>,
    error: Option<&ExtractFailure>,
) -> Result<(), StoreError> {
    debug_assert!(state.is_final());
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute(
        "UPDATE extractions SET state = ?2, done_bytes = COALESCE(?3, done_bytes),
                error_code = ?4, error_cause = ?5, error_message = ?6, finished_at = ?7
         WHERE id = ?1",
        params![
            id,
            state.as_sql(),
            as_sql_int(done_bytes),
            error.map(|e| e.code.as_str()),
            error.and_then(|e| e.cause.as_deref()),
            error.map(|e| e.message.as_str()),
            now_ms(),
        ],
    )?;
    super::claims::release(&tx, id)?;
    // Seule la dernière extraction finie d'une même archive (tâche et fichier, ou entrée de
    // la bibliothèque) reste.
    tx.execute(
        "DELETE FROM extractions
         WHERE id <> ?1
           AND state NOT IN ('queued', 'running', 'committing')
           AND EXISTS (SELECT 1 FROM extractions e WHERE e.id = ?1
                       AND ((e.task_id IS NOT NULL AND extractions.task_id = e.task_id
                             AND extractions.file_index IS e.file_index)
                         OR (e.history_id IS NOT NULL
                             AND extractions.history_id = e.history_id)))",
        [id],
    )?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::open_in_memory;

    fn new<'a>(id: &'a str, task: Option<&'a str>) -> NewExtraction<'a> {
        NewExtraction {
            id,
            task_id: task,
            history_id: Some("h1"),
            file_index: None,
            archive: "/dl/photos.zip",
            dest_dir: "/dl",
            staging: ".auro-extract-x",
            by_rule: false,
            confirm: false,
            total_bytes: Some(10),
            dest_tree: None,
            archive_name: None,
        }
    }

    /// Une extraction passe par ses étapes ; sa fin efface ses réservations et les
    /// extractions finies plus anciennes de la même archive.
    #[test]
    fn an_extraction_goes_through_its_steps_and_only_the_last_is_kept() {
        let mut conn = open_in_memory().unwrap();
        insert(&conn, &new("e1", Some("t1"))).unwrap();
        finish(
            &mut conn,
            "e1",
            ExtractState::Failed,
            None,
            Some(&ExtractFailure {
                code: "EXTRACT_FAILED".into(),
                cause: Some("damaged".into()),
                message: "CRC différent".into(),
            }),
        )
        .unwrap();
        let e1 = get(&conn, "e1").unwrap().unwrap();
        assert_eq!(e1.state, ExtractState::Failed);
        assert_eq!(e1.error.as_ref().unwrap().cause.as_deref(), Some("damaged"));
        assert_eq!(e1.archive_name(), "photos.zip");

        insert(&conn, &new("e2", Some("t1"))).unwrap();
        let other = NewExtraction {
            history_id: None,
            ..new("autre", Some("t2"))
        };
        insert(&conn, &other).unwrap();
        set_running(&conn, "e2").unwrap();
        assert_eq!(unfinished(&conn).unwrap().len(), 2);
        crate::store::claims::insert(
            &conn,
            "/dl",
            "photos",
            crate::store::claims::ClaimKind::Dir,
            "e2",
        )
        .unwrap();
        let report = serde_json::json!({ "files": 2 });
        set_committing(&conn, "e2", "photos", false, 10, &report).unwrap();
        let e2 = get(&conn, "e2").unwrap().unwrap();
        assert_eq!(e2.state, ExtractState::Committing);
        assert_eq!(
            e2.result_path().unwrap(),
            std::path::Path::new("/dl/photos")
        );
        finish(&mut conn, "e2", ExtractState::Done, None, None).unwrap();

        assert!(crate::store::claims::all(&conn).unwrap().is_empty());
        assert!(
            get(&conn, "e1").unwrap().is_none(),
            "plus ancienne : oubliée"
        );
        let last = latest_for_task(&conn, "t1").unwrap().unwrap();
        assert_eq!(last.id, "e2");
        assert_eq!(last.done_bytes, 10);
        assert_eq!(last.report, Some(report));
        assert!(last.finished_at.is_some());
        // L'autre tâche garde la sienne, en attente.
        assert_eq!(unfinished(&conn).unwrap()[0].id, "autre");
        assert_eq!(latest_for_history(&conn, "h1").unwrap().unwrap().id, "e2");
    }
}
