//! Empreinte d'un fichier cherchée sur VirusTotal, à la demande (SPEC §7.26) : le moteur
//! n'envoie que le SHA-256 déjà calculé, jamais le fichier ni son nom ; la clé d'API de
//! l'utilisateur reste au coffre et ne paraît dans aucun journal. Rien n'est gardé en base.

use std::time::Duration;

use reqwest::Url;
use reqwest::header::{ACCEPT, HeaderMap, HeaderName, HeaderValue};
use serde_json::{Value, json};

use crate::net::{Client, NetError};

/// Adresse de l'interface des fichiers ; le SHA-256 s'y ajoute.
pub const API: &str = "https://www.virustotal.com/api/v3/files/";

/// Page d'un fichier, pour l'utilisateur.
pub const PAGE: &str = "https://www.virustotal.com/gui/file/";

/// Délai d'une recherche entière.
pub const TIMEOUT: Duration = Duration::from_secs(30);

/// Plus grande réponse lue : celle d'un fichier connu détaille chaque moteur (quelques
/// centaines de Kio).
const BODY_MAX: usize = 8 * 1024 * 1024;

/// Plus longue clé acceptée.
pub const KEY_MAX: usize = 256;

/// Réponse de VirusTotal sur une empreinte.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Empreinte connue de VirusTotal ; sinon, rien d'autre (le fichier n'est jamais
    /// envoyé).
    pub found: bool,
    pub malicious: u64,
    pub suspicious: u64,
    pub harmless: u64,
    pub undetected: u64,
    /// Dernière analyse, en millisecondes Unix.
    pub last_analysis: Option<i64>,
}

impl Report {
    pub fn to_json(&self, sha256: &str) -> Value {
        json!({
            "sha256": sha256,
            "found": self.found,
            "malicious": self.malicious,
            "suspicious": self.suspicious,
            "harmless": self.harmless,
            "undetected": self.undetected,
            "lastAnalysis": self.last_analysis,
            "link": self.found.then(|| format!("{PAGE}{sha256}")),
        })
    }
}

/// Échec d'une recherche.
#[derive(Debug, thiserror::Error)]
pub enum VtError {
    #[error("clé d'API refusée par VirusTotal")]
    KeyRefused,
    #[error("limite de requêtes de la clé VirusTotal atteinte : réessayer plus tard")]
    Limited,
    #[error("réponse inattendue de VirusTotal : {0}")]
    Failed(String),
    #[error(transparent)]
    Net(#[from] NetError),
}

/// Une clé d'API : caractères ASCII visibles, sans espace, [`KEY_MAX`] octets au plus.
pub fn valid_key(key: &str) -> bool {
    (1..=KEY_MAX).contains(&key.len()) && key.bytes().all(|b| (0x21..=0x7e).contains(&b))
}

/// Un SHA-256 en hexadécimal minuscule.
pub fn valid_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// Cherche `sha256` à `api` (normalement [`API`]) avec la clé `key`.
pub async fn lookup(
    client: &Client,
    api: &str,
    key: &str,
    sha256: &str,
) -> Result<Report, VtError> {
    if !valid_sha256(sha256) {
        return Err(VtError::Failed("empreinte SHA-256 invalide".into()));
    }
    let url = Url::parse(&format!("{api}{sha256}"))
        .map_err(|_| VtError::Failed("adresse de l'interface invalide".into()))?;
    let mut headers = HeaderMap::new();
    let mut value =
        HeaderValue::from_str(key).map_err(|_| VtError::Failed("clé invalide".into()))?;
    value.set_sensitive(true);
    headers.insert(HeaderName::from_static("x-apikey"), value);
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    let (status, body) = client.get_api(&url, headers, BODY_MAX, TIMEOUT).await?;
    match status {
        200 => {
            let body = body.ok_or_else(|| VtError::Failed("réponse trop longue".into()))?;
            parse(&body)
        }
        404 => Ok(Report::default()),
        401 | 403 => Err(VtError::KeyRefused),
        429 => Err(VtError::Limited),
        other => Err(VtError::Failed(format!("HTTP {other}"))),
    }
}

/// Lit la réponse d'un fichier connu : `data.attributes.last_analysis_stats` et
/// `last_analysis_date` (secondes).
pub fn parse(body: &[u8]) -> Result<Report, VtError> {
    let value: Value =
        serde_json::from_slice(body).map_err(|_| VtError::Failed("réponse illisible".into()))?;
    let attributes = &value["data"]["attributes"];
    let stats = &attributes["last_analysis_stats"];
    if !stats.is_object() {
        return Err(VtError::Failed("réponse sans résultats d'analyse".into()));
    }
    let count = |name: &str| stats[name].as_u64().unwrap_or(0);
    Ok(Report {
        found: true,
        malicious: count("malicious"),
        suspicious: count("suspicious"),
        harmless: count("harmless"),
        undetected: count("undetected"),
        last_analysis: attributes["last_analysis_date"]
            .as_i64()
            .and_then(|s| s.checked_mul(1000)),
    })
}
