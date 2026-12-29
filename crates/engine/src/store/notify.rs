//! Destinations des notifications du moteur (SPEC §7.24) : service, adresse, référence au
//! coffre du jeton, événements choisis, résultat du dernier envoi.
//!
//! Ordre avec le coffre, comme pour les identifiants de sites : le jeton est écrit avant sa
//! référence, la référence effacée avant le jeton. Ce module ne touche qu'à la base.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{StoreError, new_id, now_ms};

/// Destinations au plus.
pub const MAX_TARGETS: usize = 10;

/// Service d'une destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetKind {
    Ntfy,
    Gotify,
    Webhook,
}

impl TargetKind {
    pub const ALL: [TargetKind; 3] = [TargetKind::Ntfy, TargetKind::Gotify, TargetKind::Webhook];

    pub fn as_str(self) -> &'static str {
        match self {
            TargetKind::Ntfy => "ntfy",
            TargetKind::Gotify => "gotify",
            TargetKind::Webhook => "webhook",
        }
    }

    pub fn parse(text: &str) -> Option<TargetKind> {
        TargetKind::ALL.into_iter().find(|k| k.as_str() == text)
    }
}

/// Événement qui peut déclencher une notification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NotifyEvent {
    /// Téléchargement terminé (après sa commande de fin s'il en a une).
    Completed,
    /// Échec définitif, après les nouvelles tentatives.
    Failed,
    /// Passage d'un projet ou d'un flux qui a trouvé du nouveau.
    NewItems,
    /// Plus rien à télécharger.
    QueueDone,
    /// Pause faute de place (SPEC §7.6 bis).
    DiskFull,
    /// Fichier jugé suspect par l'antivirus (SPEC §7.26).
    Suspect,
    /// Passage du rangement selon l'âge qui a agi, ou que la corbeille a refusé (SPEC §7.33).
    Tidied,
}

impl NotifyEvent {
    pub const ALL: [NotifyEvent; 7] = [
        NotifyEvent::Completed,
        NotifyEvent::Failed,
        NotifyEvent::NewItems,
        NotifyEvent::QueueDone,
        NotifyEvent::DiskFull,
        NotifyEvent::Suspect,
        NotifyEvent::Tidied,
    ];

    /// Ceux d'une nouvelle destination, sans choix (décision de l'utilisateur du
    /// 2026-12-15 ; `suspect` ajouté par la SPEC §7.26).
    pub const DEFAULT: [NotifyEvent; 4] = [
        NotifyEvent::Failed,
        NotifyEvent::NewItems,
        NotifyEvent::DiskFull,
        NotifyEvent::Suspect,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            NotifyEvent::Completed => "completed",
            NotifyEvent::Failed => "failed",
            NotifyEvent::NewItems => "newItems",
            NotifyEvent::QueueDone => "queueDone",
            NotifyEvent::DiskFull => "diskFull",
            NotifyEvent::Suspect => "suspect",
            NotifyEvent::Tidied => "tidied",
        }
    }

    pub fn parse(text: &str) -> Option<NotifyEvent> {
        NotifyEvent::ALL.into_iter().find(|e| e.as_str() == text)
    }
}

/// Langue des messages d'une destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    Fr,
    En,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Language::Fr => "fr",
            Language::En => "en",
        }
    }

    pub fn parse(text: &str) -> Option<Language> {
        match text {
            "fr" => Some(Language::Fr),
            "en" => Some(Language::En),
            _ => None,
        }
    }
}

/// Une destination, telle que la base la garde.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetRow {
    pub id: String,
    pub name: String,
    pub kind: TargetKind,
    pub url: String,
    /// Référence au coffre du jeton ; `None` : sans jeton.
    pub secret_ref: Option<String>,
    /// Événements choisis, dans l'ordre de [`NotifyEvent::ALL`].
    pub events: Vec<NotifyEvent>,
    pub discreet: bool,
    pub enabled: bool,
    pub language: Language,
    /// Réglée par une connexion à jeton : réseau public seulement (SPEC §7.19).
    pub public_only: bool,
    pub last_ok_at: Option<i64>,
    pub last_error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Ce qu'on écrit d'une destination ; le jeton est déjà au coffre.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSpec<'a> {
    pub name: &'a str,
    pub kind: TargetKind,
    pub url: &'a str,
    pub events: &'a [NotifyEvent],
    pub discreet: bool,
    pub enabled: bool,
    pub language: Language,
    pub public_only: bool,
}

const COLUMNS: &str = "id, name, kind, url, secret_ref, events, discreet, enabled, language, \
                       public_only, last_ok_at, last_error, created_at, updated_at";

fn bad(what: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Text,
        format!("destination : {what}").into(),
    )
}

/// Liste JSON des événements, dans l'ordre de [`NotifyEvent::ALL`], sans doublon.
fn events_json(events: &[NotifyEvent]) -> String {
    let names: Vec<&str> = NotifyEvent::ALL
        .into_iter()
        .filter(|e| events.contains(e))
        .map(NotifyEvent::as_str)
        .collect();
    serde_json::to_string(&names).unwrap_or_else(|_| "[]".into())
}

