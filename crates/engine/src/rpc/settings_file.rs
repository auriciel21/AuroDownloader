//! Export et import des réglages (SPEC §7.27) : un document JSON écrit et lu sur la machine,
//! sans aucun secret.
//!
//! L'export lit l'état par les méthodes du protocole (`settings.get`, `rules.list`…) ;
//! l'import compare chaque élément à celui de la machine (aperçu, rien n'est écrit), puis,
//! avec `apply`, l'écrit par les mêmes méthodes (`settings.set`, `rules.set`,
//! `project.set`…) : mêmes vérifications, mêmes effets, mêmes notifications. Rien n'est
//! supprimé. Un élément refusé à l'écriture est rendu `failed`, avec la raison, et l'import
//! continue (les méthodes écrivent chacune dans leur transaction).
//!
//! Garde-fous (décisions du 2026-12-17) : une règle importée avec une commande de fin arrive
//! désactivée, un antivirus `custom` laisse l'analyse désactivée, un projet programmé arrive
//! en pause, une plage horaire à action de fin (veille, extinction) et une destination des
//! notifications ajoutée ou changée arrivent désactivées ; les
//! identifiants de sites ne sont pas créés sans leur mot de passe (liste `toEnter`) ; une clé
//! SSH n'est ajoutée que si le serveur n'en a pas ; `remote.*` et `torrent.interface` ne
//! sont jamais lus.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;

use serde_json::{Map, Value, json};

use super::RpcError;
use super::session::Ctx;
use crate::store::history;
use crate::store::settings::{self, Flag};

/// Valeur de `format` du document.
pub const FORMAT: &str = "aurodownloader-settings";
/// Version du document que ce moteur écrit, et la plus récente qu'il lit.
pub const VERSION: u64 = 1;
/// Taille maximale d'un document importé (JSON compact), en octets.
pub const MAX_DOCUMENT: usize = 16 << 20;

/// Champs du proxy et de l'antivirus, rangés dans `settings` sous `proxy.` et `scan.`.
const PROXY_FIELDS: [&str; 4] = ["mode", "url", "exceptions", "username"];
const SCAN_FIELDS: [&str; 5] = ["enabled", "antivirus", "program", "args", "timeoutSeconds"];
/// Champs d'un projet gardés dans le document (en plus de `queue`, par son nom, et `paused`).
const PROJECT_FIELDS: [&str; 19] = [
    "name",
    "pageUrl",
    "depth",
    "maxPages",
    "maxBytes",
    "exclude",
    "sameFolder",
    "ignoreRobots",
    "filters",
    "copySite",
    "keepTree",
    "destDir",
    "schedule",
    "newOnly",
    "kind",
    "firstItems",
    "feedMode",
    "video",
    "titleFilter",
];
const NOTIFY_FIELDS: [&str; 7] = [
    "name", "kind", "url", "events", "discreet", "enabled", "language",
];

/// Groupes du document, cochés à l'export et à l'import.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    /// Réglages du moteur, proxy, antivirus, files et plages horaires.
    Engine,
    /// Règles de rangement et projets.
    Rules,
    /// Notifications, identifiants de sites, clés SSH.
    Accounts,
    /// Tags et notes de la bibliothèque.
    Library,
}

impl Group {
    const ALL: [Group; 4] = [Group::Engine, Group::Rules, Group::Accounts, Group::Library];

    fn as_str(self) -> &'static str {
        match self {
            Group::Engine => "engine",
            Group::Rules => "rules",
            Group::Accounts => "accounts",
            Group::Library => "library",
        }
    }

    fn parse(text: &str) -> Option<Group> {
        Group::ALL.into_iter().find(|g| g.as_str() == text)
    }
}

/// `groups` : tous par défaut ; une liste non vide sinon.
fn groups_param(params: &Map<String, Value>) -> Result<Vec<Group>, RpcError> {
    match params.get("groups") {
        None | Some(Value::Null) => Ok(Group::ALL.to_vec()),
        Some(Value::Array(items)) => {
            let mut out = Vec::new();
            for item in items {
                let group = item.as_str().and_then(Group::parse).ok_or_else(|| {
                    RpcError::invalid_params("groups : engine, rules, accounts ou library")
                })?;
                if !out.contains(&group) {
                    out.push(group);
                }
            }
            if out.is_empty() {
                return Err(RpcError::invalid_params("groups : au moins un groupe"));
            }
            Ok(out)
        }
        Some(_) => Err(RpcError::invalid_params("groups : liste de groupes")),
    }
}

/// Ce que cet appareil n'importe pas (`without`, SPEC §7.27) : rendu `skip`, raison
/// `NOT_ON_THIS_DEVICE`. Sous Android : les règles (dossiers et commandes du bureau) et
/// l'antivirus.
#[derive(Default)]
struct Without {
    rules: bool,
    scan: bool,
}

fn without_param(params: &Map<String, Value>) -> Result<Without, RpcError> {
    let mut out = Without::default();
    match params.get("without") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            for item in items {
                match item.as_str() {
                    Some("rules") => out.rules = true,
                    Some("scan") => out.scan = true,
                    _ => return Err(RpcError::invalid_params("without : rules ou scan")),
                }
            }
        }
        Some(_) => return Err(RpcError::invalid_params("without : liste")),
    }
    Ok(out)
}

/// `projectDir` (SPEC §7.27) : dossier de cet appareil où ranger chaque projet importé,
/// dans un sous-dossier à son nom nettoyé, à la place du dossier du fichier.
fn project_dir_param(params: &Map<String, Value>) -> Result<Option<String>, RpcError> {
    match params.get("projectDir") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(dir)) if dir_refusal(dir).is_none() => Ok(Some(dir.clone())),
        Some(_) => Err(RpcError::invalid_params(
            "projectDir : dossier absolu qui existe sur cette machine",
        )),
    }
}

type Call<'a> = Pin<Box<dyn Future<Output = Result<Value, RpcError>> + Send + 'a>>;

/// Une méthode du protocole, appelée comme par le client (portée comprise).
fn sub<'a>(ctx: &'a mut Ctx, method: &'a str, params: Value) -> Call<'a> {
    Box::pin(super::methods::call(ctx, method, params))
}

/// Liste `key` d'une réponse.
fn list_of(value: &Value, key: &str) -> Vec<Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Champ `field` de l'élément de `items` dont `id_field` vaut `id` ; `null` sinon.
fn field_of(items: &[Value], id_field: &str, id: &Value, field: &str) -> Value {
    if id.is_null() {
        return Value::Null;
    }
    items
        .iter()
        .find(|item| &item[id_field] == id)
        .map_or(Value::Null, |item| item[field].clone())
}

/// Les champs `fields` de `value`, absents compris (à `null`).
fn pick(value: &Value, fields: &[&str]) -> Map<String, Value> {
    fields
        .iter()
        .map(|f| {
            (
                (*f).to_owned(),
                value.get(*f).cloned().unwrap_or(Value::Null),
            )
        })
        .collect()
}

/// Réglage du moteur que l'export écrit : jamais l'accès à distance ni l'interface des
/// torrents (propre à la machine).
fn exported_setting(key: &str) -> bool {
    !key.starts_with("remote.") && key != settings::TORRENT_INTERFACE
}

