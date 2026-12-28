//! Relais de l'extension navigateur (SPEC §4.5) : hôte de messagerie native.
//!
//! Le navigateur lance `auro-relay` et lui parle par son entrée et sa sortie standard :
//! chaque message est un objet JSON en UTF-8, précédé de sa longueur sur 4 octets, dans
//! l'ordre des octets de la machine. Le relais transmet au moteur, sur le point d'accès
//! local, en se limitant à la portée `add` (SPEC §6.9) ; il démarre `aurod` s'il ne tourne
//! pas.
//!
//! Messages de l'extension (champ `id` facultatif, renvoyé tel quel dans la réponse) :
//! - `{"type": "ping"}` : `{"ok": true, "version": …}`, sans toucher au moteur ;
//! - `{"type": "add", "url": …, "requestId": …, "paused": false, "headers": {…}}` : ajoute
//!   un téléchargement dans le dossier du moteur ; `requestId` sert de clé d'idempotence
//!   (un nouvel essai ne crée pas de doublon) ; `headers`, les en-têtes de la page
//!   (`Referer`, `User-Agent`, `Cookie`), transmis à `task.add`. `url` peut être un lien
//!   magnet ; `torrent` (un fichier `.torrent` en base64) la remplace. `checkDuplicate: true`
//!   (F-46, étape 8.4c) fait vérifier la bibliothèque : refus `ALREADY_DOWNLOADED` si
//!   l'adresse y est déjà (sans l'entrée : le relais n'a que la portée `add`). `pageUrl`
//!   (facultatif) : adresse entière de la page du lien. Réponse `{"ok": true, "taskId": …}`.
//!   Une adresse HTTP(S) est d'abord proposée à la tâche qui attend un lien neuf (SPEC §7.13
//!   bis, `refresh.offer`) : `"refresh": "taken"` si elle l'a prise (`taskId` est la sienne),
//!   `"added"` si c'est un autre fichier, ajouté à part en pause ; `SOURCE_UNREACHABLE` si le
//!   moteur ne peut pas la lire (le navigateur garde son téléchargement).
//! - `{"type": "probe", "pageUrl": …, "headers": {…}}` : décrit la vidéo d'une page
//!   (`media.probe`) : `{"ok": true, "title", "durationS", "formats": […], "subtitles": […]}`,
//!   chaque format réduit à ce qu'il faut pour choisir une qualité. `pageUrl` peut être un
//!   flux repéré dans l'onglet ; `headers` facultatif (`Referer`, `User-Agent`, `Cookie`,
//!   depuis la 0.2.2), transmis à yt-dlp. `playlist: true` (SPEC §7.29) : une page de liste
//!   de lecture répond `{"ok": true, "playlist": {"title", "count", "truncated"}}` (le
//!   nombre de vidéos, sans la liste) ; sans lui, elle est refusée comme avant.
//! - `{"type": "video", "pageUrl": …, "format", "subtitles", "title", "requestId",
//!   "headers"}` : ajoute la vidéo de la page (`task.add` avec `media`), avec ses en-têtes.
//!   `checkDuplicate: true` (SPEC §7.29) : refus `ALREADY_DOWNLOADED` si la page est déjà
//!   dans la bibliothèque, comme pour `add`. Réponse `{"ok": true, "taskId"}`.
//! - `{"type": "archive", "url": …, "headers": {…}}` : contenu d'une archive à son adresse,
//!   avant le téléchargement (`archive.list`, SPEC §7.25) : la réponse du moteur avec
//!   `"ok": true`, [`ARCHIVE_ENTRIES`] entrées au plus, moins si de longs noms dépassaient
//!   la limite du navigateur (`truncated` vrai) ; `headers` comme pour `probe`.
//! - `{"type": "links", "pageUrl", "title", "documents": [{"url", "html"}…], "selection",
//!   "userAgent", "cut"}` : liens de la page ouverte (SPEC §7.30), donnés au moteur
//!   (`linkscan.offer`), qui les garde pour l'application. Réponse `{"ok": true, "count",
//!   "cut", "app"}` : `app` vaut `listening` (l'application les a reçus), `started` (elle
//!   vient d'être lancée), `missing` (introuvable à côté du relais, ou moteur d'essai) ou
//!   `failed` (lancement impossible) ; absent quand aucun lien n'a été trouvé (`count` 0).
//!
//! Un refus répond `{"ok": false, "code": …, "message": …}` : `code` est celui du moteur
//! (SPEC §6.7), ou `ENGINE_UNAVAILABLE`, `BAD_MESSAGE`, `UNKNOWN_TYPE`, `REPLY_TOO_LARGE`
//! (réponse de plus de 1 Mio, que le navigateur n'accepterait pas).

