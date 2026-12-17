//! Projets enregistrés et programmés (SPEC §7.18 quater, F-44, migration 20) : une
//! exploration gardée sous un nom (réglages, filtres, copie ou fichiers seuls, dossier,
//! file, programme), et sa tâche de copie, reprise à chaque lancement.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::site::{Filters, Settings};
use super::{StoreError, new_id, now_ms, to_i64};

/// Programme d'un projet : à heure fixe, ou à intervalle (F-47, migration 26).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schedule {
    /// À `minute` (du jour, heure locale du moteur), les jours de `days` (bit 0 : lundi …
    /// bit 6 : dimanche ; 0 : une seule fois).
    At { minute: u16, days: u8 },
    /// Toutes les `minutes` ([`MIN_EVERY`] à [`MAX_EVERY`]), comptées depuis le dernier
    /// lancement.
    Every { minutes: u32 },
}

/// Sorte d'un projet (F-47, migration 27).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectKind {
    /// Copie d'un site, ou ses fichiers seuls : une tâche de copie, reprise à chaque
    /// lancement.
    Site,
    /// Flux RSS, Atom ou podcast : une tâche ordinaire par fichier de ses éléments nouveaux.
    Feed,
}

impl ProjectKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectKind::Site => "site",
            ProjectKind::Feed => "feed",
        }
    }

    pub fn from_sql(s: &str) -> Option<Self> {
        match s {
            "site" => Some(ProjectKind::Site),
            "feed" => Some(ProjectKind::Feed),
            _ => None,
        }
    }
}

/// Éléments pris au premier passage d'un flux, par défaut (décision du 2026-12-04).
pub const DEFAULT_FEED_FIRST: u32 = 5;
/// Éléments pris au premier passage d'un flux, au plus.
pub const MAX_FEED_FIRST: u32 = 100;

/// Vidéos d'un flux prises au premier passage, au plus (garde contre un flux trop large,
/// SPEC §7.23, « Abonnements vidéo », décision du 2026-12-15).
pub const MAX_VIDEO_FIRST: u32 = 10;

/// Plafond de qualité des vidéos d'un abonnement (SPEC §7.23, « Abonnements vidéo »).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoQuality {
    /// La meilleure : le sélecteur par défaut du moteur.
    Best,
    /// Au plus tant de lignes d'image ([`VideoQuality::HEIGHTS`]).
    Max(u16),
    /// Le son seul.
    Audio,
}

impl VideoQuality {
    /// Plafonds proposés, en lignes d'image.
    pub const HEIGHTS: [u16; 3] = [1080, 720, 480];

    /// `best`, `1080`, `720`, `480` ou `audio` (protocole, CLI).
    pub fn as_str(self) -> String {
        match self {
            VideoQuality::Best => "best".into(),
            VideoQuality::Max(height) => height.to_string(),
            VideoQuality::Audio => "audio".into(),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "best" => Some(VideoQuality::Best),
            "audio" => Some(VideoQuality::Audio),
            other => other
                .parse::<u16>()
                .ok()
                .filter(|h| Self::HEIGHTS.contains(h))
                .map(VideoQuality::Max),
        }
    }

    /// Sélecteur de yt-dlp ; `None` : celui du moteur (la meilleure). Ceux de la boîte
    /// « Ajouter une vidéo », complétés d'un repli : sans format sous le plafond, le plus
    /// petit ; sans son seul, le plus petit format complet (choix par défaut du 2026-12-15).
    pub fn format(self) -> Option<String> {
        match self {
            VideoQuality::Best => None,
            VideoQuality::Max(h) => Some(format!("bv*[height<={h}]+ba/b[height<={h}]/wv*+ba/w")),
            VideoQuality::Audio => Some("ba/w".into()),
        }
    }

    fn to_sql(self) -> Option<String> {
        (self != VideoQuality::Best).then(|| self.as_str())
    }
}