/// `settings.export` : le document des groupes demandés.
pub(super) async fn export(ctx: &mut Ctx, params: Map<String, Value>) -> Result<Value, RpcError> {
    let groups = groups_param(&params)?;
    let mut doc = Map::new();
    doc.insert("format".into(), json!(FORMAT));
    doc.insert("version".into(), json!(VERSION));
    doc.insert("exportedAt".into(), json!(crate::store::now_ms()));
    doc.insert("appVersion".into(), json!(env!("CARGO_PKG_VERSION")));
    doc.insert("platform".into(), json!(std::env::consts::OS));
    doc.insert(
        "groups".into(),
        json!(groups.iter().map(|g| g.as_str()).collect::<Vec<_>>()),
    );
    let schedules = list_of(&sub(ctx, "schedule.list", json!({})).await?, "items");
    let mut queues = list_of(&sub(ctx, "queue.list", json!({})).await?, "items");
    queues.sort_by_key(|q| q["position"].as_i64());
    if groups.contains(&Group::Engine) {
        let mut values = Map::new();
        let current = sub(ctx, "settings.get", json!({})).await?;
        for (key, value) in current["values"].as_object().into_iter().flatten() {
            if exported_setting(key) {
                values.insert(key.clone(), value.clone());
            }
        }
        let limits = sub(ctx, "limits.get", json!({})).await?;
        values.insert(
            settings::DOWNLOAD_LIMIT.into(),
            limits["downloadBps"].clone(),
        );
        values.insert(settings::UPLOAD_LIMIT.into(), limits["uploadBps"].clone());
        let proxy = sub(ctx, "proxy.get", json!({})).await?;
        for field in PROXY_FIELDS {
            values.insert(format!("proxy.{field}"), proxy[field].clone());
        }
        // Le secret n'existe dans le fichier que par sa présence (liste « à saisir »).
        values.insert("proxy.hasPassword".into(), proxy["hasPassword"].clone());
        let scan = sub(ctx, "scan.get", json!({})).await?;
        for field in SCAN_FIELDS {
            values.insert(format!("scan.{field}"), scan[field].clone());
        }
        values.insert(
            "scan.hasVirustotalKey".into(),
            scan["hasVirustotalKey"].clone(),
        );
        doc.insert("settings".into(), Value::Object(values));
        doc.insert(
            "schedules".into(),
            schedules
                .iter()
                .map(|s| Value::Object(pick(s, &["name", "enabled", "rules"])))
                .collect(),
        );
        doc.insert(
            "queues".into(),
            queues
                .iter()
                .map(|q| {
                    let mut out = pick(q, &["name", "maxActive", "speedLimitBps"]);
                    out.insert(
                        "schedule".into(),
                        field_of(&schedules, "scheduleId", &q["scheduleId"], "name"),
                    );
                    Value::Object(out)
                })
                .collect(),
        );
    }
    if groups.contains(&Group::Rules) {
        let rules = list_of(&sub(ctx, "rules.list", json!({})).await?, "rules");
        doc.insert(
            "rules".into(),
            rules
                .into_iter()
                .map(|mut r| {
                    if let Some(rule) = r.as_object_mut() {
                        rule.remove("ruleId");
                    }
                    r
                })
                .collect(),
        );
        let projects = list_of(&sub(ctx, "project.list", json!({})).await?, "items");
        doc.insert(
            "projects".into(),
            projects
                .iter()
                .map(|p| {
                    let mut out = pick(p, &PROJECT_FIELDS);
                    out.insert(
                        "queue".into(),
                        field_of(&queues, "queueId", &p["queueId"], "name"),
                    );
                    out.insert("paused".into(), p["paused"].clone());
                    Value::Object(out)
                })
                .collect(),
        );
    }
    if groups.contains(&Group::Accounts) {
        let targets = list_of(&sub(ctx, "notify.list", json!({})).await?, "items");
        doc.insert(
            "notify".into(),
            targets
                .iter()
                .map(|t| {
                    let mut out = pick(t, &NOTIFY_FIELDS);
                    out.insert("hasToken".into(), t["hasToken"].clone());
                    Value::Object(out)
                })
                .collect(),
        );
        let logins = list_of(&sub(ctx, "login.list", json!({})).await?, "items");
        doc.insert(
            "logins".into(),
            logins
                .iter()
                .map(|l| {
                    let mut out = pick(l, &["site", "username", "allowPlain", "keyPath"]);
                    // Des identifiants ont toujours un mot de passe (ou une phrase de passe).
                    out.insert("hasPassword".into(), json!(true));
                    Value::Object(out)
                })
                .collect(),
        );
        let keys = list_of(&sub(ctx, "hostkey.list", json!({})).await?, "items");
        doc.insert(
            "hostKeys".into(),
            keys.iter()
                .map(|k| Value::Object(pick(k, &["host", "port", "algorithm", "fingerprint"])))
                .collect(),
        );
    }
    if groups.contains(&Group::Library) {
        let entries = ctx.engine.library_annotated().await?;
        doc.insert(
            "library".into(),
            entries
                .iter()
                // Sans empreinte ni adresse, une entrée ne se retrouverait pas.
                .filter(|e| e.sha256.is_some() || e.url.is_some())
                .map(|e| {
                    json!({
                        "sha256": e.sha256,
                        "url": e.url,
                        "name": e.display_name,
                        "tags": e.tags,
                        "note": e.note,
                    })
                })
                .collect(),
        );
    }
    Ok(json!({"document": doc}))
}

/// Ce que l'import fait d'un élément.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Add,
    Replace,
    Same,
    Skip,
    /// Refusé par le moteur à l'écriture (`apply` seulement).
    Failed,
}

impl Action {
    fn as_str(self) -> &'static str {
        match self {
            Action::Add => "add",
            Action::Replace => "replace",
            Action::Same => "same",
            Action::Skip => "skip",
            Action::Failed => "failed",
        }
    }
}

/// Un élément de l'aperçu ou du résultat.
struct Item {
    group: Group,
    kind: &'static str,
    name: String,
    action: Action,
    /// Code de la raison d'un `skip` (`DIR_MISSING`…) ou d'un `failed` (code d'erreur).
    reason: Option<&'static str>,
    /// Texte du moteur, pour une valeur refusée.
    detail: Option<String>,
    /// Champs changés d'un `replace` : `{field, from, to}`.
    changes: Vec<Value>,
    warnings: Vec<&'static str>,
    /// L'élément tel qu'il sera écrit (commande et programme compris, pour les revoir).
    value: Value,
}

impl Item {
    fn new(group: Group, kind: &'static str, name: impl Into<String>) -> Item {
        Item {
            group,
            kind,
            name: name.into(),
            action: Action::Same,
            reason: None,
            detail: None,
            changes: Vec::new(),
            warnings: Vec::new(),
            value: Value::Null,
        }
    }

    fn skip(mut self, reason: &'static str, detail: Option<String>) -> Item {
        self.action = Action::Skip;
        self.reason = Some(reason);
        self.detail = detail;
        self
    }

    fn warn(&mut self, warning: Option<&'static str>) {
        if let Some(w) = warning
            && !self.warnings.contains(&w)
        {
            self.warnings.push(w);
        }
    }

    fn to_json(&self) -> Value {
        json!({
            "group": self.group.as_str(),
            "kind": self.kind,
            "name": self.name,
            "action": self.action.as_str(),
            "reason": self.reason,
            "detail": self.detail,
            "changes": self.changes,
            "warnings": self.warnings,
            "value": self.value,
        })
    }

