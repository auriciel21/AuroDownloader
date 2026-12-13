//! Destination document d'une tâche (SPEC §7.5 bis, Android, migration 30).
//!
//! La ligne `task_exports` d'une tâche est le journal de sa copie : `document_uri` y est
//! écrit avant la première écriture dans le document, et la copie faite (`done`)
//! s'enregistre dans la transaction qui termine la tâche ([`finish`]). Le fichier du dossier
//! d'attente n'est effacé qu'ensuite : à tout instant, la tâche désigne un fichier complet.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use super::StoreError;

/// Longueur d'un nom lisible (`destLabel`), en caractères, au plus.
pub const MAX_LABEL: usize = 200;

/// Longueur d'une adresse d'arbre (`destTree`), en octets, au plus.
pub const MAX_TREE_URI: usize = 4096;

/// Étape de la copie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportState {
    /// Téléchargement en cours, ou copie à refaire.
    Waiting,
    /// Copie en cours ; un `document_uri` désigne un document partiel.
    Copying,
    /// Copie faite, tâche terminée.
    Done,
}

impl ExportState {
    pub fn as_sql(self) -> &'static str {
        match self {
            ExportState::Waiting => "waiting",
            ExportState::Copying => "copying",
            ExportState::Done => "done",
        }
    }

    fn from_sql(text: &str) -> Option<Self> {
        Some(match text {
            "waiting" => ExportState::Waiting,
            "copying" => ExportState::Copying,
            "done" => ExportState::Done,
            _ => return None,
        })
    }
}

/// La destination document d'une tâche, et l'état de sa copie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Export {
    /// Adresse `content://` de l'arbre choisi.
    pub tree_uri: String,
    /// Nom lisible de l'emplacement (« Carte SD › Musique »).
    pub label: String,
    pub state: ExportState,
    /// Document créé par l'hôte : partiel pendant la copie, complet une fois `done`.
    pub document_uri: Option<String>,
    /// Nom réel du document (le fournisseur ajoute « (1) » si le nom est pris).
    pub display_name: Option<String>,
    /// Octets copiés.
    pub done_bytes: u64,
}

/// Lit la colonne de `TASK_COLUMNS` (`store::tasks`) qui porte la destination document : un
/// tableau JSON, ou `NULL` sans destination document.
pub(crate) fn from_task_column(
    task_id: &str,
    json: Option<&str>,
) -> Result<Option<Export>, StoreError> {
    let Some(json) = json else {
        return Ok(None);
    };
    let bad = || StoreError::BadValue(format!("tâche {task_id} : destination document illisible"));
    type Raw = (String, String, String, Option<String>, Option<String>, i64);
    let (tree_uri, label, state, document_uri, display_name, done_bytes): Raw =
        serde_json::from_str(json).map_err(|_| bad())?;
    Ok(Some(Export {
        tree_uri,
        label,
        state: ExportState::from_sql(&state).ok_or_else(bad)?,
        document_uri,
        display_name,
        done_bytes: u64::try_from(done_bytes).map_err(|_| bad())?,
    }))
}

/// Enregistre la destination document d'une tâche qu'on crée, dans la transaction qui la
/// crée.
pub fn insert(
    conn: &Connection,
    task_id: &str,
    tree_uri: &str,
    label: &str,
) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO task_exports (task_id, tree_uri, label) VALUES (?1, ?2, ?3)",
        params![task_id, tree_uri, label],
    )?;
    Ok(())
}

/// Destination document d'une tâche.
pub fn load(conn: &Connection, task_id: &str) -> Result<Option<Export>, StoreError> {
    let json: Option<String> = conn
        .query_row(
            "SELECT json_array(tree_uri, label, state, document_uri, display_name, done_bytes)
             FROM task_exports WHERE task_id = ?1",
            [task_id],
            |r| r.get(0),
        )
        .optional()?;
    from_task_column(task_id, json.as_deref())
}

/// La tâche a une copie à faire : une destination document pas encore copiée.
pub fn pending(conn: &Connection, task_id: &str) -> Result<bool, StoreError> {
    Ok(load(conn, task_id)?.is_some_and(|e| e.state != ExportState::Done))
}

fn changed_one(changed: usize, task_id: &str, what: &str) -> Result<(), StoreError> {
    if changed == 1 {
        Ok(())
    } else {
        Err(StoreError::BadValue(format!(
            "tâche {task_id} : {what} impossible dans l'état de sa copie"
        )))
    }
}

/// Début d'une copie : `waiting` vers `copying`, sans document.
pub fn begin(conn: &Connection, task_id: &str) -> Result<(), StoreError> {
    let changed = conn.execute(
        "UPDATE task_exports SET state = 'copying', document_uri = NULL, display_name = NULL,
           done_bytes = 0
         WHERE task_id = ?1 AND state = 'waiting'",
        [task_id],
    )?;
    changed_one(changed, task_id, "début de la copie")
}

/// Le document créé par l'hôte, noté avant la première écriture.
pub fn set_document(
    conn: &Connection,
    task_id: &str,
    document_uri: &str,
    display_name: &str,
) -> Result<(), StoreError> {
    let changed = conn.execute(
        "UPDATE task_exports SET document_uri = ?2, display_name = ?3
         WHERE task_id = ?1 AND state = 'copying' AND document_uri IS NULL",
        params![task_id, document_uri, display_name],
    )?;
    changed_one(changed, task_id, "document de la copie")
}

/// Octets copiés (indication pour l'affichage).
pub fn set_done_bytes(conn: &Connection, task_id: &str, done: u64) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE task_exports SET done_bytes = ?2 WHERE task_id = ?1 AND state = 'copying'",
        params![task_id, super::to_i64(done, "octets copiés")?],
    )?;
    Ok(())
}

