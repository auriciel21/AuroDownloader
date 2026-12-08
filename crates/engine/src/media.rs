//! Vidéo (SPEC §7.17, phase 5) : yt-dlp et ffmpeg, programmes externes lancés comme
//! processus séparés, jamais liés au moteur (leurs licences restent les leurs, SPEC §8.3).
//!
//! Décisions de l'utilisateur du 2026-11-09 : yt-dlp ne fait qu'extraire, le moteur
//! télécharge lui-même les flux directs et ne confie à yt-dlp que les flux fragmentés ;
//! ffmpeg fusionne. Les outils se téléchargent au besoin, sur accord de l'utilisateur,
//! empreinte vérifiée ; yt-dlp se met à jour seul, signature vérifiée. Windows et Linux
//! seulement en v1.
//!
//! Sous-étape 4a : les outils ([`tools`]) et la vérification des signatures ([`openpgp`]).
//! Détection des vidéos (2026-12-08) : `Referer`, `User-Agent` et cookies de la page pour
//! yt-dlp ([`auth`]), flux HLS chiffrés refusés ([`hls`]).

pub mod auth;
pub mod extract;
pub mod hls;
pub mod openpgp;
pub(crate) mod process;
pub mod run;
pub mod tools;

/// Réglages du module.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// D'où viennent les outils (tests : un serveur local).
    pub sources: tools::Sources,
    /// Dossier des outils ; `None` : `tools/` à côté de la base.
    pub dir: Option<std::path::PathBuf>,
    /// Délai sans octet reçu au bout duquel un yt-dlp figé sur un flux fragmenté est
    /// arrêté puis relancé ; `None` : 60 s (tests : plus court).
    pub fragment_stall: Option<std::time::Duration>,
}

/// La vidéo est prise en charge sur cette plateforme (Windows et Linux en v1).
pub const SUPPORTED: bool = cfg!(any(windows, target_os = "linux"));
