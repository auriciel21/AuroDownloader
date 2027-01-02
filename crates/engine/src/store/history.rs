//! Historique des téléchargements (F-35, SPEC §5.4), devenu la bibliothèque (F-45, SPEC
//! §7.23) : une ligne par fin de tâche (terminée, en échec ou annulée), qui survit au retrait
//! de la tâche, avec son adresse d'origine, sa page source, ses tags et sa note. Lecture des
//! plus récentes d'abord, avec recherche et pages ; effacement, tout, avant une date, ou au
//! bout de la durée de conservation.
//!
//! L'adresse et la page ne vont jamais dans un journal ni dans le diagnostic (SPEC §8.2).

use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use super::StoreError;

/// Une entrée de l'historique.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub id: String,
    /// Tâche d'origine ; elle peut avoir été retirée depuis.
    pub task_id: Option<String>,
    pub display_name: String,
    /// Chemin du fichier final (tâche terminée) ; il suit « Déplacer/Renommer ».
    pub final_path: Option<String>,
    pub total_bytes: Option<u64>,
    /// Nom d'hôte de l'adresse.
    pub source_host: Option<String>,
    /// `completed`, `failed` ou `cancelled`.
    pub final_state: String,
    /// Empreinte SHA-256 vérifiée à la fin (F-11), s'il y en avait une.
    pub sha256: Option<String>,
    /// Millisecondes Unix.
    pub finished_at: i64,
    /// Adresse d'origine, entière (SPEC §7.23) : la source préférée de la tâche (lien magnet
    /// d'un torrent, page d'une vidéo ou d'une copie de site). Absente des entrées d'avant la
    /// migration 22 dont la tâche était déjà retirée.
    pub url: Option<String>,
    /// Page où le lien a été trouvé : celle d'un plugin, sinon le `Referer` donné à l'ajout.
    pub page_url: Option<String>,
    /// Tags, dans l'ordre alphabétique.
    pub tags: Vec<String>,
    pub note: Option<String>,
    /// Sorte de la tâche (`http`, `torrent`, `media`, `site`) ; absente d'une entrée d'avant la
    /// migration 24 dont la tâche était déjà retirée.
    pub kind: Option<String>,
    /// Verdict de l'analyse antivirus du fichier (SPEC §7.26, migration 34).
    pub scan: Option<super::scan::ScanView>,
    /// Mis à la corbeille par une règle (SPEC §7.33, migration 40) : quand, et son nom.
    pub trashed: Option<(i64, String)>,
    /// Fichiers contenus qui répondent à la recherche ([`list`] avec `search`, SPEC §7.37).
    pub inside: Option<super::contents::Inside>,
}

/// Position dans la liste, après laquelle reprend la page suivante : la date de fin et
/// l'identifiant de la dernière entrée lue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub finished_at: i64,
    pub id: String,
}

impl Cursor {
    /// Forme échangée par le protocole : « date:identifiant ».
    pub fn text(&self) -> String {
        format!("{}:{}", self.finished_at, self.id)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let (at, id) = text.split_once(':')?;
        Some(Cursor {
            finished_at: at.parse().ok()?,
            id: id.to_owned(),
        })
    }
}

/// Filtre de lecture de l'historique.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryFilter {
    /// Texte cherché, sans égard à la casse (lettres ASCII), dans le nom, le chemin, l'hôte,
    /// l'adresse, la page, la note et les tags.
    pub query: Option<String>,
    /// Texte à syntaxe (phase 9, SPEC §7.23, « Recherche à syntaxe ») : termes lus par
    /// `search::parse`, tous exigés, en plus des autres filtres.
    pub search: Option<String>,
    /// Seulement les entrées qui ont ce tag (casse des lettres ASCII ignorée).
    pub tag: Option<String>,
    /// Seulement les entrées finies strictement avant (millisecondes Unix).
    pub before: Option<i64>,
    /// Seulement les entrées finies à partir de cette date (millisecondes Unix).
    pub after: Option<i64>,
    /// Taille au moins, et au plus, en octets (une entrée de taille inconnue est écartée).
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// Site : l'hôte lui-même ou l'un de ses sous-domaines (casse ignorée).
    pub host: Option<String>,
    /// Types de fichier (`rules::CATEGORIES`) ; vide : tous.
    pub types: Vec<String>,
    /// États de fin (`completed`, `failed`, `cancelled`) ; vide : tous.
    pub states: Vec<String>,
    /// Seulement les doublons : entrées dont la SHA-256 est aussi celle d'une autre, à un
    /// autre chemin (F-46, audit B3).
    pub duplicates: bool,
    /// Seulement les entrées de cette SHA-256 (hexadécimal, casse ignorée) : les copies
    /// d'un même fichier (F-46).
    pub sha256: Option<String>,
    /// Seulement les entrées de cette tâche (une par fin ; SPEC §4.4, phase 11).
    pub task_id: Option<String>,
    /// Suite d'une page précédente.
    pub cursor: Option<Cursor>,
    pub limit: Option<u32>,
}

/// Plus grand nombre de tags d'une entrée.
pub const MAX_TAGS: usize = 32;
/// Plus long tag, en caractères.
pub const MAX_TAG_CHARS: usize = 64;
/// Plus longue note, en caractères.
pub const MAX_NOTE_CHARS: usize = 4000;

/// Tags donnés par l'utilisateur, nettoyés : espaces de bord retirés, vides ignorés,
/// doublons (casse ignorée) gardés une fois. Refusés : plus de [`MAX_TAGS`], un tag de plus
/// de [`MAX_TAG_CHARS`] caractères, une virgule (séparateur de la CLI) ou un caractère de
/// contrôle.
pub fn clean_tags(tags: &[String]) -> Result<Vec<String>, String> {
    let mut kept: Vec<String> = Vec::new();
    for tag in tags {
        let tag = tag.trim();
        if tag.is_empty() {
            continue;
        }
        if tag.chars().count() > MAX_TAG_CHARS {
            return Err(format!("tag de plus de {MAX_TAG_CHARS} caractères"));
        }
        if tag.contains(',') || tag.chars().any(char::is_control) {
            return Err("tag avec une virgule ou un caractère de contrôle".into());
        }
        if !kept.iter().any(|k| k.eq_ignore_ascii_case(tag)) {
            kept.push(tag.to_owned());
        }
    }
    if kept.len() > MAX_TAGS {
        return Err(format!("plus de {MAX_TAGS} tags"));
    }
    kept.sort_by_key(|t| t.to_lowercase());
    Ok(kept)
}

/// Note donnée par l'utilisateur, nettoyée : espaces de bord retirés, vide pour aucune.
/// Refusée : plus de [`MAX_NOTE_CHARS`] caractères, ou un caractère de contrôle autre qu'un
/// saut de ligne ou une tabulation.
pub fn clean_note(note: &str) -> Result<Option<String>, String> {
    let note = note.trim();
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(format!("note de plus de {MAX_NOTE_CHARS} caractères"));
    }
    if note
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err("note avec un caractère de contrôle".into());
    }
    Ok((!note.is_empty()).then(|| note.to_owned()))
}

/// Adresse d'origine et page source d'une tâche, pour son entrée (SPEC §7.23) : la source de
/// rang le plus faible ; la page d'un plugin, sinon celle donnée par l'extension (SPEC
/// §7.13 bis), sinon le `Referer` en clair de ses en-têtes.
pub fn origin(
    conn: &Connection,
    task_id: &str,
) -> Result<(Option<String>, Option<String>), StoreError> {
    let url: Option<String> = conn
        .query_row(
            "SELECT url FROM sources WHERE task_id = ?1 ORDER BY rank, id LIMIT 1",
            [task_id],
            |r| r.get(0),
        )
        .optional()?;
    let page: Option<String> = conn
        .query_row(
            "SELECT COALESCE(
               (SELECT COALESCE(plugin_page, page_url) FROM tasks WHERE id = ?1),
               (SELECT value FROM task_headers
                 WHERE task_id = ?1 AND lower(name) = 'referer' AND value IS NOT NULL))",
            [task_id],
            |r| r.get(0),
        )
        .optional()?
        .flatten();
    // Jamais un mot de passe dans la bibliothèque, rendue à toute portée (audit B2 de la
    // 0.2.0) : une adresse n'en porte plus depuis la 0.2.1, un `Referer` pourrait.
    let clean = |u: Option<String>| {
        u.map(|u| match crate::net::split_credentials(&u) {
            Ok((clean, Some(_))) => clean,
            _ => u,
        })
    };
    Ok((clean(url), clean(page)))
}

/// Dernière entrée terminée téléchargée depuis cette adresse, comparée telle quelle
/// (« déjà téléchargé » à l'ajout, F-46, SPEC §7.23).
pub fn downloaded(conn: &Connection, url: &str) -> Result<Option<HistoryRow>, StoreError> {
    latest(conn, "url = ?1 AND final_state = 'completed'", params![url])
}