    /// À écrire ?
    fn writes(&self) -> bool {
        matches!(self.action, Action::Add | Action::Replace)
    }
}

/// Aperçu ou résultat d'un import.
#[derive(Default)]
struct Report {
    items: Vec<Item>,
    to_enter: Vec<Value>,
    /// Entrées de la bibliothèque sans correspondante sur cette machine.
    ignored: u64,
}

/// Valeurs égales, les nombres comparés par leur valeur (`1` et `1.0`).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

/// Champs de `fields` qui diffèrent : `{field, from, to}`.
fn diff(local: &Value, imported: &Value, fields: &[&str]) -> Vec<Value> {
    fields
        .iter()
        .filter_map(|f| {
            let from = local.get(*f).unwrap_or(&Value::Null);
            let to = imported.get(*f).unwrap_or(&Value::Null);
            (!same(from, to)).then(|| json!({"field": f, "from": from, "to": to}))
        })
        .collect()
}

/// Chemin écrit pour l'autre système : lettre de lecteur ou `\\serveur` sous Linux, `/…`
/// sous Windows.
fn other_system(path: &str) -> bool {
    let bytes = path.as_bytes();
    let windows = (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/'))
        || path.starts_with("\\\\");
    if cfg!(windows) {
        path.starts_with('/')
    } else {
        windows
    }
}

/// Avertissement d'un chemin : d'un autre système, ou absent de cette machine.
fn path_warning(path: &str) -> Option<&'static str> {
    if other_system(path) {
        Some("PATH_OTHER_SYSTEM")
    } else if Path::new(path).is_absolute() && !Path::new(path).exists() {
        Some("PATH_MISSING")
    } else {
        None
    }
}

/// Raison d'écarter un dossier de destination : le moteur n'accepte qu'un dossier existant.
fn dir_refusal(path: &str) -> Option<&'static str> {
    if other_system(path) {
        Some("PATH_OTHER_SYSTEM")
    } else if !(Path::new(path).is_absolute() && Path::new(path).is_dir()) {
        Some("DIR_MISSING")
    } else {
        None
    }
}

/// Écrit un élément ; un refus le rend `failed`, avec son code et le texte du moteur.
async fn write(ctx: &mut Ctx, item: &mut Item, method: &str, params: Value) -> Option<Value> {
    match sub(ctx, method, params).await {
        Ok(result) => Some(result),
        Err(e) => {
            item.action = Action::Failed;
            item.reason = Some(e.data_code);
            item.detail = Some(e.message);
            None
        }
    }
}

/// Liste `key` du document : absente, vide ; autre chose qu'une liste, refusée.
fn doc_list<'d>(doc: &'d Map<String, Value>, key: &str) -> Result<&'d [Value], RpcError> {
    match doc.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(items)) => Ok(items),
        Some(_) => Err(RpcError::invalid_params(format!(
            "document.{key} : liste attendue"
        ))),
    }
}

/// Nom (texte non vide) d'un élément du document.
fn name_field(value: &Value, field: &str) -> Option<String> {
    value
        .get(field)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned)
}

/// `settings.import` : aperçu, ou import avec `apply`.
pub(super) async fn import(ctx: &mut Ctx, params: Map<String, Value>) -> Result<Value, RpcError> {
    let doc = match params.get("document") {
        Some(Value::Object(doc)) => doc,
        _ => return Err(RpcError::invalid_params("document : objet attendu")),
    };
    let size = serde_json::to_vec(doc).map_or(usize::MAX, |b| b.len());
    if size > MAX_DOCUMENT {
        return Err(RpcError::invalid_params(format!(
            "document de plus de {} Mio",
            MAX_DOCUMENT >> 20
        )));
    }
    if doc.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(unsupported(format!(
            "ce n'est pas un fichier de réglages d'AuroDownloader (format {FORMAT} attendu)"
        )));
    }
    match doc.get("version").and_then(Value::as_u64) {
        Some(v) if v > VERSION => {
            return Err(unsupported(format!(
                "fichier de réglages en version {v}, écrit par une version plus récente \
                 d'AuroDownloader (ce moteur lit la version {VERSION})"
            )));
        }
        Some(v) if v >= 1 => {}
        _ => {
            return Err(RpcError::invalid_params(
                "document.version : entier attendu",
            ));
        }
    }
    let groups = groups_param(&params)?;
    let without = without_param(&params)?;
    let project_dir = project_dir_param(&params)?;
    let apply = match params.get("apply") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(RpcError::invalid_params("apply : booléen attendu")),
    };
    // Toutes les listes vérifiées avant de rien écrire.
    for key in [
        "schedules",
        "queues",
        "rules",
        "projects",
        "notify",
        "logins",
        "hostKeys",
        "library",
    ] {
        doc_list(doc, key)?;
    }
    let settings_map = match doc.get("settings") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(map)) => map.clone(),
        Some(_) => {
            return Err(RpcError::invalid_params(
                "document.settings : objet attendu",
            ));
        }
    };
    let mut report = Report::default();
    if groups.contains(&Group::Engine) {
        import_schedules(ctx, doc, apply, &mut report).await?;
        import_queues(ctx, doc, apply, &mut report).await?;
        import_settings(ctx, &settings_map, apply, &mut report).await?;
        import_proxy(ctx, &settings_map, apply, &mut report).await?;
        import_scan(ctx, &settings_map, without.scan, apply, &mut report).await?;
    }
    if groups.contains(&Group::Rules) {
        import_rules(ctx, doc, without.rules, apply, &mut report).await?;
        let engine_queues = groups.contains(&Group::Engine);
        let dir = project_dir.as_deref();
        import_projects(ctx, doc, engine_queues, dir, apply, &mut report).await?;
    }
    if groups.contains(&Group::Accounts) {
        import_notify(ctx, doc, apply, &mut report).await?;
        import_logins(ctx, doc, apply, &mut report).await?;
        import_host_keys(ctx, doc, apply, &mut report).await?;
    }
    if groups.contains(&Group::Library) {
        import_library(ctx, doc, apply, &mut report).await?;
    }
    Ok(json!({
        "items": report.items.iter().map(Item::to_json).collect::<Vec<_>>(),
        "toEnter": report.to_enter,
        "ignored": report.ignored,
        "applied": apply,
    }))
}

fn unsupported(message: String) -> RpcError {
    RpcError::new(-32049, "IMPORT_UNSUPPORTED", message)
}