/// Copie à refaire : le document partiel est effacé (ou n'a jamais été créé).
pub fn reset(conn: &Connection, task_id: &str) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE task_exports SET state = 'waiting', document_uri = NULL, display_name = NULL,
           done_bytes = 0
         WHERE task_id = ?1 AND state <> 'done'",
        [task_id],
    )?;
    Ok(())
}

/// Copie faite : la ligne passe à `done` et la tâche à `completed`, dans une transaction ;
/// l'historique garde l'adresse du document (SPEC §7.5 bis).
pub fn finish(conn: &mut Connection, task_id: &str, total: u64) -> Result<String, StoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let document_uri: Option<String> = tx
        .query_row(
            "SELECT document_uri FROM task_exports WHERE task_id = ?1 AND state = 'copying'",
            [task_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    let Some(document_uri) = document_uri else {
        return Err(StoreError::BadValue(format!(
            "tâche {task_id} : fin d'une copie sans document"
        )));
    };
    tx.execute(
        "UPDATE task_exports SET state = 'done', done_bytes = ?2 WHERE task_id = ?1",
        params![task_id, super::to_i64(total, "octets copiés")?],
    )?;
    super::tasks::complete_task_in(&tx, task_id, &document_uri, total)?;
    tx.commit()?;
    Ok(document_uri)
}

/// Les tâches dont la copie est faite : leur fichier d'attente, s'il reste, est à effacer
/// (arrêt entre la fin enregistrée et l'effacement).
pub fn done_tasks(conn: &Connection) -> Result<Vec<String>, StoreError> {
    let mut stmt = conn.prepare("SELECT task_id FROM task_exports WHERE state = 'done'")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tasks::{
        Change, NewTask, TaskState, change_state, create_task, ensure_queue, load_task,
    };

    fn task(conn: &mut Connection) -> String {
        let queue = ensure_queue(conn, "défaut").unwrap();
        let (id, _) = create_task(
            conn,
            &NewTask {
                queue_id: &queue,
                url: "https://exemple.org/a.bin",
                display_name: "a.bin",
                dest_dir: "/attente",
                max_connections: None,
                speed_limit_bps: None,
                idempotency_key: None,
                requested_name: None,
                checksum: None,
                headers: &[],
                parent_id: None,
                public_only: false,
            },
        )
        .unwrap();
        insert(
            conn,
            &id,
            "content://essai/tree/carte",
            "Carte SD › Musique",
        )
        .unwrap();
        id
    }

    #[test]
    fn a_copy_goes_from_waiting_to_done_with_the_task() {
        let mut conn = crate::store::open_in_memory().unwrap();
        let id = task(&mut conn);
        let export = load(&conn, &id).unwrap().unwrap();
        assert_eq!(export.state, ExportState::Waiting);
        assert_eq!(export.label, "Carte SD › Musique");
        assert!(pending(&conn, &id).unwrap());
        // Pas de document avant le début de la copie, ni de fin sans document.
        assert!(set_document(&conn, &id, "content://essai/doc/a", "a.bin").is_err());
        change_state(&mut conn, &id, &Change::to(TaskState::Active)).unwrap();
        change_state(&mut conn, &id, &Change::to(TaskState::PostProcessing)).unwrap();
        begin(&conn, &id).unwrap();
        assert!(begin(&conn, &id).is_err(), "une seule copie à la fois");
        assert!(finish(&mut conn, &id, 10).is_err());
        set_document(&conn, &id, "content://essai/doc/a", "a.bin").unwrap();
        set_done_bytes(&conn, &id, 4).unwrap();
        let copying = load(&conn, &id).unwrap().unwrap();
        assert_eq!(copying.state, ExportState::Copying);
        assert_eq!(copying.done_bytes, 4);
        assert_eq!(finish(&mut conn, &id, 10).unwrap(), "content://essai/doc/a");
        let task = load_task(&conn, &id).unwrap();
        assert_eq!(task.state, TaskState::Completed);
        let export = task.export.unwrap();
        assert_eq!(export.state, ExportState::Done);
        assert_eq!(export.done_bytes, 10);
        assert_eq!(
            export.document_uri.as_deref(),
            Some("content://essai/doc/a")
        );
        assert!(!pending(&conn, &id).unwrap());
        assert_eq!(done_tasks(&conn).unwrap(), vec![id.clone()]);
        // Une copie faite ne se remet pas à refaire.
        reset(&conn, &id).unwrap();
        assert_eq!(load(&conn, &id).unwrap().unwrap().state, ExportState::Done);
    }

    #[test]
    fn a_reset_forgets_the_partial_document() {
        let mut conn = crate::store::open_in_memory().unwrap();
        let id = task(&mut conn);
        begin(&conn, &id).unwrap();
        set_document(&conn, &id, "content://essai/doc/a", "a.bin").unwrap();
        reset(&conn, &id).unwrap();
        let export = load(&conn, &id).unwrap().unwrap();
        assert_eq!(export.state, ExportState::Waiting);
        assert_eq!(export.document_uri, None);
        assert_eq!(export.done_bytes, 0);
    }

    #[test]
    fn the_table_refuses_a_done_copy_without_document() {
        let mut conn = crate::store::open_in_memory().unwrap();
        let id = task(&mut conn);
        assert!(
            conn.execute(
                "UPDATE task_exports SET state = 'done' WHERE task_id = ?1",
                [&id]
            )
            .is_err()
        );
        assert!(
            conn.execute(
                "UPDATE task_exports SET document_uri = 'content://x' WHERE task_id = ?1",
                [&id]
            )
            .is_err(),
            "pas de document en attente"
        );
    }
}