/// Un flux en mode vidéos : le lien de chaque élément nouveau confié à yt-dlp (SPEC §7.23,
/// « Abonnements vidéo »).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFeed {
    pub quality: VideoQuality,
    /// Langues des sous-titres gardés à côté de chaque vidéo.
    pub subtitles: Vec<String>,
    /// Expression cherchée dans le titre de l'élément ; `None` : toutes les vidéos.
    pub title_filter: Option<String>,
}

/// Intervalle le plus court d'un programme, en minutes (décision du 2026-12-04).
pub const MIN_EVERY: u32 = 15;
/// Intervalle le plus long : 7 jours.
pub const MAX_EVERY: u32 = 7 * 24 * 60;

/// Ce que l'on enregistre d'un projet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSpec {
    pub name: String,
    pub page_url: String,
    pub settings: Settings,
    pub filters: Filters,
    pub copy_site: bool,
    /// Fichiers seuls : sous `<hôte>/<chemin>` plutôt qu'à plat.
    pub keep_tree: bool,
    /// `None` : le dossier des téléchargements du moteur.
    pub dest_dir: Option<String>,
    /// `None` : la file par défaut.
    pub queue_id: Option<String>,
    pub schedule: Option<Schedule>,
    /// Nouveaux fichiers seulement (« Surveiller cette page ») : un fichier copié par un
    /// lancement précédent n'est jamais redemandé.
    pub new_only: bool,
    pub kind: ProjectKind,
    /// Flux : éléments pris au premier passage (0 à [`MAX_FEED_FIRST`]) ; sans effet pour
    /// une copie.
    pub feed_first: u32,
    /// Flux en mode vidéos (migration 32) ; `None` : ses fichiers joints.
    pub video: Option<VideoFeed>,
}

/// Lectures d'un flux : validateurs et dernier passage fini.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FeedState {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Éléments nouveaux pris au dernier passage ; `None` avant le premier.
    pub found: Option<u32>,
    /// Erreur du dernier passage.
    pub error: Option<String>,
    /// Fin du dernier passage (millisecondes Unix).
    pub checked_at: Option<i64>,
    /// Titre du flux à la dernière lecture réussie (migration 32).
    pub title: Option<String>,
}

/// Fin d'un passage d'un flux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedPass<'a> {
    /// Le flux qu'annonçait la page : il remplace son adresse.
    pub announced: Option<&'a str>,
    /// Validateurs de la réponse ; `None` : ceux d'avant restent (`304`, erreur).
    pub validators: Option<(Option<&'a str>, Option<&'a str>)>,
    pub found: u32,
    pub error: Option<&'a str>,
    pub at: i64,
    /// Titre du flux lu ; gardé seulement avec des validateurs (une lecture réussie).
    pub title: Option<&'a str>,
}

/// Un projet enregistré.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub spec: ProjectSpec,
    /// Prochain lancement prévu (millisecondes Unix) ; `None` sans programme.
    pub next_run_at: Option<i64>,
    /// Sa tâche de copie ; `None` avant son premier lancement, ou retirée.
    pub task_id: Option<String>,
    pub last_run_at: Option<i64>,
    /// Dernière occurrence sautée : sa tâche tournait encore.
    pub last_skipped_at: Option<i64>,
    /// Créé par une connexion à jeton : réseau public seulement (SPEC §7.19).
    pub public_only: bool,
    /// En pause (migration 35, SPEC §7.27) : jamais lancé par son programme, gardé ;
    /// `next_run_at` reste `None`.
    pub paused: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub feed: FeedState,
}

const COLUMNS: &str = "id, name, page_url, depth, max_pages, max_bytes, exclude, same_folder, \
                       ignore_robots, filter_ext, filter_regex, filter_min, filter_max, \
                       copy_site, keep_tree, dest_dir, queue_id, schedule_time, schedule_days, \
                       next_run_at, task_id, last_run_at, last_skipped_at, public_only, \
                       created_at, updated_at, schedule_every, new_only, kind, feed_first, \
                       feed_etag, feed_modified, feed_found, feed_error, feed_checked_at, \
                       feed_mode, video_quality, video_subtitles, title_filter, feed_title, \
                       paused";

fn bad(what: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Integer,
        format!("projet : {what}").into(),
    )
}

