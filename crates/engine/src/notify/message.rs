//! Textes et corps des messages (SPEC §7.24) : nom et taille, jamais d'adresse ni de
//! chemin ; nombres seulement en mode discret.

use serde_json::{Value, json};

use super::Happening;
use crate::scheduler::tidy::TidyReport;
use crate::store::notify::{Language, NotifyEvent};

/// Noms cités au plus par ligne ; les suivants sont comptés.
pub const MAX_NAMES: usize = 10;

/// Événements détaillés au plus dans le corps d'un webhook.
pub const MAX_ITEMS: usize = 100;

/// Cause lisible de chaque code d'erreur (SPEC §6.8) : code, français, anglais. Recopiée
/// de la page (`ui/src/i18n.js` : `ERRORS` et sa traduction), comparée par un test.
pub const CAUSES: [(&str, &str, &str); 39] = [
    (
        "NET_UNREACHABLE",
        "réseau ou serveur injoignable",
        "network or server unreachable",
    ),
    ("NET_TIMEOUT", "délai dépassé", "timed out"),
    (
        "HTTP_STATUS",
        "refusé par le serveur",
        "refused by the server",
    ),
    (
        "TLS_INVALID_CERT",
        "certificat refusé",
        "certificate rejected",
    ),
    ("TLS_UNAVAILABLE", "HTTPS indisponible", "HTTPS unavailable"),
    ("RANGE_UNSUPPORTED", "reprise impossible", "cannot resume"),
    (
        "FILE_CHANGED",
        "fichier distant modifié",
        "remote file changed",
    ),
    ("DISK_FULL", "disque plein", "disk full"),
    (
        "DEST_PERMISSION",
        "écriture refusée dans le dossier",
        "writing to the folder was refused",
    ),
    ("DISK_IO", "erreur du disque", "disk error"),
    (
        "CHECKSUM_MISMATCH",
        "empreinte différente de celle attendue",
        "the file does not match its expected checksum",
    ),
    (
        "INTERNAL",
        "erreur interne du moteur",
        "internal engine error",
    ),
    (
        "EXTRACTOR_FAILED",
        "page vidéo non reconnue",
        "video page not recognised",
    ),
    (
        "TOOLS_MISSING",
        "yt-dlp ou ffmpeg absent (Options, Vidéo)",
        "yt-dlp or ffmpeg missing (Options, Video)",
    ),
    (
        "MERGE_FAILED",
        "assemblage de la vidéo impossible",
        "the video could not be assembled",
    ),
    (
        "POSTPROCESS_FAILED",
        "commande de fin en échec",
        "end command failed",
    ),
    (
        "EXTRACT_FAILED",
        "extraction de l'archive en échec",
        "archive extraction failed",
    ),
    (
        "EXPORT_FAILED",
        "copie vers le dossier choisi en échec",
        "copy to the chosen folder failed",
    ),
    (
        "SECRET_UNAVAILABLE",
        "coffre du système indisponible",
        "system keychain unavailable",
    ),
    (
        "AUTH_REQUIRED",
        "identifiants demandés par le serveur",
        "the server asks for a user name and password",
    ),
    (
        "AUTH_FAILED",
        "identifiants refusés par le serveur",
        "the server refused the user name or password",
    ),
    (
        "HOST_KEY_UNKNOWN",
        "clé du serveur SSH inconnue (voir les Propriétés)",
        "unknown SSH server key (see Properties)",
    ),
    (
        "HOST_KEY_CHANGED",
        "clé du serveur SSH changée (voir les Propriétés)",
        "SSH server key changed (see Properties)",
    ),
    (
        "TORRENT_SESSION",
        "session BitTorrent indisponible (port, réseau)",
        "BitTorrent session unavailable (port, network)",
    ),
    (
        "TORRENT_FAILED",
        "torrent refusé ou invalide",
        "torrent refused or invalid",
    ),
    (
        "ADDRESS_FORBIDDEN",
        "adresse du réseau interne refusée",
        "address on the internal network refused",
    ),
    (
        "SITE_NOT_HTML",
        "la page de départ n'est pas une page HTML",
        "the start page is not an HTML page",
    ),
    ("NOT_HTML", "pas une page web", "not a web page"),
    (
        "REDIRECTED",
        "redirigé vers un autre site",
        "redirected to another site",
    ),
    ("TOO_BIG", "trop gros pour une copie", "too big for a copy"),
    ("URL_INVALID", "adresse refusée", "address refused"),
    ("ROBOTS", "refusé par robots.txt", "refused by robots.txt"),
    ("EXCLUDED", "page à ne pas ouvrir", "page not to open"),
    ("OFFSITE", "autre site", "another site"),
    ("DEPTH", "au-delà de la profondeur", "beyond the depth"),
    (
        "FOLDER",
        "hors du dossier de départ",
        "outside the start folder",
    ),
    ("NOT_TICKED", "fichier non coché", "file not ticked"),
    ("FILTERED", "hors des filtres", "outside the filters"),
    ("LIMIT", "limite atteinte", "limit reached"),
];