/// Dernière entrée terminée de ce nom et de cette taille (« déjà téléchargé » à la
/// préparation, F-46, SPEC §7.23).
pub fn same_file(
    conn: &Connection,
    name: &str,
    size: u64,
) -> Result<Option<HistoryRow>, StoreError> {
    latest(
        conn,
        "display_name = ?1 AND total_bytes = ?2 AND final_state = 'completed'",
        params![name, i64::try_from(size).unwrap_or(i64::MAX)],
    )
}

fn latest(
    conn: &Connection,
    condition: &str,
    values: impl rusqlite::Params,
) -> Result<Option<HistoryRow>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "{SELECT} WHERE {condition} ORDER BY finished_at DESC, id DESC LIMIT 1"
    ))?;
    let row = stmt.query_row(values, raw_row).optional()?;
    row.map(|raw| finish_row(conn, raw)).transpose()
}

/// Entrées qui ont des tags ou une note, les plus anciennes d'abord (export des réglages,
/// SPEC §7.27).
pub fn annotated(conn: &Connection) -> Result<Vec<HistoryRow>, StoreError> {
    let mut stmt = conn.prepare(&format!(
        "{SELECT}
         WHERE note IS NOT NULL
            OR EXISTS (SELECT 1 FROM history_tags t WHERE t.history_id = history.id)
         ORDER BY finished_at, id"
    ))?;
    let rows = stmt
        .query_map([], raw_row)?
        .collect::<Result<Vec<_>, _>>()?;
    rows.into_iter().map(|raw| finish_row(conn, raw)).collect()
}

/// Clé d'une entrée importée (SPEC §7.27) : SHA-256, adresse, nom.
pub type LibraryKey = (Option<String>, Option<String>, Option<String>);

/// L'entrée qui correspond à une entrée importée (SPEC §7.27) : de même SHA-256 d'abord,
/// sinon de même adresse. Plusieurs copies d'un même fichier (doublons, F-46) se
/// départagent par l'adresse puis par le nom (audit de la phase 9, essai de migration) ;
/// à égalité, la plus récente.
pub fn matching(
    conn: &Connection,
    sha256: Option<&str>,
    url: Option<&str>,
    name: Option<&str>,
) -> Result<Option<HistoryRow>, StoreError> {
    let mut tries: Vec<(&str, Vec<&str>)> = Vec::new();
    if let Some(sha256) = sha256 {
        if let (Some(url), Some(name)) = (url, name) {
            tries.push((
                "sha256 = ?1 AND url = ?2 AND display_name = ?3",
                vec![sha256, url, name],
            ));
        }
        if let Some(url) = url {
            tries.push(("sha256 = ?1 AND url = ?2", vec![sha256, url]));
        }
        if let Some(name) = name {
            tries.push(("sha256 = ?1 AND display_name = ?2", vec![sha256, name]));
        }
        tries.push(("sha256 = ?1", vec![sha256]));
    }
    if let Some(url) = url {
        if let Some(name) = name {
            tries.push(("url = ?1 AND display_name = ?2", vec![url, name]));
        }
        tries.push(("url = ?1", vec![url]));
    }
    for (condition, values) in tries {
        if let Some(row) = latest(conn, condition, rusqlite::params_from_iter(values))? {
            return Ok(Some(row));
        }
    }
    Ok(None)
}

/// Une entrée, si elle existe.
pub fn get(conn: &Connection, id: &str) -> Result<Option<HistoryRow>, StoreError> {
    let mut stmt = conn.prepare(&format!("{SELECT} WHERE id = ?1"))?;
    let row = stmt.query_row([id], raw_row).optional()?;
    row.map(|raw| finish_row(conn, raw)).transpose()
}

/// L'entrée la plus récente d'une tâche, s'il y en a une.
pub fn id_for_task(conn: &Connection, task_id: &str) -> Result<Option<String>, StoreError> {
    Ok(conn
        .query_row(
            "SELECT id FROM history WHERE task_id = ?1 ORDER BY finished_at DESC, id DESC LIMIT 1",
            [task_id],
            |row| row.get(0),
        )
        .optional()?)
}

const SELECT: &str = "SELECT id, task_id, display_name, final_path, total_bytes, source_host,
                             final_state, sha256, finished_at, url, page_url, note, kind,
                             CASE WHEN scan_state IS NULL THEN NULL
                                  ELSE json_array(scan_state, scan_detail, scan_at,
                                                  scan_antivirus) END,
                             trashed_at, trashed_rule
                      FROM history";

type RawRow = (HistoryRow, Option<i64>, Option<String>);

fn raw_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RawRow> {
    Ok((
        HistoryRow {
            id: r.get(0)?,
            task_id: r.get(1)?,
            display_name: r.get(2)?,
            final_path: r.get(3)?,
            total_bytes: None,
            source_host: r.get(5)?,
            final_state: r.get(6)?,
            sha256: r.get(7)?,
            finished_at: r.get(8)?,
            url: r.get(9)?,
            page_url: r.get(10)?,
            tags: Vec::new(),
            note: r.get(11)?,
            kind: r.get(12)?,
            scan: None,
            trashed: match r.get::<_, Option<i64>>(14)? {
                Some(at) => Some((at, r.get::<_, Option<String>>(15)?.unwrap_or_default())),
                None => None,
            },
            inside: None,
        },
        r.get(4)?,
        r.get(13)?,
    ))
}

/// Taille vérifiée, et tags de l'entrée.
fn finish_row(
    conn: &Connection,
    (mut entry, total, scan): RawRow,
) -> Result<HistoryRow, StoreError> {
    entry.scan = super::scan::ScanView::from_column(scan.as_deref())?;
    entry.total_bytes = total
        .map(|t| {
            u64::try_from(t)
                .map_err(|_| StoreError::BadValue(format!("historique {} : taille", entry.id)))
        })
        .transpose()?;
    let mut stmt = conn.prepare_cached(
        "SELECT tag FROM history_tags WHERE history_id = ?1 ORDER BY lower(tag), tag",
    )?;
    entry.tags = stmt
        .query_map([&entry.id], |r| r.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(entry)
}

/// Entrées de l'historique, les plus récentes d'abord.
pub fn list(conn: &Connection, filter: &HistoryFilter) -> Result<Vec<HistoryRow>, StoreError> {
    let (conditions, values) = filter_sql(filter);
    let mut stmt = conn.prepare(&format!(
        "{SELECT}
         WHERE {conditions}
         ORDER BY finished_at DESC, id DESC
         LIMIT ?5"
    ))?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(values), raw_row)?
        .collect::<Result<Vec<_>, _>>()?;
    let terms = filter
        .search
        .as_deref()
        .map(crate::search::parse)
        .unwrap_or_default();
    rows.into_iter()
        .map(|raw| {
            let mut entry = finish_row(conn, raw)?;
            if !terms.is_empty() {
                entry.inside = {
                    let mut own = vec![entry.display_name.as_str()];
                    own.extend(
                        [
                            &entry.final_path,
                            &entry.source_host,
                            &entry.url,
                            &entry.page_url,
                            &entry.note,
                        ]
                        .into_iter()
                        .filter_map(|f| f.as_deref()),
                    );
                    own.extend(entry.tags.iter().map(String::as_str));
                    super::contents::inside(conn, &entry.id, &terms, &own)?
                };
            }
            Ok(entry)
        })
        .collect()
}