fn read(r: &Row<'_>) -> rusqlite::Result<Project> {
    let size = |v: Option<i64>| v.map(|v| u64::try_from(v).unwrap_or(0));
    let time: Option<String> = r.get(17)?;
    let every: Option<i64> = r.get(26)?;
    let video = match r.get::<_, String>(35)?.as_str() {
        "files" => None,
        "videos" => Some(VideoFeed {
            quality: match r.get::<_, Option<String>>(36)? {
                None => VideoQuality::Best,
                Some(text) => VideoQuality::parse(&text).ok_or_else(|| bad("qualité"))?,
            },
            subtitles: r
                .get::<_, Option<String>>(37)?
                .map(|l| {
                    l.split(',')
                        .filter(|l| !l.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            title_filter: r.get(38)?,
        }),
        _ => return Err(bad("mode du flux")),
    };
    let schedule = match (time, every) {
        (Some(text), _) => Some(Schedule::At {
            minute: crate::schedule::parse_hhmm(&text).ok_or_else(|| bad("heure"))?,
            days: u8::try_from(r.get::<_, i64>(18)?).map_err(|_| bad("jours"))?,
        }),
        (None, Some(minutes)) => Some(Schedule::Every {
            minutes: u32::try_from(minutes).map_err(|_| bad("intervalle"))?,
        }),
        (None, None) => None,
    };
    Ok(Project {
        id: r.get(0)?,
        spec: ProjectSpec {
            name: r.get(1)?,
            page_url: r.get(2)?,
            settings: Settings {
                depth: u8::try_from(r.get::<_, i64>(3)?).map_err(|_| bad("profondeur"))?,
                max_pages: u32::try_from(r.get::<_, i64>(4)?).map_err(|_| bad("pages"))?,
                max_bytes: u64::try_from(r.get::<_, i64>(5)?).map_err(|_| bad("volume"))?,
                exclude: r.get(6)?,
                same_folder: r.get(7)?,
                ignore_robots: r.get(8)?,
            },
            filters: Filters {
                extensions: Filters::extensions_of(&r.get::<_, String>(9)?),
                regex: r.get(10)?,
                min_size: size(r.get(11)?),
                max_size: size(r.get(12)?),
            },
            copy_site: r.get(13)?,
            keep_tree: r.get(14)?,
            dest_dir: r.get(15)?,
            queue_id: r.get(16)?,
            schedule,
            new_only: r.get(27)?,
            kind: ProjectKind::from_sql(&r.get::<_, String>(28)?).ok_or_else(|| bad("sorte"))?,
            feed_first: r
                .get::<_, Option<i64>>(29)?
                .map_or(Ok(DEFAULT_FEED_FIRST), u32::try_from)
                .map_err(|_| bad("premiers éléments"))?,
            video,
        },
        next_run_at: r.get(19)?,
        task_id: r.get(20)?,
        last_run_at: r.get(21)?,
        last_skipped_at: r.get(22)?,
        public_only: r.get(23)?,
        paused: r.get(40)?,
        created_at: r.get(24)?,
        updated_at: r.get(25)?,
        feed: FeedState {
            etag: r.get(30)?,
            last_modified: r.get(31)?,
            found: r
                .get::<_, Option<i64>>(32)?
                .map(u32::try_from)
                .transpose()
                .map_err(|_| bad("éléments trouvés"))?,
            error: r.get(33)?,
            checked_at: r.get(34)?,
            title: r.get(39)?,
        },
    })
}

/// Tous les projets, par nom.
pub fn list(conn: &Connection) -> Result<Vec<Project>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM projects ORDER BY name COLLATE NOCASE, id"
    ))?;
    let rows = stmt.query_map([], read)?.collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<Project>, StoreError> {
    Ok(conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM projects WHERE id = ?1"),
            [id],
            read,
        )
        .optional()?)
}

