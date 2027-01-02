//! Commandes qui passent par le moteur (`aurod`) et son protocole (SPEC §6).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::display::{self, Limit, Line, SiteLine, Status, size};
use auro_cli::client::{EngineRefused, Rpc, Target};
use auro_engine::io::checksum::Checksum;
use auro_engine::io::{BoundedReadError, read_bounded};

/// Dossier de destination en chemin absolu, qui doit exister.
pub(crate) fn dest_dir(dir: &Path) -> Result<String> {
    let dir = std::path::absolute(dir)?;
    if !dir.is_dir() {
        bail!("le dossier {} n'existe pas", dir.display());
    }
    Ok(dir
        .to_str()
        .context("le chemin du dossier n'est pas en UTF-8")?
        .to_owned())
}

/// `destDir` d'un ajout : le dossier donné ; aucun avec `--auto`, et le moteur prend son
/// dossier des téléchargements, où les règles de rangement s'appliquent (SPEC §7.21).
fn set_dest(params: &mut Value, dir: Option<&Path>) -> Result<()> {
    if let Some(dir) = dir {
        params["destDir"] = json!(dest_dir(dir)?);
    }
    Ok(())
}

/// Une file, par son nom ou son identifiant ; sans `queue`, la file principale.
async fn find_queue(rpc: &mut Rpc, queue: Option<&str>) -> Result<Value> {
    let list = rpc.call("queue.list", json!({})).await?;
    let items = list["items"].as_array().cloned().unwrap_or_default();
    let found = match queue {
        Some(q) => items
            .into_iter()
            .find(|i| i["name"] == q || i["queueId"] == q),
        None => {
            let main = items.iter().find(|i| i["name"] == "default").cloned();
            main.or_else(|| items.into_iter().next())
        }
    };
    found.with_context(|| format!("file inconnue : {}", queue.unwrap_or("principale")))
}

/// Identifiant d'une file donnée par son nom ou son identifiant.
async fn queue_id(rpc: &mut Rpc, queue: &str) -> Result<String> {
    find_queue(rpc, Some(queue)).await?["queueId"]
        .as_str()
        .map(str::to_owned)
        .context("file sans identifiant")
}

pub struct AddOptions<'a> {
    /// Dossier de destination ; `None` (`--auto`) : celui des téléchargements du moteur,
    /// où les règles de rangement s'appliquent (SPEC §7.21).
    pub dir: Option<&'a Path>,
    pub connections: Option<u32>,
    pub queue: Option<&'a str>,
    /// Limite de débit de la tâche, en octets par seconde.
    pub limit: Option<u64>,
    pub paused: bool,
    /// En-têtes HTTP de la tâche.
    pub headers: &'a [(String, String)],
    /// Empreinte attendue du fichier (F-11).
    pub checksum: Option<&'a Checksum>,
    /// Miroirs du même fichier (SPEC §7.7).
    pub mirrors: &'a [String],
    /// Fichiers d'un Metalink à ajouter (rangs de `auro metalink`) ; tous sinon.
    pub select: Option<&'a [u32]>,
    /// L'adresse telle quelle, même si un plugin prend son site en charge (SPEC §7.20).
    pub no_plugin: bool,
    /// Sans vérifier la bibliothèque (`--force`) ; sinon `checkDuplicate` (F-46, SPEC §7.23).
    pub force: bool,
}

/// Taille maximale d'un fichier Metalink lu par la CLI : celle du moteur (SPEC §7.7,
/// audit C29).
const MAX_METALINK_FILE: u64 = auro_engine::metalink::MAX_LEN as u64;

/// Fichier Metalink désigné par un argument (F-27, SPEC §7.7) : un fichier local `.meta4` ou
/// `.metalink` (envoyé en base64), ou une adresse HTTP(S) dont le chemin finit ainsi (lue
/// par le moteur). `None` pour tout autre argument.
fn metalink_of(arg: &str) -> Result<Option<Value>> {
    let named = |text: &str| {
        let lower = text.to_ascii_lowercase();
        lower.ends_with(".meta4") || lower.ends_with(".metalink")
    };
    if let Some((scheme, _)) = arg.split_once("://") {
        let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
        let path = arg.split(['?', '#']).next().unwrap_or(arg);
        return Ok((web && named(path)).then(|| json!({"url": arg})));
    }
    let path = Path::new(arg);
    if !named(arg) || !path.is_file() {
        return Ok(None);
    }
    use base64::Engine as _;
    let bytes = read_chosen(path, arg, MAX_METALINK_FILE, "fichier Metalink")?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(Some(json!({"data": encoded})))
}

/// Fichier local nommé par l'argument `arg`, `limit` octets au plus (`io::read_bounded`,
/// audit C31) ; `what` le nomme dans le refus.
fn read_chosen(path: &Path, arg: &str, limit: u64, what: &str) -> Result<Vec<u8>> {
    match read_bounded(path, limit) {
        Ok(bytes) => Ok(bytes),
        Err(BoundedReadError::TooLarge { len, .. }) => {
            bail!("{arg} : {what} trop gros ({})", size(len))
        }
        Err(BoundedReadError::Io(e)) => Err(e).with_context(|| format!("lecture de {arg}")),
    }
}

/// Fichiers d'un Metalink ajoutés : identifiant et chemin de chaque tâche, et nombre de
/// fichiers refusés (déjà signalés un par un).
struct MetalinkAdded {
    tasks: Vec<(String, String)>,
    refused: usize,
}

/// Ligne d'un fichier sauté parce qu'il est déjà dans la bibliothèque (SPEC §7.29) : quand
/// et où, si le moteur a donné son entrée.
pub fn already_line(what: &str, entry: Option<&Value>) -> String {
    let mut line = format!("déjà téléchargé : {what}");
    if let Some(entry) = entry.filter(|e| e.is_object()) {
        if let Some(ms) = entry["finishedAt"].as_i64() {
            line.push_str(&format!(", le {}", local_time(Some(ms))));
        }
        if let Some(path) = entry["finalPath"].as_str() {
            line.push_str(&format!(" ({path})"));
        }
        if entry["present"] == json!(false) {
            line.push_str(", fichier introuvable depuis");
        }
    }
    line
}

/// Après des fichiers sautés (SPEC §7.29) : comment les télécharger quand même.
pub fn skipped_hint(skipped: usize) {
    if skipped > 0 {
        println!(
            "{skipped} déjà téléchargé(s), sauté(s) ; pour les télécharger de nouveau : --force"
        );
    }
}

/// Refus `ALREADY_DOWNLOADED` d'un élément d'un ajout groupé (`errors` de `task.addBatch`,
/// `metalink.add`, `plugin.add`) : son entrée, s'il y en a une, ou rien.
pub fn already_of(error: &Value) -> Option<Option<&Value>> {
    (error["code"] == "ALREADY_DOWNLOADED").then(|| error.get("entry"))
}

/// Erreur de fin d'une commande qui a ajouté le reste d'un Metalink (code de sortie 1,
/// audit C12).
fn refused_files(refused: usize) -> anyhow::Error {
    anyhow::anyhow!("{refused} fichier(s) refusé(s) ; les autres sont ajoutés")
}

/// Ajoute les fichiers d'un Metalink (`metalink.add`) : une tâche par fichier. Un fichier
/// refusé est signalé, les autres restent.
async fn add_metalink(
    rpc: &mut Rpc,
    mut params: Value,
    opts: &AddOptions<'_>,
) -> Result<MetalinkAdded> {
    if opts.checksum.is_some() || !opts.mirrors.is_empty() || !opts.headers.is_empty() {
        bail!(
            "--checksum, --mirror et --header ne valent pas pour un Metalink : il donne lui-même \
             les adresses et l'empreinte de chaque fichier"
        );
    }
    set_dest(&mut params, opts.dir)?;
    params["startPaused"] = json!(opts.paused);
    if let Some(select) = opts.select {
        params["select"] = json!(select);
    }
    if let Some(c) = opts.connections {
        params["maxConnections"] = json!(c);
    }
    if let Some(l) = opts.limit {
        params["speedLimitBps"] = json!(l);
    }
    if let Some(queue) = opts.queue {
        params["queueId"] = json!(queue_id(rpc, queue).await?);
    }
    // Déjà dans la bibliothèque (SPEC §7.29) : sautés, sauf --force.
    if !opts.force {
        params["checkDuplicate"] = json!(true);
    }
    let added = rpc.call("metalink.add", params).await?;
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let errors = added["errors"].as_array().cloned().unwrap_or_default();
    let mut skipped = 0;
    let mut refused = 0;
    for e in &errors {
        if let Some(entry) = already_of(e) {
            println!("{}", already_line(&text(&e["path"]), entry));
            skipped += 1;
            continue;
        }
        eprintln!(
            "refusé : {}  {} [{}]",
            text(&e["path"]),
            text(&e["message"]),
            text(&e["code"])
        );
        refused += 1;
    }
    skipped_hint(skipped);
    let tasks: Vec<(String, String)> = added["tasks"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|t| (text(&t["taskId"]), text(&t["path"])))
                .collect()
        })
        .unwrap_or_default();
    if tasks.is_empty() && skipped == 0 {
        bail!("aucun fichier du Metalink n'a été ajouté");
    }
    Ok(MetalinkAdded { tasks, refused })
}

/// Contenu d'un Metalink (`auro metalink`) : rang, chemin, taille, empreinte et sources de
/// chaque fichier, puis ceux écartés et pourquoi.
pub async fn metalink(rpc: &mut Rpc, arg: &str) -> Result<()> {
    let params = match metalink_of(arg)? {
        Some(params) => params,
        // Une adresse sans extension connue : le moteur dira si c'est un Metalink.
        None if arg.contains("://") => json!({"url": arg}),
        None => bail!("{arg} : ni fichier .meta4 ou .metalink, ni adresse"),
    };
    let doc = rpc.call("metalink.read", params).await?;
    println!("Metalink {}", doc["format"].as_str().unwrap_or("?"));
    for f in doc["files"].as_array().into_iter().flatten() {
        let length = f["size"]
            .as_u64()
            .map_or_else(|| "taille inconnue".to_owned(), size);
        let sum = f["checksum"]["algo"].as_str().unwrap_or("aucune empreinte");
        let urls = f["urls"].as_array().map_or(0, Vec::len);
        let dropped = f["droppedUrls"].as_u64().unwrap_or(0);
        let sources = match (urls, dropped) {
            (1, 0) => "1 source".to_owned(),
            (n, 0) => format!("{n} sources"),
            (n, d) => format!("{n} sources ({d} laissées de côté)"),
        };
        println!(
            "{:>3}  {}  {length}, {sum}, {sources}",
            f["index"],
            f["path"].as_str().unwrap_or_default()
        );
    }
    for i in doc["ignored"].as_array().into_iter().flatten() {
        println!(
            "écarté : {}  {}",
            i["name"].as_str().unwrap_or_default(),
            i["reason"].as_str().unwrap_or_default()
        );
    }
    Ok(())
}

/// Taille maximale d'un fichier `.torrent` lu par la CLI : celle du moteur (audit C29).
const MAX_TORRENT_FILE: u64 = auro_engine::torrent::MAX_TORRENT_FILE as u64;

/// Source d'un ajout : un fichier `.torrent` local (envoyé en base64, SPEC §6.5), ou une
/// adresse (HTTP, HTTPS ou lien magnet).
fn source_of(arg: &str) -> Result<Value> {
    let path = Path::new(arg);
    let is_torrent = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("torrent"));
    if is_torrent && !arg.contains("://") && path.is_file() {
        use base64::Engine as _;
        let bytes = read_chosen(path, arg, MAX_TORRENT_FILE, "fichier .torrent")?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
        return Ok(json!({"torrent": encoded}));
    }
    Ok(json!({"url": arg}))
}

async fn add_one(rpc: &mut Rpc, url: &str, opts: &AddOptions<'_>) -> Result<String> {
    let mut params = json!({
        "sources": [source_of(url)?],
        "startPaused": opts.paused,
    });
    set_dest(&mut params, opts.dir)?;
    if !opts.mirrors.is_empty() {
        let sources = params["sources"].as_array_mut().expect("liste");
        sources.extend(opts.mirrors.iter().map(|m| json!({"url": m})));
    }
    if let Some(c) = opts.connections {
        params["maxConnections"] = json!(c);
    }
    if let Some(l) = opts.limit {
        params["speedLimitBps"] = json!(l);
    }
    if let Some(c) = opts.checksum {
        params["checksum"] = checksum_json(c);
    }
    if opts.no_plugin {
        params["plugin"] = json!(false);
    }
    // Déjà dans la bibliothèque (F-46) : refusée, ou arrêtée à sa préparation, sauf --force.
    if !opts.force {
        params["checkDuplicate"] = json!(true);
    }
    if let Some(queue) = opts.queue {
        params["queueId"] = json!(queue_id(rpc, queue).await?);
    }
    if !opts.headers.is_empty() {
        let headers: serde_json::Map<String, Value> = opts
            .headers
            .iter()
            .map(|(n, v)| (n.clone(), json!(v)))
            .collect();
        params["headers"] = Value::Object(headers);
    }
    add_task(rpc, params).await
}

/// `task.add` ; l'identifiant de la tâche ajoutée.
async fn add_task(rpc: &mut Rpc, params: Value) -> Result<String> {
    let added = rpc.call("task.add", params).await.map_err(tools_hint)?;
    added["taskId"]
        .as_str()
        .map(str::to_owned)
        .context("réponse du moteur sans taskId")
}

/// Un refus `TOOLS_MISSING` (vidéo, SPEC §7.17) dit comment installer les outils.
fn tools_hint(e: anyhow::Error) -> anyhow::Error {
    match e.downcast_ref::<EngineRefused>() {
        Some(r) if r.code == "TOOLS_MISSING" => {
            e.context("outils de la vidéo absents : auro video tools --install")
        }
        // Déjà téléchargée (F-46) : où et quand, et comment la télécharger de nouveau.
        Some(r) if r.code == "ALREADY_DOWNLOADED" => {
            let entry = &r.data["entry"];
            let place = entry["finalPath"]
                .as_str()
                .map(|p| format!(" ({p})"))
                .unwrap_or_default();
            let missing = if entry["present"] == json!(false) {
                ", fichier introuvable depuis"
            } else {
                ""
            };
            e.context(format!(
                "cette adresse est déjà dans la bibliothèque{place}{missing} ; pour la \
                 télécharger de nouveau : --force"
            ))
        }
        Some(r) if r.code == "PLUGIN_CHOICE" => e.context(
            "plusieurs liens sur cette page : auro plugin resolve <page>, puis auro plugin add \
             <page> --select <rangs>",
        ),
        _ => e,
    }
}

pub async fn add(rpc: &mut Rpc, urls: &[String], opts: &AddOptions<'_>) -> Result<()> {
    let mut refused = 0;
    for url in urls {
        // Un Metalink : une tâche par fichier (SPEC §7.7).
        if let Some(source) = metalink_of(url)? {
            let added = add_metalink(rpc, source, opts).await?;
            for (id, path) in added.tasks {
                println!("{id}  {path}");
            }
            refused += added.refused;
            continue;
        }
        if opts.select.is_some() {
            bail!(
                "--select : seulement pour un fichier Metalink ({})",
                shown(url)
            );
        }
        let id = add_one(rpc, url, opts).await?;
        println!("{id}  {}", shown(url));
    }
    if refused > 0 {
        return Err(refused_files(refused));
    }
    Ok(())
}

/// Une vidéo à ajouter (`auro video add`, `auro video get` ; SPEC §7.17).
pub struct VideoOptions<'a> {
    /// `None` (`--auto`) : le dossier des téléchargements du moteur, rangé par les règles.
    pub dir: Option<&'a Path>,
    /// Sélecteur de formats de yt-dlp ; celui du moteur par défaut.
    pub format: Option<&'a str>,
    pub container: Option<&'a str>,
    /// Langues des sous-titres.
    pub subtitles: &'a [String],
    pub queue: Option<&'a str>,
    pub limit: Option<u64>,
    pub paused: bool,
    /// Vidéos d'une liste de lecture (`--all`, `--select`, SPEC §7.29) ; `None` : la page
    /// est une vidéo.
    pub pick: Option<PlaylistPick<'a>>,
    /// Sans vérifier la bibliothèque (`--force`) ; sinon `checkDuplicate`, vidéo sautée.
    pub force: bool,
}

/// Vidéos d'une liste de lecture à ajouter (SPEC §7.29).
#[derive(Clone, Copy)]
pub enum PlaylistPick<'a> {
    All,
    /// Rangs montrés par `auro video info`, à partir de 1.
    Ranks(&'a [u32]),
}

/// Largeur du rang au début du nom des vidéos d'une liste (SPEC §7.29) : celle du plus
/// grand rang de la liste lue, 2 au moins (« 01 », « 007 »). Même règle dans la page
/// (`playlistWidth` de `ui/src/model.js`).
pub fn playlist_width(entries: &[Value]) -> usize {
    let highest = entries
        .iter()
        .filter_map(|e| e["index"].as_u64())
        .max()
        .unwrap_or(1);
    highest.to_string().len().max(2)
}

/// Titre d'une vidéo d'une liste, son rang devant : « 01 Titre » ; sans titre connu, aucun
/// (yt-dlp nommera le fichier).
pub fn playlist_title(entry: &Value, width: usize) -> Option<String> {
    let index = entry["index"].as_u64()?;
    let title = entry["title"].as_str()?;
    Some(format!("{index:0width$} {title}"))
}

/// La liste de lecture d'une page (`media.probe` avec `playlist`), ou `None` pour une vidéo.
pub async fn describe_playlist(rpc: &mut Rpc, page: &str) -> Result<Option<Value>> {
    let probe = rpc
        .call("media.probe", json!({"pageUrl": page, "playlist": true}))
        .await
        .map_err(tools_hint)?;
    Ok(probe.get("playlist").filter(|l| l.is_object()).cloned())
}

/// Ce qu'un ajout de vidéos a fait : tâches (identifiant, nom montré), vidéos sautées
/// (déjà dans la bibliothèque) et refusées.
#[derive(Default)]
struct VideosAdded {
    tasks: Vec<(String, String)>,
    skipped: usize,
    refused: usize,
}

/// `media` d'une vidéo, et les autres paramètres de `task.add`, sans la destination.
fn video_params(page: &str, title: Option<&str>, opts: &VideoOptions<'_>) -> Value {
    let mut media = json!({"pageUrl": page});
    if let Some(t) = title {
        media["title"] = json!(t);
    }
    if let Some(f) = opts.format {
        media["format"] = json!(f);
    }
    if let Some(c) = opts.container {
        media["container"] = json!(c);
    }
    if !opts.subtitles.is_empty() {
        media["subtitles"] = json!(opts.subtitles);
    }
    let mut params = json!({"media": media, "startPaused": opts.paused});
    if let Some(l) = opts.limit {
        params["speedLimitBps"] = json!(l);
    }
    if !opts.force {
        params["checkDuplicate"] = json!(true);
    }
    params
}

/// Les vidéos choisies d'une liste de lecture (SPEC §7.29), dans un sous-dossier à son nom,
/// numérotées ; par un seul `task.addBatch`. Une vidéo déjà téléchargée est sautée, sauf
/// `--force`.
async fn add_playlist(
    rpc: &mut Rpc,
    list: &Value,
    pick: PlaylistPick<'_>,
    opts: &VideoOptions<'_>,
) -> Result<VideosAdded> {
    let entries: &[Value] = list["entries"].as_array().map_or(&[], Vec::as_slice);
    let chosen: Vec<&Value> = match pick {
        PlaylistPick::All => entries.iter().collect(),
        PlaylistPick::Ranks(ranks) => {
            let mut chosen = Vec::new();
            for &rank in ranks {
                match entries
                    .iter()
                    .find(|e| e["index"].as_u64() == Some(u64::from(rank)))
                {
                    Some(entry) => chosen.push(entry),
                    None => bail!(
                        "rang {rank} absent de la liste de lecture (auro video info <page> \
                         montre les rangs)"
                    ),
                }
            }
            chosen
        }
    };
    if chosen.is_empty() {
        bail!("aucune vidéo à ajouter");
    }
    let width = playlist_width(entries);
    let folder = list["folder"].as_str().unwrap_or("Liste de lecture");
    let queue = match opts.queue {
        Some(queue) => Some(queue_id(rpc, queue).await?),
        None => None,
    };
    let mut labels = Vec::new();
    let mut items = Vec::new();
    for entry in &chosen {
        let page = entry["pageUrl"].as_str().unwrap_or_default();
        let title = playlist_title(entry, width);
        let mut item = video_params(page, title.as_deref(), opts);
        set_dest(&mut item, opts.dir)?;
        item["subDir"] = json!(folder);
        if let Some(q) = &queue {
            item["queueId"] = json!(q);
        }
        labels.push(title.unwrap_or_else(|| shown(page)));
        items.push(item);
    }
    let result = rpc
        .call("task.addBatch", json!({"items": items}))
        .await
        .map_err(tools_hint)?;
    let mut added = VideosAdded::default();
    for t in result["tasks"].as_array().into_iter().flatten() {
        let index = t["index"].as_u64().unwrap_or(0) as usize;
        let id = t["taskId"].as_str().unwrap_or_default().to_owned();
        added.tasks.push((id, labels[index].clone()));
    }
    for e in result["errors"].as_array().into_iter().flatten() {
        let label = &labels[e["index"].as_u64().unwrap_or(0) as usize];
        if let Some(entry) = already_of(e) {
            println!("{}", already_line(label, entry));
            added.skipped += 1;
        } else {
            eprintln!(
                "refusé : {label}  {} [{}]",
                e["message"].as_str().unwrap_or_default(),
                e["code"].as_str().unwrap_or_default()
            );
            added.refused += 1;
        }
    }
    Ok(added)
}

/// Les vidéos d'une page (SPEC §7.17, §7.29) : sa vidéo, ou les vidéos choisies de sa liste
/// de lecture (`--all`, `--select`). Une vidéo déjà téléchargée est sautée, sauf `--force`.
async fn add_page_videos(
    rpc: &mut Rpc,
    page: &str,
    opts: &VideoOptions<'_>,
) -> Result<VideosAdded> {
    if let Some(pick) = opts.pick {
        if let Some(list) = describe_playlist(rpc, page).await? {
            return add_playlist(rpc, &list, pick, opts).await;
        }
        if let PlaylistPick::Ranks(_) = pick {
            bail!(
                "{} n'est pas une liste de lecture : --select vaut pour une liste",
                shown(page)
            );
        }
    }
    let mut added = VideosAdded::default();
    match add_video(rpc, page, opts).await {
        Ok(id) => added.tasks.push((id, shown(page))),
        Err(e) => match e
            .downcast_ref::<EngineRefused>()
            .filter(|r| r.code == "ALREADY_DOWNLOADED")
        {
            Some(r) => {
                println!("{}", already_line(&shown(page), r.data.get("entry")));
                added.skipped += 1;
            }
            None => return Err(e),
        },
    }
    Ok(added)
}

async fn add_video(rpc: &mut Rpc, page: &str, opts: &VideoOptions<'_>) -> Result<String> {
    // Déjà dans la bibliothèque (SPEC §7.29) : refusée, sauf --force (`video_params`).
    let mut params = video_params(page, None, opts);
    set_dest(&mut params, opts.dir)?;
    if let Some(queue) = opts.queue {
        params["queueId"] = json!(queue_id(rpc, queue).await?);
    }
    add_task(rpc, params).await
}

/// `auro video add` : chaque page, sa vidéo ou celles choisies de sa liste de lecture ;
/// une vidéo déjà téléchargée est sautée (SPEC §7.29).
pub async fn video_add(rpc: &mut Rpc, pages: &[String], opts: &VideoOptions<'_>) -> Result<()> {
    let (mut skipped, mut refused) = (0, 0);
    for page in pages {
        let added = add_page_videos(rpc, page, opts).await?;
        for (id, label) in &added.tasks {
            println!("{id}  {label}");
        }
        skipped += added.skipped;
        refused += added.refused;
    }
    skipped_hint(skipped);
    if refused > 0 {
        bail!("{refused} vidéo(s) refusée(s) ; les autres sont ajoutées");
    }
    Ok(())
}