fn row(r: &Row<'_>) -> rusqlite::Result<TargetRow> {
    let kind: String = r.get(2)?;
    let events: String = r.get(5)?;
    let names: Vec<String> = serde_json::from_str(&events).map_err(|_| bad("événements"))?;
    let events = NotifyEvent::ALL
        .into_iter()
        .filter(|e| names.iter().any(|n| n == e.as_str()))
        .collect();
    let language: String = r.get(8)?;
    Ok(TargetRow {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: TargetKind::parse(&kind).ok_or_else(|| bad("service"))?,
        url: r.get(3)?,
        secret_ref: r.get(4)?,
        events,
        discreet: r.get(6)?,
        enabled: r.get(7)?,
        language: Language::parse(&language).ok_or_else(|| bad("langue"))?,
        public_only: r.get(9)?,
        last_ok_at: r.get(10)?,
        last_error: r.get(11)?,
        created_at: r.get(12)?,
        updated_at: r.get(13)?,
    })
}

/// Toutes les destinations, par date de création.
pub fn list(conn: &Connection) -> Result<Vec<TargetRow>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM notify_targets ORDER BY created_at, id"
    ))?;
    let rows = stmt.query_map([], row)?;
    Ok(rows.collect::<Result<_, _>>()?)
}

pub fn load(conn: &Connection, id: &str) -> Result<Option<TargetRow>, StoreError> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM notify_targets WHERE id = ?1"),
            [id],
            row,
        )
        .optional()?)
}

/// Destination de ce nom.
pub fn by_name(conn: &Connection, name: &str) -> Result<Option<TargetRow>, StoreError> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM notify_targets WHERE name = ?1"),
            [name],
            row,
        )
        .optional()?)
}

pub fn count(conn: &Connection) -> Result<usize, StoreError> {
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM notify_targets", [], |r| r.get(0))?;
    Ok(usize::try_from(n).unwrap_or(0))
}

/// Enregistre une nouvelle destination ; son jeton, s'il y en a un, est déjà au coffre.
pub fn insert(
    conn: &Connection,
    spec: &TargetSpec<'_>,
    secret_ref: Option<&str>,
) -> Result<String, StoreError> {
    let (id, now) = (new_id(), now_ms());
    conn.execute(
        "INSERT INTO notify_targets (id, name, kind, url, secret_ref, events, discreet, enabled,
                                     language, public_only, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
        params![
            id,
            spec.name,
            spec.kind.as_str(),
            spec.url,
            secret_ref,
            events_json(spec.events),
            spec.discreet,
            spec.enabled,
            spec.language.as_str(),
            spec.public_only,
            now
        ],
    )?;
    Ok(id)
}

/// Change une destination. `secret` : `None` garde le jeton, `Some(None)` l'efface,
/// `Some(Some(r))` le remplace. Renvoie l'ancienne référence quittée, à effacer du coffre
/// ensuite. Le résultat du dernier envoi s'efface : il valait pour l'ancien réglage.
pub fn update(
    conn: &Connection,
    id: &str,
    spec: &TargetSpec<'_>,
    secret: Option<Option<&str>>,
) -> Result<Option<String>, StoreError> {
    let old = load(conn, id)?
        .ok_or_else(|| StoreError::BadValue(format!("destination {id} inconnue")))?;
    let secret_ref = match secret {
        None => old.secret_ref.as_deref(),
        Some(new) => new,
    };
    conn.execute(
        "UPDATE notify_targets SET name = ?2, kind = ?3, url = ?4, secret_ref = ?5,
           events = ?6, discreet = ?7, enabled = ?8, language = ?9, public_only = ?10,
           last_ok_at = NULL, last_error = NULL, updated_at = ?11
         WHERE id = ?1",
        params![
            id,
            spec.name,
            spec.kind.as_str(),
            spec.url,
            secret_ref,
            events_json(spec.events),
            spec.discreet,
            spec.enabled,
            spec.language.as_str(),
            spec.public_only,
            now_ms()
        ],
    )?;
    let kept = secret_ref.map(str::to_owned);
    Ok(old.secret_ref.filter(|r| Some(r) != kept.as_ref()))
}

/// Retire une destination ; renvoie la référence de son jeton, à effacer du coffre ensuite.
/// `None` : destination inconnue.
pub fn delete(conn: &Connection, id: &str) -> Result<Option<Option<String>>, StoreError> {
    let Some(old) = load(conn, id)? else {
        return Ok(None);
    };
    conn.execute("DELETE FROM notify_targets WHERE id = ?1", [id])?;
    Ok(Some(old.secret_ref))
}