/// Un autre projet porte-t-il déjà ce nom (sans tenir compte de la casse) ?
/// Nom du projet dont `task_id` est la tâche de copie, s'il y en a un.
pub fn name_of_task(conn: &Connection, task_id: &str) -> Result<Option<String>, StoreError> {
    Ok(conn
        .query_row(
            "SELECT name FROM projects WHERE task_id = ?1",
            [task_id],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn name_taken(conn: &Connection, name: &str, except: Option<&str>) -> Result<bool, StoreError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM projects
                        WHERE name = ?1 COLLATE NOCASE AND id IS NOT ?2)",
        params![name, except],
        |r| r.get(0),
    )?)
}

fn spec_params(spec: &ProjectSpec) -> Result<[rusqlite::types::Value; 26], StoreError> {
    use rusqlite::types::Value;
    let int = |v: Option<u64>, what| -> Result<Value, StoreError> {
        Ok(match v {
            Some(v) => Value::Integer(to_i64(v, what)?),
            None => Value::Null,
        })
    };
    let text = |v: Option<&String>| v.map_or(Value::Null, |t| Value::Text(t.clone()));
    let s = &spec.settings;
    let f = &spec.filters;
    let video = spec.video.as_ref();
    Ok([
        Value::Text(spec.name.clone()),
        Value::Text(spec.page_url.clone()),
        Value::Integer(i64::from(s.depth)),
        Value::Integer(i64::from(s.max_pages)),
        Value::Integer(to_i64(s.max_bytes, "volume")?),
        text(s.exclude.as_ref()),
        Value::Integer(i64::from(s.same_folder)),
        Value::Integer(i64::from(s.ignore_robots)),
        Value::Text(f.extensions_sql()),
        text(f.regex.as_ref()),
        int(f.min_size, "taille mini")?,
        int(f.max_size, "taille maxi")?,
        Value::Integer(i64::from(spec.copy_site)),
        Value::Integer(i64::from(spec.keep_tree)),
        text(spec.dest_dir.as_ref()),
        text(spec.queue_id.as_ref()),
        match spec.schedule {
            Some(Schedule::At { minute, .. }) => Value::Text(crate::schedule::hhmm(minute)),
            _ => Value::Null,
        },
        Value::Integer(match spec.schedule {
            Some(Schedule::At { days, .. }) => i64::from(days),
            _ => 0,
        }),
        match spec.schedule {
            Some(Schedule::Every { minutes }) => Value::Integer(i64::from(minutes)),
            _ => Value::Null,
        },
        Value::Integer(i64::from(spec.new_only)),
        Value::Text(spec.kind.as_str().into()),
        match spec.kind {
            ProjectKind::Feed => Value::Integer(i64::from(spec.feed_first)),
            ProjectKind::Site => Value::Null,
        },
        Value::Text(
            if spec.video.is_some() {
                "videos"
            } else {
                "files"
            }
            .into(),
        ),
        video
            .and_then(|v| v.quality.to_sql())
            .map_or(Value::Null, Value::Text),
        video
            .filter(|v| !v.subtitles.is_empty())
            .map_or(Value::Null, |v| Value::Text(v.subtitles.join(","))),
        text(video.and_then(|v| v.title_filter.as_ref())),
    ])
}

/// Enregistre un nouveau projet ; son prochain lancement est calculé par l'appelant (`None`
/// pour un projet en pause).
pub fn create(
    conn: &Connection,
    spec: &ProjectSpec,
    next_run_at: Option<i64>,
    public_only: bool,
    paused: bool,
) -> Result<String, StoreError> {
    let (id, now) = (new_id(), now_ms());
    let p = spec_params(spec)?;
    conn.execute(
        &format!(
            "INSERT INTO projects ({COLUMNS})
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                     ?17, ?18, ?19, ?20, NULL, NULL, NULL, ?21, ?22, ?22, ?23, ?24, ?25, ?26,
                     NULL, NULL, NULL, NULL, NULL, ?27, ?28, ?29, ?30, NULL, ?31)"
        ),
        params![
            id,
            p[0],
            p[1],
            p[2],
            p[3],
            p[4],
            p[5],
            p[6],
            p[7],
            p[8],
            p[9],
            p[10],
            p[11],
            p[12],
            p[13],
            p[14],
            p[15],
            p[16],
            p[17],
            next_run_at,
            public_only,
            now,
            p[18],
            p[19],
            p[20],
            p[21],
            p[22],
            p[23],
            p[24],
            p[25],
            paused
        ],
    )?;
    Ok(id)
}

