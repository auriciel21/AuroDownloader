//! Mise à jour de l'application (SPEC §4.6, N-14 ; phase 7, étape 8b).
//!
//! `latest.json`, signé, est joint à la dernière publication GitHub ; aucun autre serveur, et
//! GitHub ne voit que l'adresse IP et la version demandée (aucune télémétrie). La recherche
//! se fait à chaque lancement, puis une fois par jour, préférence `checkUpdates` (active par
//! défaut ; décision de l'utilisateur du 2026-12-12) ; une version nouvelle est proposée, de
//! nouveau à chaque lancement tant qu'elle n'est pas installée, et ne s'installe que sur
//! accord. La signature est vérifiée par le greffon de Tauri avec la clé publique de
//! `tauri.conf.json` : vide, la mise à jour est « non configurée » et rien n'est cherché.
//!
//! Selon le paquet installé : l'installateur NSIS et l'AppImage s'installent sur accord ; le
//! paquet `.deb` ne fait qu'avertir, avec le lien de la publication (l'utilisateur installe
//! le paquet lui-même) ; une construction sans paquet (`cargo run`, variante d'essai) ne
//! cherche jamais. Proxy : celui du système seulement.
//!
//! Essais : `AURO_UPDATE_KIND` (`install`, `notify`) force le type de paquet et
//! `AURO_UPDATE_ENDPOINT` remplace l'adresse de `latest.json` ; la signature reste vérifiée
//! avec la clé de la construction.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::utils::config::BundleType;
use tauri::{AppHandle, Emitter, Manager, Runtime, Url};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::bridge::{Bridge, Starts, Status as BridgeStatus};

/// Publications du projet.
pub const RELEASES: &str = "https://github.com/auriciel21/AuroDownloader/releases";

/// Une recherche par jour au plus.
pub const DAY: u64 = 24 * 3600;

/// Recherche du lancement, peu après le démarrage ; un échec (réseau pas encore prêt à
/// l'ouverture de la session) se retente une fois, plus tard ; ensuite toutes les trois
/// heures, si un jour a passé.
const FIRST_LOOK: Duration = Duration::from_secs(20);
const RETRY_LOOK: Duration = Duration::from_secs(5 * 60);
const LOOK_EVERY: Duration = Duration::from_secs(3 * 3600);

/// Comment cette installation se met à jour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// Téléchargée, vérifiée et installée sur accord (NSIS, AppImage).
    Install,
    /// Seulement signalée, avec le lien de la publication (`.deb`, `.rpm`).
    Notify,
    /// Jamais cherchée (construction sans paquet, MSI).
    None,
}

/// Type d'après le paquet ; `forced` : valeur d'`AURO_UPDATE_KIND`.
pub fn kind_for(bundle: Option<BundleType>, forced: Option<&str>) -> Kind {
    match forced {
        Some("install") => return Kind::Install,
        Some("notify") => return Kind::Notify,
        Some("none") => return Kind::None,
        _ => {}
    }
    match bundle {
        Some(BundleType::Nsis | BundleType::AppImage) => Kind::Install,
        Some(BundleType::Deb | BundleType::Rpm) => Kind::Notify,
        _ => Kind::None,
    }
}

pub fn kind() -> Kind {
    let forced = std::env::var("AURO_UPDATE_KIND").ok();
    kind_for(tauri::utils::platform::bundle_type(), forced.as_deref())
}

/// Une recherche est due : jamais faite, faite il y a un jour ou plus, ou l'horloge a reculé.
pub fn due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|last| now < last || now - last >= DAY)
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Page de la publication d'une version.
pub fn release_page(version: &str) -> String {
    format!("{RELEASES}/tag/v{}", version.trim_start_matches('v'))
}

/// Clé publique de la construction (`plugins.updater.pubkey`), si elle est renseignée.
fn configured<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|updater| updater.get("pubkey"))
        .and_then(|key| key.as_str())
        .is_some_and(|key| !key.trim().is_empty())
}

/// Version proposée à la page. Les notes sont du texte, montré tel quel (jamais du HTML).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub version: String,
    pub current: String,
    pub notes: Option<String>,
    /// Date de publication (secondes depuis 1970), si `latest.json` la donne.
    pub date: Option<i64>,
    pub page: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub kind: Kind,
    pub configured: bool,
    pub enabled: bool,
    pub last_check: Option<u64>,
    pub found: Option<Found>,
}

/// Résultat d'une recherche.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    pub checked_at: u64,
    pub found: Option<Found>,
}

/// Mise à jour trouvée, en attente d'accord ; une seule installation à la fois.
#[derive(Default)]
pub struct Updates {
    pending: Mutex<Option<Update>>,
    found: Mutex<Option<Found>>,
    installing: AtomicBool,
    checking: tokio::sync::Mutex<()>,
}

