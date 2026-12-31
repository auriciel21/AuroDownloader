//! Emplacements par défaut, propres à l'utilisateur : base du moteur et point d'accès du
//! protocole local (SPEC §4.6 et §6.2).

use std::path::{Path, PathBuf};

/// Nom du dossier des données, sous Linux.
const APP: &str = "aurodownloader";

/// Dossier des données du moteur : `%LOCALAPPDATA%\AuroDownloader` sous Windows,
/// `$XDG_DATA_HOME/aurodownloader` (ou `~/.local/share/aurodownloader`) ailleurs.
/// `None` si l'environnement ne permet pas de le trouver.
pub fn data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("AuroDownloader"));
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join(APP))
}

/// Construction faite pour être installée : `AURO_RELEASE_BUILD=1` à la compilation (scripts
/// des paquets, SPEC §4.6). Jamais lue au lancement : une variable d'environnement passe d'un
/// programme à ceux qu'il ouvre (incident du 2026-12-29).
pub const RELEASE_BUILD: bool = match option_env!("AURO_RELEASE_BUILD") {
    Some(value) => matches!(value.as_bytes(), b"1"),
    None => false,
};

/// Une construction d'essai allait ouvrir la base réelle de l'utilisateur.
#[derive(Debug, thiserror::Error)]
#[error(
    "construction d'essai : elle n'ouvre jamais une base du dossier des données de \
     l'utilisateur ({}) ; donner une base d'essai (--db) et son point d'accès (--endpoint), \
     ou compiler avec AURO_RELEASE_BUILD=1 pour un usage réel",
    .0.display()
)]
pub struct TestBuild(PathBuf);

/// À appeler avant d'ouvrir `db` : refuse à une construction d'essai toute base du dossier
/// des données de l'utilisateur (SPEC §4.6).
pub fn check_database(db: &Path) -> Result<(), TestBuild> {
    match data_dir() {
        Some(dir) if !RELEASE_BUILD && is_in(db, &dir) => Err(TestBuild(dir)),
        _ => Ok(()),
    }
}

/// `db` est-elle dans `dir`, ou le même fichier que sa base par défaut (lien symbolique) ?
fn is_in(db: &Path, dir: &Path) -> bool {
    let db = resolved(db);
    db.starts_with(resolved(dir)) || db == resolved(&dir.join("auro.db"))
}

/// Chemin complet, liens suivis, même si la fin n'existe pas encore. Sous Windows, en
/// minuscules : les chemins n'y distinguent pas la casse.
fn resolved(path: &Path) -> PathBuf {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let found = path.ancestors().find_map(|parent| {
        let known = parent.canonicalize().ok()?;
        let rest = path.strip_prefix(parent).ok()?;
        // Joindre un chemin vide ajouterait un séparateur final.
        Some(if rest.as_os_str().is_empty() {
            known
        } else {
            known.join(rest)
        })
    });
    let path = found.unwrap_or(path);
    if cfg!(windows) {
        return PathBuf::from(path.to_string_lossy().to_lowercase());
    }
    path
}

/// Base du moteur par défaut.
pub fn database() -> Option<PathBuf> {
    data_dir().map(|d| d.join("auro.db"))
}

/// Point d'accès local par défaut du protocole : canal nommé `\\.\pipe\aurodownloader-<nom>`
/// sous Windows, socket `$XDG_RUNTIME_DIR/aurodownloader/aurod.sock` ailleurs (ou
/// `/tmp/aurodownloader-<nom>/aurod.sock` sans `XDG_RUNTIME_DIR`). Le nom d'utilisateur
/// sépare les moteurs de plusieurs utilisateurs d'une même machine. `AURO_ENDPOINT` le
/// remplace, pour les essais (un navigateur d'essai le transmet au relais qu'il lance).
pub fn endpoint() -> String {
    if let Some(endpoint) = std::env::var_os("AURO_ENDPOINT").and_then(|e| e.into_string().ok()) {
        return endpoint;
    }
    default_endpoint()
}

/// Point d'accès par défaut, sans tenir compte d'`AURO_ENDPOINT` : celui du moteur réel,
/// le seul qui sert la base par défaut. Les gardes contre un moteur d'essai ouvert sur la
/// base réelle le comparent au point d'accès effectif (audit R3 : avec la variable,
/// `endpoint()` rendait le point d'essai, pris alors pour celui par défaut).
pub fn default_endpoint() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "user".into())
        .replace(['\\', '/'], "_");
    if cfg!(windows) {
        return format!(r"\\.\pipe\aurodownloader-{user}");
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .map(|d| d.join(APP))
        .unwrap_or_else(|| std::env::temp_dir().join(format!("{APP}-{user}")));
    dir.join("aurod.sock").to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Incident du 2026-12-29 : la base réelle se reconnaît sous toutes ses écritures.
    #[test]
    fn the_real_database_is_recognized_however_it_is_written() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("AuroDownloader");
        // Avant même que le dossier existe.
        assert!(is_in(&data.join("auro.db"), &data));
        std::fs::create_dir(&data).unwrap();
        std::fs::create_dir(root.path().join("essai")).unwrap();
        assert!(is_in(&data.join("auro.db"), &data));
        assert!(is_in(&data.join("autre.db"), &data));
        assert!(is_in(
            &root.path().join("essai/../AuroDownloader/auro.db"),
            &data
        ));
        assert!(!is_in(&root.path().join("essai/auro.db"), &data));
        assert!(!is_in(&root.path().join("AuroDownloader2/auro.db"), &data));
        if cfg!(windows) {
            assert!(is_in(&root.path().join("AURODOWNLOADER/Auro.DB"), &data));
        }
    }

    /// Un lien vers le dossier, ou une base réelle déplacée derrière un lien.
    #[cfg(unix)]
    #[test]
    fn a_link_does_not_hide_the_real_database() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path().join("donnees");
        std::fs::create_dir(&data).unwrap();
        let link = root.path().join("lien");
        std::os::unix::fs::symlink(&data, &link).unwrap();
        assert!(is_in(&link.join("auro.db"), &data));
        let moved = root.path().join("ailleurs.db");
        std::fs::write(&moved, b"").unwrap();
        std::os::unix::fs::symlink(&moved, data.join("auro.db")).unwrap();
        assert!(is_in(&moved, &data));
        assert!(is_in(&data.join("auro.db"), &data));
    }
}