/// Remplace les réglages d'un projet et sa pause ; sa tâche, ses lancements et son origine
/// restent. Rend faux si le projet n'existe pas.
pub fn replace(
    conn: &Connection,
    id: &str,
    spec: &ProjectSpec,
    next_run_at: Option<i64>,
    paused: bool,
) -> Result<bool, StoreError> {
    let p = spec_params(spec)?;
    let changed = conn.execute(
        "UPDATE projects SET name = ?2, page_url = ?3, depth = ?4, max_pages = ?5, max_bytes = ?6,
                             exclude = ?7, same_folder = ?8, ignore_robots = ?9,
                             filter_ext = ?10, filter_regex = ?11, filter_min = ?12,
                             filter_max = ?13, copy_site = ?14, keep_tree = ?15, dest_dir = ?16,
                             queue_id = ?17, schedule_time = ?18, schedule_days = ?19,
                             next_run_at = ?20, updated_at = ?21, schedule_every = ?22,
                             new_only = ?23, kind = ?24, feed_first = ?25, feed_mode = ?26,
                             video_quality = ?27, video_subtitles = ?28, title_filter = ?29,
                             paused = ?30
         WHERE id = ?1",
        params![
            id,
            p[0],
            p[1],
            p[2],
            p[3],
            p[4],
            p[5],
            p[6],
            p[7],
            p[8],
            p[9],
            p[10],
            p[11],
            p[12],
            p[13],
            p[14],
            p[15],
            p[16],
            p[17],
            next_run_at,
            now_ms(),
            p[18],
            p[19],
            p[20],
            p[21],
            p[22],
            p[23],
            p[24],
            p[25],
            paused
        ],
    )?;
    Ok(changed == 1)
}

/// Supprime un projet (sa tâche et ses fichiers restent) ; faux s'il n'existait pas.
pub fn delete(conn: &Connection, id: &str) -> Result<bool, StoreError> {
    Ok(conn.execute("DELETE FROM projects WHERE id = ?1", [id])? == 1)
}

/// Un lancement : sa tâche (aucune pour un flux), son heure.
pub fn mark_run(
    conn: &Connection,
    id: &str,
    task_id: Option<&str>,
    at: i64,
) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE projects SET task_id = ?2, last_run_at = ?3 WHERE id = ?1",
        params![id, task_id, at],
    )?;
    Ok(())
}

/// Fin d'un passage d'un flux : son adresse (flux annoncé), ses validateurs, ce qu'il a
/// trouvé.
pub fn save_feed_pass(conn: &Connection, id: &str, pass: &FeedPass<'_>) -> Result<(), StoreError> {
    let (keep, etag, modified) = match pass.validators {
        Some((etag, modified)) => (false, etag, modified),
        None => (true, None, None),
    };
    conn.execute(
        "UPDATE projects SET page_url = COALESCE(?2, page_url),
                            feed_etag = CASE WHEN ?3 THEN feed_etag ELSE ?4 END,
                            feed_modified = CASE WHEN ?3 THEN feed_modified ELSE ?5 END,
                            feed_found = ?6, feed_error = ?7, feed_checked_at = ?8,
                            feed_title = CASE WHEN ?3 THEN feed_title ELSE ?9 END
         WHERE id = ?1",
        params![
            id,
            pass.announced,
            keep,
            etag,
            modified,
            pass.found,
            pass.error,
            pass.at,
            pass.title
        ],
    )?;
    Ok(())
}

/// Oublie ce qu'un flux a lu (validateurs, dernier passage, éléments vus) : son adresse a
/// changé, ou il est devenu une copie ; le prochain passage est un premier passage.
pub fn forget_feed(conn: &Connection, id: &str) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE projects SET feed_etag = NULL, feed_modified = NULL, feed_found = NULL,
                            feed_error = NULL, feed_checked_at = NULL, feed_title = NULL
         WHERE id = ?1",
        [id],
    )?;
    conn.execute("DELETE FROM feed_items WHERE project_id = ?1", [id])?;
    Ok(())
}