/// Cause lisible d'un code d'erreur, dans la langue de la destination ; le code lui-même
/// s'il est inconnu.
pub fn cause(code: &str, language: Language) -> String {
    match CAUSES.iter().find(|(c, _, _)| *c == code) {
        Some((_, fr, en)) => match language {
            Language::Fr => (*fr).to_owned(),
            Language::En => (*en).to_owned(),
        },
        None => code.to_owned(),
    }
}

/// Un message prêt à partir, quel que soit le service.
#[derive(Debug, Clone, PartialEq)]
pub struct Rendered {
    pub title: String,
    pub message: String,
    /// Un échec, une place manquante ou un fichier suspect : priorité haute.
    pub problem: bool,
    /// Corps d'un webhook (`docs/protocol/webhook.json`).
    pub webhook: Value,
}

/// Nombres d'un message, par événement.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Counts {
    completed: u64,
    failed: u64,
    new_items: u64,
    queue_done: u64,
    disk_full: u64,
    suspect: u64,
    /// Fichiers rangés par une règle : déplacés ou à la corbeille.
    tidied: u64,
    /// Fichiers que la corbeille n'a pas pris.
    refused: u64,
}

impl Counts {
    fn of(items: &[Happening]) -> Counts {
        let mut counts = Counts::default();
        for item in items {
            match item.event {
                NotifyEvent::Completed => counts.completed += 1,
                NotifyEvent::Failed => counts.failed += 1,
                NotifyEvent::NewItems => counts.new_items += u64::from(item.count),
                NotifyEvent::QueueDone => counts.queue_done = 1,
                NotifyEvent::DiskFull => counts.disk_full += 1,
                NotifyEvent::Suspect => counts.suspect += 1,
                NotifyEvent::Tidied => {
                    if let Some(r) = &item.tidy {
                        counts.tidied += u64::from(r.moved) + u64::from(r.trashed);
                        counts.refused += u64::from(r.refused);
                    }
                }
            }
        }
        counts
    }
}

/// Taille lisible : « 12,3 Mio » en français, « 12.3 MiB » en anglais.
pub fn size_text(bytes: u64, language: Language) -> String {
    let (units, comma) = match language {
        Language::Fr => (["o", "Kio", "Mio", "Gio", "Tio"], true),
        Language::En => (["B", "KiB", "MiB", "GiB", "TiB"], false),
    };
    if bytes < 1024 {
        return format!("{bytes} {}", units[0]);
    }
    #[allow(clippy::cast_precision_loss)]
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < units.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    let text = format!("{value:.1}");
    let text = if comma { text.replace('.', ",") } else { text };
    format!("{text} {}", units[unit])
}

