//! Export et import des réglages (SPEC §7.27) par le protocole, sur deux moteurs.

use std::path::Path;

use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::TestRunner;
use rusqlite::params;
use serde_json::{Value, json};

use super::super::tests::{TestClient, dir_text, engine, hello};
use crate::scheduler::Engine;

/// Secrets donnés au premier moteur : jamais dans le document.
const SECRETS: [&str; 5] = [
    "mdp-proxy-secret",
    "cle-virustotal-secrete",
    "jeton-ntfy-secret",
    "mdp-site-secret",
    "jeton-gotify-secret",
];

/// Entrées de la bibliothèque, écrites avant le démarrage du moteur :
/// (identifiant, SHA-256, adresse, tags, note).
type Entry<'a> = (
    &'a str,
    Option<&'a str>,
    Option<&'a str>,
    &'a [&'a str],
    Option<&'a str>,
);

fn library(dir: &Path, rows: &[Entry]) {
    let conn = crate::store::open(&dir.join("auro.db")).unwrap();
    for (id, sha256, url, tags, note) in rows {
        conn.execute(
            "INSERT INTO history (id, task_id, display_name, final_path, total_bytes,
                                  source_host, final_state, finished_at, sha256, url, note)
             VALUES (?1, NULL, ?1, NULL, 1, 'h', 'completed', ?5, ?2, ?3, ?4)",
            // Aujourd'hui : la durée de conservation réglée par le test les garde.
            params![id, sha256, url, note, crate::store::now_ms()],
        )
        .unwrap();
        for tag in *tags {
            conn.execute(
                "INSERT INTO history_tags (history_id, tag) VALUES (?1, ?2)",
                params![id, tag],
            )
            .unwrap();
        }
    }
}

/// Le document suit son schéma (`docs/protocol/settings-file.json`).
fn assert_document(doc: &Value) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/protocol/settings-file.json");
    let schema: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let validator = jsonschema::validator_for(&schema).unwrap();
    let errors: Vec<String> = validator.iter_errors(doc).map(|e| e.to_string()).collect();
    assert!(errors.is_empty(), "{errors:?}\n{doc:#}");
}

async fn client(engine: &Engine) -> TestClient {
    let mut c = TestClient::connect(engine);
    c.result("engine.hello", hello()).await;
    c
}

/// Programme qui existe sur cette machine (antivirus et commande d'essai).
fn program() -> String {
    std::env::current_exe()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned()
}

/// Le premier moteur, tout réglé.
async fn configure(c: &mut TestClient, downloads: &Path) {
    let dir = dir_text(downloads);
    c.result(
        "settings.set",
        json!({"values": {
            "downloads.dir": dir,
            "downloads.preallocate": false,
            "torrent.ratioLimit": 2.5,
            "torrent.seedLimitS": 86_400,
            "torrent.interface": "essai9",
            "logs.level": "debug",
            "history.keepDays": 90,
            "remote.listen": "127.0.0.1:7399",
        }}),
    )
    .await;
    c.result(
        "limits.set",
        json!({"downloadBps": 1_000_000, "uploadBps": null}),
    )
    .await;
    c.result(
        "proxy.set",
        json!({"mode": "manual", "url": "socks5://127.0.0.1:1080", "exceptions": ["localhost"],
               "username": "moi", "password": SECRETS[0]}),
    )
    .await;
    c.result(
        "scan.set",
        json!({"enabled": true, "antivirus": "custom", "program": program(),
               "args": ["{chemin}"], "timeoutSeconds": 120, "virustotalKey": SECRETS[1]}),
    )
    .await;
    let night = c
        .result(
            "schedule.set",
            json!({"name": "Nuit", "rules": {"windows": [{"days": [1, 2, 3], "start": "23:00",
                                                         "end": "07:00"}]}}),
        )
        .await;
    c.result(
        "queue.create",
        json!({"name": "Lente", "maxActive": 1, "speedLimitBps": 5000,
               "scheduleId": night["scheduleId"]}),
    )
    .await;
    c.result(
        "rules.set",
        json!({"rules": [
            {"name": "Images", "match": {"categories": ["images"]}, "actions": {"folder": "Images"}},
            {"name": "Analyse", "match": {"extensions": ["iso"]},
             "actions": {"command": {"program": program(), "args": ["{chemin}"]}}},
        ]}),
    )
    .await;
    let lente = c.result("queue.list", json!({})).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["name"] == "Lente")
        .unwrap()["queueId"]
        .clone();
    c.result(
        "project.set",
        json!({"name": "Docs", "pageUrl": "https://exemple.org/docs/", "depth": 2,
               "filters": {"extensions": ["pdf"]}, "copySite": false, "destDir": dir,
               "queueId": lente, "schedule": {"every": 60}, "newOnly": true}),
    )
    .await;
    c.result(
        "notify.set",
        json!({"name": "Téléphone", "kind": "ntfy", "url": "https://ntfy.sh/sujet-essai",
               "token": SECRETS[2], "events": ["failed", "newItems"]}),
    )
    .await;
    c.result(
        "notify.set",
        json!({"name": "Journal", "kind": "webhook", "url": "https://exemple.org/crochet",
               "events": ["completed"]}),
    )
    .await;
    c.result(
        "login.set",
        json!({"site": "exemple.org", "username": "moi", "password": SECRETS[3]}),
    )
    .await;
}

fn item<'a>(result: &'a Value, kind: &str, name: &str) -> &'a Value {
    result["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == kind && i["name"] == name)
        .unwrap_or_else(|| panic!("{kind} {name} absent de {result}"))
}

