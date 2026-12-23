//! Extraction (SPEC §7.17) : yt-dlp lit une page et décrit sa vidéo (`yt-dlp -J`). Le
//! moteur ne garde de sa réponse que ce que le protocole montre (`media.probe`).
//!
//! yt-dlp est lancé sans interpréteur de commandes, avec l'adresse après `--` (elle ne peut
//! pas passer pour une option), sans la configuration de l'utilisateur (`--ignore-config`) ni
//! cache, sans fenêtre de console sous Windows, et tué s'il dépasse son délai ou si
//! l'appelant abandonne.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use serde_json::Value;
use tokio::io::AsyncReadExt;

use super::auth::{CookieFile, PageAuth};

/// Délai d'une extraction.
pub const PROBE_TIMEOUT: Duration = Duration::from_secs(90);

/// Taille maximale de la réponse de yt-dlp : un garde-fou.
const MAX_OUTPUT: usize = 64 << 20;

/// Une vidéo décrite par yt-dlp.
#[derive(Debug, Clone, PartialEq)]
pub struct Probe {
    pub title: String,
    pub duration_s: Option<f64>,
    pub extractor: Option<String>,
    pub thumbnail: Option<String>,
    pub formats: Vec<Format>,
    /// Langues des sous-titres proposés que le moteur sait télécharger (hors sous-titres
    /// automatiques ; formats retenus : `pick_subtitle`).
    pub subtitles: Vec<String>,
}

/// Vidéos d'une liste de lecture montrées au plus (SPEC §7.29, décision de l'utilisateur
/// du 2026-12-23).
pub const MAX_PLAYLIST: usize = 200;

/// Titre d'une liste ou d'une vidéo de la liste, en caractères, au plus.
const MAX_TITLE: usize = 200;

/// Nom du sous-dossier d'une liste, en caractères, au plus.
const MAX_FOLDER: usize = 100;

/// Ce que décrit une page : une vidéo, ou une liste de lecture quand l'appelant les
/// accepte (`playlist` de `media.probe`, SPEC §7.29).
#[derive(Debug, Clone, PartialEq)]
pub enum Described {
    Video(Probe),
    Playlist(Playlist),
}

/// Une liste de lecture lue sans décrire chaque vidéo (`--flat-playlist`).
#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    pub title: String,
    /// Nom du sous-dossier des vidéos : le titre nettoyé ([`crate::net::filename::sanitize`]).
    pub folder: String,
    pub extractor: Option<String>,
    /// [`MAX_PLAYLIST`] au plus, dans l'ordre de la liste.
    pub entries: Vec<Entry>,
    /// La liste a plus de [`MAX_PLAYLIST`] vidéos.
    pub truncated: bool,
}

/// Une vidéo d'une liste de lecture.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// Rang dans la liste, à partir de 1.
    pub index: u32,
    /// Adresse de sa page, `http` ou `https`.
    pub page_url: String,
    pub title: Option<String>,
    pub duration_s: Option<f64>,
}

/// Un format proposé.
#[derive(Debug, Clone, PartialEq)]
pub struct Format {
    pub format_id: String,
    pub ext: String,
    /// Codec vidéo ; `None` : pas de vidéo (audio seul).
    pub vcodec: Option<String>,
    /// Codec audio ; `None` : pas d'audio (vidéo seule).
    pub acodec: Option<String>,
    pub width: Option<u64>,
    pub height: Option<u64>,
    pub fps: Option<f64>,
    /// Débit total, en kbit/s.
    pub tbr: Option<f64>,
    /// Taille en octets, exacte ou estimée ([`Format::filesize_approx`]).
    pub filesize: Option<u64>,
    pub filesize_approx: bool,
    /// `https`, `m3u8_native`, `http_dash_segments`…
    pub protocol: String,
    /// Protégé par DRM (ou peut-être) : jamais téléchargé (SPEC §8.3).
    pub drm: bool,
    pub note: Option<String>,
}