/// Ce que `auro site` ajoute (F-43, SPEC §7.18 ter).
pub struct SiteOptions<'a> {
    pub dir: &'a Path,
    /// Exploration de la copie, et de la recherche des fichiers à cocher.
    pub crawl: crate::links::Crawl,
    /// Volume des pages et ressources ; celui du moteur par défaut (1 Gio).
    pub max_volume: Option<u64>,
    /// Fichiers à cocher : ceux que ces filtres gardent, après une exploration ; aucun
    /// sans filtre.
    pub files: Option<crate::links::Filters>,
    pub no_sizes: bool,
    pub connections: Option<u32>,
    pub queue: Option<&'a str>,
    pub limit: Option<u64>,
    pub paused: bool,
}

/// Un projet à enregistrer (SPEC §7.18 quater).
pub struct ProjectOptions<'a> {
    pub name: &'a str,
    pub page: &'a str,
    /// `None` : le dossier des téléchargements du moteur.
    pub dir: Option<&'a Path>,
    pub copy: bool,
    pub tree: bool,
    pub crawl: crate::links::Crawl,
    pub max_volume: Option<u64>,
    pub extensions: Vec<String>,
    pub regex: Option<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    pub queue: Option<&'a str>,
    /// Heure du programme ; `None` : à la main.
    pub at: Option<&'a str>,
    /// Jours du programme (1 à 7) ; vide : une seule fois.
    pub days: Vec<u8>,
    /// Intervalle en minutes, à la place de l'heure (F-47).
    pub every: Option<u32>,
    /// Nouveaux fichiers seulement (F-47).
    pub new_only: bool,
    /// Flux RSS, Atom ou podcast (F-47).
    pub feed: bool,
    /// Flux : éléments pris au premier passage ; `None` : 5, la valeur du moteur.
    pub first: Option<u32>,
    /// Flux de vidéos (abonnements vidéo, SPEC §7.23) ; `None` : ses fichiers joints.
    pub video: Option<FeedVideoOptions>,
    pub replace: bool,
}

/// Un flux de vidéos : plafond de qualité, sous-titres, filtre du titre.
pub struct FeedVideoOptions {
    /// `best`, `1080`, `720`, `480` ou `audio`.
    pub quality: String,
    pub subtitles: Vec<String>,
    pub title: Option<String>,
}

/// Un intervalle en clair : « 45 min », « 2 h », « 1 h 30 », « 1 j », « 1 j 2 h ».
fn every_text(minutes: u64) -> String {
    let (days, hours, mins) = (minutes / 1_440, minutes / 60 % 24, minutes % 60);
    let mut parts = Vec::new();
    if days > 0 {
        parts.push(format!("{days} j"));
    }
    if hours > 0 {
        parts.push(format!("{hours} h"));
    }
    if mins > 0 {
        parts.push(if parts.is_empty() {
            format!("{mins} min")
        } else {
            format!("{mins:02}")
        });
    }
    parts.join(" ")
}

/// Un projet par son identifiant, ou son nom sans tenir compte de la casse.
async fn find_project(rpc: &mut Rpc, which: &str) -> Result<Option<Value>> {
    let list = rpc.call("project.list", json!({})).await?;
    Ok(list["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| {
            p["projectId"] == which
                || p["name"]
                    .as_str()
                    .is_some_and(|n| n.to_lowercase() == which.to_lowercase())
        })
        .cloned())
}

async fn project_id(rpc: &mut Rpc, which: &str) -> Result<String> {
    find_project(rpc, which)
        .await?
        .and_then(|p| p["projectId"].as_str().map(str::to_owned))
        .with_context(|| format!("projet inconnu : {which} (auro project list)"))
}

/// Les jours d'un programme, en clair : « une fois », « chaque jour », « lun-ven ».
fn project_days_text(days: &[Value]) -> String {
    match days.len() {
        0 => "une fois".to_owned(),
        7 => "chaque jour".to_owned(),
        _ => days_text(days),
    }
}

/// Un projet, sur trois lignes.
fn project_lines(p: &Value) -> String {
    let videos = p["kind"] == "feed" && p["feedMode"] == "videos";
    let mode = if videos {
        video_mode_text(p)
    } else if p["kind"] == "feed" {
        "flux".to_owned()
    } else if p["copySite"] == true {
        "copie du site".to_owned()
    } else if p["newOnly"] == true {
        "nouveaux fichiers seulement".to_owned()
    } else {
        "fichiers seuls".to_owned()
    };
    let schedule = match p["schedule"].as_object() {
        Some(s) if s.contains_key("every") => format!(
            "toutes les {} ; prochain lancement : {}",
            every_text(s["every"].as_u64().unwrap_or(0)),
            local_time(p["nextRunAt"].as_i64())
        ),
        Some(s) => format!(
            "{} à {} ; prochain lancement : {}",
            project_days_text(
                s.get("days")
                    .and_then(Value::as_array)
                    .map_or(&[][..], Vec::as_slice)
            ),
            s.get("time").and_then(Value::as_str).unwrap_or("?"),
            local_time(p["nextRunAt"].as_i64())
        ),
        None => "à la main".to_owned(),
    };
    // En pause (SPEC §7.27) : le programme est gardé, rien n'est prévu.
    let schedule = if p["paused"] == true {
        format!("{schedule} ; en pause (auro project resume)")
    } else {
        schedule
    };
    let mut last = format!(
        "dernier lancement : {}",
        local_time(p["lastRunAt"].as_i64())
    );
    if let Some(task) = p["taskId"].as_str() {
        last.push_str(&format!(", tâche {task}"));
    }
    if let Some(at) = p["lastSkippedAt"].as_i64() {
        last.push_str(&format!(
            " ; sauté le {} (encore en cours)",
            local_time(Some(at))
        ));
    }
    if p["kind"] == "feed" {
        last.push_str(&format!(" ; {}", feed_text(&p["feed"], videos)));
        // Le titre du flux réellement lu : celui de toute une instance se voit (garde des
        // abonnements vidéo, SPEC §7.23).
        if let Some(title) = p["feed"]["title"].as_str() {
            last.push_str(&format!(" ; flux lu : « {title} »"));
        }
    }
    format!(
        "{}  ({mode})  {}\n  {schedule}\n  {last}",
        p["name"].as_str().unwrap_or("?"),
        p["pageUrl"].as_str().unwrap_or("?")
    )
}

/// Le mode d'un flux de vidéos, en clair : « vidéos, 720 lignes au plus, sous-titres fr,
/// titre : épisode ».
fn video_mode_text(p: &Value) -> String {
    let mut text = match p["video"]["quality"].as_str().unwrap_or("best") {
        "best" => "vidéos, meilleure qualité".to_owned(),
        "audio" => "vidéos, son seul".to_owned(),
        height => format!("vidéos, {height} lignes au plus"),
    };
    let languages: Vec<&str> = p["video"]["subtitles"]
        .as_array()
        .map(|l| l.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    if !languages.is_empty() {
        text.push_str(&format!(", sous-titres {}", languages.join(",")));
    }
    if let Some(filter) = p["titleFilter"].as_str() {
        text.push_str(&format!(", titre : {filter}"));
    }
    text
}

/// Le dernier passage d'un flux, en clair ; `videos` : il compte des vidéos.
fn feed_text(feed: &Value, videos: bool) -> String {
    let (one, many) = if videos {
        ("vidéo nouvelle", "vidéos nouvelles")
    } else {
        ("élément nouveau", "éléments nouveaux")
    };
    match (feed["found"].as_u64(), feed["error"].as_str()) {
        (_, Some(error)) => format!("dernier passage en erreur : {error}"),
        (Some(0), None) => "rien de nouveau au dernier passage".to_owned(),
        (Some(1), None) => format!("1 {one} au dernier passage"),
        (Some(n), None) => format!("{n} {many} au dernier passage"),
        (None, None) => "jamais lu".to_owned(),
    }
}

/// Les projets enregistrés.
pub async fn projects(rpc: &mut Rpc) -> Result<()> {
    let list = rpc.call("project.list", json!({})).await?;
    let items = list["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        println!("Aucun projet. Pour en créer un : auro project add <page> --name <nom>");
    }
    for p in &items {
        println!("{}", project_lines(p));
    }
    Ok(())
}

/// Enregistre un projet, ou le remplace avec `replace`.
pub async fn project_add(rpc: &mut Rpc, opts: &ProjectOptions<'_>) -> Result<()> {
    let existing = find_project(rpc, opts.name).await?;
    if existing.is_some() && !opts.replace {
        bail!(
            "un projet porte déjà ce nom : {} (--replace pour le remplacer)",
            opts.name
        );
    }
    let mut params = json!({
        "name": opts.name,
        "pageUrl": opts.page,
        "depth": opts.crawl.depth,
        "exclude": opts.crawl.exclude,
        "sameFolder": opts.crawl.same_folder,
        "ignoreRobots": opts.crawl.ignore_robots,
        "filters": {
            "extensions": opts.extensions,
            "regex": opts.regex,
            "minSize": opts.min_size,
            "maxSize": opts.max_size,
        },
        "copySite": opts.copy,
        "keepTree": opts.tree,
        "schedule": match (opts.at, opts.every) {
            (Some(at), _) => json!({"time": at, "days": opts.days}),
            (None, Some(every)) => json!({"every": every}),
            (None, None) => Value::Null,
        },
        "newOnly": opts.new_only,
    });
    if opts.feed {
        params["kind"] = json!("feed");
        if let Some(first) = opts.first {
            params["firstItems"] = json!(first);
        }
        if let Some(video) = &opts.video {
            params["feedMode"] = json!("videos");
            params["video"] = json!({"quality": video.quality, "subtitles": video.subtitles});
            params["titleFilter"] = json!(video.title);
        }
    }
    if let Some(pages) = opts.crawl.max_pages {
        params["maxPages"] = json!(pages);
    }
    if let Some(volume) = opts.max_volume {
        params["maxBytes"] = json!(volume);
    }
    if let Some(dir) = opts.dir {
        params["destDir"] = json!(std::path::absolute(dir)?.to_string_lossy());
    }
    if let Some(queue) = opts.queue {
        params["queueId"] = json!(queue_id(rpc, queue).await?);
    }
    if let Some(p) = &existing {
        params["projectId"] = p["projectId"].clone();
    }
    let id = rpc.call("project.set", params).await?["projectId"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    let verb = if existing.is_some() {
        "remplacé"
    } else {
        "enregistré"
    };
    println!("Projet {} {verb} ({id}).", opts.name);
    if let Some(p) = find_project(rpc, &id).await? {
        println!("{}", project_lines(&p));
    }
    Ok(())
}

/// Lance un projet ; rend sa tâche. Un flux n'en a pas : sa lecture est annoncée, et
/// attendue avec `wait` (son bilan affiché ; une erreur de lecture en est une).
pub async fn project_run(rpc: &mut Rpc, which: &str, wait: bool) -> Result<Option<String>> {
    let project = find_project(rpc, which)
        .await?
        .with_context(|| format!("projet inconnu : {which} (auro project list)"))?;
    let id = project["projectId"].as_str().unwrap_or_default().to_owned();
    let before = project["feed"]["checkedAt"].as_i64();
    let started = rpc.call("project.run", json!({"projectId": id})).await?;
    if let Some(task) = started["taskId"].as_str() {
        return Ok(Some(task.to_owned()));
    }
    println!("Lecture du flux lancée.");
    if !wait {
        println!("Son résultat : auro project list");
        return Ok(None);
    }
    let deadline = std::time::Instant::now() + FEED_WAIT;
    loop {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        if let Some(p) = find_project(rpc, &id).await?
            && p["feed"]["checkedAt"].as_i64() != before
        {
            if let Some(error) = p["feed"]["error"].as_str() {
                bail!("flux non lu : {error}");
            }
            println!(
                "{} ; pour suivre les fichiers : auro watch",
                feed_text(&p["feed"], p["feedMode"] == "videos")
            );
            return Ok(None);
        }
        if std::time::Instant::now() > deadline {
            bail!("flux toujours en lecture après {} s", FEED_WAIT.as_secs());
        }
    }
}

/// Attente de la lecture d'un flux (`auro project run --wait`), au plus.
const FEED_WAIT: std::time::Duration = std::time::Duration::from_secs(300);

/// Supprime un projet ; sa tâche et ses fichiers restent.
/// Met en pause le programme d'un projet, ou le reprend (SPEC §7.27).
pub async fn project_pause(rpc: &mut Rpc, which: &str, paused: bool) -> Result<()> {
    let id = project_id(rpc, which).await?;
    rpc.call("project.pause", json!({"projectId": id, "paused": paused}))
        .await?;
    if paused {
        println!("Projet {which} en pause : il n'est plus lancé à son heure.");
    } else {
        let project = find_project(rpc, &id).await?.unwrap_or_default();
        match project["nextRunAt"].as_i64() {
            Some(at) => println!(
                "Projet {which} repris ; prochain lancement : {}.",
                local_time(Some(at))
            ),
            None => println!("Projet {which} repris (sans programme : à la main)."),
        }
    }
    Ok(())
}

pub async fn project_remove(rpc: &mut Rpc, which: &str) -> Result<()> {
    let id = project_id(rpc, which).await?;
    rpc.call("project.delete", json!({"projectId": id})).await?;
    println!("Projet {which} supprimé ; sa tâche et ses fichiers restent.");
    Ok(())
}

/// Pourquoi l'exploration d'une copie s'est arrêtée avant la fin, en clair.
fn site_stop(stop: &str) -> Option<&'static str> {
    match stop {
        "maxPages" => Some("limite de pages atteinte (--max-pages)"),
        "maxBytes" => Some("volume atteint (--max-volume)"),
        "maxItems" => Some("20 000 éléments trouvés"),
        _ => None,
    }
}

/// `site` de `task.add` (SPEC §7.18 ter).
fn site_params(page: &str, opts: &SiteOptions<'_>, files: &[String]) -> Value {
    let mut site = json!({
        "pageUrl": page,
        "depth": opts.crawl.depth,
        "exclude": opts.crawl.exclude,
        "sameFolder": opts.crawl.same_folder,
        "ignoreRobots": opts.crawl.ignore_robots,
    });
    if let Some(n) = opts.crawl.max_pages {
        site["maxPages"] = json!(n);
    }
    if let Some(v) = opts.max_volume {
        site["maxBytes"] = json!(v);
    }
    if !files.is_empty() {
        site["files"] = json!(files);
    }
    site
}

/// Les fichiers à cocher parmi les liens gardés : adresses HTTP(S), ni pages ni liens
/// magnet.
fn site_files(kept: &[Value]) -> Vec<String> {
    kept.iter()
        .filter(|l| l["kind"] != "page" && l["kind"] != "magnet")
        .filter_map(|l| l["url"].as_str())
        .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
        .map(str::to_owned)
        .collect()
}

async fn add_site(rpc: &mut Rpc, page: &str, opts: &SiteOptions<'_>) -> Result<String> {
    let mut files = Vec::new();
    if let Some(filters) = &opts.files {
        let found =
            crate::links::find(rpc, page, Some(&opts.crawl), filters, opts.no_sizes).await?;
        files = site_files(&found.kept);
        let known: u64 = found.kept.iter().filter_map(|l| found.size_of(l)).sum();
        println!(
            "{} fichier(s) coché(s) sur {} lien(s) trouvé(s), {} connus",
            files.len(),
            found.found,
            size(known)
        );
        if files.len() > auro_engine::scheduler::MAX_SITE_FILES {
            bail!(
                "{} fichiers gardés : {} au plus ; filtres à resserrer (-e, --regex, \
                 --min-size, --max-size)",
                files.len(),
                auro_engine::scheduler::MAX_SITE_FILES
            );
        }
    }
    let mut params = json!({
        "site": site_params(page, opts, &files),
        "startPaused": opts.paused,
    });
    set_dest(&mut params, Some(opts.dir))?;
    if let Some(c) = opts.connections {
        params["maxConnections"] = json!(c);
    }
    if let Some(l) = opts.limit {
        params["speedLimitBps"] = json!(l);
    }
    if let Some(queue) = opts.queue {
        params["queueId"] = json!(queue_id(rpc, queue).await?);
    }
    add_task(rpc, params).await
}

/// Ce que `auro get`, `auro video get` ou `auro site` ajoute avant de le suivre.
pub enum NewTask<'a> {
    File(&'a str, &'a AddOptions<'a>),
    Video(&'a str, &'a VideoOptions<'a>),
    Site(&'a str, &'a SiteOptions<'a>),
    /// Un projet lancé (nom ou identifiant, SPEC §7.18 quater).
    Project(&'a str),
}

/// Ajoute une tâche et la suit jusqu'à la fin ; Ctrl-C la met en pause.
pub async fn get(target: &Target, new: NewTask<'_>) -> Result<()> {
    let mut rpc = auro_cli::client::connect(target).await?;
    // Abonné avant l'ajout : aucun événement de la tâche ne peut manquer. Seule la tâche
    // ajoutée est suivie.
    let mut follow = Follow::start(&mut rpc, Some(HashSet::new())).await?;
    let mut refused = 0;
    let ids = match new {
        // Un Metalink : ses fichiers, suivis ensemble (SPEC §7.7).
        NewTask::File(url, opts) => match metalink_of(url)? {
            Some(source) => {
                let added = add_metalink(&mut rpc, source, opts).await?;
                refused = added.refused;
                added
                    .tasks
                    .into_iter()
                    .map(|(id, path)| {
                        println!("Tâche {id}  {path}");
                        id
                    })
                    .collect()
            }
            None if opts.select.is_some() => {
                bail!(
                    "--select : seulement pour un fichier Metalink ({})",
                    shown(url)
                )
            }
            None => {
                let id = add_one(&mut rpc, url, opts).await?;
                println!("Tâche {id}");
                vec![id]
            }
        },
        // Une vidéo, ou les vidéos choisies d'une liste de lecture (SPEC §7.29), suivies
        // ensemble.
        NewTask::Video(page, opts) if opts.pick.is_some() => {
            let added = add_page_videos(&mut rpc, page, opts).await?;
            skipped_hint(added.skipped);
            refused = added.refused;
            added
                .tasks
                .into_iter()
                .map(|(id, label)| {
                    println!("Tâche {id}  {label}");
                    id
                })
                .collect()
        }
        NewTask::Video(page, opts) => {
            let id = add_video(&mut rpc, page, opts).await?;
            println!("Tâche {id}");
            vec![id]
        }
        NewTask::Site(page, opts) => {
            let id = add_site(&mut rpc, page, opts).await?;
            println!("Tâche {id}");
            vec![id]
        }
        NewTask::Project(which) => match project_run(&mut rpc, which, true).await? {
            Some(id) => {
                println!("Tâche {id}");
                vec![id]
            }
            // Un flux : sa lecture attendue, ses fichiers sont des tâches ordinaires.
            None => return Ok(()),
        },
    };
    // Tout était déjà dans la bibliothèque (SPEC §7.29) : rien à suivre.
    if ids.is_empty() {
        return if refused > 0 {
            Err(refused_files(refused))
        } else {
            Ok(())
        };
    }
    follow.targets.extend(ids.iter().cloned());
    follow.refresh(&mut rpc).await?;
    follow.run(&mut rpc, true).await?;
    // Le bilan de chaque tâche ; la première erreur après tous les bilans.
    let mut first_error = None;
    for id in &ids {
        let task = rpc.call("task.get", json!({"taskId": id})).await?;
        if let Err(e) = report(&task) {
            if ids.len() > 1 {
                eprintln!("{id} : {e:#}");
            }
            first_error.get_or_insert(e);
        }
    }
    // Codes de sortie (audit C12) : une tâche en échec, puis des fichiers refusés (1) ;
    // sinon un Ctrl-C (130).
    if let Some(e) = first_error {
        return Err(e);
    }
    if refused > 0 {
        return Err(refused_files(refused));
    }
    if follow.interrupted {
        return Err(Interrupted.into());
    }
    Ok(())
}

/// Bilan d'une tâche suivie jusqu'à son arrêt.
fn report(task: &Value) -> Result<()> {
    let id = task["taskId"].as_str().unwrap_or_default();
    let detail = |t: &Value| {
        let code = t["errorCode"].as_str().unwrap_or("?");
        let text = t["errorDetail"].as_str().unwrap_or("");
        format!("{text} [{code}]")
    };
    let dir = Path::new(task["destDir"].as_str().unwrap_or_default());
    let name = task["fileName"].as_str().unwrap_or_default();
    match task["state"].as_str().unwrap_or_default() {
        "completed" => {
            println!("Terminé : {}", dir.join(name).display());
            // Copie d'un site (SPEC §7.18 ter) : la page à ouvrir, et ce qui a été copié.
            let copy = &task["site"];
            if let Some(start) = copy["startPath"].as_str() {
                // Parties séparées par `/` : chemin du système.
                let page = start
                    .split('/')
                    .fold(dir.join(name), |p, part| p.join(part));
                println!("Page de départ : {}", page.display());
            }
            if let Some(line) = SiteLine::of(copy) {
                println!("{}", line.report());
                if let Some(why) = copy["stop"].as_str().and_then(site_stop) {
                    println!("Exploration arrêtée : {why}");
                }
            }
            Ok(())
        }
        // Torrent reçu en entier, qui partage jusqu'au ratio ou à la durée réglés (SPEC
        // §7.16, F-20).
        "seeding" => {
            println!(
                "Terminé : {}\nPartage en cours jusqu'au ratio ou à la durée réglés, au premier \
                 atteint (auro config torrent.ratioLimit, torrent.seedLimitS) ; pour \
                 l'arrêter : auro pause {id}",
                dir.join(name).display()
            );
            Ok(())
        }
        "paused" => match task["pauseReason"].as_str() {
            Some("user") => {
                println!("En pause. Pour reprendre : auro resume {id}");
                Ok(())
            }
            Some("file_changed") => bail!("le fichier distant a changé : tâche en pause"),
            // F-46 : rien n'est téléchargé, la décision revient à l'utilisateur.
            Some("duplicate") => bail!(
                "un fichier de même nom et de même taille est déjà dans la bibliothèque (auro \
                 history {:?}) : tâche en pause avant de télécharger. Pour le télécharger quand \
                 même : auro resume {id} ; sinon : auro cancel {id}",
                task["displayName"].as_str().unwrap_or_default()
            ),
            Some("disk_full") => bail!(
                "tâche en pause, faute de place ; elle repartira d'elle-même quand la place \
                 reviendra : {}",
                detail(task)
            ),
            other => bail!("tâche en pause ({})", other.unwrap_or("?")),
        },
        // Empreintes de morceaux d'un Metalink (F-12) : rien à corriger à la main ; une
        // relance redonne trois tours aux seuls morceaux faux.
        "failed" if task["errorCode"] == "CHECKSUM_MISMATCH" && task.get("pieces").is_some() => {
            bail!(
                "le fichier reçu ne correspond pas aux empreintes du Metalink ; il reste sous \
                 son nom provisoire (.part). Pour réessayer les morceaux faux : auro resume \
                 {id} ; fichier à retélécharger : auro restart {id} --delete-files. {}",
                detail(task)
            )
        }
        "failed" if task["errorCode"] == "CHECKSUM_MISMATCH" => bail!(
            "le fichier reçu n'a pas l'empreinte attendue ; il reste sous son nom provisoire \
             (.part). Empreinte à corriger : auro checksum {id} … puis auro resume {id} ; \
             fichier à retélécharger : auro restart {id} --delete-files. {}",
            detail(task)
        ),
        // SFTP (F-08) : la clé du serveur attend la décision de l'utilisateur.
        "failed" if task["errorCode"] == "HOST_KEY_UNKNOWN" => bail!(
            "{} ; empreinte à vérifier auprès de l'administrateur du serveur, puis : auro \
             hostkey accept <serveur> <empreinte> (la tâche repartira seule) ; voir auro \
             hostkey list",
            detail(task)
        ),
        "failed" if task["errorCode"] == "HOST_KEY_CHANGED" => bail!(
            "{} ; si l'administrateur du serveur confirme ce changement : auro hostkey accept \
             <serveur> <empreinte> (voir auro hostkey list)",
            detail(task)
        ),
        // Une liste de lecture ajoutée comme une vidéo (SPEC §7.29).
        "failed"
            if task["errorCode"] == "EXTRACTOR_FAILED"
                && task["errorDetail"]
                    .as_str()
                    .is_some_and(|d| d.starts_with("liste de lecture")) =>
        {
            bail!(
                "cette page est une liste de lecture : auro video info <page> montre ses \
                 vidéos, auro video get <page> --all (ou --select <rangs>) les télécharge"
            )
        }
        "failed" if task["errorCode"] == "TOOLS_MISSING" => {
            bail!("outils de la vidéo absents : auro video tools --install, puis auro resume {id}")
        }
        "failed" => bail!("échec : {}", detail(task)),
        "cancelled" => bail!("tâche annulée"),
        other => bail!("la tâche s'est arrêtée dans l'état {other}"),
    }
}

pub async fn list(rpc: &mut Rpc, states: &[String], queue: Option<&str>) -> Result<()> {
    let mut params = json!({});
    if !states.is_empty() {
        params["states"] = json!(states);
    }
    if let Some(queue) = queue {
        params["queueId"] = json!(queue_id(rpc, queue).await?);
    }
    let list = rpc.call("task.list", params).await?;
    for t in list["items"].as_array().into_iter().flatten() {
        let done = t["doneBytes"].as_u64().unwrap_or(0);
        let amount = match t["totalBytes"].as_u64() {
            Some(total) => format!("{} / {}", size(done), size(total)),
            None => size(done),
        };
        let note = t["pauseReason"]
            .as_str()
            .or(t["errorCode"].as_str())
            .map(|n| format!(" ({n})"))
            .unwrap_or_default();
        println!(
            "{}  {:<26} {:>22}  {}{}",
            t["taskId"].as_str().unwrap_or_default(),
            format!("{}{note}", t["state"].as_str().unwrap_or_default()),
            amount,
            kind_tag(t),
            t["displayName"].as_str().unwrap_or_default()
        );
    }
    Ok(())
}

/// Genre d'une tâche devant son nom : rien pour un fichier HTTP.
fn kind_tag(task: &Value) -> &'static str {
    match task["kind"].as_str() {
        Some("torrent") => "[torrent] ",
        Some("media") => "[vidéo] ",
        _ => "",
    }
}

/// `task.pause`, `task.resume`, `task.cancel`, `task.remove` ou `task.restart` sur plusieurs tâches ;
/// échoue si l'une au moins est refusée, après avoir appliqué les autres.
pub async fn act(rpc: &mut Rpc, method: &str, ids: &[String], extra: Value) -> Result<()> {
    let mut params = json!({"taskIds": ids});
    if let (Some(p), Some(e)) = (params.as_object_mut(), extra.as_object()) {
        p.extend(e.clone());
    }
    let result = rpc.call(method, params).await?;
    for id in result["taskIds"].as_array().into_iter().flatten() {
        println!("{}  ok", id.as_str().unwrap_or_default());
    }
    let errors = result["errors"].as_array().cloned().unwrap_or_default();
    for e in &errors {
        eprintln!(
            "{}  {} [{}]",
            e["taskId"].as_str().unwrap_or_default(),
            e["message"].as_str().unwrap_or_default(),
            e["code"].as_str().unwrap_or_default()
        );
    }
    if !errors.is_empty() {
        bail!("{} tâche(s) refusée(s)", errors.len());
    }
    Ok(())
}

/// Suit des tâches (toutes celles en cours si `ids` est vide) jusqu'à leur arrêt ;
/// Ctrl-C arrête de suivre sans toucher aux tâches.
pub async fn watch(rpc: &mut Rpc, ids: &[String]) -> Result<()> {
    let only = (!ids.is_empty()).then(|| ids.iter().cloned().collect());
    let mut follow = Follow::start(rpc, only).await?;
    // Un identifiant inconnu ne s'arrêterait jamais (audit C9).
    let unknown: Vec<&str> = ids
        .iter()
        .filter(|id| !follow.tasks.contains_key(*id))
        .map(String::as_str)
        .collect();
    if !unknown.is_empty() {
        bail!("tâche inconnue : {}", unknown.join(", "));
    }
    if follow.targets.is_empty() {
        println!("Aucune tâche en cours.");
        return Ok(());
    }
    follow.run(rpc, false).await?;
    if follow.interrupted {
        return Err(Interrupted.into());
    }
    Ok(())
}

/// Une file, sur une ligne.
fn queue_line(q: &Value) -> String {
    format!(
        "{}  {:<20} {} tâche(s) à la fois, limite {}",
        q["queueId"].as_str().unwrap_or_default(),
        q["name"].as_str().unwrap_or_default(),
        q["maxActive"],
        display::limit(q["speedLimitBps"].as_u64())
    )
}

pub async fn queues(rpc: &mut Rpc) -> Result<()> {
    let list = rpc.call("queue.list", json!({})).await?;
    for q in list["items"].as_array().into_iter().flatten() {
        println!("{}", queue_line(q));
    }
    Ok(())
}

pub async fn queue_create(
    rpc: &mut Rpc,
    name: &str,
    max_active: Option<u32>,
    limit: Option<u64>,
) -> Result<()> {
    let mut params = json!({"name": name});
    if let Some(m) = max_active {
        params["maxActive"] = json!(m);
    }
    if let Some(l) = limit {
        params["speedLimitBps"] = json!(l);
    }
    let q = rpc.call("queue.create", params).await?;
    println!("{}", queue_line(&q));
    Ok(())
}

/// Modification d'une file ; `None` : inchangé.
pub struct QueueEdit<'a> {
    pub name: Option<&'a str>,
    pub max_active: Option<u32>,
    pub limit: Option<Limit>,
}

pub async fn queue_update(rpc: &mut Rpc, queue: &str, edit: &QueueEdit<'_>) -> Result<()> {
    let mut params = json!({"queueId": queue_id(rpc, queue).await?});
    if let Some(n) = edit.name {
        params["name"] = json!(n);
    }
    if let Some(m) = edit.max_active {
        params["maxActive"] = json!(m);
    }
    if let Some(Limit(l)) = edit.limit {
        params["speedLimitBps"] = json!(l);
    }
    let q = rpc.call("queue.update", params).await?;
    println!("{}", queue_line(&q));
    Ok(())
}

/// Affiche le dossier des téléchargements du moteur ; avec `path`, le change d'abord ;
/// avec `reset`, revient à celui du système.
pub async fn download_dir(rpc: &mut Rpc, path: Option<&Path>, reset: bool) -> Result<()> {
    let settings = match (path, reset) {
        (Some(p), _) => {
            let values = json!({"downloads.dir": dest_dir(p)?});
            rpc.call("settings.set", json!({"values": values})).await?
        }
        (None, true) => {
            let values = json!({"downloads.dir": null});
            rpc.call("settings.set", json!({"values": values})).await?
        }
        (None, false) => rpc.call("settings.get", json!({})).await?,
    };
    match settings["values"]["downloads.dir"].as_str() {
        Some(dir) => println!("Dossier des téléchargements : {dir}"),
        None => println!("Aucun dossier des téléchargements : préciser -o à chaque ajout."),
    }
    Ok(())
}

/// Ce dont `auro limit` lit ou change la limite.
pub enum LimitOf<'a> {
    Global,
    /// Limite d'envoi globale des torrents (SPEC §7.16).
    Upload,
    Task(&'a str),
    Queue(&'a str),
}

/// Affiche une limite de débit ; avec `rate`, la change d'abord (`Limit(None)` la retire).
pub async fn limit(rpc: &mut Rpc, of: LimitOf<'_>, rate: Option<Limit>) -> Result<()> {
    let (what, bps) = match of {
        LimitOf::Global => {
            let limits = match rate {
                Some(Limit(l)) => rpc.call("limits.set", json!({"downloadBps": l})).await?,
                None => rpc.call("limits.get", json!({})).await?,
            };
            ("globale".to_owned(), limits["downloadBps"].as_u64())
        }
        LimitOf::Upload => {
            let limits = match rate {
                Some(Limit(l)) => rpc.call("limits.set", json!({"uploadBps": l})).await?,
                None => rpc.call("limits.get", json!({})).await?,
            };
            (
                "d'envoi des torrents".to_owned(),
                limits["uploadBps"].as_u64(),
            )
        }
        LimitOf::Task(id) => {
            let task = match rate {
                Some(Limit(l)) => {
                    let params = json!({"taskId": id, "speedLimitBps": l});
                    rpc.call("task.update", params).await?
                }
                None => rpc.call("task.get", json!({"taskId": id})).await?,
            };
            let name = task["displayName"].as_str().unwrap_or(id);
            (
                format!("de la tâche {name}"),
                task["speedLimitBps"].as_u64(),
            )
        }
        LimitOf::Queue(queue) => {
            let found = find_queue(rpc, Some(queue)).await?;
            let q = match rate {
                Some(Limit(l)) => {
                    let params = json!({"queueId": found["queueId"], "speedLimitBps": l});
                    rpc.call("queue.update", params).await?
                }
                None => found,
            };
            let name = q["name"].as_str().unwrap_or(queue);
            (format!("de la file {name}"), q["speedLimitBps"].as_u64())
        }
    };
    println!("Limite {what} : {}", display::limit(bps));
    Ok(())
}

const DAY_NAMES: [&str; 7] = ["lun", "mar", "mer", "jeu", "ven", "sam", "dim"];

fn days_text(days: &[Value]) -> String {
    let days: Vec<usize> = days
        .iter()
        .filter_map(Value::as_u64)
        .map(|d| d as usize)
        .collect();
    let all_following = days.windows(2).all(|w| w[1] == w[0] + 1);
    match (days.first(), days.last()) {
        (Some(&a), Some(&b)) if days.len() > 2 && all_following => {
            format!("{}-{}", DAY_NAMES[a - 1], DAY_NAMES[b - 1])
        }
        _ => days
            .iter()
            .map(|&d| DAY_NAMES[d - 1])
            .collect::<Vec<_>>()
            .join(","),
    }
}

fn end_text(action: &str) -> &'static str {
    match action {
        "sleep" => "mise en veille",
        "shutdown" => "extinction",
        _ => "rien",
    }
}

/// Durée jusqu'à `at` (millisecondes Unix), arrondie à la minute.
fn until(at: i64) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let minutes = ((at - now).max(0) + 59_999) / 60_000;
    match (minutes / 1440, minutes % 1440 / 60, minutes % 60) {
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m:02} min"),
        (d, h, _) => format!("{d} j {h} h"),
    }
}

