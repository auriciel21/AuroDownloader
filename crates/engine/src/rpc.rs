//! Protocole du moteur : JSON-RPC 2.0, notifications, révision `rev`. Voir SPEC §6.
//!
//! Un message JSON par ligne, dans les deux sens, quel que soit le transport ([`serve`]
//! lit et écrit un flux d'octets). Le transport local (socket Unix, canal nommé Windows)
//! est dans [`local`] ; l'authentification y repose sur les droits du système (SPEC §6.2).
//!
//! Méthodes prises en charge : la liste de la SPEC §6.5 (« Méthodes servies »), tenue à
//! jour là plutôt qu'ici. Les autres méthodes de la SPEC §6.4 répondent « méthode
//! inconnue » jusqu'à leur arrivée.

use serde_json::{Value, json};

use crate::archive::ArchiveError;
use crate::extract::ExtractError;
use crate::io::checksum::Checksum;
use crate::net::NetError;
use crate::scan::virustotal::VtError;
use crate::scheduler::{EngineError, PendingEnd, ScheduleView};
use crate::store::StoreError;
use crate::store::tasks::{QueueRow, TaskRow};

#[cfg(test)]
pub(crate) mod contract;
pub mod local;
mod methods;
mod scope;
mod session;
mod settings_file;
#[cfg(test)]
mod tests;

pub use scope::Scope;
pub use session::{Incoming, Peer, serve, serve_as, serve_messages};

/// Versions du protocole que ce moteur parle, de la plus ancienne à la plus récente.
pub const PROTOCOL_VERSIONS: &[(u32, u32)] = &[(1, 0)];

/// Longueur maximale d'un message reçu : au-delà, la connexion est fermée. Assez pour un
/// `.torrent` de 16 Mio en base64 (`task.add`, SPEC §6.3).
pub const MAX_MESSAGE: usize = 24 << 20;

/// Erreur renvoyée au client (SPEC §6.7) : `code` numérique, `data.code` stable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub data_code: &'static str,
    pub message: String,
    /// Champs ajoutés à `data`, après `code` (`entry` de `ALREADY_DOWNLOADED`).
    pub extra: Option<serde_json::Map<String, Value>>,
}

impl RpcError {
    pub fn new(code: i64, data_code: &'static str, message: impl Into<String>) -> Self {
        RpcError {
            code,
            data_code,
            message: message.into(),
            extra: None,
        }
    }

    /// Ajoute un champ à `data`.
    pub fn with(mut self, key: &str, value: Value) -> Self {
        self.extra
            .get_or_insert_with(serde_json::Map::new)
            .insert(key.to_owned(), value);
        self
    }

    pub fn parse(message: impl Into<String>) -> Self {
        Self::new(-32700, "PARSE_ERROR", message)
    }

    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(-32600, "INVALID_REQUEST", message)
    }

    pub fn method_not_found(method: &str) -> Self {
        Self::new(
            -32601,
            "METHOD_NOT_FOUND",
            format!("méthode inconnue : {method}"),
        )
    }

    pub fn invalid_params(message: impl Into<String>) -> Self {
        Self::new(-32602, "INVALID_PARAMS", message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(-32603, "INTERNAL_ERROR", message)
    }

    /// Méthode ou portée hors de celle de la connexion (SPEC §6.7, §6.9).
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(-32001, "UNAUTHORIZED", message)
    }

    pub fn capability_missing(message: impl Into<String>) -> Self {
        Self::new(-32030, "CAPABILITY_MISSING", message)
    }

    fn to_json(&self) -> Value {
        let mut data = serde_json::Map::new();
        data.insert("code".into(), json!(self.data_code));
        for (key, value) in self.extra.iter().flatten() {
            data.insert(key.clone(), value.clone());
        }
        json!({"code": self.code, "message": self.message, "data": data})
    }
}