fn actions(result: &Value) -> Vec<(String, String, String)> {
    result["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["kind"].as_str().unwrap().to_owned(),
                i["name"].as_str().unwrap().to_owned(),
                i["action"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

/// Aller-retour (SPEC §7.27) : export sans secret ni accès à distance, aperçu sans écriture,
/// import dans un moteur neuf avec ses garde-fous, nouvel import sans rien changer, nouvel
/// export identique sauf ce que l'import a volontairement changé.
#[tokio::test]
async fn settings_go_from_one_engine_to_another_without_their_secrets() {
    let downloads = tempfile::tempdir().unwrap();
    let first = tempfile::tempdir().unwrap();
    library(
        first.path(),
        &[
            (
                "a",
                Some("aa"),
                Some("https://h/a.iso"),
                &["iso", "debian"],
                Some("Ma note"),
            ),
            ("b", None, Some("https://h/b.pdf"), &["doc"], None),
            ("c", Some("cc"), Some("https://h/c.zip"), &[], None),
        ],
    );
    let a = engine(first.path());
    let mut c = client(&a).await;
    configure(&mut c, downloads.path()).await;
    a.import_host_key("SFTP.exemple.org", 22, "ssh-ed25519", "SHA256:abc")
        .await
        .unwrap();
    let doc = c.result("settings.export", json!({})).await["document"].clone();
    assert_document(&doc);
    let text = doc.to_string();
    for secret in SECRETS {
        assert!(!text.contains(secret), "{secret} dans le document");
    }
    assert!(
        !text.contains("remote."),
        "accès à distance exporté : {text}"
    );
    assert!(!text.contains("essai9"), "interface exportée");
    assert_eq!(doc["format"], "aurodownloader-settings");
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["platform"], std::env::consts::OS);
    assert_eq!(
        doc["groups"],
        json!(["engine", "rules", "accounts", "library"])
    );
    let s = &doc["settings"];
    assert_eq!(s["downloads.dir"], json!(dir_text(downloads.path())));
    assert_eq!(s["limits.downloadBps"], 1_000_000);
    assert_eq!(s["proxy.url"], "socks5://127.0.0.1:1080");
    assert_eq!(s["proxy.hasPassword"], true);
    assert_eq!(s["scan.antivirus"], "custom");
    assert_eq!(s["scan.hasVirustotalKey"], true);
    assert_eq!(doc["queues"][1]["schedule"], "Nuit");
    assert!(doc["rules"][0].get("ruleId").is_none());
    assert_eq!(doc["projects"][0]["queue"], "Lente");
    assert_eq!(doc["notify"][0]["hasToken"], true);
    assert_eq!(doc["logins"][0]["hasPassword"], true);
    assert_eq!(
        doc["hostKeys"],
        json!([{"host": "sftp.exemple.org", "port": 22, "algorithm": "ssh-ed25519",
                "fingerprint": "SHA256:abc"}])
    );
    // c n'a ni tag ni note.
    assert_eq!(doc["library"].as_array().unwrap().len(), 2);
    // Un groupe seul.
    let only = c
        .result("settings.export", json!({"groups": ["library"]}))
        .await["document"]
        .clone();
    assert!(only.get("settings").is_none() && only.get("rules").is_none());
    assert_eq!(only["library"], doc["library"]);

    // Le second moteur : la bibliothèque a les mêmes fichiers (empreinte, ou adresse).
    let second = tempfile::tempdir().unwrap();
    library(
        second.path(),
        &[
            (
                "x",
                Some("aa"),
                Some("https://ailleurs/a.iso"),
                &["perso"],
                None,
            ),
            ("y", None, Some("https://h/b.pdf"), &[], Some("Note locale")),
        ],
    );
    let b = engine(second.path());
    let mut d = client(&b).await;
    let before = d.result("settings.get", json!({})).await;
    let preview = d.result("settings.import", json!({"document": doc})).await;
    assert_eq!(preview["applied"], false);
    assert_eq!(
        d.result("settings.get", json!({})).await,
        before,
        "aperçu sans écriture"
    );
    assert_eq!(d.result("rules.list", json!({})).await["rules"], json!([]));
    assert_eq!(item(&preview, "rule", "Analyse")["action"], "add");
    assert_eq!(
        item(&preview, "rule", "Analyse")["warnings"],
        json!(["COMMAND_DISABLED"])
    );
    assert_eq!(item(&preview, "queue", "Lente")["warnings"], json!([]));
    assert_eq!(
        item(&preview, "project", "Docs")["warnings"],
        json!(["PAUSED"])
    );

    let done = d
        .result("settings.import", json!({"document": doc, "apply": true}))
        .await;
    assert_eq!(done["applied"], true);
    assert!(
        done["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["action"] != "failed"),
        "{done}"
    );
    assert_eq!(
        actions(&done)
            .iter()
            .filter(|(_, _, a)| a == "add" || a == "replace")
            .count(),
        actions(&preview)
            .iter()
            .filter(|(_, _, a)| a == "add" || a == "replace")
            .count(),
        "l'aperçu annonce ce que l'import fait"
    );
    // Secrets à saisir : rien n'a été créé sans eux.
    let to_enter = done["toEnter"].as_array().unwrap();
    for expected in [
        json!({"kind": "proxyPassword"}),
        json!({"kind": "virustotalKey"}),
        json!({"kind": "notifyToken", "name": "Téléphone"}),
        json!({"kind": "login", "site": "exemple.org", "username": "moi", "allowPlain": false,
               "keyPath": null}),
    ] {
        assert!(
            to_enter.contains(&expected),
            "{expected} manque : {to_enter:?}"
        );
    }
    assert_eq!(
        item(&done, "login", "exemple.org")["reason"],
        "PASSWORD_NEEDED"
    );
    assert_eq!(d.result("login.list", json!({})).await["items"], json!([]));
    // Garde-fous : commande désactivée, antivirus custom inactif, projet en pause, jeton à
    // saisir.
    let rules = d.result("rules.list", json!({})).await["rules"].clone();
    assert_eq!(rules[0]["enabled"], true);
    assert_eq!(rules[1]["enabled"], false);
    assert_eq!(rules[1]["actions"]["command"]["program"], json!(program()));
    let scan = d.result("scan.get", json!({})).await;
    assert_eq!(
        (scan["antivirus"].clone(), scan["enabled"].clone()),
        (json!("custom"), json!(false))
    );
    assert_eq!(
        item(&done, "scan", "scan")["warnings"],
        json!(["ANTIVIRUS_DISABLED"])
    );
    let project = d.result("project.list", json!({})).await["items"][0].clone();
    assert_eq!(project["paused"], true);
    assert!(project["nextRunAt"].is_null());
    let lente = d.result("queue.list", json!({})).await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|q| q["name"] == "Lente")
        .unwrap()
        .clone();
    assert_eq!(project["queueId"], lente["queueId"]);
    assert!(!lente["scheduleId"].is_null());
    let targets = d.result("notify.list", json!({})).await["items"].clone();
    let phone = targets
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "Téléphone")
        .unwrap();
    assert_eq!(
        (phone["enabled"].clone(), phone["hasToken"].clone()),
        (json!(false), json!(false))
    );
    let keys = d.result("hostkey.list", json!({})).await["items"].clone();
    assert_eq!(keys[0]["fingerprint"], "SHA256:abc");
    // Bibliothèque : a retrouvée par empreinte (tags réunis, note prise), b par adresse (note
    // locale gardée) ; aucune autre.
    assert_eq!(done["ignored"], 0);
    let entries = d.result("history.list", json!({})).await["items"].clone();
    let entry = |id: &str| {
        entries
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["historyId"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(entry("x")["tags"], json!(["debian", "iso", "perso"]));
    assert_eq!(entry("x")["note"], "Ma note");
    assert_eq!(entry("y")["tags"], json!(["doc"]));
    assert_eq!(entry("y")["note"], "Note locale");
    let settings = d.result("settings.get", json!({})).await["values"].clone();
    assert_eq!(settings["torrent.ratioLimit"], 2.5);
    assert_eq!(settings["torrent.seedLimitS"], 86_400);
    assert_eq!(settings["logs.level"], "debug");
    // Ce moteur garde toute la bibliothèque : 90 jours l'abrégerait (audit P1).
    assert!(settings["history.keepDays"].is_null());
    assert_eq!(
        item(&done, "setting", "history.keepDays")["reason"],
        "KEEP_DAYS_SHORTER"
    );
    assert!(settings["torrent.interface"].is_null());
    assert_ne!(settings["remote.listen"], "127.0.0.1:7399");

    // Le même fichier, de nouveau : rien ne change.
    let again = d
        .result("settings.import", json!({"document": doc, "apply": true}))
        .await;
    let changed: Vec<_> = actions(&again)
        .into_iter()
        .filter(|(_, _, a)| a == "add" || a == "replace" || a == "failed")
        .collect();
    assert_eq!(changed, Vec::<(String, String, String)>::new());

    // Nouvel export : le même, sauf l'heure et ce que l'import a changé exprès.
    let back = d.result("settings.export", json!({})).await["document"].clone();
    assert_document(&back);
    let mut expected = doc.clone();
    for (key, value) in [
        ("proxy.hasPassword", json!(false)),
        ("scan.hasVirustotalKey", json!(false)),
        ("scan.enabled", json!(false)),
        ("history.keepDays", Value::Null),
    ] {
        expected["settings"][key] = value;
    }
    expected["rules"][1]["enabled"] = json!(false);
    expected["projects"][0]["paused"] = json!(true);
    // Toute destination venue d'un fichier arrive désactivée (décision du 2026-12-17).
    for target in expected["notify"].as_array_mut().unwrap() {
        target["enabled"] = json!(false);
        if target["name"] == "Téléphone" {
            target["hasToken"] = json!(false);
        }
    }
    expected["logins"] = json!([]);
    expected["library"] = back["library"].clone();
    expected["exportedAt"] = back["exportedAt"].clone();
    let sorted = |v: &Value| {
        let mut list = v.as_array().cloned().unwrap_or_default();
        list.sort_by_key(|x| x["name"].as_str().unwrap_or("").to_owned());
        json!(list)
    };
    for key in ["notify", "queues", "schedules"] {
        expected[key] = sorted(&expected[key]);
    }
    let mut back_sorted = back.clone();
    for key in ["notify", "queues", "schedules"] {
        back_sorted[key] = sorted(&back[key]);
    }
    assert_eq!(back_sorted, expected);
    crate::testing::stop(&a).await;
    crate::testing::stop(&b).await;
}

/// Fusion (SPEC §7.27) : rien de la machine n'est supprimé ; chaque élément écarté ou changé
/// l'est avec sa raison.
#[tokio::test]
async fn an_import_merges_and_explains_what_it_leaves() {
    let downloads = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let b = engine(dir.path());
    let mut d = client(&b).await;
    let dest = dir_text(downloads.path());
    d.result(
        "rules.set",
        json!({"rules": [{"name": "Locale", "actions": {"folder": "Locale"}}]}),
    )
    .await;
    d.result(
        "project.set",
        json!({"name": "Mien", "pageUrl": "https://exemple.org/", "destDir": dest}),
    )
    .await;
    d.result(
        "notify.set",
        json!({"name": "Bureau", "kind": "ntfy", "url": "https://ntfy.sh/bureau",
               "token": "jeton-local-essai", "events": ["failed"]}),
    )
    .await;
    d.result(
        "notify.set",
        json!({"name": "Pareille", "kind": "webhook", "url": "https://exemple.org/p",
               "events": ["completed"], "language": "fr"}),
    )
    .await;
    b.import_host_key("sftp.exemple.org", 22, "ssh-ed25519", "SHA256:local")
        .await
        .unwrap();
    #[cfg(windows)]
    let (other, missing) = ("/srv/partage", r"C:\Introuvable\AuroDownloader-essai");
    #[cfg(not(windows))]
    let (other, missing) = (r"D:\Partage", "/introuvable/auro-essai");
    let doc = json!({
        "format": "aurodownloader-settings",
        "version": 1,
        "champInconnu": {"ignoré": true},
        "settings": {
            "downloads.dir": missing,
            "remote.enabled": true,
            "remote.listen": "0.0.0.0:7380",
            "torrent.interface": "tun0",
            "réglage.futur": 1,
            "torrent.ratioLimit": "beaucoup",
            "torrent.seedLimitS": -5,
            "logs.level": "warn",
        },
        "schedules": [{"name": "Extinction", "enabled": true,
                       "rules": {"windows": [{"days": [6], "start": "01:00", "end": "05:00"}],
                                 "onDone": "shutdown"}}],
        "queues": [{"name": "Orpheline", "maxActive": 2, "speedLimitBps": null,
                    "schedule": "Inconnue"}],
        "rules": [
            {"name": "Locale", "actions": {"folder": "Ailleurs"}},
            {"name": "Lointaine", "actions": {"folder": other}},
            {"name": "Cassée", "match": {"categories": ["inconnue"]}},
        ],
        "projects": [
            {"name": "Sans file", "pageUrl": "https://exemple.org/a/", "destDir": dest,
             "queue": "Disparue"},
            {"name": "Dossier absent", "pageUrl": "https://exemple.org/b/", "destDir": missing},
            {"name": "Autre système", "pageUrl": "https://exemple.org/c/", "destDir": other},
        ],
        "notify": [
            {"name": "Gotify", "kind": "gotify", "url": "https://gotify.exemple.org",
             "events": ["failed"], "hasToken": true},
            {"name": "Bureau", "kind": "ntfy", "url": "https://ntfy.exemple.org/bureau",
             "events": ["failed"], "enabled": true, "hasToken": false},
            {"name": "Pareille", "kind": "webhook", "url": "https://exemple.org/p",
             "events": ["completed"], "enabled": true, "discreet": false, "language": "fr",
             "hasToken": false},
            {"name": "Nouvelle", "kind": "webhook", "url": "https://exemple.org/n",
             "events": ["failed"], "enabled": true, "hasToken": false},
        ],
        "hostKeys": [
            {"host": "sftp.exemple.org", "port": 22, "algorithm": "ssh-ed25519",
             "fingerprint": "SHA256:autre"},
            {"host": "", "port": 22, "algorithm": "x", "fingerprint": "SHA256:x"},
        ],
        "library": [{"sha256": "inconnue", "url": "https://h/rien", "tags": ["x"], "note": null}],
    });
    let done = d
        .result("settings.import", json!({"document": doc, "apply": true}))
        .await;
    let reason = |kind: &str, name: &str| item(&done, kind, name)["reason"].clone();
    let warnings = |kind: &str, name: &str| item(&done, kind, name)["warnings"].clone();
    assert_eq!(reason("setting", "downloads.dir"), "DIR_MISSING");
    assert_eq!(reason("setting", "remote.enabled"), "NOT_IMPORTED");
    assert_eq!(reason("setting", "remote.listen"), "NOT_IMPORTED");
    assert_eq!(reason("setting", "torrent.interface"), "NOT_IMPORTED");
    assert_eq!(reason("setting", "réglage.futur"), "UNKNOWN_SETTING");
    assert_eq!(reason("setting", "torrent.ratioLimit"), "INVALID");
    assert_eq!(reason("setting", "torrent.seedLimitS"), "INVALID");
    assert_eq!(item(&done, "setting", "logs.level")["action"], "replace");
    assert_eq!(
        warnings("schedule", "Extinction"),
        json!(["END_ACTION_DISABLED"])
    );
    assert_eq!(warnings("queue", "Orpheline"), json!(["SCHEDULE_MISSING"]));
    assert_eq!(item(&done, "rule", "Locale")["action"], "replace");
    // Refusée par le moteur (chemin relatif invalide ici), ou gardée avec l'avertissement.
    let far = item(&done, "rule", "Lointaine");
    assert!(
        far["reason"] == "PATH_OTHER_SYSTEM" || far["warnings"] == json!(["PATH_OTHER_SYSTEM"]),
        "{far}"
    );
    assert_eq!(reason("rule", "Cassée"), "INVALID");
    assert_eq!(warnings("project", "Sans file"), json!(["QUEUE_MISSING"]));
    assert_eq!(reason("project", "Dossier absent"), "DIR_MISSING");
    assert_eq!(reason("project", "Autre système"), "PATH_OTHER_SYSTEM");
    assert_eq!(reason("notify", "Gotify"), "TOKEN_NEEDED");
    // Le jeton de cette machine ne part pas vers l'adresse venue du fichier.
    let desk = item(&done, "notify", "Bureau");
    assert_eq!(desk["action"], "replace", "{desk}");
    assert_eq!(desk["warnings"], json!(["NOTIFY_DISABLED", "TOKEN_NEEDED"]));
    assert!(
        done["toEnter"]
            .as_array()
            .unwrap()
            .contains(&json!({"kind": "notifyToken", "name": "Bureau"})),
        "{}",
        done["toEnter"]
    );
    assert_eq!(item(&done, "notify", "Pareille")["action"], "same");
    let new = item(&done, "notify", "Nouvelle");
    assert_eq!(
        (new["action"].clone(), new["warnings"].clone()),
        (json!("add"), json!(["NOTIFY_DISABLED"]))
    );
    assert_eq!(reason("hostKey", "sftp.exemple.org:22"), "KEY_DIFFERENT");
    assert_eq!(reason("hostKey", ":22"), "INVALID");
    assert_eq!(done["ignored"], 1);

    let settings = d.result("settings.get", json!({})).await["values"].clone();
    assert_eq!(settings["remote.enabled"], false);
    assert_eq!(settings["logs.level"], "warn");
    let schedule = &d.result("schedule.list", json!({})).await["items"][0];
    assert_eq!(schedule["enabled"], false);
    let rules = d.result("rules.list", json!({})).await["rules"].clone();
    let expected = if far["reason"].is_null() { 2 } else { 1 };
    assert_eq!(rules.as_array().unwrap().len(), expected, "{rules}");
    assert_eq!(rules[0]["name"], "Locale");
    assert_eq!(rules[0]["actions"]["folder"], "Ailleurs");
    let projects = d.result("project.list", json!({})).await["items"].clone();
    let names: Vec<_> = projects
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names.len(), 2);
    assert!(names.contains(&"Mien".to_owned()) && names.contains(&"Sans file".to_owned()));
    let targets = d.result("notify.list", json!({})).await["items"].clone();
    let target = |name: &str| {
        targets
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .cloned()
            .unwrap_or_default()
    };
    assert_eq!(targets.as_array().unwrap().len(), 3, "{targets}");
    let desk = target("Bureau");
    assert_eq!(
        (
            desk["url"].clone(),
            desk["enabled"].clone(),
            desk["hasToken"].clone()
        ),
        (
            json!("https://ntfy.exemple.org/bureau"),
            json!(false),
            json!(false)
        )
    );
    assert_eq!(target("Pareille")["enabled"], true);
    assert_eq!(target("Nouvelle")["enabled"], false);
    let keys = d.result("hostkey.list", json!({})).await["items"].clone();
    assert_eq!(keys.as_array().unwrap().len(), 1);
    assert_eq!(keys[0]["fingerprint"], "SHA256:local");
    crate::testing::stop(&b).await;
}

/// Durée de conservation de la bibliothèque du moteur (`null` : tout garder).
async fn keep_days(d: &mut TestClient) -> Value {
    d.result("settings.get", json!({})).await["values"]["history.keepDays"].clone()
}

/// Audit de la phase 9, P1 et P3 : un import n'abrège jamais la conservation de la
/// bibliothèque (la purge effacerait des entrées sans retour), et n'autorise jamais l'envoi
/// en clair d'un mot de passe.
#[tokio::test]
async fn an_import_never_shortens_the_library_nor_allows_plain_passwords() {
    let dir = tempfile::tempdir().unwrap();
    let b = engine(dir.path());
    let mut d = client(&b).await;
    let import = |settings: Value, logins: Value| {
        json!({"document": {"format": "aurodownloader-settings", "version": 1,
                            "settings": settings, "logins": logins},
               "apply": true})
    };
    // Cette machine garde tout : aucune durée n'est importée.
    let done = d
        .result(
            "settings.import",
            import(json!({"history.keepDays": 30}), json!([])),
        )
        .await;
    assert_eq!(
        item(&done, "setting", "history.keepDays")["reason"],
        "KEEP_DAYS_SHORTER",
        "{done}"
    );
    assert_eq!(keep_days(&mut d).await, Value::Null);
    // 90 jours ici : 30 est écarté, 365 et « tout garder » sont importés.
    d.result("settings.set", json!({"values": {"history.keepDays": 90}}))
        .await;
    let done = d
        .result(
            "settings.import",
            import(json!({"history.keepDays": 30}), json!([])),
        )
        .await;
    assert_eq!(
        item(&done, "setting", "history.keepDays")["reason"],
        "KEEP_DAYS_SHORTER"
    );
    assert_eq!(keep_days(&mut d).await, 90);
    for longer in [json!(365), Value::Null] {
        let done = d
            .result(
                "settings.import",
                import(json!({"history.keepDays": longer}), json!([])),
            )
            .await;
        assert_eq!(
            item(&done, "setting", "history.keepDays")["action"],
            "replace"
        );
        assert_eq!(keep_days(&mut d).await, longer);
    }

    // Identifiant existant, sans envoi en clair : le fichier ne l'active pas.
    d.result(
        "login.set",
        json!({"site": "ftp://ftp.exemple.org", "username": "moi", "password": "mdp-essai"}),
    )
    .await;
    let done = d
        .result(
            "settings.import",
            import(
                json!({}),
                json!([
                    {"site": "ftp://ftp.exemple.org", "username": "moi", "allowPlain": true},
                    {"site": "ftp://neuf.exemple.org", "username": "moi", "allowPlain": true},
                ]),
            ),
        )
        .await;
    let old = item(&done, "login", "ftp://ftp.exemple.org");
    assert_eq!(old["action"], "same", "{old}");
    assert_eq!(old["warnings"], json!(["PLAIN_NOT_IMPORTED"]));
    let logins = d.result("login.list", json!({})).await["items"].clone();
    assert_eq!(logins.as_array().unwrap().len(), 1);
    assert_eq!(logins[0]["allowPlain"], false);
    // Identifiant nouveau : à saisir, case décochée.
    let new = item(&done, "login", "ftp://neuf.exemple.org");
    assert_eq!(new["reason"], "PASSWORD_NEEDED");
    assert_eq!(new["warnings"], json!(["PLAIN_NOT_IMPORTED"]));
    let to_enter = done["toEnter"].as_array().unwrap();
    assert_eq!(to_enter.len(), 1, "{to_enter:?}");
    assert_eq!(to_enter[0]["allowPlain"], false);
    crate::testing::stop(&b).await;
}

/// Un fichier de réglages n'active ni ne change jamais le rangement selon l'âge d'une règle
/// (SPEC §7.33) ; celle d'ici garde le sien, et importer deux fois ne change plus rien.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_import_never_turns_on_tidying_by_age() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path());
    let mut c = client(&e).await;
    let rule = |name: &str, age: Value| {
        json!({"name": name, "enabled": true, "match": {"categories": ["music"]},
               "actions": {"folder": "Musique", "age": age}})
    };
    let here = json!({"days": 90, "action": "move", "folder": "Archives"});
    c.result("rules.set", json!({"rules": [rule("Ici", here.clone())]}))
        .await;
    let trash = json!({"days": 1, "action": "trash"});
    let document = json!({"format": "aurodownloader-settings", "version": 1, "rules": [
        rule("Ailleurs", trash.clone()),
        rule("", trash.clone()),
        rule("Ici", trash),
    ]});
    let done = c
        .result(
            "settings.import",
            json!({"document": document.clone(), "apply": true}),
        )
        .await;
    for (name, action) in [("Ailleurs", "add"), ("", "add"), ("Ici", "same")] {
        let found = item(&done, "rule", name);
        assert_eq!(found["action"], action, "{found}");
        assert_eq!(found["warnings"], json!(["AGE_NOT_IMPORTED"]));
    }
    let rules = c.result("rules.list", json!({})).await["rules"].clone();
    assert_eq!(rules[0]["actions"]["age"], here);
    assert_eq!(rules[1]["actions"]["age"], Value::Null);
    assert_eq!(rules[2]["actions"]["age"], Value::Null);
    let again = c
        .result("settings.import", json!({"document": document}))
        .await;
    for name in ["Ailleurs", "", "Ici"] {
        assert_eq!(item(&again, "rule", name)["action"], "same");
    }
    crate::testing::stop(&e).await;
}

/// Un fichier de réglages n'active jamais la mise à la corbeille des archives d'une règle
/// (audit de la phase 10, Q3) : l'extraction reste, à cocher à la main ; une règle d'ici qui
/// l'a déjà la garde ; importer deux fois ne change plus rien, même une règle sans nom.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_import_never_turns_on_the_trash_of_a_rule() {
    let dir = tempfile::tempdir().unwrap();
    let e = engine(dir.path());
    let mut c = client(&e).await;
    let rule = |name: &str, category: &str, extract: Value| {
        json!({"name": name, "enabled": true, "match": {"categories": [category]},
               "actions": {"extract": extract}})
    };
    c.result(
        "rules.set",
        json!({"rules": [rule("Ici", "compressed", json!({"trash": true}))]}),
    )
    .await;
    let document = json!({"format": "aurodownloader-settings", "version": 1, "rules": [
        rule("Ailleurs", "compressed", json!({"trash": true})),
        rule("", "documents", json!({"trash": true})),
        rule("Ici", "compressed", json!({"trash": true})),
        rule("Seule", "music", json!({"trash": false})),
    ]});
    let preview = c
        .result("settings.import", json!({"document": document}))
        .await;
    for name in ["Ailleurs", ""] {
        let found = item(&preview, "rule", name);
        assert_eq!(found["action"], "add");
        assert_eq!(found["warnings"], json!(["TRASH_DISABLED"]));
        assert_eq!(
            found["value"]["actions"]["extract"],
            json!({"trash": false})
        );
        assert_eq!(found["value"]["enabled"], true);
    }
    assert_eq!(item(&preview, "rule", "Ici")["action"], "same");
    assert_eq!(item(&preview, "rule", "Seule")["warnings"], json!([]));
    c.result(
        "settings.import",
        json!({"document": document, "apply": true}),
    )
    .await;
    let rules = c.result("rules.list", json!({})).await["rules"].clone();
    let trash: Vec<&Value> = rules
        .as_array()
        .unwrap()
        .iter()
        .map(|r| &r["actions"]["extract"]["trash"])
        .collect();
    assert_eq!(json!(trash), json!([true, false, false, false]));
    let again = c
        .result("settings.import", json!({"document": document}))
        .await;
    for found in again["items"].as_array().unwrap() {
        assert_eq!(found["action"], "same", "{found}");
    }
    crate::testing::stop(&e).await;
}