fn schedule_line(s: &Value, queues: &[Value]) -> String {
    let windows: Vec<String> = s["rules"]["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|w| {
            format!(
                "{} {}-{}",
                days_text(w["days"].as_array().map_or(&[][..], Vec::as_slice)),
                w["start"].as_str().unwrap_or("?"),
                w["end"].as_str().unwrap_or("?"),
            )
        })
        .collect();
    let state = match (s["enabled"].as_bool(), s["open"].as_bool()) {
        (Some(false), _) => "désactivée".to_owned(),
        (_, Some(open)) => {
            let (now, then) = if open {
                ("ouverte", "ferme")
            } else {
                ("fermée", "ouvre")
            };
            match s["nextChangeAt"].as_i64() {
                Some(at) => format!("{now}, {then} dans {}", until(at)),
                None => now.to_owned(),
            }
        }
        _ => "?".to_owned(),
    };
    let used: Vec<&str> = queues
        .iter()
        .filter(|q| q["scheduleId"] == s["scheduleId"])
        .filter_map(|q| q["name"].as_str())
        .collect();
    format!(
        "{}  {}  [{}]  fin : {}  files : {}",
        s["name"].as_str().unwrap_or("?"),
        windows.join(" ; "),
        state,
        end_text(s["rules"]["onDone"].as_str().unwrap_or("none")),
        if used.is_empty() {
            "aucune".to_owned()
        } else {
            used.join(", ")
        }
    )
}

pub async fn schedules(rpc: &mut Rpc) -> Result<()> {
    let list = rpc.call("schedule.list", json!({})).await?;
    let queues = rpc.call("queue.list", json!({})).await?;
    let queues = queues["items"].as_array().cloned().unwrap_or_default();
    let items = list["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        println!("Aucune planification : toutes les files téléchargent à toute heure.");
    }
    for s in &items {
        println!("{}", schedule_line(s, &queues));
    }
    Ok(())
}

/// Une plage d'une planification.
pub struct WindowSpec<'a> {
    pub days: &'a [u8],
    pub from: &'a str,
    pub to: &'a str,
    pub then: &'a str,
}

/// Donne à une file une seule plage, en remplaçant sa planification.
pub async fn schedule_set(rpc: &mut Rpc, queue: Option<&str>, spec: &WindowSpec<'_>) -> Result<()> {
    let q = find_queue(rpc, queue).await?;
    let queue_id = q["queueId"]
        .as_str()
        .context("file sans identifiant")?
        .to_owned();
    let name = match q["name"].as_str() {
        Some("default") | None => "File principale".to_owned(),
        Some(n) => n.to_owned(),
    };
    let mut params = json!({
        "name": name,
        "enabled": true,
        "rules": {
            "windows": [{"days": spec.days, "start": spec.from, "end": spec.to}],
            "onDone": spec.then,
        },
    });
    if let Some(id) = q["scheduleId"].as_str() {
        params["scheduleId"] = json!(id);
    }
    let s = rpc.call("schedule.set", params).await?;
    if q["scheduleId"] != s["scheduleId"] {
        let params = json!({"queueId": queue_id, "scheduleId": s["scheduleId"]});
        rpc.call("queue.update", params).await?;
    }
    let queues = rpc.call("queue.list", json!({})).await?;
    let queues = queues["items"].as_array().cloned().unwrap_or_default();
    println!("{}", schedule_line(&s, &queues));
    Ok(())
}

/// Retire la planification d'une file, et la supprime si plus aucune file ne s'en sert.
pub async fn schedule_clear(rpc: &mut Rpc, queue: Option<&str>) -> Result<()> {
    let q = find_queue(rpc, queue).await?;
    let Some(id) = q["scheduleId"].as_str().map(str::to_owned) else {
        println!("Cette file n'a pas de planification.");
        return Ok(());
    };
    let params = json!({"queueId": q["queueId"], "scheduleId": null});
    rpc.call("queue.update", params).await?;
    let queues = rpc.call("queue.list", json!({})).await?;
    let still_used = queues["items"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|q| q["scheduleId"] == id.as_str());
    if !still_used {
        rpc.call("schedule.delete", json!({"scheduleId": id}))
            .await?;
    }
    println!("Planification retirée : la file télécharge à toute heure.");
    Ok(())
}

pub async fn cancel_end_action(rpc: &mut Rpc) -> Result<()> {
    let r = rpc.call("engine.cancelEndAction", json!({})).await?;
    if r["cancelled"] == true {
        println!("Action de fin annulée.");
    } else {
        println!("Aucune action de fin n'était annoncée.");
    }
    Ok(())
}

pub async fn status(rpc: &mut Rpc, endpoint: &str) -> Result<()> {
    let snapshot = rpc.call("sync.snapshot", json!({})).await?;
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for t in snapshot["tasks"].as_array().into_iter().flatten() {
        *counts
            .entry(t["state"].as_str().unwrap_or("?").to_owned())
            .or_default() += 1;
    }
    println!("Moteur actif sur {endpoint} (révision {})", snapshot["rev"]);
    if counts.is_empty() {
        println!("Aucune tâche.");
    }
    for (state, n) in counts {
        println!("  {state:<12} {n}");
    }
    Ok(())
}

/// Suivi arrêté par Ctrl-C : la commande sort avec le code 130 (audit C12), sans autre
/// message que ceux du suivi.
#[derive(Debug)]
pub struct Interrupted;

impl std::fmt::Display for Interrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("interrompu")
    }
}

impl std::error::Error for Interrupted {}

/// Une adresse telle qu'affichée : sans nom ni mot de passe (`ftp://moi:secret@…`, audit
/// C11) ; une adresse illisible reste telle quelle, le moteur la refusera.
pub fn shown(url: &str) -> String {
    match auro_engine::net::split_credentials(url) {
        Ok((clean, Some(_))) => clean,
        _ => url.to_owned(),
    }
}

/// Une tâche suivie.
struct Followed {
    name: String,
    state: String,
    line: Option<Line>,
    /// Octets lus par la vérification de l'empreinte (`verifying`).
    checked: Option<u64>,
    /// `http`, `torrent` ou `media`.
    kind: String,
}

/// Suivi de tâches par les notifications : abonnement, puis instantané, puis
/// notifications de révision plus récente (SPEC §6.10).
struct Follow {
    /// Tâches à suivre ; `None` à la création : toutes celles qui tournent.
    targets: HashSet<String>,
    all: bool,
    rev: u64,
    tasks: BTreeMap<String, Followed>,
    status: Status,
    /// Ctrl-C reçu pendant le suivi.
    interrupted: bool,
}

/// Tâche qui n'a pas fini de recevoir : la fusion d'une vidéo (`post_processing`) en fait
/// partie, le partage d'un torrent reçu (`seeding`) non.
fn running(state: &str) -> bool {
    matches!(
        state,
        "queued" | "active" | "retry_wait" | "verifying" | "post_processing"
    )
}

impl Follow {
    async fn start(rpc: &mut Rpc, only: Option<HashSet<String>>) -> Result<Follow> {
        rpc.call(
            "events.subscribe",
            // `queues` : avertissements du moteur (sous-titres manquants, SPEC §7.17).
            json!({"topics": ["tasks", "progress", "queues"], "progressIntervalMs": 500}),
        )
        .await?;
        let mut follow = Follow {
            all: only.is_none(),
            targets: only.unwrap_or_default(),
            rev: 0,
            tasks: BTreeMap::new(),
            status: Status::new(),
            interrupted: false,
        };
        follow.refresh(rpc).await?;
        Ok(follow)
    }

