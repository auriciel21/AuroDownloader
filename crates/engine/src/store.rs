//! État durable du moteur : base SQLite unique, dont le moteur est le seul écrivain (SPEC §5).
//!
//! Ce module ouvre la base avec les réglages de la SPEC §5.1 (mode WAL, clés étrangères,
//! `synchronous = NORMAL`) et applique les migrations numérotées (SPEC §5.6, règle 5) :
//! dans l'ordre, chacune dans sa propre transaction, après une copie de la base si elle
//! existe déjà dans une version plus ancienne. Une base plus récente que le moteur
//! empêche le démarrage au lieu d'être modifiée.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};

use crate::segmenter::CoverageError;

pub mod claims;
pub mod contents;
pub mod exports;
pub mod extractions;
pub mod headers;
pub mod history;
pub mod host_keys;
pub mod lock;
pub mod logins;
pub mod media;
pub mod moves;
pub mod notify;
pub mod pieces;
pub mod plugins;
pub mod projects;
pub mod remote;
pub mod rules;
pub mod scan;
pub mod schedules;
pub mod segments;
pub mod settings;
pub mod site;
pub mod sources;
pub mod tasks;
pub mod tidy;
pub mod torrents;
pub mod url_passwords;

/// Reconstruction d'une table par une migration ([`Migration::rebuild`]).
pub type Rebuild = fn(&rusqlite::Transaction<'_>) -> Result<(), StoreError>;

/// Une étape de migration du schéma.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    /// Numéro de version : entiers consécutifs à partir de 1.
    pub version: i64,
    /// Nom court, pour les messages et les journaux.
    pub name: &'static str,
    /// Script SQL appliqué dans une transaction.
    pub sql: &'static str,
    /// Table refaite avant le script, dans la même transaction, clés étrangères coupées
    /// (procédure en 12 étapes de SQLite) : seulement quand une contrainte doit changer,
    /// ce que `ALTER TABLE` ne sait pas faire. `PRAGMA foreign_key_check` doit être vide
    /// avant la validation.
    pub rebuild: Option<Rebuild>,
}

/// Attente maximale d'une écriture bloquée par celle d'une autre connexion.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Toutes les migrations connues de ce moteur, dans l'ordre.
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "initial",
        sql: include_str!("../migrations/0001_initial.sql"),
        rebuild: None,
    },
    Migration {
        version: 2,
        name: "idempotency_key",
        sql: include_str!("../migrations/0002_idempotency_key.sql"),
        rebuild: None,
    },
    Migration {
        version: 3,
        name: "move_and_rename",
        sql: include_str!("../migrations/0003_move_and_rename.sql"),
        rebuild: None,
    },
    Migration {
        version: 4,
        name: "site_logins",
        sql: include_str!("../migrations/0004_site_logins.sql"),
        rebuild: None,
    },
    Migration {
        version: 5,
        name: "checksum_source",
        sql: include_str!("../migrations/0005_checksum_source.sql"),
        rebuild: None,
    },
    Migration {
        version: 6,
        name: "media_streams",
        sql: include_str!("../migrations/0006_media_streams.sql"),
        rebuild: None,
    },
    Migration {
        version: 7,
        name: "media_subtitles",
        sql: include_str!("../migrations/0007_media_subtitles.sql"),
        rebuild: None,
    },
    Migration {
        version: 8,
        name: "remote",
        sql: include_str!("../migrations/0008_remote.sql"),
        rebuild: None,
    },
    Migration {
        version: 9,
        name: "name_claims",
        sql: include_str!("../migrations/0009_name_claims.sql"),
        rebuild: None,
    },
    Migration {
        version: 10,
        name: "plugins",
        sql: include_str!("../migrations/0010_plugins.sql"),
        rebuild: None,
    },
    Migration {
        version: 11,
        name: "rules",
        sql: include_str!("../migrations/0011_rules.sql"),
        rebuild: None,
    },
    Migration {
        version: 12,
        name: "pieces",
        sql: include_str!("../migrations/0012_pieces.sql"),
        rebuild: None,
    },
    Migration {
        version: 13,
        name: "ftp_plain",
        sql: include_str!("../migrations/0013_ftp_plain.sql"),
        rebuild: None,
    },
    Migration {
        version: 14,
        name: "sftp",
        sql: include_str!("../migrations/0014_sftp.sql"),
        rebuild: None,
    },
    Migration {
        version: 15,
        name: "insecure_redirect",
        sql: include_str!("../migrations/0015_insecure_redirect.sql"),
        rebuild: None,
    },
    Migration {
        version: 16,
        name: "media_duration",
        sql: include_str!("../migrations/0016_media_duration.sql"),
        rebuild: None,
    },
    Migration {
        version: 17,
        name: "drop_segments_state_index",
        sql: include_str!("../migrations/0017_drop_segments_state_index.sql"),
        rebuild: None,
    },
    Migration {
        version: 18,
        name: "site",
        sql: include_str!("../migrations/0018_site.sql"),
        rebuild: Some(rebuild_tasks_for_sites),
    },
    Migration {
        version: 19,
        name: "site_ignored",
        sql: include_str!("../migrations/0019_site_ignored.sql"),
        rebuild: None,
    },
    Migration {
        version: 20,
        name: "projects",
        sql: include_str!("../migrations/0020_projects.sql"),
        rebuild: None,
    },
    Migration {
        version: 21,
        name: "site_logins",
        sql: include_str!("../migrations/0021_site_logins.sql"),
        rebuild: None,
    },
    Migration {
        version: 22,
        name: "library",
        sql: include_str!("../migrations/0022_library.sql"),
        rebuild: None,
    },
    Migration {
        version: 23,
        name: "file_sha256",
        sql: include_str!("../migrations/0023_file_sha256.sql"),
        rebuild: None,
    },
    Migration {
        version: 24,
        name: "history_kind",
        sql: include_str!("../migrations/0024_history_kind.sql"),
        rebuild: None,
    },
    Migration {
        version: 25,
        name: "duplicates",
        sql: include_str!("../migrations/0025_duplicates.sql"),
        rebuild: Some(rebuild_tasks_for_duplicates),
    },
    Migration {
        version: 26,
        name: "watch",
        sql: include_str!("../migrations/0026_watch.sql"),
        rebuild: None,
    },
    Migration {
        version: 27,
        name: "feeds",
        sql: include_str!("../migrations/0027_feeds.sql"),
        rebuild: None,
    },
    Migration {
        version: 28,
        name: "media_title",
        sql: include_str!("../migrations/0028_media_title.sql"),
        rebuild: None,
    },
    Migration {
        version: 29,
        name: "media_pieces",
        sql: include_str!("../migrations/0029_media_pieces.sql"),
        rebuild: None,
    },
    Migration {
        version: 30,
        name: "task_exports",
        sql: include_str!("../migrations/0030_task_exports.sql"),
        rebuild: None,
    },
    Migration {
        version: 31,
        name: "active_time",
        sql: include_str!("../migrations/0031_active_time.sql"),
        rebuild: None,
    },
    Migration {
        version: 32,
        name: "feed_videos",
        sql: include_str!("../migrations/0032_feed_videos.sql"),
        rebuild: None,
    },
    Migration {
        version: 33,
        name: "notify_targets",
        sql: include_str!("../migrations/0033_notify_targets.sql"),
        rebuild: None,
    },
    Migration {
        version: 34,
        name: "scan",
        sql: include_str!("../migrations/0034_scan.sql"),
        rebuild: None,
    },
    Migration {
        version: 35,
        name: "project_pause",
        sql: include_str!("../migrations/0035_project_pause.sql"),
        rebuild: None,
    },
    Migration {
        version: 36,
        name: "extractions",
        sql: include_str!("../migrations/0036_extractions.sql"),
        rebuild: None,
    },
    Migration {
        version: 37,
        name: "extraction_documents",
        sql: include_str!("../migrations/0037_extraction_documents.sql"),
        rebuild: None,
    },
    Migration {
        version: 38,
        name: "seed_time",
        sql: include_str!("../migrations/0038_seed_time.sql"),
        rebuild: None,
    },
    Migration {
        version: 39,
        name: "task_page",
        sql: include_str!("../migrations/0039_task_page.sql"),
        rebuild: None,
    },
    Migration {
        version: 40,
        name: "tidy_files",
        sql: include_str!("../migrations/0040_tidy_files.sql"),
        rebuild: None,
    },
    Migration {
        version: 41,
        name: "history_files",
        sql: include_str!("../migrations/0041_history_files.sql"),
        rebuild: None,
    },
];