/// Conditions de [`list`] (et de [`stats`]) et leurs valeurs : les [`FIXED_VALUES`] fixes
/// (`?5` : la limite, que seule [`list`] lit), puis celles de la recherche à syntaxe.
fn filter_sql(filter: &HistoryFilter) -> (String, Vec<Value>) {
    let mut values: Vec<Value> = Vec::new();
    let search = filter
        .search
        .as_deref()
        .map(|text| search_sql(&crate::search::parse(text), super::now_ms(), &mut values))
        .unwrap_or_default();
    // `instr` plutôt que `LIKE` : ni `%` ni `_` à échapper dans le texte cherché.
    let conditions = format!(
        "(?1 IS NULL
                OR instr(lower(display_name), lower(?1)) > 0
                OR instr(lower(COALESCE(final_path, '')), lower(?1)) > 0
                OR instr(lower(COALESCE(source_host, '')), lower(?1)) > 0
                OR instr(lower(COALESCE(url, '')), lower(?1)) > 0
                OR instr(lower(COALESCE(page_url, '')), lower(?1)) > 0
                OR instr(lower(COALESCE(note, '')), lower(?1)) > 0
                OR EXISTS (SELECT 1 FROM history_tags t
                            WHERE t.history_id = history.id
                              AND instr(lower(t.tag), lower(?1)) > 0))
           AND (?2 IS NULL OR finished_at < ?2)
           AND (?3 IS NULL OR finished_at < ?3 OR (finished_at = ?3 AND id < ?4))
           AND (?6 IS NULL OR EXISTS (SELECT 1 FROM history_tags t
                                       WHERE t.history_id = history.id
                                         AND lower(t.tag) = lower(?6)))
           AND (?7 IS NULL OR finished_at >= ?7)
           AND (?8 IS NULL OR total_bytes >= ?8)
           AND (?9 IS NULL OR total_bytes <= ?9)
           AND (?10 IS NULL OR lower(COALESCE(source_host, '')) = lower(?10)
                OR lower(COALESCE(source_host, '')) LIKE '%.' || lower(?10) ESCAPE '!')
           AND (?11 IS NULL OR auro_category(display_name)
                               IN (SELECT value FROM json_each(?11)))
           AND (?12 IS NULL OR final_state IN (SELECT value FROM json_each(?12)))
           AND (?13 = 0 OR {DUPLICATE})
           AND (?14 IS NULL OR sha256 = lower(?14))
           AND (?15 IS NULL OR task_id = ?15)
           {search}"
    );
    let query = filter.query.as_deref().filter(|q| !q.trim().is_empty());
    let tag = filter
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty());
    let limit = filter.limit.map_or(-1, i64::from);
    let size = |s: Option<u64>| s.map(|n| i64::try_from(n).unwrap_or(i64::MAX));
    // Site : sans point de tête ; `%` et `_` (absents d'un nom d'hôte valide) échappés.
    let host = filter
        .host
        .as_deref()
        .map(|h| h.trim().trim_start_matches('.'))
        .filter(|h| !h.is_empty())
        .map(|h| h.replace('!', "!!").replace('%', "!%").replace('_', "!_"));
    let list = |items: &[String]| {
        (!items.is_empty()).then(|| serde_json::Value::from(items.to_vec()).to_string())
    };
    let text = |t: Option<&str>| t.map_or(Value::Null, |t| Value::Text(t.to_owned()));
    let int = |n: Option<i64>| n.map_or(Value::Null, Value::Integer);
    let fixed = [
        text(query),
        int(filter.before),
        int(filter.cursor.as_ref().map(|c| c.finished_at)),
        text(filter.cursor.as_ref().map(|c| c.id.as_str())),
        Value::Integer(limit),
        text(tag),
        int(filter.after),
        int(size(filter.min_size)),
        int(size(filter.max_size)),
        text(host.as_deref()),
        text(list(&filter.types).as_deref()),
        text(list(&filter.states).as_deref()),
        Value::Integer(i64::from(filter.duplicates)),
        text(
            filter
                .sha256
                .as_deref()
                .map(str::trim)
                .filter(|h| !h.is_empty()),
        ),
        text(filter.task_id.as_deref()),
    ];
    // Les valeurs de la recherche à syntaxe suivent les 15 fixes (`search_sql` numérote à
    // partir de 16).
    (conditions, fixed.into_iter().chain(values).collect())
}

/// Un groupe des statistiques (SPEC §7.23, « Statistiques ») : entrées terminées.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatsGroup {
    /// Nombre d'entrées.
    pub count: u64,
    /// Somme des tailles connues (une taille inconnue compte dans `count` seulement).
    pub bytes: u64,
    /// Octets et millisecondes des entrées de taille et de durée active connues, hors copies
    /// de sites : la vitesse moyenne du groupe.
    timed_bytes: u64,
    timed_ms: u64,
}

impl StatsGroup {
    fn add(&mut self, row: &StatsRow) {
        self.count += 1;
        if let Some(bytes) = row.bytes {
            self.bytes = self.bytes.saturating_add(bytes);
        }
        if let (Some(bytes), Some(ms)) = (row.bytes, row.active_ms)
            && ms > 0
            && row.kind.as_deref() != Some("site")
        {
            self.timed_bytes = self.timed_bytes.saturating_add(bytes);
            self.timed_ms = self.timed_ms.saturating_add(ms);
        }
    }

    fn merge(&mut self, other: &StatsGroup) {
        self.count += other.count;
        self.bytes = self.bytes.saturating_add(other.bytes);
        self.timed_bytes = self.timed_bytes.saturating_add(other.timed_bytes);
        self.timed_ms = self.timed_ms.saturating_add(other.timed_ms);
    }

    /// Vitesse moyenne, en octets par seconde : somme des tailles sur somme des durées ;
    /// `None` sans aucune entrée mesurée.
    pub fn bytes_per_second(&self) -> Option<u64> {
        (self.timed_ms > 0).then(|| {
            let speed = u128::from(self.timed_bytes) * 1000 / u128::from(self.timed_ms);
            u64::try_from(speed).unwrap_or(u64::MAX)
        })
    }
}

/// Mois des statistiques : « AAAA-MM », ou `None` pour « avant » (mois plus anciens que les
/// [`STATS_MONTHS`] gardés).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthStats {
    pub month: Option<String>,
    pub group: StatsGroup,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeStats {
    /// Type de l'application (`rules::CATEGORIES`).
    pub category: String,
    pub group: StatsGroup,
}

/// Site des statistiques : un hôte ; ou `None` avec `other` pour « autres sites » (au-delà
/// des [`STATS_SITES`] gardés), `None` sans `other` pour « sans site ».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteStats {
    pub host: Option<String>,
    pub other: bool,
    pub group: StatsGroup,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stats {
    pub total: StatsGroup,
    /// Les plus récents d'abord, puis « avant ».
    pub months: Vec<MonthStats>,
    /// Du plus gros volume au plus petit.
    pub types: Vec<TypeStats>,
    /// Du plus gros volume au plus petit, puis « autres sites », puis « sans site ».
    pub sites: Vec<SiteStats>,
}

/// Mois gardés un par un ; les plus anciens vont dans « avant ».
pub const STATS_MONTHS: usize = 12;
/// Sites gardés un par un ; les autres vont dans « autres sites ».
pub const STATS_SITES: usize = 10;

struct StatsRow {
    month: String,
    category: String,
    host: Option<String>,
    bytes: Option<u64>,
    active_ms: Option<u64>,
    kind: Option<String>,
}