/// Documents refusés, groupes, portées.
#[tokio::test]
async fn bad_documents_and_other_scopes_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let b = engine(dir.path());
    let mut d = client(&b).await;
    let ok = json!({"format": "aurodownloader-settings", "version": 1});
    let mut future = ok.clone();
    future["version"] = json!(2);
    let mut text_version = ok.clone();
    text_version["version"] = json!("1");
    let mut bad_list = ok.clone();
    bad_list["rules"] = json!({"name": "x"});
    let mut bad_settings = ok.clone();
    bad_settings["settings"] = json!([1]);
    // Plus de 16 Mio : refusé avant toute lecture.
    let mut big = ok.clone();
    big["library"] = json!([{"url": "https://h/x", "note": "n".repeat(17 << 20)}]);
    for (document, code) in [
        (json!("texte"), "INVALID_PARAMS"),
        (json!({"version": 1}), "IMPORT_UNSUPPORTED"),
        (
            json!({"format": "autre", "version": 1}),
            "IMPORT_UNSUPPORTED",
        ),
        (future, "IMPORT_UNSUPPORTED"),
        (text_version, "INVALID_PARAMS"),
        (bad_list, "INVALID_PARAMS"),
        (bad_settings, "INVALID_PARAMS"),
        (big, "INVALID_PARAMS"),
    ] {
        assert_eq!(
            d.error_code("settings.import", json!({"document": document}))
                .await,
            code,
            "{document:.200}"
        );
    }
    for groups in [json!([]), json!(["inconnu"]), json!("engine")] {
        assert_eq!(
            d.error_code("settings.export", json!({"groups": groups}))
                .await,
            "INVALID_PARAMS"
        );
    }
    let empty = d
        .result("settings.import", json!({"document": ok, "apply": true}))
        .await;
    assert_eq!(empty["items"], json!([]));
    let mut control = TestClient::connect(&b);
    let mut params = hello();
    params["scope"] = json!("control");
    control.result("engine.hello", params).await;
    for method in ["settings.export", "settings.import"] {
        assert_eq!(
            control.error_code(method, json!({"document": ok})).await,
            "UNAUTHORIZED"
        );
    }
    crate::testing::stop(&b).await;
}

