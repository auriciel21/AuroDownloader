//! Rubrique « Navigateurs » des Options (SPEC §7.34) : navigateurs trouvés sur la machine, et
//! extension proposée à Firefox. Lecture seule : rien n'est écrit dans le registre ni dans
//! le profil d'un navigateur, et aucun profil n'est lu.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Extension signée par Mozilla, dans le dossier `extensions` de l'installation.
const FIREFOX_XPI: &str = "AuroDownloader-firefox.xpi";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Browser {
    pub id: &'static str,
    pub found: bool,
    /// L'application sait lancer l'installation de l'extension ; sinon, à la main.
    pub install: bool,
}

/// Navigateurs montrés, dans l'ordre. `find` rend le programme d'un navigateur ; `readable`
/// dit si Firefox pourra lire l'extension signée.
fn list(
    extensions: &Path,
    find: impl Fn(&str) -> Option<PathBuf>,
    readable: impl Fn(&Path) -> bool,
) -> Vec<Browser> {
    ["firefox", "edge", "chrome"]
        .into_iter()
        .map(|id| {
            let program = find(id);
            Browser {
                id,
                found: program.is_some(),
                install: id == "firefox"
                    && program.is_some_and(|p| readable(&p))
                    && extensions.join(FIREFOX_XPI).is_file(),
            }
        })
        .collect()
}

pub fn detect(extensions: &Path) -> Vec<Browser> {
    list(extensions, find, reads_our_files)
}

/// Ouvre Firefox sur l'extension signée : il demande lui-même l'accord de l'utilisateur.
pub fn install_in_firefox(extensions: &Path) -> Result<(), String> {
    let xpi = extensions.join(FIREFOX_XPI);
    if !xpi.is_file() {
        return Err("extension signée pour Firefox introuvable".into());
    }
    let program = find("firefox").ok_or("Firefox introuvable")?;
    let mut child = auro_engine::launch::spawn_detached(&mut command(&program, &xpi), false)
        .map_err(|e| e.to_string())?;
    // Attendu à part : sous Unix, il resterait sinon en processus défunt.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Le navigateur garde son environnement pour le relais qu'il lance : celui d'un essai
/// (`AURO_DAEMON`, incident du 2026-12-29) ne lui passe jamais.
fn command(program: &Path, xpi: &Path) -> Command {
    let mut command = Command::new(program);
    command.arg(xpi);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("AURO_") {
            command.env_remove(name);
        }
    }
    // Retiré même s'il est posé entre-temps.
    command.env_remove("AURO_DAEMON");
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    command
}

/// Programme d'un navigateur, déclaré à Windows (`App Paths`) par son installateur.
#[cfg(windows)]
fn find(id: &str) -> Option<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
    let exe = match id {
        "firefox" => "firefox.exe",
        "edge" => "msedge.exe",
        "chrome" => "chrome.exe",
        _ => return None,
    };
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}");
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| {
            let value: String = RegKey::predef(root)
                .open_subkey_with_flags(&key, KEY_READ)
                .and_then(|key| key.get_value(""))
                .ok()?;
            let program = PathBuf::from(value.trim_matches('"'));
            (program.is_absolute() && program.is_file()).then_some(program)
        })
}

#[cfg(not(windows))]
fn find(id: &str) -> Option<PathBuf> {
    find_in(id, &std::env::var_os("PATH")?)
}

/// Programme d'un navigateur dans les dossiers absolus de `path`.
#[cfg(not(windows))]
fn find_in(id: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    let names: &[&str] = match id {
        "firefox" => &["firefox", "firefox-esr"],
        "edge" => &["microsoft-edge", "microsoft-edge-stable"],
        "chrome" => &["google-chrome", "google-chrome-stable", "chromium"],
        _ => return None,
    };
    names.iter().find_map(|name| {
        std::env::split_paths(path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(name))
            .find(|program| program.is_file())
    })
}

/// Firefox en paquet Snap (celui d'Ubuntu) ne voit pas les fichiers de notre installation.
fn reads_our_files(_program: &Path) -> bool {
    cfg!(windows) || !Path::new("/snap/bin/firefox").exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_firefox_with_its_signed_extension_is_installed_from_here() {
        let dir = tempfile::tempdir().unwrap();
        let all = |id: &str| Some(PathBuf::from(id));
        let state = |list: Vec<Browser>| {
            list.into_iter()
                .map(|b| (b.id, b.found, b.install))
                .collect::<Vec<_>>()
        };
        let manual = [
            ("firefox", true, false),
            ("edge", true, false),
            ("chrome", true, false),
        ];
        assert_eq!(state(list(dir.path(), all, |_| true)), manual, "sans .xpi");
        std::fs::write(dir.path().join(FIREFOX_XPI), b"xpi").unwrap();
        assert_eq!(state(list(dir.path(), all, |_| false)), manual, "Snap");
        assert_eq!(
            state(list(dir.path(), all, |_| true))[0],
            ("firefox", true, true)
        );
        assert_eq!(
            state(list(dir.path(), |_| None, |_| true)),
            [
                ("firefox", false, false),
                ("edge", false, false),
                ("chrome", false, false)
            ]
        );
    }

    #[test]
    fn firefox_receives_the_extension_alone_and_never_a_trial_engine() {
        let command = command(Path::new("firefox"), Path::new("/a b/x.xpi"));
        assert_eq!(command.get_args().collect::<Vec<_>>(), ["/a b/x.xpi"]);
        assert!(
            command
                .get_envs()
                .any(|(name, value)| name == "AURO_DAEMON" && value.is_none())
        );
    }

    #[test]
    fn a_missing_signed_extension_starts_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(install_in_firefox(dir.path()).is_err());
    }

    #[cfg(not(windows))]
    #[test]
    fn a_browser_is_found_only_in_absolute_folders_of_the_path() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("microsoft-edge-stable"), b"").unwrap();
        let path = std::env::join_paths([Path::new("."), dir.path()]).unwrap();
        assert_eq!(
            find_in("edge", &path),
            Some(dir.path().join("microsoft-edge-stable"))
        );
        assert_eq!(find_in("firefox", &path), None);
        assert_eq!(find_in("opera", &path), None);
    }
}