use std::io;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::client::{EngineRefused, Rpc, Session};

/// Plus long message accepté de l'extension : un `.torrent` de 16 Mio en base64 y tient ;
/// le navigateur n'en enverrait pas plus de 64 Mio. Sous la limite d'un message du moteur
/// (SPEC §6.3) d'une marge pour l'enveloppe de la requête qui le porte : à la même
/// limite, un message accepté ici pouvait faire fermer la connexion au moteur (audit C13).
pub const MAX_INCOMING: usize = auro_engine::rpc::MAX_MESSAGE - ENVELOPE;

/// Place gardée pour l'enveloppe JSON-RPC (méthode, identifiant, autres champs).
const ENVELOPE: usize = 64 << 10;

// Un `.torrent` de 16 Mio, en base64 avec son message, tient toujours.
const _: () = assert!(MAX_INCOMING >= (16 << 20) * 4 / 3 + 4096);

/// Plus long message que le navigateur accepte de l'hôte (Chrome, Firefox).
pub const MAX_OUTGOING: usize = 1 << 20;

/// Entrées demandées au moteur pour le contenu d'une archive (SPEC §7.25, décision du
/// 2026-12-16) : la page de l'extension montre le nombre total.
pub const ARCHIVE_ENTRIES: u64 = 2_000;

/// Place gardée dans une réponse pour `ok`, `id` et le reste de l'objet.
const REPLY_MARGIN: usize = 4 << 10;

/// Session du relais : la portée `add` seulement.
const SESSION: Session = Session {
    name: "auro-relay",
    scope: Some("add"),
};

/// Lit un message ; `None` quand le navigateur ferme l'entrée.
pub async fn read_message<R: AsyncRead + Unpin>(input: &mut R) -> io::Result<Option<Value>> {
    let mut len = [0u8; 4];
    match input.read_exact(&mut len).await {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_ne_bytes(len) as usize;
    if len > MAX_INCOMING {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("message de {len} octets, au plus {MAX_INCOMING}"),
        ));
    }
    let mut bytes = vec![0; len];
    input.read_exact(&mut bytes).await?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// Écrit un message.
pub async fn write_message<W: AsyncWrite + Unpin>(
    output: &mut W,
    message: &Value,
) -> io::Result<()> {
    let bytes = message.to_string().into_bytes();
    if bytes.len() > MAX_OUTGOING {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "réponse trop longue pour le navigateur",
        ));
    }
    output
        .write_all(&(bytes.len() as u32).to_ne_bytes())
        .await?;
    output.write_all(&bytes).await?;
    output.flush().await
}

/// Lance l'application de bureau (SPEC §7.30) : `Ok(false)` si elle est introuvable.
pub type AppOpener = Box<dyn FnMut() -> io::Result<bool> + Send>;

/// Le relais : une connexion au moteur, ouverte au premier ajout et gardée ensuite.
pub struct Relay {
    endpoint: String,
    rpc: Option<Rpc>,
    open_app: AppOpener,
}

