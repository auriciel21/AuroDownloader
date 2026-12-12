//! Ce que yt-dlp reçoit de la page d'une vidéo (détection des vidéos, décisions de
//! l'utilisateur du 2026-12-08) : `Referer`, `User-Agent` et cookies, ceux que l'extension
//! a relevés pour l'adresse de la vidéo (un flux repéré dans l'onglet, ou la page).
//!
//! Les cookies ne passent jamais dans la ligne de commande (sous Linux, tout utilisateur de
//! la machine la lit) : gardés au coffre comme l'en-tête `Cookie` d'une tâche (SPEC §5.1),
//! ils sont écrits juste avant chaque lancement de yt-dlp dans un fichier au format
//! Netscape lisible par l'utilisateur seul (`--cookies`), dans le dossier des outils, et
//! effacés dès que yt-dlp a fini ([`CookieFile`]) ; ceux qu'un arrêt brutal y laisse le
//! sont à l'ouverture des outils ([`clear_dir`]). Ils ne valent que pour l'hôte de
//! l'adresse de la vidéo, comme le navigateur les aurait envoyés.

use std::io::Write as _;
use std::path::{Path, PathBuf};

/// En-têtes qu'une vidéo accepte (`task.add` avec `media`, `media.probe`), en minuscules.
pub const MEDIA_HEADERS: [&str; 3] = ["referer", "user-agent", "cookie"];

/// Dossier des fichiers de cookies, dans celui des outils.
pub const COOKIE_DIR: &str = "cookies";

/// `Referer`, `User-Agent` et cookies d'une vidéo, pour l'hôte de son adresse.
#[derive(Clone, Default)]
pub struct PageAuth {
    referer: Option<String>,
    user_agent: Option<String>,
    /// Valeur de l'en-tête `Cookie` (`a=1; b=2`).
    cookie: Option<String>,
    /// Hôte de l'adresse de la vidéo : les cookies ne valent que pour lui.
    host: Option<String>,
    /// Adresse en HTTPS : les cookies ne partent pas en HTTP.
    secure: bool,
}

impl std::fmt::Debug for PageAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Ni cookie ni adresse (SPEC §8.2).
        f.debug_struct("PageAuth")
            .field("referer", &self.referer.is_some())
            .field("user_agent", &self.user_agent.is_some())
            .field("cookie", &self.cookie.is_some())
            .finish()
    }
}

/// Un fichier de cookies remis à yt-dlp ; effacé quand il tombe.
#[derive(Debug)]
pub struct CookieFile(PathBuf);

impl CookieFile {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for CookieFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Valeur d'un en-tête, casse du nom ignorée ; vide : absente.
fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim())
        .filter(|v| !v.is_empty())
}

impl PageAuth {
    /// Ce que `headers` donne pour la vidéo d'adresse `url` ; les autres en-têtes sont
    /// ignorés (le moteur les refuse à l'ajout).
    pub fn new(url: &str, headers: &[(String, String)]) -> PageAuth {
        let parsed = reqwest::Url::parse(url).ok();
        PageAuth {
            referer: header(headers, "referer").map(str::to_owned),
            user_agent: header(headers, "user-agent").map(str::to_owned),
            cookie: header(headers, "cookie").map(str::to_owned),
            host: parsed
                .as_ref()
                .and_then(|u| u.host_str())
                .map(str::to_ascii_lowercase),
            secure: parsed.is_some_and(|u| u.scheme() == "https"),
        }
    }

    /// Rien à transmettre.
    pub fn is_empty(&self) -> bool {
        self.referer.is_none() && self.user_agent.is_none() && self.cookie.is_none()
    }

    /// Ajoute à la commande de yt-dlp le `Referer` et le `User-Agent` (`--add-headers`),
    /// et les cookies par un fichier écrit dans `dir` (`--cookies`). Le fichier rendu doit
    /// vivre jusqu'à la fin de yt-dlp : il s'efface en tombant.
    pub fn apply(
        &self,
        command: &mut tokio::process::Command,
        dir: &Path,
    ) -> std::io::Result<Option<CookieFile>> {
        if let Some(referer) = &self.referer {
            command
                .arg("--add-headers")
                .arg(format!("Referer:{referer}"));
        }
        if let Some(agent) = &self.user_agent {
            command
                .arg("--add-headers")
                .arg(format!("User-Agent:{agent}"));
        }
        let Some(text) = self.netscape() else {
            return Ok(None);
        };
        let file = write_cookie_file(dir, &text)?;
        command.arg("--cookies").arg(file.path());
        Ok(Some(file))
    }

