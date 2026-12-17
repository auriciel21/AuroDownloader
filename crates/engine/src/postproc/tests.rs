//! Commande de fin (F-34, SPEC §7.21), avec de vrais programmes du système : `cmd.exe`
//! sous Windows, `/bin/sh` ailleurs.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio::time::timeout;

use crate::net::Client;
use crate::rules::Rule;
use crate::scheduler::{AddTask, Config, DISK_RECHECK, Engine, EngineError, Event, Planning};
use crate::store::tasks::TaskState;
use crate::testing::{FileSite, Server, content, content_sha256, serve_file};

const WAIT: Duration = Duration::from_secs(30);
const LEN: u64 = 5000;

fn engine(dir: &Path) -> Engine {
    Engine::start(Config {
        db_path: dir.join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: crate::transfer::Options::default(),
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap()
}

fn site() -> Server {
    serve_file(Arc::new(Mutex::new(FileSite::new(LEN))))
}

/// Une commande du système : `script` pour `cmd /c` sous Windows ou `sh -c` ailleurs,
/// suivi d'arguments (sous Linux, `$1`, `$2`… dans le script).
fn shell(windows: &[&str], unix: &str, args: &[&str]) -> Value {
    if cfg!(windows) {
        let mut all = vec!["/c"];
        all.extend_from_slice(windows);
        json!({"program": r"C:\Windows\System32\cmd.exe", "args": all})
    } else {
        let mut all = vec!["-c", unix, "sh"];
        all.extend_from_slice(args);
        json!({"program": "/bin/sh", "args": all})
    }
}

/// Une seule règle, toujours le même identifiant : les tâches gardent leur règle quand sa
/// commande change.
async fn rule(engine: &Engine, command: Value) {
    let rule =
        Rule::from_json(&json!({"ruleId": "regle", "actions": {"command": command}})).unwrap();
    engine.set_rules(vec![rule]).await.unwrap();
}

fn add(server: &Server, dir: &Path, name: &str) -> AddTask {
    AddTask {
        url: server.url(name),
        dest_dir: Some(dir.to_str().unwrap().to_owned()),
        ..AddTask::default()
    }
}

/// États suivis par `task_id` jusqu'à `last`.
async fn states_until(
    events: &mut broadcast::Receiver<Event>,
    task_id: &str,
    last: &[TaskState],
) -> Vec<TaskState> {
    let mut seen = Vec::new();
    let found = timeout(WAIT, async {
        loop {
            match events.recv().await {
                Ok(Event::StateChanged { task_id: t, to, .. }) if t == task_id => {
                    seen.push(to);
                    if last.contains(&to) {
                        return;
                    }
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("moteur arrêté"),
            }
        }
    })
    .await;
    assert!(found.is_ok(), "{task_id} : {seen:?}, jamais {last:?}");
    seen
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap().trim().to_owned()
}

/// La commande reçoit le fichier final (chemin, taille, empreinte, identifiant, en
/// arguments et dans l'environnement) ; la tâche passe par `post_processing`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_command_runs_on_the_final_file() {
    let dir = tempfile::tempdir().unwrap();
    let server = site();
    let engine = engine(dir.path());
    let out = dir.path().join("sortie.txt");
    let out_text = out.to_str().unwrap();
    let command = shell(
        &[
            "echo",
            "{taille}",
            "{sha256}",
            "{id}",
            "%AURO_SIZE%",
            "%AURO_NAME%",
            ">",
            out_text,
        ],
        r#"printf '%s %s %s %s %s' "$1" "$2" "$3" "$AURO_SIZE" "$AURO_NAME" > "$4"; cp "$5" "$5.copie""#,
        &["{taille}", "{sha256}", "{id}", out_text, "{chemin}"],
    );
    rule(&engine, command).await;
    let mut events = engine.subscribe();
    let id = engine
        .add(add(&server, dir.path(), "/f.bin"))
        .await
        .unwrap();
    let states = states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    assert_eq!(
        states,
        [
            TaskState::Active,
            // SHA-256 du fichier pour la bibliothèque (SPEC §7.23).
            TaskState::Verifying,
            TaskState::PostProcessing,
            TaskState::Completed
        ]
    );
    let words: Vec<String> = read(&out).split_whitespace().map(str::to_owned).collect();
    assert_eq!(
        words,
        [
            LEN.to_string(),
            content_sha256(LEN),
            id.clone(),
            LEN.to_string(),
            "f.bin".to_owned()
        ]
    );
    assert_eq!(
        std::fs::read(dir.path().join("f.bin")).unwrap(),
        content(LEN as usize)
    );
    #[cfg(not(windows))]
    assert!(dir.path().join("f.bin.copie").is_file());
    crate::testing::stop(&engine).await;
}

/// Un code de sortie non nul, puis un délai dépassé : `failed`, `POSTPROCESS_FAILED`, le
/// fichier gardé ; relancée une fois la règle corrigée, la commande seule repart.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_command_fails_the_task_and_runs_again_on_resume() {
    let dir = tempfile::tempdir().unwrap();
    let server = site();
    let engine = engine(dir.path());
    rule(&engine, shell(&["exit", "3"], "exit 3", &[])).await;
    let mut events = engine.subscribe();
    let id = engine
        .add(add(&server, dir.path(), "/g.bin"))
        .await
        .unwrap();
    let states = states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    assert_eq!(states.last(), Some(&TaskState::Failed));
    let task = engine.get(&id).await.unwrap();
    assert_eq!(task.error_code.as_deref(), Some("POSTPROCESS_FAILED"));
    assert!(task.error_detail.unwrap().contains('3'));
    let file = dir.path().join("g.bin");
    assert_eq!(std::fs::read(&file).unwrap(), content(LEN as usize));

    // Délai dépassé : la commande est tuée, avec son arbre.
    let mut slow = shell(&["ping", "-n", "30", "127.0.0.1"], "sleep 30", &[]);
    slow["timeoutS"] = json!(1);
    rule(&engine, slow).await;
    let started = std::time::Instant::now();
    engine.resume(&id).await.unwrap();
    states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    assert!(started.elapsed() < Duration::from_secs(20));
    let task = engine.get(&id).await.unwrap();
    assert_eq!(task.state, TaskState::Failed);
    assert!(
        task.error_detail.unwrap().contains("délai"),
        "délai annoncé"
    );

    // Commande corrigée : la relance la lance de nouveau, sans rien retélécharger.
    let marker = dir.path().join("relance.txt");
    let marker_text = marker.to_str().unwrap();
    rule(
        &engine,
        shell(
            &["echo", "ok>", marker_text],
            r#"echo ok > "$1""#,
            &[marker_text],
        ),
    )
    .await;
    let requests = server.requests().len();
    engine.resume(&id).await.unwrap();
    let states = states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    assert_eq!(states.last(), Some(&TaskState::Completed));
    assert_eq!(read(&marker), "ok");
    assert_eq!(server.requests().len(), requests, "rien retéléchargé");
    assert_eq!(std::fs::read(&file).unwrap(), content(LEN as usize));

    // Règle retirée : plus de commande, la tâche suivante se termine seule.
    engine.set_rules(Vec::new()).await.unwrap();
    std::fs::remove_file(&marker).unwrap();
    let other = engine
        .add(add(&server, dir.path(), "/autre.bin"))
        .await
        .unwrap();
    let states = states_until(
        &mut events,
        &other,
        &[TaskState::Completed, TaskState::Failed],
    )
    .await;
    assert_eq!(
        states,
        [
            TaskState::Active,
            TaskState::Verifying,
            TaskState::Completed
        ]
    );
    assert!(!marker.exists());
    crate::testing::stop(&engine).await;
}

/// Un arrêt du moteur pendant la commande la tue ; au démarrage suivant, la tâche,
/// toujours `post_processing`, la relance.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_command_cut_by_a_stop_runs_again_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let server = site();
    let marker = dir.path().join("fini.txt");
    let marker_text = marker.to_str().unwrap().to_owned();
    // Lente la première fois (un fichier témoin manque), rapide ensuite.
    let first = dir.path().join("premiere.txt");
    let first_text = first.to_str().unwrap().to_owned();
    let command = shell(
        &[
            "if",
            "exist",
            &first_text,
            "(echo",
            "fini>",
            &format!("{marker_text})"),
            "else",
            "(echo",
            "x>",
            &first_text,
            "&",
            "ping",
            "-n",
            "60",
            "127.0.0.1)",
        ],
        r#"if [ -e "$1" ]; then echo fini > "$2"; else echo x > "$1"; sleep 60; fi"#,
        &[&first_text, &marker_text],
    );
    let id = {
        let engine = engine(dir.path());
        rule(&engine, command).await;
        let mut events = engine.subscribe();
        let id = engine
            .add(add(&server, dir.path(), "/h.bin"))
            .await
            .unwrap();
        states_until(&mut events, &id, &[TaskState::PostProcessing]).await;
        // La commande a démarré (fichier témoin écrit), puis le moteur s'arrête.
        timeout(WAIT, async {
            while !first.exists() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        let started = std::time::Instant::now();
        crate::testing::stop(&engine).await;
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "arrêt sans attendre"
        );
        id
    };
    assert!(!marker.exists());
    let engine = engine(dir.path());
    let mut events = engine.subscribe();
    let task = engine.get(&id).await.unwrap();
    if task.state != TaskState::Completed {
        let states =
            states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
        assert_eq!(states.last(), Some(&TaskState::Completed));
    }
    assert_eq!(read(&marker), "fini");
    crate::testing::stop(&engine).await;
}

/// Antivirus « custom » (SPEC §7.26) : `cmd /c <windows>` sous Windows, `sh -c <unix>`
/// ailleurs (le chemin analysé en `$1`).
fn antivirus(windows: &str, unix: &str) -> crate::scan::Settings {
    let (program, args) = if cfg!(windows) {
        (
            r"C:\Windows\System32\cmd.exe",
            vec!["/c".to_owned(), windows.to_owned()],
        )
    } else {
        (
            "/bin/sh",
            vec![
                "-c".to_owned(),
                unix.to_owned(),
                "sh".to_owned(),
                "{chemin}".to_owned(),
            ],
        )
    };
    crate::scan::Settings {
        enabled: true,
        antivirus: Some(crate::scan::Antivirus::Custom),
        program: Some(program.to_owned()),
        args,
        timeout_s: crate::scan::DEFAULT_TIMEOUT_S,
    }
}

/// L'analyse passe avant la commande de fin, sur le fichier à son nom ; un fichier suspect
/// finit la tâche (jamais un échec), marquée, et sa fiche de la bibliothèque aussi ; la
/// commande n'est pas lancée sur lui (audit de la phase 9, P4), mais l'est sur un fichier
/// sain.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_suspect_file_completes_marked_without_the_command() {
    let dir = tempfile::tempdir().unwrap();
    let server = site();
    let engine = engine(dir.path());
    let log = dir.path().join("ordre.txt");
    let log_text = log.to_str().unwrap();
    engine
        .set_scan_settings(antivirus(
            &format!("if exist {{chemin}} (echo antivirus>>{log_text}& exit 1) else (exit 0)"),
            &format!(r#"[ -f "$1" ] && echo antivirus >> "{log_text}" && exit 1; exit 0"#),
        ))
        .await
        .unwrap();
    rule(
        &engine,
        shell(
            &["echo", "commande>>", log_text],
            r#"echo commande >> "$1""#,
            &[log_text],
        ),
    )
    .await;
    let mut events = engine.subscribe();
    let id = engine
        .add(add(&server, dir.path(), "/s.bin"))
        .await
        .unwrap();
    let states = states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    assert_eq!(states.last(), Some(&TaskState::Completed));
    assert!(states.contains(&TaskState::PostProcessing));
    assert_eq!(
        read(&log).split_whitespace().collect::<Vec<_>>(),
        ["antivirus"],
        "l'antivirus sur le fichier à son nom, et pas de commande sur un fichier suspect"
    );
    let task = engine.get(&id).await.unwrap();
    let scan = task.scan.expect("verdict");
    assert_eq!(scan.state, "suspect");
    assert_eq!(scan.antivirus.as_deref(), Some("custom"));
    assert!(scan.at.is_some());
    let history = engine
        .history(crate::store::history::HistoryFilter::default())
        .await
        .unwrap();
    let entry = history
        .iter()
        .find(|h| h.task_id.as_deref() == Some(&id))
        .unwrap();
    assert_eq!(
        entry.scan.as_ref().map(|s| s.state.as_str()),
        Some("suspect")
    );
    // Le fichier reste tel quel.
    assert_eq!(
        std::fs::read(dir.path().join("s.bin")).unwrap(),
        content(LEN as usize)
    );
    // Le bureau ne l'ouvrira pas (`scan.verdict`) : ce fichier, ou ce qui serait dessous
    // (dossier d'un torrent) ; sous Windows, quelle que soit la casse.
    let folder = dir.path().to_str().unwrap();
    assert!(engine.path_is_suspect(folder, "s.bin").await.unwrap());
    assert!(
        engine
            .path_is_suspect(folder, "s.bin/x/y.txt")
            .await
            .unwrap()
    );
    assert!(!engine.path_is_suspect(folder, "s.bin2").await.unwrap());
    assert!(!engine.path_is_suspect(folder, "autre.bin").await.unwrap());
    assert_eq!(
        engine.path_is_suspect(folder, "S.BIN").await.unwrap(),
        cfg!(windows)
    );

    // Retéléchargé : un autre fichier, analysé de nouveau (sain cette fois).
    engine
        .set_scan_settings(antivirus("exit 0", "exit 0"))
        .await
        .unwrap();
    engine.restart(&id, true).await.unwrap();
    let after = engine.get(&id).await.unwrap();
    assert!(
        after.scan.is_none() || after.state != TaskState::Queued,
        "verdict effacé"
    );
    states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    let task = engine.get(&id).await.unwrap();
    assert_eq!(task.state, TaskState::Completed);
    assert_eq!(task.scan.map(|s| s.state), Some("clean".to_owned()));
    assert_eq!(
        read(&log).split_whitespace().collect::<Vec<_>>(),
        ["antivirus", "commande"],
        "sain : la commande après l'analyse"
    );
    // Le verdict le plus récent l'emporte : le fichier retéléchargé, sain, s'ouvre.
    assert!(!engine.path_is_suspect(folder, "s.bin").await.unwrap());
    crate::testing::stop(&engine).await;
}

/// « Essayer » (SPEC §7.26) : un petit fichier sain, analysé avec les réglages donnés
/// (jamais enregistrés), puis effacé.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn trying_the_antivirus_scans_a_harmless_file_then_removes_it() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let log = dir.path().join("essai.txt");
    let log_text = log.to_str().unwrap();
    // L'antivirus recopie le fichier qu'il reçoit : on vérifie son contenu après coup.
    let sain = antivirus(
        &format!("type {{chemin}}>>{log_text}& exit 0"),
        &format!(r#"cat "$1" >> "{log_text}"; exit 0"#),
    );
    let (verdict, antivirus_used) = engine.test_scan(sain).await.unwrap();
    assert_eq!(verdict, crate::scan::Verdict::Clean);
    assert_eq!(antivirus_used, crate::scan::Antivirus::Custom);
    assert_eq!(
        read(&log),
        crate::scan::TEST_TEXT.trim_end(),
        "le fichier sain, tel quel"
    );
    assert!(
        !dir.path().join("scan-test").exists(),
        "fichier et dossier d'essai effacés"
    );
    // Rien n'est enregistré.
    assert_eq!(
        engine.scan_settings().await.unwrap().settings,
        crate::scan::Settings::default()
    );
    // Un antivirus qui juge tout suspect le dit aussi.
    let (verdict, _) = engine
        .test_scan(antivirus("exit 1", "exit 1"))
        .await
        .unwrap();
    assert!(matches!(verdict, crate::scan::Verdict::Suspect(_)));
    // Sans antivirus : refusé.
    assert!(matches!(
        engine.test_scan(crate::scan::Settings::default()).await,
        Err(EngineError::BadRequest(_))
    ));
    crate::testing::stop(&engine).await;
}

/// Un antivirus en erreur, ou désactivé : la tâche finit ; l'erreur est notée, sa raison
/// avec ; rien n'est noté quand l'analyse est désactivée.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_scan_error_never_fails_the_task() {
    let dir = tempfile::tempdir().unwrap();
    let server = site();
    let engine = engine(dir.path());
    engine
        .set_scan_settings(antivirus("exit 7", "exit 7"))
        .await
        .unwrap();
    let mut events = engine.subscribe();
    let id = engine
        .add(add(&server, dir.path(), "/e.bin"))
        .await
        .unwrap();
    states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    let task = engine.get(&id).await.unwrap();
    assert_eq!(task.state, TaskState::Completed);
    let scan = task.scan.unwrap();
    assert_eq!(
        (scan.state.as_str(), scan.detail.as_deref()),
        ("error", Some(crate::scan::FAILED))
    );

    engine
        .set_scan_settings(crate::scan::Settings {
            enabled: false,
            ..antivirus("exit 1", "exit 1")
        })
        .await
        .unwrap();
    let id = engine
        .add(add(&server, dir.path(), "/n.bin"))
        .await
        .unwrap();
    let states = states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    assert!(!states.contains(&TaskState::PostProcessing), "{states:?}");
    assert!(engine.get(&id).await.unwrap().scan.is_none());
    crate::testing::stop(&engine).await;
}

