//! Fichiers contenus dans un torrent ou une copie de site (phase 12, étape 5, SPEC §7.37) :
//! leurs noms, gardés avec l'entrée de la bibliothèque, et leur recherche.
//!
//! Chemins relatifs, séparés par `/` : les fichiers choisis d'un torrent ; les pages et les
//! fichiers cochés d'une copie, réellement enregistrés, sans le dossier de l'hôte (il
//! répondrait pour toutes les pages). Jamais dans un journal (N-12).

use rusqlite::{Connection, OptionalExtension, params};

use super::StoreError;
use crate::search::{Term, What, fold};

/// Chemins rendus au plus pour un résultat.
pub const SHOWN: usize = 3;

/// Ce qu'une recherche trouve à l'intérieur d'un téléchargement.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Inside {
    /// Nombre de fichiers trouvés.
    pub count: u64,
    /// Les [`SHOWN`] premiers chemins, ceux qui répondent au plus de termes d'abord.
    pub names: Vec<String>,
}

/// Les fichiers contenus des tâches de la liste (`?1` : une seule, ou toutes), dans l'ordre
/// de chaque tâche : identifiant, chemin, adresse d'un élément de copie.
const ROWS: &str = "SELECT task_id, path, NULL, file_index AS rank FROM task_files
      WHERE selected = 1 AND (?1 IS NULL OR task_id = ?1)
    UNION ALL
    SELECT task_id, path, url, seq FROM site_items
      WHERE kind IN ('page', 'file') AND path IS NOT NULL AND fetched_run IS NOT NULL
        AND (?1 IS NULL OR task_id = ?1)
    ORDER BY task_id, rank";

/// Chemin d'un élément de copie sans le dossier de son hôte (`site::layout::parts_of`).
fn without_host<'a>(path: &'a str, url: &str) -> &'a str {
    let Some((first, rest)) = path.split_once('/') else {
        return path;
    };
    let host = url
        .split_once("://")
        .map_or(url, |(_, rest)| rest)
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default();
    if first.replace('+', ":").eq_ignore_ascii_case(host) {
        rest
    } else {
        path
    }
}

/// Passe les fichiers contenus des tâches à `each` : tâche, chemin.
fn visit(
    conn: &Connection,
    task_id: Option<&str>,
    mut each: impl FnMut(&str, &str),
) -> Result<(), StoreError> {
    let mut stmt = conn.prepare_cached(ROWS)?;
    let mut rows = stmt.query([task_id])?;
    while let Some(row) = rows.next()? {
        let task = row.get_ref(0)?.as_str().map_err(rusqlite::Error::from)?;
        let path = row.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?;
        let url = row
            .get_ref(2)?
            .as_str_or_null()
            .map_err(rusqlite::Error::from)?;
        each(task, url.map_or(path, |url| without_host(path, url)));
    }
    Ok(())
}

/// Garde avec l'entrée `history_id` les noms des fichiers de sa tâche, dans la transaction qui
/// écrit l'entrée. Rien pour un téléchargement d'un seul fichier, déjà nommé par l'entrée. La
/// liste d'une entrée plus ancienne de la même tâche s'efface : une copie mise à jour chaque
/// jour n'en garde qu'une.
pub fn save(conn: &Connection, history_id: &str, task_id: &str) -> Result<(), StoreError> {
    let alone: Option<String> = conn
        .query_row(
            "SELECT display_name FROM tasks WHERE id = ?1",
            [task_id],
            |r| r.get(0),
        )
        .optional()?;
    let mut names: Vec<String> = Vec::new();
    visit(conn, Some(task_id), |_, path| {
        if !path.contains('\n') {
            names.push(path.to_owned());
        }
    })?;
    if names.is_empty() || (names.len() == 1 && alone.as_deref() == Some(names[0].as_str())) {
        return Ok(());
    }
    conn.execute(
        "DELETE FROM history_files
          WHERE history_id IN (SELECT id FROM history WHERE task_id = ?1)",
        [task_id],
    )?;
    // Aucune entrée en mode sans historique, ni pour une tâche interne : rien à garder.
    conn.execute(
        "INSERT INTO history_files (history_id, names)
         SELECT id, ?2 FROM history WHERE id = ?1",
        params![history_id, names.join("\n")],
    )?;
    Ok(())
}