/// Import sous Android (SPEC §7.27, phase 10, étape 2) : règles et antivirus laissés
/// (`without`), chaque projet rangé dans un sous-dossier à son nom nettoyé du dossier de
/// l'appareil (`projectDir`), créé seulement à l'écriture ; paramètres faux refusés.
#[tokio::test]
async fn an_import_on_a_device_leaves_rules_and_scan_and_files_projects_by_name() {
    use crate::net::filename::{NameRules, sanitize};
    let downloads = tempfile::tempdir().unwrap();
    let first = tempfile::tempdir().unwrap();
    let a = engine(first.path());
    let mut c = client(&a).await;
    configure(&mut c, downloads.path()).await;
    let mut doc = c.result("settings.export", json!({})).await["document"].clone();
    crate::testing::stop(&a).await;
    // Un nom qui n'est pas un nom de dossier tel quel, et un dossier de l'autre système.
    let odd = "Veille : a/b";
    let mut other = doc["projects"][0].clone();
    other["name"] = json!(odd);
    other["destDir"] = json!(if cfg!(windows) {
        "/srv/data"
    } else {
        "C:\\Données"
    });
    other["schedule"] = Value::Null;
    doc["projects"].as_array_mut().unwrap().push(other);

    let second = tempfile::tempdir().unwrap();
    let device = tempfile::tempdir().unwrap();
    let b = engine(second.path());
    let mut d = client(&b).await;
    let params = json!({"document": doc, "projectDir": dir_text(device.path()),
                        "without": ["rules", "scan"]});
    let preview = d.result("settings.import", params.clone()).await;
    for (kind, name) in [("rule", "Images"), ("rule", "Analyse"), ("scan", "scan")] {
        let i = item(&preview, kind, name);
        assert_eq!(i["action"], "skip", "{i}");
        assert_eq!(i["reason"], "NOT_ON_THIS_DEVICE", "{i}");
    }
    let docs_dir = device.path().join("Docs");
    let odd_dir = device.path().join(sanitize(odd, NameRules::native()));
    let docs = item(&preview, "project", "Docs");
    assert_eq!(docs["action"], "add");
    assert_eq!(docs["value"]["destDir"], json!(dir_text(&docs_dir)));
    assert_eq!(docs["warnings"], json!(["PAUSED"]));
    let odd_item = item(&preview, "project", odd);
    assert_eq!(odd_item["action"], "add", "{odd_item}");
    assert_eq!(odd_item["value"]["destDir"], json!(dir_text(&odd_dir)));
    assert!(!docs_dir.exists(), "aperçu sans dossier créé");

    let done = d
        .result(
            "settings.import",
            json!({"document": doc, "projectDir": dir_text(device.path()),
                   "without": ["rules", "scan"], "apply": true}),
        )
        .await;
    assert_eq!(item(&done, "project", "Docs")["action"], "add", "{done}");
    assert_eq!(item(&done, "project", odd)["action"], "add", "{done}");
    assert!(docs_dir.is_dir() && odd_dir.is_dir());
    assert_eq!(d.result("rules.list", json!({})).await["rules"], json!([]));
    let scan = d.result("scan.get", json!({})).await;
    assert_ne!(scan["antivirus"], "custom", "{scan}");
    let projects = d.result("project.list", json!({})).await["items"].clone();
    let dir_of = |name: &str| {
        projects
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()["destDir"]
            .clone()
    };
    assert_eq!(dir_of("Docs"), json!(dir_text(&docs_dir)));
    assert_eq!(dir_of(odd), json!(dir_text(&odd_dir)));
    // De nouveau : rien à changer.
    let again = d.result("settings.import", params).await;
    assert_eq!(item(&again, "project", "Docs")["action"], "same", "{again}");
    assert_eq!(item(&again, "project", odd)["action"], "same", "{again}");

    let missing = device.path().join("absent");
    for (key, value) in [
        ("projectDir", json!("relatif")),
        ("projectDir", json!(dir_text(&missing))),
        ("projectDir", json!(3)),
        ("without", json!(["notify"])),
        ("without", json!("rules")),
    ] {
        let mut p = json!({"document": doc});
        p[key] = value.clone();
        assert_eq!(
            d.error_code("settings.import", p).await,
            "INVALID_PARAMS",
            "{key} {value}"
        );
    }
    crate::testing::stop(&b).await;
}