/// Plages horaires, par nom. Une plage à action de fin (veille, extinction) arrive
/// désactivée.
async fn import_schedules(
    ctx: &mut Ctx,
    doc: &Map<String, Value>,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    let local = list_of(&sub(ctx, "schedule.list", json!({})).await?, "items");
    for imported in doc_list(doc, "schedules")? {
        let Some(name) = name_field(imported, "name") else {
            report
                .items
                .push(Item::new(Group::Engine, "schedule", "").skip("INVALID", None));
            continue;
        };
        let mut item = Item::new(Group::Engine, "schedule", &name);
        let rules = match crate::schedule::Rules::from_json(&imported["rules"]) {
            Ok(rules) => rules,
            Err(e) => {
                report.items.push(item.skip("INVALID", Some(e)));
                continue;
            }
        };
        let enabled = imported["enabled"].as_bool().unwrap_or(true);
        let mut value = json!({"name": name, "enabled": enabled, "rules": rules.to_json()});
        let existing = local.iter().find(|s| s["name"] == json!(name));
        if let Some(existing) = existing
            && diff(existing, &value, &["enabled", "rules"]).is_empty()
        {
            item.value = value;
            report.items.push(item);
            continue;
        }
        if enabled && rules.on_done != crate::schedule::EndAction::None {
            value["enabled"] = json!(false);
            item.warn(Some("END_ACTION_DISABLED"));
        }
        match existing {
            // Désactivée ici aussi : rien à changer.
            Some(existing) if diff(existing, &value, &["enabled", "rules"]).is_empty() => {
                item.value = value;
                report.items.push(item);
                continue;
            }
            Some(existing) => {
                item.action = Action::Replace;
                item.changes = diff(existing, &value, &["enabled", "rules"]);
                value["scheduleId"] = existing["scheduleId"].clone();
            }
            None => item.action = Action::Add,
        }
        if apply {
            write(ctx, &mut item, "schedule.set", value.clone()).await;
        }
        if let Some(v) = value.as_object_mut() {
            v.remove("scheduleId");
        }
        item.value = value;
        report.items.push(item);
    }
    Ok(())
}

/// Files d'attente, par nom ; leur plage par son nom.
async fn import_queues(
    ctx: &mut Ctx,
    doc: &Map<String, Value>,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    let local = list_of(&sub(ctx, "queue.list", json!({})).await?, "items");
    let schedules = list_of(&sub(ctx, "schedule.list", json!({})).await?, "items");
    // Plages ajoutées par l'aperçu, qui n'ont pas encore d'identifiant.
    let incoming: Vec<String> = doc_list(doc, "schedules")?
        .iter()
        .filter_map(|s| name_field(s, "name"))
        .collect();
    for imported in doc_list(doc, "queues")? {
        let Some(name) = name_field(imported, "name") else {
            report
                .items
                .push(Item::new(Group::Engine, "queue", "").skip("INVALID", None));
            continue;
        };
        let mut item = Item::new(Group::Engine, "queue", &name);
        let max_active = &imported["maxActive"];
        let limit = &imported["speedLimitBps"];
        if !(max_active.is_null() || max_active.as_u64().is_some_and(|n| n >= 1))
            || !(limit.is_null() || limit.as_u64().is_some_and(|n| n >= 1))
        {
            report.items.push(item.skip(
                "INVALID",
                Some("maxActive, speedLimitBps : entiers positifs".into()),
            ));
            continue;
        }
        let schedule_name = imported["schedule"].as_str().map(str::to_owned);
        // Plage inconnue : la file est importée sans elle, avec un avertissement.
        let (schedule_id, schedule) = match &schedule_name {
            None => (Value::Null, Value::Null),
            Some(s) => {
                let id = schedules
                    .iter()
                    .find(|x| x["name"] == json!(s))
                    .map_or(Value::Null, |x| x["scheduleId"].clone());
                let known = !id.is_null() || (!apply && incoming.contains(s));
                if !known {
                    item.warn(Some("SCHEDULE_MISSING"));
                }
                (id, if known { json!(s) } else { Value::Null })
            }
        };
        let value = json!({
            "name": name,
            "maxActive": if max_active.is_null() { json!(3) } else { max_active.clone() },
            "speedLimitBps": limit,
            "schedule": schedule,
        });
        let existing = local.iter().find(|q| q["name"] == json!(name));
        let fields = ["maxActive", "speedLimitBps", "schedule"];
        match existing {
            Some(existing) => {
                let mut current = existing.clone();
                current["schedule"] =
                    field_of(&schedules, "scheduleId", &existing["scheduleId"], "name");
                item.changes = diff(&current, &value, &fields);
                if item.changes.is_empty() {
                    item.value = value;
                    report.items.push(item);
                    continue;
                }
                item.action = Action::Replace;
                if apply {
                    let params = json!({
                        "queueId": existing["queueId"],
                        "maxActive": value["maxActive"],
                        "speedLimitBps": value["speedLimitBps"],
                        "scheduleId": schedule_id,
                    });
                    write(ctx, &mut item, "queue.update", params).await;
                }
            }
            None => {
                item.action = Action::Add;
                if apply {
                    let params = json!({
                        "name": name,
                        "maxActive": value["maxActive"],
                        "speedLimitBps": value["speedLimitBps"],
                        "scheduleId": schedule_id,
                    });
                    write(ctx, &mut item, "queue.create", params).await;
                }
            }
        }
        item.value = value;
        report.items.push(item);
    }
    Ok(())
}

/// Réglage importé tel quel par `settings.set` ou `limits.set`.
fn importable_setting(key: &str) -> bool {
    match Flag::from_key(key) {
        Some(Flag::RemoteEnabled | Flag::RemoteAllowPrivate) => false,
        Some(_) => true,
        None => [
            settings::DOWNLOAD_DIR,
            settings::TORRENT_RATIO,
            settings::TORRENT_SEED_LIMIT,
            settings::LOGS_LEVEL,
            settings::HISTORY_KEEP_DAYS,
            settings::DOWNLOAD_LIMIT,
            settings::UPLOAD_LIMIT,
        ]
        .contains(&key),
    }
}

/// Réglage jamais importé, même écrit à la main dans le fichier.
fn never_imported(key: &str) -> bool {
    key.starts_with("remote.")
        || key == settings::TORRENT_INTERFACE
        || key == settings::VAULT_NAMESPACE
        || key == settings::PROXY_SECRET
        || key == "scan.virustotalKey"
}

/// Champs du proxy et de l'antivirus, traités à part.
fn grouped_setting(key: &str) -> bool {
    PROXY_FIELDS.iter().any(|f| key == format!("proxy.{f}"))
        || SCAN_FIELDS.iter().any(|f| key == format!("scan.{f}"))
        || key == "proxy.hasPassword"
        || key == "scan.hasVirustotalKey"
}

/// Valeur d'un réglage, vérifiée comme `settings.set` et `limits.set` le feront.
fn check_setting(key: &str, value: &Value) -> Result<(), String> {
    if Flag::from_key(key).is_some() {
        return if value.is_boolean() {
            Ok(())
        } else {
            Err("oui ou non attendu".into())
        };
    }
    let ok = match key {
        settings::DOWNLOAD_DIR => value.is_null() || value.is_string(),
        settings::TORRENT_RATIO => {
            value.is_null() || value.as_f64().is_some_and(|r| r.is_finite() && r >= 0.0)
        }
        settings::TORRENT_SEED_LIMIT => {
            value.is_null()
                || value
                    .as_u64()
                    .is_some_and(|s| s <= settings::SEED_LIMIT_MAX_S)
        }
        settings::LOGS_LEVEL => value
            .as_str()
            .is_some_and(|l| crate::logs::Level::parse(l).is_some()),
        settings::HISTORY_KEEP_DAYS => {
            value.is_null()
                || value
                    .as_u64()
                    .is_some_and(|d| (1..=settings::HISTORY_KEEP_DAYS_MAX).contains(&d))
        }
        settings::DOWNLOAD_LIMIT | settings::UPLOAD_LIMIT => {
            value.is_null() || value.as_u64().is_some_and(|n| n > 0)
        }
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("{key} : valeur refusée"))
    }
}