/// Échec d'une extraction.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ExtractError {
    /// yt-dlp a échoué : son dernier message, sans adresse.
    #[error("{0}")]
    Failed(String),
    #[error("yt-dlp n'a pas répondu dans le délai")]
    Timeout,
    #[error("yt-dlp n'a pas pu être lancé : {0}")]
    Launch(String),
}

/// Commande yt-dlp avec les options communes à tous ses usages.
pub(crate) fn ytdlp_command(ytdlp: &Path, client: &crate::net::Client) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(ytdlp);
    // Proxy du moteur (F-07) : celui du système, rien à dire ; en direct, `--proxy ""`
    // (sans quoi yt-dlp prendrait celui du système) ; manuel, par l'environnement, où
    // l'identifiant ne se lit pas par les autres utilisateurs.
    let proxy = client.proxy();
    match crate::net::proxy::route(&proxy, client.is_public_only()) {
        crate::net::proxy::Route::System => {}
        crate::net::proxy::Route::Direct => {
            command.args(["--proxy", ""]);
            // ffmpeg, que yt-dlp lance pour les flux fragmentés, lit les variables de proxy
            // héritées : retirées aussi (audit V11).
            for (key, _) in
                crate::net::proxy::environment(&proxy, client.is_public_only()).unwrap_or_default()
            {
                command.env_remove(key);
            }
        }
        crate::net::proxy::Route::Manual => {
            for (key, value) in
                crate::net::proxy::environment(&proxy, client.is_public_only()).unwrap_or_default()
            {
                command.env(key, value);
            }
        }
    }
    command
        .args(["--ignore-config", "--no-cache-dir", "--no-color"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    super::process::prepare(&mut command);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW : pas de fenêtre de console.
        command.creation_flags(0x0800_0000);
    }
    command
}

/// Options d'une lecture de page par yt-dlp (`-J` : simulation, rien n'est écrit).
/// `--write-subs` : certains extracteurs (PeerTube) ne cherchent les sous-titres que s'ils
/// sont demandés ; sans lui, ils n'en rendent aucun (essai réel du 2026-11-09).
const READ_PAGE: [&str; 4] = ["-J", "--no-playlist", "--no-warnings", "--write-subs"];

/// L'adresse d'une vidéo et ce que yt-dlp reçoit de sa page ([`PageAuth`]), avec le
/// dossier où écrire le fichier de cookies.
#[derive(Debug, Clone, Copy)]
pub struct Page<'a> {
    pub url: &'a str,
    pub auth: &'a PageAuth,
    pub cookie_dir: &'a Path,
}

/// Commande yt-dlp pour `page` : options communes, en-têtes et cookies de la page. Le
/// fichier de cookies rendu doit vivre jusqu'à la fin de yt-dlp.
pub(crate) fn ytdlp_for(
    ytdlp: &Path,
    client: &crate::net::Client,
    page: Page<'_>,
) -> Result<(tokio::process::Command, Option<CookieFile>), ExtractError> {
    let mut command = ytdlp_command(ytdlp, client);
    let cookies = page
        .auth
        .apply(&mut command, page.cookie_dir)
        .map_err(|e| ExtractError::Launch(format!("fichier des cookies : {e}")))?;
    Ok((command, cookies))
}

/// Décrit la vidéo de `page` (`yt-dlp -J --no-playlist`). Un format HLS chiffré y est
/// marqué protégé, comme un DRM ([`super::hls`]). Une liste de lecture est refusée.
pub async fn probe(
    ytdlp: &Path,
    client: &crate::net::Client,
    page: Page<'_>,
    timeout: Duration,
) -> Result<Probe, ExtractError> {
    match describe(ytdlp, client, page, timeout, false).await? {
        Described::Video(probe) => Ok(probe),
        Described::Playlist(_) => Err(playlist_refused()),
    }
}