    /// Repart d'un instantané complet ; une tâche qui n'y est plus a été retirée.
    async fn refresh(&mut self, rpc: &mut Rpc) -> Result<()> {
        let snapshot = rpc.call("sync.snapshot", json!({})).await?;
        self.rev = snapshot["rev"].as_u64().unwrap_or(0);
        let present: HashSet<&str> = snapshot["tasks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t["taskId"].as_str())
            .collect();
        let gone: Vec<String> = self
            .tasks
            .keys()
            .filter(|id| !present.contains(id.as_str()))
            .cloned()
            .collect();
        for id in gone {
            self.forget(&id);
        }
        for t in snapshot["tasks"].as_array().into_iter().flatten() {
            let id = t["taskId"].as_str().unwrap_or_default().to_owned();
            let state = t["state"].as_str().unwrap_or_default().to_owned();
            if self.all && running(&state) {
                self.targets.insert(id.clone());
            }
            let name = t["displayName"].as_str().unwrap_or_default().to_owned();
            let kind = t["kind"].as_str().unwrap_or("http").to_owned();
            let entry = self.tasks.entry(id).or_insert(Followed {
                name: name.clone(),
                state: state.clone(),
                line: None,
                checked: None,
                kind,
            });
            entry.name = name;
            entry.state = state;
        }
        Ok(())
    }

    /// Une tâche retirée : plus suivie, et dit si elle l'était (audit C9).
    fn forget(&mut self, id: &str) {
        let Some(task) = self.tasks.remove(id) else {
            return;
        };
        if self.targets.remove(id) {
            self.render();
            self.status.finish();
            eprintln!("{} : retirée", task.name);
        }
    }

    fn done(&self) -> bool {
        self.targets
            .iter()
            .all(|id| self.tasks.get(id).is_some_and(|t| !running(&t.state)))
    }

    fn render(&mut self) {
        let lines: Vec<String> = self
            .tasks
            .iter()
            .filter(|(id, t)| self.targets.contains(*id) && running(&t.state))
            .map(|(_, t)| {
                let name: String = t.name.chars().take(32).collect();
                match (&t.line, t.state.as_str()) {
                    (_, "queued") => format!("{name:<32}  en file"),
                    (_, "retry_wait") => format!("{name:<32}  nouvelle tentative bientôt"),
                    // Fichiers seuls : rien à réécrire, la copie se termine.
                    (Some(line), "post_processing")
                        if t.kind == "site" && line.site.is_some_and(|s| s.files_only) =>
                    {
                        format!("{name:<32}  fin de la copie")
                    }
                    (_, "post_processing") if t.kind == "site" => {
                        format!("{name:<32}  réécriture des liens")
                    }
                    (_, "post_processing") if t.kind == "media" => {
                        format!("{name:<32}  assemblage des flux (ffmpeg)")
                    }
                    // Analyse antivirus, extraction par une règle, commande de fin.
                    (_, "post_processing") => format!("{name:<32}  traitement de fin"),
                    (line, "verifying") => {
                        let total = line.as_ref().and_then(|l| l.total).filter(|&n| n > 0);
                        match (t.checked, total) {
                            (Some(read), Some(total)) => format!(
                                "{name:<32}  vérification de l'empreinte {} %",
                                read.min(total) * 100 / total
                            ),
                            _ => format!("{name:<32}  vérification de l'empreinte"),
                        }
                    }
                    (Some(line), _) => format!("{name:<32}  {}", line.render()),
                    (None, state) => format!("{name:<32}  {state}"),
                }
            })
            .collect();
        self.status.show(&lines);
    }

    /// Jusqu'à l'arrêt de toutes les tâches suivies. Avec `pause_on_interrupt`, Ctrl-C
    /// les met en pause et attend que ce soit fait ; sinon il arrête seulement le suivi.
    async fn run(&mut self, rpc: &mut Rpc, pause_on_interrupt: bool) -> Result<()> {
        let mut interrupted = false;
        while !self.done() {
            let event = tokio::select! {
                n = rpc.notification() => Some(n?),
                _ = tokio::signal::ctrl_c() => None,
            };
            let Some((method, params)) = event else {
                self.interrupted = true;
                if !pause_on_interrupt || interrupted {
                    break;
                }
                interrupted = true;
                let ids: Vec<&String> = self.targets.iter().collect();
                eprintln!("\nMise en pause… (Ctrl-C de nouveau pour quitter sans attendre)");
                if let Err(e) = rpc.call("task.pause", json!({"taskIds": ids})).await
                    && e.downcast_ref::<EngineRefused>().is_none()
                {
                    return Err(e);
                }
                continue;
            };
            let rev = params["rev"].as_u64().unwrap_or(0);
            match method.as_str() {
                "task.added" if rev > self.rev => {
                    let t = &params["task"];
                    let id = t["taskId"].as_str().unwrap_or_default().to_owned();
                    if self.all {
                        self.targets.insert(id.clone());
                    }
                    self.tasks.insert(
                        id,
                        Followed {
                            name: t["displayName"].as_str().unwrap_or_default().to_owned(),
                            state: t["state"].as_str().unwrap_or_default().to_owned(),
                            line: None,
                            checked: None,
                            kind: t["kind"].as_str().unwrap_or("http").to_owned(),
                        },
                    );
                }
                "task.stateChanged" if rev > self.rev => {
                    let id = params["taskId"].as_str().unwrap_or_default();
                    let to = params["to"].as_str().unwrap_or_default().to_owned();
                    if let Some(t) = self.tasks.get_mut(id) {
                        t.state = to.clone();
                        if !running(&to) && self.targets.contains(id) {
                            let name = t.name.clone();
                            self.render();
                            self.status.finish();
                            eprintln!("{name} : {to}");
                        }
                    }
                }
                "task.removed" if rev > self.rev => {
                    let id = params["taskId"].as_str().unwrap_or_default().to_owned();
                    self.forget(&id);
                }
                // Préparation : le nom du fichier, ou le titre d'une vidéo.
                "task.updated" if rev > self.rev => {
                    let id = params["taskId"].as_str().unwrap_or_default();
                    if let (Some(t), Some(name)) =
                        (self.tasks.get_mut(id), params["displayName"].as_str())
                    {
                        t.name = name.to_owned();
                    }
                }
                "task.progress" => {
                    for item in params["items"].as_array().into_iter().flatten() {
                        let id = item["taskId"].as_str().unwrap_or_default();
                        if let Some(t) = self.tasks.get_mut(id) {
                            t.checked = item["verifiedBytes"].as_u64();
                            t.line = Some(Line {
                                done: item["doneBytes"].as_u64().unwrap_or(0),
                                total: item["totalBytes"].as_u64(),
                                bps: item["bps"].as_u64().unwrap_or(0),
                                connections: item["connections"].as_u64().unwrap_or(0),
                                eta: item["etaS"].as_u64(),
                                peers: t.kind == "torrent",
                                upload_bps: item["uploadBps"].as_u64(),
                                seeded: item["seededS"].as_u64(),
                                site: SiteLine::of(&item["site"]),
                            });
                        }
                    }
                }
                // Notifications perdues : on repart d'un état complet.
                "engine.warning" if params["code"] == "EVENTS_LOST" => {
                    self.refresh(rpc).await?;
                }
                // Avertissement sur une tâche suivie (sous-titres manquants, SPEC §7.17).
                "engine.warning"
                    if params["taskId"]
                        .as_str()
                        .is_some_and(|id| self.targets.contains(id)) =>
                {
                    self.render();
                    self.status.finish();
                    eprintln!(
                        "Attention : {}",
                        params["message"].as_str().unwrap_or_default()
                    );
                }
                _ => {}
            }
            self.render();
        }
        self.status.finish();
        // Une vidéo terminée sans certains sous-titres l'apprend juste après sa fin
        // (`engine.warning`, SPEC §7.17) : un court délai pour le dire.
        let videos = self
            .targets
            .iter()
            .any(|id| self.tasks.get(id).is_some_and(|t| t.kind == "media"));
        if videos && !interrupted {
            let deadline = std::time::Duration::from_millis(500);
            while let Ok(Ok((method, params))) =
                tokio::time::timeout(deadline, rpc.notification()).await
            {
                if method == "engine.warning"
                    && params["taskId"]
                        .as_str()
                        .is_some_and(|id| self.targets.contains(id))
                {
                    eprintln!(
                        "Attention : {}",
                        params["message"].as_str().unwrap_or_default()
                    );
                }
            }
        }
        Ok(())
    }
}

/// Déplace ou renomme le fichier d'une tâche (SPEC §7.12).
pub async fn relocate(
    rpc: &mut Rpc,
    id: &str,
    dir: Option<&Path>,
    name: Option<&str>,
) -> Result<()> {
    if dir.is_none() && name.is_none() {
        bail!("préciser le nouveau dossier (-o), le nouveau nom (-n), ou les deux");
    }
    let mut params = json!({"taskId": id});
    if let Some(dir) = dir {
        params["destDir"] = json!(dest_dir(dir)?);
    }
    if let Some(name) = name {
        params["fileName"] = json!(name);
    }
    let task = rpc.call("task.update", params).await?;
    let place = Path::new(task["destDir"].as_str().unwrap_or_default())
        .join(task["displayName"].as_str().unwrap_or_default());
    if task["moving"].as_bool() == Some(true) {
        println!(
            "Copie vers l'autre disque en cours ; à la fin, la tâche sera à {}",
            dest_dir(dir.unwrap_or(Path::new(".")))?
        );
    } else {
        println!("Tâche {id} : {}", place.display());
    }
    Ok(())
}

/// Remplace l'adresse d'une tâche, par exemple un lien expiré (SPEC §7.13).
pub async fn refresh(rpc: &mut Rpc, id: &str, url: &str) -> Result<()> {
    let task = rpc
        .call("task.update", json!({"taskId": id, "url": url}))
        .await?;
    let name = task["displayName"].as_str().unwrap_or(id);
    match task["state"].as_str() {
        Some("failed" | "paused") => {
            println!("Adresse de {name} remplacée. Pour reprendre : auro resume {id}")
        }
        _ => println!("Adresse de {name} remplacée."),
    }
    Ok(())
}

/// Attend du navigateur le lien neuf d'une tâche (`refresh.start`, SPEC §7.13 bis), jusqu'à
/// ce qu'il soit pris, à l'annulation (Ctrl-C) ou à la fin du délai.
pub async fn await_link(rpc: &mut Rpc, id: &str) -> Result<()> {
    rpc.call("events.subscribe", json!({"topics": ["tasks"]}))
        .await?;
    let started = rpc.call("refresh.start", json!({"taskId": id})).await?;
    match started["wait"]["pageUrl"].as_str() {
        Some(page) => println!("Page d'origine, à ouvrir dans le navigateur : {page}"),
        None => println!("Page d'origine inconnue : ouvrir la page du fichier dans le navigateur."),
    }
    println!("En attente du lien neuf : lancer le téléchargement sur la page (Ctrl-C annule).");
    loop {
        let event = tokio::select! {
            n = rpc.notification() => Some(n?),
            _ = tokio::signal::ctrl_c() => None,
        };
        let Some((method, params)) = event else {
            rpc.call("refresh.cancel", json!({"taskId": id})).await?;
            println!("Attente annulée.");
            return Ok(());
        };
        let state = match method.as_str() {
            "refresh.updated" if params["taskId"] == id => params["state"].as_str(),
            // Annonces perdues : l'attente relue. Finie, l'issue n'est plus connue.
            "engine.warning" if params["code"] == "EVENTS_LOST" => {
                let current = rpc.call("refresh.get", json!({})).await?;
                if current["wait"]["taskId"] != id {
                    bail!("attente finie sans que son issue soit connue : voir auro list");
                }
                None
            }
            _ => None,
        };
        match state {
            Some("taken") => {
                println!("Lien neuf pris : le téléchargement reprend.");
                return Ok(());
            }
            Some("mismatch") => {
                let added = params["addedTaskId"].as_str().unwrap_or_default();
                let why = if params["foundBytes"] == params["expectedBytes"] {
                    "Ce fichier a la même taille, mais un autre contenu"
                } else {
                    "Ce fichier n'a pas la même taille"
                };
                println!(
                    "{why} : ajouté à part, en pause ({added}).\n  \
                     Pour le télécharger : auro resume {added}\n  \
                     Pour l'oublier : auro cancel {added}\nL'attente continue."
                );
            }
            Some("unreachable") => println!(
                "Lien laissé au navigateur : le moteur n'a pas pu le lire. L'attente continue."
            ),
            Some("cancelled") => bail!("attente annulée"),
            Some("expired") => bail!("aucun lien neuf reçu en 10 minutes"),
            _ => {}
        }
    }
}

/// Ajoute un miroir à une tâche (`task.addSource`, SPEC §7.7). Une tâche préparée le voit
/// vérifié tout de suite : un autre fichier est refusé ici.
pub async fn add_mirror(rpc: &mut Rpc, id: &str, url: &str) -> Result<()> {
    rpc.call("task.addSource", json!({"taskId": id, "url": url}))
        .await?;
    println!("Miroir ajouté à {id}.");
    Ok(())
}

/// Sources d'une tâche : rang, état, débit, raison d'un échec ou d'un refus.
pub async fn sources(rpc: &mut Rpc, id: &str) -> Result<()> {
    let task = rpc
        .call("task.get", json!({"taskId": id, "include": ["sources"]}))
        .await?;
    for s in task["sources"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let rank = s["rank"].as_u64().unwrap_or(0);
        let role = if rank == 0 { "référence" } else { "miroir" };
        let state = match s["state"].as_str().unwrap_or("?") {
            "unknown" => "à vérifier",
            "ok" => "bonne",
            "slow" => "lente",
            "failed" => "écartée",
            other => other,
        };
        let mut line = format!(
            "{rank:>2}  {role:<9}  {state:<10}  {}",
            s["url"].as_str().unwrap_or("")
        );
        if let Some(bps) = s["avgBps"].as_u64() {
            line.push_str(&format!("  {}/s", display::size(bps)));
        }
        if let Some(error) = s["lastError"].as_str() {
            line.push_str(&format!("  ({error})"));
        }
        println!("{line}");
    }
    Ok(())
}

/// Historique (F-35), page par page : un tableau, ou du CSV (RFC 4180) avec les dates en
/// heure locale, les tailles en octets et les états du protocole.
/// Filtres de `auro history` (SPEC §7.23).
#[derive(Default)]
pub struct HistoryFilters {
    /// Texte à syntaxe (phase 9, SPEC §7.23), lu par le moteur.
    pub search: Option<String>,
    pub tag: Option<String>,
    pub types: Vec<String>,
    pub site: Option<String>,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// Date locale AAAA-MM-JJ.
    pub since: Option<String>,
    pub states: Vec<String>,
    /// Seulement les doublons (même SHA-256, F-46).
    pub duplicates: bool,
}

/// Minuit, heure locale, de la date `AAAA-MM-JJ`, en millisecondes Unix (par SQLite, comme
/// l'affichage).
fn local_midnight(clock: &rusqlite::Connection, date: &str) -> Result<i64> {
    let valid = date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    let ms: Option<i64> = if valid {
        clock.query_row(
            "SELECT CAST(strftime('%s', ?1, 'utc') AS INTEGER) * 1000",
            [date],
            |r| r.get(0),
        )?
    } else {
        None
    };
    ms.ok_or_else(|| anyhow::anyhow!("--since : date AAAA-MM-JJ attendue ({date})"))
}

/// `auro stats` (phase 9, SPEC §7.23, « Statistiques ») : entrées terminées de la
/// bibliothèque que garde la recherche, par mois, par type et par site ; `json` : la réponse
/// du moteur telle quelle.
pub async fn stats(rpc: &mut Rpc, search: Option<String>, json: bool) -> Result<()> {
    let mut params = json!({});
    if let Some(text) = search {
        params["search"] = json!(text);
    }
    let reply = rpc.call("history.stats", params).await?;
    if json {
        println!("{}", serde_json::to_string_pretty(&reply)?);
    } else {
        print!("{}", stats_text(&reply));
    }
    Ok(())
}

/// `auro archive` : contenu d'une archive (SPEC §7.25) à son adresse, ou du fichier d'une
/// tâche terminée.
pub async fn archive(
    rpc: &mut Rpc,
    target: &str,
    file: Option<u32>,
    all: bool,
    json: bool,
) -> Result<()> {
    let params = if target.contains("://") {
        if file.is_some() {
            bail!("--file : seulement avec l'identifiant d'une tâche");
        }
        json!({"url": target})
    } else {
        let mut params = json!({"taskId": target});
        if let Some(index) = file {
            params["fileIndex"] = json!(index);
        }
        params
    };
    let reply = rpc.call("archive.list", params).await?;
    print_archive(&reply, all, json)
}

/// Affiche le contenu d'une archive (réponse d'`archive.list`).
pub fn print_archive(reply: &Value, all: bool, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(reply)?);
    } else {
        print!("{}", archive_text(reply, all));
    }
    Ok(())
}

/// Lignes montrées par `auro archive` sans `--all`.
const ARCHIVE_LINES: usize = 200;

/// Le texte de `auro archive` : résumé, alertes, puis une ligne par entrée.
fn archive_text(reply: &Value, all: bool) -> String {
    let format = match reply["format"].as_str().unwrap_or_default() {
        "zip" => "ZIP",
        "rar" => "RAR",
        "tar" => "TAR",
        other => other,
    };
    let count = reply["entryCount"].as_u64();
    let total = reply["totalSize"].as_u64();
    let mut out = format!(
        "Archive {format}, {}, {} décompressés (archive de {}).\n",
        match count {
            Some(n) => format!("{n} entrée(s)"),
            None => "nombre d'entrées inconnu (lecture arrêtée au bout de 2 minutes)".into(),
        },
        total.map_or_else(|| "taille inconnue".to_owned(), size),
        size(reply["archiveSize"].as_u64().unwrap_or(0)),
    );
    let alerts = &reply["alerts"];
    let n = |key: &str| alerts[key].as_u64().unwrap_or(0);
    let mut warnings = Vec::new();
    if n("executables") > 0 {
        warnings.push(format!("{} programme(s) ou script(s)", n("executables")));
    }
    if n("unsafePaths") > 0 {
        warnings.push(format!(
            "{} chemin(s) qui sortirai(en)t du dossier à l'extraction, ou lien(s)",
            n("unsafePaths")
        ));
    }
    if n("encrypted") > 0 {
        warnings.push(format!("{} fichier(s) chiffré(s)", n("encrypted")));
    }
    if !warnings.is_empty() {
        out.push_str(&format!("Attention : {}.\n", warnings.join(", ")));
    }
    if let Some(bomb) = alerts["bomb"].as_str() {
        let why = match bomb {
            "freeSpace" => "plus grand que la place libre du dossier",
            "entryRatio" => "un fichier plus de 1 000 fois plus grand une fois décompressé",
            _ => "plus de 100 fois la taille de l'archive une fois décompressée",
        };
        out.push_str(&format!(
            "Attention : bombe de décompression possible ({why}).\n"
        ));
    }
    if reply["listEncrypted"] == true {
        out.push_str("Liste protégée par mot de passe : noms des fichiers illisibles.\n");
    }
    if reply["multiVolume"] == true {
        out.push_str("Volume d'une archive en plusieurs volumes : liste incomplète.\n");
    }
    let entries = reply["entries"].as_array().cloned().unwrap_or_default();
    if entries.is_empty() {
        return out;
    }
    out.push_str(&format!("\n{:>10}  {:<16}  Nom\n", "Taille", "Date"));
    let shown = if all {
        entries.len()
    } else {
        entries.len().min(ARCHIVE_LINES)
    };
    for e in &entries[..shown] {
        let dir = e["dir"] == true;
        let mut name = e["path"].as_str().unwrap_or_default().to_owned();
        if dir && !name.ends_with('/') && !name.ends_with('\\') {
            name.push('/');
        }
        let mut marks = Vec::new();
        for (key, mark) in [
            ("executable", "programme"),
            ("unsafePath", "chemin dangereux"),
            ("encrypted", "chiffré"),
            ("link", "lien"),
        ] {
            if e[key] == true {
                marks.push(mark);
            }
        }
        let size_text = match e["size"].as_u64() {
            Some(bytes) if !dir => size(bytes),
            _ => "—".to_owned(),
        };
        let date = match e["modified"].as_i64() {
            Some(ms) => local_time(Some(ms)),
            None => String::new(),
        };
        let marks = if marks.is_empty() {
            String::new()
        } else {
            format!(" [{}]", marks.join(", "))
        };
        out.push_str(&format!("{size_text:>10}  {date:<16}  {name}{marks}\n"));
    }
    let known = count.unwrap_or(entries.len() as u64);
    if shown < entries.len() {
        out.push_str(&format!(
            "… {shown} entrées montrées sur {known} : --all pour toutes.\n"
        ));
    } else if reply["truncated"] == true && (entries.len() as u64) < known {
        out.push_str(&format!(
            "… liste coupée à {} entrées sur {known}.\n",
            entries.len()
        ));
    }
    out
}

/// Les tableaux de `auro stats` : total, puis par mois, par type et par site ; colonnes
/// alignées, vitesse « — » quand elle est inconnue.
fn stats_text(reply: &Value) -> String {
    let speed = |g: &Value| match g["bytesPerSecond"].as_u64() {
        Some(bps) => format!("{}/s", size(bps)),
        None => "—".to_owned(),
    };
    let count = |g: &Value| g["count"].as_u64().unwrap_or(0);
    let bytes = |g: &Value| size(g["bytes"].as_u64().unwrap_or(0));
    let total = &reply["total"];
    if count(total) == 0 {
        return "Aucun fichier terminé ne correspond.\n".to_owned();
    }
    let mut out = format!(
        "Total : {} fichier(s), {}, vitesse moyenne {}\n",
        count(total),
        bytes(total),
        speed(total)
    );
    let mut table = |title: &str, rows: Vec<(String, &Value)>, with_speed: bool| {
        let width = rows
            .iter()
            .map(|(label, _)| label.chars().count())
            .max()
            .unwrap_or(0);
        out.push_str(&format!("\n{title}\n"));
        for (label, g) in rows {
            let pad = " ".repeat(width - label.chars().count());
            let mut line = format!("  {label}{pad}  {:>6}  {:>10}", count(g), bytes(g));
            if with_speed {
                line.push_str(&format!("  {:>12}", speed(g)));
            }
            out.push_str(line.trim_end());
            out.push('\n');
        }
    };
    let list = |key: &str| reply[key].as_array().cloned().unwrap_or_default();
    let months = list("months");
    table(
        "Par mois (fichiers, volume, vitesse)",
        months
            .iter()
            .map(|m| {
                let label = m["month"].as_str().unwrap_or("avant").to_owned();
                (label, m)
            })
            .collect(),
        true,
    );
    let types = list("types");
    table(
        "Par type (fichiers, volume)",
        types
            .iter()
            .map(|t| {
                let label = match t["type"].as_str().unwrap_or_default() {
                    "video" => "vidéo",
                    "music" => "musique",
                    "documents" => "documents",
                    "compressed" => "archives",
                    "images" => "images",
                    "programs" => "programmes",
                    _ => "autres",
                };
                (label.to_owned(), t)
            })
            .collect(),
        false,
    );
    let sites = list("sites");
    table(
        "Par site (fichiers, volume, vitesse)",
        sites
            .iter()
            .map(|s| {
                let label = match (s["host"].as_str(), s["other"].as_bool()) {
                    (Some(host), _) => host.to_owned(),
                    (None, Some(true)) => "autres sites".to_owned(),
                    (None, _) => "sans site".to_owned(),
                };
                (label, s)
            })
            .collect(),
        true,
    );
    out
}