/// Statistiques de la bibliothèque (phase 9, SPEC §7.23, « Statistiques ») : les entrées
/// terminées que garde `filter` (ni curseur ni limite), groupées par mois de fin (heure
/// locale du moteur), par type et par site.
pub fn stats(conn: &Connection, filter: &HistoryFilter) -> Result<Stats, StoreError> {
    let filter = HistoryFilter {
        cursor: None,
        limit: None,
        ..filter.clone()
    };
    let (conditions, values) = filter_sql(&filter);
    let mut stmt = conn.prepare(&format!(
        "SELECT strftime('%Y-%m', finished_at / 1000, 'unixepoch', 'localtime'),
                auro_category(display_name), lower(source_host), total_bytes, active_ms, kind
         FROM history
         WHERE final_state = 'completed' AND {conditions}"
    ))?;
    let unsigned = |n: Option<i64>| n.and_then(|n| u64::try_from(n).ok());
    let rows = stmt
        .query_map(rusqlite::params_from_iter(values), |r| {
            Ok(StatsRow {
                month: r.get(0)?,
                category: r.get(1)?,
                host: r.get::<_, Option<String>>(2)?.filter(|h| !h.is_empty()),
                bytes: unsigned(r.get(3)?),
                active_ms: unsigned(r.get(4)?),
                kind: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut total = StatsGroup::default();
    let mut months: std::collections::BTreeMap<String, StatsGroup> = Default::default();
    let mut types: std::collections::BTreeMap<String, StatsGroup> = Default::default();
    let mut hosts: std::collections::BTreeMap<String, StatsGroup> = Default::default();
    let mut no_site = StatsGroup::default();
    for row in &rows {
        total.add(row);
        months.entry(row.month.clone()).or_default().add(row);
        types.entry(row.category.clone()).or_default().add(row);
        match &row.host {
            Some(host) => hosts.entry(host.clone()).or_default().add(row),
            None => no_site.add(row),
        }
    }

    // Mois : les plus récents d'abord ; au-delà des 12, une ligne « avant ».
    let mut month_rows: Vec<MonthStats> = Vec::new();
    let mut before = StatsGroup::default();
    for (i, (month, group)) in months.into_iter().rev().enumerate() {
        if i < STATS_MONTHS {
            month_rows.push(MonthStats {
                month: Some(month),
                group,
            });
        } else {
            before.merge(&group);
        }
    }
    if before.count > 0 {
        month_rows.push(MonthStats {
            month: None,
            group: before,
        });
    }

    // Types et sites : plus gros volume d'abord, puis plus d'entrées, puis par nom.
    let by_volume =
        |a: &StatsGroup, b: &StatsGroup| b.bytes.cmp(&a.bytes).then(b.count.cmp(&a.count));
    let mut type_rows: Vec<TypeStats> = types
        .into_iter()
        .map(|(category, group)| TypeStats { category, group })
        .collect();
    type_rows.sort_by(|a, b| by_volume(&a.group, &b.group).then(a.category.cmp(&b.category)));

    let mut site_list: Vec<(String, StatsGroup)> = hosts.into_iter().collect();
    site_list.sort_by(|a, b| by_volume(&a.1, &b.1).then(a.0.cmp(&b.0)));
    let mut site_rows: Vec<SiteStats> = Vec::new();
    let mut others = StatsGroup::default();
    for (i, (host, group)) in site_list.into_iter().enumerate() {
        if i < STATS_SITES {
            site_rows.push(SiteStats {
                host: Some(host),
                other: false,
                group,
            });
        } else {
            others.merge(&group);
        }
    }
    if others.count > 0 {
        site_rows.push(SiteStats {
            host: None,
            other: true,
            group: others,
        });
    }
    if no_site.count > 0 {
        site_rows.push(SiteStats {
            host: None,
            other: false,
            group: no_site,
        });
    }
    Ok(Stats {
        total,
        months: month_rows,
        types: type_rows,
        sites: site_rows,
    })
}

/// Doublon : le même contenu à un autre chemin. Un fichier retéléchargé au même endroit
/// n'est pas le doublon de lui-même (audit B3).
const DUPLICATE: &str = "(sha256 IS NOT NULL
      AND EXISTS (SELECT 1 FROM history d
                   WHERE d.sha256 = history.sha256 AND d.id <> history.id
                     AND d.final_path IS NOT history.final_path))";

/// Nombre de paramètres fixes de [`list`] ; ceux de la recherche à syntaxe suivent.
const FIXED_VALUES: usize = 15;

/// Conditions de la recherche à syntaxe (SPEC §7.23), une par terme, chacune précédée de
/// `AND` ; leurs valeurs vont dans `values`, numérotées après les [`FIXED_VALUES`] fixes.
/// Jamais une valeur dans le texte SQL. `now` : maintenant, en millisecondes (durées
/// `depuis:30j`).
fn search_sql(terms: &[crate::search::Term], now: i64, values: &mut Vec<Value>) -> String {
    use crate::search::{What, When};
    fn bind(values: &mut Vec<Value>, v: Value) -> String {
        values.push(v);
        format!("?{}", FIXED_VALUES + values.len())
    }
    let json_list = |items: Vec<String>| Value::Text(serde_json::Value::from(items).to_string());
    let mut sql = String::new();
    for term in terms {
        let condition = match &term.what {
            What::Text(t) => {
                let p = bind(values, Value::Text(t.clone()));
                let fields = [
                    "display_name",
                    "COALESCE(final_path, '')",
                    "COALESCE(source_host, '')",
                    "COALESCE(url, '')",
                    "COALESCE(page_url, '')",
                    "COALESCE(note, '')",
                ];
                let mut parts: Vec<String> = fields
                    .iter()
                    .map(|f| format!("instr(auro_fold({f}), {p}) > 0"))
                    .collect();
                parts.push(format!(
                    "EXISTS (SELECT 1 FROM history_tags t WHERE t.history_id = history.id
                              AND instr(auro_fold(t.tag), {p}) > 0)"
                ));
                // Fichiers contenus (SPEC §7.37) ; une exclusion ne regarde que l'entrée.
                if !term.not {
                    parts.push(in_files(&p));
                }
                format!("({})", parts.join(" OR "))
            }
            What::Site(sites) => {
                let parts: Vec<String> = sites
                    .iter()
                    .map(|h| {
                        let same = bind(values, Value::Text(h.clone()));
                        let escaped = h.replace('!', "!!").replace('%', "!%").replace('_', "!_");
                        let below = bind(values, Value::Text(escaped));
                        format!(
                            "lower(COALESCE(source_host, '')) = {same}
                             OR lower(COALESCE(source_host, '')) LIKE '%.' || {below} ESCAPE '!'"
                        )
                    })
                    .collect();
                format!("({})", parts.join(" OR "))
            }
            What::Tag(tags) => {
                let p = bind(values, json_list(tags.clone()));
                format!(
                    "EXISTS (SELECT 1 FROM history_tags t WHERE t.history_id = history.id
                              AND auro_fold(t.tag) IN (SELECT value FROM json_each({p})))"
                )
            }
            What::Type(types) => {
                let p = bind(
                    values,
                    json_list(types.iter().map(|t| (*t).to_owned()).collect()),
                );
                format!("auro_category(display_name) IN (SELECT value FROM json_each({p}))")
            }
            What::Ext(exts) => {
                // Fin du nom après un point, comme `endsWith` de la page.
                let parts: Vec<String> = exts
                    .iter()
                    .map(|e| {
                        let tail = format!(".{e}");
                        let n = bind(values, Value::Integer(tail.chars().count() as i64));
                        let p = bind(values, Value::Text(tail));
                        format!("substr(auro_fold(display_name), -{n}) = {p}")
                    })
                    .collect();
                format!("({})", parts.join(" OR "))
            }
            // Fichiers contenus (SPEC §7.37) ; le nom de l'entrée quand elle n'en a pas la
            // liste : un seul fichier. Une copie de site sans liste n'en est pas un.
            What::File(names) => {
                let parts: Vec<String> = names
                    .iter()
                    .map(|n| {
                        let p = bind(values, Value::Text(n.clone()));
                        format!(
                            "{} OR (kind IS NOT 'site'
                              AND instr(auro_fold(display_name), {p}) > 0
                              AND NOT EXISTS (SELECT 1 FROM history_files f
                                               WHERE f.history_id = history.id))",
                            in_files(&p)
                        )
                    })
                    .collect();
                format!("({})", parts.join(" OR "))
            }
            What::Size(cmp, bytes) => {
                let p = bind(
                    values,
                    Value::Integer(i64::try_from(*bytes).unwrap_or(i64::MAX)),
                );
                format!("total_bytes {} {p}", cmp.sql())
            }
            What::Since(when) | What::Before(when) => {
                let op = if matches!(term.what, What::Since(_)) {
                    ">="
                } else {
                    "<"
                };
                match when {
                    When::Days(days) => {
                        let ago = i64::try_from(*days)
                            .unwrap_or(i64::MAX)
                            .saturating_mul(86_400_000);
                        let p = bind(values, Value::Integer(now.saturating_sub(ago)));
                        format!("finished_at {op} {p}")
                    }
                    // Début du jour à l'heure locale du moteur (« utc » : la valeur est
                    // locale, convertie en temps universel).
                    When::Date { .. } => {
                        let p = bind(values, Value::Text(when.date_text().unwrap_or_default()));
                        format!("finished_at {op} unixepoch({p}, 'utc') * 1000")
                    }
                }
            }
            What::State(states) => {
                let p = bind(
                    values,
                    json_list(states.iter().map(|s| (*s).to_owned()).collect()),
                );
                format!("final_state IN (SELECT value FROM json_each({p}))")
            }
            What::Duplicate => DUPLICATE.to_owned(),
            // Verdict de l'analyse antivirus (SPEC §7.26) ; `none` : jamais analysé.
            What::Scan(states) => {
                let mut parts = Vec::new();
                let verdicts: Vec<String> = states
                    .iter()
                    .filter(|s| **s != "none")
                    .map(|s| (*s).to_owned())
                    .collect();
                if !verdicts.is_empty() {
                    let p = bind(values, json_list(verdicts));
                    parts.push(format!(
                        "COALESCE(scan_state, '') IN (SELECT value FROM json_each({p}))"
                    ));
                }
                if states.contains(&"none") {
                    parts.push("scan_state IS NULL".to_owned());
                }
                format!("({})", parts.join(" OR "))
            }
        };
        if term.not {
            sql.push_str(&format!("\n           AND NOT ({condition})"));
        } else {
            sql.push_str(&format!("\n           AND ({condition})"));
        }
    }
    sql
}

/// Condition : un fichier contenu de l'entrée a le texte `p` (paramètre) dans son chemin.
fn in_files(p: &str) -> String {
    format!(
        "EXISTS (SELECT 1 FROM history_files f WHERE f.history_id = history.id
                  AND instr(auro_fold(f.names), {p}) > 0)"
    )
}

/// Ce que l'utilisateur change d'une entrée (`history.update`) : ses tags, sa note
/// (`Some(None)` l'efface). Les valeurs sont déjà nettoyées ([`clean_tags`],
/// [`clean_note`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HistoryChange {
    pub tags: Option<Vec<String>>,
    pub note: Option<Option<String>>,
}