/// Contrainte de `tasks.kind` avant la migration 18, et après (SPEC §7.18 ter).
const KIND_CHECK_BEFORE: &str = "CHECK (kind IN ('http','ftp','torrent','media'))";
const KIND_CHECK_AFTER: &str = "CHECK (kind IN ('http','ftp','torrent','media','site'))";

/// Contrainte de `tasks.pause_reason` avant la migration 25, et après (F-46, SPEC §7.23).
const PAUSE_CHECK_BEFORE: &str =
    "CHECK (pause_reason IN ('user','schedule','disk_full','network','file_changed'))";
const PAUSE_CHECK_AFTER: &str =
    "CHECK (pause_reason IN ('user','schedule','disk_full','network','file_changed','duplicate'))";

/// Migration 18 : `tasks.kind` reçoit `site`.
fn rebuild_tasks_for_sites(tx: &rusqlite::Transaction<'_>) -> Result<(), StoreError> {
    rebuild_tasks(tx, 18, KIND_CHECK_BEFORE, KIND_CHECK_AFTER)
}

/// Migration 25 : `tasks.pause_reason` reçoit `duplicate`.
fn rebuild_tasks_for_duplicates(tx: &rusqlite::Transaction<'_>) -> Result<(), StoreError> {
    rebuild_tasks(tx, 25, PAUSE_CHECK_BEFORE, PAUSE_CHECK_AFTER)
}

/// Remplace la contrainte `before` de `tasks` par `after`. SQLite ne change pas une
/// contrainte : la table est refaite d'après son propre texte (colonnes ajoutées comprises,
/// dans le même ordre), copiée, l'ancienne effacée, la nouvelle renommée, puis ses index et
/// ses déclencheurs refaits. Les clés étrangères sont coupées par l'appelant : effacer
/// `tasks` n'efface rien des tables qui la référencent.
fn rebuild_tasks(
    tx: &rusqlite::Transaction<'_>,
    version: i64,
    before: &str,
    after: &str,
) -> Result<(), StoreError> {
    let sql: String = tx.query_row(
        "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = 'tasks'",
        [],
        |r| r.get(0),
    )?;
    // Une table déjà refaite (migration 18) porte son nom entre guillemets : SQLite récrit
    // ainsi le texte d'une table renommée.
    let head = ["CREATE TABLE tasks (", "CREATE TABLE \"tasks\" ("]
        .into_iter()
        .find(|head| sql.starts_with(head));
    let Some(head) = head.filter(|_| sql.matches(before).count() == 1) else {
        return Err(StoreError::BadValue(format!(
            "table tasks inattendue : migration {version} impossible"
        )));
    };
    let new_sql = sql
        .replacen(head, "CREATE TABLE tasks_new (", 1)
        .replacen(before, after, 1);
    let mut stmt = tx.prepare(
        "SELECT sql FROM sqlite_schema
         WHERE tbl_name = 'tasks' AND type IN ('index', 'trigger') AND sql IS NOT NULL
         ORDER BY type, name",
    )?;
    let others: Vec<String> = stmt
        .query_map([], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    drop(stmt);
    tx.execute_batch(&new_sql)?;
    tx.execute_batch(
        "INSERT INTO tasks_new SELECT * FROM tasks;
         DROP TABLE tasks;
         ALTER TABLE tasks_new RENAME TO tasks;",
    )?;
    for other in others {
        tx.execute_batch(&other)?;
    }
    Ok(())
}

/// Erreurs du module de stockage.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("erreur SQLite : {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("erreur d'entrée-sortie : {0}")]
    Io(#[from] std::io::Error),

    #[error(
        "la base est en version {found}, plus récente que la version {supported} \
         que ce moteur sait lire ; mettez le moteur à jour"
    )]
    DatabaseTooNew { found: i64, supported: i64 },

    #[error("liste de migrations invalide : la migration {found} suit la version {previous}")]
    BadMigrationOrder { previous: i64, found: i64 },

    #[error("tâche {task_id} introuvable")]
    TaskNotFound { task_id: String },

    #[error("segment {idx} de la tâche {task_id} introuvable")]
    SegmentNotFound { task_id: String, idx: u32 },

    #[error("la tâche {task_id} a déjà des segments")]
    SegmentsAlreadyExist { task_id: String },

    #[error("la tâche {task_id} a {count} segments mais aucune taille connue")]
    SegmentsWithoutSize { task_id: String, count: usize },

    #[error("segments de la tâche {task_id} incohérents : {error}")]
    Coverage {
        task_id: String,
        #[source]
        error: CoverageError,
    },

    #[error("valeur incohérente : {0}")]
    BadValue(String),

    #[error("la tâche {task_id} ne peut pas passer de l'état {from} à l'état {to}")]
    BadTransition {
        task_id: String,
        from: &'static str,
        to: &'static str,
    },

    #[error("la tâche {task_id} n'a aucune source")]
    NoSource { task_id: String },

    #[error("la base est déjà ouverte par un autre moteur (verrou {})", path.display())]
    Locked { path: PathBuf },
}