/// Un arrêt du moteur pendant l'analyse la tue ; au démarrage suivant, la tâche, toujours
/// `post_processing`, est analysée de nouveau puis finit.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_scan_cut_by_a_stop_runs_again_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let server = site();
    let first = dir.path().join("premiere.txt");
    let first_text = first.to_str().unwrap().to_owned();
    // Lent la première fois (un fichier témoin manque), rapide ensuite.
    let slow_once = antivirus(
        &format!(
            "if exist {first_text} (exit 0) else (echo x>{first_text}& ping -n 60 127.0.0.1 >nul)"
        ),
        &format!(
            r#"if [ -e "{first_text}" ]; then exit 0; else echo x > "{first_text}"; sleep 60; fi"#
        ),
    );
    let id = {
        let engine = engine(dir.path());
        engine.set_scan_settings(slow_once).await.unwrap();
        let mut events = engine.subscribe();
        let id = engine
            .add(add(&server, dir.path(), "/r.bin"))
            .await
            .unwrap();
        states_until(&mut events, &id, &[TaskState::PostProcessing]).await;
        timeout(WAIT, async {
            while !first.exists() {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(
            engine.get(&id).await.unwrap().scan.map(|s| s.state),
            Some("pending".to_owned())
        );
        let started = std::time::Instant::now();
        crate::testing::stop(&engine).await;
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "arrêt sans attendre"
        );
        id
    };
    let engine = engine(dir.path());
    let mut events = engine.subscribe();
    if engine.get(&id).await.unwrap().state != TaskState::Completed {
        states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    }
    let task = engine.get(&id).await.unwrap();
    assert_eq!(task.state, TaskState::Completed);
    assert_eq!(task.scan.map(|s| s.state), Some("clean".to_owned()));
    crate::testing::stop(&engine).await;
}

/// « Analyser » à la demande (SPEC §7.26) : sur une tâche terminée sans analyse, puis
/// depuis la bibliothèque ; le verdict est annoncé et gardé des deux côtés.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn scanning_on_demand_updates_the_task_and_the_library() {
    use crate::scheduler::ScanTarget;
    let dir = tempfile::tempdir().unwrap();
    let server = site();
    let engine = engine(dir.path());
    let mut events = engine.subscribe();
    let id = engine
        .add(add(&server, dir.path(), "/d.bin"))
        .await
        .unwrap();
    states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    // Aucun antivirus réglé : refusé.
    assert!(
        engine
            .scan_file(ScanTarget::Task(id.clone()))
            .await
            .is_err()
    );
    engine
        .set_scan_settings(crate::scan::Settings {
            enabled: false,
            ..antivirus("exit 1", "exit 1")
        })
        .await
        .unwrap();
    let view = engine
        .scan_file(ScanTarget::Task(id.clone()))
        .await
        .unwrap();
    assert_eq!(view.state, "suspect");
    let announced = timeout(WAIT, async {
        loop {
            if let Ok(Event::Scanned { task_id, scan, .. }) = events.recv().await
                && task_id == id
            {
                return scan;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(announced.map(|s| s.state), Some("suspect".to_owned()));
    let history = engine
        .history(crate::store::history::HistoryFilter::default())
        .await
        .unwrap();
    let entry = history
        .iter()
        .find(|h| h.task_id.as_deref() == Some(&id))
        .unwrap();
    assert_eq!(
        entry.scan.as_ref().map(|s| s.state.as_str()),
        Some("suspect")
    );

    // Depuis la bibliothèque : la tâche suit.
    engine
        .set_scan_settings(crate::scan::Settings {
            enabled: false,
            ..antivirus("exit 0", "exit 0")
        })
        .await
        .unwrap();
    let view = engine
        .scan_file(ScanTarget::History(entry.id.clone()))
        .await
        .unwrap();
    assert_eq!(view.state, "clean");
    assert_eq!(
        engine.get(&id).await.unwrap().scan.map(|s| s.state),
        Some("clean".to_owned())
    );
    // Fichier disparu : refusé, rien de noté.
    std::fs::remove_file(dir.path().join("d.bin")).unwrap();
    assert!(matches!(
        engine.scan_file(ScanTarget::Task(id.clone())).await,
        Err(crate::scheduler::EngineError::FileMissing(_))
    ));
    crate::testing::stop(&engine).await;
}

/// « Chercher sur VirusTotal » (SPEC §7.26) : le SHA-256 seul part, avec la clé prise au
/// coffre (jamais en base ni rendue) ; empreinte inconnue, clé refusée, limite atteinte,
/// clé retirée.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn virustotal_gets_the_hash_only_with_the_key_from_the_vault() {
    use crate::scan::virustotal::VtError;
    use crate::scheduler::{EngineError, ScanTarget};
    let known = content_sha256(LEN);
    let api = {
        let known = known.clone();
        crate::testing::serve(move |request| {
            let path = request.path.as_str();
            match request.header("x-apikey") {
                Some("cle-limitee") => {
                    return crate::testing::reply(
                        "429 Too Many Requests",
                        &[("Content-Length", "0")],
                        b"",
                    );
                }
                Some("cle-bonne") => {}
                _ => {
                    return crate::testing::reply(
                        "401 Unauthorized",
                        &[("Content-Length", "0")],
                        b"",
                    );
                }
            }
            if path == format!("/files/{known}") {
                let body = json!({"data": {"attributes": {
                    "last_analysis_date": 1_700_000_000,
                    "last_analysis_stats": {
                        "malicious": 2, "suspicious": 1, "harmless": 0, "undetected": 60,
                        "timeout": 3,
                    },
                }}})
                .to_string();
                let length = body.len().to_string();
                crate::testing::reply(
                    "200 OK",
                    &[
                        ("Content-Type", "application/json"),
                        ("Content-Length", &length),
                    ],
                    body.as_bytes(),
                )
            } else {
                crate::testing::reply("404 Not Found", &[("Content-Length", "0")], b"")
            }
        })
    };
    let dir = tempfile::tempdir().unwrap();
    let server = site();
    let other = serve_file(Arc::new(Mutex::new(FileSite::new(LEN + 1))));
    let engine = Engine::start(Config {
        db_path: dir.path().join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: crate::transfer::Options::default(),
        disk_recheck: DISK_RECHECK,
        planning: Planning {
            virustotal: api.url("/files/"),
            ..Planning::default()
        },
    })
    .unwrap();
    let mut events = engine.subscribe();
    let id = engine
        .add(add(&server, dir.path(), "/connu.bin"))
        .await
        .unwrap();
    states_until(&mut events, &id, &[TaskState::Completed, TaskState::Failed]).await;
    let unknown = engine
        .add(AddTask {
            url: other.url("/inconnu.bin"),
            dest_dir: Some(dir.path().to_str().unwrap().to_owned()),
            ..AddTask::default()
        })
        .await
        .unwrap();
    states_until(
        &mut events,
        &unknown,
        &[TaskState::Completed, TaskState::Failed],
    )
    .await;

    // Sans clé : refusé, rien n'est parti.
    assert!(matches!(
        engine.virustotal(ScanTarget::Task(id.clone())).await,
        Err(EngineError::ScanNoKey)
    ));
    assert!(api.requests().is_empty());

    let settings = crate::scan::Settings::default();
    let view = engine
        .set_scan(settings.clone(), Some(Some("cle-bonne".into())))
        .await
        .unwrap();
    assert!(view.has_virustotal_key);
    assert!(!view.to_json().to_string().contains("cle-bonne"));
    let (sha, report) = engine
        .virustotal(ScanTarget::Task(id.clone()))
        .await
        .unwrap();
    assert_eq!(sha, known);
    assert!(report.found);
    assert_eq!(
        (
            report.malicious,
            report.suspicious,
            report.harmless,
            report.undetected
        ),
        (2, 1, 0, 60)
    );
    assert_eq!(report.last_analysis, Some(1_700_000_000_000));
    let json = report.to_json(&sha);
    assert_eq!(
        json["link"],
        format!("https://www.virustotal.com/gui/file/{known}")
    );
    let sent = api.requests();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].method, "GET");
    assert_eq!(sent[0].path, format!("/files/{known}"));
    assert!(
        !format!("{:?}", sent[0]).contains("connu.bin"),
        "jamais le nom du fichier"
    );

    // Depuis la bibliothèque ; une empreinte inconnue n'envoie rien d'autre.
    let history = engine
        .history(crate::store::history::HistoryFilter::default())
        .await
        .unwrap();
    let entry = history
        .iter()
        .find(|h| h.task_id.as_deref() == Some(&id))
        .unwrap();
    let (_, report) = engine
        .virustotal(ScanTarget::History(entry.id.clone()))
        .await
        .unwrap();
    assert!(report.found);
    let (_, report) = engine
        .virustotal(ScanTarget::Task(unknown.clone()))
        .await
        .unwrap();
    assert!(!report.found);
    assert_eq!(report.to_json("x")["link"], Value::Null);

    // La clé n'est ni en base ni dans le journal d'écriture.
    for name in ["auro.db", "auro.db-wal"] {
        if let Ok(bytes) = std::fs::read(dir.path().join(name)) {
            assert!(
                !bytes.windows(9).any(|w| w == b"cle-bonne"),
                "clé dans {name}"
            );
        }
    }

    // Clé refusée, limite atteinte, puis retirée.
    engine
        .set_scan(settings.clone(), Some(Some("cle-fausse".into())))
        .await
        .unwrap();
    assert!(matches!(
        engine.virustotal(ScanTarget::Task(id.clone())).await,
        Err(EngineError::VirusTotal(VtError::KeyRefused))
    ));
    engine
        .set_scan(settings.clone(), Some(Some("cle-limitee".into())))
        .await
        .unwrap();
    assert!(matches!(
        engine.virustotal(ScanTarget::Task(id.clone())).await,
        Err(EngineError::VirusTotal(VtError::Limited))
    ));
    // Réglages changés sans la clé : elle reste.
    assert!(
        engine
            .set_scan_settings(settings.clone())
            .await
            .unwrap()
            .has_virustotal_key
    );
    assert!(
        engine
            .set_scan(settings.clone(), Some(Some("deux mots".into())))
            .await
            .is_err(),
        "clé invalide"
    );
    let view = engine.set_scan(settings, Some(None)).await.unwrap();
    assert!(!view.has_virustotal_key);
    assert!(matches!(
        engine.virustotal(ScanTarget::Task(id)).await,
        Err(EngineError::ScanNoKey)
    ));
    crate::testing::stop(&engine).await;
}