/// Change les tags ou la note d'une entrée ; rend l'entrée, ou `None` si elle n'existe pas.
pub fn update(
    conn: &mut Connection,
    id: &str,
    change: &HistoryChange,
) -> Result<Option<HistoryRow>, StoreError> {
    // Écriture prise d'emblée : une transaction ouverte par une lecture ne peut plus écrire
    // si une autre connexion a écrit entre-temps (SQLITE_BUSY, sans attente).
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let found = tx
        .query_row("SELECT 1 FROM history WHERE id = ?1", [id], |_| Ok(()))
        .optional()?
        .is_some();
    if !found {
        return Ok(None);
    }
    if let Some(tags) = &change.tags {
        tx.execute("DELETE FROM history_tags WHERE history_id = ?1", [id])?;
        for tag in tags {
            tx.execute(
                "INSERT OR IGNORE INTO history_tags (history_id, tag) VALUES (?1, ?2)",
                params![id, tag],
            )?;
        }
    }
    if let Some(note) = &change.note {
        tx.execute(
            "UPDATE history SET note = ?2 WHERE id = ?1",
            params![id, note],
        )?;
    }
    tx.commit()?;
    get(conn, id)
}

/// Nouvel emplacement du fichier d'une entrée (« Le retrouver… », SPEC §7.23), déjà
/// vérifié par l'appelant ; rend l'entrée, ou `None` si elle n'existe pas. `sha256` :
/// l'empreinte du fichier accepté pour une entrée qui n'en avait pas (faite avant la 0.2.0,
/// audit B4) ; les doublons et la corbeille portent ensuite sur ce contenu-là.
pub fn relocate(
    conn: &Connection,
    id: &str,
    path: &str,
    sha256: Option<&str>,
) -> Result<Option<HistoryRow>, StoreError> {
    conn.execute(
        "UPDATE history SET final_path = ?2, sha256 = COALESCE(sha256, ?3),
                            trashed_at = NULL, trashed_rule = NULL
          WHERE id = ?1",
        params![id, path, sha256],
    )?;
    get(conn, id)
}

/// Efface l'historique, entièrement, ou seulement les entrées finies avant `before`
/// (millisecondes Unix) ; renvoie le nombre d'entrées effacées. Les tâches ne sont pas
/// touchées ; les tags partent avec leur entrée.
pub fn clear(conn: &Connection, before: Option<i64>) -> Result<u64, StoreError> {
    let removed = conn.execute(
        "DELETE FROM history WHERE ?1 IS NULL OR finished_at < ?1",
        [before],
    )?;
    Ok(removed as u64)
}

/// Retire une seule entrée, ses tags compris (`history.remove`, phase 10, SPEC §7.23) ; ni
/// sa tâche ni son fichier ne sont touchés. Renvoie 1, ou 0 pour une entrée déjà absente.
pub fn remove(conn: &Connection, id: &str) -> Result<u64, StoreError> {
    Ok(conn.execute("DELETE FROM history WHERE id = ?1", [id])? as u64)
}

