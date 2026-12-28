//! Mots de passe écrits dans des adresses déjà enregistrées (audit B2 de la 0.2.0, SPEC
//! §5.1) : retirés au démarrage du moteur, avant toute exécution. Depuis la 0.2.1, une
//! adresse enregistrée n'en porte jamais (`net::parse_url`, ajout d'une tâche).

use rusqlite::{Connection, TransactionBehavior, params};

use super::StoreError;
use crate::net;

/// Adresse de référence d'une tâche non finie dont le mot de passe passe au coffre, comme à
/// l'ajout : HTTPS, FTP(S) ou SFTP, sans en-tête `Authorization` déjà donné.
#[derive(Clone, PartialEq, Eq)]
pub struct Held {
    pub task_id: String,
    pub source_id: String,
    /// L'adresse sans ses identifiants.
    pub clean: String,
    pub user: String,
    pub pass: String,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Jamais le mot de passe (SPEC §8.2).
        f.debug_struct("Held")
            .field("task_id", &self.task_id)
            .field("source_id", &self.source_id)
            .field("clean", &self.clean)
            .finish_non_exhaustive()
    }
}

/// Les adresses de référence à ranger au coffre. Une adresse `http://` n'y est pas : son mot
/// de passe partirait en clair, il est seulement retiré ([`strip`]).
pub fn held(conn: &Connection) -> Result<Vec<Held>, StoreError> {
    let mut statement = conn.prepare(
        "SELECT s.id, s.task_id, s.url FROM sources s JOIN tasks t ON t.id = s.task_id
          WHERE t.state NOT IN ('completed', 'cancelled')
            AND instr(s.url, '@') > 0
            AND s.rank = (SELECT MIN(rank) FROM sources WHERE task_id = s.task_id)
            AND NOT EXISTS (SELECT 1 FROM task_headers h
                             WHERE h.task_id = s.task_id AND lower(h.name) = 'authorization')
          ORDER BY s.task_id",
    )?;
    let rows = statement.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut found = Vec::new();
    for row in rows {
        let (source_id, task_id, url) = row?;
        if let Ok((clean, Some((user, pass)))) = net::split_credentials(&url)
            && !clean.starts_with("http:")
        {
            found.push(Held {
                task_id,
                source_id,
                clean,
                user,
                pass,
            });
        }
    }
    Ok(found)
}

/// Enregistre la référence du mot de passe, déjà rangé au coffre (SPEC §5.1 : le secret
/// d'abord), et l'adresse sans ses identifiants, en une transaction.
pub fn keep(conn: &mut Connection, held: &Held, secret_ref: &str) -> Result<(), StoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Une autre source de la tâche à l'adresse nettoyée (cas d'école) : celle-ci garde la
    // sienne, retirée ensuite par `strip` ou refusée à l'exécution.
    tx.execute(
        "UPDATE OR IGNORE sources SET url = ?2 WHERE id = ?1",
        params![held.source_id, held.clean],
    )?;
    tx.execute(
        "INSERT INTO task_headers (task_id, name, value, secret_ref)
         VALUES (?1, 'Authorization', NULL, ?2)",
        params![held.task_id, secret_ref],
    )?;
    tx.commit()?;
    Ok(())
}

/// Colonnes des adresses données par l'utilisateur, ou tirées d'elles (une copie de site
/// garde l'hôte, et ses identifiants, de sa page de départ).
const COLUMNS: [(&str, &str); 11] = [
    ("sources", "url"),
    ("history", "url"),
    ("history", "page_url"),
    ("media_jobs", "page_url"),
    ("site_jobs", "page_url"),
    ("site_jobs", "start_url"),
    ("site_items", "url"),
    ("site_items", "final_url"),
    ("projects", "page_url"),
    ("tasks", "plugin_page"),
    ("tasks", "page_url"),
];