/// Décrit la vidéo de `page`, ou, avec `playlist`, la liste de lecture qu'elle est
/// (SPEC §7.29) : un seul appel de yt-dlp, qui ne lit que le titre et l'adresse de chaque
/// vidéo (`--flat-playlist`), [`MAX_PLAYLIST`] plus une pour savoir si la liste est coupée.
/// Une page à la fois vidéo et liste (vidéo ouverte dans une liste) rend sa vidéo
/// (`--no-playlist`).
pub async fn describe(
    ytdlp: &Path,
    client: &crate::net::Client,
    page: Page<'_>,
    timeout: Duration,
    playlist: bool,
) -> Result<Described, ExtractError> {
    let (mut command, _cookies) = ytdlp_for(ytdlp, client, page)?;
    command.args(READ_PAGE);
    let mut address = std::borrow::Cow::Borrowed(page.url);
    if playlist {
        command
            .args(["--flat-playlist", "--playlist-end"])
            .arg((MAX_PLAYLIST + 1).to_string());
        if let Some(clean) = peertube_list_address(page.url) {
            address = std::borrow::Cow::Owned(clean);
        }
    }
    command.arg("--").arg(address.as_ref());
    let output = run(command, timeout).await?;
    let json: Value = serde_json::from_slice(&output)
        .map_err(|_| ExtractError::Failed("réponse de yt-dlp illisible".into()))?;
    if playlist && is_playlist(&json) {
        return parse_playlist(&json).map(Described::Playlist);
    }
    let mut probe = parse_probe(&json)?;
    mark_encrypted(&mut probe, &json, client, page.auth).await;
    Ok(Described::Video(probe))
}

/// L'adresse d'une liste PeerTube (`/w/p/<id>`, `/videos/watch/playlist/<id>`) sans son
/// paramètre `playlistPosition`, que PeerTube ajoute dans la barre d'adresse dès que la liste
/// joue : yt-dlp le garde dans l'identifiant de la liste et n'en lit aucune vidéo (essai réel
/// du 2026-12-23). `None` : adresse à passer telle quelle.
pub(crate) fn peertube_list_address(url: &str) -> Option<String> {
    let mut parsed = reqwest::Url::parse(url).ok()?;
    let segments: Vec<&str> = parsed.path_segments()?.collect();
    let list = matches!(segments.as_slice(), ["w", "p", id] if !id.is_empty())
        || matches!(segments.as_slice(), ["videos", "watch", "playlist", id] if !id.is_empty());
    if !list || !parsed.query_pairs().any(|(k, _)| k == "playlistPosition") {
        return None;
    }
    let kept: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| k != "playlistPosition")
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept.is_empty() {
        parsed.set_query(None);
    } else {
        parsed.query_pairs_mut().clear().extend_pairs(kept);
    }
    Some(parsed.into())
}

/// Refus d'une liste de lecture quand l'appelant ne les accepte pas.
fn playlist_refused() -> ExtractError {
    ExtractError::Failed("liste de lecture : seule une page de vidéo est prise en charge".into())
}

fn is_playlist(json: &Value) -> bool {
    json["_type"].as_str() == Some("playlist")
}

