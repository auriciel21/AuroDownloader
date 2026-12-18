//! `Host` sur la machine de développement : la même connexion que dans l'application,
//! sans Android.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use auro_engine::export::FolderHost;
use auro_engine::testing::{FileSite, content, serve_file};
use serde_json::{Value, json};

use super::*;

const WAIT: Duration = Duration::from_secs(30);

/// Messages reçus du moteur, lus au fil des attentes.
struct Inbox(mpsc::Receiver<String>);

impl Inbox {
    /// Démarre un moteur sur `db`. Un moteur arrêté juste avant peut tenir encore le verrou
    /// de la base : son arrêt rend la main après `SHUTDOWN` même si un vidage sur disque
    /// traîne (pauses de plusieurs secondes vues sous WSL, 2026-11-28) ; on attend qu'il
    /// le rende, `WAIT` au plus.
    fn start(db: &Path) -> (Host, Inbox) {
        Inbox::start_with(db, None)
    }

    /// Démarre un moteur sur `db` avec des destinations documents (SPEC §7.5 bis).
    fn start_with(db: &Path, documents: Option<Documents>) -> (Host, Inbox) {
        Inbox::start_full(db, documents, None)
    }

    /// Démarre un moteur sur `db` avec la clé de son coffre en fichier (SPEC §4.4).
    fn start_with_key(db: &Path, key: &[u8; KEY_LEN]) -> (Host, Inbox) {
        Inbox::start_full(db, None, Some(key))
    }

    fn start_full(
        db: &Path,
        documents: Option<Documents>,
        key: Option<&[u8; KEY_LEN]>,
    ) -> (Host, Inbox) {
        let end = Instant::now() + WAIT;
        loop {
            let (tx, rx) = mpsc::channel();
            match Host::start(db, documents.clone(), key, move |line| {
                let _ = tx.send(line);
            }) {
                Ok(host) => return (host, Inbox(rx)),
                Err(e) if e.contains("déjà ouverte") && Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => panic!("{e}"),
            }
        }
    }

    /// Premier message qui satisfait `wanted` ; les autres sont passés.
    fn wait(&self, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
        let end = Instant::now() + WAIT;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let line = self
                .0
                .recv_timeout(left)
                .unwrap_or_else(|_| panic!("pas de message : {what}"));
            let message: Value = serde_json::from_str(&line).expect("une ligne JSON par message");
            if wanted(&message) {
                return message;
            }
        }
    }

    fn reply(&self, id: u64) -> Value {
        let reply = self.wait(&format!("réponse {id}"), |m| m["id"] == json!(id));
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    }
}

fn call(host: &Host, id: u64, method: &str, params: Value) {
    host.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string());
}

/// Coffre par le Keystore (SPEC §4.4, phase 10, étape 2) : avec la clé de l'application, un
/// mot de passe va au coffre en fichier à côté de la base ; la même clé le rouvre ; une
/// autre clé (Keystore perdu) le met de côté et le dit, sans bloquer le démarrage ; sans
/// clé, les secrets restent en mémoire et le fichier n'est pas touché.
#[test]
fn the_vault_opens_with_the_app_key_and_is_set_aside_with_another() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("auro.db");
    let vault = dir.path().join("auro.vault");
    let aside = dir.path().join("auro.vault.illisible");
    let key = [7u8; KEY_LEN];

    let (host, inbox) = Inbox::start_with_key(&db, &key);
    assert!(!host.vault_set_aside());
    call(
        &host,
        1,
        "login.set",
        json!({"site": "ftp.exemple.org", "username": "moi", "password": "s3cr3t-du-site"}),
    );
    inbox.reply(1);
    host.stop();
    let sealed = std::fs::read(&vault).expect("mot de passe au coffre en fichier");
    assert!(
        !sealed.windows(6).any(|w| w == b"s3cr3t"),
        "chiffré dans le fichier"
    );

    let (host, inbox) = Inbox::start_with_key(&db, &key);
    assert!(!host.vault_set_aside(), "la même clé rouvre le coffre");
    call(&host, 1, "login.list", json!({}));
    assert_eq!(inbox.reply(1)["items"][0]["username"], "moi");
    host.stop();
    assert_eq!(std::fs::read(&vault).unwrap(), sealed);

    // Sans clé : la mémoire, le fichier n'est pas touché.
    let (host, _inbox) = Inbox::start(&db);
    assert!(!host.vault_set_aside());
    host.stop();
    assert_eq!(std::fs::read(&vault).unwrap(), sealed);
    assert!(!aside.exists());

    // Une autre clé : coffre mis de côté, dit à l'application ; l'identifiant reste.
    let (host, inbox) = Inbox::start_with_key(&db, &[9u8; KEY_LEN]);
    assert!(host.vault_set_aside());
    call(&host, 1, "login.list", json!({}));
    assert_eq!(inbox.reply(1)["items"][0]["site"], "ftp.exemple.org");
    host.stop();
    assert_eq!(std::fs::read(&aside).unwrap(), sealed);
}