/// Réglages du moteur, par clé.
async fn import_settings(
    ctx: &mut Ctx,
    values: &Map<String, Value>,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    let mut local = sub(ctx, "settings.get", json!({})).await?["values"].clone();
    let limits = sub(ctx, "limits.get", json!({})).await?;
    local[settings::DOWNLOAD_LIMIT] = limits["downloadBps"].clone();
    local[settings::UPLOAD_LIMIT] = limits["uploadBps"].clone();
    for (key, value) in values {
        if grouped_setting(key) {
            continue;
        }
        let mut item = Item::new(Group::Engine, "setting", key);
        item.value = value.clone();
        if never_imported(key) {
            report.items.push(item.skip("NOT_IMPORTED", None));
            continue;
        }
        if !importable_setting(key) {
            report.items.push(item.skip("UNKNOWN_SETTING", None));
            continue;
        }
        if let Err(e) = check_setting(key, value) {
            report.items.push(item.skip("INVALID", Some(e)));
            continue;
        }
        if key == settings::DOWNLOAD_DIR
            && let Some(reason) = value.as_str().and_then(dir_refusal)
        {
            report.items.push(item.skip(reason, None));
            continue;
        }
        let current = local.get(key).unwrap_or(&Value::Null);
        if same(current, value) {
            report.items.push(item);
            continue;
        }
        // Conservation plus courte qu'ici (audit de la phase 9, P1) : la purge suivante
        // effacerait des entrées de la bibliothèque sans retour ; à régler à la main.
        if key == settings::HISTORY_KEEP_DAYS && shortens_library(current, value) {
            report.items.push(item.skip("KEEP_DAYS_SHORTER", None));
            continue;
        }
        item.action = Action::Replace;
        item.changes = vec![json!({"field": key, "from": current, "to": value})];
        if apply {
            let (method, params) = match key.as_str() {
                settings::DOWNLOAD_LIMIT => ("limits.set", json!({"downloadBps": value})),
                settings::UPLOAD_LIMIT => ("limits.set", json!({"uploadBps": value})),
                _ => ("settings.set", json!({"values": {key.as_str(): value}})),
            };
            write(ctx, &mut item, method, params).await;
        }
        report.items.push(item);
    }
    Ok(())
}

/// La durée de conservation `imported` est-elle plus courte que `local` (`null` : tout
/// garder) ?
fn shortens_library(local: &Value, imported: &Value) -> bool {
    match (local.as_u64(), imported.as_u64()) {
        (_, None) => false,
        (None, Some(_)) => true,
        (Some(mine), Some(theirs)) => theirs < mine,
    }
}