pub async fn history(rpc: &mut Rpc, filters: &HistoryFilters, csv: bool) -> Result<()> {
    // L'heure locale, d'après SQLite (modificateur `localtime`), comme le moteur.
    let clock = rusqlite::Connection::open_in_memory()?;
    let local = |ms: i64| -> String {
        clock
            .query_row(
                "SELECT strftime('%Y-%m-%d %H:%M:%S', ?1 / 1000, 'unixepoch', 'localtime')",
                [ms],
                |r| r.get(0),
            )
            .unwrap_or_default()
    };
    if csv {
        println!("date,etat,taille,nom,site,chemin,sha256,adresse,page,tags,note,id");
    }
    let (mut cursor, mut count): (Option<String>, usize) = (None, 0);
    loop {
        let mut params = json!({"limit": 500});
        if let Some(q) = &filters.search {
            params["search"] = json!(q);
        }
        if let Some(t) = &filters.tag {
            params["tag"] = json!(t);
        }
        if !filters.types.is_empty() {
            params["types"] = json!(filters.types);
        }
        if let Some(site) = &filters.site {
            params["host"] = json!(site);
        }
        if let Some(n) = filters.min_size {
            params["minSize"] = json!(n);
        }
        if let Some(n) = filters.max_size {
            params["maxSize"] = json!(n);
        }
        if let Some(date) = &filters.since {
            params["after"] = json!(local_midnight(&clock, date)?);
        }
        if !filters.states.is_empty() {
            params["states"] = json!(filters.states);
        }
        if filters.duplicates {
            params["duplicates"] = json!(true);
        }
        if let Some(c) = &cursor {
            params["cursor"] = json!(c);
        }
        let page = rpc.call("history.list", params).await?;
        for h in page["items"].as_array().into_iter().flatten() {
            count += 1;
            let text = |key: &str| h[key].as_str().unwrap_or_default().to_owned();
            let when = local(h["finishedAt"].as_i64().unwrap_or(0));
            let total = h["totalBytes"].as_u64();
            let tags: Vec<&str> = h["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if csv {
                let fields = [
                    when,
                    text("finalState"),
                    total.map(|t| t.to_string()).unwrap_or_default(),
                    text("displayName"),
                    text("sourceHost"),
                    text("finalPath"),
                    text("sha256"),
                    text("url"),
                    text("pageUrl"),
                    tags.join(";"),
                    text("note"),
                    text("historyId"),
                ];
                let line: Vec<String> = fields.iter().map(|f| display::csv_field(f)).collect();
                println!("{}", line.join(","));
            } else {
                println!(
                    "{when}  {:<10} {:>10}  {}  ({})  #{}",
                    text("finalState"),
                    total.map(size).unwrap_or_else(|| "?".into()),
                    text("displayName"),
                    text("sourceHost"),
                    short_id(&text("historyId"))
                );
                // Adresse affichée sans nom ni mot de passe (C11) ; tags et note en dessous.
                if let Some(url) = h["url"].as_str() {
                    println!("    {}", shown(url));
                }
                if !tags.is_empty() {
                    println!("    tags : {}", tags.join(", "));
                }
                if let Some(note) = h["note"].as_str() {
                    println!("    note : {}", note.replace('\n', " / "));
                }
                // Trouvée par ses fichiers, torrent ou copie de site (SPEC §7.37).
                if let Some(line) = inside_text(&h["inside"]) {
                    println!("    {line}");
                }
                if h["present"] == json!(false) {
                    println!("    introuvable : {}", text("finalPath"));
                }
                if let Some(at) = h["trashed"]["at"].as_i64() {
                    println!(
                        "    mis à la corbeille le {} par la {}",
                        local(at),
                        rule_label(&h["trashed"]["ruleName"])
                    );
                }
                // Analyse antivirus (SPEC §7.26), quand il y en a eu une.
                if h["scan"].is_object() {
                    println!("    antivirus : {}", scan_text(&h["scan"]));
                }
            }
        }
        match page["nextCursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    if count == 0 && !csv {
        println!("Historique vide.");
    }
    Ok(())
}

/// « contient : a.pdf, b.pdf et 4 autres » : les fichiers contenus qui répondent à la
/// recherche.
fn inside_text(inside: &Value) -> Option<String> {
    let names: Vec<&str> = inside["names"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let more = inside["count"]
        .as_u64()
        .unwrap_or(0)
        .saturating_sub(names.len() as u64);
    Some(match more {
        0 => format!("contient : {}", names.join(", ")),
        1 => format!("contient : {} et 1 autre", names.join(", ")),
        n => format!("contient : {} et {n} autres", names.join(", ")),
    })
}

/// Réglages du proxy, lisibles ; jamais le mot de passe.
fn print_proxy(view: &Value) {
    let mode = view["mode"].as_str().unwrap_or_default();
    match mode {
        "system" => println!("Proxy : celui du système."),
        "none" => println!("Proxy : aucun (toujours en direct)."),
        _ => {
            println!("Proxy : {}", view["url"].as_str().unwrap_or("?"));
            let exceptions: Vec<&str> = view["exceptions"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            if !exceptions.is_empty() {
                println!("En direct : {}", exceptions.join(", "));
            }
            if let Some(user) = view["username"].as_str() {
                let password = if view["hasPassword"] == true {
                    "mot de passe au coffre du système"
                } else {
                    "sans mot de passe"
                };
                println!("Identifiant : {user} ({password})");
            }
        }
    }
    println!("Les torrents ne passent jamais par le proxy.");
}

/// `auro proxy` : les réglages du proxy.
pub async fn proxy_show(rpc: &mut Rpc) -> Result<()> {
    print_proxy(&rpc.call("proxy.get", json!({})).await?);
    Ok(())
}

/// `auro proxy system|none|manual` : change le proxy, puis l'affiche.
pub async fn proxy_set(rpc: &mut Rpc, params: Value) -> Result<()> {
    print_proxy(&rpc.call("proxy.set", params).await?);
    Ok(())
}

/// Réglages de l'analyse antivirus, lisibles (SPEC §7.26).
fn print_scan_settings(view: &Value) {
    let antivirus = match view["antivirus"].as_str() {
        Some("defender") => "Microsoft Defender".to_owned(),
        Some("clamav") => "ClamAV".to_owned(),
        Some("custom") => {
            let args = texts(&view["args"]).join(" ");
            format!(
                "programme {} {args}",
                view["program"].as_str().unwrap_or_default()
            )
            .trim_end()
            .to_owned()
        }
        _ => "aucun".to_owned(),
    };
    println!("Antivirus : {antivirus}");
    let each = if view["enabled"].as_bool() == Some(true) {
        "oui"
    } else {
        "non"
    };
    println!("Analyser chaque fichier téléchargé : {each}");
    println!(
        "Délai d'une analyse : {} s",
        view["timeoutSeconds"].as_u64().unwrap_or_default()
    );
    let key = if view["hasVirustotalKey"].as_bool() == Some(true) {
        "au coffre"
    } else {
        "aucune"
    };
    println!("Clé VirusTotal : {key}");
}

/// Verdict d'une analyse, lisible.
pub fn scan_text(scan: &Value) -> String {
    let detail = scan["detail"].as_str();
    match (scan["state"].as_str(), detail) {
        (Some("clean"), _) => "sain".to_owned(),
        (Some("suspect"), Some(threat)) => format!("SUSPECT ({threat})"),
        (Some("suspect"), None) => "SUSPECT".to_owned(),
        (Some("pending"), _) => "analyse en cours".to_owned(),
        (Some("error"), Some("SCAN_UNAVAILABLE")) => {
            "non analysé : antivirus absent ou inutilisable".to_owned()
        }
        (Some("error"), Some("SCAN_TIMEOUT")) => "non analysé : délai dépassé".to_owned(),
        (Some("error"), _) => "non analysé : erreur de l'antivirus".to_owned(),
        _ => "non analysé".to_owned(),
    }
}

/// `auro scan` : réglages de l'analyse antivirus.
pub async fn scan_show(rpc: &mut Rpc) -> Result<()> {
    print_scan_settings(&rpc.call("scan.get", json!({})).await?);
    Ok(())
}

/// `auro scan use|on|off` : change les réglages, puis les affiche.
pub async fn scan_set(rpc: &mut Rpc, params: Value) -> Result<()> {
    print_scan_settings(&rpc.call("scan.set", params).await?);
    Ok(())
}

/// `auro scan run` : analyse maintenant le fichier d'une tâche ou d'une entrée.
pub async fn scan_run(rpc: &mut Rpc, id: &str, history: bool) -> Result<()> {
    let params = if history {
        json!({"historyId": id})
    } else {
        json!({"taskId": id})
    };
    let verdict = rpc.call("scan.run", params).await?;
    println!("Verdict : {}", scan_text(&verdict));
    Ok(())
}

/// `auro scan test` : l'antivirus réglé sur un petit fichier sain.
pub async fn scan_test(rpc: &mut Rpc) -> Result<()> {
    let verdict = rpc.call("scan.test", json!({})).await?;
    println!("Essai : {}", scan_text(&verdict));
    if verdict["state"] != "clean" {
        bail!("l'antivirus n'a pas répondu « sain » sur un fichier sans danger");
    }
    Ok(())
}

/// `auro scan virustotal` : le rapport de VirusTotal sur l'empreinte du fichier.
pub async fn scan_virustotal(rpc: &mut Rpc, id: &str, history: bool) -> Result<()> {
    let params = if history {
        json!({"historyId": id})
    } else {
        json!({"taskId": id})
    };
    let report = rpc.call("scan.virustotal", params).await?;
    print!("{}", virustotal_text(&report));
    Ok(())
}

/// Rapport de VirusTotal, lisible.
fn virustotal_text(report: &Value) -> String {
    let sha = report["sha256"].as_str().unwrap_or_default();
    let mut out = format!("SHA-256 : {sha}\n");
    if report["found"].as_bool() != Some(true) {
        out.push_str("Fichier inconnu de VirusTotal.\n");
        return out;
    }
    let count = |k: &str| report[k].as_u64().unwrap_or_default();
    out.push_str(&format!(
        "Malveillant : {}, suspect : {}, sain : {}, non détecté : {}\n",
        count("malicious"),
        count("suspicious"),
        count("harmless"),
        count("undetected")
    ));
    if let Some(at) = report["lastAnalysis"].as_i64() {
        out.push_str(&format!("Dernière analyse : {}\n", local_time(Some(at))));
    }
    if let Some(link) = report["link"].as_str() {
        out.push_str(&format!("Rapport : {link}\n"));
    }
    out
}

/// Types de fichier des règles (ceux de la page) ; une autre valeur de `--type` est une
/// extension.
pub const RULE_CATEGORIES: [&str; 7] = [
    "compressed",
    "documents",
    "images",
    "music",
    "programs",
    "video",
    "other",
];

/// Ce qu'on change d'une règle existante.
pub enum RuleEdit {
    Remove,
    Enable(bool),
    /// Nouveau rang, à partir de 1.
    MoveTo(usize),
}

fn texts(value: &Value) -> Vec<&str> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// L'action « Après N jours » d'une règle (SPEC §7.33), en clair.
fn age_text(age: &Value) -> String {
    let days = age["days"].as_u64().unwrap_or_default();
    let what = match age["folder"].as_str() {
        Some(folder) if age["action"] == "move" => format!("déplacer vers {folder}"),
        _ => "mettre à la corbeille".to_owned(),
    };
    format!(
        "après {days} jour{} : {what}",
        if days > 1 { "s" } else { "" }
    )
}

fn print_rules(rules: &Value) {
    let list = rules["rules"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    if list.is_empty() {
        println!("Aucune règle de rangement.");
        return;
    }
    for (i, rule) in list.iter().enumerate() {
        let name = rule["name"]
            .as_str()
            .filter(|n| !n.is_empty())
            .unwrap_or("(sans nom)");
        let state = if rule["enabled"] == true {
            ""
        } else {
            "  [désactivée]"
        };
        let id = rule["ruleId"].as_str().unwrap_or_default();
        println!("{}. {name}{state}  ({id})", i + 1);
        let m = &rule["match"];
        let mut when = Vec::new();
        let types: Vec<&str> = texts(&m["categories"])
            .into_iter()
            .chain(texts(&m["extensions"]))
            .collect();
        if !types.is_empty() {
            when.push(format!("type {}", types.join(", ")));
        }
        let domains = texts(&m["domains"]);
        if !domains.is_empty() {
            when.push(format!("domaine {}", domains.join(", ")));
        }
        if let Some(r) = m["urlRegex"].as_str() {
            when.push(format!("adresse ~ {r}"));
        }
        if let Some(r) = m["nameRegex"].as_str() {
            when.push(format!("nom ~ {r}"));
        }
        if when.is_empty() {
            println!("   si : toute tâche");
        } else {
            println!("   si : {}", when.join(" ; "));
        }
        let a = &rule["actions"];
        let mut then = Vec::new();
        if let Some(f) = a["folder"].as_str() {
            then.push(format!("dossier {f}"));
        }
        if let Some(r) = a["rename"].as_str() {
            then.push(format!("nom {r}"));
        }
        if let Some(e) = a["extract"].as_object() {
            then.push(if e.get("trash") == Some(&Value::Bool(true)) {
                "extraire l'archive, puis la mettre à la corbeille".to_owned()
            } else {
                "extraire l'archive".to_owned()
            });
        }
        if a["age"].is_object() {
            then.push(age_text(&a["age"]));
        }
        if let Some(c) = a["command"].as_object() {
            let args = texts(c.get("args").unwrap_or(&Value::Null));
            let timeout = c
                .get("timeoutS")
                .and_then(Value::as_u64)
                .unwrap_or_default();
            let mut line = format!("commande {}", c["program"].as_str().unwrap_or("?"));
            for arg in args {
                line.push(' ');
                line.push_str(arg);
            }
            then.push(format!("{line} (délai {timeout} s)"));
        } else if a["hasCommand"] == true {
            then.push("une commande de fin".into());
        }
        if then.is_empty() {
            println!("   alors : rien (la première règle qui correspond l'emporte)");
        } else {
            println!("   alors : {}", then.join(" ; "));
        }
    }
}

/// `auro rules` : les règles de rangement, dans leur ordre.
pub async fn rules_show(rpc: &mut Rpc) -> Result<()> {
    print_rules(&rpc.call("rules.list", json!({})).await?);
    Ok(())
}

/// Pourquoi un fichier est laissé en place, ou repoussé au passage suivant (SPEC §7.33).
fn tidy_reason(reason: &str) -> &str {
    match reason {
        "missing" => "introuvable",
        "moved" => "déplacé ou renommé",
        "changed" => "modifié depuis son téléchargement",
        "not_a_file" => "devenu un dossier ou un lien",
        "suspect" => "suspect (antivirus)",
        "already_there" => "déjà dans ce dossier",
        "trash_refused" => "refusé par la corbeille",
        "user" => "gardé à votre demande",
        "in_use" => "encore utilisé",
        "volume" => "disque absent",
        "disk" => "dossier ou copie impossible",
        other => other,
    }
}

/// « règle « Vieux » », ou « règle sans nom ».
fn rule_label(name: &Value) -> String {
    match name.as_str().unwrap_or_default() {
        "" => "règle sans nom".to_owned(),
        name => format!("règle « {name} »"),
    }
}

/// Une ligne de `auro tidy` ; `local` : date et heure d'un instant.
fn tidy_line(file: &Value, local: &dyn Fn(i64) -> String) -> String {
    let when = |key: &str| file[key].as_i64().map(local).unwrap_or_default();
    let day = |key: &str| when(key).chars().take(10).collect::<String>();
    let trash = file["action"] == "trash";
    let what = match file["state"].as_str().unwrap_or_default() {
        "waiting" => {
            let to = match file["folder"].as_str() {
                Some(folder) => format!("vers {folder}"),
                None if trash => "à la corbeille".to_owned(),
                None => "déplacé".to_owned(),
            };
            let late = file["reason"]
                .as_str()
                .map(|r| format!(" ; repoussé : {}", tidy_reason(r)))
                .unwrap_or_default();
            format!("à partir du {} : {to}{late}", day("dueAt"))
        }
        "done" if trash => format!("{}  à la corbeille", when("actedAt")),
        "done" => format!(
            "{}  déplacé : {}",
            when("actedAt"),
            file["toPath"].as_str().unwrap_or_default()
        ),
        "kept" => {
            let reason = tidy_reason(file["reason"].as_str().unwrap_or_default());
            let error = file["error"]
                .as_str()
                .map(|e| format!(" ({e})"))
                .unwrap_or_default();
            format!("{}  laissé : {reason}{error}", when("actedAt"))
        }
        _ => "en cours".to_owned(),
    };
    format!(
        "{}  {}  {what}  ({})",
        short_id(file["tidyId"].as_str().unwrap_or_default()),
        file["name"].as_str().unwrap_or_default(),
        rule_label(&file["ruleName"])
    )
}

/// `auro tidy` : ce que les règles rangeront selon l'âge, et ce qu'elles ont rangé.
pub async fn tidy_show(rpc: &mut Rpc, json: bool) -> Result<()> {
    let listed = rpc.call("tidy.list", json!({})).await?;
    if json {
        println!("{}", serde_json::to_string_pretty(&listed)?);
        return Ok(());
    }
    // L'heure locale, d'après SQLite, comme `auro history`.
    let clock = rusqlite::Connection::open_in_memory()?;
    let local = |ms: i64| -> String {
        clock
            .query_row(
                "SELECT strftime('%Y-%m-%d %H:%M', ?1 / 1000, 'unixepoch', 'localtime')",
                [ms],
                |r| r.get(0),
            )
            .unwrap_or_default()
    };
    for (key, title, none) in [
        ("waiting", "À venir :", "Aucun fichier à ranger."),
        ("recent", "Ces 30 derniers jours :", ""),
    ] {
        let files = listed[key]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        if files.is_empty() {
            if !none.is_empty() {
                println!("{none}");
            }
            continue;
        }
        println!("{title}");
        for file in files {
            println!("  {}", tidy_line(file, &local));
        }
    }
    Ok(())
}

/// `auro tidy keep <id>` : le fichier n'est plus suivi. L'identifiant peut être la fin de
/// celui qu'`auro tidy` montre, ou celui de la tâche.
pub async fn tidy_keep(rpc: &mut Rpc, id: &str) -> Result<()> {
    let listed = rpc.call("tidy.list", json!({})).await?;
    let found: Vec<&Value> = listed["waiting"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| {
            [&f["tidyId"], &f["taskId"]].iter().any(|v| {
                v.as_str()
                    .is_some_and(|v| v == id || (id.len() >= 8 && v.ends_with(id)))
            })
        })
        .collect();
    let file = match found[..] {
        [file] => file,
        [] => anyhow::bail!("aucun fichier à ranger ne correspond à {id} (voir auro tidy)"),
        _ => anyhow::bail!("plusieurs fichiers correspondent à {id} : donner l'identifiant entier"),
    };
    let name = file["name"].as_str().unwrap_or_default();
    let reply = rpc
        .call("tidy.keep", json!({"tidyId": file["tidyId"]}))
        .await?;
    if reply["kept"] != true {
        anyhow::bail!("{name} : son rangement a déjà commencé");
    }
    println!("{name} : gardé où il est.");
    Ok(())
}

/// Règles telles que `rules.set` les reprend.
async fn current_rules(rpc: &mut Rpc) -> Result<Vec<Value>> {
    let listed = rpc.call("rules.list", json!({})).await?;
    Ok(listed["rules"].as_array().cloned().unwrap_or_default())
}

/// `auro rules add` : ajoute une règle, à la fin ou au rang `at` (à partir de 1).
pub async fn rules_add(rpc: &mut Rpc, rule: Value, at: Option<usize>) -> Result<()> {
    let mut rules = current_rules(rpc).await?;
    let at = at.map_or(rules.len(), |at| at.saturating_sub(1).min(rules.len()));
    rules.insert(at, rule);
    print_rules(&rpc.call("rules.set", json!({"rules": rules})).await?);
    Ok(())
}

/// Une règle désignée par son rang (à partir de 1), son identifiant ou son nom.
fn find_rule(rules: &[Value], key: &str) -> Result<usize> {
    if let Ok(rank) = key.parse::<usize>()
        && (1..=rules.len()).contains(&rank)
    {
        return Ok(rank - 1);
    }
    let found: Vec<usize> = rules
        .iter()
        .enumerate()
        .filter(|(_, r)| r["ruleId"] == key || r["name"] == key)
        .map(|(i, _)| i)
        .collect();
    match found.as_slice() {
        [i] => Ok(*i),
        [] => bail!("aucune règle {key:?} (rang, identifiant ou nom ; voir auro rules)"),
        _ => bail!("plusieurs règles s'appellent {key:?} : donnez son rang ou son identifiant"),
    }
}

/// `auro rules remove|enable|disable|move` : change une règle, puis les affiche.
pub async fn rules_edit(rpc: &mut Rpc, key: &str, edit: RuleEdit) -> Result<()> {
    let mut rules = current_rules(rpc).await?;
    let i = find_rule(&rules, key)?;
    match edit {
        RuleEdit::Remove => {
            rules.remove(i);
        }
        RuleEdit::Enable(on) => rules[i]["enabled"] = json!(on),
        RuleEdit::MoveTo(rank) => {
            let rule = rules.remove(i);
            let at = rank.saturating_sub(1).min(rules.len());
            rules.insert(at, rule);
        }
    }
    print_rules(&rpc.call("rules.set", json!({"rules": rules})).await?);
    Ok(())
}

/// Lignes de journal montrées avant l'enregistrement (les dernières).
const DIAGNOSTIC_SHOWN: usize = 20;

/// `auro diagnostic` (N-12) : montre ce que contient le diagnostic, sans adresses ni
/// identifiants ; avec `save`, l'écrit dans une archive `.zip`.
pub async fn diagnostic(rpc: &mut Rpc, save: Option<&Path>) -> Result<()> {
    let found = rpc.call("engine.diagnostic", json!({})).await?;
    println!("Rapport :");
    println!("{}", serde_json::to_string_pretty(&found["report"])?);
    let logs = found["logs"].as_array().cloned().unwrap_or_default();
    println!();
    println!(
        "Journaux : {} ligne(s), nettoyées (adresses, hôtes, chemins, nom de l'utilisateur et jetons retirés).",
        logs.len()
    );
    if !logs.is_empty() {
        println!("Les {} dernières :", DIAGNOSTIC_SHOWN.min(logs.len()));
        for line in logs
            .iter()
            .skip(logs.len().saturating_sub(DIAGNOSTIC_SHOWN))
        {
            println!("  {}", line.as_str().unwrap_or_default());
        }
    }
    match save {
        Some(path) => {
            auro_engine::logs::write_archive(path, &found)
                .with_context(|| format!("archive {}", path.display()))?;
            println!();
            println!(
                "Enregistré : {} (rapport.json, journaux.jsonl).",
                path.display()
            );
        }
        None => {
            println!();
            println!("Rien n'est enregistré : relancer avec --save diagnostic.zip pour l'archive.");
        }
    }
    Ok(())
}

/// Efface tout l'historique ; les tâches et les fichiers restent.
/// Derniers caractères d'un identifiant d'entrée, montrés dans la liste : la partie
/// aléatoire (le début d'un identifiant est une date, commune à des entrées voisines).
fn short_id(id: &str) -> &str {
    &id[id.len().saturating_sub(8)..]
}

/// Identifiant entier d'une entrée de l'historique : `id` lui-même, ou l'unique entrée dont
/// l'identifiant finit par lui (8 caractères au moins).
async fn history_id(rpc: &mut Rpc, id: &str) -> Result<String> {
    Ok(if id.len() >= 36 {
        id.to_owned()
    } else {
        if id.len() < 8 {
            bail!("identifiant trop court : 8 caractères au moins");
        }
        let mut found = Vec::new();
        let mut cursor: Option<String> = None;
        loop {
            let mut params = json!({"limit": 500});
            if let Some(c) = &cursor {
                params["cursor"] = json!(c);
            }
            let page = rpc.call("history.list", params).await?;
            for h in page["items"].as_array().into_iter().flatten() {
                if let Some(hid) = h["historyId"].as_str()
                    && hid.ends_with(id)
                {
                    found.push(hid.to_owned());
                }
            }
            match page["nextCursor"].as_str() {
                Some(next) => cursor = Some(next.to_owned()),
                None => break,
            }
        }
        match found.as_slice() {
            [one] => one.clone(),
            [] => bail!("aucune entrée de l'historique ne finit par {id}"),
            _ => bail!("plusieurs entrées finissent par {id} : donnez plus de caractères"),
        }
    })
}

/// Nouvel emplacement du fichier d'une entrée (`history.locate`), vérifié par le moteur.
pub async fn history_locate(rpc: &mut Rpc, id: &str, path: &Path) -> Result<()> {
    let full = history_id(rpc, id).await?;
    let path = std::path::absolute(path)?;
    let path_text = path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("chemin illisible : {}", path.display()))?;
    let entry = rpc
        .call(
            "history.locate",
            json!({"historyId": full, "path": path_text}),
        )
        .await?;
    println!(
        "{} : retrouvé à {}",
        entry["displayName"].as_str().unwrap_or_default(),
        entry["finalPath"].as_str().unwrap_or_default()
    );
    Ok(())
}

/// Retire une entrée de la bibliothèque (`history.remove`, phase 10) ; son fichier reste.
pub async fn history_remove(rpc: &mut Rpc, id: &str) -> Result<()> {
    let full = history_id(rpc, id).await?;
    let result = rpc
        .call("history.remove", json!({"historyId": full}))
        .await?;
    if result["removed"].as_u64() == Some(1) {
        println!(
            "#{} retirée de la bibliothèque ; le fichier est gardé.",
            short_id(&full)
        );
    } else {
        println!("#{} : déjà retirée.", short_id(&full));
    }
    Ok(())
}

/// Tags ou note d'une entrée de l'historique (`history.update`) ; `id` : l'identifiant, ou
/// ses derniers caractères (8 au moins) s'ils ne désignent qu'une entrée.
pub async fn history_edit(
    rpc: &mut Rpc,
    id: &str,
    tags: Option<Vec<String>>,
    note: Option<Option<String>>,
) -> Result<()> {
    if tags.is_none() && note.is_none() {
        bail!("rien à changer : --tags, --note ou --clear-note");
    }
    let full = history_id(rpc, id).await?;
    let mut params = json!({"historyId": full});
    if let Some(tags) = tags {
        params["tags"] = json!(tags);
    }
    if let Some(note) = note {
        params["note"] = json!(note);
    }
    let entry = rpc.call("history.update", params).await?;
    let tags: Vec<&str> = entry["tags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    println!(
        "{} : tags {}, note {}",
        entry["displayName"].as_str().unwrap_or_default(),
        if tags.is_empty() {
            "aucun".to_owned()
        } else {
            tags.join(", ")
        },
        entry["note"].as_str().unwrap_or("aucune")
    );
    Ok(())
}

pub async fn clear_history(rpc: &mut Rpc) -> Result<()> {
    let result = rpc.call("history.clear", json!({})).await?;
    println!(
        "{} entrée(s) d'historique effacée(s).",
        result["removed"].as_u64().unwrap_or(0)
    );
    Ok(())
}

/// Empreinte au format du protocole.
fn checksum_json(c: &Checksum) -> Value {
    json!({"algo": c.algo().as_sql(), "value": c.value()})
}

/// Donne, change (`Some`) ou retire (`None`) l'empreinte attendue d'une tâche (F-11).
pub async fn set_checksum(rpc: &mut Rpc, id: &str, checksum: Option<&Checksum>) -> Result<()> {
    let value = checksum.map_or(Value::Null, checksum_json);
    let task = rpc
        .call("task.update", json!({"taskId": id, "checksum": value}))
        .await?;
    let name = task["displayName"].as_str().unwrap_or(id);
    match (checksum, task["state"].as_str()) {
        (None, _) => println!("Empreinte de {name} retirée."),
        (Some(c), Some("failed" | "paused")) => println!(
            "Empreinte {} de {name} enregistrée. Pour vérifier le fichier reçu : auro resume {id}",
            c.algo().label()
        ),
        (Some(c), _) => println!("Empreinte {} de {name} enregistrée.", c.algo().label()),
    }
    Ok(())
}

/// Identifiants enregistrés, sans mots de passe (SPEC §7.14).
pub async fn logins(rpc: &mut Rpc) -> Result<()> {
    let list = rpc.call("login.list", json!({})).await?;
    let items = list["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        println!("Aucun identifiant de site.");
    }
    for item in items {
        let plain = if item["allowPlain"] == true {
            "  (FTP sans chiffrement autorisé)"
        } else {
            ""
        };
        let key = item["keyPath"]
            .as_str()
            .map(|k| format!("  (clé privée {k})"))
            .unwrap_or_default();
        println!(
            "{:<40} {}{key}{plain}",
            item["site"].as_str().unwrap_or_default(),
            item["username"].as_str().unwrap_or_default()
        );
    }
    Ok(())
}

/// Événements d'une destination, en mots.
fn notify_events_text(events: &Value) -> String {
    let names: Vec<&str> = events
        .as_array()
        .map(|e| {
            e.iter()
                .filter_map(Value::as_str)
                .map(|e| match e {
                    "completed" => "terminés",
                    "failed" => "échecs",
                    "newItems" => "nouveautés",
                    "queueDone" => "plus rien à télécharger",
                    "diskFull" => "place manquante",
                    "suspect" => "suspects",
                    "tidied" => "rangement selon l'âge",
                    other => other,
                })
                .collect()
        })
        .unwrap_or_default();
    if names.is_empty() {
        "aucun événement".into()
    } else {
        names.join(", ")
    }
}

/// Les lignes d'une destination dans `auro notify` (jamais le jeton : seulement s'il y
/// en a un).
pub fn notify_lines(t: &Value) -> String {
    let mut first = format!(
        "{}  ({}{}{}{}, {})  {}",
        t["name"].as_str().unwrap_or_default(),
        t["kind"].as_str().unwrap_or_default(),
        if t["hasToken"] == true { ", jeton" } else { "" },
        if t["discreet"] == true {
            ", discret"
        } else {
            ""
        },
        if t["enabled"] == false {
            ", désactivée"
        } else {
            ""
        },
        t["language"].as_str().unwrap_or("fr"),
        t["url"].as_str().unwrap_or_default(),
    );
    if t["publicOnly"] == true {
        first.push_str("  (réseau public seulement)");
    }
    let mut last = format!(
        "  {} ; dernier envoi réussi : {}",
        notify_events_text(&t["events"]),
        local_time(t["lastOkAt"].as_i64())
    );
    if let Some(error) = t["lastError"].as_str() {
        last.push_str(&format!(" ; dernière erreur : {error}"));
    }
    format!("{first}\n{last}")
}

pub async fn notify_targets(rpc: &mut Rpc) -> Result<()> {
    let list = rpc.call("notify.list", json!({})).await?;
    let items = list["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        println!("Aucune destination de notification.");
    }
    for item in items {
        println!("{}", notify_lines(&item));
    }
    Ok(())
}

/// La destination de ce nom ou de cet identifiant.
async fn notify_target(rpc: &mut Rpc, wanted: &str) -> Result<Value> {
    let list = rpc.call("notify.list", json!({})).await?;
    list["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|i| i["name"] == wanted)
                .or_else(|| items.iter().find(|i| i["targetId"] == wanted))
        })
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("destination inconnue : {wanted}"))
}

/// Crée (`target` absent) ou modifie une destination ; `params` : ce qui change.
pub async fn notify_set(rpc: &mut Rpc, target: Option<&str>, mut params: Value) -> Result<()> {
    if let Some(wanted) = target {
        params["targetId"] = notify_target(rpc, wanted).await?["targetId"].clone();
    }
    let saved = rpc.call("notify.set", params).await?;
    println!(
        "Destination {} enregistrée{}.",
        saved["name"].as_str().unwrap_or_default(),
        if saved["hasToken"] == true {
            " ; le jeton est dans le coffre du système"
        } else {
            ""
        }
    );
    println!("{}", notify_lines(&saved));
    println!(
        "Pour l'essayer : auro notify test {}",
        saved["name"].as_str().unwrap_or_default()
    );
    Ok(())
}

pub async fn notify_remove(rpc: &mut Rpc, wanted: &str) -> Result<()> {
    let target = notify_target(rpc, wanted).await?;
    rpc.call("notify.remove", json!({"targetId": target["targetId"]}))
        .await?;
    println!(
        "Destination {} retirée.",
        target["name"].as_str().unwrap_or_default()
    );
    Ok(())
}

pub async fn notify_test(rpc: &mut Rpc, wanted: &str) -> Result<()> {
    let target = notify_target(rpc, wanted).await?;
    let name = target["name"].as_str().unwrap_or_default();
    let result = rpc
        .call("notify.test", json!({"targetId": target["targetId"]}))
        .await?;
    if result["ok"] == true {
        println!("Message d'essai envoyé à {name}.");
        Ok(())
    } else {
        bail!(
            "message d'essai refusé par {name} : {}",
            result["error"].as_str().unwrap_or("erreur")
        )
    }
}

/// Identifiants déjà enregistrés pour ce site (même forme normalisée), s'il y en a.
async fn login_of(rpc: &mut Rpc, site: &str) -> Result<Option<Value>> {
    let wanted = auro_engine::net::auth::Site::parse(site)
        .map_err(|e| anyhow::anyhow!(e))?
        .text();
    let list = rpc.call("login.list", json!({})).await?;
    Ok(list["items"]
        .as_array()
        .and_then(|items| items.iter().find(|i| i["site"] == wanted.as_str()))
        .cloned())
}

/// Enregistre ou modifie les identifiants d'un site ; `password` absent : celui déjà
/// enregistré reste. `allow_plain` : FTP sans chiffrement permis (F-08) ; absent : inchangé.
/// Ce que `auro login set` change, en plus du site et du nom.
pub struct LoginChange {
    /// `None` : celui déjà enregistré reste.
    pub password: Option<String>,
    /// FTP sans chiffrement permis (F-08) ; `None` : inchangé.
    pub allow_plain: Option<bool>,
    /// SFTP : fichier de clé privée ; `Some("")` la retire ; `None` : inchangée.
    pub key_path: Option<String>,
}

pub async fn login_set(
    rpc: &mut Rpc,
    site: &str,
    username: &str,
    change: LoginChange,
) -> Result<()> {
    let mut params = json!({"site": site, "username": username});
    if let Some(existing) = login_of(rpc, site).await? {
        params["loginId"] = existing["loginId"].clone();
    }
    if let Some(password) = change.password {
        params["password"] = json!(password);
    }
    if let Some(allow) = change.allow_plain {
        params["allowPlain"] = json!(allow);
    }
    if let Some(key) = change.key_path {
        params["keyPath"] = json!(key);
    }
    let saved = rpc.call("login.set", params).await?;
    let (site, username) = (
        saved["site"].as_str().unwrap_or(site),
        saved["username"].as_str().unwrap_or(username),
    );
    match saved["keyPath"].as_str() {
        Some(key) => println!(
            "Identifiants de {site} enregistrés ({username}, clé privée {key}) ; la phrase de \
             passe est dans le coffre du système."
        ),
        None => println!(
            "Identifiants de {site} enregistrés ({username}) ; le mot de passe est dans le \
             coffre du système."
        ),
    }
    if saved["allowPlain"] == true {
        println!(
            "FTP sans chiffrement autorisé pour ce site : le mot de passe peut y passer en clair."
        );
    }
    Ok(())
}

/// `hôte` ou `hôte:port` (22 par défaut), `[adresse IPv6]:port` compris.
fn server_of(text: &str) -> Result<(String, u16)> {
    let text = text.trim();
    let (host, port) = if let Some(rest) = text.strip_prefix('[') {
        let (host, after) = rest
            .split_once(']')
            .with_context(|| format!("serveur illisible : {text}"))?;
        (host, after.strip_prefix(':'))
    } else if text.matches(':').count() == 1 {
        let (host, port) = text.split_once(':').expect("un deux-points");
        (host, Some(port))
    } else {
        (text, None)
    };
    let port = match port {
        Some(p) => p
            .parse::<u16>()
            .ok()
            .filter(|p| *p > 0)
            .with_context(|| format!("port illisible : {p}"))?,
        None => 22,
    };
    if host.is_empty() {
        bail!("serveur illisible : {text}");
    }
    Ok((host.to_ascii_lowercase(), port))
}

/// Clés des serveurs SSH : acceptées, puis en attente d'une décision.
pub async fn host_keys(rpc: &mut Rpc) -> Result<()> {
    let keys = rpc.call("hostkey.list", json!({})).await?;
    let items = keys["items"].as_array().cloned().unwrap_or_default();
    let pending = keys["pending"].as_array().cloned().unwrap_or_default();
    if items.is_empty() && pending.is_empty() {
        println!("Aucune clé de serveur SSH.");
    }
    let server = |k: &Value| {
        let host = k["host"].as_str().unwrap_or_default();
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            host.to_owned()
        };
        format!("{host}:{}", k["port"])
    };
    for k in &items {
        println!(
            "{:<32} {} {}",
            server(k),
            k["algorithm"].as_str().unwrap_or_default(),
            k["fingerprint"].as_str().unwrap_or_default()
        );
    }
    for k in &pending {
        let why = if k["changed"] == true {
            "CLÉ CHANGÉE (attaque possible)"
        } else {
            "inconnue"
        };
        println!(
            "{:<32} {} {}  en attente : {why}",
            server(k),
            k["algorithm"].as_str().unwrap_or_default(),
            k["fingerprint"].as_str().unwrap_or_default()
        );
    }
    if !pending.is_empty() {
        println!(
            "Vérifier l'empreinte auprès de l'administrateur du serveur, puis : auro hostkey \
             accept <serveur> <empreinte>"
        );
    }
    Ok(())
}

