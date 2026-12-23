//! Corbeille du système (SPEC §7.28, lot 3).
//!
//! Une archive extraite va à la corbeille quand l'action d'une règle le demande, ou
//! `trash` d'`extract.start` : seulement après une extraction réussie, seulement un fichier
//! ordinaire désigné par un chemin absolu (ni dossier, ni lien). Un échec ne fait jamais
//! échouer l'extraction : l'archive reste, et le résultat le dit.
//!
//! Windows : `IFileOperation` avec `FOF_ALLOWUNDO | FOF_WANTNUKEWARNING` et sans fenêtre
//! (crate `trash`) : un fichier que la corbeille ne peut pas prendre (trop grand, lecteur
//! réseau) est sauté et signalé, jamais effacé pour de bon. Linux : corbeille de
//! freedesktop.org. Android : pas de corbeille, l'archive est supprimée pour de bon
//! ([`Recycle::Delete`], case « Supprimer l'archive ensuite », SPEC §7.28, lot 5).
//!
//! Les essais ne touchent jamais la corbeille de l'utilisateur : [`Recycle::Folder`]
//! range les fichiers dans un dossier d'essai, et `AURO_FAKE_TRASH` ([`FAKE_ENV`]) le
//! désigne à `aurod` et à la CLI ; dans les tests de ce crate, la corbeille du système
//! fait paniquer.

use std::path::{Path, PathBuf};

/// Variable d'environnement qui remplace la corbeille du système par un dossier (essais
/// d'`aurod` et de la CLI).
pub const FAKE_ENV: &str = "AURO_FAKE_TRASH";

/// Où vont les fichiers mis à la corbeille.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Recycle {
    /// La corbeille du système (Windows, Linux).
    #[default]
    System,
    /// Un dossier d'essai : le fichier y est déplacé sous un nom libre.
    Folder(PathBuf),
    /// Pas de corbeille : le fichier est supprimé pour de bon (Android, SPEC §7.28, lot 5 :
    /// l'utilisateur en est averti par la case qui le demande).
    Delete,
    /// Pas de corbeille, et rien ne s'efface.
    Unavailable,
}

impl Recycle {
    /// La corbeille du système, ou le dossier d'essai de `AURO_FAKE_TRASH` ; sous Android,
    /// la suppression.
    pub fn from_env() -> Recycle {
        if cfg!(target_os = "android") {
            return Recycle::Delete;
        }
        match std::env::var_os(FAKE_ENV) {
            Some(dir) if !dir.is_empty() => Recycle::Folder(PathBuf::from(dir)),
            _ => Recycle::System,
        }
    }

    /// Une corbeille existe sur ce système.
    pub fn available(&self) -> bool {
        match self {
            Recycle::System => cfg!(any(windows, target_os = "linux")),
            Recycle::Folder(_) | Recycle::Delete => true,
            Recycle::Unavailable => false,
        }
    }

    /// Met le fichier `file` à la corbeille. Bloquant : à lancer hors de la boucle. Le
    /// message d'erreur peut citer le chemin (rendu au client, jamais journalisé).
    pub fn put(&self, file: &Path) -> Result<(), String> {
        if !file.is_absolute() {
            return Err("chemin refusé : un chemin absolu est attendu".into());
        }
        let meta = std::fs::symlink_metadata(file).map_err(|_| "fichier introuvable".to_owned())?;
        if !meta.file_type().is_file() {
            return Err("seulement un fichier : ni un dossier, ni un lien".into());
        }
        match self {
            Recycle::System => system(file),
            Recycle::Folder(dir) => into_folder(dir, file),
            Recycle::Delete => {
                std::fs::remove_file(file).map_err(|e| format!("suppression impossible : {e}"))
            }
            Recycle::Unavailable => Err("pas de corbeille sur cet appareil".into()),
        }
    }
}

#[cfg(all(any(windows, target_os = "linux"), not(test)))]
fn system(file: &Path) -> Result<(), String> {
    trash::delete(file).map_err(|e| format!("mise à la corbeille impossible : {e}"))
}

/// Les tests de ce crate n'envoient jamais rien à la corbeille de l'utilisateur.
#[cfg(test)]
fn system(_file: &Path) -> Result<(), String> {
    panic!("corbeille du système demandée par un test : utiliser Recycle::Folder");
}

#[cfg(all(not(any(windows, target_os = "linux")), not(test)))]
fn system(_file: &Path) -> Result<(), String> {
    Err("pas de corbeille sur ce système".into())
}

/// Déplace `file` dans `dir` (créé au besoin), sous son nom, numéroté s'il est pris.
fn into_folder(dir: &Path, file: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("corbeille d'essai : {e}"))?;
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    for n in 0..10_000u32 {
        let target = if n == 0 {
            dir.join(&name)
        } else {
            dir.join(format!("{n} {name}"))
        };
        if target.exists() {
            continue;
        }
        return std::fs::rename(file, &target).map_err(|e| format!("corbeille d'essai : {e}"));
    }
    Err("corbeille d'essai pleine".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Le dossier d'essai prend un fichier ordinaire, numéroté si son nom est pris ; ni un
    /// dossier, ni un chemin relatif, ni un fichier absent.
    #[test]
    fn the_test_folder_takes_plain_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("corbeille");
        let recycle = Recycle::Folder(bin.clone());
        assert!(recycle.available());
        for _ in 0..2 {
            let file = dir.path().join("photos.zip");
            std::fs::write(&file, b"PK").unwrap();
            recycle.put(&file).unwrap();
            assert!(!file.exists());
        }
        assert!(bin.join("photos.zip").is_file());
        assert!(bin.join("1 photos.zip").is_file());
        assert!(recycle.put(Path::new("photos.zip")).is_err(), "relatif");
        assert!(recycle.put(dir.path()).is_err(), "dossier");
        assert!(recycle.put(&dir.path().join("absent.zip")).is_err());
        let none = Recycle::Unavailable;
        assert!(!none.available());
        let file = dir.path().join("reste.zip");
        std::fs::write(&file, b"PK").unwrap();
        assert!(none.put(&file).is_err());
        assert!(file.exists(), "rien n'est effacé sans corbeille");
    }

    /// Sans corbeille (Android), la suppression efface un fichier ordinaire, jamais un
    /// dossier ni un chemin relatif.
    #[test]
    fn delete_removes_plain_files_only() {
        let dir = tempfile::tempdir().unwrap();
        let recycle = Recycle::Delete;
        assert!(recycle.available());
        let file = dir.path().join("photos.zip");
        std::fs::write(&file, b"PK").unwrap();
        recycle.put(&file).unwrap();
        assert!(!file.exists());
        assert!(recycle.put(&file).is_err(), "déjà absent");
        assert!(recycle.put(dir.path()).is_err(), "dossier");
        assert!(dir.path().is_dir());
        assert!(recycle.put(Path::new("photos.zip")).is_err(), "relatif");
    }

    /// Garde des tests : la corbeille du système fait paniquer, avant de toucher au
    /// fichier.
    #[test]
    #[should_panic(expected = "corbeille du système")]
    fn the_system_trash_is_never_used_by_tests() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("archive.zip");
        std::fs::write(&file, b"PK").unwrap();
        let _ = Recycle::System.put(&file);
    }
}