/// La liste de lecture rendue par `yt-dlp -J --flat-playlist` (SPEC §7.29). Une entrée
/// sans page `http(s)`, ou qui est elle-même une liste, est ignorée, son rang gardé ; une
/// liste sans vidéo est refusée. La page d'une entrée est `webpage_url`, sauf si c'est celle
/// de la liste (fichiers d'un élément d'Internet Archive, essai réel du 2026-12-23) : alors
/// son `url` ; une page déjà donnée par une entrée précédente est ignorée.
pub(crate) fn parse_playlist(json: &Value) -> Result<Playlist, ExtractError> {
    let raw: &[Value] = json["entries"].as_array().map_or(&[], Vec::as_slice);
    let list_page = text(&json["webpage_url"]);
    let usable = |u: &String| is_web_page(u) && list_page.as_ref() != Some(u);
    let mut entries: Vec<Entry> = Vec::new();
    for (i, entry) in raw.iter().take(MAX_PLAYLIST).enumerate() {
        if is_playlist(entry) {
            continue;
        }
        let Some(page_url) = text(&entry["webpage_url"])
            .filter(usable)
            .or_else(|| text(&entry["url"]).filter(usable))
        else {
            continue;
        };
        if entries.iter().any(|e| e.page_url == page_url) {
            continue;
        }
        entries.push(Entry {
            index: u32::try_from(i + 1).unwrap_or(u32::MAX),
            page_url,
            title: text(&entry["title"]).and_then(|t| clean_title(&t)),
            duration_s: entry["duration"]
                .as_f64()
                .filter(|d| d.is_finite() && *d >= 0.0),
        });
    }
    if entries.is_empty() {
        return Err(ExtractError::Failed(
            "liste de lecture sans vidéo à proposer".into(),
        ));
    }
    let truncated = raw.len() > MAX_PLAYLIST
        || json["playlist_count"]
            .as_u64()
            .is_some_and(|n| n > MAX_PLAYLIST as u64);
    let title = text(&json["title"])
        .and_then(|t| clean_title(&t))
        .unwrap_or_else(|| "Liste de lecture".to_owned());
    Ok(Playlist {
        folder: playlist_folder(&title),
        title,
        extractor: text(&json["extractor_key"]).or_else(|| text(&json["extractor"])),
        entries,
        truncated,
    })
}

/// Une adresse de page web (`http` ou `https`).
fn is_web_page(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

/// Un titre sans caractère de contrôle, sans espaces autour, [`MAX_TITLE`] caractères au
/// plus ; vide : aucun.
fn clean_title(raw: &str) -> Option<String> {
    let kept: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let title: String = kept.trim().chars().take(MAX_TITLE).collect();
    let title = title.trim_end().to_owned();
    (!title.is_empty()).then_some(title)
}

/// Sous-dossier des vidéos d'une liste : son titre nettoyé, [`MAX_FOLDER`] caractères au
/// plus ; « Liste de lecture » s'il n'en reste rien.
fn playlist_folder(title: &str) -> String {
    use crate::net::filename::{NameRules, sanitize};
    let short: String = title.chars().take(MAX_FOLDER).collect();
    match sanitize(&short, NameRules::native()) {
        name if name.is_empty() || name == "." || name == ".." => "Liste de lecture".to_owned(),
        name => name,
    }
}

/// Listes HLS lues au plus par une description.
const MAX_HLS_CHECKED: usize = 12;

/// Un format HLS de la réponse de yt-dlp : identifiant, adresse de la liste, en-têtes.
type HlsFormat = (String, String, Vec<(String, String)>);

/// Les formats HLS de la réponse de yt-dlp.
fn hls_formats(json: &Value) -> Vec<HlsFormat> {
    let list: Vec<&Value> = match json["formats"].as_array() {
        Some(list) => list.iter().collect(),
        None => vec![json],
    };
    list.into_iter()
        .filter(|f| text(&f["protocol"]).is_some_and(|p| super::hls::is_hls(&p)))
        .filter_map(|f| Some((text(&f["format_id"])?, text(&f["url"])?, headers_of(f))))
        .collect()
}

/// Marque protégés (`drm`) les formats HLS dont la liste est chiffrée. Une liste qui ne
/// se lit pas est laissée : l'exécution la relira avant de télécharger.
async fn mark_encrypted(
    probe: &mut Probe,
    json: &Value,
    client: &crate::net::Client,
    auth: &PageAuth,
) {
    let mut urls: Vec<(String, Vec<(String, String)>)> = Vec::new();
    let formats = hls_formats(json);
    for (_, url, headers) in &formats {
        if urls.len() < MAX_HLS_CHECKED && !urls.iter().any(|(u, _)| u == url) {
            urls.push((url.clone(), auth.complete(url, headers)));
        }
    }
    let verdicts = futures_util::future::join_all(
        urls.iter()
            .map(|(url, headers)| super::hls::check(client, url, headers)),
    )
    .await;
    let encrypted: Vec<&str> = urls
        .iter()
        .zip(verdicts)
        .filter(|(_, v)| matches!(v, Ok(super::hls::Verdict::Encrypted)))
        .map(|((url, _), _)| url.as_str())
        .collect();
    for format in &mut probe.formats {
        if formats
            .iter()
            .any(|(id, url, _)| id == &format.format_id && encrypted.contains(&url.as_str()))
        {
            format.drm = true;
        }
    }
}

/// Lance la commande et rend sa sortie ; un code de retour non nul rend le dernier message
/// d'erreur de yt-dlp.
async fn run(
    mut command: tokio::process::Command,
    timeout: Duration,
) -> Result<Vec<u8>, ExtractError> {
    // L'arbre de yt-dlp meurt avec `_tree`, à la fin, sur un délai dépassé ou si
    // l'appelant abandonne.
    let (mut child, tree) =
        super::process::spawn(&mut command).map_err(|e| ExtractError::Launch(e.to_string()))?;
    let launch = |e: std::io::Error| ExtractError::Launch(e.to_string());
    let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
        return Err(ExtractError::Launch("sorties de yt-dlp absentes".into()));
    };
    // Lectures bornées en cours de route (audit V12) : la réponse au plus `MAX_OUTPUT`,
    // les messages réduits à leur fin, là où yt-dlp écrit son erreur. Les messages se lisent
    // à côté, pour que yt-dlp ne bloque jamais sur un tuyau plein.
    let messages = tokio::spawn(read_tail(stderr, MESSAGES_KEPT));
    let work = async {
        let mut out = Vec::new();
        stdout
            .take(MAX_OUTPUT as u64 + 1)
            .read_to_end(&mut out)
            .await
            .map_err(launch)?;
        if out.len() > MAX_OUTPUT {
            // L'arbre de yt-dlp est tué avec `tree`.
            return Err(ExtractError::Failed("réponse de yt-dlp trop longue".into()));
        }
        let status = super::process::wait(&mut child, tree)
            .await
            .map_err(launch)?;
        Ok((out, status))
    };
    let (out, status) = tokio::time::timeout(timeout, work)
        .await
        .map_err(|_| ExtractError::Timeout)??;
    if !status.success() {
        let stderr = messages.await.ok().and_then(Result::ok).unwrap_or_default();
        return Err(ExtractError::Failed(error_message(&stderr)));
    }
    Ok(out)
}