/// Accepte la clé en attente d'un serveur ; les tâches qu'elle bloquait repartent.
pub async fn host_key_accept(rpc: &mut Rpc, server: &str, fingerprint: &str) -> Result<()> {
    let (host, port) = server_of(server)?;
    let done = rpc
        .call(
            "hostkey.accept",
            json!({"host": host, "port": port, "fingerprint": fingerprint.trim()}),
        )
        .await?;
    let resumed = done["resumed"].as_array().map_or(0, Vec::len);
    println!("Clé de {host}:{port} acceptée ; {resumed} tâche(s) relancée(s).");
    Ok(())
}

/// Oublie la clé acceptée d'un serveur.
pub async fn host_key_remove(rpc: &mut Rpc, server: &str) -> Result<()> {
    let (host, port) = server_of(server)?;
    let done = rpc
        .call("hostkey.remove", json!({"host": host, "port": port}))
        .await?;
    if done["removed"] != true {
        bail!("aucune clé acceptée pour {host}:{port}");
    }
    println!("Clé de {host}:{port} oubliée : la prochaine connexion la montrera de nouveau.");
    Ok(())
}

/// Retire les identifiants d'un site.
pub async fn login_remove(rpc: &mut Rpc, site: &str) -> Result<()> {
    let Some(existing) = login_of(rpc, site).await? else {
        bail!("aucun identifiant enregistré pour {site}");
    };
    rpc.call("login.delete", json!({"loginId": existing["loginId"]}))
        .await?;
    println!(
        "Identifiants de {} retirés.",
        existing["site"].as_str().unwrap_or(site)
    );
    Ok(())
}

/// Fichiers d'un torrent (`task.get` avec `files`) ; avec `select`, les rangs à garder
/// (`task.setFiles`, SPEC §7.16), les autres n'étant pas téléchargés.
pub async fn files(rpc: &mut Rpc, id: &str, select: Option<&[u32]>) -> Result<()> {
    if let Some(selected) = select {
        let task = rpc
            .call("task.setFiles", json!({"taskId": id, "selected": selected}))
            .await?;
        println!(
            "{} fichier(s) choisi(s), {} à télécharger",
            selected.len(),
            task["totalBytes"]
                .as_u64()
                .map_or_else(|| "taille inconnue".to_owned(), size)
        );
    }
    let task = rpc
        .call("task.get", json!({"taskId": id, "include": ["files"]}))
        .await?;
    let files = task["files"].as_array().cloned().unwrap_or_default();
    if files.is_empty() {
        match task["kind"].as_str() {
            Some("torrent") => println!("Fichiers pas encore connus (métadonnées attendues)."),
            _ => println!("Tâche d'un seul fichier : {}", task["displayName"]),
        }
        return Ok(());
    }
    for f in &files {
        let length = f["length"].as_u64().unwrap_or(0);
        let done = f["doneBytes"].as_u64().unwrap_or(0);
        let mark = if f["selected"].as_bool() == Some(true) {
            "x"
        } else {
            " "
        };
        println!(
            "[{mark}] {:>4}  {:>21}  {}",
            f["index"],
            format!("{} / {}", size(done.min(length)), size(length)),
            f["path"].as_str().unwrap_or_default()
        );
    }
    Ok(())
}

/// Une valeur de réglage tapée : booléen (`true`, `oui`, `on`…), `none` ou `null` (retirer
/// la valeur), nombre, sinon texte. Le moteur vérifie le type attendu par chaque réglage.
pub fn setting_value(text: &str) -> Value {
    match text.to_lowercase().as_str() {
        "true" | "oui" | "on" | "yes" => return json!(true),
        "false" | "non" | "off" | "no" => return json!(false),
        "none" | "null" | "aucun" | "aucune" => return Value::Null,
        _ => {}
    }
    if let Ok(n) = text.parse::<u64>() {
        return json!(n);
    }
    match text.parse::<f64>() {
        Ok(f) if f.is_finite() => json!(f),
        _ => json!(text),
    }
}

/// Réglage de la durée de partage des torrents (F-20).
const SEED_LIMIT: &str = auro_engine::store::settings::TORRENT_SEED_LIMIT;

/// Durée de partage tapée (F-20) : des secondes, ou avec des unités (`90m`, `6h`, `3j`,
/// `1h30`) ; `none` pour sans limite. `None` si le texte n'est pas une durée.
pub fn seed_limit_value(text: &str) -> Option<Value> {
    let text = text.trim().to_lowercase();
    if matches!(text.as_str(), "none" | "null" | "aucun" | "aucune") {
        return Some(Value::Null);
    }
    if let Ok(seconds) = text.parse::<u64>() {
        return Some(json!(seconds));
    }
    let (mut seconds, mut number, mut last) = (0u64, String::new(), None);
    for c in text.chars() {
        if c.is_ascii_digit() {
            number.push(c);
            continue;
        }
        let unit = match c {
            's' => 1,
            'm' => 60,
            'h' => 3600,
            'j' | 'd' => 86_400,
            _ => return None,
        };
        let value: u64 = number.parse().ok()?;
        number.clear();
        seconds = seconds.checked_add(value.checked_mul(unit)?)?;
        last = Some(unit);
    }
    if !number.is_empty() {
        // « 1h30 » : les minutes après les heures.
        let value: u64 = number.parse().ok()?;
        match last {
            Some(3600) => seconds = seconds.checked_add(value.checked_mul(60)?)?,
            _ => return None,
        }
    }
    last.map(|_| json!(seconds))
}

/// Réglages du moteur (`settings.get`) ; avec une valeur, change d'abord le réglage
/// (`settings.set`).
pub async fn config(rpc: &mut Rpc, key: Option<&str>, value: Option<&str>) -> Result<()> {
    let settings = match (key, value) {
        (Some(k), Some(v)) => {
            let mut values = serde_json::Map::new();
            let typed = if k == SEED_LIMIT {
                seed_limit_value(v).with_context(|| {
                    format!("{k} : durée attendue (secondes, 90m, 6h, 3j, 1h30) ou none")
                })?
            } else {
                setting_value(v)
            };
            values.insert(k.to_owned(), typed);
            rpc.call("settings.set", json!({"values": values})).await?
        }
        _ => rpc.call("settings.get", json!({})).await?,
    };
    let values = settings["values"].as_object().cloned().unwrap_or_default();
    let shown = |k: &str, v: &Value| match v {
        Value::Null => "aucun".to_owned(),
        Value::String(s) => s.clone(),
        // Durée de partage (F-20) : les secondes, et leur durée lisible.
        Value::Number(n) if k == SEED_LIMIT => match n.as_u64() {
            Some(0) => "0 (pas de partage)".to_owned(),
            Some(s) => format!("{s} ({})", display::span(s)),
            None => n.to_string(),
        },
        other => other.to_string(),
    };
    match key {
        Some(k) => {
            let v = values
                .get(k)
                .with_context(|| format!("réglage inconnu : {k}"))?;
            println!("{k} = {}", shown(k, v));
        }
        None => {
            for (k, v) in &values {
                println!("{k:<28} {}", shown(k, v));
            }
        }
    }
    Ok(())
}

/// Crée un jeton de l'interface distante (SPEC §7.19) et l'affiche, une seule fois.
pub async fn token_create(rpc: &mut Rpc, name: &str, scope: &str) -> Result<()> {
    let created = rpc
        .call("token.create", json!({"name": name, "scope": scope}))
        .await?;
    println!(
        "Jeton « {} » créé (portée {}, identifiant {}).",
        created["name"].as_str().unwrap_or(name),
        created["scope"].as_str().unwrap_or(scope),
        created["id"].as_str().unwrap_or_default()
    );
    println!("{}", created["token"].as_str().unwrap_or_default());
    println!(
        "Il ne sera plus jamais montré : le garder en lieu sûr. `auro token revoke` le retire."
    );
    Ok(())
}

/// Les jetons, sans leur valeur.
pub async fn tokens(rpc: &mut Rpc) -> Result<()> {
    let list = rpc.call("token.list", json!({})).await?;
    let items = list["tokens"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        println!("Aucun jeton.");
        return Ok(());
    }
    println!(
        "{:<36}  {:<8}  {:<16}  {:<16}  nom",
        "identifiant", "portée", "créé", "dernier usage"
    );
    for t in items {
        println!(
            "{:<36}  {:<8}  {:<16}  {:<16}  {}",
            t["id"].as_str().unwrap_or_default(),
            t["scope"].as_str().unwrap_or_default(),
            local_time(t["createdAt"].as_i64()),
            local_time(t["lastUsedAt"].as_i64()),
            t["name"].as_str().unwrap_or_default()
        );
    }
    Ok(())
}

/// Révoque un jeton, désigné par son identifiant ou par son nom s'il est seul à le porter.
pub async fn token_revoke(rpc: &mut Rpc, which: &str) -> Result<()> {
    let list = rpc.call("token.list", json!({})).await?;
    let items = list["tokens"].as_array().cloned().unwrap_or_default();
    let by_id: Vec<&Value> = items.iter().filter(|t| t["id"] == which).collect();
    let by_name: Vec<&Value> = items.iter().filter(|t| t["name"] == which).collect();
    let token = match (by_id.as_slice(), by_name.as_slice()) {
        ([one], _) | ([], [one]) => *one,
        ([], []) => bail!("aucun jeton {which}"),
        _ => bail!("plusieurs jetons s'appellent « {which} » : donner l'identifiant"),
    };
    rpc.call("token.revoke", json!({"tokenId": token["id"]}))
        .await?;
    println!(
        "Jeton « {} » révoqué : ses sessions et ses connexions sont fermées.",
        token["name"].as_str().unwrap_or(which)
    );
    Ok(())
}

/// État de l'interface distante (SPEC §7.19) : réglages et écoute.
pub async fn remote_status(rpc: &mut Rpc) -> Result<()> {
    let state = rpc.call("remote.status", json!({})).await?;
    let values = rpc.call("settings.get", json!({})).await?["values"].clone();
    let listen = values["remote.listen"].as_str().unwrap_or_default();
    let texts = |v: &Value| -> Vec<String> {
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    match (
        state["enabled"].as_bool().unwrap_or(false),
        state["listening"].as_bool().unwrap_or(false),
    ) {
        (false, _) => println!("Interface distante : coupée (écoute prévue sur {listen})."),
        (true, true) => {
            println!("Interface distante : ouverte sur {listen}. Adresses de la page :");
            for url in texts(&state["urls"]) {
                println!("  {url}");
            }
        }
        (true, false) => println!(
            "Interface distante : activée mais fermée ({}).",
            state["error"].as_str().unwrap_or("pas encore ouverte")
        ),
    }
    let cert = &state["certificate"];
    if let Some(fingerprint) = cert["fingerprint"].as_str() {
        let origin = if cert["generated"].as_bool().unwrap_or(false) {
            "fabriqué par le moteur (auto-signé ; le navigateur demande confirmation)"
        } else {
            "fourni"
        };
        println!(
            "Certificat {origin}, valable jusqu'au {}.",
            local_time(cert["expiresAt"].as_i64())
        );
        println!("Empreinte SHA-256, à comparer dans le navigateur :\n  {fingerprint}");
        println!("Noms : {}", texts(&cert["names"]).join(", "));
    } else if state["tls"].as_bool().unwrap_or(false) {
        println!("En TLS (hors de la boucle locale).");
    }
    let hosts = texts(&values["remote.hosts"]);
    if !hosts.is_empty() {
        println!("Noms ajoutés : {}", hosts.join(", "));
    }
    if let (Some(c), Some(k)) = (
        values["remote.tlsCert"].as_str(),
        values["remote.tlsKey"].as_str(),
    ) {
        println!("Certificat fourni : {c} (clé : {k})");
    }
    let private = values["remote.allowPrivate"].as_bool().unwrap_or(false);
    println!(
        "Réseau interne pour les jetons : {}.",
        if private { "permis" } else { "refusé" }
    );
    Ok(())
}

/// Fichier de réglages lu au plus (64 Mio ; le moteur en prend 16 en JSON compact).
const SETTINGS_FILE_MAX: u64 = 64 << 20;

/// `auro settings export` (SPEC §7.27) : le document du moteur dans un fichier neuf (jamais
/// écrasé), ou sur la sortie standard avec `-`.
pub async fn settings_export(
    rpc: &mut Rpc,
    output: Option<&Path>,
    groups: &[String],
) -> Result<()> {
    let mut params = json!({});
    if !groups.is_empty() {
        params["groups"] = json!(groups);
    }
    let document = rpc.call("settings.export", params).await?["document"].take();
    let text = serde_json::to_string_pretty(&document)? + "\n";
    if output == Some(Path::new("-")) {
        print!("{text}");
        return Ok(());
    }
    let path = match output {
        Some(path) => path.to_owned(),
        None => {
            let date = local_time(document["exportedAt"].as_i64());
            let day = date.split(' ').next().unwrap_or("reglages");
            std::path::PathBuf::from(format!("aurodownloader-reglages-{day}.json"))
        }
    };
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    // Adresses des notifications et de la bibliothèque : lisible par l'utilisateur seul.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = match options.open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            bail!("{} existe déjà : choisir un autre nom (-o)", path.display())
        }
        Err(e) => return Err(e).with_context(|| format!("écriture de {}", path.display())),
    };
    std::io::Write::write_all(&mut file, text.as_bytes())
        .and_then(|()| file.sync_all())
        .with_context(|| format!("écriture de {}", path.display()))?;
    println!(
        "Réglages exportés dans {} ({}). Aucun mot de passe, jeton ni clé n'y est : ils \
         seront à saisir de nouveau après un import.",
        path.display(),
        size(text.len() as u64)
    );
    Ok(())
}

/// Un élément de l'import, en clair.
fn import_kind(kind: &str) -> &'static str {
    match kind {
        "setting" => "réglage",
        "proxy" => "proxy",
        "scan" => "antivirus",
        "schedule" => "plage horaire",
        "queue" => "file",
        "rule" => "règle",
        "project" => "projet",
        "notify" => "notification",
        "login" => "identifiants",
        "hostKey" => "clé SSH",
        "entry" => "bibliothèque",
        _ => "élément",
    }
}

/// Raison d'un élément écarté, ou avertissement, en clair.
fn import_note(code: &str) -> String {
    match code {
        "INVALID" => "valeur refusée".into(),
        "NOT_IMPORTED" => "jamais importé".into(),
        "UNKNOWN_SETTING" => "réglage inconnu de cette version".into(),
        "DIR_MISSING" => "dossier absent de cette machine".into(),
        "PATH_OTHER_SYSTEM" => "chemin d'un autre système".into(),
        "PATH_MISSING" => "chemin absent de cette machine".into(),
        "PASSWORD_NEEDED" => "mot de passe à saisir".into(),
        "TOKEN_NEEDED" => "jeton à saisir".into(),
        "KEY_DIFFERENT" => "une autre clé est déjà acceptée pour ce serveur".into(),
        "NOTE_KEPT" => "note de cette machine gardée".into(),
        "KEEP_DAYS_SHORTER" => {
            "conservation plus courte qu'ici : à régler à la main (la bibliothèque serait abrégée)"
                .into()
        }
        "PLAIN_NOT_IMPORTED" => "envoi en clair non importé".into(),
        "COMMAND_DISABLED" => "commande de fin désactivée, à revoir".into(),
        "TRASH_DISABLED" => "mise à la corbeille non importée, à cocher à la main".into(),
        "AGE_NOT_IMPORTED" => "rangement selon l'âge non importé, à régler à la main".into(),
        "ANTIVIRUS_DISABLED" => "analyse de chaque fichier désactivée, à revoir".into(),
        "END_ACTION_DISABLED" => "désactivée (veille ou extinction), à revoir".into(),
        "NOTIFY_DISABLED" => "désactivée, à revoir avant de l'activer".into(),
        "PAUSED" => "en pause (auro project resume)".into(),
        "QUEUE_MISSING" => "file absente : file principale".into(),
        "SCHEDULE_MISSING" => "plage absente : sans plage".into(),
        other => other.to_owned(),
    }
}