/// Essai de migration de la porte de la phase 9 : deux copies d'un même fichier (même
/// SHA-256, même adresse : l'élément d'un flux qui pointe vers un fichier déjà téléchargé)
/// gardent chacune leurs tags. Avant le correctif, ceux de la copie annotée allaient vers la
/// plus récente.
#[tokio::test]
async fn copies_of_one_file_keep_their_own_tags() {
    let rows: [Entry; 3] = [
        (
            "a-notice",
            Some("aa"),
            Some("https://h/n.txt"),
            &["avant"],
            Some("note"),
        ),
        ("b-episode", Some("aa"), Some("https://h/n.txt"), &[], None),
        (
            "c-ailleurs",
            Some("aa"),
            Some("https://ailleurs/n.txt"),
            &["autre"],
            None,
        ),
    ];
    let first = tempfile::tempdir().unwrap();
    library(first.path(), &rows);
    let a = engine(first.path());
    let mut c = client(&a).await;
    let doc = c
        .result("settings.export", json!({"groups": ["library"]}))
        .await["document"]
        .clone();
    assert_document(&doc);
    assert_eq!(doc["library"][0]["name"], "a-notice");
    // Sur la même machine : rien à changer.
    let again = c
        .result("settings.import", json!({"document": doc, "apply": true}))
        .await;
    for i in again["items"].as_array().unwrap() {
        assert_eq!(i["action"], "same", "{i}");
    }
    crate::testing::stop(&a).await;

    // Sur une autre machine aux mêmes copies, sans annotation : chacune reçoit les siennes.
    let second = tempfile::tempdir().unwrap();
    library(
        second.path(),
        &rows.map(|(id, sha, url, _, _)| (id, sha, url, &[][..], None)),
    );
    let b = engine(second.path());
    let mut d = client(&b).await;
    d.result("settings.import", json!({"document": doc, "apply": true}))
        .await;
    let entries = d.result("history.list", json!({})).await["items"].clone();
    let tags = |id: &str| {
        entries
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["historyId"] == id)
            .unwrap()["tags"]
            .clone()
    };
    assert_eq!(tags("a-notice"), json!(["avant"]));
    assert_eq!(tags("b-episode"), json!([]));
    assert_eq!(tags("c-ailleurs"), json!(["autre"]));

    // Un fichier d'avant ce champ (sans `name`) se lit toujours : l'adresse départage.
    let mut old = doc.clone();
    for e in old["library"].as_array_mut().unwrap() {
        e.as_object_mut().unwrap().remove("name");
    }
    let preview = d.result("settings.import", json!({"document": old})).await;
    assert_eq!(preview["ignored"], 0);
    crate::testing::stop(&b).await;
}