/// Retire nom et mot de passe de toute adresse enregistrée qui en porte un, en une
/// transaction ; rend le nombre d'adresses nettoyées.
pub fn strip(conn: &mut Connection) -> Result<usize, StoreError> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut count = 0;
    for (table, column) in COLUMNS {
        let found: Vec<(i64, String)> = {
            let mut statement = tx.prepare(&format!(
                "SELECT rowid, {column} FROM {table} WHERE instr({column}, '@') > 0"
            ))?;
            let rows = statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };
        for (rowid, url) in found {
            if let Ok((clean, Some(_))) = net::split_credentials(&url) {
                count += tx.execute(
                    &format!("UPDATE OR IGNORE {table} SET {column} = ?2 WHERE rowid = ?1"),
                    params![rowid, clean],
                )?;
            }
        }
    }
    tx.commit()?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::open_in_memory;
    use crate::store::tasks::{
        Change, NewTask, TaskState, change_state, create_task, ensure_queue,
    };

    fn task(conn: &mut Connection, url: &str) -> String {
        let queue = ensure_queue(conn, "default").unwrap();
        let new = NewTask {
            queue_id: &queue,
            url,
            display_name: "f.iso",
            dest_dir: "/dl",
            max_connections: None,
            speed_limit_bps: None,
            idempotency_key: None,
            requested_name: None,
            checksum: None,
            headers: &[],
            parent_id: None,
            public_only: false,
        };
        create_task(conn, &new).unwrap().0
    }

    fn source(conn: &Connection, task_id: &str) -> String {
        conn.query_row(
            "SELECT url FROM sources WHERE task_id = ?1",
            [task_id],
            |r| r.get(0),
        )
        .unwrap()
    }

    #[test]
    fn passwords_leave_every_stored_address() {
        let mut conn = open_in_memory().unwrap();
        let https = task(&mut conn, "https://moi:s%40cret@exemple.org/f.iso");
        let http = task(&mut conn, "http://moi:secret@exemple.org/g.iso");
        let done = task(&mut conn, "https://moi:secret@exemple.org/h.iso");
        let plain = task(&mut conn, "https://exemple.org/i.iso");
        let given = task(&mut conn, "ftp://moi:secret@exemple.org/j.iso");
        conn.execute(
            "INSERT INTO task_headers (task_id, name, value, secret_ref)
             VALUES (?1, 'authorization', NULL, 'ref-0')",
            [&given],
        )
        .unwrap();
        change_state(&mut conn, &done, &Change::to(TaskState::Cancelled)).unwrap();
        conn.execute(
            "INSERT INTO history (id, task_id, display_name, final_state, finished_at, url,
                                  page_url)
             VALUES ('h1', NULL, 'h.iso', 'completed', 1,
                     'https://moi:secret@exemple.org/h.iso', 'https://a:b@exemple.org/')",
            [],
        )
        .unwrap();

        // À ranger au coffre : la tâche HTTPS non finie seulement (ni `http://`, ni finie,
        // ni celle qui a déjà son en-tête).
        let found = held(&conn).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].task_id, https);
        assert_eq!(found[0].clean, "https://exemple.org/f.iso");
        assert_eq!(
            (found[0].user.as_str(), found[0].pass.as_str()),
            ("moi", "s@cret")
        );
        assert!(!format!("{:?}", found[0]).contains("cret"));
        keep(&mut conn, &found[0], "ref-1").unwrap();
        let header: String = conn
            .query_row(
                "SELECT secret_ref FROM task_headers WHERE task_id = ?1 AND name = 'Authorization'",
                [&https],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(header, "ref-1");
        assert!(held(&conn).unwrap().is_empty());

        // Retirés partout ailleurs, une seule fois.
        assert_eq!(strip(&mut conn).unwrap(), 5);
        assert_eq!(source(&conn, &https), "https://exemple.org/f.iso");
        assert_eq!(source(&conn, &http), "http://exemple.org/g.iso");
        assert_eq!(source(&conn, &done), "https://exemple.org/h.iso");
        assert_eq!(source(&conn, &plain), "https://exemple.org/i.iso");
        assert_eq!(source(&conn, &given), "ftp://exemple.org/j.iso");
        let (url, page): (String, String) = conn
            .query_row(
                "SELECT url, page_url FROM history WHERE id = 'h1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            (url.as_str(), page.as_str()),
            ("https://exemple.org/h.iso", "https://exemple.org/")
        );
        assert_eq!(strip(&mut conn).unwrap(), 0);
    }
}