/// Une valeur de réglage en clair : un texte sans guillemets, « aucun » pour `null`.
fn plain(value: &Value) -> String {
    match value {
        Value::Null => "aucun".to_owned(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Une ligne de l'aperçu ou du résultat ; `None` pour un élément identique.
fn import_line(item: &Value) -> Option<String> {
    let kind = import_kind(item["kind"].as_str().unwrap_or(""));
    let name = item["name"].as_str().filter(|n| !n.is_empty());
    let name = name.unwrap_or("(sans nom)");
    let label = match item["kind"].as_str() {
        Some("setting" | "proxy" | "scan") if kind == name => kind.to_owned(),
        Some("setting") => format!("{kind} {name}"),
        _ => format!("{kind} « {name} »"),
    };
    let mut notes: Vec<String> = item["warnings"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(import_note)
        .collect();
    let mut line = match item["action"].as_str() {
        Some("add") => format!("  + {label}"),
        Some("replace") => {
            let changes = item["changes"].as_array().cloned().unwrap_or_default();
            if item["kind"] == "setting" {
                let c = &changes[0];
                format!("  ~ {label} : {} → {}", plain(&c["from"]), plain(&c["to"]))
            } else {
                let fields: Vec<&str> =
                    changes.iter().filter_map(|c| c["field"].as_str()).collect();
                format!("  ~ {label} ({})", fields.join(", "))
            }
        }
        Some("skip") => {
            let mut why = import_note(item["reason"].as_str().unwrap_or(""));
            if let Some(detail) = item["detail"].as_str() {
                why.push_str(&format!(" : {detail}"));
            }
            notes.clear();
            format!("  - {label} écarté : {why}")
        }
        Some("failed") => format!(
            "  ! {label} refusé : {}",
            item["detail"].as_str().unwrap_or("")
        ),
        _ => return None,
    };
    if !notes.is_empty() {
        line.push_str(&format!(" ; {}", notes.join(" ; ")));
    }
    // Programme et arguments montrés, à revoir avant de les activer (SPEC §7.27).
    let command = match item["kind"].as_str() {
        Some("rule") => item["value"]["actions"]["command"].clone(),
        Some("scan") if item["value"]["antivirus"] == "custom" => item["value"].clone(),
        _ => Value::Null,
    };
    if let Some(program) = command["program"].as_str()
        && item["action"] != "skip"
    {
        let args: Vec<&str> = command["args"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        line.push_str(&format!("\n      programme : {program} {}", args.join(" ")));
    }
    // Les valeurs, et pas seulement les noms des champs (audit de la phase 9, P2).
    for detail in import_details(item) {
        line.push_str(&format!("\n      {detail}"));
    }
    Some(line)
}

/// Libellé d'un champ de l'aperçu, comme `IMPORT_FIELD_LABELS` de `ui/src/model.js`.
fn import_field_label(field: &str) -> &str {
    match field {
        "url" => "adresse",
        "mode" => "mode",
        "exceptions" => "exceptions",
        "username" => "utilisateur",
        "kind" => "service",
        "enabled" => "active",
        "pageUrl" => "page",
        "destDir" => "dossier",
        "match.categories" => "types",
        "match.extensions" => "extensions",
        "match.domains" => "sites",
        "actions.folder" => "dossier",
        "actions.rename" => "nom",
        "actions.extract" => "extraire l'archive",
        "allowPlain" => "envoi en clair",
        "keyPath" => "clé",
        other => other,
    }
}

/// Changements feuille par feuille : un objet remplacé (`actions`, `match`) se déplie, sauf
/// l'extraction, montrée d'un bloc ([`extract_value`]).
fn leaf_changes(field: &str, from: &Value, to: &Value, out: &mut Vec<(String, Value, Value)>) {
    if field != "actions.extract" && (from.is_object() || to.is_object()) {
        let empty = serde_json::Map::new();
        let a = from.as_object().unwrap_or(&empty);
        let b = to.as_object().unwrap_or(&empty);
        let mut keys: Vec<&String> = a.keys().collect();
        keys.extend(b.keys().filter(|k| !a.contains_key(*k)));
        for key in keys {
            leaf_changes(
                &format!("{field}.{key}"),
                a.get(key).unwrap_or(&Value::Null),
                b.get(key).unwrap_or(&Value::Null),
                out,
            );
        }
    } else if from != to {
        out.push((field.to_owned(), from.clone(), to.clone()));
    }
}

/// Une valeur d'un détail en clair : une liste jointe par des virgules, « aucun » si vide.
fn detail_value(value: &Value) -> String {
    match value {
        Value::Array(list) if list.is_empty() => "aucun".to_owned(),
        Value::Array(list) => list.iter().map(plain).collect::<Vec<_>>().join(", "),
        other => plain(other),
    }
}

/// L'action d'extraction d'une règle en clair (audit de la phase 10, Q3).
fn extract_value(value: &Value) -> String {
    match value["trash"].as_bool() {
        Some(true) => "oui, puis la mettre à la corbeille",
        _ if value.is_object() => "oui",
        _ => "non",
    }
    .to_owned()
}

/// La valeur du champ `field` en clair.
fn field_value(field: &str, value: &Value) -> String {
    if field == "actions.extract" {
        extract_value(value)
    } else {
        detail_value(value)
    }
}

/// Valeurs d'un élément de l'aperçu, comme `importDetails` de `ui/src/model.js` : chaque
/// champ remplacé (déplié), ancienne → nouvelle valeur ; pour un ajout, ce qui agit sur la
/// machine. Rien pour un réglage simple, un élément écarté ou refusé ; la commande à part.
fn import_details(item: &Value) -> Vec<String> {
    let kind = item["kind"].as_str().unwrap_or("");
    let mut lines = Vec::new();
    match item["action"].as_str() {
        Some("replace") if kind != "setting" => {
            let mut leaves = Vec::new();
            for c in item["changes"].as_array().into_iter().flatten() {
                leaf_changes(
                    c["field"].as_str().unwrap_or(""),
                    &c["from"],
                    &c["to"],
                    &mut leaves,
                );
            }
            for (field, from, to) in leaves {
                if field.starts_with("actions.command") {
                    continue;
                }
                lines.push(format!(
                    "{} : {} → {}",
                    import_field_label(&field),
                    field_value(&field, &from),
                    field_value(&field, &to)
                ));
            }
        }
        Some("add") => {
            let fields: &[&str] = match kind {
                "proxy" => &["mode", "url", "exceptions", "username"],
                "rule" => &[
                    "match.categories",
                    "match.extensions",
                    "match.domains",
                    "match.nameRegex",
                    "match.urlRegex",
                    "actions.folder",
                    "actions.rename",
                    "actions.extract",
                ],
                "project" => &["pageUrl", "destDir"],
                "notify" => &["kind", "url"],
                _ => &[],
            };
            for field in fields {
                let value = field
                    .split('.')
                    .fold(&item["value"], |v, key| v.get(key).unwrap_or(&Value::Null));
                let empty = value.is_null()
                    || value.as_str() == Some("")
                    || value.as_array().is_some_and(Vec::is_empty);
                if !empty {
                    lines.push(format!(
                        "{} : {}",
                        import_field_label(field),
                        field_value(field, value)
                    ));
                }
            }
        }
        _ => {}
    }
    lines
}

/// Un secret à saisir, et la commande qui le fait.
fn to_enter_line(entry: &Value) -> String {
    match entry["kind"].as_str() {
        Some("proxyPassword") => {
            "  mot de passe du proxy : auro proxy manual <adresse> -u <nom>".into()
        }
        Some("virustotalKey") => "  clé VirusTotal : auro scan key".into(),
        Some("notifyToken") => format!(
            "  jeton de la notification « {} » : auro notify (puis l'activer)",
            entry["name"].as_str().unwrap_or("")
        ),
        Some("login") => {
            let mut command = format!(
                "auro login set {} -u {}",
                entry["site"].as_str().unwrap_or(""),
                entry["username"].as_str().unwrap_or("")
            );
            if let Some(key) = entry["keyPath"].as_str() {
                command.push_str(&format!(" --key {key}"));
            }
            format!(
                "  identifiants de {} : {command}",
                entry["site"].as_str().unwrap_or("")
            )
        }
        _ => format!("  {entry}"),
    }
}

/// Lignes d'un aperçu ou d'un résultat.
fn print_import(result: &Value) {
    let items = result["items"].as_array().cloned().unwrap_or_default();
    let mut same = 0;
    for item in &items {
        match import_line(item) {
            Some(line) => println!("{line}"),
            None => same += 1,
        }
    }
    if same > 0 {
        println!("  = {same} élément(s) identique(s), laissé(s) tels quels");
    }
    if let Some(ignored) = result["ignored"].as_u64().filter(|n| *n > 0) {
        println!(
            "  {ignored} entrée(s) de la bibliothèque absente(s) de cette machine, ignorée(s)"
        );
    }
}

/// `auro settings import` (SPEC §7.27) : l'aperçu ; avec `yes`, l'import.
pub async fn settings_import(
    rpc: &mut Rpc,
    file: &Path,
    groups: &[String],
    yes: bool,
) -> Result<()> {
    let arg = file.display().to_string();
    let bytes = read_chosen(file, &arg, SETTINGS_FILE_MAX, "fichier de réglages")?;
    let document: Value =
        serde_json::from_slice(&bytes).with_context(|| format!("{arg} : JSON illisible"))?;
    let mut params = json!({"document": document, "apply": false});
    if !groups.is_empty() {
        params["groups"] = json!(groups);
    }
    let mut result = rpc.call("settings.import", params.clone()).await?;
    let writes = result["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| matches!(i["action"].as_str(), Some("add" | "replace")))
        .count();
    if writes == 0 {
        print_import(&result);
        println!("Rien à importer.");
    } else if !yes {
        println!("Aperçu de l'import (rien n'est encore écrit ; rien ne sera supprimé) :");
        print_import(&result);
        println!("Rien n'est importé : relancer avec --yes pour importer ces {writes} élément(s).");
    } else {
        params["apply"] = json!(true);
        let done = rpc.call("settings.import", params).await?;
        println!("Import (rien n'est supprimé) :");
        print_import(&done);
        let failed = done["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| i["action"] == "failed")
            .count();
        if failed > 0 {
            println!("{failed} élément(s) refusé(s) par le moteur, les autres importés.");
        } else {
            println!("Réglages importés.");
        }
        result = done;
    }
    let to_enter = result["toEnter"].as_array().cloned().unwrap_or_default();
    if !to_enter.is_empty() {
        println!("À saisir (jamais dans le fichier) :");
        for entry in &to_enter {
            println!("{}", to_enter_line(entry));
        }
    }
    Ok(())
}

/// Une date du moteur (millisecondes Unix) à l'heure locale, `AAAA-MM-JJ HH:MM`.
fn local_time(ms: Option<i64>) -> String {
    let Some(ms) = ms else {
        return "jamais".to_owned();
    };
    rusqlite::Connection::open_in_memory()
        .and_then(|clock| {
            clock.query_row(
                "SELECT strftime('%Y-%m-%d %H:%M', ?1 / 1000, 'unixepoch', 'localtime')",
                [ms],
                |r| r.get(0),
            )
        })
        .unwrap_or_default()
}

/// Ce que `remote_set` change, en plus de l'activation.
#[derive(Debug, Default)]
pub struct RemoteChange<'a> {
    pub enabled: Option<bool>,
    pub listen: Option<&'a str>,
    pub allow_private: Option<bool>,
    /// Noms ajoutés (`remote.hosts`) ; vide : aucun.
    pub hosts: Option<Vec<String>>,
    /// Certificat et clé fournis (chemins), ou `Some(None)` pour celui du moteur.
    pub tls_files: Option<Option<(String, String)>>,
}

/// Change les réglages de l'interface distante, puis attend que l'écoute les suive.
pub async fn remote_set(rpc: &mut Rpc, change: RemoteChange<'_>) -> Result<()> {
    let mut values = serde_json::Map::new();
    if let Some(listen) = change.listen {
        values.insert("remote.listen".into(), json!(listen));
    }
    if let Some(on) = change.allow_private {
        values.insert("remote.allowPrivate".into(), json!(on));
    }
    if let Some(hosts) = &change.hosts {
        values.insert("remote.hosts".into(), json!(hosts));
    }
    if let Some(files) = change.tls_files {
        // Chemins absolus : le moteur ne tourne pas forcément dans ce dossier.
        let (cert, key) = match files {
            Some((cert, key)) => (
                json!(std::path::absolute(cert)?.to_string_lossy()),
                json!(std::path::absolute(key)?.to_string_lossy()),
            ),
            None => (Value::Null, Value::Null),
        };
        values.insert("remote.tlsCert".into(), cert);
        values.insert("remote.tlsKey".into(), key);
    }
    if let Some(on) = change.enabled {
        values.insert("remote.enabled".into(), json!(on));
    }
    rpc.call("settings.set", json!({"values": values})).await?;
    // L'écoute suit les réglages dans le moteur, un instant après : attendre qu'elle
    // corresponde à ceux qui sont enregistrés.
    let values = rpc.call("settings.get", json!({})).await?["values"].clone();
    let wanted = values["remote.enabled"].as_bool().unwrap_or(false);
    for _ in 0..50 {
        let state = rpc.call("remote.status", json!({})).await?;
        let listening = state["listening"].as_bool().unwrap_or(false);
        let applied = state["enabled"].as_bool() == Some(wanted)
            && state["listen"] == values["remote.listen"]
            && state["hosts"] == values["remote.hosts"]
            && state["tlsCert"] == values["remote.tlsCert"];
        let settled = if wanted {
            listening || state["error"].is_string()
        } else {
            !listening
        };
        if applied && settled {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    remote_status(rpc).await
}

// ---------- Plugins d'hébergeurs (F-41, SPEC §7.20) ----------

/// Domaines d'une liste JSON, séparés par des virgules.
fn domain_list(v: &Value) -> String {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default()
}

/// Montre un plugin à installer (manifeste, permissions, empreinte) ; l'installe avec
/// `yes`, l'accord de l'utilisateur donné sur ce qu'il vient de voir.
pub async fn plugin_install(rpc: &mut Rpc, file: &Path, yes: bool) -> Result<()> {
    use base64::Engine as _;
    let size = std::fs::metadata(file)
        .with_context(|| format!("{} illisible", file.display()))?
        .len();
    if size > 8 << 20 {
        bail!("fichier de plugin de 8 Mio au plus");
    }
    let bytes = std::fs::read(file).with_context(|| format!("{} illisible", file.display()))?;
    let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let shown = rpc.call("plugin.inspect", json!({ "data": data })).await?;
    let id = shown["pluginId"].as_str().unwrap_or_default();
    println!(
        "Plugin « {} » {} ({id})",
        shown["name"].as_str().unwrap_or_default(),
        shown["version"].as_str().unwrap_or_default()
    );
    if let Some(author) = shown["author"].as_str() {
        println!("Auteur : {author}");
    }
    if let Some(description) = shown["description"].as_str() {
        println!("{description}");
    }
    println!("Pages prises en charge : {}", domain_list(&shown["sites"]));
    println!(
        "Domaines qu'il peut faire demander : {}",
        domain_list(&shown["fetch"])
    );
    println!(
        "Empreinte SHA-256 : {}",
        shown["digest"].as_str().unwrap_or_default()
    );
    // Nouvelle version d'un plugin installé : ce qu'elle demande de plus.
    let installed = rpc.call("plugin.list", json!({})).await?;
    if let Some(old) = installed["plugins"]
        .as_array()
        .and_then(|list| list.iter().find(|p| p["pluginId"] == id))
    {
        let had = |key: &str, d: &str| {
            old[key]
                .as_array()
                .is_some_and(|list| list.iter().any(|x| x == d))
        };
        let added: Vec<String> = ["sites", "fetch"]
            .iter()
            .flat_map(|key| {
                shown[*key]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|d| !had(key, d))
                    .map(|d| d.to_owned())
                    .collect::<Vec<_>>()
            })
            .collect();
        println!(
            "Remplace la version {} installée.{}",
            old["version"].as_str().unwrap_or_default(),
            if added.is_empty() {
                String::new()
            } else {
                format!(" Domaines nouveaux : {}", added.join(", "))
            }
        );
    }
    if !yes {
        println!("Rien n'est installé : relancer avec --yes pour accepter ces permissions.");
        return Ok(());
    }
    let row = rpc
        .call(
            "plugin.install",
            json!({"data": data, "digest": shown["digest"]}),
        )
        .await?;
    println!(
        "Installé et activé : {}.",
        row["name"].as_str().unwrap_or(id)
    );
    Ok(())
}

/// Les plugins installés.
pub async fn plugins(rpc: &mut Rpc) -> Result<()> {
    let list = rpc.call("plugin.list", json!({})).await?;
    let items = list["plugins"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        println!("Aucun plugin.");
        return Ok(());
    }
    for p in items {
        println!(
            "{} {} ({}){} — pages : {} ; demandes : {}",
            p["name"].as_str().unwrap_or_default(),
            p["version"].as_str().unwrap_or_default(),
            p["pluginId"].as_str().unwrap_or_default(),
            if p["enabled"] == true {
                ""
            } else {
                ", désactivé"
            },
            domain_list(&p["sites"]),
            domain_list(&p["fetch"]),
        );
    }
    Ok(())
}

pub async fn plugin_remove(rpc: &mut Rpc, id: &str) -> Result<()> {
    rpc.call("plugin.remove", json!({ "pluginId": id })).await?;
    println!("Plugin {id} retiré, avec son fichier.");
    Ok(())
}

pub async fn plugin_enable(rpc: &mut Rpc, id: &str, enabled: bool) -> Result<()> {
    rpc.call("plugin.enable", json!({"pluginId": id, "enabled": enabled}))
        .await?;
    println!(
        "Plugin {id} {}.",
        if enabled { "activé" } else { "désactivé" }
    );
    Ok(())
}

/// Lance le plugin d'une page et montre ses liens, numérotés pour `--select`.
async fn plugin_links(rpc: &mut Rpc, page: &str) -> Result<Value> {
    let found = rpc.call("plugin.resolve", json!({ "url": page })).await?;
    let links = found["links"].as_array().cloned().unwrap_or_default();
    println!(
        "{} : {} lien(s) par « {} »",
        page,
        links.len(),
        found["pluginName"].as_str().unwrap_or_default()
    );
    for (i, link) in links.iter().enumerate() {
        let size = link["size"]
            .as_u64()
            .map_or_else(String::new, |n| format!(" ({})", size(n)));
        println!(
            "  {i}. {}{size}  {}",
            link["name"].as_str().unwrap_or("(sans nom)"),
            link["url"].as_str().unwrap_or_default()
        );
    }
    Ok(found)
}

pub async fn plugin_resolve(rpc: &mut Rpc, page: &str) -> Result<()> {
    plugin_links(rpc, page).await.map(|_| ())
}

/// Ajoute des liens choisis (tous sinon) d'une page, par son plugin.
pub async fn plugin_add(
    rpc: &mut Rpc,
    page: &str,
    select: Option<&[u32]>,
    dir: &Path,
    paused: bool,
    force: bool,
) -> Result<()> {
    let found = plugin_links(rpc, page).await?;
    let count = found["links"].as_array().map_or(0, Vec::len);
    let picked: Vec<u64> = match select {
        Some(list) => list.iter().map(|&i| u64::from(i)).collect(),
        None => (0..count as u64).collect(),
    };
    if picked.is_empty() {
        bail!("aucun lien à ajouter");
    }
    let added = rpc
        .call(
            "plugin.add",
            json!({
                "resolutionId": found["resolutionId"],
                "links": picked,
                "destDir": dest_dir(dir)?,
                "startPaused": paused,
                // Déjà dans la bibliothèque (SPEC §7.29) : sautés, sauf --force.
                "checkDuplicate": !force,
            }),
        )
        .await?;
    for task in added["tasks"].as_array().into_iter().flatten() {
        println!(
            "Ajouté : lien {} → tâche {}",
            task["index"],
            task["taskId"].as_str().unwrap_or_default()
        );
    }
    let mut skipped = 0;
    for error in added["errors"].as_array().into_iter().flatten() {
        if let Some(entry) = already_of(error) {
            println!(
                "{}",
                already_line(&format!("lien {}", error["index"]), entry)
            );
            skipped += 1;
            continue;
        }
        println!(
            "Refusé : lien {} : {}",
            error["index"],
            error["message"].as_str().unwrap_or_default()
        );
    }
    skipped_hint(skipped);
    Ok(())
}

/// `auro extract <id>` : extraction par le moteur (SPEC §7.28), suivie jusqu'à sa fin ;
/// Ctrl-C l'annule. Avec `trash` (lot 3), l'archive va ensuite à la corbeille : le
/// résultat est attendu, puis dit.
pub async fn extract(
    rpc: &mut Rpc,
    id: &str,
    file: Option<u32>,
    history: bool,
    yes: bool,
    password: PasswordMode,
    trash: bool,
) -> Result<()> {
    let mut source = if history {
        if file.is_some() {
            bail!("--file : seulement avec l'identifiant d'une tâche");
        }
        json!({"historyId": id})
    } else {
        json!({"taskId": id})
    };
    if let Some(index) = file {
        source["fileIndex"] = json!(index);
    }
    // La liste d'abord (SPEC §7.28, lot 2) : des fichiers chiffrés, ou une liste chiffrée,
    // font demander le mot de passe. Une liste illisible : `extract.start` dira pourquoi.
    let mut listed = source.clone();
    listed["limit"] = json!(1);
    let protected = match rpc.call("archive.list", listed).await {
        Ok(l) => l["listEncrypted"] == true || l["alerts"]["encrypted"].as_u64().unwrap_or(0) > 0,
        Err(_) => false,
    };
    let mut params = source;
    if yes {
        params["confirm"] = json!(true);
    }
    if trash {
        params["trash"] = json!(true);
    }
    // Abonné avant le départ : aucune annonce perdue.
    rpc.call("events.subscribe", json!({"topics": ["tasks"]}))
        .await?;
    let mut attempt = 1;
    let started = loop {
        let given = match protected {
            true => password.next(attempt)?,
            false => None,
        };
        let mut params = params.clone();
        if let Some(text) = &given {
            params["password"] = json!(text.as_str());
        }
        match rpc.call("extract.start", params).await {
            Ok(started) => break started,
            Err(e) if given.is_some() && refused_as(&e, "EXTRACT_BAD_PASSWORD") => attempt += 1,
            Err(e) => return Err(extract_hint(e)),
        }
    };
    let extract_id = started["extractId"].as_str().unwrap_or_default().to_owned();
    let mut status = Status::new();
    let mut last = started;
    let mut canceling = false;
    loop {
        status.show(&[extract_line(&last)]);
        if is_final_extraction(&last) {
            break;
        }
        let event = tokio::select! {
            n = rpc.notification() => Some(n?),
            _ = tokio::signal::ctrl_c() => None,
        };
        let Some((method, params)) = event else {
            if canceling {
                status.finish();
                bail!("suivi arrêté ; l'annulation est en cours (auro extract --list)");
            }
            canceling = true;
            eprintln!("\nAnnulation… (Ctrl-C de nouveau pour quitter sans attendre)");
            rpc.call("extract.cancel", json!({"extractId": extract_id}))
                .await?;
            continue;
        };
        match method.as_str() {
            "extract.updated" if params["extraction"]["extractId"] == extract_id.as_str() => {
                last = params["extraction"].clone();
            }
            // Annonces perdues : l'état relu.
            "engine.warning" if params["code"] == "EVENTS_LOST" => {
                if let Some(found) = find_extraction(rpc, &extract_id, &last).await? {
                    last = found;
                }
            }
            _ => {}
        }
    }
    status.finish();
    match last["state"].as_str().unwrap_or_default() {
        "done" => {
            println!("Extrait : {}", last["path"].as_str().unwrap_or_default());
            print!("{}", extract_report_text(&last["report"]));
            if trash {
                let report = trash_outcome(rpc, &extract_id, last).await?;
                println!("{}", trash_text(&report));
            }
            Ok(())
        }
        "canceled" => bail!("extraction annulée"),
        "interrupted" => bail!("extraction interrompue par l'arrêt du moteur : à relancer"),
        _ => {
            let error = &last["error"];
            let code = error["code"].as_str().unwrap_or("INTERNAL_ERROR");
            let code = match error["cause"].as_str() {
                Some(cause) => format!("{code} : {cause}"),
                None => code.to_owned(),
            };
            bail!(
                "{} [{code}]",
                error["message"].as_str().unwrap_or("extraction en échec")
            )
        }
    }
}

/// Le bilan d'une extraction finie, une fois la corbeille passée (`report.trashed` ou
/// `trashError`) ; deux minutes au plus : la corbeille du système peut être lente.
async fn trash_outcome(rpc: &mut Rpc, id: &str, mut last: Value) -> Result<Value> {
    let noted =
        |e: &Value| !e["report"]["trashed"].is_null() || !e["report"]["trashError"].is_null();
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(120);
    while !noted(&last) {
        let event = tokio::select! {
            n = rpc.notification() => Some(n?),
            _ = tokio::time::sleep_until(deadline) => None,
        };
        let Some((method, params)) = event else {
            break;
        };
        match method.as_str() {
            "extract.updated" if params["extraction"]["extractId"] == id => {
                last = params["extraction"].clone();
            }
            "engine.warning" if params["code"] == "EVENTS_LOST" => {
                if let Some(found) = find_extraction(rpc, id, &last).await? {
                    last = found;
                }
            }
            _ => {}
        }
    }
    Ok(last["report"].clone())
}

/// Ce qu'est devenue l'archive après son extraction (`trash`).
fn trash_text(report: &Value) -> String {
    if report["trashed"] == true {
        "Archive mise à la corbeille.".to_owned()
    } else if let Some(error) = report["trashError"].as_str() {
        format!("Archive gardée : {error}")
    } else {
        "Archive : mise à la corbeille sans réponse du moteur en deux minutes".to_owned()
    }
}

/// `auro extract --list` : extractions en attente et en cours.
pub async fn extract_list(rpc: &mut Rpc) -> Result<()> {
    let reply = rpc.call("extract.list", json!({})).await?;
    let items = reply["items"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        println!("Aucune extraction en cours.");
    }
    for item in &items {
        println!(
            "{}  {}  {}",
            item["extractId"].as_str().unwrap_or_default(),
            extract_line(item),
            item["archive"].as_str().unwrap_or_default()
        );
    }
    Ok(())
}

/// `auro extract --cancel <id>` : annule une extraction.
pub async fn extract_cancel(rpc: &mut Rpc, id: &str) -> Result<()> {
    rpc.call("extract.cancel", json!({"extractId": id})).await?;
    println!("Annulation demandée.");
    Ok(())
}

fn is_final_extraction(e: &Value) -> bool {
    !matches!(
        e["state"].as_str().unwrap_or_default(),
        "queued" | "running" | "committing"
    )
}

/// L'extraction relue après des annonces perdues : en cours, ou finie (`task.get`).
async fn find_extraction(rpc: &mut Rpc, id: &str, last: &Value) -> Result<Option<Value>> {
    let listed = rpc.call("extract.list", json!({})).await?;
    if let Some(found) = listed["items"]
        .as_array()
        .and_then(|items| items.iter().find(|e| e["extractId"] == id))
    {
        return Ok(Some(found.clone()));
    }
    let Some(task) = last["taskId"].as_str() else {
        return Ok(None);
    };
    let task = rpc.call("task.get", json!({"taskId": task})).await?;
    Ok((task["extract"]["extractId"] == id).then(|| task["extract"].clone()))
}

/// Une ligne d'état d'une extraction.
fn extract_line(e: &Value) -> String {
    let done = e["doneBytes"].as_u64().unwrap_or_default();
    let written = match e["totalBytes"].as_u64() {
        Some(total) => format!("{} / {}", size(done), size(total)),
        None => size(done),
    };
    match e["state"].as_str().unwrap_or_default() {
        "queued" => "Extraction en attente".to_owned(),
        "running" => format!("Extraction : {written}"),
        "committing" => "Extraction : renommage".to_owned(),
        "done" => format!("Extraction finie : {written}"),
        "failed" => "Extraction en échec".to_owned(),
        "canceled" => "Extraction annulée".to_owned(),
        "interrupted" => "Extraction interrompue".to_owned(),
        other => format!("Extraction : {other}"),
    }
}

/// Bilan d'une extraction (`report`), en clair.
pub fn extract_report_text(r: &Value) -> String {
    let n = |k: &str| r[k].as_u64().unwrap_or_default();
    let mut out = format!(
        "{} fichier(s), {} dossier(s), {}\n",
        n("files"),
        n("dirs"),
        size(n("bytes"))
    );
    let notes = [
        (
            "skippedUnsafe",
            "chemin(s) dangereux ou lien(s) non écrit(s)",
        ),
        ("skippedEncrypted", "fichier(s) chiffré(s) sauté(s)"),
        (
            "skippedMethod",
            "fichier(s) d'une méthode de compression non prise en charge sauté(s)",
        ),
        ("renamed", "nom(s) changé(s) ou numéroté(s)"),
        (
            "executables",
            "programme(s) : à ne lancer que si vous faites confiance à l'archive",
        ),
    ];
    for (key, text) in notes {
        if n(key) > 0 {
            out.push_str(&format!("{} {text}\n", n(key)));
        }
    }
    out
}

/// Un refus d'`extract.start` dit quoi faire.
/// Archive protégée sans mot de passe donné.
pub const PASSWORD_NEEDED: &str = "archive protégée par mot de passe (tous ses fichiers, ou sa liste) : le taper dans un terminal, ou --password-stdin";

/// Erreur `code` du moteur.
fn refused_as(e: &anyhow::Error, code: &str) -> bool {
    e.downcast_ref::<EngineRefused>()
        .is_some_and(|r| r.code == code)
}

/// Le mot de passe d'une archive chiffrée (SPEC §7.28, lot 2) : demandé sans écho dans un
/// terminal (trois essais), lu une fois sur l'entrée standard (`--password-stdin`), ou
/// jamais (`--no-password` ; sans terminal) : les fichiers chiffrés sont alors sautés.
/// Jamais en argument : il resterait dans l'historique du shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordMode {
    Ask,
    Stdin,
    Without,
}

/// Essais d'un mot de passe tapé.
const PASSWORD_TRIES: u32 = 3;

impl PasswordMode {
    pub fn from_flags(stdin: bool, without: bool) -> Self {
        match (stdin, without) {
            (true, _) => PasswordMode::Stdin,
            (false, true) => PasswordMode::Without,
            (false, false) => PasswordMode::Ask,
        }
    }

    /// Le mot de passe de l'essai `attempt` (à partir de 1, les précédents faux) ; `None` :
    /// sans mot de passe, fichiers chiffrés sautés.
    pub fn next(self, attempt: u32) -> Result<Option<zeroize::Zeroizing<String>>> {
        use std::io::IsTerminal as _;
        match self {
            PasswordMode::Without => Ok(None),
            PasswordMode::Stdin if attempt > 1 => {
                bail!("mot de passe faux [EXTRACT_BAD_PASSWORD]")
            }
            PasswordMode::Stdin => {
                let text = zeroize::Zeroizing::new(display::read_line_stdin()?);
                if text.is_empty() {
                    bail!("--password-stdin : mot de passe vide");
                }
                Ok(Some(text))
            }
            PasswordMode::Ask if !std::io::stdin().is_terminal() => Ok(None),
            PasswordMode::Ask if attempt > PASSWORD_TRIES => {
                bail!("mot de passe faux, {PASSWORD_TRIES} essais [EXTRACT_BAD_PASSWORD]")
            }
            PasswordMode::Ask => {
                if attempt > 1 {
                    eprintln!("Mot de passe faux.");
                }
                let text = zeroize::Zeroizing::new(
                    rpassword::prompt_password(
                        "Mot de passe de l'archive (vide : fichiers chiffrés sautés) : ",
                    )
                    .context("lecture du mot de passe")?,
                );
                Ok((!text.is_empty()).then_some(text))
            }
        }
    }
}

fn extract_hint(e: anyhow::Error) -> anyhow::Error {
    match e.downcast_ref::<EngineRefused>() {
        Some(r) if r.code == "EXTRACT_PASSWORD_NEEDED" => {
            anyhow::anyhow!("{PASSWORD_NEEDED} [EXTRACT_PASSWORD_NEEDED]")
        }
        Some(r) if r.code == "EXTRACT_CONFIRM" => {
            let why = match r.data["bomb"].as_str() {
                Some("ratio") => "plus de 100 fois la taille de l'archive",
                Some("entryRatio") => "un fichier à plus de 1 000 fois sa taille compressée",
                _ => "plus grande que la place libre",
            };
            anyhow::anyhow!(
                "bombe de décompression signalée ({why}) : --yes pour extraire quand même [EXTRACT_CONFIRM]"
            )
        }
        _ => e,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fichiers contenus trouvés par la recherche (SPEC §7.37) : trois noms, puis le reste.
    #[test]
    fn inside_text_names_the_files_and_counts_the_others() {
        let text = |count: u64, names: &[&str]| {
            inside_text(&json!({"count": count, "names": names})).unwrap()
        };
        assert_eq!(text(1, &["docs/a.pdf"]), "contient : docs/a.pdf");
        assert_eq!(text(4, &["a", "b", "c"]), "contient : a, b, c et 1 autre");
        assert_eq!(text(9, &["a", "b", "c"]), "contient : a, b, c et 6 autres");
        assert_eq!(inside_text(&Value::Null), None);
    }

    /// `auro archive` : résumé, alertes, marques des entrées, coupe à 200 lignes.
    #[test]
    fn archive_text_shows_alerts_and_cuts_long_lists() {
        let entry = |path: &str, executable: bool| {
            json!({"path": path, "dir": false, "size": 2048, "packedSize": 100,
                   "modified": null, "encrypted": false, "link": false,
                   "executable": executable, "unsafePath": path.starts_with("..")})
        };
        let mut entries = vec![
            json!({"path": "docs", "dir": true, "size": null, "packedSize": null,
                   "modified": null, "encrypted": false, "link": false,
                   "executable": false, "unsafePath": false}),
            entry("setup.exe", true),
            entry("../dehors.txt", false),
        ];
        for i in 0..300 {
            entries.push(entry(&format!("f{i}.txt"), false));
        }
        let reply = json!({
            "format": "zip", "archiveSize": 4096, "entryCount": 303, "totalSize": 620_544,
            "entries": entries, "truncated": false, "listEncrypted": false,
            "multiVolume": true,
            "alerts": {"executables": 1, "unsafePaths": 1, "encrypted": 0, "bomb": "ratio"},
        });
        let text = archive_text(&reply, false);
        assert!(text.starts_with("Archive ZIP, 303 entrée(s), "), "{text}");
        assert!(
            text.contains("Attention : 1 programme(s) ou script(s), 1 chemin(s)"),
            "{text}"
        );
        assert!(text.contains("bombe de décompression possible"), "{text}");
        assert!(text.contains("plusieurs volumes"), "{text}");
        assert!(text.contains("docs/\n"), "{text}");
        assert!(text.contains("setup.exe [programme]"), "{text}");
        assert!(text.contains("../dehors.txt [chemin dangereux]"), "{text}");
        assert!(
            text.contains("… 200 entrées montrées sur 303 : --all pour toutes."),
            "{text}"
        );
        assert!(!archive_text(&reply, true).contains("--all"));
    }

    /// `auro stats` : total, mois (« avant »), types en français, « autres sites » et
    /// « sans site », vitesse inconnue en « — » ; rien qui corresponde.
    #[test]
    fn statistics_are_printed_as_aligned_tables() {
        let reply = json!({
            "total": {"count": 3, "bytes": 3072, "bytesPerSecond": 1024},
            "months": [
                {"month": "2026-12", "count": 2, "bytes": 2048, "bytesPerSecond": 1024},
                {"month": null, "count": 1, "bytes": 1024, "bytesPerSecond": null}
            ],
            "types": [{"type": "compressed", "count": 3, "bytes": 3072}],
            "sites": [
                {"host": "deb.debian.org", "count": 1, "bytes": 1024, "bytesPerSecond": 1024},
                {"host": null, "other": true, "count": 1, "bytes": 1024, "bytesPerSecond": null},
                {"host": null, "count": 1, "bytes": 1024, "bytesPerSecond": null}
            ]
        });
        let text = stats_text(&reply);
        assert!(text.starts_with("Total : 3 fichier(s), 3.0 Kio, vitesse moyenne 1.0 Kio/s\n"));
        assert!(
            text.contains("\n  2026-12       2     2.0 Kio     1.0 Kio/s\n"),
            "{text}"
        );
        assert!(
            text.contains("\n  avant         1     1.0 Kio             —\n"),
            "{text}"
        );
        assert!(
            text.contains("\n  archives       3     3.0 Kio\n"),
            "{text}"
        );
        assert!(
            text.contains("\n  autres sites         1     1.0 Kio             —\n"),
            "{text}"
        );
        assert!(
            text.contains("\n  sans site            1     1.0 Kio             —\n"),
            "{text}"
        );
        let none = json!({"total": {"count": 0, "bytes": 0, "bytesPerSecond": null},
                          "months": [], "types": [], "sites": []});
        assert_eq!(stats_text(&none), "Aucun fichier terminé ne correspond.\n");
    }

    fn crawl() -> crate::links::Crawl {
        crate::links::Crawl {
            depth: 2,
            max_pages: None,
            exclude: String::new(),
            same_folder: true,
            ignore_robots: false,
            tree: false,
        }
    }

    /// Durée de partage tapée (F-20) : secondes, unités, heures et minutes, none ; le reste
    /// est refusé.
    #[test]
    fn a_seed_limit_is_read_in_seconds_or_with_units() {
        for (text, seconds) in [
            ("3600", 3600),
            ("90m", 5400),
            ("6h", 21_600),
            ("3j", 259_200),
            ("7d", 604_800),
            ("1h30", 5400),
            ("45s", 45),
            ("0", 0),
        ] {
            assert_eq!(seed_limit_value(text), Some(json!(seconds)), "{text}");
        }
        assert_eq!(seed_limit_value("none"), Some(Value::Null));
        for bad in ["", "h", "6x", "1j30", "-1", "une heure"] {
            assert_eq!(seed_limit_value(bad), None, "{bad}");
        }
        assert_eq!(display::span(21_600), "6 h");
        assert_eq!(display::span(259_200), "3 j");
        assert_eq!(display::span(5400), "1 h 30 min");
    }

    #[test]
    fn a_site_copy_sends_its_settings_and_only_the_files_it_kept() {
        let dir = Path::new(".");
        let opts = SiteOptions {
            dir,
            crawl: crawl(),
            max_volume: None,
            files: None,
            no_sizes: false,
            connections: None,
            queue: None,
            limit: None,
            paused: false,
        };
        assert_eq!(
            site_params("https://a.example/", &opts, &[]),
            json!({"pageUrl": "https://a.example/", "depth": 2, "exclude": "",
                   "sameFolder": true, "ignoreRobots": false})
        );
        let limited = SiteOptions {
            crawl: crate::links::Crawl {
                max_pages: Some(30),
                ..crawl()
            },
            max_volume: Some(100 << 20),
            ..opts
        };
        let files = vec!["https://a.example/f.zip".to_owned()];
        let params = site_params("https://a.example/", &limited, &files);
        assert_eq!(params["maxPages"], 30);
        assert_eq!(params["maxBytes"], 100 << 20);
        assert_eq!(params["files"], json!(files));

        let link = |url: &str, kind: &str| json!({"url": url, "kind": kind});
        let kept = [
            link("https://a.example/f.zip", "file"),
            link("http://a.example/v.mp4", "video"),
            link("https://a.example/autre.html", "page"),
            link("magnet:?xt=urn:btih:abc", "magnet"),
            link("ftp://a.example/g.iso", "file"),
        ];
        assert_eq!(
            site_files(&kept),
            vec!["https://a.example/f.zip", "http://a.example/v.mp4"]
        );
        assert_eq!(site_stop("finished"), None);
        assert!(site_stop("maxBytes").unwrap().contains("--max-volume"));
    }

    /// Projets (SPEC §7.18 quater) : bilan d'une mise à jour, de fichiers seuls, et un projet
    /// en trois lignes.
    #[test]
    fn a_project_and_its_runs_are_shown() {
        let update = SiteLine::of(&json!({"pages": 3, "resources": 2, "files": 1,
                                         "unchanged": 5, "mode": "copy"}))
        .unwrap();
        assert_eq!(update.render(), "6 téléchargée(s), 5 inchangée(s)");
        assert!(
            update.report().ends_with(
                "
Inchangées : 5"
            ),
            "{}",
            update.report()
        );
        let files = SiteLine::of(&json!({"pages": 4, "files": 2, "mode": "files"})).unwrap();
        assert_eq!(
            files.downloaded(),
            2,
            "les pages lues ne sont pas téléchargées"
        );
        assert!(
            files
                .report()
                .starts_with("Téléchargées : 2 (4 page(s) lue(s))"),
            "{}",
            files.report()
        );
        let project = json!({
            "projectId": "p1", "name": "Docs", "pageUrl": "https://exemple.org/",
            "copySite": false, "schedule": {"time": "03:30", "days": [1, 2, 3, 4, 5]},
            "nextRunAt": null, "lastRunAt": null, "taskId": null, "lastSkippedAt": null,
        });
        let lines = project_lines(&project);
        assert!(
            lines.starts_with("Docs  (fichiers seuls)  https://exemple.org/"),
            "{lines}"
        );
        assert!(lines.contains("lun-ven à 03:30"), "{lines}");
        assert!(lines.contains("dernier lancement : jamais"), "{lines}");
        let manual = json!({"name": "A", "pageUrl": "u", "copySite": true, "schedule": null});
        assert!(project_lines(&manual).contains("(copie du site)"));
        assert!(project_lines(&manual).contains("à la main"));
        assert_eq!(project_days_text(&[]), "une fois");
        assert_eq!(every_text(15), "15 min");
        assert_eq!(every_text(90), "1 h 30");
        assert_eq!(every_text(120), "2 h");
        assert_eq!(every_text(1_440 + 120), "1 j 2 h");
        let watched = json!({"name": "Veille", "pageUrl": "u", "copySite": false,
                             "newOnly": true, "schedule": {"every": 90}, "nextRunAt": null});
        let lines = project_lines(&watched);
        assert!(lines.contains("nouveaux fichiers seulement"), "{lines}");
        assert!(lines.contains("toutes les 1 h 30"), "{lines}");
        assert_eq!(
            project_days_text(&(1..=7).map(|d| json!(d)).collect::<Vec<_>>()),
            "chaque jour"
        );
        let feed = |found: Value, error: Value| {
            project_lines(&json!({"name": "Podcast", "pageUrl": "u", "kind": "feed",
                                  "copySite": false, "schedule": {"every": 60},
                                  "nextRunAt": null, "taskId": null,
                                  "feed": {"found": found, "error": error, "checkedAt": 1}}))
        };
        let lines = feed(json!(3), Value::Null);
        assert!(lines.contains("(flux)"), "{lines}");
        assert!(
            lines.contains("3 éléments nouveaux au dernier passage"),
            "{lines}"
        );
        assert!(feed(json!(0), Value::Null).contains("rien de nouveau"));
        assert!(feed(Value::Null, Value::Null).contains("jamais lu"));
        assert!(
            feed(json!(0), json!("le serveur a répondu 500"))
                .contains("dernier passage en erreur : le serveur a répondu 500")
        );
        // Abonnement vidéo (SPEC §7.23) : mode, qualité, sous-titres, filtre, titre lu.
        let videos = project_lines(&json!({"name": "Chaîne", "pageUrl": "u", "kind": "feed",
            "feedMode": "videos", "video": {"quality": "720", "subtitles": ["fr", "en"]},
            "titleFilter": "épisode", "copySite": false, "schedule": null,
            "feed": {"found": 2, "error": null, "checkedAt": 1, "title": "Blender Video"}}));
        assert!(
            videos.contains("(vidéos, 720 lignes au plus, sous-titres fr,en, titre : épisode)"),
            "{videos}"
        );
        assert!(
            videos.contains("2 vidéos nouvelles au dernier passage ; flux lu : « Blender Video »"),
            "{videos}"
        );
        let audio = json!({"kind": "feed", "feedMode": "videos", "video": {"quality": "audio"}});
        assert_eq!(video_mode_text(&audio), "vidéos, son seul");
        let best = json!({"kind": "feed", "feedMode": "videos", "video": {"quality": "best"}});
        assert_eq!(video_mode_text(&best), "vidéos, meilleure qualité");
    }

    #[test]
    fn a_site_copy_shows_its_items() {
        let line = SiteLine::of(
            &json!({"pages": 3, "resources": 10, "files": 1, "failed": 2,
                                         "queued": 4}),
        )
        .unwrap();
        assert_eq!(line.render(), "14 téléchargée(s), 2 échec(s)");
        let ignored = SiteLine::of(&json!({"pages": 1, "ignored": 37})).unwrap();
        assert_eq!(ignored.render(), "1 téléchargée(s), 37 ignorée(s)");
        assert_eq!(
            line.report(),
            "Téléchargées : 14 (3 page(s), 10 ressource(s), 1 fichier(s))\n\
             Échecs techniques : 2\n\
             Ignorées / laissées en ligne : 0"
        );
        assert_eq!(SiteLine::of(&Value::Null), None);
        let progress = Line {
            done: 2048,
            total: None,
            bps: 1024,
            connections: 0,
            eta: None,
            peers: false,
            upload_bps: None,
            seeded: None,
            site: Some(line),
        };
        assert!(
            progress
                .render()
                .starts_with("14 téléchargée(s), 2 échec(s), 4 en attente")
        );
    }

    #[test]
    fn notify_lines_tell_the_destination_without_its_token() {
        let target = json!({
            "targetId": "t1", "name": "Téléphone", "kind": "ntfy",
            "url": "https://ntfy.sh/sujet", "hasToken": true,
            "events": ["failed", "newItems", "diskFull"], "discreet": true, "enabled": false,
            "language": "fr", "publicOnly": false, "lastOkAt": null,
            "lastError": "HTTP 401", "createdAt": 1, "updatedAt": 1,
        });
        let lines = notify_lines(&target);
        assert!(
            lines.starts_with(
                "Téléphone  (ntfy, jeton, discret, désactivée, fr)  https://ntfy.sh/sujet\n"
            ),
            "{lines}"
        );
        assert!(
            lines.contains("échecs, nouveautés, place manquante"),
            "{lines}"
        );
        assert!(lines.contains("dernier envoi réussi : jamais"), "{lines}");
        assert!(lines.ends_with("dernière erreur : HTTP 401"), "{lines}");
    }

    /// `auro scan virustotal` (SPEC §7.26) : les nombres et le lien, ou « inconnu ».
    #[test]
    fn a_virustotal_report_is_read() {
        let sha = "a".repeat(64);
        let found = virustotal_text(&json!({
            "sha256": sha, "found": true, "malicious": 2, "suspicious": 1, "harmless": 0,
            "undetected": 60, "lastAnalysis": null,
            "link": format!("https://www.virustotal.com/gui/file/{sha}"),
        }));
        assert_eq!(
            found,
            format!(
                "SHA-256 : {sha}\n\
                 Malveillant : 2, suspect : 1, sain : 0, non détecté : 60\n\
                 Rapport : https://www.virustotal.com/gui/file/{sha}\n"
            )
        );
        let unknown = virustotal_text(&json!({"sha256": sha, "found": false}));
        assert!(
            unknown.ends_with("Fichier inconnu de VirusTotal.\n"),
            "{unknown}"
        );
        assert_eq!(
            notify_events_text(&json!(["failed", "suspect"])),
            "échecs, suspects"
        );
    }

    /// Lignes d'`auro tidy` et action d'une règle (SPEC §7.33).
    #[test]
    fn tidying_is_told_in_words() {
        let local = |ms: i64| format!("2026-12-29 {ms}");
        let file = |more: Value| {
            let mut base = json!({"tidyId": "0123456789abcdef", "name": "a.iso", "ruleName": "R",
                "action": "move", "state": "waiting", "dueAt": 1, "actedAt": null,
                "folder": "/archives", "toPath": null, "reason": null, "error": null});
            for (k, v) in more.as_object().unwrap() {
                base[k] = v.clone();
            }
            tidy_line(&base, &local)
        };
        assert_eq!(
            file(json!({})),
            "89abcdef  a.iso  à partir du 2026-12-29 : vers /archives  (règle « R »)"
        );
        assert_eq!(rule_label(&json!("")), "règle sans nom");
        assert_eq!(rule_label(&json!("R")), "règle « R »");
        assert!(file(json!({"reason": "volume"})).contains("repoussé : disque absent"));
        assert!(
            file(json!({"state": "done", "actedAt": 2, "toPath": "/archives/a.iso"}))
                .contains("2026-12-29 2  déplacé : /archives/a.iso")
        );
        assert!(
            file(json!({"state": "kept", "reason": "trash_refused", "error": "plein"}))
                .contains("laissé : refusé par la corbeille (plein)")
        );
        assert_eq!(
            age_text(&json!({"days": 1, "action": "trash"})),
            "après 1 jour : mettre à la corbeille"
        );
        assert_eq!(
            age_text(&json!({"days": 30, "action": "move", "folder": "Archives"})),
            "après 30 jours : déplacer vers Archives"
        );
    }

    /// Aperçu de l'import (audit de la phase 9, P2) : les valeurs, pas seulement les noms
    /// des champs.
    #[test]
    fn the_import_preview_shows_values() {
        let proxy = json!({"kind": "proxy", "name": "proxy", "action": "replace",
            "changes": [{"field": "url", "from": "socks5://ici:1080", "to": "http://ailleurs:3128"}],
            "warnings": [], "value": null});
        assert_eq!(
            import_line(&proxy).unwrap(),
            "  ~ proxy (url)\n      adresse : socks5://ici:1080 → http://ailleurs:3128"
        );
        let rule = json!({"kind": "rule", "name": "Programmes", "action": "add", "warnings": [],
            "value": {"match": {"extensions": ["exe", "msi"], "categories": []},
                      "actions": {"folder": "/démarrage", "rename": null, "command": null}}});
        assert_eq!(
            import_line(&rule).unwrap(),
            "  + règle « Programmes »\n      extensions : exe, msi\n      dossier : /démarrage"
        );
        let replaced = json!({"kind": "rule", "name": "Images", "action": "replace", "warnings": [],
            "changes": [{"field": "actions",
                         "from": {"folder": "Images", "command": null},
                         "to": {"folder": "Ailleurs", "command": {"program": "x", "args": []}}}],
            "value": {"actions": {"command": {"program": "x", "args": []}}}});
        let line = import_line(&replaced).unwrap();
        assert!(
            line.contains("\n      dossier : Images → Ailleurs"),
            "{line}"
        );
        assert!(!line.contains("actions.command"), "{line}");
        // L'extraction d'une règle, en clair (audit de la phase 10, Q3).
        let extracts = json!({"kind": "rule", "name": "Archives", "action": "add",
            "warnings": ["TRASH_DISABLED"],
            "value": {"match": {}, "actions": {"extract": {"trash": false}}}});
        assert_eq!(
            import_line(&extracts).unwrap(),
            "  + règle « Archives » ; mise à la corbeille non importée, à cocher à la main\n      \
             extraire l'archive : oui"
        );
        let trashes = json!({"kind": "rule", "name": "Archives", "action": "replace",
            "warnings": [], "value": {},
            "changes": [{"field": "actions", "from": {"extract": {"trash": true}},
                         "to": {"extract": null}}]});
        assert!(
            import_line(&trashes)
                .unwrap()
                .contains("extraire l'archive : oui, puis la mettre à la corbeille → non")
        );
        let aged = json!({"kind": "rule", "name": "Vieux", "action": "add",
            "warnings": ["AGE_NOT_IMPORTED"], "value": {"match": {}, "actions": {}}});
        assert_eq!(
            import_line(&aged).unwrap(),
            "  + règle « Vieux » ; rangement selon l'âge non importé, à régler à la main"
        );
        let setting = json!({"kind": "setting", "name": "logs.level", "action": "replace",
            "changes": [{"field": "logs.level", "from": "info", "to": "warn"}], "warnings": []});
        assert_eq!(
            import_line(&setting).unwrap(),
            "  ~ réglage logs.level : info → warn"
        );
    }
}