/// Messages de yt-dlp gardés, les derniers.
const MESSAGES_KEPT: usize = 64 << 10;

/// Lit `reader` jusqu'au bout et n'en garde que les `keep` derniers octets.
async fn read_tail(
    mut reader: impl tokio::io::AsyncRead + Unpin,
    keep: usize,
) -> std::io::Result<Vec<u8>> {
    let mut tail = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = reader.read(&mut chunk).await?;
        if n == 0 {
            return Ok(tail);
        }
        tail.extend_from_slice(&chunk[..n]);
        if tail.len() > keep {
            let cut = tail.len() - keep;
            tail.drain(..cut);
        }
    }
}

/// Le dernier message `ERROR:` de yt-dlp (sinon sa dernière ligne), sans adresse (SPEC
/// §8.2), raccourci.
pub(crate) fn error_message(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let line = lines
        .iter()
        .rev()
        .find(|l| l.starts_with("ERROR:"))
        .or(lines.last())
        .copied()
        .unwrap_or("yt-dlp a échoué sans message");
    let cleaned: Vec<String> = line
        .trim_start_matches("ERROR:")
        .split_whitespace()
        .map(|word| {
            let bare = word.trim_start_matches(['(', '[', '<', '"', '\'']);
            if bare.starts_with("http://") || bare.starts_with("https://") {
                "<adresse>".to_owned()
            } else {
                word.to_owned()
            }
        })
        .collect();
    let mut message = cleaned.join(" ");
    if message.chars().count() > 300 {
        message = message.chars().take(300).collect::<String>() + "…";
    }
    message
}