impl From<EngineError> for RpcError {
    fn from(e: EngineError) -> Self {
        let message = e.to_string();
        match e {
            EngineError::Store(StoreError::TaskNotFound { .. }) => {
                Self::new(-32010, "TASK_NOT_FOUND", message)
            }
            EngineError::InvalidState { .. } | EngineError::FileChanged => {
                Self::new(-32011, "INVALID_STATE", message)
            }
            EngineError::QueueNotFound(_) => Self::new(-32012, "QUEUE_NOT_FOUND", message),
            EngineError::ProjectNotFound(_) => Self::new(-32039, "PROJECT_NOT_FOUND", message),
            EngineError::ProjectExists(_) => Self::new(-32040, "PROJECT_EXISTS", message),
            EngineError::ProjectBusy(_) => Self::new(-32011, "INVALID_STATE", message),
            EngineError::ScheduleNotFound(_) => Self::new(-32013, "SCHEDULE_NOT_FOUND", message),
            EngineError::LoginNotFound(_) => Self::new(-32014, "LOGIN_NOT_FOUND", message),
            EngineError::NotifyNotFound(_) => Self::new(-32042, "NOTIFY_NOT_FOUND", message),
            EngineError::Url(_) => Self::new(-32020, "URL_INVALID", message),
            EngineError::DestDir(_) => Self::new(-32021, "DEST_NOT_WRITABLE", message),
            EngineError::DestForbidden => Self::new(-32029, "DEST_FORBIDDEN", message),
            EngineError::BadRequest(_) => Self::invalid_params(message),
            EngineError::Vault(_) => Self::new(-32023, "SECRET_UNAVAILABLE", message),
            EngineError::Moving(_) => Self::new(-32011, "INVALID_STATE", message),
            EngineError::FileExists(_) => Self::new(-32024, "FILE_EXISTS", message),
            EngineError::FileMissing(_) => Self::new(-32025, "FILE_MISSING", message),
            EngineError::Move(_) => Self::new(-32026, "MOVE_FAILED", message),
            EngineError::SourceContent => Self::new(-32027, "SOURCE_MISMATCH", message),
            EngineError::SourceMismatch { .. } => Self::new(-32027, "SOURCE_MISMATCH", message),
            EngineError::MirrorRefused(_) => Self::new(-32027, "SOURCE_MISMATCH", message),
            EngineError::SourceUnreachable(crate::net::NetError::AddressForbidden) => {
                Self::new(-32033, "ADDRESS_FORBIDDEN", message)
            }
            EngineError::SourceUnreachable(_) => Self::new(-32028, "SOURCE_UNREACHABLE", message),
            EngineError::NetworkUnusable => Self::new(-32028, "SOURCE_UNREACHABLE", message),
            EngineError::CapabilityMissing(_) => Self::capability_missing(message),
            EngineError::ToolsMissing(_) => Self::new(-32031, "TOOLS_MISSING", message),
            EngineError::Extractor(_) => Self::new(-32032, "EXTRACTOR_FAILED", message),
            EngineError::PluginFailed(_) => Self::new(-32034, "PLUGIN_FAILED", message),
            EngineError::PluginNotFound(_) => Self::new(-32035, "PLUGIN_NOT_FOUND", message),
            EngineError::PluginChoice(_) => Self::new(-32036, "PLUGIN_CHOICE", message),
            EngineError::CrawlBusy(_) => Self::new(-32038, "CRAWL_BUSY", message),
            EngineError::AlreadyDownloaded(_) => Self::new(-32041, "ALREADY_DOWNLOADED", message),
            // Contenu des archives (SPEC §7.25).
            EngineError::Archive(e) => match e {
                ArchiveError::Unsupported(_) => Self::new(-32043, "ARCHIVE_UNSUPPORTED", message),
                ArchiveError::Damaged(_) => Self::new(-32044, "ARCHIVE_DAMAGED", message),
                ArchiveError::AfterDownload(_) => {
                    Self::new(-32045, "ARCHIVE_AFTER_DOWNLOAD", message)
                }
                ArchiveError::Io(ref io) if io.kind() == std::io::ErrorKind::NotFound => {
                    Self::new(-32025, "FILE_MISSING", message)
                }
                ArchiveError::Io(_) => Self::internal(message),
                // Mots de passe des archives (SPEC §7.28, lot 2).
                ArchiveError::BadPassword => Self::new(-32052, "EXTRACT_BAD_PASSWORD", message),
                ArchiveError::Net(
                    e @ (NetError::InvalidUrl(_) | NetError::UnsupportedScheme(_)),
                ) => Self::from(EngineError::Url(e)),
                ArchiveError::Net(e) => Self::from(EngineError::SourceUnreachable(e)),
            },
            // VirusTotal (SPEC §7.26).
            EngineError::ScanNoKey => Self::new(-32046, "SCAN_NO_KEY", message),
            EngineError::VirusTotal(e) => match e {
                VtError::KeyRefused => Self::new(-32047, "SCAN_KEY_REFUSED", message),
                VtError::Limited => Self::new(-32048, "SCAN_RATE_LIMITED", message),
                VtError::Net(e) => Self::from(EngineError::SourceUnreachable(e)),
                VtError::Failed(_) => Self::new(-32028, "SOURCE_UNREACHABLE", message),
            },
            // Extraction (SPEC §7.28).
            EngineError::Extract(e) => match e {
                ExtractError::Archive(e) => Self::from(EngineError::Archive(e)),
                ExtractError::Failed { cause, .. } => Self::new(-32050, "EXTRACT_FAILED", message)
                    .with("cause", json!(cause.as_str())),
                ExtractError::Confirm(bomb) => {
                    Self::new(-32051, "EXTRACT_CONFIRM", message).with("bomb", json!(bomb.as_str()))
                }
                ExtractError::PasswordNeeded => {
                    Self::new(-32053, "EXTRACT_PASSWORD_NEEDED", message)
                }
                ExtractError::Canceled => Self::new(-32011, "INVALID_STATE", message),
            },
            EngineError::ExtractNotFound(_) => Self::new(-32054, "EXTRACT_NOT_FOUND", message),
            EngineError::ExtractBusy(_) => Self::new(-32055, "EXTRACT_BUSY", message),
            EngineError::Store(_) | EngineError::DeleteFile { .. } | EngineError::Stopped => {
                Self::internal(message)
            }
        }
    }
}