/// Ce qui, dans une entrée, répond à la recherche par ses fichiers : pour chaque terme non
/// exclu, un `fichier:`, ou un texte que l'entrée n'a pas elle-même (`own` : ses propres
/// champs). `None` : rien.
pub fn inside(
    conn: &Connection,
    history_id: &str,
    terms: &[Term],
    own: &[&str],
) -> Result<Option<Inside>, StoreError> {
    let own: Vec<String> = own.iter().map(|t| fold(t)).collect();
    let wanted: Vec<&Term> = terms
        .iter()
        .filter(|term| match &term.what {
            What::Text(t) => !term.not && !own.iter().any(|o| o.contains(t.as_str())),
            What::File(_) => !term.not,
            _ => false,
        })
        .collect();
    if wanted.is_empty() {
        return Ok(None);
    }
    let names: Option<String> = conn
        .prepare_cached("SELECT names FROM history_files WHERE history_id = ?1")?
        .query_row([history_id], |r| r.get(0))
        .optional()?;
    let Some(names) = names else {
        return Ok(None);
    };
    let mut found: Vec<(usize, &str)> = names
        .lines()
        .filter_map(|name| {
            let folded = fold(name);
            let met = wanted.iter().filter(|t| meets(t, &folded)).count();
            (met > 0).then_some((met, name))
        })
        .collect();
    // Tri stable : à égalité, l'ordre du téléchargement.
    found.sort_by_key(|(met, _)| std::cmp::Reverse(*met));
    Ok((!found.is_empty()).then(|| Inside {
        count: found.len() as u64,
        names: found
            .iter()
            .take(SHOWN)
            .map(|(_, n)| (*n).to_owned())
            .collect(),
    }))
}

/// Un nom de fichier, déjà passé par [`fold`], répond-il à ce terme (exclusion à part) ?
fn meets(term: &Term, folded: &str) -> bool {
    match &term.what {
        What::Text(t) => folded.contains(t.as_str()),
        What::File(names) => names.iter().any(|n| folded.contains(n.as_str())),
        _ => false,
    }
}

/// Les tâches de la liste qui répondent à un terme par leurs fichiers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermHits {
    /// Rang du terme dans la recherche lue (`search::parse`).
    pub index: usize,
    /// Tâche, et ce qui y répond.
    pub tasks: Vec<(String, Inside)>,
}

/// Recherche de la liste (`task.findFiles`) : pour chaque terme qui porte sur les fichiers
/// contenus (un texte non exclu, un `fichier:`, exclu ou non), les tâches qui y répondent.
pub fn find(conn: &Connection, terms: &[Term]) -> Result<Vec<TermHits>, StoreError> {
    let mut wanted: Vec<(&Term, TermHits)> = terms
        .iter()
        .enumerate()
        .filter(|(_, term)| match &term.what {
            What::Text(_) => !term.not,
            What::File(_) => true,
            _ => false,
        })
        .map(|(index, term)| {
            let hits = TermHits {
                index,
                tasks: Vec::new(),
            };
            (term, hits)
        })
        .collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    visit(conn, None, |task, path| {
        let folded = fold(path);
        for (term, hits) in &mut wanted {
            if !meets(term, &folded) {
                continue;
            }
            // Les lignes d'une tâche se suivent.
            if hits.tasks.last().is_none_or(|(id, _)| id != task) {
                hits.tasks.push((task.to_owned(), Inside::default()));
            }
            if let Some((_, inside)) = hits.tasks.last_mut() {
                inside.count += 1;
                if inside.names.len() < SHOWN {
                    inside.names.push(path.to_owned());
                }
            }
        }
    })?;
    Ok(wanted.into_iter().map(|(_, hits)| hits).collect())
}

#[cfg(test)]
mod tests;
