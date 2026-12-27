//! Extraction par une règle (SPEC §7.28, lot 3) : chaîne analyse, extraction, commande,
//! corbeille ; refus, échec, relance, arrêt du moteur. La corbeille est toujours un
//! dossier d'essai (`Recycle::Folder`), jamais celle de l'utilisateur.

use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::time::timeout;

use crate::extract::tests::{ZipFile, zip_raw};
use crate::net::Client;
use crate::recycle::Recycle;
use crate::rules::Rule;
use crate::scheduler::{
    AddTask, Config, DISK_RECHECK, Engine, Event, ExtractAsk, ExtractSource, Planning,
};
use crate::store::extractions::{self, ExtractState, Extraction};
use crate::store::tasks::TaskState;
use crate::testing::{self, serve_bytes};
use crate::transfer::Options;

const WAIT: Duration = Duration::from_secs(30);

fn engine(dir: &Path, pace: Duration) -> Engine {
    Engine::start(Config {
        db_path: dir.join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            connections: Some(1),
            extract_pace: pace,
            recycle: Recycle::Folder(dir.join("corbeille")),
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap()
}

/// ZIP de deux fichiers sans dossier de tête.
fn photos() -> Vec<u8> {
    zip_raw(
        &[],
        &[
            ZipFile::stored("a.txt", b"premier"),
            ZipFile::stored("sous/b.txt", b"second"),
        ],
    )
}

/// Une commande du système qui écrit ses arguments (puis la variable d'environnement
/// `env`) dans un fichier.
fn writes(out: &Path, args: &[&str], env: Option<&str>) -> Value {
    let out = out.to_str().unwrap();
    if cfg!(windows) {
        let var = env.map(|v| format!("%{v}%"));
        let mut all = vec!["/c", "echo"];
        all.extend_from_slice(args);
        all.extend(var.as_deref());
        all.extend_from_slice(&[">", out]);
        json!({"program": r"C:\Windows\System32\cmd.exe", "args": all})
    } else {
        let var = env.map(|v| format!(r#" "${v}""#)).unwrap_or_default();
        let script = format!(r#"out="$1"; shift; echo "$@"{var} > "$out""#);
        let mut all = vec!["-c", script.as_str(), "sh", out];
        all.extend_from_slice(args);
        json!({"program": "/bin/sh", "args": all})
    }
}

async fn rule(engine: &Engine, actions: Value) {
    let rule = Rule::from_json(&json!({"ruleId": "regle", "actions": actions})).unwrap();
    engine.set_rules(vec![rule]).await.unwrap();
}

/// Télécharge `bytes` sous `name` dans `dir`, jusqu'à `completed` ou `failed`.
async fn download(engine: &Engine, dir: &Path, bytes: Vec<u8>, name: &str) -> (String, TaskState) {
    let (server, _) = serve_bytes(bytes, true);
    let mut events = engine.subscribe();
    let id = engine
        .add(AddTask {
            url: server.url(&format!("/{name}")),
            dest_dir: Some(dir.to_str().unwrap().to_owned()),
            ..AddTask::default()
        })
        .await
        .unwrap();
    let end = until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    (id, end)
}

async fn until(
    events: &mut broadcast::Receiver<Event>,
    task_id: &str,
    last: &[TaskState],
) -> TaskState {
    timeout(WAIT, async {
        loop {
            match events.recv().await {
                Ok(Event::StateChanged { task_id: t, to, .. })
                    if t == task_id && last.contains(&to) =>
                {
                    return to;
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("moteur arrêté"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{task_id} jamais {last:?}"))
}

fn rows(base: &Path, task_id: &str) -> Vec<Extraction> {
    let conn = crate::store::open(&base.join("auro.db")).unwrap();
    let mut stmt = conn
        .prepare("SELECT id FROM extractions WHERE task_id = ?1 ORDER BY created_at, rowid")
        .unwrap();
    let ids: Vec<String> = stmt
        .query_map([task_id], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    ids.iter()
        .map(|id| extractions::get(&conn, id).unwrap().unwrap())
        .collect()
}

fn task_error(base: &Path, task_id: &str) -> (Option<String>, Option<String>) {
    let conn = crate::store::open(&base.join("auro.db")).unwrap();
    let task = crate::store::tasks::load_task(&conn, task_id).unwrap();
    (task.error_code, task.error_detail)
}

/// Ce qu'un dossier contient, noms triés.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn words(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap()
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// L'archive reconnue s'extrait à côté d'elle avant la commande, qui reçoit le résultat
/// (`{extrait}`, `AURO_EXTRACTED`) ; l'archive reste, l'extraction est notée par la règle.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rule_extracts_the_archive_before_the_command() {
    let base = tempfile::tempdir().unwrap();
    let dl = base.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let engine = engine(base.path(), Duration::ZERO);
    let out = base.path().join("commande.txt");
    let command = writes(&out, &["{extrait}"], Some("AURO_EXTRACTED"));
    rule(&engine, json!({"extract": {}, "command": command})).await;
    let mut events = engine.subscribe();
    let (id, end) = download(&engine, &dl, photos(), "photos.zip").await;
    assert_eq!(
        end,
        TaskState::Completed,
        "{:?}",
        task_error(base.path(), &id)
    );

    let result = dl.join("photos");
    assert_eq!(std::fs::read(result.join("a.txt")).unwrap(), b"premier");
    assert_eq!(
        std::fs::read(result.join("sous").join("b.txt")).unwrap(),
        b"second"
    );
    assert_eq!(
        names(&dl),
        ["photos", "photos.zip"],
        "archive gardée, rien d'autre"
    );
    let result_text = result.to_string_lossy().into_owned();
    assert_eq!(words(&out), [result_text.clone(), result_text]);
    let [row] = rows(base.path(), &id).try_into().unwrap();
    assert!(row.by_rule);
    assert_eq!(row.state, ExtractState::Done);
    assert_eq!(row.result_path().unwrap(), result);
    assert!(!extractions::trashed(&row));
    // Annoncée comme une extraction à la demande.
    let mut announced = Vec::new();
    timeout(WAIT, async {
        loop {
            if let Ok(Event::Extract { extraction, .. }) = events.recv().await {
                announced.push(extraction.state);
                if extraction.state == ExtractState::Done {
                    return;
                }
            }
        }
    })
    .await
    .expect("fin de l'extraction jamais annoncée");
    // La boucle relit la ligne en l'annonçant : une petite archive peut être déjà finie à la
    // première annonce (CI n° 201). `running` se vérifie sur une extraction ralentie, plus bas.
    assert!(
        announced.iter().all(|s| matches!(
            s,
            ExtractState::Running | ExtractState::Committing | ExtractState::Done
        )),
        "{announced:?}"
    );
    // Le résultat se voit depuis l'entrée de la bibliothèque, faite après.
    let found = engine
        .latest_extractions(vec![ExtractSource::History(
            crate::store::history::id_for_task(
                &crate::store::open(&base.path().join("auro.db")).unwrap(),
                &id,
            )
            .unwrap()
            .unwrap(),
        )])
        .await
        .unwrap();
    assert_eq!(found[0].as_ref().unwrap().id, row.id);
    testing::stop(&engine).await;
}

/// Avec la corbeille demandée, l'archive y va après l'extraction et la commande ; la tâche
/// se termine, son fichier introuvable.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_archive_goes_to_the_trash_after_its_extraction() {
    let base = tempfile::tempdir().unwrap();
    let dl = base.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let engine = engine(base.path(), Duration::ZERO);
    let out = base.path().join("commande.txt");
    let command = writes(&out, &["{chemin}"], None);
    rule(
        &engine,
        json!({"extract": {"trash": true}, "command": command}),
    )
    .await;
    let (id, end) = download(&engine, &dl, photos(), "photos.zip").await;
    assert_eq!(
        end,
        TaskState::Completed,
        "{:?}",
        task_error(base.path(), &id)
    );
    assert_eq!(names(&dl), ["photos"]);
    assert!(base.path().join("corbeille").join("photos.zip").is_file());
    // La commande a vu l'archive encore là : elle part après.
    assert_eq!(
        words(&out),
        [dl.join("photos.zip").to_string_lossy().into_owned()]
    );
    let [row] = rows(base.path(), &id).try_into().unwrap();
    assert!(extractions::trashed(&row));
    testing::stop(&engine).await;
}

/// Une archive protégée par mot de passe ne s'extrait pas par une règle : notée `refused`,
/// tâche terminée, commande non lancée, rien d'écrit. Une archive dont seuls certains
/// fichiers sont chiffrés s'extrait, ceux-là sautés et comptés.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_archive_a_rule_cannot_extract_alone_is_refused_without_the_command() {
    let base = tempfile::tempdir().unwrap();
    let dl = base.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let engine = engine(base.path(), Duration::ZERO);
    let marks = base.path().join("marques");
    std::fs::create_dir(&marks).unwrap();
    let command = writes(&marks.join("{nom}.txt"), &["{nom}"], None);
    rule(
        &engine,
        json!({"extract": {"trash": true}, "command": command}),
    )
    .await;
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/extract/tests/chiffrees");

    let all = std::fs::read(fixtures.join("zipcrypto.zip")).unwrap();
    let (id, end) = download(&engine, &dl, all, "secret.zip").await;
    assert_eq!(end, TaskState::Completed);
    let [row] = rows(base.path(), &id).try_into().unwrap();
    assert_eq!(row.state, ExtractState::Refused);
    assert_eq!(row.error.as_ref().unwrap().code, "EXTRACT_PASSWORD_NEEDED");
    assert!(
        !marks.join("secret.zip.txt").exists(),
        "commande non lancée"
    );
    assert_eq!(
        names(&dl),
        ["secret.zip"],
        "ni résultat, ni dossier temporaire, ni corbeille"
    );

    let mixed = std::fs::read(fixtures.join("mixed.zip")).unwrap();
    let (id, end) = download(&engine, &dl, mixed, "mixte.zip").await;
    assert_eq!(end, TaskState::Completed);
    let [row] = rows(base.path(), &id).try_into().unwrap();
    assert_eq!(row.state, ExtractState::Done);
    let report = row.report.as_ref().unwrap();
    assert!(report["skippedEncrypted"].as_u64().unwrap() > 0, "{report}");
    assert!(marks.join("mixte.zip.txt").exists(), "commande lancée");
    // Des fichiers laissés de côté : l'archive est gardée (audit de la phase 10, Q1).
    assert_eq!(report["trashed"], false, "{report}");
    assert_eq!(report["trashKept"], "skipped");
    assert!(dl.join("mixte.zip").is_file());
    assert!(!base.path().join("corbeille").exists());
    testing::stop(&engine).await;
}

/// Une archive abîmée fait échouer la tâche (`EXTRACT_FAILED`), archive gardée, rien
/// d'écrit à côté ; une commande en échec après l'extraction : la relance ne refait pas
/// l'extraction (même résultat, pas de « photos (1) »), seulement la commande.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failure_keeps_the_archive_and_a_relaunch_keeps_the_extraction() {
    let base = tempfile::tempdir().unwrap();
    let dl = base.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let engine = engine(base.path(), Duration::ZERO);
    let failing = if cfg!(windows) {
        json!({"program": r"C:\Windows\System32\cmd.exe", "args": ["/c", "exit 3"]})
    } else {
        json!({"program": "/bin/sh", "args": ["-c", "exit 3"]})
    };
    rule(
        &engine,
        json!({"extract": {"trash": true}, "command": failing}),
    )
    .await;

    let mut file = ZipFile::stored("a.txt", b"premier");
    file.crc ^= 1;
    let damaged = zip_raw(&[], &[file]);
    let (id, end) = download(&engine, &dl, damaged, "abime.zip").await;
    assert_eq!(end, TaskState::Failed);
    assert_eq!(
        task_error(base.path(), &id).0.as_deref(),
        Some("EXTRACT_FAILED")
    );
    let [row] = rows(base.path(), &id).try_into().unwrap();
    assert_eq!(row.state, ExtractState::Failed);
    assert_eq!(
        row.error.as_ref().unwrap().cause.as_deref(),
        Some("damaged")
    );
    assert_eq!(names(&dl), ["abime.zip"]);

    let (id, end) = download(&engine, &dl, photos(), "photos.zip").await;
    assert_eq!(end, TaskState::Failed);
    assert_eq!(
        task_error(base.path(), &id).0.as_deref(),
        Some("POSTPROCESS_FAILED")
    );
    let [first] = rows(base.path(), &id).try_into().unwrap();
    assert_eq!(first.state, ExtractState::Done);
    assert!(
        dl.join("photos.zip").is_file(),
        "pas de corbeille avant la commande réussie"
    );

    rule(&engine, json!({"extract": {"trash": true}})).await;
    let mut events = engine.subscribe();
    engine.resume(&id).await.unwrap();
    assert_eq!(
        until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await,
        TaskState::Completed
    );
    let [again] = rows(base.path(), &id).try_into().unwrap();
    assert_eq!(again.id, first.id, "extraction reprise, pas refaite");
    assert_eq!(names(&dl), ["abime.zip", "photos"]);
    assert!(extractions::trashed(&again));
    testing::stop(&engine).await;
}

/// Un fichier qui n'est pas une archive, ou un ZIP d'un type de document (`.docx`), passe
/// sans extraction ni note.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn other_files_are_left_alone() {
    let base = tempfile::tempdir().unwrap();
    let dl = base.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let engine = engine(base.path(), Duration::ZERO);
    rule(&engine, json!({"extract": {"trash": true}})).await;
    let (id, end) = download(&engine, &dl, testing::content(3000), "donnees.zip").await;
    assert_eq!(end, TaskState::Completed);
    assert!(rows(base.path(), &id).is_empty());
    let (id, end) = download(&engine, &dl, photos(), "rapport.docx").await;
    assert_eq!(end, TaskState::Completed);
    assert!(rows(base.path(), &id).is_empty());
    assert_eq!(names(&dl), ["donnees.zip", "rapport.docx"]);
    testing::stop(&engine).await;
}

/// ZIP de `count` fichiers de 1 Mio.
fn big(count: usize) -> Vec<u8> {
    let files: Vec<ZipFile> = (0..count)
        .map(|i| ZipFile::stored(&format!("f{i}.bin"), &vec![i as u8; 1 << 20]))
        .collect();
    zip_raw(&[], &files)
}

/// Arrêt du moteur pendant l'extraction par la règle : dossier temporaire effacé,
/// extraction `interrupted`, tâche toujours `post_processing` ; au démarrage suivant,
/// l'extraction se refait et la tâche se termine.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_engine_stop_interrupts_the_extraction_which_is_redone() {
    let base = tempfile::tempdir().unwrap();
    let dl = base.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let engine = engine(base.path(), Duration::from_millis(100));
    rule(&engine, json!({"extract": {}})).await;
    let (server, _) = serve_bytes(big(4), true);
    let mut events = engine.subscribe();
    let id = engine
        .add(AddTask {
            url: server.url("/gros.zip"),
            dest_dir: Some(dl.to_str().unwrap().to_owned()),
            ..AddTask::default()
        })
        .await
        .unwrap();
    timeout(WAIT, async {
        loop {
            if let Ok(Event::Extract { extraction, .. }) = events.recv().await
                && extraction.state == ExtractState::Running
                && extraction.by_rule
            {
                return;
            }
        }
    })
    .await
    .expect("extraction jamais commencée");
    tokio::time::sleep(Duration::from_millis(250)).await;
    testing::stop(&engine).await;
    let [row] = rows(base.path(), &id).try_into().unwrap();
    assert_eq!(row.state, ExtractState::Interrupted);
    assert_eq!(names(&dl), ["gros.zip"], "dossier temporaire effacé");
    {
        let conn = crate::store::open(&base.path().join("auro.db")).unwrap();
        let task = crate::store::tasks::load_task(&conn, &id).unwrap();
        assert_eq!(task.state, TaskState::PostProcessing);
    }

    let engine = self::engine(base.path(), Duration::ZERO);
    let mut events = engine.subscribe();
    let end = until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    assert_eq!(
        end,
        TaskState::Completed,
        "{:?}",
        task_error(base.path(), &id)
    );
    assert_eq!(names(&dl.join("gros")).len(), 4);
    let rows = rows(base.path(), &id);
    assert_eq!(rows.len(), 1, "seule la dernière reste");
    assert_eq!(rows[0].state, ExtractState::Done);
    testing::stop(&engine).await;
}

/// `trash` d'`extract.start` (SPEC §7.28, lot 3) : l'archive va à la corbeille après une
/// extraction réussie ; refusé à une connexion à jeton.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_extraction_on_demand_can_send_the_archive_to_the_trash() {
    let base = tempfile::tempdir().unwrap();
    let dl = base.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let engine = engine(base.path(), Duration::ZERO);
    let (id, end) = download(&engine, &dl, photos(), "photos.zip").await;
    assert_eq!(end, TaskState::Completed);
    let source = ExtractSource::Task {
        id: id.clone(),
        file_index: None,
    };
    let trash = ExtractAsk {
        trash: true,
        ..ExtractAsk::default()
    };
    let remote = engine.restricted(true).unwrap();
    assert!(
        remote
            .extract_with(source.clone(), trash.clone())
            .await
            .is_err()
    );

    let mut events = engine.subscribe();
    let started = engine.extract_with(source, trash).await.unwrap();
    let trashed = timeout(WAIT, async {
        loop {
            if let Ok(Event::Extract { extraction, .. }) = events.recv().await
                && extraction.id == started.id
                && extractions::trashed(&extraction)
            {
                return *extraction;
            }
        }
    })
    .await
    .expect("archive jamais mise à la corbeille");
    assert_eq!(trashed.state, ExtractState::Done);
    assert_eq!(names(&dl), ["photos"]);
    assert!(base.path().join("corbeille").join("photos.zip").is_file());
    testing::stop(&engine).await;
}

/// Une commande de fin qui change l'archive : elle n'est plus celle qui a été extraite, et
/// reste en place (audit de la phase 10, Q5).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_archive_changed_by_the_command_is_kept() {
    let base = tempfile::tempdir().unwrap();
    let dl = base.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let engine = engine(base.path(), Duration::ZERO);
    let command = writes(&dl.join("photos.zip"), &["autre"], None);
    rule(
        &engine,
        json!({"extract": {"trash": true}, "command": command}),
    )
    .await;
    let (id, end) = download(&engine, &dl, photos(), "photos.zip").await;
    assert_eq!(end, TaskState::Completed);
    let [row] = rows(base.path(), &id).try_into().unwrap();
    let report = row.report.as_ref().unwrap();
    assert_eq!(report["trashed"], false, "{report}");
    assert_eq!(report["trashKept"], "changed");
    assert_eq!(names(&dl), ["photos", "photos.zip"]);
    testing::stop(&engine).await;
}