/// Réponse JSON-RPC à la requête `id`.
fn response(id: &Value, result: Result<Value, RpcError>) -> Value {
    match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": e.to_json()}),
    }
}

/// Notification du moteur (sans `id`).
fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": method, "params": params})
}

/// Un projet tel que le protocole le décrit (SPEC §7.18 quater).
pub(crate) fn project_json(p: &crate::store::projects::Project) -> Value {
    let s = &p.spec;
    use crate::store::projects::{ProjectKind, Schedule};
    let schedule = s.schedule.map(|sc| match sc {
        Schedule::At { minute, days } => json!({
            "time": crate::schedule::hhmm(minute),
            "days": (1u8..=7).filter(|d| days & (1 << (d - 1)) != 0).collect::<Vec<_>>(),
        }),
        // À intervalle, en minutes (F-47, depuis le 2026-12-04).
        Schedule::Every { minutes } => json!({"every": minutes}),
    });
    json!({
        "projectId": p.id,
        "name": s.name,
        "pageUrl": s.page_url,
        "depth": s.settings.depth,
        "maxPages": s.settings.max_pages,
        "maxBytes": s.settings.max_bytes,
        "exclude": s.settings.exclude,
        "sameFolder": s.settings.same_folder,
        "ignoreRobots": s.settings.ignore_robots,
        "filters": {
            "extensions": s.filters.extensions,
            "regex": s.filters.regex,
            "minSize": s.filters.min_size,
            "maxSize": s.filters.max_size,
        },
        "copySite": s.copy_site,
        "keepTree": s.keep_tree,
        "destDir": s.dest_dir,
        "queueId": s.queue_id,
        "schedule": schedule,
        "newOnly": s.new_only,
        // Flux (F-47, depuis le 2026-12-04) : premiers éléments, dernier passage fini.
        "kind": s.kind.as_str(),
        "firstItems": (s.kind == ProjectKind::Feed).then_some(s.feed_first),
        "feed": (s.kind == ProjectKind::Feed).then(|| json!({
            "found": p.feed.found,
            "error": p.feed.error,
            "checkedAt": p.feed.checked_at,
            // Titre du flux lu (abonnements vidéo, SPEC §7.23, depuis le 2026-12-15).
            "title": p.feed.title,
        })),
        // Abonnements vidéo (SPEC §7.23, depuis le 2026-12-15).
        "feedMode": (s.kind == ProjectKind::Feed)
            .then_some(if s.video.is_some() { "videos" } else { "files" }),
        "video": s.video.as_ref().map(|v| json!({
            "quality": v.quality.as_str(),
            "subtitles": v.subtitles,
        })),
        "titleFilter": s.video.as_ref().and_then(|v| v.title_filter.as_ref()),
        "nextRunAt": p.next_run_at,
        "taskId": p.task_id,
        "lastRunAt": p.last_run_at,
        "lastSkippedAt": p.last_skipped_at,
        "publicOnly": p.public_only,
        // En pause : jamais lancé par son programme (SPEC §7.27, depuis le 2026-12-17).
        "paused": p.paused,
    })
}