/// Proxy (un élément) ; son mot de passe, s'il en avait un, à saisir.
async fn import_proxy(
    ctx: &mut Ctx,
    values: &Map<String, Value>,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    if !PROXY_FIELDS
        .iter()
        .any(|f| values.contains_key(&format!("proxy.{f}")))
    {
        return Ok(());
    }
    let field = |f: &str| {
        values
            .get(&format!("proxy.{f}"))
            .cloned()
            .unwrap_or(Value::Null)
    };
    let value = json!({
        "mode": field("mode"),
        "url": field("url"),
        "exceptions": if field("exceptions").is_null() { json!([]) } else { field("exceptions") },
        "username": field("username"),
    });
    let mut item = Item::new(Group::Engine, "proxy", "proxy");
    item.value = value.clone();
    let checked = (|| {
        use crate::net::proxy::{Mode, Settings};
        let text = |v: &Value| -> Result<Option<String>, String> {
            match v {
                Value::Null => Ok(None),
                Value::String(s) => Ok(Some(s.clone())),
                _ => Err("texte attendu".to_owned()),
            }
        };
        let mode = value["mode"]
            .as_str()
            .and_then(Mode::parse)
            .ok_or("mode : system, none ou manual")?;
        let exceptions = value["exceptions"]
            .as_array()
            .and_then(|l| {
                l.iter()
                    .map(|e| e.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
            })
            .ok_or("exceptions : liste de textes")?;
        let settings = Settings {
            mode,
            url: text(&value["url"])?,
            exceptions,
            username: text(&value["username"])?,
        };
        crate::net::proxy::validate(&settings).map(|()| mode)
    })();
    let mode = match checked {
        Ok(mode) => mode,
        Err(e) => {
            report.items.push(item.skip("INVALID", Some(e)));
            return Ok(());
        }
    };
    let local = sub(ctx, "proxy.get", json!({})).await?;
    if values.get("proxy.hasPassword") == Some(&json!(true))
        && mode == crate::net::proxy::Mode::Manual
        && local["hasPassword"] != json!(true)
    {
        report.to_enter.push(json!({"kind": "proxyPassword"}));
    }
    item.changes = diff(&local, &value, &PROXY_FIELDS);
    if !item.changes.is_empty() {
        item.action = Action::Replace;
        if apply {
            write(ctx, &mut item, "proxy.set", value).await;
        }
    }
    report.items.push(item);
    Ok(())
}

/// Antivirus (un élément) : un programme `custom` laisse l'analyse désactivée ; la clé
/// VirusTotal, s'il y en avait une, à saisir.
async fn import_scan(
    ctx: &mut Ctx,
    values: &Map<String, Value>,
    without: bool,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    let mut value = Map::new();
    for f in SCAN_FIELDS {
        if let Some(v) = values.get(&format!("scan.{f}")) {
            value.insert(f.to_owned(), v.clone());
        }
    }
    if value.is_empty() {
        return Ok(());
    }
    let mut item = Item::new(Group::Engine, "scan", "scan");
    item.value = Value::Object(value.clone());
    if without {
        report.items.push(item.skip("NOT_ON_THIS_DEVICE", None));
        return Ok(());
    }
    let parsed = crate::scan::Settings::from_json(
        &Value::Object(value.clone()),
        &crate::scan::Settings::default(),
    );
    let parsed = match parsed {
        Ok(parsed) => parsed,
        Err(e) => {
            report.items.push(item.skip("INVALID", Some(e)));
            return Ok(());
        }
    };
    let mut value = parsed.to_json();
    let local = sub(ctx, "scan.get", json!({})).await?;
    if values.get("scan.hasVirustotalKey") == Some(&json!(true))
        && local["hasVirustotalKey"] != json!(true)
    {
        report.to_enter.push(json!({"kind": "virustotalKey"}));
    }
    if let Some(program) = value["program"].as_str() {
        item.warn(path_warning(program));
    }
    if diff(&local, &value, &SCAN_FIELDS).is_empty() {
        item.value = value;
        report.items.push(item);
        return Ok(());
    }
    if parsed.antivirus == Some(crate::scan::Antivirus::Custom) && parsed.enabled {
        value["enabled"] = json!(false);
        item.warn(Some("ANTIVIRUS_DISABLED"));
    }
    item.changes = diff(&local, &value, &SCAN_FIELDS);
    if !item.changes.is_empty() {
        item.action = Action::Replace;
        if apply {
            write(ctx, &mut item, "scan.set", value.clone()).await;
        }
    }
    item.value = value;
    report.items.push(item);
    Ok(())
}

/// Règles de rangement, par nom (sans nom : par leur contenu). Ajoutées à la fin de la
/// liste ; une commande de fin arrive désactivée, une archive extraite n'est pas mise à la
/// corbeille, et le rangement selon l'âge reste celui de la règle d'ici. Une seule écriture,
/// la liste entière.
/// Avec `without`, aucune n'est lue ni écrite : toutes rendues `skip`.
async fn import_rules(
    ctx: &mut Ctx,
    doc: &Map<String, Value>,
    without: bool,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    if without {
        for imported in doc_list(doc, "rules")? {
            let mut raw = imported.clone();
            if let Some(rule) = raw.as_object_mut() {
                rule.remove("ruleId");
            }
            let name = imported["name"].as_str().unwrap_or("").trim().to_owned();
            let mut item = Item::new(Group::Rules, "rule", &name);
            item.value = raw;
            report.items.push(item.skip("NOT_ON_THIS_DEVICE", None));
        }
        return Ok(());
    }
    let local = list_of(&sub(ctx, "rules.list", json!({})).await?, "rules");
    let mut merged: Vec<Value> = local.clone();
    let first = report.items.len();
    for imported in doc_list(doc, "rules")? {
        let mut raw = imported.clone();
        if let Some(rule) = raw.as_object_mut() {
            rule.remove("ruleId");
        }
        let name = imported["name"].as_str().unwrap_or("").trim().to_owned();
        let mut item = Item::new(Group::Rules, "rule", &name);
        let rule = match crate::rules::Rule::from_json(&raw) {
            Ok(rule) => rule,
            Err(e) => {
                // Un chemin de l'autre système (`/srv/…` sous Windows) n'est pas un chemin
                // absolu ici : la raison est celle-là.
                let actions = &raw["actions"];
                let foreign = [&actions["folder"], &actions["command"]["program"]]
                    .iter()
                    .any(|p| p.as_str().is_some_and(other_system));
                let reason = if foreign {
                    "PATH_OTHER_SYSTEM"
                } else {
                    "INVALID"
                };
                item.value = raw;
                report.items.push(item.skip(reason, Some(e)));
                continue;
            }
        };
        let mut value = rule.to_json(true);
        if let Some(v) = value.as_object_mut() {
            v.remove("ruleId");
        }
        let fields = ["match", "actions"];
        // Mise à la corbeille des archives extraites (audit de la phase 10, Q3) : jamais
        // activée par un fichier, à cocher à la main ; gardée si la règle d'ici l'a déjà.
        let trashes = |r: &Value| r["actions"]["extract"]["trash"] == json!(true);
        let mut without_trash = value.clone();
        if trashes(&value) {
            without_trash["actions"]["extract"]["trash"] = json!(false);
        }
        // Rangement selon l'âge (SPEC §7.33) : jamais activé ni changé par un fichier ; la
        // règle d'ici garde le sien.
        let wanted_age = value["actions"]["age"].take();
        without_trash["actions"]["age"] = Value::Null;
        let position = merged.iter().position(|r| {
            let mut r = r.clone();
            r["actions"]["age"] = Value::Null;
            if name.is_empty() {
                r["name"] == json!("")
                    && (diff(&r, &value, &fields).is_empty()
                        || diff(&r, &without_trash, &fields).is_empty())
            } else {
                r["name"] == json!(name)
            }
        });
        if trashes(&value) && !position.is_some_and(|i| trashes(&merged[i])) {
            value = without_trash;
            item.warn(Some("TRASH_DISABLED"));
        }
        value["actions"]["age"] =
            position.map_or(Value::Null, |i| merged[i]["actions"]["age"].clone());
        if !wanted_age.is_null() && wanted_age != value["actions"]["age"] {
            item.warn(Some("AGE_NOT_IMPORTED"));
        }
        if let Some(command) = &rule.actions.command {
            item.warn(path_warning(&command.program));
        }
        if let Some(folder) = &rule.actions.folder {
            item.warn(path_warning(folder));
        }
        if let Some(i) = position
            && diff(&merged[i], &value, &fields).is_empty()
        {
            item.value = value;
            report.items.push(item);
            continue;
        }
        if rule.actions.command.is_some() && rule.enabled {
            value["enabled"] = json!(false);
            item.warn(Some("COMMAND_DISABLED"));
        }
        match position {
            Some(i) => {
                item.action = Action::Replace;
                item.changes = diff(&merged[i], &value, &["enabled", "match", "actions"]);
                let id = merged[i]["ruleId"].clone();
                merged[i] = value.clone();
                merged[i]["ruleId"] = id;
            }
            None => {
                item.action = Action::Add;
                merged.push(value.clone());
            }
        }
        item.value = value;
        report.items.push(item);
    }
    if apply
        && report.items[first..].iter().any(Item::writes)
        && let Err(e) = sub(ctx, "rules.set", json!({"rules": merged})).await
    {
        for item in report.items[first..].iter_mut().filter(|i| i.writes()) {
            item.action = Action::Failed;
            item.reason = Some(e.data_code);
            item.detail = Some(e.message.clone());
        }
    }
    Ok(())
}

/// Projets, par nom ; un projet programmé arrive en pause. Sa file par son nom. Avec
/// `project_dir`, chacun va dans un sous-dossier à son nom nettoyé de ce dossier, créé à
/// l'écriture par `project.set` (`subDir`).
async fn import_projects(
    ctx: &mut Ctx,
    doc: &Map<String, Value>,
    engine_queues: bool,
    project_dir: Option<&str>,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    let local = list_of(&sub(ctx, "project.list", json!({})).await?, "items");
    let queues = list_of(&sub(ctx, "queue.list", json!({})).await?, "items");
    // Files ajoutées par l'aperçu, sans identifiant encore.
    let incoming: Vec<String> = if engine_queues && !apply {
        doc_list(doc, "queues")?
            .iter()
            .filter_map(|q| name_field(q, "name"))
            .collect()
    } else {
        Vec::new()
    };
    let mut fields: Vec<&str> = PROJECT_FIELDS[1..].to_vec();
    fields.push("queue");
    for imported in doc_list(doc, "projects")? {
        let Some(name) = name_field(imported, "name") else {
            report
                .items
                .push(Item::new(Group::Rules, "project", "").skip("INVALID", None));
            continue;
        };
        let mut item = Item::new(Group::Rules, "project", &name);
        let mut params = Map::new();
        for f in PROJECT_FIELDS {
            if let Some(v) = imported.get(f) {
                params.insert(f.to_owned(), v.clone());
            }
        }
        params.insert("name".into(), json!(name));
        let mut value = Value::Object(params.clone());
        value["queue"] = imported.get("queue").cloned().unwrap_or(Value::Null);
        item.value = value.clone();
        if let Err(e) = super::methods::check_project(Value::Object(params.clone())) {
            report.items.push(item.skip("INVALID", Some(e.message)));
            continue;
        }
        if let Some(dir) = project_dir {
            let sub =
                crate::net::filename::sanitize(&name, crate::net::filename::NameRules::native());
            let path = Path::new(dir).join(&sub);
            value["destDir"] = json!(path.to_string_lossy());
            params.insert("destDir".into(), json!(dir));
            params.insert("subDir".into(), json!(sub));
        } else if let Some(reason) = params
            .get("destDir")
            .and_then(Value::as_str)
            .and_then(dir_refusal)
        {
            report.items.push(item.skip(reason, None));
            continue;
        }
        let queue_id = match value["queue"].as_str() {
            None => Value::Null,
            Some(q) => {
                let id = queues
                    .iter()
                    .find(|x| x["name"] == json!(q))
                    .map_or(Value::Null, |x| x["queueId"].clone());
                if id.is_null() && !incoming.iter().any(|n| n == q) {
                    item.warn(Some("QUEUE_MISSING"));
                    value["queue"] = Value::Null;
                }
                id
            }
        };
        let existing = local.iter().find(|p| p["name"] == json!(name));
        if let Some(existing) = existing {
            let mut current = pick(existing, &PROJECT_FIELDS);
            current.insert(
                "queue".into(),
                field_of(&queues, "queueId", &existing["queueId"], "name"),
            );
            let current = Value::Object(current);
            if diff(&current, &value, &fields).is_empty() {
                item.value = value;
                report.items.push(item);
                continue;
            }
            item.action = Action::Replace;
            item.changes = diff(&current, &value, &fields);
            params.insert("projectId".into(), existing["projectId"].clone());
        } else {
            item.action = Action::Add;
        }
        let scheduled = !params.get("schedule").unwrap_or(&Value::Null).is_null();
        let paused = scheduled || imported["paused"] == json!(true);
        if scheduled {
            item.warn(Some("PAUSED"));
        }
        value["paused"] = json!(paused);
        params.insert("paused".into(), json!(paused));
        params.insert("queueId".into(), queue_id);
        if apply {
            write(ctx, &mut item, "project.set", Value::Object(params)).await;
        }
        item.value = value;
        report.items.push(item);
    }
    Ok(())
}

/// Destinations des notifications, par nom. Ajoutée ou changée, elle arrive désactivée ;
/// le jeton qu'elle avait est à saisir (Gotify, qui l'exige, n'est ni créée ni changée sans
/// lui) ; le jeton de cette machine est retiré si le fichier change l'adresse ou le service.
async fn import_notify(
    ctx: &mut Ctx,
    doc: &Map<String, Value>,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    let local = list_of(&sub(ctx, "notify.list", json!({})).await?, "items");
    for imported in doc_list(doc, "notify")? {
        let Some(name) = name_field(imported, "name") else {
            report
                .items
                .push(Item::new(Group::Accounts, "notify", "").skip("INVALID", None));
            continue;
        };
        let mut item = Item::new(Group::Accounts, "notify", &name);
        let mut value = Value::Object(pick(imported, &NOTIFY_FIELDS));
        value["name"] = json!(name);
        // Événements comparés sans leur ordre.
        let sorted = |v: &Value| {
            let mut list: Vec<String> = v
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|e| e.as_str().map(str::to_owned))
                .collect();
            list.sort();
            json!(list)
        };
        if value["events"].is_array() {
            value["events"] = sorted(&value["events"]);
        }
        let kind = value["kind"].as_str().unwrap_or("");
        let valid = crate::store::notify::TargetKind::parse(kind).is_some()
            && value["url"].is_string()
            && value["events"].as_array().is_some_and(|l| {
                l.iter().all(|e| {
                    e.as_str()
                        .and_then(crate::store::notify::NotifyEvent::parse)
                        .is_some()
                })
            })
            && (value["language"].is_null()
                || value["language"]
                    .as_str()
                    .and_then(crate::store::notify::Language::parse)
                    .is_some())
            && [&value["discreet"], &value["enabled"]]
                .iter()
                .all(|v| v.is_null() || v.is_boolean());
        if !valid {
            item.value = value;
            report.items.push(item.skip("INVALID", None));
            continue;
        }
        let gotify = kind == "gotify";
        let had_token = imported["hasToken"] == json!(true);
        let existing = local.iter().find(|t| t["name"] == json!(name));
        let has_token = existing.is_some_and(|t| t["hasToken"] == json!(true));
        let fields = &NOTIFY_FIELDS[1..];
        let current = existing.map(|e| {
            let mut current = e.clone();
            current["events"] = sorted(&e["events"]);
            current
        });
        // Déjà là, identique : laissée telle quelle (son état et son jeton compris).
        if let Some(current) = &current
            && diff(current, &value, fields).is_empty()
        {
            if had_token && !has_token {
                report
                    .to_enter
                    .push(json!({"kind": "notifyToken", "name": name}));
            }
            item.value = value;
            report.items.push(item);
            continue;
        }
        // Le jeton de cette machine ne part jamais vers une autre adresse (ou un autre
        // service) venue du fichier : il est retiré, à saisir de nouveau.
        let moved = current.as_ref().is_some_and(|c| {
            has_token && (!same(&c["url"], &value["url"]) || !same(&c["kind"], &value["kind"]))
        });
        let keeps_token = has_token && !moved;
        let needs_token = (had_token || moved) && !keeps_token;
        if needs_token {
            report
                .to_enter
                .push(json!({"kind": "notifyToken", "name": name}));
        }
        if needs_token && gotify {
            // Gotify exige son jeton : ni créée ni changée sans lui.
            item.value = value;
            report.items.push(item.skip("TOKEN_NEEDED", None));
            continue;
        }
        // Toute destination ajoutée ou changée par un fichier arrive désactivée : les
        // événements (noms de fichiers) ne partent vers son adresse qu'une fois activée par
        // l'utilisateur (décision du 2026-12-17).
        if value["enabled"] != json!(false) {
            value["enabled"] = json!(false);
            item.warn(Some("NOTIFY_DISABLED"));
        }
        if needs_token {
            item.warn(Some("TOKEN_NEEDED"));
        }
        match (existing, &current) {
            (Some(existing), Some(current)) => {
                item.changes = diff(current, &value, fields);
                if moved {
                    item.changes
                        .push(json!({"field": "token", "from": "…", "to": null}));
                }
                // Désactivée ici aussi : rien à changer.
                if item.changes.is_empty() {
                    item.warnings.clear();
                    item.value = value;
                    report.items.push(item);
                    continue;
                }
                item.action = Action::Replace;
                if apply {
                    let mut params = strip_nulls(value.clone());
                    params["targetId"] = existing["targetId"].clone();
                    if moved {
                        params["token"] = Value::Null;
                    }
                    write(ctx, &mut item, "notify.set", params).await;
                }
            }
            _ => {
                item.action = Action::Add;
                if apply {
                    write(ctx, &mut item, "notify.set", strip_nulls(value.clone())).await;
                }
            }
        }
        item.value = value;
        report.items.push(item);
    }
    Ok(())
}