/// Durée de conservation (SPEC §7.23, §5.6 règle 6) : efface les entrées finies plus de
/// `keep_days` jours avant `now` (millisecondes Unix) ; renvoie leur nombre.
pub fn purge(conn: &Connection, keep_days: u64, now: i64) -> Result<u64, StoreError> {
    let keep_ms = i64::try_from(keep_days)
        .ok()
        .and_then(|d| d.checked_mul(86_400_000))
        .unwrap_or(i64::MAX);
    clear(conn, Some(now.saturating_sub(keep_ms)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::open_in_memory;

    fn insert(conn: &Connection, id: &str, name: &str, host: &str, state: &str, at: i64) {
        conn.execute(
            "INSERT INTO history (id, task_id, display_name, final_path, total_bytes,
                                  source_host, final_state, finished_at)
             VALUES (?1, NULL, ?2, ?3, 42, ?4, ?5, ?6)",
            params![id, name, format!("/dl/{name}"), host, state, at],
        )
        .unwrap();
    }

    fn ids(rows: &[HistoryRow]) -> Vec<&str> {
        rows.iter().map(|r| r.id.as_str()).collect()
    }

    #[test]
    fn newest_first_searched_and_paged() {
        let conn = open_in_memory().unwrap();
        insert(
            &conn,
            "a",
            "Debian.iso",
            "cdimage.debian.org",
            "completed",
            100,
        );
        insert(&conn, "b", "notes.pdf", "exemple.org", "failed", 200);
        // Même date : l'identifiant départage, sans rien perdre d'une page à l'autre.
        insert(&conn, "c", "photo.jpg", "exemple.org", "cancelled", 200);
        insert(&conn, "d", "musique.flac", "son.example", "completed", 300);

        let all = list(&conn, &HistoryFilter::default()).unwrap();
        assert_eq!(ids(&all), ["d", "c", "b", "a"]);
        assert_eq!(all[0].total_bytes, Some(42));
        assert_eq!(all[0].final_path.as_deref(), Some("/dl/musique.flac"));

        // Nom, chemin ou hôte, sans égard à la casse.
        let search = |q: &str| {
            let filter = HistoryFilter {
                query: Some(q.into()),
                ..HistoryFilter::default()
            };
            ids(&list(&conn, &filter).unwrap())
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        assert_eq!(search("DEBIAN"), ["a"]);
        assert_eq!(search("exemple.org"), ["c", "b"]);
        assert_eq!(search("/dl/n"), ["b"]);
        assert_eq!(search("100%"), Vec::<String>::new(), "% n'est pas un joker");
        assert_eq!(search("  "), ["d", "c", "b", "a"], "recherche vide : tout");

        let before = HistoryFilter {
            before: Some(200),
            ..HistoryFilter::default()
        };
        assert_eq!(ids(&list(&conn, &before).unwrap()), ["a"]);

        // Pages de deux, chacune reprenant après la dernière entrée de la précédente.
        let mut pages = Vec::new();
        let mut cursor = None;
        loop {
            let filter = HistoryFilter {
                cursor: cursor.clone(),
                limit: Some(2),
                ..HistoryFilter::default()
            };
            let page = list(&conn, &filter).unwrap();
            if page.is_empty() {
                break;
            }
            let last = page.last().unwrap();
            cursor = Cursor::parse(
                &Cursor {
                    finished_at: last.finished_at,
                    id: last.id.clone(),
                }
                .text(),
            );
            pages.push(ids(&page).join(","));
        }
        assert_eq!(pages, ["d,c", "b,a"]);
        assert_eq!(Cursor::parse("abc"), None);
        assert_eq!(Cursor::parse("x:y"), None);
    }

    #[test]
    fn clearing_everything_or_what_ended_before_a_date() {
        let conn = open_in_memory().unwrap();
        for (id, at) in [("a", 100), ("b", 200), ("c", 300)] {
            insert(&conn, id, id, "h", "completed", at);
        }
        assert_eq!(clear(&conn, Some(250)).unwrap(), 2);
        assert_eq!(ids(&list(&conn, &HistoryFilter::default()).unwrap()), ["c"]);
        assert_eq!(clear(&conn, None).unwrap(), 1);
        assert!(list(&conn, &HistoryFilter::default()).unwrap().is_empty());
    }

    #[test]
    fn removing_one_entry_keeps_the_others_and_takes_its_tags() {
        let mut conn = open_in_memory().unwrap();
        for (id, at) in [("a", 100), ("b", 200)] {
            insert(&conn, id, id, "h", "completed", at);
        }
        for id in ["a", "b"] {
            let change = HistoryChange {
                tags: Some(vec!["x".into()]),
                ..HistoryChange::default()
            };
            update(&mut conn, id, &change).unwrap().unwrap();
        }
        assert_eq!(remove(&conn, "a").unwrap(), 1);
        assert_eq!(ids(&list(&conn, &HistoryFilter::default()).unwrap()), ["b"]);
        let tags: Vec<String> = conn
            .prepare("SELECT history_id FROM history_tags")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            tags,
            ["b"],
            "les tags de l'entrée retirée partent avec elle"
        );
        assert_eq!(remove(&conn, "a").unwrap(), 0, "répétée : sans effet");
        assert_eq!(remove(&conn, "inconnue").unwrap(), 0);
    }

    #[test]
    fn tags_and_note_are_cleaned_kept_searched_and_cleared_with_their_entry() {
        let mut conn = open_in_memory().unwrap();
        insert(&conn, "a", "Guide.pdf", "exemple.org", "completed", 100);
        insert(&conn, "b", "autre.zip", "exemple.org", "completed", 200);
        let tags = clean_tags(&[" iso ".into(), "Linux".into(), "ISO".into(), "".into()]).unwrap();
        assert_eq!(tags, ["iso", "Linux"], "nettoyés, sans doublon, triés");
        let change = HistoryChange {
            tags: Some(tags),
            note: Some(clean_note("  Montre Garmin\n2e édition  ").unwrap()),
        };
        let row = update(&mut conn, "a", &change).unwrap().unwrap();
        assert_eq!(row.tags, ["iso", "Linux"]);
        assert_eq!(row.note.as_deref(), Some("Montre Garmin\n2e édition"));

        let find = |filter: HistoryFilter| ids(&list(&conn, &filter).unwrap()).join(",");
        let query = |q: &str| HistoryFilter {
            query: Some(q.into()),
            ..HistoryFilter::default()
        };
        assert_eq!(find(query("garmin")), "a", "dans la note");
        assert_eq!(find(query("linu")), "a", "dans les tags");
        let tagged = HistoryFilter {
            tag: Some("LINUX".into()),
            ..HistoryFilter::default()
        };
        assert_eq!(find(tagged), "a", "tag exact, casse ignorée");
        let partial = HistoryFilter {
            tag: Some("lin".into()),
            ..HistoryFilter::default()
        };
        assert_eq!(find(partial), "", "un tag se donne en entier");

        // La note seule : les tags restent ; une note vide l'efface.
        let row = update(
            &mut conn,
            "a",
            &HistoryChange {
                note: Some(clean_note("   ").unwrap()),
                ..HistoryChange::default()
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!((row.tags.len(), row.note), (2, None));
        assert_eq!(
            update(&mut conn, "inconnue", &HistoryChange::default()).unwrap(),
            None
        );
        clear(&conn, None).unwrap();
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM history_tags", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0, "les tags partent avec leur entrée");
    }

    /// Une autre connexion écrit pendant la modification (une tâche qui finit, CI du
    /// 2026-12-04 : « database is locked ») : la modification l'attend, au lieu d'échouer
    /// sur une lecture devenue périmée (SQLITE_BUSY_SNAPSHOT, sans attente possible).
    #[test]
    fn an_update_waits_for_another_writer_instead_of_failing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auro.db");
        let mut conn = crate::store::open(&path).unwrap();
        insert(&conn, "a", "Guide.pdf", "exemple.org", "completed", 100);
        let mut other = crate::store::open(&path).unwrap();
        let (began, ready) = std::sync::mpsc::channel();
        let writer = std::thread::spawn(move || {
            let tx = other
                .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                .unwrap();
            insert(&tx, "b", "autre.zip", "exemple.org", "completed", 200);
            began.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(300));
            tx.commit().unwrap();
        });
        ready.recv().unwrap();
        let change = HistoryChange {
            tags: Some(vec!["iso".into()]),
            note: Some(Some("Notice".into())),
        };
        let row = update(&mut conn, "a", &change).unwrap().unwrap();
        writer.join().unwrap();
        assert_eq!(row.tags, ["iso"]);
        assert_eq!(row.note.as_deref(), Some("Notice"));
        assert_eq!(list(&conn, &HistoryFilter::default()).unwrap().len(), 2);
    }

    #[test]
    fn annotated_entries_and_their_match_by_sha256_then_address() {
        let conn = open_in_memory().unwrap();
        insert(&conn, "a", "a.iso", "h", "completed", 100);
        insert(&conn, "b", "b.iso", "h", "completed", 200);
        insert(&conn, "c", "c.iso", "h", "completed", 300);
        insert(&conn, "d", "d.iso", "h", "completed", 400);
        conn.execute_batch(
            "UPDATE history SET sha256 = 'aa', url = 'https://h/a' WHERE id = 'a';
             UPDATE history SET url = 'https://h/b' WHERE id = 'b';
             UPDATE history SET sha256 = 'aa', url = 'https://h/c', note = 'n' WHERE id = 'c';
             INSERT INTO history_tags (history_id, tag) VALUES ('b', 'x');",
        )
        .unwrap();
        // Tags ou note : b et c, les plus anciennes d'abord.
        assert_eq!(ids(&annotated(&conn).unwrap()), ["b", "c"]);
        assert_eq!(annotated(&conn).unwrap()[0].tags, ["x"]);
        let found = |sha: Option<&str>, url: Option<&str>| {
            matching(&conn, sha, url, None).unwrap().map(|r| r.id)
        };
        // Même empreinte : la plus récente, avant l'adresse.
        assert_eq!(found(Some("aa"), Some("https://h/b")).as_deref(), Some("c"));
        // Empreinte inconnue : l'adresse.
        assert_eq!(found(Some("zz"), Some("https://h/b")).as_deref(), Some("b"));
        assert_eq!(found(None, Some("https://h/a")).as_deref(), Some("a"));
        assert_eq!(found(Some("zz"), None), None);
        assert_eq!(found(None, Some("https://h/z")), None);

        // Copies d'un même fichier (doublons) : l'adresse, puis le nom les départagent ;
        // avant le correctif, la plus récente de même empreinte (c) prenait les tags de a.
        assert_eq!(found(Some("aa"), Some("https://h/a")).as_deref(), Some("a"));
        conn.execute(
            "UPDATE history SET sha256 = 'aa', url = 'https://h/a' WHERE id = 'd'",
            [],
        )
        .unwrap();
        let named = |sha: Option<&str>, url: Option<&str>, name: &str| {
            matching(&conn, sha, url, Some(name)).unwrap().map(|r| r.id)
        };
        assert_eq!(found(Some("aa"), Some("https://h/a")).as_deref(), Some("d"));
        assert_eq!(
            named(Some("aa"), Some("https://h/a"), "a.iso").as_deref(),
            Some("a")
        );
        assert_eq!(named(Some("aa"), None, "c.iso").as_deref(), Some("c"));
        // Un nom inconnu ne fait rien perdre : l'empreinte et l'adresse suffisent.
        assert_eq!(
            named(Some("aa"), Some("https://h/a"), "autre.iso").as_deref(),
            Some("d")
        );
        assert_eq!(
            named(None, Some("https://h/a"), "a.iso").as_deref(),
            Some("a")
        );
        assert_eq!(
            named(None, Some("https://h/b"), "autre.iso").as_deref(),
            Some("b")
        );
    }

    #[test]
    fn bad_tags_and_notes_are_refused() {
        let many: Vec<String> = (0..=MAX_TAGS).map(|i| format!("t{i}")).collect();
        assert!(clean_tags(&many).is_err());
        assert!(clean_tags(&["x".repeat(MAX_TAG_CHARS + 1)]).is_err());
        assert!(clean_tags(&["a,b".into()]).is_err());
        assert!(clean_tags(&["a\u{7}".into()]).is_err());
        assert!(
            clean_tags(&["é".repeat(MAX_TAG_CHARS)]).is_ok(),
            "en caractères"
        );
        assert!(clean_note(&"x".repeat(MAX_NOTE_CHARS + 1)).is_err());
        assert!(clean_note("a\u{0}b").is_err());
        assert!(clean_note("ligne\n\tsuite").is_ok());
    }

    #[test]
    fn the_keeping_time_removes_only_older_entries() {
        let conn = open_in_memory().unwrap();
        let day = 86_400_000;
        let now = 1_000 * day;
        insert(&conn, "vieille", "a", "h", "completed", now - 40 * day);
        insert(&conn, "recente", "b", "h", "completed", now - 10 * day);
        assert_eq!(purge(&conn, 30, now).unwrap(), 1);
        assert_eq!(
            ids(&list(&conn, &HistoryFilter::default()).unwrap()),
            ["recente"]
        );
        assert_eq!(purge(&conn, u64::MAX, now).unwrap(), 0, "sans débordement");
    }

    #[test]
    fn the_origin_of_a_task_is_its_preferred_source_and_its_page() {
        let conn = open_in_memory().unwrap();
        let queue = crate::store::tasks::ensure_queue(&conn, "default").unwrap();
        crate::store::tests::insert_task(&conn, "t1", &queue, "completed").unwrap();
        crate::store::tests::insert_task(&conn, "t2", &queue, "completed").unwrap();
        conn.execute_batch(
            "INSERT INTO sources (id, task_id, url, rank)
             VALUES ('m', 't1', 'https://miroir.example/f', 1),
                    ('r', 't1', 'https://exemple.org/f', 0),
                    ('x', 't2', 'https://hebergeur.example/lien', 0);
             INSERT INTO task_headers (task_id, name, value)
             VALUES ('t1', 'referer', 'https://exemple.org/'),
                    ('t2', 'Referer', 'https://autre.example/');
             INSERT INTO task_headers (task_id, name, secret_ref)
             VALUES ('t1', 'Cookie', 'ref');
             UPDATE tasks SET plugin_page = 'https://hebergeur.example/page' WHERE id = 't2';",
        )
        .unwrap();
        assert_eq!(
            origin(&conn, "t1").unwrap(),
            (
                Some("https://exemple.org/f".into()),
                Some("https://exemple.org/".into())
            )
        );
        assert_eq!(
            origin(&conn, "t2").unwrap(),
            (
                Some("https://hebergeur.example/lien".into()),
                Some("https://hebergeur.example/page".into()),
            ),
            "la page du plugin d'abord"
        );
        assert_eq!(origin(&conn, "absente").unwrap(), (None, None));

        // La page donnée par l'extension (SPEC §7.13 bis) passe avant le `Referer`, après
        // celle d'un plugin.
        for id in ["t1", "t2"] {
            crate::store::tasks::set_page(&conn, id, "https://exemple.org/dossier/page").unwrap();
        }
        let page = |id| origin(&conn, id).unwrap().1.unwrap();
        assert_eq!(page("t1"), "https://exemple.org/dossier/page");
        assert_eq!(page("t2"), "https://hebergeur.example/page");
    }

    /// Recherche à syntaxe (phase 9, SPEC §7.23) : chaque mot-clé, phrase, exclusion, sans
    /// casse ni accents, OU par virgule, mot-clé illisible cherché comme du texte.
    #[test]
    fn the_search_syntax_reads_every_keyword() {
        let conn = open_in_memory().unwrap();
        let row = |id: &str, name: &str, host: &str, state: &str, size: Option<u64>, at: &str| {
            // Date locale, convertie comme le fait la recherche.
            conn.execute(
                "INSERT INTO history (id, task_id, display_name, final_path, total_bytes,
                                      source_host, final_state, finished_at)
                 VALUES (?1, NULL, ?2, '/dl/' || ?1, ?3, ?4, ?5, unixepoch(?6, 'utc') * 1000)",
                params![id, name, size.map(|s| s as i64), host, state, at],
            )
            .unwrap();
        };
        const MIB: u64 = 1024 * 1024;
        row(
            "a",
            "Rapport Annuel 2025.pdf",
            "docs.exemple.org",
            "completed",
            Some(2 * MIB),
            "2025-06-15 12:00:00",
        );
        row(
            "b",
            "Déjà vu.mkv",
            "video.exemple.net",
            "completed",
            Some(5 * 1024 * MIB),
            "2026-03-10 12:00:00",
        );
        row(
            "c",
            "copie.mkv",
            "video.exemple.net",
            "completed",
            Some(5 * 1024 * MIB),
            "2026-03-11 12:00:00",
        );
        row(
            "d",
            "brouillon.tar.gz",
            "exemple.org",
            "failed",
            None,
            "2026-01-05 12:00:00",
        );
        row(
            "e",
            "setup.exe",
            "cdn.autre.example",
            "cancelled",
            Some(100 * 1024),
            "2020-01-01",
        );
        // `e` fini hier : pour les durées comptées depuis maintenant.
        conn.execute(
            "UPDATE history SET finished_at = ?1 WHERE id = 'e'",
            [crate::store::now_ms() - 86_400_000],
        )
        .unwrap();
        conn.execute_batch(
            "INSERT INTO history_tags (history_id, tag) VALUES ('a', 'Astronomie'), ('a', 'Été');
             UPDATE history SET note = 'Conférence de juin' WHERE id = 'a';
             UPDATE history SET sha256 = 'aa' WHERE id IN ('b', 'c');
             UPDATE history SET scan_state = 'clean' WHERE id IN ('a', 'b');
             UPDATE history SET scan_state = 'suspect' WHERE id = 'e';
             UPDATE history SET scan_state = 'error' WHERE id = 'd';",
        )
        .unwrap();
        let find = |text: &str| {
            let filter = HistoryFilter {
                search: Some(text.into()),
                ..HistoryFilter::default()
            };
            ids(&list(&conn, &filter).unwrap())
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        let none = Vec::<String>::new();
        assert_eq!(find(""), ["e", "c", "b", "d", "a"]);
        assert_eq!(find("rapport annuel"), ["a"]);
        assert_eq!(find("RAPPORT -annuel"), none);
        assert_eq!(find("\"rapport annuel\""), ["a"]);
        assert_eq!(find("\"annuel rapport\""), none);
        assert_eq!(find("deja"), ["b"], "sans accents");
        assert_eq!(find("conference"), ["a"], "la note");
        assert_eq!(find("ete"), ["a"], "un tag");
        assert_eq!(find("site:exemple.org"), ["d", "a"]);
        assert_eq!(find("site:exemple.org,autre.example"), ["e", "d", "a"]);
        assert_eq!(find("-site:exemple.org"), ["e", "c", "b"]);
        assert_eq!(find("tag:ASTRONOMIE"), ["a"]);
        assert_eq!(find("tag:ete"), ["a"]);
        assert_eq!(find("tag:astro"), none, "un tag entier");
        assert_eq!(find("type:vidéo"), ["c", "b"]);
        assert_eq!(find("type:archive"), ["d"]);
        assert_eq!(find("ext:gz"), ["d"]);
        assert_eq!(find("ext:.tar.gz"), ["d"]);
        assert_eq!(find("ext:mkv,exe"), ["e", "c", "b"]);
        assert_eq!(find(">1G"), ["c", "b"]);
        assert_eq!(find("<1M"), ["e"], "taille inconnue écartée");
        assert_eq!(find("-<1M"), ["c", "b", "a"], "taille inconnue écartée");
        assert_eq!(find(">=2M <=2M"), ["a"]);
        assert_eq!(find("depuis:2026-03 avant:2026-04"), ["c", "b"]);
        assert_eq!(find("depuis:2026-01-05 avant:2026-01-06"), ["d"]);
        assert_eq!(find("avant:2026"), ["a"]);
        assert_eq!(find("depuis:7j"), ["e"]);
        assert_eq!(find("état:échec"), ["d"]);
        assert_eq!(find("etat:termine,annule"), ["e", "c", "b", "a"]);
        assert_eq!(find("état:pause"), none);
        assert_eq!(find("doublon"), ["c", "b"]);
        assert_eq!(find("-doublon"), ["e", "d", "a"]);
        // Analyse antivirus (SPEC §7.26).
        assert_eq!(find("analyse:suspect"), ["e"]);
        assert_eq!(find("analyse:sain"), ["b", "a"]);
        assert_eq!(find("analyse:aucune"), ["c"]);
        assert_eq!(find("scan:error,none"), ["c", "d"]);
        assert_eq!(
            find("-analyse:sain"),
            ["e", "c", "d"],
            "jamais analysé compris"
        );
        assert_eq!(find("-analyse:aucune"), ["e", "b", "d", "a"]);
        assert_eq!(find("type:video >1G deja"), ["b"]);
        assert_eq!(find("foo:bar"), none, "mot-clé inconnu : du texte");
        assert_eq!(find("100%"), none, "% n'est pas un joker");
        assert_eq!(find("site:exemple_org"), none, "_ n'est pas un joker");

        // Une tâche, avec une recherche : les valeurs ne se décalent pas.
        conn.execute("UPDATE history SET task_id = 'tache-a' WHERE id = 'a'", [])
            .unwrap();
        for (task, search, expected) in [
            ("tache-a", None, vec!["a"]),
            ("tache-a", Some("site:exemple.org"), vec!["a"]),
            ("tache-a", Some("foo:bar"), vec![]),
            ("inconnue", None, vec![]),
        ] {
            let filter = HistoryFilter {
                task_id: Some(task.into()),
                search: search.map(str::to_owned),
                limit: Some(1),
                ..HistoryFilter::default()
            };
            assert_eq!(ids(&list(&conn, &filter).unwrap()), expected, "{task}");
        }

        // Avec les autres filtres, en ET.
        let filter = HistoryFilter {
            search: Some("site:exemple.org".into()),
            states: vec!["completed".into()],
            ..HistoryFilter::default()
        };
        assert_eq!(ids(&list(&conn, &filter).unwrap()), ["a"]);
    }

    /// Filtres de la bibliothèque (SPEC §7.23) : taille, site et sous-domaines, dates, type
    /// (comme les règles, archives en parties comprises) et état ; ils se combinent.
    #[test]
    fn the_library_filters_combine() {
        let conn = open_in_memory().unwrap();
        let row = |conn: &Connection,
                   id: &str,
                   name: &str,
                   host: &str,
                   size: i64,
                   state: &str,
                   at: i64| {
            conn.execute(
                "INSERT INTO history (id, task_id, display_name, final_path, total_bytes,
                                      source_host, final_state, finished_at)
                 VALUES (?1, NULL, ?2, NULL, ?3, ?4, ?5, ?6)",
                params![id, name, size, host, state, at],
            )
            .unwrap();
        };
        row(
            &conn,
            "iso",
            "debian.iso",
            "cdimage.debian.org",
            700,
            "completed",
            100,
        );
        row(&conn, "pdf", "Guide.PDF", "garmin.com", 4, "completed", 200);
        row(
            &conn,
            "part",
            "film.7z.001",
            "exemple.org",
            50,
            "failed",
            300,
        );
        row(
            &conn,
            "img",
            "photo.jpg",
            "www.exemple.org",
            2,
            "cancelled",
            400,
        );
        row(
            &conn,
            "unk",
            "sans-taille.bin",
            "exemple.org",
            0,
            "completed",
            500,
        );
        conn.execute("UPDATE history SET total_bytes = NULL WHERE id = 'unk'", [])
            .unwrap();
        let find = |filter: HistoryFilter| ids(&list(&conn, &filter).unwrap()).join(",");
        let all = HistoryFilter::default;
        assert_eq!(
            find(HistoryFilter {
                min_size: Some(5),
                ..all()
            }),
            "part,iso",
            "taille connue seulement"
        );
        assert_eq!(
            find(HistoryFilter {
                max_size: Some(4),
                ..all()
            }),
            "img,pdf"
        );
        assert_eq!(
            find(HistoryFilter {
                host: Some("Exemple.org".into()),
                ..all()
            }),
            "unk,img,part",
            "sous-domaines compris"
        );
        assert_eq!(
            find(HistoryFilter {
                host: Some("ample.org".into()),
                ..all()
            }),
            "",
            "un nom entier"
        );
        assert_eq!(
            find(HistoryFilter {
                host: Some("debian.org".into()),
                ..all()
            }),
            "iso"
        );
        assert_eq!(
            find(HistoryFilter {
                after: Some(300),
                before: Some(500),
                ..all()
            }),
            "img,part"
        );
        assert_eq!(
            find(HistoryFilter {
                types: vec!["compressed".into(), "documents".into()],
                ..all()
            }),
            "part,pdf",
            "type comme les règles"
        );
        assert_eq!(
            find(HistoryFilter {
                types: vec!["other".into()],
                ..all()
            }),
            "unk"
        );
        assert_eq!(
            find(HistoryFilter {
                states: vec!["failed".into(), "cancelled".into()],
                ..all()
            }),
            "img,part"
        );
        assert_eq!(
            find(HistoryFilter {
                host: Some("exemple.org".into()),
                states: vec!["completed".into()],
                ..all()
            }),
            "unk"
        );
    }

    #[test]
    fn a_found_file_moves_its_entry() {
        let conn = open_in_memory().unwrap();
        insert(&conn, "a", "f.iso", "h", "completed", 1);
        let row = relocate(&conn, "a", "/ailleurs/f.iso", None)
            .unwrap()
            .unwrap();
        assert_eq!(row.final_path.as_deref(), Some("/ailleurs/f.iso"));
        assert_eq!(row.sha256, None);
        assert_eq!(relocate(&conn, "inconnue", "/x", None).unwrap(), None);
        // Entrée sans empreinte (audit B4) : celle du fichier accepté y entre, et n'en
        // remplace jamais une déjà connue.
        let row = relocate(&conn, "a", "/rangé/f.iso", Some("aa"))
            .unwrap()
            .unwrap();
        assert_eq!(row.sha256.as_deref(), Some("aa"));
        let row = relocate(&conn, "a", "/encore/f.iso", Some("bb"))
            .unwrap()
            .unwrap();
        assert_eq!(
            (row.final_path.as_deref(), row.sha256.as_deref()),
            (Some("/encore/f.iso"), Some("aa"))
        );
    }

    /// Doublons (F-46) : le même contenu à deux chemins. Un fichier retéléchargé au même
    /// chemin, ou effacé puis téléchargé de nouveau, a deux entrées pour un seul fichier :
    /// pas un doublon (audit B3).
    #[test]
    fn a_file_downloaded_again_at_the_same_place_is_not_its_own_duplicate() {
        let conn = open_in_memory().unwrap();
        let row = |id: &str, path: &str, sha: &str, at: i64| {
            conn.execute(
                "INSERT INTO history (id, task_id, display_name, final_path, total_bytes,
                                      source_host, final_state, sha256, finished_at)
                 VALUES (?1, NULL, 'f.iso', ?2, 42, 'h', 'completed', ?3, ?4)",
                params![id, path, sha, at],
            )
            .unwrap();
        };
        row("ancienne", "/dl/f.iso", "aa", 1);
        row("refaite", "/dl/f.iso", "aa", 2);
        let duplicates = |conn: &Connection| {
            let rows = list(
                conn,
                &HistoryFilter {
                    duplicates: true,
                    ..HistoryFilter::default()
                },
            )
            .unwrap();
            ids(&rows).join(",")
        };
        assert_eq!(duplicates(&conn), "", "un seul fichier");
        row("copie", "/autre/f.iso", "aa", 3);
        row("autre", "/dl/g.iso", "bb", 4);
        assert_eq!(duplicates(&conn), "copie,refaite,ancienne");
    }

    /// Statistiques (phase 9, SPEC §7.23) : entrées terminées seulement ; 12 mois puis
    /// « avant », 10 sites puis « autres sites » et « sans site », types du plus gros volume ;
    /// taille inconnue dans le nombre seulement ; vitesse sur les entrées de taille et de durée
    /// connues, hors copies de sites ; la recherche s'applique.
    #[test]
    fn statistics_group_finished_entries_by_month_type_and_site() {
        let conn = open_in_memory().unwrap();
        // Le 15 à midi (UTC) : le même mois dans tout fuseau.
        let row = |id: &str,
                   name: &str,
                   host: Option<&str>,
                   state: &str,
                   size: Option<i64>,
                   months: i64,
                   active: Option<i64>,
                   kind: &str| {
            conn.execute(
                "INSERT INTO history (id, display_name, total_bytes, source_host, final_state,
                                      finished_at, active_ms, kind)
                 VALUES (?1, ?2, ?3, ?4, ?5,
                         unixepoch('2025-01-15 12:00', ?6 || ' months') * 1000, ?7, ?8)",
                params![
                    id,
                    name,
                    size,
                    host,
                    state,
                    format!("+{months}"),
                    active,
                    kind
                ],
            )
            .unwrap();
        };
        for i in 0..14_i64 {
            let host = format!("h{i}.org");
            row(
                &format!("p{i}"),
                &format!("f{i}.pdf"),
                Some(&host),
                "completed",
                Some((i + 1) * 1000),
                i,
                Some(1000),
                "http",
            );
        }
        row(
            "v",
            "v.mp4",
            None,
            "completed",
            Some(500),
            13,
            None,
            "torrent",
        );
        row(
            "x",
            "x.pdf",
            Some("H13.org"),
            "completed",
            None,
            13,
            Some(1000),
            "http",
        );
        row(
            "site",
            "copie",
            Some("site.org"),
            "completed",
            Some(10_000_000),
            13,
            Some(1),
            "site",
        );
        row(
            "echec",
            "e.pdf",
            Some("h0.org"),
            "failed",
            Some(99),
            13,
            Some(1000),
            "http",
        );

        let stats = stats(&conn, &HistoryFilter::default()).unwrap();
        assert_eq!(stats.total.count, 17);
        assert_eq!(stats.total.bytes, 105_000 + 500 + 10_000_000);
        // 105 000 octets des PDF en 14 s : la copie de site et le PDF sans taille n'y sont pas.
        assert_eq!(stats.total.bytes_per_second(), Some(7_500));

        let months: Vec<_> = stats
            .months
            .iter()
            .map(|m| (m.month.as_deref(), m.group.count, m.group.bytes))
            .collect();
        assert_eq!(months.len(), 13);
        assert_eq!(months[0], (Some("2026-02"), 4, 14_000 + 500 + 10_000_000));
        assert_eq!(months[11], (Some("2025-03"), 1, 3_000));
        assert_eq!(months[12], (None, 2, 3_000));

        let types: Vec<_> = stats
            .types
            .iter()
            .map(|t| (t.category.as_str(), t.group.count, t.group.bytes))
            .collect();
        assert_eq!(
            types,
            [
                ("other", 1, 10_000_000),
                ("documents", 15, 105_000),
                ("video", 1, 500)
            ]
        );

        let sites: Vec<_> = stats
            .sites
            .iter()
            .map(|s| (s.host.as_deref(), s.other, s.group.count, s.group.bytes))
            .collect();
        assert_eq!(sites.len(), 12);
        assert_eq!(sites[0], (Some("site.org"), false, 1, 10_000_000));
        // Casse ignorée : le PDF sans taille compte avec h13.org.
        assert_eq!(sites[1], (Some("h13.org"), false, 2, 14_000));
        assert_eq!(sites[9], (Some("h5.org"), false, 1, 6_000));
        assert_eq!(sites[10], (None, true, 5, 15_000));
        assert_eq!(sites[11], (None, false, 1, 500));
        assert_eq!(stats.sites[0].group.bytes_per_second(), None);
        assert_eq!(stats.sites[11].group.bytes_per_second(), None);
        assert_eq!(stats.sites[1].group.bytes_per_second(), Some(14_000));

        // La recherche et les filtres s'appliquent ; une issue autre que « terminé » ne
        // donne rien.
        let only = |search: &str| HistoryFilter {
            search: Some(search.to_owned()),
            ..HistoryFilter::default()
        };
        let videos = super::stats(&conn, &only("ext:mp4")).unwrap();
        assert_eq!((videos.total.count, videos.total.bytes), (1, 500));
        assert_eq!(
            super::stats(&conn, &only("etat:echec")).unwrap(),
            Stats::default()
        );
        assert_eq!(
            super::stats(&conn, &only("introuvable")).unwrap(),
            Stats::default()
        );
    }
}