/// Résumé d'un envoi de l'extension (SPEC §7.30), comme `linkscan.offered` le porte.
pub(crate) fn offer_summary_json(offer: &crate::linkscan::offer::Summary, rev: u64) -> Value {
    let mut value = json!({
        "offerId": offer.id,
        "pageUrl": offer.page_url,
        "count": offer.count,
        "selection": offer.selection,
        "cut": offer.cut,
        "rev": rev,
    });
    if let Some(title) = &offer.title {
        value["title"] = json!(title);
    }
    value
}

/// Une extraction d'archive (SPEC §7.28) : `path`, le dossier ou le fichier extrait, une
/// fois l'extraction finie.
pub fn extraction_json(e: &crate::store::extractions::Extraction) -> Value {
    use crate::store::extractions::ExtractState;
    // Archive dans un document (SPEC §7.28, lot 5) : le résultat va dans l'arborescence,
    // désigné par son adresse.
    let done = e.state == ExtractState::Done;
    let path = match &e.result_uri {
        Some(uri) => done.then(|| uri.clone()),
        None => done
            .then(|| e.result_path())
            .flatten()
            .map(|p| p.to_string_lossy().into_owned()),
    };
    let mut value = json!({
        "extractId": e.id,
        "taskId": e.task_id,
        "historyId": e.history_id,
        "fileIndex": e.file_index,
        "archive": e.archive,
        "destDir": e.dest_tree.as_ref().unwrap_or(&e.dest_dir),
        "state": e.state.as_sql(),
        "byRule": e.by_rule,
        "totalBytes": e.total_bytes,
        "doneBytes": e.done_bytes,
        "path": path,
        "isFile": e.is_file,
        "report": e.report,
        "error": e.error.as_ref().map(|f| json!({
            "code": f.code,
            "cause": f.cause,
            "message": f.message,
        })),
        "createdAt": e.created_at,
        "finishedAt": e.finished_at,
    });
    if let Some(label) = &e.archive_label {
        value["archiveName"] = json!(label);
    }
    if let Some(copied) = e.copied_bytes {
        value["copiedBytes"] = json!(copied);
    }
    value
}

/// Un fichier noté par le rangement selon l'âge (SPEC §7.33). `local` : canal local ; les
/// chemins et le texte d'une erreur ne vont pas à une connexion à jeton.
pub fn tidy_json(view: &crate::scheduler::tidy::TidyView, local: bool) -> Value {
    let file = &view.file;
    let path = std::path::Path::new(&file.path);
    json!({
        "tidyId": file.id,
        "taskId": file.task_id,
        "historyId": file.history_id,
        "ruleId": file.rule_id,
        "ruleName": file.rule_name,
        "action": file.action.as_str(),
        "state": file.state.as_str(),
        "reason": file.reason,
        "name": path.file_name().map(|n| n.to_string_lossy()),
        "totalBytes": file.mark.size,
        "finishedAt": file.finished_at,
        "dueAt": view.due_at,
        "actedAt": file.acted_at,
        "path": local.then_some(&file.path),
        "folder": view.folder.as_ref().filter(|_| local).map(|f| f.to_string_lossy()),
        "toPath": file.to_path.as_ref().filter(|_| local),
        "error": file.error.as_ref().filter(|_| local),
    })
}