/// Champs à `null` retirés (laissés à leur valeur par défaut, ou inchangés).
fn strip_nulls(mut value: Value) -> Value {
    if let Some(map) = value.as_object_mut() {
        map.retain(|_, v| !v.is_null());
    }
    value
}

/// Identifiants de sites, par site : jamais créés sans leur mot de passe (liste « à
/// saisir ») ; ceux de la machine prennent le nom d'utilisateur et la clé du fichier.
async fn import_logins(
    ctx: &mut Ctx,
    doc: &Map<String, Value>,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    let local = list_of(&sub(ctx, "login.list", json!({})).await?, "items");
    let fields = ["username", "allowPlain", "keyPath"];
    for imported in doc_list(doc, "logins")? {
        let (Some(site), Some(username)) = (
            name_field(imported, "site"),
            name_field(imported, "username"),
        ) else {
            report
                .items
                .push(Item::new(Group::Accounts, "login", "").skip("INVALID", None));
            continue;
        };
        let mut item = Item::new(Group::Accounts, "login", &site);
        let existing = local.iter().find(|l| l["site"] == json!(site));
        // Un import n'autorise jamais l'envoi en clair d'un mot de passe (audit de la
        // phase 9, P3 ; SPEC §7.22) : la valeur de cette machine reste, `false` sinon.
        let local_plain = existing.is_some_and(|l| l["allowPlain"] == json!(true));
        let wanted_plain = imported["allowPlain"].as_bool().unwrap_or(false);
        let allow_plain = wanted_plain && local_plain;
        if wanted_plain && !local_plain {
            item.warn(Some("PLAIN_NOT_IMPORTED"));
        }
        let key_path = imported["keyPath"].as_str().map(str::to_owned);
        let value = json!({
            "site": site,
            "username": username,
            "allowPlain": allow_plain,
            "keyPath": key_path,
        });
        item.value = value.clone();
        if let Some(path) = &key_path {
            item.warn(path_warning(path));
        }
        let to_enter = json!({
            "kind": "login",
            "site": site,
            "username": username,
            "allowPlain": allow_plain,
            "keyPath": key_path,
        });
        let Some(existing) = existing else {
            report.to_enter.push(to_enter);
            report.items.push(item.skip("PASSWORD_NEEDED", None));
            continue;
        };
        item.changes = diff(existing, &value, &fields);
        if item.changes.is_empty() {
            report.items.push(item);
            continue;
        }
        // Passer d'un mot de passe à une clé, ou l'inverse, demande le secret de l'autre.
        if existing["keyPath"].is_null() != key_path.is_none() {
            item.changes.clear();
            report.to_enter.push(to_enter);
            report.items.push(item.skip("PASSWORD_NEEDED", None));
            continue;
        }
        item.action = Action::Replace;
        if apply {
            let params = json!({
                "loginId": existing["loginId"],
                "site": site,
                "username": username,
                "allowPlain": allow_plain,
                "keyPath": key_path.clone().unwrap_or_default(),
            });
            write(ctx, &mut item, "login.set", params).await;
        }
        report.items.push(item);
    }
    Ok(())
}