/// Un flux a-t-il déjà vu un élément ? Sinon, son prochain passage est le premier.
pub fn feed_seen_any(conn: &Connection, id: &str) -> Result<bool, StoreError> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM feed_items WHERE project_id = ?1)",
        [id],
        |r| r.get(0),
    )?)
}

/// Les clés de `keys` qu'un flux a déjà vues.
pub fn feed_seen(
    conn: &Connection,
    id: &str,
    keys: &[&str],
) -> Result<std::collections::HashSet<String>, StoreError> {
    let mut stmt =
        conn.prepare_cached("SELECT 1 FROM feed_items WHERE project_id = ?1 AND item_key = ?2")?;
    let mut seen = std::collections::HashSet::new();
    for key in keys {
        if stmt.exists(params![id, key])? {
            seen.insert((*key).to_owned());
        }
    }
    Ok(seen)
}

/// Note des éléments vus (`taken` : ses fichiers sont des tâches), en une transaction ; un
/// élément déjà noté le reste tel quel.
pub fn mark_feed_items(
    conn: &mut Connection,
    id: &str,
    items: &[(&str, bool)],
    at: i64,
) -> Result<(), StoreError> {
    let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    {
        let mut stmt = tx.prepare_cached(
            "INSERT OR IGNORE INTO feed_items (project_id, item_key, seen_at, taken)
             VALUES (?1, ?2, ?3, ?4)",
        )?;
        for (key, taken) in items {
            stmt.execute(params![id, key, at, taken])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Une occurrence sautée : la tâche du projet tournait encore.
pub fn mark_skipped(conn: &Connection, id: &str, at: i64) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE projects SET last_skipped_at = ?2 WHERE id = ?1",
        params![id, at],
    )?;
    Ok(())
}

/// Met en pause (prochain lancement effacé, programme gardé) ou reprend (prochain lancement
/// donné par l'appelant) ; faux si le projet n'existe pas.
pub fn set_paused(
    conn: &Connection,
    id: &str,
    paused: bool,
    next_run_at: Option<i64>,
) -> Result<bool, StoreError> {
    Ok(conn.execute(
        "UPDATE projects SET paused = ?2, next_run_at = ?3, updated_at = ?4 WHERE id = ?1",
        params![id, paused, next_run_at, now_ms()],
    )? == 1)
}

/// Le prochain lancement prévu ; sans lui (programme d'une seule fois, passé), le
/// programme s'efface.
pub fn set_next_run(conn: &Connection, id: &str, next: Option<i64>) -> Result<(), StoreError> {
    conn.execute(
        "UPDATE projects SET next_run_at = ?2,
                            schedule_time = CASE WHEN ?2 IS NULL THEN NULL ELSE schedule_time END,
                            schedule_days = CASE WHEN ?2 IS NULL THEN 0 ELSE schedule_days END,
                            schedule_every = CASE WHEN ?2 IS NULL THEN NULL
                                                  ELSE schedule_every END
         WHERE id = ?1",
        params![id, next],
    )?;
    Ok(())
}

/// Projets dus à l'instant `now` (millisecondes Unix), du plus ancien prévu au plus récent.
pub fn due(conn: &Connection, now: i64) -> Result<Vec<Project>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM projects
         WHERE next_run_at IS NOT NULL AND next_run_at <= ?1 AND NOT paused
         ORDER BY next_run_at, id"
    ))?;
    let rows = stmt
        .query_map([now], read)?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

/// Le plus proche lancement prévu, s'il y en a un.
pub fn next_due(conn: &Connection) -> Result<Option<i64>, StoreError> {
    Ok(conn.query_row(
        "SELECT MIN(next_run_at) FROM projects WHERE next_run_at IS NOT NULL AND NOT paused",
        [],
        |r| r.get(0),
    )?)
}

#[cfg(test)]
mod tests;