/// Une tâche telle que le protocole la décrit (noms en casse mixte, SPEC §6.1).
pub fn task_json(t: &TaskRow) -> Value {
    json!({
        "taskId": t.id,
        "kind": t.kind.as_sql(),
        "queueId": t.queue_id,
        "state": t.state.as_sql(),
        "priority": t.priority,
        "displayName": t.display_name,
        "destDir": t.dest_dir,
        "fileName": t.file_name,
        "totalBytes": t.total_bytes,
        "doneBytes": t.done_bytes,
        "maxConnections": t.max_connections,
        "speedLimitBps": t.speed_limit_bps,
        "pauseReason": t.pause_reason,
        "errorCode": t.error_code,
        "errorDetail": t.error_detail,
        "retryCount": t.retry_count,
        "createdAt": t.created_at,
        "finishedAt": t.finished_at,
        "moving": t.moving,
        // Ajoutée ou modifiée par une connexion à jeton : réseau public seulement (SPEC §7.19).
        "publicOnly": t.public_only,
        // Préparée en suivant une redirection de HTTPS vers HTTP (SPEC §8.1).
        "insecureRedirect": t.insecure_redirect,
        // Entrée de la bibliothèque de même nom et de même taille, trouvée à la préparation
        // (F-46, SPEC §7.23, depuis le 2026-12-03).
        "duplicateOf": t.duplicate_of,
        // Hôte de la source préférée, pour `site:` dans la recherche de la liste (phase 9,
        // SPEC §7.23, depuis le 2026-12-14).
        "host": t.host,
        "checksum": checksum_json(t.checksum.as_ref(), t.checksum_source.as_deref()),
        // Verdict de l'analyse antivirus du fichier (SPEC §7.26, depuis le 2026-12-16) ;
        // `null` : aucune analyse.
        "scan": t.scan.as_ref().map(crate::store::scan::ScanView::to_json),
        // Destination document (SPEC §7.5 bis, depuis le 2026-12-13) : seulement pour une
        // tâche qui en a une.
        "export": t.export.as_ref().map(|e| json!({
            "label": e.label,
            "state": e.state.as_sql(),
            "doneBytes": e.done_bytes,
            "documentUri": e.document_uri,
            "documentName": e.display_name,
        })),
    })
}

/// Empreinte attendue d'une tâche (F-11) : `{algo, value, source}`, ou `null`. `source` :
/// le fichier voisin où le moteur l'a lue, `null` si elle vient de l'utilisateur.
pub fn checksum_json(c: Option<&Checksum>, source: Option<&str>) -> Value {
    match c {
        Some(c) => json!({"algo": c.algo().as_sql(), "value": c.value(), "source": source}),
        None => Value::Null,
    }
}

/// Une file telle que le protocole la décrit.
pub fn queue_json(q: &QueueRow) -> Value {
    json!({
        "queueId": q.id,
        "name": q.name,
        "position": q.position,
        "maxActive": q.max_active,
        "speedLimitBps": q.speed_limit_bps,
        "scheduleId": q.schedule_id,
    })
}

/// Une planification telle que le protocole la décrit, avec son ouverture (SPEC §7.11).
pub fn schedule_json(v: &ScheduleView) -> Value {
    json!({
        "scheduleId": v.schedule.id,
        "name": v.schedule.name,
        "enabled": v.schedule.enabled,
        "rules": v.schedule.rules.to_json(),
        "open": v.open,
        "nextChangeAt": v.next_change_at,
    })
}

/// Action de fin annoncée, ou `null`.
pub fn end_action_json(pending: Option<&PendingEnd>) -> Value {
    match pending {
        Some(p) => json!({"queueId": p.queue_id, "action": p.action.as_str(), "at": p.at_ms}),
        None => Value::Null,
    }
}

/// Version « majeure.mineure ».
fn parse_version(text: &str) -> Option<(u32, u32)> {
    let (major, minor) = text.split_once('.')?;
    Some((major.parse().ok()?, minor.parse().ok()?))
}

/// Version la plus récente commune à `[min, max]` et à ce moteur (SPEC §6.3).
pub fn negotiate(min: &str, max: &str) -> Option<(u32, u32)> {
    let (min, max) = (parse_version(min)?, parse_version(max)?);
    PROTOCOL_VERSIONS
        .iter()
        .rev()
        .find(|v| min <= **v && **v <= max)
        .copied()
}