/// Clés SSH, par hôte et port : ajoutées seulement si le serveur n'en a pas ; une clé
/// différente de celle acceptée n'est jamais remplacée (section 7.22 : à la main).
async fn import_host_keys(
    ctx: &mut Ctx,
    doc: &Map<String, Value>,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    let local = list_of(&sub(ctx, "hostkey.list", json!({})).await?, "items");
    for imported in doc_list(doc, "hostKeys")? {
        let host = imported["host"].as_str().unwrap_or("").to_ascii_lowercase();
        let port = imported["port"]
            .as_u64()
            .and_then(|p| u16::try_from(p).ok())
            .unwrap_or(0);
        let algorithm = imported["algorithm"].as_str().unwrap_or("");
        let fingerprint = imported["fingerprint"].as_str().unwrap_or("");
        let mut item = Item::new(Group::Accounts, "hostKey", format!("{host}:{port}"));
        item.value = json!({
            "host": host,
            "port": port,
            "algorithm": algorithm,
            "fingerprint": fingerprint,
        });
        let existing = local.iter().find(|k| {
            k["host"].as_str().map(str::to_ascii_lowercase).as_deref() == Some(host.as_str())
                && k["port"] == json!(port)
        });
        match existing {
            Some(k) if k["fingerprint"] == json!(fingerprint) => report.items.push(item),
            Some(_) => report.items.push(item.skip("KEY_DIFFERENT", None)),
            None if host.is_empty() || port == 0 || !fingerprint.starts_with("SHA256:") => {
                report.items.push(item.skip("INVALID", None));
            }
            None => {
                item.action = Action::Add;
                if apply {
                    match ctx
                        .engine
                        .import_host_key(&host, port, algorithm, fingerprint)
                        .await
                    {
                        Ok(true) => {}
                        Ok(false) => item = item.skip("KEY_DIFFERENT", None),
                        Err(e) => {
                            let e = RpcError::from(e);
                            item.action = Action::Failed;
                            item.reason = Some(e.data_code);
                            item.detail = Some(e.message);
                        }
                    }
                }
                report.items.push(item);
            }
        }
    }
    Ok(())
}

/// Tags et notes de la bibliothèque, par SHA-256 sinon par adresse, entrées présentes
/// seulement : tags réunis, note importée si l'entrée n'en a pas.
async fn import_library(
    ctx: &mut Ctx,
    doc: &Map<String, Value>,
    apply: bool,
    report: &mut Report,
) -> Result<(), RpcError> {
    let entries = doc_list(doc, "library")?;
    let key = |e: &Value| {
        (
            e["sha256"].as_str().map(str::to_ascii_lowercase),
            e["url"].as_str().map(str::to_owned),
            // Facultatif (ajouté le 2026-12-17) : départage des copies d'un même fichier.
            e["name"].as_str().map(str::to_owned),
        )
    };
    let keys: Vec<_> = entries.iter().map(key).collect();
    let found = ctx.engine.library_matches(keys).await?;
    for (imported, local) in entries.iter().zip(found) {
        let Some(local) = local else {
            report.ignored += 1;
            continue;
        };
        let mut item = Item::new(Group::Library, "entry", &local.display_name);
        let tags: Option<Vec<String>> = match &imported["tags"] {
            Value::Null => Some(Vec::new()),
            Value::Array(list) => list.iter().map(|t| t.as_str().map(str::to_owned)).collect(),
            _ => None,
        };
        let note = match &imported["note"] {
            Value::Null => Ok(None),
            Value::String(text) => history::clean_note(text),
            _ => Err("note : texte attendu".into()),
        };
        let union = tags
            .ok_or_else(|| "tags : liste de textes attendue".to_owned())
            .and_then(|t| history::clean_tags(&[local.tags.clone(), t].concat()));
        let (union, note) = match (union, note) {
            (Ok(union), Ok(note)) => (union, note),
            (Err(e), _) | (_, Err(e)) => {
                report.items.push(item.skip("INVALID", Some(e)));
                continue;
            }
        };
        item.value = json!({
            "historyId": local.id,
            "sha256": imported["sha256"],
            "url": imported["url"],
            "tags": union,
            "note": local.note.clone().or(note.clone()),
        });
        let mut params = json!({"historyId": local.id});
        if union != local.tags {
            item.changes
                .push(json!({"field": "tags", "from": local.tags, "to": union}));
            params["tags"] = json!(union);
        }
        match (&local.note, &note) {
            (None, Some(note)) => {
                item.changes
                    .push(json!({"field": "note", "from": null, "to": note}));
                params["note"] = json!(note);
            }
            (Some(mine), Some(theirs)) if mine != theirs => item.warn(Some("NOTE_KEPT")),
            _ => {}
        }
        if item.changes.is_empty() {
            if !item.warnings.is_empty() {
                item.warnings.clear();
                item = item.skip("NOTE_KEPT", None);
            }
            report.items.push(item);
            continue;
        }
        item.action = Action::Replace;
        if apply {
            write(ctx, &mut item, "history.update", params).await;
        }
        report.items.push(item);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