    /// Le fichier de cookies au format Netscape (celui que lit yt-dlp), chaque cookie pour
    /// l'hôte seul, chemin `/`, sans date d'expiration ; `None` sans cookie. Un cookie mal
    /// formé, ou qui casserait une ligne du fichier, est laissé.
    pub fn netscape(&self) -> Option<String> {
        let (cookie, host) = (self.cookie.as_deref()?, self.host.as_deref()?);
        let secure = if self.secure { "TRUE" } else { "FALSE" };
        let mut text = String::from("# Netscape HTTP Cookie File\n");
        let mut any = false;
        for pair in cookie.split(';') {
            let Some((name, value)) = pair.trim().split_once('=') else {
                continue;
            };
            let name = name.trim();
            if name.is_empty()
                || name.starts_with('#')
                || [name, value]
                    .iter()
                    .any(|s| s.chars().any(|c| c.is_control()))
            {
                continue;
            }
            text.push_str(&format!("{host}\tFALSE\t/\t{secure}\t0\t{name}\t{value}\n"));
            any = true;
        }
        any.then_some(text)
    }

    /// Les en-têtes d'une requête du moteur vers `url` (flux direct, liste HLS lue pour son
    /// chiffrement) : ceux de yt-dlp, complétés du `Referer` et du `User-Agent` de la page
    /// s'ils y manquent, et du `Cookie` si `url` est sur l'hôte de la vidéo (jamais de HTTPS
    /// vers HTTP). yt-dlp ne met plus les cookies dans `http_headers`.
    pub fn complete(&self, url: &str, headers: &[(String, String)]) -> Vec<(String, String)> {
        let mut list = headers.to_vec();
        let mut add = |name: &str, value: Option<&String>| {
            if let Some(value) = value
                && header(&list, name).is_none()
            {
                list.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
                list.push((name.to_owned(), value.clone()));
            }
        };
        add("Referer", self.referer.as_ref());
        add("User-Agent", self.user_agent.as_ref());
        let same_host = reqwest::Url::parse(url).ok().is_some_and(|u| {
            u.host_str()
                .is_some_and(|h| Some(h.to_ascii_lowercase()) == self.host)
                && (u.scheme() == "https" || !self.secure)
        });
        if same_host {
            add("Cookie", self.cookie.as_ref());
        }
        list
    }
}