fn text(v: &Value) -> Option<String> {
    v.as_str().filter(|s| !s.is_empty()).map(str::to_owned)
}

/// Extension d'un format rendue par yt-dlp : elle entre dans le nom du fichier final, des
/// flux et dans le modèle `-o` de yt-dlp. Seulement 1 à 10 lettres ou chiffres ASCII ; une
/// autre valeur (`mp4/../../x`) devient `bin` (audit V3, défense en profondeur : le
/// yt-dlp officiel les vérifie aussi depuis 2024.07.01). Absente, elle reste vide.
fn clean_ext(ext: Option<String>) -> String {
    match ext {
        None => String::new(),
        Some(e) if (1..=10).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric()) => e,
        Some(_) => "bin".into(),
    }
}

/// Un codec ; `none` (absent) devient `None`.
fn codec(v: &Value) -> Option<String> {
    text(v).filter(|c| c != "none")
}

fn parse_probe(json: &Value) -> Result<Probe, ExtractError> {
    if is_playlist(json) {
        return Err(playlist_refused());
    }
    let mut formats: Vec<Format> = match json["formats"].as_array() {
        Some(list) => list.iter().filter_map(parse_format).collect(),
        // Une vidéo à format unique : yt-dlp le décrit à la racine.
        None => parse_format(json).into_iter().collect(),
    };
    if let Some(file) = formats.iter().find(|f| not_media(f)).map(|f| f.ext.clone()) {
        formats.retain(|f| !not_media(f));
        if formats.is_empty() {
            return Err(not_a_video(&file));
        }
    }
    if formats.is_empty() {
        return Err(ExtractError::Failed("aucun format trouvé".into()));
    }
    let mut subtitles: Vec<String> = parse_subtitles(json)
        .into_iter()
        .map(|s| s.language)
        .collect();
    subtitles.sort();
    Ok(Probe {
        title: text(&json["title"]).unwrap_or_else(|| "vidéo".into()),
        duration_s: json["duration"].as_f64(),
        extractor: text(&json["extractor_key"]).or_else(|| text(&json["extractor"])),
        thumbnail: text(&json["thumbnail"]),
        formats,
        subtitles,
    })
}

/// Un format qui n'est sûrement pas une vidéo ni un son : sans codec annoncé, et avec
/// l'extension d'un document, d'une archive, d'une image ou d'un programme (types de
/// `rules::category`, ceux de l'application). yt-dlp rend toute adresse qui n'est pas une
/// page web « comme un lien direct vers une vidéo » : un PDF ouvert dans le navigateur
/// devenait une vidéo à télécharger (essai de l'extension du 2026-12-03). Un format sans
/// codec mais d'extension de vidéo, de son ou inconnue reste proposé.
fn not_media(format: &Format) -> bool {
    format.vcodec.is_none()
        && format.acodec.is_none()
        && !format.ext.is_empty()
        && matches!(
            crate::rules::category(&format!("f.{}", format.ext)),
            "compressed" | "documents" | "images" | "programs"
        )
}

/// Refus d'une page qui est un fichier ordinaire (`pdf`, `zip`…), à télécharger tel quel.
fn not_a_video(ext: &str) -> ExtractError {
    ExtractError::Failed(format!(
        "cette adresse est un fichier .{ext}, pas une vidéo : à télécharger tel quel"
    ))
}

fn parse_format(f: &Value) -> Option<Format> {
    let format_id = text(&f["format_id"])?;
    let (filesize, filesize_approx) = match f["filesize"].as_u64() {
        Some(size) => (Some(size), false),
        None => (f["filesize_approx"].as_f64().map(|s| s as u64), true),
    };
    Some(Format {
        format_id,
        ext: clean_ext(text(&f["ext"])),
        vcodec: codec(&f["vcodec"]),
        acodec: codec(&f["acodec"]),
        width: f["width"].as_u64(),
        height: f["height"].as_u64(),
        fps: f["fps"].as_f64(),
        tbr: f["tbr"].as_f64(),
        filesize,
        filesize_approx: filesize.is_some() && filesize_approx,
        protocol: text(&f["protocol"]).unwrap_or_else(|| "https".into()),
        // `has_drm` : vrai, faux, ou « maybe ».
        drm: matches!(&f["has_drm"], Value::Bool(true) | Value::String(_)),
        note: text(&f["format_note"]),
    })
}