fn plural(n: u64, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Liste de noms, [`MAX_NAMES`] au plus, puis « et N autres ».
fn names(list: &[String], extra: u64, language: Language) -> String {
    let shown: Vec<&str> = list.iter().take(MAX_NAMES).map(String::as_str).collect();
    let rest = (list.len() - shown.len()) as u64 + extra;
    let mut text = shown.join(", ");
    if rest > 0 {
        text.push_str(&match language {
            Language::Fr => format!(" et {}", plural(rest, "autre", "autres")),
            Language::En => format!(" and {rest} more"),
        });
    }
    text
}

fn label(event: NotifyEvent, language: Language) -> &'static str {
    match (event, language) {
        (NotifyEvent::Completed, Language::Fr) => "Terminés",
        (NotifyEvent::Completed, Language::En) => "Completed",
        (NotifyEvent::Failed, Language::Fr) => "Échecs",
        (NotifyEvent::Failed, Language::En) => "Failed",
        (NotifyEvent::NewItems, Language::Fr) => "Nouveautés",
        (NotifyEvent::NewItems, Language::En) => "New items",
        (NotifyEvent::DiskFull, Language::Fr) => "Faute de place",
        (NotifyEvent::DiskFull, Language::En) => "Out of disk space",
        (NotifyEvent::QueueDone, Language::Fr) => "Plus rien à télécharger.",
        (NotifyEvent::QueueDone, Language::En) => "Nothing left to download.",
        (NotifyEvent::Suspect, Language::Fr) => "Suspects (antivirus)",
        (NotifyEvent::Suspect, Language::En) => "Suspect (antivirus)",
        (NotifyEvent::Tidied, Language::Fr) => "Rangement selon l'âge",
        (NotifyEvent::Tidied, Language::En) => "Tidied by age",
    }
}

/// Titre d'un seul événement.
fn single_title(item: &Happening, language: Language) -> String {
    let project = item.name.as_deref().unwrap_or_default();
    match (item.event, language) {
        (NotifyEvent::Completed, Language::Fr) => "Téléchargement terminé".into(),
        (NotifyEvent::Completed, Language::En) => "Download complete".into(),
        (NotifyEvent::Failed, Language::Fr) => "Échec du téléchargement".into(),
        (NotifyEvent::Failed, Language::En) => "Download failed".into(),
        (NotifyEvent::NewItems, Language::Fr) => format!("Nouveautés : {project}"),
        (NotifyEvent::NewItems, Language::En) => format!("New items: {project}"),
        (NotifyEvent::QueueDone, Language::Fr) => "Téléchargements terminés".into(),
        (NotifyEvent::QueueDone, Language::En) => "Downloads finished".into(),
        (NotifyEvent::DiskFull, Language::Fr) => "Place manquante".into(),
        (NotifyEvent::DiskFull, Language::En) => "Out of disk space".into(),
        (NotifyEvent::Suspect, Language::Fr) => "Fichier suspect".into(),
        (NotifyEvent::Suspect, Language::En) => "Suspect file".into(),
        (NotifyEvent::Tidied, Language::Fr) => "Rangement selon l'âge".into(),
        (NotifyEvent::Tidied, Language::En) => "Files tidied by age".into(),
    }
}

/// Titre d'un résumé : « AuroDownloader : 12 terminés, 1 échec ».
fn summary_title(counts: Counts, language: Language) -> String {
    let mut parts = Vec::new();
    let fr = language == Language::Fr;
    if counts.completed > 0 {
        parts.push(if fr {
            plural(counts.completed, "terminé", "terminés")
        } else {
            format!("{} completed", counts.completed)
        });
    }
    if counts.failed > 0 {
        parts.push(if fr {
            plural(counts.failed, "échec", "échecs")
        } else {
            format!("{} failed", counts.failed)
        });
    }
    if counts.new_items > 0 {
        parts.push(if fr {
            plural(counts.new_items, "nouveauté", "nouveautés")
        } else {
            plural(counts.new_items, "new item", "new items")
        });
    }
    if counts.disk_full > 0 {
        parts.push(if fr {
            format!("{} en manque de place", counts.disk_full)
        } else {
            format!("{} out of space", counts.disk_full)
        });
    }
    if counts.suspect > 0 {
        parts.push(if fr {
            plural(counts.suspect, "suspect", "suspects")
        } else {
            format!("{} suspect", counts.suspect)
        });
    }
    if counts.tidied > 0 {
        parts.push(if fr {
            plural(counts.tidied, "rangé", "rangés")
        } else {
            format!("{} tidied", counts.tidied)
        });
    }
    if counts.refused > 0 {
        parts.push(refused_text(counts.refused, language));
    }
    if counts.queue_done > 0 {
        parts.push(if fr { "tout est terminé" } else { "all done" }.to_owned());
    }
    let separator = if fr { " : " } else { ": " };
    format!("AuroDownloader{separator}{}", parts.join(", "))
}