#[test]
fn the_engine_answers_downloads_and_keeps_its_tasks_across_restarts() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("auro.db");
    let downloads = dir.path().join("dl");
    std::fs::create_dir(&downloads).unwrap();
    let len = 300_000;
    let server = serve_file(Arc::new(Mutex::new(FileSite::new(len as u64))));

    let (host, inbox) = Inbox::start(&db);
    // Un message écrit sur plusieurs lignes reste un seul message.
    host.send("{\"jsonrpc\": \"2.0\",\n \"id\": 1,\n \"method\": \"settings.get\"}");
    assert!(inbox.reply(1)["values"].is_object());

    // Le moteur de l'application démarre sans réseau : elle le dit utilisable.
    call(&host, 9, "engine.setNetwork", json!({"usable": true}));
    assert_eq!(inbox.reply(9)["usable"], true);
    call(&host, 2, "events.subscribe", json!({"topics": ["tasks"]}));
    inbox.reply(2);
    call(
        &host,
        3,
        "task.add",
        json!({"sources": [{"url": server.url("/a.bin")}],
               "destDir": downloads.to_str().unwrap()}),
    );
    let id = inbox.reply(3)["taskId"].as_str().unwrap().to_owned();
    inbox.wait("fin du téléchargement", |m| {
        m["method"] == "task.stateChanged"
            && m["params"]["taskId"] == json!(id)
            && m["params"]["to"] == "completed"
    });
    assert_eq!(
        std::fs::read(downloads.join("a.bin")).unwrap(),
        content(len)
    );
    host.stop();

    // Même base, nouveau démarrage : la tâche est toujours là, terminée.
    let (host, inbox) = Inbox::start(&db);
    call(&host, 1, "task.get", json!({"taskId": id}));
    assert_eq!(inbox.reply(1)["state"], "completed");
    host.stop();
}

/// Destination document (SPEC §7.5 bis) : un hôte qui ouvre des documents fait annoncer la
/// capacité `documents` ; le fichier se télécharge dans le dossier d'attente, puis passe
/// dans le document créé par l'hôte (ici un dossier ordinaire, comme le faux hôte d'`aurod`).
#[test]
fn a_host_with_documents_copies_the_file_into_the_chosen_tree() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("auro.db");
    let root = dir.path().join("documents");
    std::fs::create_dir_all(root.join("Musique")).unwrap();
    let staging = dir.path().join("attente");
    let len = 300_000;
    let server = serve_file(Arc::new(Mutex::new(FileSite::new(len as u64))));

    // Sans documents, la capacité manque.
    let (host, inbox) = Inbox::start(&db);
    call(
        &host,
        1,
        "engine.hello",
        json!({"client": {"name": "essai", "version": "0"}, "protocol": {"min": "1.0", "max": "1.0"}}),
    );
    let capabilities = inbox.reply(1)["capabilities"].clone();
    assert!(
        !capabilities
            .as_array()
            .unwrap()
            .contains(&json!("documents")),
        "{capabilities}"
    );
    host.stop();

    let documents = Documents {
        host: Arc::new(FolderHost::new(&root)),
        staging: staging.clone(),
        pace: None,
    };
    let (host, inbox) = Inbox::start_with(&db, Some(documents));
    call(
        &host,
        1,
        "engine.hello",
        json!({"client": {"name": "essai", "version": "0"}, "protocol": {"min": "1.0", "max": "1.0"}}),
    );
    let capabilities = inbox.reply(1)["capabilities"].clone();
    assert!(
        capabilities
            .as_array()
            .unwrap()
            .contains(&json!("documents")),
        "{capabilities}"
    );
    call(&host, 2, "engine.setNetwork", json!({"usable": true}));
    inbox.reply(2);
    call(&host, 3, "events.subscribe", json!({"topics": ["tasks"]}));
    inbox.reply(3);
    call(
        &host,
        4,
        "task.add",
        json!({"sources": [{"url": server.url("/a.bin")}],
               "destTree": FolderHost::tree("Musique"),
               "destLabel": "Carte SD › Musique"}),
    );
    let id = inbox.reply(4)["taskId"].as_str().unwrap().to_owned();
    inbox.wait("fin de la copie", |m| {
        m["method"] == "task.stateChanged"
            && m["params"]["taskId"] == json!(id)
            && m["params"]["to"] == "completed"
    });
    assert_eq!(
        std::fs::read(root.join("Musique").join("a.bin")).unwrap(),
        content(len)
    );
    call(&host, 5, "task.get", json!({"taskId": id}));
    let task = inbox.reply(5);
    assert_eq!(task["export"]["state"], "done", "{task}");
    assert_eq!(task["export"]["label"], "Carte SD › Musique");
    assert_eq!(task["export"]["documentName"], "a.bin");
    assert_eq!(
        task["export"]["documentUri"],
        json!(FolderHost::tree("Musique/a.bin"))
    );
    // Le fichier d'attente est parti.
    assert_eq!(std::fs::read_dir(&staging).unwrap().count(), 0);
    host.stop();
}
