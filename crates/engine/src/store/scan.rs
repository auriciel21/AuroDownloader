//! Réglages et verdicts de l'analyse antivirus (SPEC §7.26, migration 34).

use std::path::{Component, Path};

use rusqlite::{Connection, OptionalExtension as _, params};
use serde_json::{Value, json};

use super::StoreError;
use super::settings::{get, set};
use crate::scan::{Antivirus, Settings, Verdict};

pub const ENABLED: &str = "scan.enabled";
pub const ANTIVIRUS: &str = "scan.antivirus";
pub const PROGRAM: &str = "scan.program";
pub const ARGS: &str = "scan.args";
pub const TIMEOUT: &str = "scan.timeoutSeconds";
/// Référence au coffre de la clé d'API VirusTotal (jamais la clé).
pub const VIRUSTOTAL_KEY: &str = "scan.virustotalKey";

/// Référence au coffre de la clé VirusTotal, s'il y en a une.
pub fn virustotal_ref(conn: &Connection) -> Result<Option<String>, StoreError> {
    Ok(match get(conn, VIRUSTOTAL_KEY)? {
        Some(Value::String(id)) => Some(id),
        _ => None,
    })
}

/// Enregistre (ou retire, `None`) la référence de la clé VirusTotal ; le secret est déjà
/// au coffre.
pub fn set_virustotal_ref(conn: &Connection, id: Option<&str>) -> Result<(), StoreError> {
    set(conn, VIRUSTOTAL_KEY, &id.map_or(Value::Null, Value::from))?;
    Ok(())
}

/// Réglages enregistrés ; ceux par défaut s'il n'y en a pas (analyse désactivée).
pub fn settings(conn: &Connection) -> Result<Settings, StoreError> {
    let mut out = Settings::default();
    if let Some(Value::Bool(on)) = get(conn, ENABLED)? {
        out.enabled = on;
    }
    if let Some(Value::String(name)) = get(conn, ANTIVIRUS)? {
        out.antivirus = Some(
            Antivirus::parse(&name)
                .ok_or_else(|| StoreError::BadValue(format!("réglage {ANTIVIRUS} : {name}")))?,
        );
    }
    if let Some(Value::String(program)) = get(conn, PROGRAM)? {
        out.program = Some(program);
    }
    if let Some(Value::Array(args)) = get(conn, ARGS)? {
        out.args = args
            .iter()
            .filter_map(|a| a.as_str().map(str::to_owned))
            .collect();
    }
    if let Some(timeout) = get(conn, TIMEOUT)?.and_then(|v| v.as_u64()) {
        out.timeout_s = u32::try_from(timeout)
            .map_err(|_| StoreError::BadValue(format!("réglage {TIMEOUT} : {timeout}")))?;
    }
    Ok(out)
}

/// Enregistre des réglages déjà vérifiés (`Settings::check`).
pub fn set_settings(conn: &Connection, s: &Settings) -> Result<(), StoreError> {
    let tx = conn.unchecked_transaction()?;
    set(&tx, ENABLED, &Value::from(s.enabled))?;
    set(
        &tx,
        ANTIVIRUS,
        &s.antivirus.map_or(Value::Null, |a| Value::from(a.as_str())),
    )?;
    set(
        &tx,
        PROGRAM,
        &s.program.clone().map_or(Value::Null, Value::from),
    )?;
    set(&tx, ARGS, &Value::from(s.args.clone()))?;
    set(&tx, TIMEOUT, &Value::from(s.timeout_s))?;
    tx.commit()?;
    Ok(())
}

/// Verdict gardé d'une tâche ou d'une entrée de la bibliothèque.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanView {
    /// `pending` (tâche seulement), `clean`, `suspect` ou `error`.
    pub state: String,
    pub detail: Option<String>,
    pub at: Option<i64>,
    pub antivirus: Option<String>,
}

impl ScanView {
    pub fn to_json(&self) -> Value {
        json!({
            "state": self.state,
            "detail": self.detail,
            "at": self.at,
            "antivirus": self.antivirus,
        })
    }