fn refused_text(n: u64, language: Language) -> String {
    match language {
        Language::Fr => format!(
            "{} par la corbeille",
            plural(n, "fichier refusé", "fichiers refusés")
        ),
        Language::En => format!("{} refused by the trash", plural(n, "file", "files")),
    }
}

/// Un passage du rangement : « 2 déplacés, 1 à la corbeille (1,2 Gio) : a.iso, b.iso ».
fn tidy_text(report: &TidyReport, language: Language, discreet: bool) -> String {
    let fr = language == Language::Fr;
    let mut parts = Vec::new();
    if report.moved > 0 {
        parts.push(if fr {
            plural(report.moved.into(), "déplacé", "déplacés")
        } else {
            format!("{} moved", report.moved)
        });
    }
    if report.trashed > 0 {
        parts.push(if fr {
            format!("{} à la corbeille", report.trashed)
        } else {
            format!("{} to the trash", report.trashed)
        });
    }
    let done = u64::from(report.moved) + u64::from(report.trashed);
    let mut text = parts.join(", ");
    if done > 0 {
        text.push_str(&format!(" ({})", size_text(report.bytes, language)));
    }
    if report.refused > 0 {
        if done > 0 {
            text.push_str(", ");
        }
        text.push_str(&refused_text(report.refused.into(), language));
    }
    if !discreet && !report.names.is_empty() {
        let extra = done.saturating_sub(report.names.len() as u64);
        text.push_str(if fr { " : " } else { ": " });
        text.push_str(&names(&report.names, extra, language));
    }
    text
}

/// Ce qu'un événement montre de lui dans sa ligne.
fn item_text(item: &Happening, language: Language) -> String {
    let name = item.name.clone().unwrap_or_default();
    match item.event {
        NotifyEvent::Completed => match item.size {
            Some(size) => format!("{name} ({})", size_text(size, language)),
            None => name,
        },
        NotifyEvent::Failed => match &item.error {
            Some(code) => format!("{name} ({})", cause(code, language)),
            None => name,
        },
        NotifyEvent::NewItems => format!("{name} ({})", item.count),
        // Nom de la menace, quand l'antivirus le donne.
        NotifyEvent::Suspect => match &item.detail {
            Some(threat) => format!("{name} ({threat})"),
            None => name,
        },
        NotifyEvent::DiskFull | NotifyEvent::QueueDone | NotifyEvent::Tidied => name,
    }
}