/// Résultat d'un envoi : réussi (`error` absent) ou non.
pub fn record(conn: &Connection, id: &str, at: i64, error: Option<&str>) -> Result<(), StoreError> {
    match error {
        None => conn.execute(
            "UPDATE notify_targets SET last_ok_at = ?2, last_error = NULL WHERE id = ?1",
            params![id, at],
        )?,
        Some(error) => conn.execute(
            "UPDATE notify_targets SET last_error = ?2 WHERE id = ?1",
            params![id, error],
        )?,
    };
    Ok(())
}

/// Références au coffre des jetons (ramassage des secrets, `headers::all_secret_refs`).
pub fn secret_refs(conn: &Connection) -> Result<Vec<String>, StoreError> {
    let mut stmt =
        conn.prepare("SELECT secret_ref FROM notify_targets WHERE secret_ref IS NOT NULL")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::open_in_memory;

    fn spec<'a>(name: &'a str, events: &'a [NotifyEvent]) -> TargetSpec<'a> {
        TargetSpec {
            name,
            kind: TargetKind::Ntfy,
            url: "https://ntfy.sh/essai",
            events,
            discreet: false,
            enabled: true,
            language: Language::Fr,
            public_only: false,
        }
    }

    #[test]
    fn a_target_is_kept_changed_and_removed() {
        let conn = open_in_memory().unwrap();
        let events = [
            NotifyEvent::DiskFull,
            NotifyEvent::Failed,
            NotifyEvent::Failed,
        ];
        let id = insert(&conn, &spec("Téléphone", &events), Some("ref-1")).unwrap();
        let row = load(&conn, &id).unwrap().unwrap();
        assert_eq!(row.name, "Téléphone");
        assert_eq!(row.kind, TargetKind::Ntfy);
        // Dans l'ordre de `ALL`, sans doublon.
        assert_eq!(row.events, [NotifyEvent::Failed, NotifyEvent::DiskFull]);
        assert_eq!(row.secret_ref.as_deref(), Some("ref-1"));
        assert_eq!(count(&conn).unwrap(), 1);
        assert_eq!(by_name(&conn, "Téléphone").unwrap().unwrap().id, id);
        // Le nom est unique.
        assert!(insert(&conn, &spec("Téléphone", &events), None).is_err());

        record(&conn, &id, 5, Some("HTTP 500")).unwrap();
        record(&conn, &id, 7, None).unwrap();
        let row = load(&conn, &id).unwrap().unwrap();
        assert_eq!((row.last_ok_at, row.last_error), (Some(7), None));
        record(&conn, &id, 9, Some("HTTP 500")).unwrap();
        let row = load(&conn, &id).unwrap().unwrap();
        assert_eq!(row.last_ok_at, Some(7));
        assert_eq!(row.last_error.as_deref(), Some("HTTP 500"));

        // Jeton gardé : rien à effacer ; résultat du dernier envoi oublié.
        let mut changed = spec("Bureau", &NotifyEvent::ALL);
        changed.kind = TargetKind::Gotify;
        changed.language = Language::En;
        assert_eq!(update(&conn, &id, &changed, None).unwrap(), None);
        let row = load(&conn, &id).unwrap().unwrap();
        assert_eq!(
            (row.name.as_str(), row.kind, row.language),
            ("Bureau", TargetKind::Gotify, Language::En)
        );
        assert_eq!(row.events, NotifyEvent::ALL);
        assert_eq!((row.last_ok_at, row.last_error), (None, None));
        assert_eq!(secret_refs(&conn).unwrap(), ["ref-1"]);
        // Compté par le ramassage du démarrage : sinon il l'effacerait du coffre.
        assert!(
            crate::store::headers::all_secret_refs(&conn)
                .unwrap()
                .contains("ref-1")
        );
        // Jeton remplacé : l'ancien est rendu.
        assert_eq!(
            update(&conn, &id, &changed, Some(Some("ref-2"))).unwrap(),
            Some("ref-1".into())
        );
        // Effacé : rendu aussi.
        assert_eq!(
            update(&conn, &id, &changed, Some(None)).unwrap(),
            Some("ref-2".into())
        );
        assert!(secret_refs(&conn).unwrap().is_empty());
        update(&conn, &id, &changed, Some(Some("ref-3"))).unwrap();
        assert_eq!(delete(&conn, &id).unwrap(), Some(Some("ref-3".into())));
        assert_eq!(delete(&conn, &id).unwrap(), None);
        assert!(list(&conn).unwrap().is_empty());
    }

    #[test]
    fn names_of_kinds_events_and_languages_read_back() {
        for kind in TargetKind::ALL {
            assert_eq!(TargetKind::parse(kind.as_str()), Some(kind));
        }
        for event in NotifyEvent::ALL {
            assert_eq!(NotifyEvent::parse(event.as_str()), Some(event));
        }
        for language in [Language::Fr, Language::En] {
            assert_eq!(Language::parse(language.as_str()), Some(language));
        }
        assert_eq!(TargetKind::parse("discord"), None);
        assert_eq!(NotifyEvent::parse("started"), None);
        assert_eq!(Language::parse("de"), None);
    }
}
