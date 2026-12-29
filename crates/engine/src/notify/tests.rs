//! Notifications du moteur (SPEC §7.24) : adresses, regroupement, messages, puis un vrai
//! moteur qui prévient un petit serveur local.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::time::timeout;

use super::batch::{Batch, Batcher, HOUR, Route};
use super::message::{CAUSES, cause, render, size_text, test_message};
use super::{Happening, MAX_DETAIL, Timing, check_target, clean_detail, is_local};
use crate::net::Client;
use crate::scheduler::{
    AddTask, Config, DISK_RECHECK, Engine, EngineError, NotifyChange, Planning,
};
use crate::store::notify::{Language, NotifyEvent, TargetKind, TargetRow};
use crate::store::projects::{ProjectKind, ProjectSpec};
use crate::store::site::{Filters, Settings};
use crate::testing::{FileSite, reply, serve, serve_file};
use crate::transfer::Options;

const WAIT: Duration = Duration::from_secs(30);

fn url(text: &str) -> reqwest::Url {
    reqwest::Url::parse(text).unwrap()
}

#[test]
fn addresses_are_checked() {
    // Réseau local : IP privées, de bouclage, de lien local ; noms locaux.
    for local in [
        "http://192.168.1.20:8080/",
        "http://10.0.0.1/",
        "http://127.0.0.1/",
        "http://[::1]/",
        "http://[fe80::1]/",
        "http://nas/",
        "http://nas.local/",
        "http://gotify.lan/",
        "http://nas.home.arpa/",
    ] {
        assert!(is_local(&url(local)), "{local}");
    }
    for public in [
        "http://ntfy.sh/",
        "http://8.8.8.8/",
        "http://exemple.org/",
        "http://[2606:4700::1]/",
    ] {
        assert!(!is_local(&url(public)), "{public}");
    }

    // ntfy : l'adresse d'un sujet.
    assert!(check_target(TargetKind::Ntfy, "https://ntfy.sh/mon-sujet_1", false).is_ok());
    assert!(check_target(TargetKind::Ntfy, "https://maison.lan/ntfy/sujet/", false).is_ok());
    for bad in [
        "https://ntfy.sh/",
        "https://ntfy.sh/sujet?x=1",
        "https://ntfy.sh/sujet%20espace",
        "https://ntfy.sh/sujet#a",
    ] {
        assert!(check_target(TargetKind::Ntfy, bad, false).is_err(), "{bad}");
    }
    // Gotify : sans paramètres (le jeton n'y va jamais).
    assert!(check_target(TargetKind::Gotify, "https://gotify.exemple.org", true).is_ok());
    assert!(check_target(TargetKind::Gotify, "https://g.exemple.org/?token=abc", true).is_err());
    // Jamais d'identifiants écrits dans l'adresse, ni d'autre protocole.
    assert!(
        check_target(
            TargetKind::Webhook,
            "https://moi:secret@hook.exemple.org/",
            false
        )
        .is_err()
    );
    assert!(check_target(TargetKind::Webhook, "ftp://hook.exemple.org/", false).is_err());
    assert!(check_target(TargetKind::Webhook, "pas une adresse", false).is_err());
    let long = format!("https://hook.exemple.org/{}", "a".repeat(2100));
    assert!(check_target(TargetKind::Webhook, &long, false).is_err());
    // Un jeton en clair : seulement vers le réseau local (décision du 2026-12-15).
    assert!(check_target(TargetKind::Webhook, "http://hook.exemple.org/x", false).is_ok());
    assert!(check_target(TargetKind::Webhook, "http://hook.exemple.org/x", true).is_err());
    assert!(check_target(TargetKind::Webhook, "https://hook.exemple.org/x", true).is_ok());
    assert!(check_target(TargetKind::Gotify, "http://192.168.1.5:8080/", true).is_ok());
    assert!(check_target(TargetKind::Ntfy, "http://ntfy.sh/sujet", true).is_err());
}

fn done(name: &str, size: u64) -> Happening {
    Happening {
        event: NotifyEvent::Completed,
        name: Some(name.into()),
        size: Some(size),
        count: 0,
        error: None,
        detail: None,
        tidy: None,
    }
}

fn failed(name: &str, code: &str) -> Happening {
    Happening {
        event: NotifyEvent::Failed,
        name: Some(name.into()),
        size: None,
        count: 0,
        error: Some(code.into()),
        detail: None,
        tidy: None,
    }
}