/// Identifiant d'une ligne : UUID v7 en texte, triable par date de création (SPEC §5.1).
pub fn new_id() -> String {
    uuid::Uuid::now_v7().to_string()
}

/// Ouvre (ou crée) la base du moteur dans `path` et la met à jour.
pub fn open(path: &Path) -> Result<Connection, StoreError> {
    open_with(path, MIGRATIONS)
}

/// Ouvre une base en mémoire, migrée : pratique pour les tests.
pub fn open_in_memory() -> Result<Connection, StoreError> {
    let mut conn = Connection::open_in_memory()?;
    configure(&conn)?;
    migrate(&mut conn, MIGRATIONS)?;
    Ok(conn)
}

/// Comme [`open`], avec une liste de migrations donnée.
pub fn open_with(path: &Path, migrations: &[Migration]) -> Result<Connection, StoreError> {
    validate_order(migrations)?;
    let mut conn = Connection::open(path)?;
    configure(&conn)?;
    ensure_migrations_table(&conn)?;

    let current = current_version(&conn)?;
    let latest = latest_version(migrations);
    if current > latest {
        return Err(StoreError::DatabaseTooNew {
            found: current,
            supported: latest,
        });
    }
    // Une base déjà utilisée (version >= 1) qui va changer de schéma est copiée d'abord.
    if (1..latest).contains(&current) {
        backup_before_upgrade(&conn, path, current)?;
    }

    migrate(&mut conn, migrations)?;
    Ok(conn)
}

/// Réglages de connexion de la SPEC §5.1.
fn configure(conn: &Connection) -> Result<(), StoreError> {
    // WAL est conservé dans le fichier ; pour une base en mémoire SQLite répond « memory », sans erreur.
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    // Chaque tâche en cours a sa connexion : une écriture attend que l'autre finisse,
    // au lieu d'échouer aussitôt (SQLITE_BUSY).
    conn.busy_timeout(BUSY_TIMEOUT)?;
    // Type d'un fichier d'après son nom, comme les règles et la page (SPEC §7.21) : filtre
    // de la bibliothèque (SPEC §7.23).
    conn.create_scalar_function(
        "auro_category",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8
            | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let name: String = ctx.get(0)?;
            Ok(crate::rules::category(&name))
        },
    )?;
    // Texte sans casse ni accents, comme la page : recherche à syntaxe de la bibliothèque
    // (phase 9, SPEC §7.23).
    conn.create_scalar_function(
        "auro_fold",
        1,
        rusqlite::functions::FunctionFlags::SQLITE_UTF8
            | rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let text: Option<String> = ctx.get(0)?;
            Ok(text.map(|t| crate::search::fold(&t)))
        },
    )?;
    Ok(())
}

fn ensure_migrations_table(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version    INTEGER PRIMARY KEY,
            applied_at INTEGER NOT NULL
        );",
    )?;
    Ok(())
}

/// Version actuelle du schéma : 0 pour une base vide.
pub fn current_version(conn: &Connection) -> Result<i64, StoreError> {
    ensure_migrations_table(conn)?;
    let version = conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?;
    Ok(version)
}

fn latest_version(migrations: &[Migration]) -> i64 {
    migrations.last().map_or(0, |m| m.version)
}

/// Les versions doivent être 1, 2, 3… sans trou ni doublon.
fn validate_order(migrations: &[Migration]) -> Result<(), StoreError> {
    let mut previous = 0;
    for m in migrations {
        if m.version != previous + 1 {
            return Err(StoreError::BadMigrationOrder {
                previous,
                found: m.version,
            });
        }
        previous = m.version;
    }
    Ok(())
}

/// Applique les migrations en attente, chacune dans sa transaction. Renvoie la version finale.
pub fn migrate(conn: &mut Connection, migrations: &[Migration]) -> Result<i64, StoreError> {
    validate_order(migrations)?;
    ensure_migrations_table(conn)?;

    let current = current_version(conn)?;
    let latest = latest_version(migrations);
    if current > latest {
        return Err(StoreError::DatabaseTooNew {
            found: current,
            supported: latest,
        });
    }

    for m in migrations.iter().filter(|m| m.version > current) {
        match m.rebuild {
            None => apply(conn, m)?,
            Some(rebuild) => {
                // Sans effet dans une transaction : coupées avant, rétablies après, même
                // en cas d'échec.
                let fk: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
                conn.pragma_update(None, "foreign_keys", "OFF")?;
                let applied = apply_rebuilding(conn, m, rebuild);
                conn.pragma_update(None, "foreign_keys", fk)?;
                applied?;
            }
        }
    }
    Ok(latest)
}

fn apply(conn: &mut Connection, m: &Migration) -> Result<(), StoreError> {
    let tx = conn.transaction()?;
    tx.execute_batch(m.sql)?;
    tx.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
        params![m.version, now_ms()],
    )?;
    tx.commit()?;
    Ok(())
}

/// Une migration qui refait une table (procédure en 12 étapes de SQLite), clés
/// étrangères déjà coupées : aucune ligne ne doit en sortir orpheline.
fn apply_rebuilding(
    conn: &mut Connection,
    m: &Migration,
    rebuild: Rebuild,
) -> Result<(), StoreError> {
    let tx = conn.transaction()?;
    rebuild(&tx)?;
    tx.execute_batch(m.sql)?;
    let broken: i64 = tx.query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
        r.get(0)
    })?;
    if broken > 0 {
        return Err(StoreError::BadValue(format!(
            "migration {} : {broken} lignes sans leur ligne référencée",
            m.version
        )));
    }
    tx.execute(
        "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
        params![m.version, now_ms()],
    )?;
    tx.commit()?;
    Ok(())
}