/// Préférences lues et écrites par l'application (`App` de main.rs).
pub trait Prefs: Send + Sync + 'static {
    fn enabled(&self) -> bool;
    /// L'avis du premier lancement a été lu (`updateNoticeShown`).
    fn noticed(&self) -> bool;
    fn last_check(&self) -> Option<u64>;
    /// Note l'heure de la recherche, et l'enregistre.
    fn record_check(&self, at: u64);
}

pub fn status<R: Runtime>(app: &AppHandle<R>, prefs: &dyn Prefs) -> Status {
    let updates = app.state::<Updates>();
    let found = updates.found.lock().unwrap().clone();
    Status {
        kind: kind(),
        configured: configured(app),
        enabled: prefs.enabled(),
        last_check: prefs.last_check(),
        found,
    }
}

/// Cherche une version nouvelle ; `force` : même si un jour n'a pas passé (bouton
/// « Rechercher maintenant »). L'heure est notée, réussite ou échec : un serveur en panne
/// n'est pas réinterrogé avant le lendemain.
pub async fn check<R: Runtime>(
    app: &AppHandle<R>,
    prefs: &dyn Prefs,
    force: bool,
) -> Result<Option<Checked>, String> {
    if kind() == Kind::None {
        return Err("cette installation ne se met pas à jour".into());
    }
    if !configured(app) {
        return Err("mises à jour non configurées dans cette version".into());
    }
    let updates = app.state::<Updates>();
    let _one = updates.checking.lock().await;
    let at = now();
    if !force && !due(prefs.last_check(), at) {
        return Ok(None);
    }
    let mut builder = app.updater_builder().timeout(Duration::from_secs(30));
    if let Ok(endpoint) = std::env::var("AURO_UPDATE_ENDPOINT") {
        let url = Url::parse(&endpoint).map_err(|e| format!("AURO_UPDATE_ENDPOINT : {e}"))?;
        builder = builder.endpoints(vec![url]).map_err(|e| e.to_string())?;
    }
    let result = match builder.build() {
        Ok(updater) => updater.check().await.map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    };
    prefs.record_check(at);
    let update = result.map_err(|e| format!("recherche impossible : {e}"))?;
    let found = update.as_ref().map(|u| Found {
        version: u.version.clone(),
        current: u.current_version.clone(),
        notes: u.body.clone(),
        date: u.date.map(|d| d.unix_timestamp()),
        page: release_page(&u.version),
    });
    *updates.found.lock().unwrap() = found.clone();
    *updates.pending.lock().unwrap() = update;
    Ok(Some(Checked {
        checked_at: at,
        found,
    }))
}

/// Avancement du téléchargement, pour la page (événement `update-progress`).
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    done: u64,
    total: Option<u64>,
}

/// Installe la version trouvée, sur accord de l'utilisateur. Windows : l'installateur NSIS
/// (mode passif) remplace l'application, qui se ferme ; ses crochets arrêtent le moteur, et
/// il relance l'application. AppImage : le moteur, lancé depuis l'ancienne image, est
/// arrêté et n'est plus relancé avant le remplacement (audit C6), puis l'application
/// redémarre ici et lance le nouveau. Les téléchargements reprennent au redémarrage du
/// moteur. Un échec garde la version proposée : « Installer » la retrouve (audit C22).
pub async fn install<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    if kind() != Kind::Install {
        return Err(
            "cette installation ne s'installe pas d'elle-même : voir la page de la version".into(),
        );
    }
    let updates = app.state::<Updates>();
    if updates.installing.swap(true, Ordering::SeqCst) {
        return Err("installation déjà en cours".into());
    }
    let update = updates.pending.lock().unwrap().take();
    let Some(update) = update else {
        updates.installing.store(false, Ordering::SeqCst);
        return Err("aucune version à installer".into());
    };
    let result = download_and_install(app, &update).await;
    match result {
        Ok(()) => app.restart(),
        Err(e) => {
            {
                let mut pending = updates.pending.lock().unwrap();
                // Une recherche faite entre-temps a pu trouver plus récent.
                if pending.is_none() {
                    *pending = Some(update);
                }
            }
            if let Some(starts) = app.try_state::<Arc<Starts>>() {
                starts.hold(false);
            }
            updates.installing.store(false, Ordering::SeqCst);
            Err(format!("installation impossible : {e}"))
        }
    }
}