#[test]
fn events_wait_for_their_window_and_the_cap() {
    let window = Duration::from_secs(30);
    let t0 = Instant::now();
    let all = NotifyEvent::ALL;
    let problems = [NotifyEvent::Failed];
    let routes = [
        Route {
            id: "tout",
            events: &all,
        },
        Route {
            id: "problèmes",
            events: &problems,
        },
    ];
    let mut batcher = Batcher::default();
    assert_eq!(batcher.next_wake(window, 2), None);
    batcher.push(done("a", 1), t0);
    batcher.push(failed("b", "NET_TIMEOUT"), t0 + Duration::from_secs(10));
    assert_eq!(batcher.next_wake(window, 2), Some(t0 + window));
    // Avant la fin de la fenêtre : rien.
    assert!(
        batcher
            .take(t0 + Duration::from_secs(29), window, 2, &routes, false)
            .is_empty()
    );
    // À la fin : un message par destination, avec ses événements seulement.
    let out = batcher.take(t0 + window, window, 2, &routes, false);
    assert_eq!(
        out,
        [
            Batch {
                target_id: "tout".into(),
                items: vec![done("a", 1), failed("b", "NET_TIMEOUT")],
                dropped: 0,
            },
            Batch {
                target_id: "problèmes".into(),
                items: vec![failed("b", "NET_TIMEOUT")],
                dropped: 0,
            },
        ]
    );
    assert!(!batcher.has_pending());

    // `force` : sans attendre la fin de la fenêtre.
    let t1 = t0 + Duration::from_secs(40);
    batcher.push(done("c", 1), t1);
    let out = batcher.take(t1, window, 2, &routes, true);
    assert_eq!(out.len(), 1, "seule « tout » prend les fins");

    // Plafond : 2 messages par heure pour « tout » ; le troisième attend une place.
    let t2 = t0 + Duration::from_secs(80);
    batcher.push(done("d", 1), t2);
    assert!(batcher.take(t2, window, 2, &routes, true).is_empty());
    batcher.push(done("e", 1), t2 + Duration::from_secs(5));
    assert!(
        batcher
            .take(t2 + Duration::from_secs(5), window, 2, &routes, true)
            .is_empty()
    );
    // La place revient une heure après le premier message.
    assert_eq!(batcher.next_wake(window, 2), Some(t0 + window + HOUR));
    let out = batcher.take(t0 + window + HOUR, window, 2, &routes, false);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].items, [done("d", 1), done("e", 1)], "un résumé");

    // Une destination retirée est oubliée, ses événements en attente aussi.
    batcher.push(failed("f", "HTTP_STATUS"), t2 + HOUR);
    let only = [Route {
        id: "problèmes",
        events: &problems,
    }];
    let out = batcher.take(t2 + HOUR, window, 2, &only, true);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].target_id, "problèmes");
    assert_eq!(batcher.next_wake(window, 2), None);
}

/// Le schéma du corps d'un webhook (`docs/protocol/webhook.json`).
fn webhook_schema() -> jsonschema::Validator {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/protocol/webhook.json");
    let schema: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    jsonschema::validator_for(&schema).unwrap()
}

fn assert_webhook(body: &Value) {
    let validator = webhook_schema();
    let errors: Vec<String> = validator.iter_errors(body).map(|e| e.to_string()).collect();
    assert!(errors.is_empty(), "{errors:?}\n{body:#}");
}

/// Détail d'un échec (décision du 2026-12-15) : nettoyé comme le diagnostic, sur une
/// ligne, coupé à 200 caractères.
#[test]
fn the_detail_of_a_failure_is_cleaned_before_it_leaves() {
    let mut masks = crate::logs::Masks::default();
    masks.add("/srv/essai/Téléchargements", "<téléchargements>");
    masks.add("camille", "<utilisateur>");
    let text = "refus de https://exemple.org/f.iso?jeton=abc pour camille,\n\
                écriture de /srv/essai/Téléchargements/f.iso.part impossible ; voir C:\\Temp\\x";
    let clean = clean_detail(text, &masks).unwrap();
    for private in [
        "exemple.org",
        "jeton=abc",
        "camille",
        "/srv/essai",
        "f.iso.part",
        "Temp",
    ] {
        assert!(!clean.contains(private), "{private} dans {clean}");
    }
    assert!(clean.contains("https://…"), "{clean}");
    assert!(!clean.contains('\n'), "{clean}");
    assert_eq!(clean_detail(" \n ", &masks), None);
    let long = clean_detail(&"é".repeat(500), &masks).unwrap();
    assert_eq!(long.chars().count(), MAX_DETAIL);
    assert!(long.ends_with('…'));
    assert_eq!(clean_detail("court", &masks).as_deref(), Some("court"));
}

/// Causes lisibles : celles de la page (`ui/src/i18n.js`, `ERRORS` et leur traduction
/// anglaise), ni plus ni moins.
#[test]
fn causes_are_those_of_the_page() {
    let page =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/i18n.js"))
            .unwrap();
    let start = page.find("export const ERRORS = {").unwrap();
    let block = &page[start..start + page[start..].find("\n};").unwrap()];
    let quoted = |text: &str| -> Option<String> {
        let text = text.trim().trim_end_matches(',');
        Some(text.strip_prefix('"')?.strip_suffix('"')?.to_owned())
    };
    let mut from_page = Vec::new();
    for line in block.lines().skip(1) {
        let line = line.trim();
        if line.starts_with("//") || line.is_empty() {
            continue;
        }
        let (code, fr) = line.split_once(": ").unwrap();
        let fr = quoted(fr).unwrap();
        // Traduction : la ligne `"français": "anglais",` (ou sur la ligne suivante).
        let key = format!("\"{fr}\":");
        let at = page
            .find(&key)
            .unwrap_or_else(|| panic!("{fr} sans traduction"));
        let rest = page[at + key.len()..].trim_start();
        let en = quoted(rest.lines().next().unwrap()).unwrap();
        from_page.push((code.to_owned(), fr, en));
    }
    let ours: Vec<(String, String, String)> = CAUSES
        .iter()
        .map(|(c, fr, en)| ((*c).to_owned(), (*fr).to_owned(), (*en).to_owned()))
        .collect();
    assert_eq!(ours, from_page, "CAUSES diffère de ui/src/i18n.js");
    assert_eq!(cause("NET_TIMEOUT", Language::En), "timed out");
    assert_eq!(cause("CODE_NOUVEAU", Language::Fr), "CODE_NOUVEAU");
}