#[cfg(test)]
pub(crate) mod tests;

/// Les flux qu'un format retient (`yt-dlp -J -f <format>`), avec ce qu'il faut pour les
/// télécharger : adresse et en-têtes, valables quelques heures.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolution {
    pub title: String,
    pub duration_s: Option<f64>,
    pub streams: Vec<Resolved>,
    /// Sous-titres proposés que le moteur sait télécharger, un par langue.
    pub subtitles: Vec<Subtitle>,
}

/// Un sous-titre d'une langue (F-24), au format retenu par [`pick_subtitle`].
#[derive(Debug, Clone, PartialEq)]
pub struct Subtitle {
    pub language: String,
    /// `srt`, `vtt`… : l'extension de son fichier.
    pub ext: String,
    pub source: SubtitleSource,
}

/// D'où vient un sous-titre.
#[derive(Debug, Clone, PartialEq)]
pub enum SubtitleSource {
    /// Fichier à télécharger d'un seul tenant (`http`, `https`), avec ses en-têtes.
    Url {
        url: String,
        headers: Vec<(String, String)>,
    },
    /// Texte donné tel quel par yt-dlp.
    Data(String),
}

/// Formats de sous-titres retenus, par ordre de préférence : `.srt` d'abord (lu partout),
/// puis WebVTT, puis les autres formats que les lecteurs savent lire. Les formats propres à
/// un site (`json3`, `srv3`…) sont écartés. Pas de conversion (décision du 2026-11-09).
const SUBTITLE_FORMATS: [&str; 6] = ["srt", "vtt", "ass", "ssa", "ttml", "dfxp"];

/// Taille maximale d'un sous-titre donné en ligne par yt-dlp.
const MAX_SUBTITLE_DATA: usize = 8 << 20;

/// Le format retenu parmi ceux d'une langue : le premier de [`SUBTITLE_FORMATS`] qui se
/// télécharge d'un seul tenant (ni HLS ni DASH : le moteur ne passe pas par yt-dlp pour un
/// sous-titre), ou qui est donné en ligne.
fn pick_subtitle(
    language: &str,
    formats: &[Value],
    page_headers: &[(String, String)],
) -> Option<Subtitle> {
    SUBTITLE_FORMATS.iter().find_map(|wanted| {
        formats.iter().find_map(|f| {
            let ext = text(&f["ext"])?;
            if ext != *wanted {
                return None;
            }
            let source = if let Some(data) = f["data"].as_str() {
                if data.len() > MAX_SUBTITLE_DATA {
                    return None;
                }
                SubtitleSource::Data(data.to_owned())
            } else {
                let url = text(&f["url"])?;
                let direct = text(&f["protocol"])
                    .as_deref()
                    .is_none_or(|p| matches!(p, "http" | "https"))
                    && (url.starts_with("https://") || url.starts_with("http://"))
                    && f.get("fragments").is_none_or(Value::is_null);
                if !direct {
                    return None;
                }
                let headers = if f["http_headers"].is_object() {
                    headers_of(f)
                } else {
                    page_headers.to_vec()
                };
                SubtitleSource::Url { url, headers }
            };
            Some(Subtitle {
                language: language.to_owned(),
                ext,
                source,
            })
        })
    })
}