/// Télécharge et vérifie la version, arrête le moteur s'il le faut, puis l'installe.
async fn download_and_install<R: Runtime>(
    app: &AppHandle<R>,
    update: &Update,
) -> Result<(), String> {
    let mut done = 0u64;
    let emitter = app.clone();
    let bytes = update
        .download(
            move |chunk, total| {
                done += chunk as u64;
                let _ = emitter.emit_to("main", "update-progress", Progress { done, total });
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    // Sous Windows, les crochets de l'installateur arrêtent le moteur.
    if !cfg!(windows) {
        stop_engine(app).await;
    }
    update.install(bytes).map_err(|e| e.to_string())
}

/// Arrête le moteur (enregistrement compris) et attend que la liaison le voie tomber, sans
/// qu'il soit relancé ; 10 s au plus.
async fn stop_engine<R: Runtime>(app: &AppHandle<R>) {
    if let Some(starts) = app.try_state::<Arc<Starts>>() {
        starts.hold(true);
    }
    let Some(bridge) = app.try_state::<Arc<Bridge>>() else {
        return;
    };
    let bridge = Arc::clone(&bridge);
    let _ = bridge
        .call("engine.shutdown", serde_json::json!({"graceful": true}))
        .await;
    for _ in 0..100 {
        if !matches!(bridge.status(), BridgeStatus::Up { .. }) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Recherche de fond permise : préférence active et avis du premier lancement lu (sinon elle
/// précéderait son « Ne pas rechercher »).
fn may_look(prefs: &dyn Prefs) -> bool {
    prefs.enabled() && prefs.noticed()
}

/// Recherche de fond : à chaque lancement, sans attendre un jour (une version repoussée par
/// « Plus tard » est ainsi proposée de nouveau), un échec retenté une fois ; puis toutes les
/// trois heures, si un jour a passé. Une version trouvée est proposée à la page (événement
/// `update-available`).
pub fn spawn<R: Runtime, P: Prefs>(
    app: AppHandle<R>,
    prefs: impl Fn(&AppHandle<R>) -> Option<P> + Send + 'static,
) {
    if kind() == Kind::None {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_LOOK).await;
        if look(&app, prefs(&app), true).await == Some(false) {
            tokio::time::sleep(RETRY_LOOK).await;
            look(&app, prefs(&app), true).await;
        }
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            look(&app, prefs(&app), false).await;
        }
    });
}

/// Une recherche de fond ; `force` : sans attendre un jour. `None` : pas de recherche
/// (non permise, ou pas encore due) ; sinon sa réussite.
async fn look<R: Runtime, P: Prefs>(
    app: &AppHandle<R>,
    prefs: Option<P>,
    force: bool,
) -> Option<bool> {
    let p = prefs?;
    if !may_look(&p) || !configured(app) {
        return None;
    }
    match check(app, &p, force).await {
        Ok(None) => None,
        Ok(Some(checked)) => {
            if let Some(found) = checked.found {
                let _ = app.emit_to("main", "update-available", found);
            }
            Some(true)
        }
        Err(_) => Some(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_follows_the_bundle() {
        assert_eq!(kind_for(Some(BundleType::Nsis), None), Kind::Install);
        assert_eq!(kind_for(Some(BundleType::AppImage), None), Kind::Install);
        assert_eq!(kind_for(Some(BundleType::Deb), None), Kind::Notify);
        assert_eq!(kind_for(Some(BundleType::Rpm), None), Kind::Notify);
        // Sans paquet (cargo run, variante d'essai) ou MSI : jamais.
        assert_eq!(kind_for(None, None), Kind::None);
        assert_eq!(kind_for(Some(BundleType::Msi), None), Kind::None);
        // Essais : AURO_UPDATE_KIND.
        assert_eq!(kind_for(None, Some("install")), Kind::Install);
        assert_eq!(
            kind_for(Some(BundleType::Nsis), Some("notify")),
            Kind::Notify
        );
        assert_eq!(kind_for(Some(BundleType::Nsis), Some("none")), Kind::None);
        assert_eq!(kind_for(Some(BundleType::Deb), Some("autre")), Kind::Notify);
    }

    #[test]
    fn at_most_once_a_day() {
        assert!(due(None, 1_000_000));
        assert!(!due(Some(1_000_000), 1_000_000));
        assert!(!due(Some(1_000_000), 1_000_000 + DAY - 1));
        assert!(due(Some(1_000_000), 1_000_000 + DAY));
        // Horloge qui recule : la recherche n'est pas bloquée pour toujours.
        assert!(due(Some(1_000_000), 999_999));
    }

    struct FakePrefs {
        enabled: bool,
        noticed: bool,
    }

    impl Prefs for FakePrefs {
        fn enabled(&self) -> bool {
            self.enabled
        }
        fn noticed(&self) -> bool {
            self.noticed
        }
        fn last_check(&self) -> Option<u64> {
            None
        }
        fn record_check(&self, _at: u64) {}
    }

    #[test]
    fn no_background_look_before_the_notice_or_when_turned_off() {
        let prefs = |enabled, noticed| FakePrefs { enabled, noticed };
        assert!(may_look(&prefs(true, true)));
        // Premier lancement : l'avis, avec « Ne pas rechercher », passe avant.
        assert!(!may_look(&prefs(true, false)));
        assert!(!may_look(&prefs(false, true)));
        assert!(!may_look(&prefs(false, false)));
    }

    #[test]
    fn release_page_of_a_version() {
        assert_eq!(
            release_page("0.2.0"),
            "https://github.com/auriciel21/AuroDownloader/releases/tag/v0.2.0"
        );
        assert_eq!(
            release_page("v0.2.0"),
            "https://github.com/auriciel21/AuroDownloader/releases/tag/v0.2.0"
        );
    }
}