    /// Lu d'une colonne `json_array(scan_state, scan_detail, scan_at, scan_antivirus)`,
    /// `NULL` sans analyse.
    pub fn from_column(column: Option<&str>) -> Result<Option<ScanView>, StoreError> {
        let Some(text) = column else {
            return Ok(None);
        };
        let bad = || StoreError::BadValue(format!("analyse antivirus : {text}"));
        let parts: (String, Option<String>, Option<i64>, Option<String>) =
            serde_json::from_str(text).map_err(|_| bad())?;
        Ok(Some(ScanView {
            state: parts.0,
            detail: parts.1,
            at: parts.2,
            antivirus: parts.3,
        }))
    }
}

/// Colonne SQL du verdict d'une ligne (`tasks` ou `history`), pour [`ScanView::from_column`].
pub const COLUMN: &str = "CASE WHEN scan_state IS NULL THEN NULL \
     ELSE json_array(scan_state, scan_detail, scan_at, scan_antivirus) END";

/// Verdict d'une tâche.
pub fn task_scan(conn: &Connection, task_id: &str) -> Result<Option<ScanView>, StoreError> {
    let column: Option<String> = conn
        .query_row(
            &format!("SELECT {COLUMN} FROM tasks WHERE id = ?1"),
            [task_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    ScanView::from_column(column.as_deref())
}

/// Le chemin `path` est-il un fichier jugé suspect, ou dans le dossier suspect d'un torrent
/// ou d'une extraction (SPEC §7.26 : le bureau n'ouvre jamais un fichier
/// suspect) ? Tâches (internes comprises)
/// et entrées de la bibliothèque ; sous Windows, sans tenir compte de la casse. Le verdict
/// le plus récent l'emporte (un fichier retéléchargé puis jugé sain n'est plus suspect) ;
/// à égalité, suspect.
pub fn path_is_suspect(conn: &Connection, path: &Path) -> Result<bool, StoreError> {
    let wanted = path_parts(path);
    if wanted.is_empty() {
        return Ok(false);
    }
    // (heure du verdict, suspect) du plus récent qui couvre le chemin.
    let mut latest: Option<(i64, bool)> = None;
    let mut consider = |covering: &Path, at: Option<i64>, state: &str| {
        if !wanted.starts_with(&path_parts(covering)) {
            return;
        }
        let candidate = (at.unwrap_or(0), state == "suspect");
        if latest.is_none_or(|l| candidate > l) {
            latest = Some(candidate);
        }
    };
    let mut tasks = conn.prepare(
        "SELECT dest_dir, file_name, scan_at, scan_state FROM tasks
          WHERE scan_state IN ('clean', 'suspect', 'error') AND file_name IS NOT NULL",
    )?;
    let mut rows = tasks.query([])?;
    while let Some(row) = rows.next()? {
        let (dir, name): (String, String) = (row.get(0)?, row.get(1)?);
        let state: String = row.get(3)?;
        consider(&Path::new(&dir).join(name), row.get(2)?, &state);
    }
    // Résultat de l'extraction par une règle (SPEC §7.28, lot 3) : il porte le verdict de
    // sa tâche (archive, puis résultat analysé), même hors du dossier d'un torrent.
    let mut extracted = conn.prepare(
        "SELECT e.dest_dir, e.dest_name, t.scan_at, t.scan_state
           FROM extractions e JOIN tasks t ON t.id = e.task_id
          WHERE e.origin = 'rule' AND e.state = 'done' AND e.dest_name IS NOT NULL
            AND t.scan_state IN ('clean', 'suspect', 'error')",
    )?;
    let mut rows = extracted.query([])?;
    while let Some(row) = rows.next()? {
        let (dir, name): (String, String) = (row.get(0)?, row.get(1)?);
        let state: String = row.get(3)?;
        consider(&Path::new(&dir).join(name), row.get(2)?, &state);
    }
    // Extraction à la demande d'une archive jugée suspecte (audit de la phase 10, Q8) : son
    // résultat l'est aussi. Un verdict sain de l'archive ne dit rien de ce dossier, qui n'a
    // pas été analysé lui-même.
    for table in ["tasks", "history"] {
        let id = if table == "tasks" {
            "task_id"
        } else {
            "history_id"
        };
        let mut extracted = conn.prepare(&format!(
            "SELECT e.dest_dir, e.dest_name, v.scan_at
               FROM extractions e JOIN {table} v ON v.id = e.{id}
              WHERE e.origin = 'manual' AND e.state = 'done' AND e.dest_name IS NOT NULL
                AND v.scan_state = 'suspect'"
        ))?;
        let mut rows = extracted.query([])?;
        while let Some(row) = rows.next()? {
            let (dir, name): (String, String) = (row.get(0)?, row.get(1)?);
            consider(&Path::new(&dir).join(name), row.get(2)?, "suspect");
        }
    }
    let mut history = conn.prepare(
        "SELECT final_path, scan_at, scan_state FROM history
          WHERE scan_state IN ('clean', 'suspect', 'error') AND final_path IS NOT NULL",
    )?;
    let mut rows = history.query([])?;
    while let Some(row) = rows.next()? {
        let path: String = row.get(0)?;
        let state: String = row.get(2)?;
        consider(Path::new(&path), row.get(1)?, &state);
    }
    Ok(latest.is_some_and(|(_, suspect)| suspect))
}

/// Les parties d'un chemin, sans `.` ; en minuscules sous Windows.
fn path_parts(path: &Path) -> Vec<String> {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .map(|c| {
            let part = c.as_os_str().to_string_lossy();
            if cfg!(windows) {
                part.to_lowercase()
            } else {
                part.into_owned()
            }
        })
        .collect()
}

/// Verdicts des tâches internes d'une tâche (fichiers cochés d'une copie de site), par
/// identifiant.
pub fn children_scans(
    conn: &Connection,
    task_id: &str,
) -> Result<std::collections::HashMap<String, ScanView>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT id, {COLUMN} FROM tasks WHERE parent_id = ?1 AND scan_state IS NOT NULL"
    ))?;
    let rows = stmt
        .query_map([task_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut out = std::collections::HashMap::new();
    for (id, column) in rows {
        if let Some(view) = ScanView::from_column(column.as_deref())? {
            out.insert(id, view);
        }
    }
    Ok(out)
}

/// L'analyse de chaque fichier fini concerne-t-elle cette tâche ? Réglage actif, et ni une
/// copie de site, ni une tâche interne (flux d'une vidéo, fichiers cochés d'un site).
pub fn wanted(conn: &Connection, task_id: &str) -> Result<bool, StoreError> {
    if !settings(conn)?.active() {
        return Ok(false);
    }
    Ok(conn
        .query_row(
            "SELECT 1 FROM tasks WHERE id = ?1 AND kind <> 'site' AND parent_id IS NULL",
            [task_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// Analyse à faire pour cette fin : voulue, et pas encore de verdict (ou en cours, arrêtée
/// avec le moteur).
pub fn due(conn: &Connection, task_id: &str) -> Result<bool, StoreError> {
    if !wanted(conn, task_id)? {
        return Ok(false);
    }
    Ok(task_scan(conn, task_id)?.is_none_or(|v| v.state == "pending"))
}

/// Analyse à faire pour un fichier coché d'une copie de site, à sa fin (SPEC §7.26) :
/// réglage actif, tâche interne d'une copie de site, pas encore de verdict (ou `pending`).
pub fn site_file_due(conn: &Connection, task_id: &str) -> Result<bool, StoreError> {
    if !settings(conn)?.active() {
        return Ok(false);
    }
    let child = conn
        .query_row(
            "SELECT 1 FROM tasks c JOIN tasks p ON p.id = c.parent_id
             WHERE c.id = ?1 AND p.kind = 'site'",
            [task_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    Ok(child && task_scan(conn, task_id)?.is_none_or(|v| v.state == "pending"))
}

/// Analyse commencée : `pending`, verdict d'avant effacé.
pub fn mark_pending(
    conn: &Connection,
    task_id: &str,
    antivirus: Antivirus,
) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE tasks SET scan_state = 'pending', scan_detail = NULL, scan_at = NULL,
                          scan_antivirus = ?2
         WHERE id = ?1",
        params![task_id, antivirus.as_str()],
    )?;
    Ok(())
}

/// Enregistre le verdict d'une tâche, et de ses entrées de la bibliothèque (une fin
/// d'avant, pour « Analyser » sur une tâche terminée).
pub fn save_task(
    conn: &Connection,
    task_id: &str,
    verdict: &Verdict,
    antivirus: Antivirus,
    at: i64,
) -> Result<(), StoreError> {
    let tx = conn.unchecked_transaction()?;
    let values = params![
        task_id,
        verdict.state(),
        verdict.detail(),
        at,
        antivirus.as_str()
    ];
    tx.execute(
        "UPDATE tasks SET scan_state = ?2, scan_detail = ?3, scan_at = ?4, scan_antivirus = ?5
         WHERE id = ?1",
        values,
    )?;
    tx.execute(
        "UPDATE history SET scan_state = ?2, scan_detail = ?3, scan_at = ?4, scan_antivirus = ?5
         WHERE task_id = ?1 AND final_state = 'completed'",
        values,
    )?;
    tx.commit()?;
    Ok(())
}

/// Enregistre le verdict d'une entrée de la bibliothèque (« Analyser » depuis la
/// bibliothèque), et de sa tâche si elle est encore là et terminée sur ce fichier.
pub fn save_history(
    conn: &Connection,
    history_id: &str,
    verdict: &Verdict,
    antivirus: Antivirus,
    at: i64,
) -> Result<(), StoreError> {
    let tx = conn.unchecked_transaction()?;
    let values = params![
        history_id,
        verdict.state(),
        verdict.detail(),
        at,
        antivirus.as_str()
    ];
    tx.execute(
        "UPDATE history SET scan_state = ?2, scan_detail = ?3, scan_at = ?4, scan_antivirus = ?5
         WHERE id = ?1",
        values,
    )?;
    tx.execute(
        "UPDATE tasks SET scan_state = ?2, scan_detail = ?3, scan_at = ?4, scan_antivirus = ?5
         WHERE state = 'completed'
           AND id = (SELECT task_id FROM history WHERE id = ?1)
           AND (SELECT final_path FROM history WHERE id = ?1) IS NOT NULL",
        values,
    )?;
    tx.commit()?;
    Ok(())
}

/// La tâche existe-t-elle encore ?
pub fn task_exists(conn: &Connection, task_id: &str) -> Result<bool, StoreError> {
    Ok(conn
        .query_row("SELECT 1 FROM tasks WHERE id = ?1", [task_id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Le dernier verdict d'une tâche dit-il « suspect » ?
pub fn is_suspect(conn: &Connection, task_id: &str) -> Result<bool, StoreError> {
    Ok(task_scan(conn, task_id)?.is_some_and(|v| v.state == "suspect"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::open_in_memory;

    #[test]
    fn settings_round_trip() {
        let conn = open_in_memory().unwrap();
        assert_eq!(settings(&conn).unwrap(), Settings::default());
        let s = Settings {
            enabled: true,
            antivirus: Some(Antivirus::ClamAv),
            program: None,
            args: vec!["--x".into()],
            timeout_s: 120,
        };
        set_settings(&conn, &s).unwrap();
        assert_eq!(settings(&conn).unwrap(), s);
        set_settings(&conn, &Settings::default()).unwrap();
        assert_eq!(settings(&conn).unwrap(), Settings::default());
    }

    #[test]
    fn view_from_column() {
        assert_eq!(ScanView::from_column(None).unwrap(), None);
        let v = ScanView::from_column(Some(r#"["suspect","Eicar",5,"clamav"]"#))
            .unwrap()
            .unwrap();
        assert_eq!(v.state, "suspect");
        assert_eq!(v.detail.as_deref(), Some("Eicar"));
        assert_eq!(v.to_json()["antivirus"], "clamav");
        assert!(ScanView::from_column(Some("[1]")).is_err());
    }
}