/// Copie cohérente de la base (même en mode WAL) avant une mise à jour du schéma.
fn backup_before_upgrade(
    conn: &Connection,
    path: &Path,
    from_version: i64,
) -> Result<PathBuf, StoreError> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".bak-v{from_version}"));
    let backup = path.with_file_name(name);

    let backup_str = backup.to_str().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "chemin de sauvegarde non UTF-8",
        )
    })?;
    // VACUUM INTO refuse d'écraser un fichier existant : on retire une ancienne copie.
    if backup.exists() {
        std::fs::remove_file(&backup)?;
    }
    conn.execute("VACUUM INTO ?1", [backup_str])?;
    Ok(backup)
}

/// Millisecondes Unix en UTC (SPEC §5.1).
/// Un entier à enregistrer : SQLite ne connaît que des entiers signés de 64 bits (audit
/// S11 : une seule conversion pour toute la base).
pub(crate) fn to_i64(value: u64, what: &str) -> Result<i64, StoreError> {
    i64::try_from(value)
        .map_err(|_| StoreError::BadValue(format!("{what} {value} trop grand pour la base")))
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const EXPECTED_TABLES: [&str; 33] = [
        "event_log",
        "extractions",
        "feed_items",
        "file_moves",
        "history",
        "history_files",
        "history_tags",
        "media_jobs",
        "media_streams",
        "name_claims",
        "notify_targets",
        "plugins",
        "projects",
        "queues",
        "remote_sessions",
        "remote_tokens",
        "rules",
        "schedules",
        "schema_migrations",
        "segments",
        "settings",
        "site_items",
        "site_jobs",
        "site_logins",
        "sources",
        "ssh_host_keys",
        "task_exports",
        "task_files",
        "task_headers",
        "task_pieces",
        "tasks",
        "tidy_files",
        "torrents",
    ];

    fn table_names(conn: &Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare(
                "SELECT name FROM sqlite_master
                 WHERE type = 'table' AND name NOT LIKE 'sqlite_%'
                 ORDER BY name",
            )
            .unwrap();
        stmt.query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    fn insert_queue(conn: &Connection, id: &str) {
        conn.execute(
            "INSERT INTO queues (id, name, position, created_at) VALUES (?1, ?1, 0, 0)",
            [id],
        )
        .unwrap();
    }

    pub(crate) fn insert_task(
        conn: &Connection,
        id: &str,
        queue: &str,
        state: &str,
    ) -> rusqlite::Result<usize> {
        conn.execute(
            "INSERT INTO tasks (id, queue_id, kind, state, position, display_name, dest_dir,
                                created_at, updated_at)
             VALUES (?1, ?2, 'http', ?3, 0, 'fichier.iso', '/tmp', 0, 0)",
            params![id, queue, state],
        )
    }

    /// Version de la dernière migration connue.
    fn latest() -> i64 {
        MIGRATIONS.last().unwrap().version
    }

    #[test]
    fn migrations_create_the_33_tables_of_the_spec() {
        let conn = open_in_memory().unwrap();
        assert_eq!(table_names(&conn), EXPECTED_TABLES);
        assert_eq!(current_version(&conn).unwrap(), latest());
        // Numérotées sans trou à partir de 1 (SPEC §5.6, règle 5).
        for (i, m) in MIGRATIONS.iter().enumerate() {
            assert_eq!(m.version, i as i64 + 1, "{}", m.name);
        }
    }

    #[test]
    fn migrate_twice_changes_nothing() {
        let mut conn = open_in_memory().unwrap();
        assert_eq!(migrate(&mut conn, MIGRATIONS).unwrap(), latest());
        let rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, latest());
    }

    /// Une base de la version 1 qui a déjà des tâches passe à la clé d'idempotence (0002) :
    /// ses tâches restent, sans clé.
    #[test]
    fn a_version_1_database_gains_the_idempotency_key() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        {
            let mut conn = Connection::open(&path).unwrap();
            migrate(&mut conn, &MIGRATIONS[..1]).unwrap();
            let queue = tasks::ensure_queue(&conn, "default").unwrap();
            insert_task(&conn, "t1", &queue, "queued").unwrap();
        }
        let conn = open(&path).unwrap();
        assert_eq!(current_version(&conn).unwrap(), latest());
        let key: Option<String> = conn
            .query_row(
                "SELECT idempotency_key FROM tasks WHERE id = 't1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(key, None);
        assert!(dir.path().join("auro.db.bak-v1").exists());
    }

    /// Lignes de chaque table qui référence `tasks`, pour la migration 18.
    fn fill_every_table_that_references_tasks(conn: &Connection, queue: &str) {
        insert_task(conn, "t1", queue, "active").unwrap();
        insert_task(conn, "t2", queue, "completed").unwrap();
        conn.execute_batch(
            "UPDATE tasks SET kind = 'media', idempotency_key = 'clé', requested_name = 'n',
                    public_only = 1, insecure_redirect = 1 WHERE id = 't2';
             INSERT INTO tasks (id, queue_id, kind, state, position, display_name, dest_dir,
                                created_at, updated_at, parent_id)
             VALUES ('t3', (SELECT queue_id FROM tasks WHERE id = 't1'), 'http', 'paused', 1,
                     'flux', '/tmp', 0, 0, 't2');
             INSERT INTO sources (id, task_id, url) VALUES ('s1', 't1', 'https://exemple.org/a');
             INSERT INTO segments (task_id, idx, start_offset, end_offset, state, source_id)
             VALUES ('t1', 0, 0, 99, 'pending', 's1');
             INSERT INTO task_headers (task_id, name, value) VALUES ('t1', 'Referer', 'x');
             INSERT INTO task_files (task_id, file_index, path, length) VALUES ('t1', 0, 'a', 1);
             INSERT INTO torrents (task_id, info_hash) VALUES ('t1', 'abc');
             INSERT INTO media_jobs (task_id, page_url, format_selector)
             VALUES ('t2', 'https://exemple.org/v', 'b');
             INSERT INTO media_streams (task_id, position, format_id, protocol, ext, has_video,
                                        has_audio, file_name, child_id)
             VALUES ('t2', 0, 'f', 'https', 'mp4', 1, 1, 'v.mp4', 't3');
             INSERT INTO file_moves (task_id, from_path, to_path, dest_dir, file_name, phase,
                                     started_at)
             VALUES ('t1', '/a', '/b', '/', 'b', 'moving', 0);
             INSERT INTO task_pieces (task_id, algo, length, hashes) VALUES ('t1', 'md5', 1, 'h');",
        )
        .unwrap();
    }

    fn rows_of_every_table(conn: &Connection) -> Vec<(String, i64)> {
        table_names(conn)
            .into_iter()
            .filter(|t| t != "schema_migrations")
            .map(|t| {
                let n = conn
                    .query_row(&format!("SELECT COUNT(*) FROM {t}"), [], |r| r.get(0))
                    .unwrap();
                (t, n)
            })
            .collect()
    }

    fn task_indexes(conn: &Connection) -> Vec<(String, String)> {
        let mut stmt = conn
            .prepare(
                "SELECT name, sql FROM sqlite_schema
                 WHERE type = 'index' AND tbl_name = 'tasks' AND sql IS NOT NULL ORDER BY name",
            )
            .unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// Migration 25 (F-46, SPEC §7.23) : `tasks` refaite pour la cause de pause
    /// `duplicate` sur une base remplie. Toutes les lignes restent, les index aussi, les clés
    /// étrangères sont appliquées ; une cause inconnue reste refusée.
    #[test]
    fn migration_25_lets_a_task_pause_as_a_duplicate_and_keeps_every_row() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        let (before_rows, before_indexes) = {
            let mut conn = Connection::open(&path).unwrap();
            configure(&conn).unwrap();
            migrate(&mut conn, &MIGRATIONS[..24]).unwrap();
            let queue = tasks::ensure_queue(&conn, "default").unwrap();
            fill_every_table_that_references_tasks(&conn, &queue);
            (rows_of_every_table(&conn), task_indexes(&conn))
        };
        let conn = open(&path).unwrap();
        assert_eq!(current_version(&conn).unwrap(), latest());
        assert!(dir.path().join("auro.db.bak-v24").exists());
        // Tables venues après la 25 (vides) : `feed_items` (migration 27), `task_exports`
        // (migration 30), `notify_targets` (migration 33), `extractions` (migration 36),
        // `tidy_files` (migration 40), `history_files` (migration 41).
        let after_rows: Vec<_> = rows_of_every_table(&conn)
            .into_iter()
            .filter(|(t, _)| {
                !matches!(
                    t.as_str(),
                    "feed_items"
                        | "task_exports"
                        | "notify_targets"
                        | "extractions"
                        | "tidy_files"
                        | "history_files"
                )
            })
            .collect();
        assert_eq!(after_rows, before_rows);
        assert_eq!(task_indexes(&conn), before_indexes);
        let broken: i64 = conn
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(broken, 0);
        conn.execute(
            "UPDATE tasks SET state = 'paused', pause_reason = 'duplicate' WHERE id = 't1'",
            [],
        )
        .unwrap();
        assert!(
            conn.execute(
                "UPDATE tasks SET pause_reason = 'autre' WHERE id = 't1'",
                []
            )
            .is_err()
        );
        let (check, of): (i64, Option<String>) = conn
            .query_row(
                "SELECT check_duplicate, duplicate_of FROM tasks WHERE id = 't1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((check, of), (0, None));
    }

    /// Migration 31 (SPEC §7.23, « Statistiques ») : les tâches et les entrées d'avant ont une
    /// durée active inconnue ; une tâche nouvelle part de zéro.
    #[test]
    fn migration_31_leaves_older_durations_unknown() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        {
            let mut conn = Connection::open(&path).unwrap();
            configure(&conn).unwrap();
            migrate(&mut conn, &MIGRATIONS[..30]).unwrap();
            let queue = tasks::ensure_queue(&conn, "default").unwrap();
            insert_task(&conn, "t1", &queue, "active").unwrap();
            conn.execute(
                "INSERT INTO history (id, display_name, final_state, finished_at)
                 VALUES ('h1', 'a.iso', 'completed', 0)",
                [],
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        assert_eq!(current_version(&conn).unwrap(), latest());
        assert!(dir.path().join("auro.db.bak-v30").exists());
        let old: (Option<i64>, Option<i64>, Option<i64>) = conn
            .query_row(
                "SELECT t.active_ms, t.active_since, h.active_ms FROM tasks t, history h
                 WHERE t.id = 't1' AND h.id = 'h1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(old, (None, None, None));
        let queue: String = conn
            .query_row("SELECT queue_id FROM tasks WHERE id = 't1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        insert_task(&conn, "t2", &queue, "queued").unwrap();
        let new: Option<i64> = conn
            .query_row("SELECT active_ms FROM tasks WHERE id = 't2'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(new, Some(0));
    }

    /// Migration 32 (SPEC §7.23, « Abonnements vidéo ») : un flux d'avant prend toujours ses
    /// fichiers joints, sans titre lu ; la qualité n'accepte que ses valeurs.
    #[test]
    fn migration_32_keeps_feeds_on_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        {
            let mut conn = Connection::open(&path).unwrap();
            configure(&conn).unwrap();
            migrate(&mut conn, &MIGRATIONS[..31]).unwrap();
            conn.execute(
                "INSERT INTO projects (id, name, page_url, depth, max_pages, max_bytes, kind,
                                       feed_first, created_at, updated_at)
                 VALUES ('p1', 'Podcast', 'https://exemple.org/flux.xml', 1, 200, 1000, 'feed',
                         3, 0, 0)",
                [],
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        assert_eq!(current_version(&conn).unwrap(), latest());
        let project = projects::get(&conn, "p1").unwrap().unwrap();
        assert_eq!(project.spec.video, None);
        assert_eq!(project.feed.title, None);
        assert_eq!(project.spec.feed_first, 3);
        for (quality, ok) in [
            ("720", true),
            ("audio", true),
            ("best", false),
            ("360", false),
        ] {
            let set = conn.execute(
                "UPDATE projects SET feed_mode = 'videos', video_quality = ?1",
                [quality],
            );
            assert_eq!(set.is_ok(), ok, "{quality}");
        }
        assert!(
            conn.execute("UPDATE projects SET feed_mode = 'pages'", [])
                .is_err()
        );
    }

    /// Migration 26 (F-47, SPEC §7.23) : un projet et une copie d'avant gardent leur
    /// programme, sans intervalle ni « nouveaux seulement » ; l'intervalle a ses bornes.
    #[test]
    fn migration_26_keeps_projects_and_bounds_the_interval() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        {
            let mut conn = Connection::open(&path).unwrap();
            configure(&conn).unwrap();
            migrate(&mut conn, &MIGRATIONS[..25]).unwrap();
            let queue = tasks::ensure_queue(&conn, "default").unwrap();
            insert_task(&conn, "t1", &queue, "completed").unwrap();
            conn.execute_batch(
                "INSERT INTO site_jobs (task_id, page_url, depth, max_pages, max_bytes)
                 VALUES ('t1', 'https://exemple.org/', 1, 200, 1000);
                 INSERT INTO projects (id, name, page_url, depth, max_pages, max_bytes,
                                       schedule_time, schedule_days, task_id, created_at,
                                       updated_at)
                 VALUES ('p1', 'Docs', 'https://exemple.org/', 1, 200, 1000, '03:30', 31,
                         't1', 0, 0);",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        assert_eq!(current_version(&conn).unwrap(), latest());
        let row: (Option<String>, i64, Option<i64>, i64) = conn
            .query_row(
                "SELECT schedule_time, schedule_days, schedule_every, new_only FROM projects",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(row, (Some("03:30".into()), 31, None, 0));
        let job: i64 = conn
            .query_row("SELECT new_only FROM site_jobs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(job, 0);
        for (every, ok) in [(14, false), (15, true), (10_080, true), (10_081, false)] {
            let set = conn.execute(
                "UPDATE projects SET schedule_time = NULL, schedule_every = ?1",
                [every],
            );
            assert_eq!(set.is_ok(), ok, "{every}");
        }
    }

    #[test]
    fn migration_27_makes_projects_copies_and_keeps_the_items_of_a_feed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        {
            let mut conn = Connection::open(&path).unwrap();
            configure(&conn).unwrap();
            migrate(&mut conn, &MIGRATIONS[..26]).unwrap();
            conn.execute_batch(
                "INSERT INTO projects (id, name, page_url, depth, max_pages, max_bytes,
                                       schedule_every, created_at, updated_at)
                 VALUES ('p1', 'Docs', 'https://exemple.org/', 1, 200, 1000, 60, 0, 0);",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        assert_eq!(current_version(&conn).unwrap(), latest());
        let row: (String, Option<i64>, Option<i64>) = conn
            .query_row(
                "SELECT kind, feed_first, feed_found FROM projects",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(row, ("site".into(), None, None), "une copie, comme avant");
        for (first, ok) in [(-1, false), (0, true), (100, true), (101, false)] {
            let set = conn.execute(
                "UPDATE projects SET kind = 'feed', feed_first = ?1",
                [first],
            );
            assert_eq!(set.is_ok(), ok, "{first}");
        }
        assert!(
            conn.execute("UPDATE projects SET kind = 'autre'", [])
                .is_err()
        );
        conn.execute(
            "INSERT INTO feed_items (project_id, item_key, seen_at, taken)
             VALUES ('p1', 'ep-1', 0, 1)",
            [],
        )
        .unwrap();
        assert!(
            conn.execute(
                "INSERT INTO feed_items (project_id, item_key, seen_at, taken)
                 VALUES ('inconnu', 'ep-1', 0, 1)",
                [],
            )
            .is_err(),
            "d'un projet qui existe"
        );
        conn.execute("DELETE FROM projects", []).unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM feed_items", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0, "les éléments vus partent avec leur projet");
    }

    /// Migration 18 (SPEC §7.18 ter) : `tasks` refaite pour la sorte `site` sur une base
    /// remplie. Toutes ses lignes et celles qui la référencent restent, avec leurs valeurs ;
    /// ses index aussi ; les clés étrangères sont rétablies et toujours appliquées.
    #[test]
    fn migration_18_rebuilds_tasks_and_keeps_every_row() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        let (before_rows, before_tasks, before_indexes) = {
            let mut conn = Connection::open(&path).unwrap();
            configure(&conn).unwrap();
            migrate(&mut conn, &MIGRATIONS[..17]).unwrap();
            let queue = tasks::ensure_queue(&conn, "default").unwrap();
            fill_every_table_that_references_tasks(&conn, &queue);
            let tasks: Vec<(String, String, Option<String>, i64)> = conn
                .prepare("SELECT id, kind, parent_id, public_only FROM tasks ORDER BY id")
                .unwrap()
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            (rows_of_every_table(&conn), tasks, task_indexes(&conn))
        };
        assert_eq!(before_tasks.len(), 3);

        let conn = open(&path).unwrap();
        assert_eq!(current_version(&conn).unwrap(), latest());
        assert!(dir.path().join("auro.db.bak-v17").exists());
        let after_rows: Vec<_> = rows_of_every_table(&conn)
            .into_iter()
            .filter(|(t, _)| {
                !matches!(
                    t.as_str(),
                    "site_jobs"
                        | "site_items"
                        | "projects"
                        | "history_tags"
                        | "feed_items"
                        | "task_exports"
                        | "notify_targets"
                        | "extractions"
                        | "tidy_files"
                        | "history_files"
                )
            })
            .collect();
        assert_eq!(after_rows, before_rows);
        let after_tasks: Vec<(String, String, Option<String>, i64)> = conn
            .prepare("SELECT id, kind, parent_id, public_only FROM tasks ORDER BY id")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(after_tasks, before_tasks);
        assert_eq!(task_indexes(&conn), before_indexes);
        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
        let broken: i64 = conn
            .query_row("SELECT COUNT(*) FROM pragma_foreign_key_check", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(broken, 0);

        // La nouvelle sorte est permise, une sorte inconnue toujours refusée.
        let queue: String = conn
            .query_row("SELECT queue_id FROM tasks WHERE id = 't1'", [], |r| {
                r.get(0)
            })
            .unwrap();
        insert_task(&conn, "t4", &queue, "queued").unwrap();
        conn.execute("UPDATE tasks SET kind = 'site' WHERE id = 't4'", [])
            .unwrap();
        assert!(
            conn.execute("UPDATE tasks SET kind = 'autre' WHERE id = 't4'", [])
                .is_err()
        );
        // Les cascades suivent toujours `tasks` : retirer la vidéo retire son flux interne
        // et ses lignes.
        conn.execute("DELETE FROM tasks WHERE id = 't2'", [])
            .unwrap();
        let left: i64 = conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM tasks WHERE id IN ('t2', 't3'))
                      + (SELECT COUNT(*) FROM media_jobs) + (SELECT COUNT(*) FROM media_streams)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
        conn.execute("DELETE FROM tasks WHERE id = 't1'", [])
            .unwrap();
        let left: i64 = conn
            .query_row(
                "SELECT (SELECT COUNT(*) FROM sources) + (SELECT COUNT(*) FROM segments)
                      + (SELECT COUNT(*) FROM task_headers) + (SELECT COUNT(*) FROM task_files)
                      + (SELECT COUNT(*) FROM torrents) + (SELECT COUNT(*) FROM file_moves)
                      + (SELECT COUNT(*) FROM task_pieces)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, 0);
        // Une clé étrangère vers une tâche absente reste refusée.
        assert!(
            conn.execute(
                "INSERT INTO sources (id, task_id, url) VALUES ('s9', 'absente', 'u')",
                []
            )
            .is_err()
        );
    }

    /// Migration 19 (SPEC §7.18 ter) : les liens d'une copie laissés en ligne par choix
    /// passent à `ignored`, les échecs techniques restent ; toutes les lignes restent.
    #[test]
    fn migration_19_sets_apart_the_links_left_online() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        {
            let mut conn = Connection::open(&path).unwrap();
            configure(&conn).unwrap();
            migrate(&mut conn, &MIGRATIONS[..18]).unwrap();
            let queue = tasks::ensure_queue(&conn, "default").unwrap();
            insert_task(&conn, "s1", &queue, "completed").unwrap();
            conn.execute_batch(
                "UPDATE tasks SET kind = 'site' WHERE id = 's1';
                 INSERT INTO site_jobs (task_id, page_url, depth, max_pages, max_bytes)
                 VALUES ('s1', 'https://exemple.org/', 1, 200, 1000);
                 INSERT INTO site_items (task_id, seq, url, kind, state, path, size, error)
                 VALUES ('s1', 0, 'https://exemple.org/', 'page', 'done', 'e/index.html', 10,
                         NULL),
                        ('s1', 1, 'https://exemple.org/LISEZMOI', 'page', 'failed', NULL, NULL,
                         'NOT_HTML'),
                        ('s1', 2, 'https://exemple.org/r', 'page', 'failed', NULL, NULL,
                         'REDIRECTED'),
                        ('s1', 3, 'https://exemple.org/gros.png', 'resource', 'failed', NULL,
                         NULL, 'TOO_BIG'),
                        ('s1', 4, 'https://exemple.org/manque.png', 'resource', 'failed', NULL,
                         NULL, 'HTTP_STATUS'),
                        ('s1', 5, 'https://exemple.org/p.html', 'page', 'skipped', NULL, NULL,
                         NULL);",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        assert_eq!(current_version(&conn).unwrap(), latest());
        let states: Vec<(i64, String, Option<String>)> = conn
            .prepare("SELECT seq, state, error FROM site_items ORDER BY seq")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let states: Vec<(i64, &str, Option<&str>)> = states
            .iter()
            .map(|(s, st, e)| (*s, st.as_str(), e.as_deref()))
            .collect();
        assert_eq!(
            states,
            [
                (0, "done", None),
                (1, "ignored", Some("NOT_HTML")),
                (2, "ignored", Some("REDIRECTED")),
                (3, "ignored", Some("TOO_BIG")),
                (4, "failed", Some("HTTP_STATUS")),
                (5, "skipped", None),
            ]
        );
        let counts = site::counts(&conn, "s1").unwrap();
        assert_eq!((counts.pages, counts.failed, counts.ignored), (1, 1, 4));
        // Index refait, contrainte élargie, sans plus.
        let index: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_schema WHERE name = 'site_items_state'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(index, 1);
        assert!(
            conn.execute("UPDATE site_items SET state = 'autre' WHERE seq = 0", [])
                .is_err()
        );
        // Les cascades suivent toujours `tasks`.
        conn.execute("DELETE FROM tasks WHERE id = 's1'", [])
            .unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM site_items", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }

    /// Une migration qui refait une table et laisserait une ligne orpheline est annulée,
    /// et les clés étrangères sont rétablies quand même.
    #[test]
    fn a_rebuild_that_breaks_a_reference_is_rolled_back() {
        fn breaks(tx: &rusqlite::Transaction<'_>) -> Result<(), StoreError> {
            tx.execute_batch("DELETE FROM parent;")?;
            Ok(())
        }
        const V1: Migration = Migration {
            version: 1,
            name: "un",
            sql: "CREATE TABLE parent (id TEXT PRIMARY KEY);
                  CREATE TABLE child (p TEXT REFERENCES parent(id));
                  INSERT INTO parent VALUES ('a'); INSERT INTO child VALUES ('a');",
            rebuild: None,
        };
        const V2: Migration = Migration {
            version: 2,
            name: "deux",
            sql: "SELECT 1;",
            rebuild: Some(breaks),
        };
        let mut conn = Connection::open_in_memory().unwrap();
        configure(&conn).unwrap();
        assert!(matches!(
            migrate(&mut conn, &[V1, V2]),
            Err(StoreError::BadValue(_))
        ));
        assert_eq!(current_version(&conn).unwrap(), 1);
        let parents: i64 = conn
            .query_row("SELECT COUNT(*) FROM parent", [], |r| r.get(0))
            .unwrap();
        assert_eq!(parents, 1);
        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(fk, 1);
    }

    #[test]
    fn database_newer_than_engine_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        {
            let conn = open(&path).unwrap();
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (99, 0)",
                [],
            )
            .unwrap();
        }
        match open(&path) {
            Err(StoreError::DatabaseTooNew { found, supported }) => {
                assert_eq!((found, supported), (99, latest()));
            }
            other => panic!("attendu DatabaseTooNew, obtenu {other:?}"),
        }
    }

    #[test]
    fn failing_migration_is_rolled_back_and_earlier_ones_are_kept() {
        const OK: Migration = Migration {
            version: 1,
            name: "ok",
            sql: "CREATE TABLE a (x INTEGER);",
            rebuild: None,
        };
        const BAD: Migration = Migration {
            version: 2,
            name: "bad",
            sql: "CREATE TABLE b (x INTEGER); INSERT INTO table_inexistante VALUES (1);",
            rebuild: None,
        };
        let mut conn = Connection::open_in_memory().unwrap();
        assert!(migrate(&mut conn, &[OK, BAD]).is_err());
        assert_eq!(current_version(&conn).unwrap(), 1);
        let tables = table_names(&conn);
        assert!(tables.contains(&"a".to_string()));
        assert!(
            !tables.contains(&"b".to_string()),
            "la table b aurait dû être annulée"
        );
    }

    #[test]
    fn migrations_with_a_gap_are_rejected() {
        let skip = [Migration {
            version: 2,
            name: "trou",
            sql: "SELECT 1;",
            rebuild: None,
        }];
        let mut conn = Connection::open_in_memory().unwrap();
        assert!(matches!(
            migrate(&mut conn, &skip),
            Err(StoreError::BadMigrationOrder {
                previous: 0,
                found: 2
            })
        ));
    }

    #[test]
    fn file_database_uses_wal_and_foreign_keys() {
        let dir = tempfile::tempdir().unwrap();
        let conn = open(&dir.path().join("auro.db")).unwrap();
        let mode: String = conn
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .unwrap();
        let fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .unwrap();
        assert_eq!(mode.to_lowercase(), "wal");
        assert_eq!(fk, 1);
    }

    #[test]
    fn upgrading_an_existing_database_makes_a_backup_first() {
        const V1: Migration = Migration {
            version: 1,
            name: "un",
            sql: "CREATE TABLE a (x INTEGER);",
            rebuild: None,
        };
        const V2: Migration = Migration {
            version: 2,
            name: "deux",
            sql: "CREATE TABLE b (x INTEGER);",
            rebuild: None,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        let backup = dir.path().join("auro.db.bak-v1");

        drop(open_with(&path, &[V1]).unwrap());
        assert!(!backup.exists(), "pas de copie à la création");

        let conn = open_with(&path, &[V1, V2]).unwrap();
        assert!(backup.exists(), "copie attendue avant la mise à jour");
        assert_eq!(current_version(&conn).unwrap(), 2);

        // la copie est une base valide, restée en version 1
        let old = Connection::open(&backup).unwrap();
        assert_eq!(current_version(&old).unwrap(), 1);
    }

    #[test]
    fn foreign_keys_are_enforced() {
        let conn = open_in_memory().unwrap();
        assert!(insert_task(&conn, "t1", "file-inconnue", "queued").is_err());
        insert_queue(&conn, "q1");
        assert!(insert_task(&conn, "t1", "q1", "queued").is_ok());
    }

    #[test]
    fn task_state_is_restricted_to_the_values_of_the_spec() {
        let conn = open_in_memory().unwrap();
        insert_queue(&conn, "q1");
        for state in [
            "queued",
            "active",
            "paused",
            "retry_wait",
            "verifying",
            "post_processing",
            "seeding",
            "completed",
            "failed",
            "cancelled",
        ] {
            insert_task(&conn, &format!("t-{state}"), "q1", state).unwrap();
        }
        assert!(insert_task(&conn, "t-x", "q1", "inconnu").is_err());
    }

    #[test]
    fn segment_constraints_reject_inconsistent_ranges() {
        let conn = open_in_memory().unwrap();
        insert_queue(&conn, "q1");
        insert_task(&conn, "t1", "q1", "active").unwrap();
        let insert = |idx: i64, start: i64, end: i64, written: i64| {
            conn.execute(
                "INSERT INTO segments (task_id, idx, start_offset, end_offset, written_bytes, state)
                 VALUES ('t1', ?1, ?2, ?3, ?4, 'pending')",
                params![idx, start, end, written],
            )
        };
        assert!(insert(0, 0, 1023, 0).is_ok());
        assert!(insert(1, 1024, 1000, 0).is_err(), "fin avant le début");
        assert!(
            insert(2, 2048, 2051, 5).is_err(),
            "plus d'octets écrits que la taille du segment"
        );
    }

    #[test]
    fn deleting_a_task_removes_its_segments_but_not_its_history() {
        let conn = open_in_memory().unwrap();
        insert_queue(&conn, "q1");
        insert_task(&conn, "t1", "q1", "completed").unwrap();
        conn.execute(
            "INSERT INTO segments (task_id, idx, start_offset, end_offset, state)
             VALUES ('t1', 0, 0, 9, 'done')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO history (id, task_id, display_name, final_state, finished_at)
             VALUES ('h1', 't1', 'fichier.iso', 'completed', 0)",
            [],
        )
        .unwrap();

        conn.execute("DELETE FROM tasks WHERE id = 't1'", [])
            .unwrap();

        let count = |table: &str| -> i64 {
            conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(count("segments"), 0);
        assert_eq!(count("history"), 1);
    }

    /// Migration 22 (SPEC §7.23) : les entrées dont la tâche est encore là reprennent son
    /// adresse (source de rang le plus faible) et sa page (`Referer` en clair) ; les autres
    /// restent sans adresse.
    #[test]
    fn migration_22_gives_old_entries_the_address_of_their_task() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        {
            let mut conn = Connection::open(&path).unwrap();
            configure(&conn).unwrap();
            migrate(&mut conn, &MIGRATIONS[..21]).unwrap();
            let queue = tasks::ensure_queue(&conn, "default").unwrap();
            insert_task(&conn, "t1", &queue, "completed").unwrap();
            conn.execute_batch(
                "INSERT INTO sources (id, task_id, url, rank)
                 VALUES ('s2', 't1', 'https://miroir.example/f.iso', 1),
                        ('s1', 't1', 'https://exemple.org/f.iso?jeton=1', 0);
                 INSERT INTO task_headers (task_id, name, value)
                 VALUES ('t1', 'Referer', 'https://exemple.org/page');
                 INSERT INTO history (id, task_id, display_name, final_state, finished_at)
                 VALUES ('h1', 't1', 'f.iso', 'completed', 1),
                        ('h2', NULL, 'vieux.zip', 'completed', 0);",
            )
            .unwrap();
        }
        let conn = open(&path).unwrap();
        assert_eq!(current_version(&conn).unwrap(), latest());
        let row = |id: &str| -> (Option<String>, Option<String>) {
            conn.query_row(
                "SELECT url, page_url FROM history WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap()
        };
        assert_eq!(
            row("h1"),
            (
                Some("https://exemple.org/f.iso?jeton=1".into()),
                Some("https://exemple.org/page".into())
            )
        );
        assert_eq!(row("h2"), (None, None));
        // Migration 24 : la sorte de la tâche, si elle est encore là.
        let kind = |id: &str| -> Option<String> {
            conn.query_row("SELECT kind FROM history WHERE id = ?1", [id], |r| r.get(0))
                .unwrap()
        };
        assert_eq!((kind("h1").as_deref(), kind("h2")), (Some("http"), None));
    }
}