/// En-têtes `http_headers` d'un format ou de la page.
fn headers_of(v: &Value) -> Vec<(String, String)> {
    v["http_headers"]
        .as_object()
        .map(|h| {
            h.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

/// Les sous-titres de la page (hors automatiques) que le moteur sait télécharger, par
/// langue. Un code de langue étrange (hors lettres, chiffres, `-` et `_`) est écarté : il
/// entre dans un nom de fichier.
fn parse_subtitles(json: &Value) -> Vec<Subtitle> {
    let page_headers = headers_of(json);
    let Some(langs) = json["subtitles"].as_object() else {
        return Vec::new();
    };
    langs
        .iter()
        .filter(|(lang, _)| {
            !lang.is_empty()
                && lang.len() <= 20
                && lang
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
        .filter_map(|(lang, formats)| pick_subtitle(lang, formats.as_array()?, &page_headers))
        .collect()
}

/// Un flux retenu.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolved {
    pub format_id: String,
    pub ext: String,
    pub protocol: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub size: Option<u64>,
    pub has_video: bool,
    pub has_audio: bool,
    pub drm: bool,
    /// Téléchargé par le moteur (`http`, `https`, d'un seul tenant) ; sinon par yt-dlp
    /// (HLS, DASH à fragments).
    pub direct: bool,
}

/// Résout `format` pour `page`.
pub async fn resolve(
    ytdlp: &Path,
    client: &crate::net::Client,
    page: Page<'_>,
    format: &str,
    timeout: Duration,
) -> Result<Resolution, ExtractError> {
    let (mut command, _cookies) = ytdlp_for(ytdlp, client, page)?;
    command.args(READ_PAGE).args(["-f", format, "--", page.url]);
    let output = run(command, timeout).await?;
    let json: Value = serde_json::from_slice(&output)
        .map_err(|_| ExtractError::Failed("réponse de yt-dlp illisible".into()))?;
    parse_resolution(&json)
}

pub(crate) fn parse_resolution(json: &Value) -> Result<Resolution, ExtractError> {
    if json["_type"].as_str() == Some("playlist") {
        return Err(ExtractError::Failed(
            "liste de lecture : seule une page de vidéo est prise en charge".into(),
        ));
    }
    let chosen: Vec<&Value> = match json["requested_formats"].as_array() {
        Some(list) if !list.is_empty() => list.iter().collect(),
        // Un seul format : décrit à la racine.
        _ => vec![json],
    };
    // Même garde qu'à la description (`not_media`) : un ajout direct (menu contextuel de
    // l'extension) ne télécharge pas un PDF comme une vidéo.
    if let Some(file) = chosen
        .iter()
        .filter_map(|f| parse_format(f))
        .find(not_media)
    {
        return Err(not_a_video(&file.ext));
    }
    let streams = chosen
        .into_iter()
        .map(parse_resolved)
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| ExtractError::Failed("flux sans adresse ni identifiant".into()))?;
    if streams.is_empty() {
        return Err(ExtractError::Failed("aucun flux retenu".into()));
    }
    Ok(Resolution {
        title: text(&json["title"]).unwrap_or_else(|| "vidéo".into()),
        duration_s: json["duration"].as_f64(),
        streams,
        subtitles: parse_subtitles(json),
    })
}

fn parse_resolved(f: &Value) -> Option<Resolved> {
    let format = parse_format(f)?;
    let url = text(&f["url"])?;
    let headers = headers_of(f);
    // Direct : protocole et adresse en HTTP(S) ; le moteur ne prend jamais d'un yt-dlp une
    // adresse d'un autre protocole pour une tâche interne (audit V21).
    let scheme_ok = url
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
        || url
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("http://"));
    let direct = matches!(format.protocol.as_str(), "http" | "https")
        && scheme_ok
        && f.get("fragments").is_none_or(Value::is_null);
    // Sans codec annoncé, un format est pris pour complet (vidéo et son).
    let unknown = format.vcodec.is_none() && format.acodec.is_none();
    Some(Resolved {
        has_video: format.vcodec.is_some() || unknown,
        has_audio: format.acodec.is_some() || unknown,
        format_id: format.format_id,
        ext: format.ext,
        protocol: format.protocol,
        url,
        headers,
        size: format.filesize.filter(|_| !format.filesize_approx),
        drm: format.drm,
        direct,
    })
}