/// Une valeur JSON au hasard, chemins et noms connus compris.
fn any_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        (-1e6f64..1e6).prop_map(Value::from),
        prop_oneof![
            Just("C:\\x".to_owned()),
            Just("/tmp".to_owned()),
            Just("SHA256:abc".to_owned()),
            Just("{chemin}".to_owned()),
            Just("shutdown".to_owned()),
            Just("custom".to_owned()),
            Just("https://exemple.org/".to_owned()),
            "[a-zé{}:/\\\\.]{0,12}",
        ]
        .prop_map(Value::from),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..4).prop_map(Value::from),
            proptest::collection::btree_map(
                prop_oneof![
                    Just("name".to_owned()),
                    Just("enabled".to_owned()),
                    Just("actions".to_owned()),
                    Just("command".to_owned()),
                    Just("program".to_owned()),
                    Just("schedule".to_owned()),
                    Just("every".to_owned()),
                    Just("rules".to_owned()),
                    Just("windows".to_owned()),
                    "[a-z]{1,6}",
                ],
                inner,
                0..4,
            )
            .prop_map(|m| Value::Object(m.into_iter().collect())),
        ]
    })
}

/// Fuzzing du lecteur (SPEC §7.27) : un document abîmé au hasard, à partir d'un vrai, ne
/// fait jamais d'erreur interne ; ce qui en entre garde ses garde-fous.
#[tokio::test]
async fn damaged_documents_never_break_the_import() {
    let downloads = tempfile::tempdir().unwrap();
    let first = tempfile::tempdir().unwrap();
    let a = engine(first.path());
    let mut c = client(&a).await;
    configure(&mut c, downloads.path()).await;
    let template = c.result("settings.export", json!({})).await["document"].clone();
    crate::testing::stop(&a).await;

    let dir = tempfile::tempdir().unwrap();
    let b = engine(dir.path());
    let mut d = client(&b).await;
    let sections = [
        "settings",
        "schedules",
        "queues",
        "rules",
        "projects",
        "notify",
        "logins",
        "hostKeys",
        "library",
    ];
    let fields = [
        "name",
        "enabled",
        "rules",
        "schedule",
        "actions",
        "match",
        "program",
        "url",
        "kind",
        "events",
        "maxActive",
        "pageUrl",
        "destDir",
        "paused",
        "scan.antivirus",
        "scan.enabled",
        "scan.program",
        "downloads.dir",
        "fingerprint",
        "tags",
        "note",
    ];
    let mut runner = TestRunner::deterministic();
    let strategy = proptest::collection::vec(
        (
            0..sections.len(),
            0..fields.len(),
            any::<bool>(),
            any_json(),
        ),
        1..4,
    );
    let cases = std::env::var("AURO_FUZZ_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(60u32);
    for case in 0..cases {
        let damages = strategy.new_tree(&mut runner).unwrap().current();
        let mut doc = template.clone();
        for (section, field, whole, value) in damages {
            let section = sections[section];
            let target = &mut doc[section];
            if whole {
                *target = value;
            } else if let Some(first) = target.as_array_mut().and_then(|l| l.first_mut()) {
                // Un premier élément déjà abîmé en autre chose qu'un objet est remplacé :
                // `first[champ] = …` paniquerait (dans le test, pas dans le moteur).
                match first.as_object_mut() {
                    Some(object) => {
                        object.insert(fields[field].to_owned(), value);
                    }
                    None => *first = value,
                }
            } else if let Some(object) = target.as_object_mut() {
                object.insert(fields[field].to_owned(), value);
            }
        }
        for apply in [false, true] {
            let reply = d
                .result_or_error("settings.import", json!({"document": doc, "apply": apply}))
                .await;
            if let Err(code) = &reply {
                assert_eq!(code, "INVALID_PARAMS", "cas {case} : {doc}");
            }
        }
    }
    // Garde-fous : rien n'est entré qui lancerait un programme, éteindrait la machine ou
    // ferait lire le réseau à heure fixe.
    for rule in d.result("rules.list", json!({})).await["rules"]
        .as_array()
        .unwrap()
    {
        assert!(
            rule["actions"]["command"].is_null() || rule["enabled"] == false,
            "{rule}"
        );
    }
    let scan = d.result("scan.get", json!({})).await;
    assert!(
        scan["antivirus"] != "custom" || scan["enabled"] == false,
        "{scan}"
    );
    for schedule in d.result("schedule.list", json!({})).await["items"]
        .as_array()
        .unwrap()
    {
        assert!(
            schedule["rules"]["onDone"] == "none" || schedule["enabled"] == false,
            "{schedule}"
        );
    }
    for project in d.result("project.list", json!({})).await["items"]
        .as_array()
        .unwrap()
    {
        assert!(
            project["schedule"].is_null() || project["paused"] == true,
            "{project}"
        );
    }
    for target in d.result("notify.list", json!({})).await["items"]
        .as_array()
        .unwrap()
    {
        assert_eq!(target["enabled"], false, "{target}");
    }
    assert_eq!(d.result("login.list", json!({})).await["items"], json!([]));
    crate::testing::stop(&b).await;
}