#[test]
fn messages_name_files_without_addresses() {
    assert_eq!(size_text(512, Language::Fr), "512 o");
    assert_eq!(size_text(12_897_484, Language::Fr), "12,3 Mio");
    assert_eq!(size_text(12_897_484, Language::En), "12.3 MiB");
    assert_eq!(size_text(3 << 30, Language::En), "3.0 GiB");

    // Un seul événement : un titre à lui.
    let one = render(&[done("debian.iso", 12_897_484)], 0, Language::Fr, false);
    assert_eq!(one.title, "Téléchargement terminé");
    assert_eq!(one.message, "Terminés : debian.iso (12,3 Mio)");
    assert!(!one.problem);
    assert_webhook(&one.webhook);

    // Plusieurs : un résumé, 10 noms au plus par ligne.
    let mut items: Vec<Happening> = (1..=12).map(|n| done(&format!("fic{n}"), 10)).collect();
    items.push(Happening {
        detail: Some("aucune réponse en 30 s".into()),
        ..failed("raté.zip", "NET_TIMEOUT")
    });
    items.push(Happening {
        event: NotifyEvent::NewItems,
        name: Some("Podcast".into()),
        size: None,
        count: 3,
        error: None,
        detail: None,
        tidy: None,
    });
    items.push(Happening {
        event: NotifyEvent::QueueDone,
        name: None,
        size: None,
        count: 0,
        error: None,
        detail: None,
        tidy: None,
    });
    let many = render(&items, 0, Language::Fr, false);
    assert_eq!(
        many.title,
        "AuroDownloader : 12 terminés, 1 échec, 3 nouveautés, tout est terminé"
    );
    let lines: Vec<&str> = many.message.lines().collect();
    assert!(
        lines[0].starts_with("Terminés : fic1 (10 o), "),
        "{}",
        lines[0]
    );
    assert!(lines[0].ends_with(" et 2 autres"), "{}", lines[0]);
    // Un échec : sa cause lisible, puis son détail sur sa ligne (décision du 2026-12-15).
    assert_eq!(lines[1], "Échecs : raté.zip (délai dépassé)");
    assert_eq!(lines[2], "  raté.zip : aucune réponse en 30 s");
    assert_eq!(lines[3], "Nouveautés : Podcast (3)");
    assert_eq!(lines[4], "Plus rien à télécharger.");
    assert!(many.problem);
    assert_webhook(&many.webhook);
    let failure = &many.webhook["items"][12];
    assert_eq!(failure["code"], "NET_TIMEOUT");
    assert_eq!(failure["cause"], "délai dépassé");
    assert_eq!(failure["detail"], "aucune réponse en 30 s");
    assert_eq!(many.webhook["counts"]["completed"], 12);
    assert_eq!(many.webhook["counts"]["newItems"], 3);

    let english = render(&items, 4, Language::En, false);
    assert_eq!(
        english.title,
        "AuroDownloader: 12 completed, 1 failed, 3 new items, all done"
    );
    assert!(
        english.message.contains(" and 6 more"),
        "{}",
        english.message
    );
    assert!(
        english.message.contains("raté.zip (timed out)"),
        "{}",
        english.message
    );
    assert_eq!(english.webhook["items"][12]["cause"], "timed out");
    assert_eq!(english.webhook["omitted"], 4);
    assert_webhook(&english.webhook);

    // Discret : des nombres, jamais un nom.
    let discreet = render(&items, 0, Language::Fr, true);
    for name in [
        "fic1",
        "raté.zip",
        "Podcast",
        "délai dépassé",
        "aucune réponse",
    ] {
        assert!(!discreet.message.contains(name), "{}", discreet.message);
        assert!(!discreet.title.contains(name), "{}", discreet.title);
        assert!(!discreet.webhook.to_string().contains(name));
    }
    assert!(
        discreet.message.contains("Terminés : 12"),
        "{}",
        discreet.message
    );
    assert_eq!(discreet.webhook["items"], serde_json::json!([]));
    assert_webhook(&discreet.webhook);

    assert_webhook(&test_message(Language::Fr).webhook);
    assert_webhook(&test_message(Language::En).webhook);
}

/// Requête reçue par le faux service.
#[derive(Debug, Clone)]
struct Received {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Received {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }
}

/// Faux service de notification : garde chaque requête, répond selon `script` (ligne de
/// statut et en-têtes ; `200 OK` une fois le script fini).
struct Service {
    base: String,
    got: Arc<Mutex<Vec<Received>>>,
    script: Arc<Mutex<VecDeque<String>>>,
}