/// L'application de bureau à lancer pour un moteur (SPEC §7.30) : `AURO_DESKTOP` (avec les
/// arguments de `AURO_DESKTOP_ARGS`, une liste JSON : essais), sinon `aurodownloader` à
/// côté du relais, pour le moteur par défaut seulement : un moteur d'essai ne fait jamais
/// lancer l'application réelle, qui prendrait celui de l'utilisateur.
pub fn desktop_command(endpoint: &str) -> Option<Command> {
    if let Some(program) = std::env::var_os("AURO_DESKTOP") {
        let mut command = Command::new(program);
        if let Some(args) = std::env::var("AURO_DESKTOP_ARGS")
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
        {
            command.args(args);
        }
        return Some(command);
    }
    if endpoint != auro_engine::paths::default_endpoint() {
        return None;
    }
    let name = format!("aurodownloader{}", std::env::consts::EXE_SUFFIX);
    let path: PathBuf = std::env::current_exe().ok()?.parent()?.join(name);
    path.is_file().then(|| Command::new(path))
}

/// Lance l'application de bureau, détachée, sans argument venu de la page.
fn open_desktop(endpoint: &str) -> io::Result<bool> {
    let Some(mut command) = desktop_command(endpoint) else {
        return Ok(false);
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    auro_engine::launch::spawn_detached(&mut command, false).map(|()| true)
}

fn refusal(code: &str, message: impl Into<String>) -> Value {
    json!({"ok": false, "code": code, "message": message.into()})
}

impl Relay {
    pub fn new(endpoint: impl Into<String>) -> Self {
        let endpoint: String = endpoint.into();
        let open_app: AppOpener = Box::new({
            let endpoint = endpoint.clone();
            move || open_desktop(&endpoint)
        });
        Relay {
            endpoint,
            rpc: None,
            open_app,
        }
    }

    /// Le même, qui lance l'application par `open_app` (tests).
    pub fn with_app_opener(mut self, open_app: AppOpener) -> Self {
        self.open_app = open_app;
        self
    }

    /// Connexion au moteur, démarré si besoin.
    async fn engine(&mut self) -> anyhow::Result<&mut Rpc> {
        if self.rpc.is_none() {
            // Un moteur d'essai (`AURO_ENDPOINT`) ne se démarre jamais d'ici : sans base
            // d'essai, il prendrait celle du moteur réel (audit R3, `launch::may_start`).
            let endpoint = &self.endpoint;
            let rpc = auro_engine::launch::connect_or_start(
                endpoint,
                true,
                None,
                None,
                || Ok(()),
                || Rpc::open(endpoint, &SESSION),
            )
            .await?;
            self.rpc = Some(rpc);
        }
        Ok(self.rpc.as_mut().expect("connexion ouverte ci-dessus"))
    }

    /// Appelle le moteur ; si la connexion gardée est tombée (moteur redémarré), en
    /// rouvre une et réessaie une fois. Un refus du moteur n'est pas réessayé.
    async fn call(&mut self, method: &str, params: Value) -> anyhow::Result<Value> {
        let first = self.engine().await?.call(method, params.clone()).await;
        match first {
            Err(e) if e.downcast_ref::<EngineRefused>().is_none() => {
                self.rpc = None;
                self.engine().await?.call(method, params).await
            }
            other => other,
        }
    }

    /// Réponse à un message de l'extension.
    pub async fn handle(&mut self, message: &Value) -> Value {
        let mut reply = match message.get("type").and_then(Value::as_str) {
            Some("ping") => json!({"ok": true, "version": env!("CARGO_PKG_VERSION")}),
            Some("add") => self.add(message).await,
            Some("probe") => self.probe(message).await,
            Some("video") => self.video(message).await,
            Some("archive") => self.archive(message).await,
            Some("links") => self.links(message).await,
            Some(other) => refusal("UNKNOWN_TYPE", format!("type de message inconnu : {other}")),
            None => refusal("BAD_MESSAGE", "type manquant"),
        };
        if let Some(id) = message.get("id") {
            reply["id"] = id.clone();
        }
        reply
    }

    async fn add(&mut self, message: &Value) -> Value {
        let text = |key: &str| message.get(key).and_then(Value::as_str);
        // Une adresse (lien magnet compris) ou un `.torrent` en base64 (SPEC §7.16).
        let source = match (text("url"), text("torrent")) {
            (Some(url), None) => json!({"url": url}),
            (None, Some(torrent)) => json!({"torrent": torrent}),
            (Some(_), Some(_)) => return refusal("BAD_MESSAGE", "url ou torrent, pas les deux"),
            (None, None) => return refusal("BAD_MESSAGE", "url manquante"),
        };
        let mut params = json!({
            "sources": [source],
            "startPaused": message.get("paused").and_then(Value::as_bool).unwrap_or(false),
        });
        if let Some(key) = text("requestId") {
            params["idempotencyKey"] = json!(key);
        }
        // Déjà dans la bibliothèque (F-46) : seulement si l'extension le demande ; une
        // extension plus ancienne ajoute comme avant.
        if message.get("checkDuplicate").and_then(Value::as_bool) == Some(true) {
            params["checkDuplicate"] = json!(true);
        }
        // En-têtes de la page (`Referer`, `User-Agent`, `Cookie`) : le moteur les vérifie,
        // et range les secrets dans le coffre du système.
        match message.get("headers") {
            None | Some(Value::Null) => {}
            Some(headers @ Value::Object(_)) => params["headers"] = headers.clone(),
            Some(_) => return refusal("BAD_MESSAGE", "headers : un objet est attendu"),
        }
        if let Some(page) = text("pageUrl") {
            params["pageUrl"] = json!(page);
        }
        if let Some(url) = text("url").filter(|u| is_web_address(u))
            && let Some(reply) = self.offer_refresh(url, &params).await
        {
            return reply;
        }
        self.added(params).await
    }

    /// Propose un téléchargement capté à la tâche qui attend un lien neuf (SPEC §7.13 bis) ;
    /// `None` : rien ne l'attendait, à ajouter comme d'habitude. Un moteur plus ancien, sans
    /// cette méthode, ou une panne : l'ajout dira ce qu'il en est.
    async fn offer_refresh(&mut self, url: &str, add: &Value) -> Option<Value> {
        let mut params = json!({"url": url});
        for key in ["headers", "pageUrl", "idempotencyKey"] {
            if let Some(value) = add.get(key) {
                params[key] = value.clone();
            }
        }
        match self.call("refresh.offer", params).await {
            Ok(result) => match result["outcome"].as_str() {
                Some(outcome @ ("taken" | "added")) => {
                    Some(json!({"ok": true, "taskId": result["taskId"], "refresh": outcome}))
                }
                _ => None,
            },
            Err(e) => match e.downcast_ref::<EngineRefused>() {
                Some(refused) if refused.code == "SOURCE_UNREACHABLE" => Some(engine_refusal(e)),
                _ => None,
            },
        }
    }

    /// `task.add`, réponse `{"ok": true, "taskId"}`.
    async fn added(&mut self, params: Value) -> Value {
        match self.call("task.add", params).await {
            Ok(result) => json!({"ok": true, "taskId": result["taskId"]}),
            Err(e) => engine_refusal(e),
        }
    }

    /// Vidéo d'une page décrite par le moteur (SPEC §7.17), formats réduits à ce que
    /// l'extension montre.
    async fn probe(&mut self, message: &Value) -> Value {
        let Some(page) = message.get("pageUrl").and_then(Value::as_str) else {
            return refusal("BAD_MESSAGE", "pageUrl manquante");
        };
        let mut params = json!({"pageUrl": page});
        if let Err(refused) = page_headers(message, &mut params) {
            return refused;
        }
        // Liste de lecture (SPEC §7.29) : seulement si l'extension le demande.
        if message.get("playlist").and_then(Value::as_bool) == Some(true) {
            params["playlist"] = json!(true);
        }
        let probe = match self.call("media.probe", params).await {
            Ok(probe) => probe,
            Err(e) => return engine_refusal(e),
        };
        if let Some(list) = probe.get("playlist").filter(|l| l.is_object()) {
            return json!({
                "ok": true,
                "playlist": {
                    "title": list["title"],
                    "count": list["entries"].as_array().map_or(0, Vec::len),
                    "truncated": list["truncated"],
                },
            });
        }
        const KEPT: [&str; 8] = [
            "formatId",
            "ext",
            "vcodec",
            "acodec",
            "height",
            "filesize",
            "filesizeApprox",
            "drm",
        ];
        let formats: Vec<Value> = probe["formats"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|f| {
                KEPT.iter()
                    .filter_map(|k| f.get(*k).map(|v| ((*k).to_owned(), v.clone())))
                    .collect::<serde_json::Map<_, _>>()
                    .into()
            })
            .collect();
        json!({
            "ok": true,
            "title": probe["title"],
            "durationS": probe["durationS"],
            "formats": formats,
            "subtitles": probe["subtitles"],
        })
    }

    /// Ajoute la vidéo d'une page : `task.add` avec `media` (SPEC §7.17), dans le dossier
    /// du moteur.
    async fn video(&mut self, message: &Value) -> Value {
        let Some(page) = message.get("pageUrl").and_then(Value::as_str) else {
            return refusal("BAD_MESSAGE", "pageUrl manquante");
        };
        let mut media = json!({"pageUrl": page});
        for key in ["format", "title"] {
            match message.get(key) {
                None | Some(Value::Null) => {}
                Some(v @ Value::String(_)) => media[key] = v.clone(),
                Some(_) => return refusal("BAD_MESSAGE", format!("{key} : texte attendu")),
            }
        }
        match message.get("subtitles") {
            None | Some(Value::Null) => {}
            Some(v @ Value::Array(_)) => media["subtitles"] = v.clone(),
            Some(_) => return refusal("BAD_MESSAGE", "subtitles : liste attendue"),
        }
        let mut params = json!({"media": media});
        if let Some(key) = message.get("requestId").and_then(Value::as_str) {
            params["idempotencyKey"] = json!(key);
        }
        // Déjà dans la bibliothèque (SPEC §7.29) : comme pour `add`, seulement si
        // l'extension le demande.
        if message.get("checkDuplicate").and_then(Value::as_bool) == Some(true) {
            params["checkDuplicate"] = json!(true);
        }
        if let Err(refused) = page_headers(message, &mut params) {
            return refused;
        }
        self.added(params).await
    }

    /// Contenu d'une archive à son adresse (SPEC §7.25), avec les en-têtes de la page.
    /// Liens de la page ouverte (SPEC §7.30) : au moteur, puis l'application lancée si
    /// aucune ne les écoute.
    async fn links(&mut self, message: &Value) -> Value {
        let Some(page_url) = message.get("pageUrl").and_then(Value::as_str) else {
            return refusal("BAD_MESSAGE", "pageUrl manquante");
        };
        let Some(documents @ Value::Array(_)) = message.get("documents") else {
            return refusal("BAD_MESSAGE", "documents : une liste est attendue");
        };
        let mut params = json!({"pageUrl": page_url, "documents": documents});
        for key in ["title", "userAgent"] {
            match message.get(key) {
                None | Some(Value::Null) => {}
                Some(v @ Value::String(_)) => params[key] = v.clone(),
                Some(_) => return refusal("BAD_MESSAGE", format!("{key} : texte attendu")),
            }
        }
        for key in ["selection", "cut"] {
            match message.get(key) {
                None | Some(Value::Null) => {}
                Some(v @ Value::Bool(_)) => params[key] = v.clone(),
                Some(_) => return refusal("BAD_MESSAGE", format!("{key} : vrai ou faux attendu")),
            }
        }
        let offered = match self.call("linkscan.offer", params).await {
            Ok(offered) => offered,
            Err(e) => return engine_refusal(e),
        };
        let count = offered["count"].as_u64().unwrap_or(0);
        let mut reply = json!({"ok": true, "count": count, "cut": offered["cut"]});
        if count == 0 {
            return reply;
        }
        reply["app"] = json!(if offered["listeners"].as_u64().unwrap_or(0) > 0 {
            "listening"
        } else {
            match (self.open_app)() {
                Ok(true) => "started",
                Ok(false) => "missing",
                Err(_) => "failed",
            }
        });
        reply
    }

    async fn archive(&mut self, message: &Value) -> Value {
        let Some(url) = message.get("url").and_then(Value::as_str) else {
            return refusal("BAD_MESSAGE", "url manquante");
        };
        let mut params = json!({"url": url, "limit": ARCHIVE_ENTRIES});
        if let Err(refused) = page_headers(message, &mut params) {
            return refused;
        }
        match self.call("archive.list", params).await {
            Ok(listing) => fit_listing(listing, MAX_OUTGOING - REPLY_MARGIN),
            Err(e) => engine_refusal(e),
        }
    }
}

/// Réponse `{"ok": true, …}` du contenu d'une archive, en `budget` octets au plus une fois
/// écrite : les entrées qui ne tiennent pas sont retirées à la fin, et `truncated` devient
/// vrai. Le nombre total (`entryCount`) reste celui du moteur.
pub fn fit_listing(listing: Value, budget: usize) -> Value {
    let mut reply = listing;
    reply["ok"] = json!(true);
    let entries = match reply.get_mut("entries").and_then(Value::as_array_mut) {
        Some(entries) => std::mem::take(entries),
        None => return reply,
    };
    // Le reste de l'objet, avec `"entries":[]`.
    let mut used = reply.to_string().len();
    let mut kept = Vec::with_capacity(entries.len());
    let mut cut = false;
    for entry in entries {
        // L'entrée et sa virgule.
        let len = entry.to_string().len() + 1;
        if used + len > budget {
            cut = true;
            break;
        }
        used += len;
        kept.push(entry);
    }
    reply["entries"] = Value::Array(kept);
    if cut {
        reply["truncated"] = json!(true);
    }
    reply
}

/// En-têtes de la page d'une vidéo (`Referer`, `User-Agent`, `Cookie`), recopiés dans
/// `params` : le moteur les vérifie et range le cookie au coffre.
fn page_headers(message: &Value, params: &mut Value) -> Result<(), Value> {
    match message.get("headers") {
        None | Some(Value::Null) => Ok(()),
        Some(headers @ Value::Object(_)) => {
            params["headers"] = headers.clone();
            Ok(())
        }
        Some(_) => Err(refusal("BAD_MESSAGE", "headers : un objet est attendu")),
    }
}

/// Adresse HTTP(S), la seule qui remplace un lien expiré.
fn is_web_address(url: &str) -> bool {
    let start = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    start.starts_with("http://") || start == "https://"
}

/// Refus du moteur, ou moteur injoignable.
fn engine_refusal(e: anyhow::Error) -> Value {
    match e.downcast::<EngineRefused>() {
        Ok(refused) => refusal(&refused.code, refused.message),
        Err(e) => refusal("ENGINE_UNAVAILABLE", format!("{e:#}")),
    }
}

/// Sert l'extension jusqu'à ce que le navigateur ferme l'entrée. Un message illisible
/// arrête le relais : le flux n'est plus fiable.
pub async fn serve<R, W>(input: R, output: W, endpoint: &str) -> io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    serve_relay(Relay::new(endpoint), input, output).await
}

/// [`serve`], avec un relais donné.
pub async fn serve_relay<R, W>(mut relay: Relay, mut input: R, mut output: W) -> io::Result<()>
where
    R: AsyncRead + Unpin,
    W: AsyncWrite + Unpin,
{
    while let Some(message) = read_message(&mut input).await? {
        let mut reply = relay.handle(&message).await;
        // Une réponse que le navigateur refuserait (une page aux milliers de formats) :
        // un refus à la place, plutôt qu'un relais arrêté.
        if reply.to_string().len() > MAX_OUTGOING {
            let mut short = refusal("REPLY_TOO_LARGE", "réponse trop longue pour le navigateur");
            if let Some(id) = message.get("id") {
                short["id"] = id.clone();
            }
            reply = short;
        }
        write_message(&mut output, &reply).await?;
    }
    Ok(())
}