/// Écrit `text` dans un nouveau fichier de `dir`, lisible par l'utilisateur seul (sous
/// Windows, le dossier des données l'est déjà).
fn write_cookie_file(dir: &Path, text: &str) -> std::io::Result<CookieFile> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let path = dir.join(format!("{}.txt", crate::store::new_id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = CookieFile(path);
    let mut handle = options.open(file.path())?;
    handle.write_all(text.as_bytes())?;
    handle.flush()?;
    Ok(file)
}

/// Efface les fichiers de cookies qu'un arrêt brutal a laissés dans `dir`.
pub fn clear_dir(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "txt") {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Garde les seuls en-têtes d'une vidéo ([`MEDIA_HEADERS`]) ; refuse les autres.
pub fn check_media_headers(headers: &[(String, String)]) -> Result<(), String> {
    match headers
        .iter()
        .find(|(n, _)| !MEDIA_HEADERS.contains(&n.to_ascii_lowercase().as_str()))
    {
        Some((name, _)) => Err(format!(
            "vidéo : en-tête {name} refusé (Referer, User-Agent et Cookie seulement)"
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn cookies_go_to_a_private_file_scoped_to_the_video_host() {
        let auth = PageAuth::new(
            "https://Cours.Example/v/master.m3u8?t=1",
            &pairs(&[
                ("cookie", "session=jeton; theme=dark;bad; =x; tab=a\tb"),
                ("Referer", "https://cours.example/lecon"),
            ]),
        );
        assert_eq!(
            auth.netscape().unwrap(),
            "# Netscape HTTP Cookie File\n\
             cours.example\tFALSE\t/\tTRUE\t0\tsession\tjeton\n\
             cours.example\tFALSE\t/\tTRUE\t0\ttheme\tdark\n"
        );
        // Ni cookie ni adresse dans le format de débogage.
        let shown = format!("{auth:?}");
        assert!(
            !shown.contains("jeton") && !shown.contains("cours"),
            "{shown}"
        );

        let dir = std::env::temp_dir().join(format!("auro-cookies-{}", crate::store::new_id()));
        let mut command = tokio::process::Command::new("yt-dlp");
        let file = auth.apply(&mut command, &dir).unwrap().unwrap();
        let args: Vec<String> = command
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args[..2],
            ["--add-headers", "Referer:https://cours.example/lecon"]
        );
        assert_eq!(args[2], "--cookies");
        assert_eq!(args[3], file.path().to_string_lossy());
        // Le secret n'est jamais dans la ligne de commande. Il n'a pas que des lettres
        // hexadécimales : le nom du fichier, aléatoire en hexadécimal, contenait « abc »
        // une fois sur 70 environ (CI du 2026-12-12).
        assert!(args.iter().all(|a| !a.contains("jeton")), "{args:?}");
        assert_eq!(
            std::fs::read_to_string(file.path()).unwrap(),
            auth.netscape().unwrap()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(file.path()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{mode:o}");
            let mode = std::fs::metadata(&dir).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "{mode:o}");
        }
        let path = file.path().to_owned();
        drop(file);
        assert!(!path.exists());

        // Un fichier laissé par un arrêt brutal s'efface à l'ouverture des outils.
        let left = auth
            .apply(&mut tokio::process::Command::new("x"), &dir)
            .unwrap()
            .unwrap();
        let path = left.path().to_owned();
        std::mem::forget(left);
        assert!(path.exists());
        clear_dir(&dir);
        assert!(!path.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn without_cookies_nothing_is_written() {
        let dir = std::env::temp_dir().join(format!("auro-cookies-{}", crate::store::new_id()));
        let auth = PageAuth::new("https://a.example/v.mp4", &pairs(&[("User-Agent", "UA/1")]));
        assert!(!auth.is_empty());
        let mut command = tokio::process::Command::new("yt-dlp");
        assert!(auth.apply(&mut command, &dir).unwrap().is_none());
        assert!(!dir.exists());
        assert!(PageAuth::new("https://a.example/", &[]).is_empty());
        // Un cookie pour une adresse sans hôte ne s'écrit pas.
        let odd = PageAuth::new("data:x", &pairs(&[("Cookie", "a=1")]));
        assert!(odd.netscape().is_none());
    }

    #[test]
    fn engine_requests_get_the_cookie_only_on_the_video_host() {
        let auth = PageAuth::new(
            "https://cours.example/v/master.m3u8",
            &pairs(&[
                ("Cookie", "session=abc"),
                ("Referer", "https://cours.example/lecon"),
                ("User-Agent", "UA/1"),
            ]),
        );
        let given = pairs(&[("user-agent", "yt-dlp UA")]);
        let same = auth.complete("https://COURS.example/v/720.m3u8", &given);
        assert_eq!(
            same,
            pairs(&[
                ("user-agent", "yt-dlp UA"),
                ("Referer", "https://cours.example/lecon"),
                ("Cookie", "session=abc"),
            ])
        );
        let cdn = auth.complete("https://cdn.example/seg.m3u8", &[]);
        assert!(cdn.iter().all(|(n, _)| n != "Cookie"), "{cdn:?}");
        // Jamais de HTTPS vers HTTP.
        let plain = auth.complete("http://cours.example/v/720.m3u8", &[]);
        assert!(plain.iter().all(|(n, _)| n != "Cookie"), "{plain:?}");
    }

    #[test]
    fn only_page_headers_are_accepted() {
        assert!(
            check_media_headers(&pairs(&[
                ("Referer", "r"),
                ("user-agent", "u"),
                ("COOKIE", "c")
            ]))
            .is_ok()
        );
        let refused = check_media_headers(&pairs(&[("Authorization", "secret")])).unwrap_err();
        assert!(refused.contains("Authorization") && !refused.contains("secret"));
    }
}