impl Service {
    async fn start() -> Service {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let got: Arc<Mutex<Vec<Received>>> = Arc::default();
        let script: Arc<Mutex<VecDeque<String>>> = Arc::default();
        let (got2, script2) = (Arc::clone(&got), Arc::clone(&script));
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let (got, script) = (Arc::clone(&got2), Arc::clone(&script2));
                tokio::spawn(async move {
                    let mut data = Vec::new();
                    let mut buf = [0u8; 4096];
                    let head_end = loop {
                        let Ok(n) = socket.read(&mut buf).await else {
                            return;
                        };
                        if n == 0 {
                            return;
                        }
                        data.extend_from_slice(&buf[..n]);
                        if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                            break at;
                        }
                    };
                    let head = String::from_utf8_lossy(&data[..head_end]).into_owned();
                    let mut lines = head.split("\r\n");
                    let mut first = lines.next().unwrap_or_default().split(' ');
                    let method = first.next().unwrap_or_default().to_owned();
                    let path = first.next().unwrap_or_default().to_owned();
                    let headers: Vec<(String, String)> = lines
                        .filter_map(|l| l.split_once(':'))
                        .map(|(n, v)| (n.trim().to_owned(), v.trim().to_owned()))
                        .collect();
                    let length: usize = headers
                        .iter()
                        .find(|(n, _)| n.eq_ignore_ascii_case("content-length"))
                        .and_then(|(_, v)| v.parse().ok())
                        .unwrap_or(0);
                    let mut body = data[head_end + 4..].to_vec();
                    while body.len() < length {
                        let Ok(n) = socket.read(&mut buf).await else {
                            return;
                        };
                        if n == 0 {
                            break;
                        }
                        body.extend_from_slice(&buf[..n]);
                    }
                    got.lock().unwrap().push(Received {
                        method,
                        path,
                        headers,
                        body,
                    });
                    let status = script
                        .lock()
                        .unwrap()
                        .pop_front()
                        .unwrap_or_else(|| "200 OK".into());
                    let answer = format!(
                        "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = socket.write_all(answer.as_bytes()).await;
                });
            }
        });
        Service { base, got, script }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn answer(&self, statuses: &[&str]) {
        self.script
            .lock()
            .unwrap()
            .extend(statuses.iter().map(|s| (*s).to_owned()));
    }

    fn received(&self) -> Vec<Received> {
        self.got.lock().unwrap().clone()
    }

    /// Les requêtes reçues, dès qu'il y en a `count`.
    async fn wait(&self, count: usize) -> Vec<Received> {
        timeout(WAIT, async {
            loop {
                let got = self.received();
                if got.len() >= count {
                    return got;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{count} requêtes attendues : {:?}", self.received()))
    }
}

fn fast() -> Timing {
    Timing {
        window: Duration::from_millis(200),
        per_hour: 30,
        retries: [Duration::from_millis(50), Duration::from_millis(50)],
        max_retry_after: Duration::from_millis(100),
        timeout: Duration::from_secs(5),
    }
}

fn engine_with(dir: &Path, transfer: Options, timing: Timing) -> Engine {
    Engine::start(Config {
        db_path: dir.join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer,
        disk_recheck: DISK_RECHECK,
        planning: Planning {
            notify: timing,
            ..Planning::default()
        },
    })
    .unwrap()
}

fn engine(dir: &Path) -> Engine {
    engine_with(dir, Options::default(), fast())
}

fn target(name: &str, kind: TargetKind, url: &str, events: &[NotifyEvent]) -> NotifyChange {
    NotifyChange {
        name: Some(name.into()),
        kind: Some(kind),
        url: Some(url.into()),
        events: Some(events.to_vec()),
        ..NotifyChange::default()
    }
}

fn add(url: &str, dir: &Path) -> AddTask {
    AddTask {
        url: url.to_owned(),
        dest_dir: Some(dir.to_str().unwrap().to_owned()),
        ..AddTask::default()
    }
}

/// La destination, dès que `ready` la juge à jour (résultat du dernier envoi enregistré).
async fn target_when(engine: &Engine, id: &str, ready: impl Fn(&TargetRow) -> bool) -> TargetRow {
    timeout(WAIT, async {
        loop {
            let row = engine
                .notify_targets()
                .await
                .unwrap()
                .into_iter()
                .find(|t| t.id == id)
                .unwrap();
            if ready(&row) {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("résultat de l'envoi")
}

/// Un téléchargement terminé, la file vide : un seul message au webhook, avec le jeton,
/// le nom et la taille, et la fin de la file ; jamais l'adresse ni le dossier.
#[tokio::test]
async fn a_webhook_hears_a_completed_download_and_the_end_of_the_queue() {
    let service = Service::start().await;
    let site = Arc::new(Mutex::new(FileSite::new(64 * 1024)));
    let server = serve_file(site);
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let hook = engine
        .set_notify(NotifyChange {
            token: Some(Some("jeton-secret-123".into())),
            ..target(
                "Maison",
                TargetKind::Webhook,
                &service.url("/crochet"),
                &[NotifyEvent::Completed, NotifyEvent::QueueDone],
            )
        })
        .await
        .unwrap();
    assert!(hook.secret_ref.is_some());

    engine
        .add(add(
            &server.url("/prive/rapport.bin?cle=PRIVEE"),
            dir.path(),
        ))
        .await
        .unwrap();
    let got = service.wait(1).await;
    let request = &got[0];
    assert_eq!(
        (request.method.as_str(), request.path.as_str()),
        ("POST", "/crochet")
    );
    assert_eq!(
        request.header("authorization"),
        Some("Bearer jeton-secret-123")
    );
    assert_eq!(request.header("content-type"), Some("application/json"));
    let body = request.json();
    assert_webhook(&body);
    assert_eq!(body["counts"]["completed"], 1);
    assert_eq!(
        body["counts"]["queueDone"], 1,
        "la fin de la file, dans le même message"
    );
    assert_eq!(body["items"][0]["name"], "rapport.bin");
    assert_eq!(body["items"][0]["size"], 64 * 1024);
    let text = String::from_utf8_lossy(&request.body);
    for private in [
        "PRIVEE",
        "/prive/",
        "127.0.0.1",
        &*dir.path().to_string_lossy(),
    ] {
        assert!(!text.contains(private), "{private} dans {text}");
    }
    let row = target_when(&engine, &hook.id, |t| t.last_ok_at.is_some()).await;
    assert_eq!(row.last_error, None);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(service.received().len(), 1, "un seul message");
    crate::testing::stop(&engine).await;
}

/// ntfy (publication JSON à la racine, sujet dans le corps) et Gotify (`/message`,
/// `X-Gotify-Key`) ; un échec définitif, en priorité haute, avec son code.
#[tokio::test]
async fn ntfy_and_gotify_get_their_own_format() {
    let service = Service::start().await;
    let missing = serve(|_| reply("404 Not Found", &[("Content-Length", "0")], b""));
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    engine
        .set_notify(NotifyChange {
            token: Some(Some("tk_ntfy".into())),
            ..target(
                "Téléphone",
                TargetKind::Ntfy,
                &service.url("/ntfy/essai-sujet"),
                &[NotifyEvent::Failed],
            )
        })
        .await
        .unwrap();
    engine
        .set_notify(NotifyChange {
            token: Some(Some("cle-gotify".into())),
            language: Some(Language::En),
            ..target(
                "Gotify",
                TargetKind::Gotify,
                &service.url("/gotify/"),
                &[NotifyEvent::Failed],
            )
        })
        .await
        .unwrap();
    engine
        .add(add(&missing.url("/absent.iso"), dir.path()))
        .await
        .unwrap();
    let mut got = service.wait(2).await;
    got.sort_by(|a, b| a.path.cmp(&b.path));
    let (gotify, ntfy) = (&got[0], &got[1]);

    assert_eq!(ntfy.path, "/ntfy/");
    assert_eq!(ntfy.header("authorization"), Some("Bearer tk_ntfy"));
    let body = ntfy.json();
    assert_eq!(body["topic"], "essai-sujet");
    assert_eq!(body["title"], "Échec du téléchargement");
    let message = body["message"].as_str().unwrap();
    assert_eq!(
        message.lines().next(),
        Some("Échecs : absent.iso (refusé par le serveur)"),
        "{message}"
    );
    for private in ["127.0.0.1", "http://", &*dir.path().to_string_lossy()] {
        assert!(!message.contains(private), "{private} dans {message}");
    }
    assert_eq!(body["priority"], 4);

    assert_eq!(gotify.path, "/gotify/message");
    assert_eq!(gotify.header("x-gotify-key"), Some("cle-gotify"));
    assert_eq!(gotify.header("authorization"), None);
    let body = gotify.json();
    assert_eq!(body["title"], "Download failed");
    assert_eq!(body["priority"], 8);
    crate::testing::stop(&engine).await;
}

/// Trois essais au plus : `5xx` réessayé ; `4xx` et redirection, jamais (une redirection
/// n'est pas suivie : le jeton ne part que vers l'adresse réglée). Le résultat est gardé.
#[tokio::test]
async fn a_refused_message_is_retried_then_given_up() {
    let service = Service::start().await;
    let elsewhere = Service::start().await;
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let hook = engine
        .set_notify(target(
            "Crochet",
            TargetKind::Webhook,
            &service.url("/x"),
            &[NotifyEvent::Completed],
        ))
        .await
        .unwrap();

    // `notify.test` : un seul essai, résultat rendu et gardé.
    service.answer(&["401 Unauthorized"]);
    let failure = engine.test_notify(&hook.id).await.unwrap().unwrap_err();
    assert_eq!((failure.code, failure.status), ("HTTP_STATUS", Some(401)));
    assert_eq!(failure.text(), "HTTP 401");
    let row = target_when(&engine, &hook.id, |t| t.last_error.is_some()).await;
    assert_eq!(row.last_error.as_deref(), Some("HTTP 401"));
    assert_eq!(service.received().len(), 1);
    assert_eq!(service.received()[0].json()["test"], true);

    let redirect = format!("302 Found\r\nLocation: {}", elsewhere.url("/vol"));
    service.answer(&[&redirect]);
    let failure = engine.test_notify(&hook.id).await.unwrap().unwrap_err();
    assert_eq!(failure.status, Some(302));
    assert!(elsewhere.received().is_empty(), "redirection suivie");

    engine.test_notify(&hook.id).await.unwrap().unwrap();
    let row = target_when(&engine, &hook.id, |t| t.last_error.is_none()).await;
    assert!(row.last_ok_at.is_some());

    // Un vrai message : 500, 503, puis reçu au troisième essai.
    service.answer(&["500 Internal Server Error", "503 Service Unavailable"]);
    let site = Arc::new(Mutex::new(FileSite::new(4096)));
    let server = serve_file(site);
    engine
        .add(add(&server.url("/a.bin"), dir.path()))
        .await
        .unwrap();
    let got = service.wait(6).await;
    assert_eq!(got.len(), 6, "3 essais, en plus des 3 essais à la main");
    assert_eq!(got[5].json()["counts"]["completed"], 1);

    // Un `4xx` n'est pas réessayé.
    service.answer(&["400 Bad Request"]);
    engine
        .add(add(&server.url("/b.bin"), dir.path()))
        .await
        .unwrap();
    let row = target_when(&engine, &hook.id, |t| t.last_error.is_some()).await;
    assert_eq!(row.last_error.as_deref(), Some("HTTP 400"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(service.received().len(), 7);
    crate::testing::stop(&engine).await;
}

fn no_space(_: &Path) -> std::io::Result<u64> {
    Ok(0)
}

/// Pause faute de place : annoncée une fois par tâche.
#[tokio::test]
async fn a_full_disk_is_told_once() {
    let service = Service::start().await;
    let site = Arc::new(Mutex::new(FileSite::new(1 << 20)));
    let server = serve_file(site);
    let dir = tempfile::tempdir().unwrap();
    let transfer = Options {
        free_space: no_space,
        ..Options::default()
    };
    let engine = engine_with(dir.path(), transfer, fast());
    engine
        .set_notify(target(
            "Disque",
            TargetKind::Webhook,
            &service.url("/d"),
            &[NotifyEvent::DiskFull, NotifyEvent::Completed],
        ))
        .await
        .unwrap();
    engine
        .add(add(&server.url("/gros.bin"), dir.path()))
        .await
        .unwrap();
    let got = service.wait(1).await;
    let body = got[0].json();
    assert_eq!(body["counts"]["diskFull"], 1);
    assert_eq!(body["items"][0]["name"], "gros.bin");
    assert_eq!(body["title"], "Place manquante");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(service.received().len(), 1);
    crate::testing::stop(&engine).await;
}

/// Plafond par heure : au-delà, les événements attendent (ici, plafond de 1).
#[tokio::test]
async fn a_destination_gets_at_most_its_hourly_messages() {
    let service = Service::start().await;
    let site = Arc::new(Mutex::new(FileSite::new(4096)));
    let server = serve_file(site);
    let dir = tempfile::tempdir().unwrap();
    let timing = Timing {
        per_hour: 1,
        ..fast()
    };
    let engine = engine_with(dir.path(), Options::default(), timing);
    engine
        .set_notify(target(
            "Plafond",
            TargetKind::Webhook,
            &service.url("/p"),
            &[NotifyEvent::Completed],
        ))
        .await
        .unwrap();
    engine
        .add(add(&server.url("/1.bin"), dir.path()))
        .await
        .unwrap();
    service.wait(1).await;
    engine
        .add(add(&server.url("/2.bin"), dir.path()))
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(service.received().len(), 1, "le second attend une place");
    crate::testing::stop(&engine).await;
}

/// Les nouveautés d'un flux : le nom du projet et le nombre trouvé.
#[tokio::test]
async fn a_feed_with_new_items_is_told() {
    let service = Service::start().await;
    let feed = serve(|r| {
        let (kind, body): (&str, Vec<u8>) = match r.path.as_str() {
            "/rss.xml" => (
                "application/rss+xml",
                br#"<?xml version="1.0"?><rss version="2.0"><channel><title>Radio</title>
<item><title>Un</title><guid>1</guid><enclosure url="/1.mp3" length="10" type="audio/mpeg"/></item>
<item><title>Deux</title><guid>2</guid><enclosure url="/2.mp3" length="10" type="audio/mpeg"/></item>
</channel></rss>"#
                    .to_vec(),
            ),
            _ => ("audio/mpeg", b"ID3-essai".to_vec()),
        };
        reply(
            "200 OK",
            &[
                ("Content-Type", kind),
                ("Content-Length", &body.len().to_string()),
            ],
            &body,
        )
    });
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    engine
        .set_notify(target(
            "Nouveautés",
            TargetKind::Webhook,
            &service.url("/n"),
            &[NotifyEvent::NewItems],
        ))
        .await
        .unwrap();
    let spec = ProjectSpec {
        name: "Radio libre".into(),
        page_url: feed.url("/rss.xml"),
        settings: Settings {
            depth: 1,
            max_pages: 10,
            max_bytes: 1 << 20,
            exclude: None,
            same_folder: false,
            ignore_robots: false,
        },
        filters: Filters::default(),
        copy_site: false,
        keep_tree: false,
        dest_dir: Some(dir.path().to_string_lossy().into_owned()),
        queue_id: None,
        schedule: None,
        new_only: false,
        kind: ProjectKind::Feed,
        feed_first: 2,
        video: None,
    };
    let id = engine.set_project(None, spec).await.unwrap();
    engine.run_project(&id).await.unwrap();
    let got = service.wait(1).await;
    let body = got[0].json();
    assert_eq!(body["title"], "Nouveautés : Radio libre");
    assert_eq!(body["items"][0]["project"], "Radio libre");
    assert_eq!(body["items"][0]["count"], 2);
    crate::testing::stop(&engine).await;
}

/// Réglage : jeton au coffre, jamais rendu ; nom unique ; Gotify sans jeton refusé ;
/// jeton en clair vers Internet refusé ; 10 destinations au plus ; une poignée réseau
/// public seulement ne règle pas une adresse du réseau local ; retrait.
#[tokio::test]
async fn destinations_are_checked_and_their_token_kept_in_the_vault() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let hooks = |n: usize| {
        target(
            &format!("d{n}"),
            TargetKind::Webhook,
            "https://hook.exemple.org/x",
            &[],
        )
    };
    let first = engine
        .set_notify(NotifyChange {
            token: Some(Some("t0k3n".into())),
            ..hooks(0)
        })
        .await
        .unwrap();
    let secret = first.secret_ref.clone().unwrap();
    let (_, vault) = engine.notify_kit();
    assert_eq!(vault.get(&secret).unwrap().as_deref(), Some("t0k3n"));
    assert!(first.events.is_empty(), "aucun événement : choisi tel quel");
    let defaults = engine
        .set_notify(NotifyChange {
            events: None,
            ..hooks(1)
        })
        .await
        .unwrap();
    assert_eq!(defaults.events, NotifyEvent::DEFAULT);
    assert_eq!(defaults.language, Language::Fr);

    let bad = |change| {
        let engine = engine.clone();
        async move {
            let refused = engine.set_notify(change).await;
            assert!(
                matches!(refused, Err(EngineError::BadRequest(_))),
                "{refused:?}"
            );
        }
    };
    bad(hooks(0)).await; // nom pris
    bad(target(
        "g",
        TargetKind::Gotify,
        "https://g.exemple.org/",
        &[],
    ))
    .await;
    bad(NotifyChange {
        token: Some(Some("t".into())),
        ..target("h", TargetKind::Webhook, "http://hook.exemple.org/x", &[])
    })
    .await;
    bad(NotifyChange {
        token: Some(Some("avec espace".into())),
        ..hooks(5)
    })
    .await;

    // Modifiée : le jeton gardé, puis effacé (et retiré du coffre).
    let changed = engine
        .set_notify(NotifyChange {
            id: Some(first.id.clone()),
            discreet: Some(true),
            ..NotifyChange::default()
        })
        .await
        .unwrap();
    assert_eq!(changed.secret_ref.as_deref(), Some(secret.as_str()));
    assert!(changed.discreet);
    assert_eq!(changed.name, "d0");
    let cleared = engine
        .set_notify(NotifyChange {
            id: Some(first.id.clone()),
            token: Some(None),
            ..NotifyChange::default()
        })
        .await
        .unwrap();
    assert_eq!(cleared.secret_ref, None);
    // Effacé du coffre en tâche de fond (`Vault::forget`) : sous charge, un peu après
    // (échec de la CI du 2026-12-15, Linux).
    timeout(WAIT, async {
        while vault.get(&secret).unwrap().is_some() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("jeton effacé du coffre");

    for n in 2..10 {
        engine.set_notify(hooks(n)).await.unwrap();
    }
    bad(hooks(10)).await;

    // Une connexion à jeton (réseau public seulement).
    engine.delete_notify(&first.id).await.unwrap();
    let remote = engine.restricted(false).unwrap();
    let refused = remote
        .set_notify(target(
            "lan",
            TargetKind::Webhook,
            "http://192.168.1.2/x",
            &[],
        ))
        .await;
    assert!(
        matches!(refused, Err(EngineError::SourceUnreachable(_))),
        "{refused:?}"
    );
    let public = remote
        .set_notify(target(
            "pub",
            TargetKind::Webhook,
            "https://hook.exemple.org/y",
            &[],
        ))
        .await
        .unwrap();
    assert!(public.public_only);

    let missing = engine.delete_notify(&first.id).await;
    assert!(
        matches!(missing, Err(EngineError::NotifyNotFound(_))),
        "{missing:?}"
    );
    crate::testing::stop(&engine).await;
}

/// Une tâche interne (flux d'une vidéo) ne se notifie jamais.
#[tokio::test]
async fn an_internal_task_is_never_told() {
    use crate::store::tasks::{NewTask, create_task, ensure_queue};
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("auro.db");
    let (parent, child) = {
        let mut conn = crate::store::open(&db).unwrap();
        let queue = ensure_queue(&conn, "default").unwrap();
        let new = |url: &'static str, parent_id| NewTask {
            queue_id: &queue,
            url,
            display_name: "x",
            dest_dir: "/tmp",
            max_connections: None,
            speed_limit_bps: None,
            idempotency_key: None,
            requested_name: None,
            checksum: None,
            headers: &[],
            parent_id,
            public_only: false,
        };
        let parent = create_task(&mut conn, &new("http://127.0.0.1:9/v", None))
            .unwrap()
            .0;
        let child = create_task(&mut conn, &new("http://127.0.0.1:9/f", Some(&parent)))
            .unwrap()
            .0;
        (parent, child)
    };
    let engine = engine(dir.path());
    assert!(!engine.notify_task(&parent).await.unwrap().unwrap().internal);
    assert!(engine.notify_task(&child).await.unwrap().unwrap().internal);
    assert_eq!(engine.notify_task("inconnue").await.unwrap(), None);
    crate::testing::stop(&engine).await;
}

/// Un fichier jugé suspect par l'antivirus (SPEC §7.26) se notifie, en priorité haute,
/// avec son nom et sa taille, jamais son chemin ; il ne compte pas pour « terminés » s'il
/// n'est pas choisi.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_suspect_file_is_told() {
    let service = Service::start().await;
    let site = Arc::new(Mutex::new(FileSite::new(4096)));
    let server = serve_file(site);
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let (program, args) = if cfg!(windows) {
        (
            r"C:\Windows\System32\cmd.exe".to_owned(),
            vec!["/c".to_owned(), "exit 1".to_owned()],
        )
    } else {
        (
            "/bin/sh".to_owned(),
            vec!["-c".to_owned(), "exit 1".to_owned()],
        )
    };
    engine
        .set_scan_settings(crate::scan::Settings {
            enabled: true,
            antivirus: Some(crate::scan::Antivirus::Custom),
            program: Some(program),
            args,
            timeout_s: crate::scan::DEFAULT_TIMEOUT_S,
        })
        .await
        .unwrap();
    engine
        .set_notify(target(
            "Maison",
            TargetKind::Webhook,
            &service.url("/crochet"),
            &[NotifyEvent::Suspect],
        ))
        .await
        .unwrap();
    engine
        .add(add(&server.url("/prive/outil.bin"), dir.path()))
        .await
        .unwrap();
    let got = service.wait(1).await;
    let body = got[0].json();
    assert_webhook(&body);
    assert_eq!(body["counts"]["suspect"], 1);
    assert_eq!(body["counts"]["completed"], 0);
    assert_eq!(body["items"][0]["event"], "suspect");
    assert_eq!(body["items"][0]["name"], "outil.bin");
    assert!(
        body["title"].as_str().unwrap().contains("suspect"),
        "{body}"
    );
    let text = String::from_utf8_lossy(&got[0].body);
    for private in ["/prive/", "127.0.0.1", &*dir.path().to_string_lossy()] {
        assert!(!text.contains(private), "{private} dans {text}");
    }
    crate::testing::stop(&engine).await;
}

/// Un fichier suspect (SPEC §7.26) : son nom et celui de la menace, jamais un chemin ;
/// c'est un problème (priorité haute de ntfy et Gotify).
#[test]
fn a_suspect_file_names_its_threat() {
    let suspect = Happening {
        event: NotifyEvent::Suspect,
        name: Some("outil.exe".into()),
        size: Some(2048),
        count: 0,
        error: None,
        detail: Some("Win.Test.EICAR_HDB-1".into()),
        tidy: None,
    };
    let one = render(std::slice::from_ref(&suspect), 0, Language::Fr, false);
    assert_eq!(one.title, "Fichier suspect");
    assert_eq!(
        one.message,
        "Suspects (antivirus) : outil.exe (Win.Test.EICAR_HDB-1)"
    );
    assert!(one.problem);
    assert_webhook(&one.webhook);
    assert_eq!(one.webhook["counts"]["suspect"], 1);
    assert_eq!(one.webhook["items"][0]["event"], "suspect");
    assert_eq!(one.webhook["items"][0]["threat"], "Win.Test.EICAR_HDB-1");

    let both = render(
        &[done("a.iso", 10), suspect.clone()],
        0,
        Language::En,
        false,
    );
    assert_eq!(both.title, "AuroDownloader: 1 completed, 1 suspect");
    assert!(
        both.message
            .lines()
            .any(|l| l == "Suspect (antivirus): outil.exe (Win.Test.EICAR_HDB-1)"),
        "{}",
        both.message
    );
    assert!(both.problem);
    assert_webhook(&both.webhook);

    // Discret : ni nom ni menace.
    let quiet = render(&[suspect], 0, Language::Fr, true);
    assert_webhook(&quiet.webhook);
    let text = format!("{} {} {}", quiet.title, quiet.message, quiet.webhook);
    assert!(!text.contains("outil") && !text.contains("EICAR"), "{text}");
    assert_eq!(quiet.webhook["counts"]["suspect"], 1);
}

/// Un passage du rangement selon l'âge (SPEC §7.33) : nombres, volume et noms, jamais de
/// chemin ; en discret, les nombres seulement.
#[test]
fn a_tidying_pass_is_told_in_words() {
    let told = |moved, trashed, refused, names: &[&str]| Happening {
        event: NotifyEvent::Tidied,
        name: None,
        size: None,
        count: 0,
        error: None,
        detail: None,
        tidy: Some(crate::scheduler::tidy::TidyReport {
            moved,
            trashed,
            refused,
            kept: refused,
            bytes: 2048,
            names: names.iter().map(|n| (*n).to_owned()).collect(),
            ..Default::default()
        }),
    };
    let one = render(
        &[told(2, 1, 0, &["a.iso", "b.iso"])],
        0,
        Language::Fr,
        false,
    );
    assert_eq!(one.title, "Rangement selon l'âge");
    assert_eq!(
        one.message,
        "Rangement selon l'âge : 2 déplacés, 1 à la corbeille (2,0 Kio) : a.iso, b.iso et 1 autre"
    );
    assert!(!one.problem);
    assert_webhook(&one.webhook);
    assert_eq!(one.webhook["counts"]["tidied"], 3);
    assert_eq!(one.webhook["items"][0]["trashed"], 1);

    let refused = render(&[told(0, 0, 2, &[])], 0, Language::En, false);
    assert_eq!(
        refused.message,
        "Tidied by age: 2 files refused by the trash"
    );
    assert_webhook(&refused.webhook);

    let quiet = render(&[told(1, 0, 1, &["a.iso"])], 0, Language::Fr, true);
    assert_eq!(
        quiet.title,
        "AuroDownloader : 1 rangé, 1 fichier refusé par la corbeille"
    );
    assert_eq!(
        quiet.message,
        "Rangement selon l'âge : 1 déplacé (2,0 Kio), 1 fichier refusé par la corbeille"
    );
    assert_webhook(&quiet.webhook);
    assert!(!quiet.webhook.to_string().contains("a.iso"));
}

/// Le rangement selon l'âge (SPEC §7.33) se notifie après son passage : jamais un chemin.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_tidying_pass_is_told() {
    let service = Service::start().await;
    let server = serve_file(Arc::new(Mutex::new(FileSite::new(4096))));
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start(Config {
        db_path: dir.path().join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            recycle: crate::recycle::Recycle::Folder(dir.path().join("corbeille")),
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning {
            notify: fast(),
            tidy: crate::scheduler::tidy::Timing {
                first: Duration::ZERO,
                every: Duration::ZERO,
                check: Duration::from_millis(20),
                day: Duration::from_millis(1),
                ..Default::default()
            },
            ..Planning::default()
        },
    })
    .unwrap();
    engine
        .set_download_dir(Some(dir.path().to_string_lossy().into_owned()))
        .await
        .unwrap();
    let rule = crate::rules::Rule::from_json(&serde_json::json!({
        "name": "Vieux", "enabled": true,
        "actions": {"age": {"days": 1, "action": "trash"}},
    }))
    .unwrap();
    engine.set_rules(vec![rule]).await.unwrap();
    engine
        .set_notify(target(
            "Maison",
            TargetKind::Webhook,
            &service.url("/crochet"),
            &[NotifyEvent::Tidied],
        ))
        .await
        .unwrap();
    engine
        .add(AddTask {
            url: server.url("/prive/vieux.bin"),
            ..AddTask::default()
        })
        .await
        .unwrap();
    let got = service.wait(1).await;
    let body = got[0].json();
    assert_webhook(&body);
    assert_eq!(body["counts"]["tidied"], 1);
    assert_eq!(body["items"][0]["trashed"], 1);
    assert_eq!(body["items"][0]["names"], serde_json::json!(["vieux.bin"]));
    let text = String::from_utf8_lossy(&got[0].body);
    for private in ["/prive/", "127.0.0.1", &*dir.path().to_string_lossy()] {
        assert!(!text.contains(private), "{private} dans {text}");
    }
    crate::testing::stop(&engine).await;
}