/// Le message de ces événements (une destination, une fenêtre), dans sa langue ;
/// `dropped` : événements oubliés au-delà de la file d'attente, comptés comme « autres ».
pub fn render(items: &[Happening], dropped: u32, language: Language, discreet: bool) -> Rendered {
    let counts = Counts::of(items);
    let problem = counts.failed > 0 || counts.disk_full > 0 || counts.suspect > 0;
    let title = match items {
        [one] if !discreet && dropped == 0 => single_title(one, language),
        _ => summary_title(counts, language),
    };
    let separator = if language == Language::Fr {
        " : "
    } else {
        ": "
    };
    let mut lines = Vec::new();
    for event in [
        NotifyEvent::Completed,
        NotifyEvent::Failed,
        NotifyEvent::NewItems,
        NotifyEvent::DiskFull,
        NotifyEvent::Suspect,
    ] {
        let mine: Vec<&Happening> = items.iter().filter(|i| i.event == event).collect();
        if mine.is_empty() {
            continue;
        }
        let body = if discreet {
            match event {
                NotifyEvent::NewItems => counts.new_items.to_string(),
                _ => mine.len().to_string(),
            }
        } else {
            let texts: Vec<String> = mine.iter().map(|i| item_text(i, language)).collect();
            // Les oubliés sont surtout des fins : comptés avec la première ligne.
            let extra = if lines.is_empty() {
                u64::from(dropped)
            } else {
                0
            };
            names(&texts, extra, language)
        };
        lines.push(format!("{}{separator}{body}", label(event, language)));
        // Détail de chaque échec, sur sa ligne (jamais en mode discret).
        if event == NotifyEvent::Failed && !discreet {
            for item in mine.iter().filter(|i| i.detail.is_some()).take(MAX_NAMES) {
                let name = item.name.as_deref().unwrap_or_default();
                let detail = item.detail.as_deref().unwrap_or_default();
                lines.push(format!("  {name}{separator}{detail}"));
            }
        }
    }
    for report in items.iter().filter_map(|i| i.tidy.as_ref()) {
        lines.push(format!(
            "{}{separator}{}",
            label(NotifyEvent::Tidied, language),
            tidy_text(report, language, discreet)
        ));
    }
    if counts.queue_done > 0 {
        lines.push(label(NotifyEvent::QueueDone, language).to_owned());
    }
    let message = lines.join("\n");
    let detailed: Vec<Value> = if discreet {
        Vec::new()
    } else {
        items
            .iter()
            .take(MAX_ITEMS)
            .map(|i| item_json(i, language))
            .collect()
    };
    let omitted = if discreet {
        0
    } else {
        items.len().saturating_sub(MAX_ITEMS) as u64 + u64::from(dropped)
    };
    let webhook = json!({
        "version": 1,
        "test": false,
        "language": language.as_str(),
        "discreet": discreet,
        "title": title,
        "message": message,
        "counts": {
            "completed": counts.completed,
            "failed": counts.failed,
            "newItems": counts.new_items,
            "queueDone": counts.queue_done,
            "diskFull": counts.disk_full,
            "suspect": counts.suspect,
            "tidied": counts.tidied,
        },
        "items": detailed,
        "omitted": omitted,
    });
    Rendered {
        title,
        message,
        problem,
        webhook,
    }
}

fn item_json(item: &Happening, language: Language) -> Value {
    let mut json = json!({"event": item.event.as_str()});
    match item.event {
        NotifyEvent::NewItems => {
            json["project"] = json!(item.name);
            json["count"] = json!(item.count);
        }
        NotifyEvent::QueueDone => {}
        NotifyEvent::Tidied => {
            if let Some(report) = &item.tidy {
                json["moved"] = json!(report.moved);
                json["trashed"] = json!(report.trashed);
                json["refused"] = json!(report.refused);
                json["size"] = json!(report.bytes);
                json["names"] = json!(report.names);
            }
        }
        NotifyEvent::Suspect => {
            json["name"] = json!(item.name);
            if let Some(threat) = &item.detail {
                json["threat"] = json!(threat);
            }
        }
        _ => {
            json["name"] = json!(item.name);
            if let Some(size) = item.size {
                json["size"] = json!(size);
            }
            if let Some(code) = &item.error {
                json["code"] = json!(code);
                json["cause"] = json!(cause(code, language));
            }
            if let Some(detail) = &item.detail {
                json["detail"] = json!(detail);
            }
        }
    }
    json
}

/// Message d'essai (`notify.test`).
pub fn test_message(language: Language) -> Rendered {
    let (title, message) = match language {
        Language::Fr => (
            "AuroDownloader : essai",
            "Les notifications de cette destination fonctionnent.",
        ),
        Language::En => (
            "AuroDownloader: test",
            "Notifications to this destination work.",
        ),
    };
    Rendered {
        title: title.into(),
        message: message.into(),
        problem: false,
        webhook: json!({
            "version": 1,
            "test": true,
            "language": language.as_str(),
            "discreet": false,
            "title": title,
            "message": message,
            "counts": {
                "completed": 0, "failed": 0, "newItems": 0, "queueDone": 0, "diskFull": 0,
                "suspect": 0, "tidied": 0,
            },
            "items": [],
            "omitted": 0,
        }),
    }
}
