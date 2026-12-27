//! Extractions dans le moteur (SPEC §7.28) : archive téléchargée par une tâche, extraite à
//! côté d'elle par la file des extractions ; numérotation, échec, annulation, arrêt du
//! moteur, reprise au démarrage, connexion à jeton.

use std::path::Path;
use std::time::Duration;

use tokio::sync::broadcast;
use tokio::time::timeout;

use super::super::{Config, DISK_RECHECK, Planning};
use super::*;
use crate::extract::tests::{ZipFile, zip_raw};
use crate::net::Client;
use crate::store::tasks::TaskState;
use crate::testing::{self, serve_bytes};
use crate::transfer::Options;

mod documents;

const WAIT: Duration = Duration::from_secs(30);

fn config(dir: &Path, pace: Duration) -> Config {
    Config {
        db_path: dir.join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            connections: Some(1),
            extract_pace: pace,
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    }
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

/// ZIP de `count` fichiers de 1 Mio : quatre morceaux chacun, le temps d'agir.
fn big(count: usize) -> Vec<u8> {
    let files: Vec<ZipFile> = (0..count)
        .map(|i| ZipFile::stored(&format!("f{i}.bin"), &vec![i as u8; 1 << 20]))
        .collect();
    zip_raw(&[], &files)
}

/// Télécharge `bytes` sous le nom `name` dans `dir` ; rend l'identifiant de la tâche.
async fn downloaded(engine: &Engine, dir: &Path, bytes: Vec<u8>, name: &str) -> String {
    let (server, _) = serve_bytes(bytes, true);
    let mut events = engine.subscribe();
    let id = engine
        .add(super::super::AddTask {
            url: server.url(&format!("/{name}")),
            dest_dir: Some(dir.to_str().unwrap().to_owned()),
            ..Default::default()
        })
        .await
        .unwrap();
    timeout(WAIT, async {
        loop {
            match events.recv().await {
                Ok(Event::StateChanged { task_id, to, .. })
                    if task_id == id && to == TaskState::Completed =>
                {
                    return;
                }
                Ok(Event::StateChanged { task_id, to, .. })
                    if task_id == id && to == TaskState::Failed =>
                {
                    panic!("téléchargement en échec");
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("moteur arrêté"),
            }
        }
    })
    .await
    .expect("téléchargement trop long");
    id
}

fn of_task(id: &str) -> ExtractSource {
    ExtractSource::Task {
        id: id.to_owned(),
        file_index: None,
    }
}

/// Attend que l'extraction `id` atteigne l'état `state`.
async fn wait_extract(
    events: &mut broadcast::Receiver<Event>,
    id: &str,
    state: ExtractState,
) -> Extraction {
    timeout(WAIT, async {
        loop {
            match events.recv().await {
                Ok(Event::Extract { extraction, .. })
                    if extraction.id == id && extraction.state == state =>
                {
                    return *extraction;
                }
                Ok(Event::Extract { extraction, .. })
                    if extraction.id == id && extraction.state.is_final() =>
                {
                    panic!(
                        "extraction finie {:?} : {:?}",
                        extraction.state, extraction.error
                    );
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("moteur arrêté"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("extraction jamais {state:?}"))
}

/// Ce qu'un dossier contient, noms triés (dossiers temporaires compris).
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n != "auro.db" && !n.starts_with("auro.db-") && n != "logs")
        .collect();
    names.sort();
    names
}

fn claims_left(dir: &Path) -> i64 {
    let conn = store::open(&dir.join("auro.db")).unwrap();
    conn.query_row("SELECT COUNT(*) FROM name_claims", [], |r| r.get(0))
        .unwrap()
}

/// Archive d'une tâche extraite à côté d'elle, puis une seconde fois sous un nom
/// numéroté ; seule la dernière extraction finie reste au journal, liée à la tâche et à
/// son entrée de la bibliothèque.
#[tokio::test]
async fn an_archive_is_extracted_next_to_it_and_never_replaces_anything() {
    let base = tempfile::tempdir().unwrap();
    let downloads = base.path().join("dl");
    std::fs::create_dir(&downloads).unwrap();
    let engine = Engine::start(config(base.path(), Duration::ZERO)).unwrap();
    let task = downloaded(&engine, &downloads, photos(), "photos.zip").await;
    let mut events = engine.subscribe();

    let first = engine.extract(of_task(&task), false).await.unwrap();
    assert_eq!(first.state, ExtractState::Queued);
    assert_eq!(first.task_id.as_deref(), Some(task.as_str()));
    assert!(first.history_id.is_some(), "entrée de la bibliothèque liée");
    let done = wait_extract(&mut events, &first.id, ExtractState::Done).await;
    assert_eq!(done.dest_name.as_deref(), Some("photos"));
    assert!(!done.is_file);
    let report = done.report.as_ref().unwrap();
    assert_eq!(report["files"], 2);
    assert_eq!(report["bytes"], 13);
    let folder = downloads.join("photos");
    assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(), b"premier");
    assert_eq!(std::fs::read(folder.join("sous/b.txt")).unwrap(), b"second");

    let second = engine.extract(of_task(&task), false).await.unwrap();
    let done = wait_extract(&mut events, &second.id, ExtractState::Done).await;
    assert_eq!(done.dest_name.as_deref(), Some("photos (1)"));
    assert_eq!(
        names(&downloads),
        ["photos", "photos (1)", "photos.zip"],
        "rien d'autre, pas de dossier temporaire"
    );
    assert!(engine.extractions().await.unwrap().is_empty());
    assert!(engine.extraction(&first.id).await.unwrap().is_none());
    assert_eq!(
        engine.extraction(&second.id).await.unwrap().unwrap().state,
        ExtractState::Done
    );
    let history = second.history_id.clone().unwrap();
    {
        let conn = store::open(&base.path().join("auro.db")).unwrap();
        let latest = extractions::latest_for_history(&conn, &history)
            .unwrap()
            .unwrap();
        assert_eq!(latest.id, second.id);
    }
    // Depuis la bibliothèque : même archive, même liaison.
    let third = engine
        .extract(ExtractSource::History(history), false)
        .await
        .unwrap();
    assert_eq!(third.task_id.as_deref(), Some(task.as_str()));
    let done = wait_extract(&mut events, &third.id, ExtractState::Done).await;
    assert_eq!(done.dest_name.as_deref(), Some("photos (2)"));
    assert_eq!(claims_left(base.path()), 0);
    testing::stop(&engine).await;
}

/// Données abîmées : échec avec sa cause, rien ne reste ; RAR refusé avant toute
/// écriture ; bombe sans confirmation refusée par la poignée ; extraction inconnue.
#[tokio::test]
async fn failures_leave_nothing_behind() {
    let base = tempfile::tempdir().unwrap();
    let downloads = base.path().join("dl");
    std::fs::create_dir(&downloads).unwrap();
    let engine = Engine::start(config(base.path(), Duration::ZERO)).unwrap();
    let mut bad = ZipFile::stored("a.txt", b"premier");
    bad.crc ^= 1;
    let task = downloaded(&engine, &downloads, zip_raw(&[], &[bad]), "abime.zip").await;
    let mut events = engine.subscribe();
    let started = engine.extract(of_task(&task), false).await.unwrap();
    let failed = wait_extract(&mut events, &started.id, ExtractState::Failed).await;
    let error = failed.error.unwrap();
    assert_eq!(error.code, "EXTRACT_FAILED");
    assert_eq!(error.cause.as_deref(), Some("damaged"));
    assert_eq!(names(&downloads), ["abime.zip"]);
    assert_eq!(claims_left(base.path()), 0);

    let mut rar = b"Rar!\x1A\x07\x01\x00".to_vec();
    rar.extend(vec![0; 64]);
    let task = downloaded(&engine, &downloads, rar, "x.rar").await;
    let err = engine.extract(of_task(&task), false).await.unwrap_err();
    assert!(
        matches!(err, EngineError::Extract(ExtractError::Archive(_))),
        "{err}"
    );

    let mut huge = ZipFile::stored("énorme.bin", b"");
    huge.size = 3 << 30;
    let task = downloaded(&engine, &downloads, zip_raw(&[], &[huge]), "bombe.zip").await;
    let err = engine.extract(of_task(&task), false).await.unwrap_err();
    assert!(
        matches!(err, EngineError::Extract(ExtractError::Confirm(_))),
        "{err}"
    );
    let refused = crate::rpc::RpcError::from(err);
    assert_eq!(refused.data_code, "EXTRACT_CONFIRM");
    assert_eq!(refused.extra.unwrap()["bomb"], "ratio");
    assert!(matches!(
        engine.cancel_extract("inconnue").await,
        Err(EngineError::ExtractNotFound(_))
    ));
    assert!(engine.extractions().await.unwrap().is_empty());
    testing::stop(&engine).await;
}

/// Deux extractions à la fois, la troisième attend ; annulée en attente ou en cours, rien
/// ne reste ; l'avancement s'annonce.
#[tokio::test]
async fn extractions_wait_their_turn_and_can_be_canceled() {
    let base = tempfile::tempdir().unwrap();
    let downloads = base.path().join("dl");
    std::fs::create_dir(&downloads).unwrap();
    // Une extraction dure 12 × 200 ms : bien plus que l'intervalle de l'avancement (500 ms),
    // qu'il faut voir avant d'annuler la première.
    let engine = Engine::start(config(base.path(), Duration::from_millis(200))).unwrap();
    // Une seule extraction à la fois par archive : trois archives.
    let mut tasks = Vec::new();
    for name in ["un.zip", "deux.zip", "trois.zip"] {
        tasks.push(downloaded(&engine, &downloads, big(3), name).await);
    }
    let mut events = engine.subscribe();
    let mut ids = Vec::new();
    for task in &tasks {
        ids.push(engine.extract(of_task(task), false).await.unwrap().id);
    }
    wait_extract(&mut events, &ids[0], ExtractState::Running).await;
    let listed = engine.extractions().await.unwrap();
    assert_eq!(listed.len(), 3);
    let states: Vec<ExtractState> = ids
        .iter()
        .map(|id| listed.iter().find(|e| &e.id == id).unwrap().state)
        .collect();
    assert_eq!(states[2], ExtractState::Queued, "{states:?}");

    engine.cancel_extract(&ids[2]).await.unwrap();
    wait_extract(&mut events, &ids[2], ExtractState::Canceled).await;
    // L'avancement de la première, puis son annulation en cours.
    timeout(WAIT, async {
        loop {
            if let Ok(Event::Extract { extraction, .. }) = events.recv().await
                && extraction.id == ids[0]
                && extraction.state == ExtractState::Running
                && extraction.done_bytes > 0
            {
                return;
            }
        }
    })
    .await
    .expect("avancement jamais annoncé");
    engine.cancel_extract(&ids[0]).await.unwrap();
    let canceled = wait_extract(&mut events, &ids[0], ExtractState::Canceled).await;
    assert!(canceled.dest_name.is_none());
    wait_extract(&mut events, &ids[1], ExtractState::Done).await;
    assert_eq!(
        names(&downloads),
        ["deux", "deux.zip", "trois.zip", "un.zip"]
    );
    assert_eq!(claims_left(base.path()), 0);
    testing::stop(&engine).await;
}

/// Annulée une fois tout écrit, avant le nom final (le vidage d'un gros fichier dure plusieurs
/// secondes) : rien ne prend de nom, le dossier temporaire est effacé. Défaut trouvé par
/// l'essai de l'interface du 2026-12-22 : l'annulation était acceptée, puis ignorée.
#[tokio::test]
async fn a_cancel_after_the_last_byte_still_cancels() {
    let base = tempfile::tempdir().unwrap();
    let downloads = base.path().join("dl");
    std::fs::create_dir(&downloads).unwrap();
    let mut config = config(base.path(), Duration::ZERO);
    config.transfer.extract_commit_pace = Duration::from_secs(2);
    let engine = Engine::start(config).unwrap();
    let task = downloaded(&engine, &downloads, photos(), "photos.zip").await;
    let mut events = engine.subscribe();
    let id = engine.extract(of_task(&task), false).await.unwrap().id;
    // Tout écrit : l'avancement complet est annoncé pendant la pause d'avant le nom.
    timeout(WAIT, async {
        loop {
            if let Ok(Event::Extract { extraction, .. }) = events.recv().await
                && extraction.id == id
                && extraction.state == ExtractState::Running
                && extraction.done_bytes > 0
                && Some(extraction.done_bytes) == extraction.total_bytes
            {
                return;
            }
        }
    })
    .await
    .expect("écriture complète jamais annoncée");
    engine.cancel_extract(&id).await.unwrap();
    let canceled = wait_extract(&mut events, &id, ExtractState::Canceled).await;
    assert!(canceled.dest_name.is_none());
    assert_eq!(names(&downloads), ["photos.zip"]);
    assert_eq!(claims_left(base.path()), 0);
    testing::stop(&engine).await;
}

/// L'arrêt du moteur interrompt les extractions en cours et en attente, sans rien laisser.
#[tokio::test]
async fn shutdown_interrupts_extractions() {
    let base = tempfile::tempdir().unwrap();
    let downloads = base.path().join("dl");
    std::fs::create_dir(&downloads).unwrap();
    let engine = Engine::start(config(base.path(), Duration::from_millis(40))).unwrap();
    let mut tasks = Vec::new();
    for name in ["un.zip", "deux.zip", "trois.zip"] {
        tasks.push(downloaded(&engine, &downloads, big(3), name).await);
    }
    let mut events = engine.subscribe();
    let mut ids = Vec::new();
    for task in &tasks {
        ids.push(engine.extract(of_task(task), false).await.unwrap().id);
    }
    wait_extract(&mut events, &ids[0], ExtractState::Running).await;
    testing::stop(&engine).await;
    assert_eq!(names(&downloads), ["deux.zip", "trois.zip", "un.zip"]);
    let conn = store::open(&base.path().join("auro.db")).unwrap();
    assert!(extractions::unfinished(&conn).unwrap().is_empty());
    for (task, id) in tasks.iter().zip(&ids) {
        let kept = extractions::latest_for_task(&conn, task).unwrap().unwrap();
        assert_eq!(&kept.id, id);
        assert_eq!(kept.state, ExtractState::Interrupted);
    }
    assert_eq!(claims_left(base.path()), 0);
}

/// Au démarrage : une extraction arrêtée pendant l'écriture perd son dossier temporaire ;
/// une autre arrêtée juste après son renommage est finie ; leurs réservations sont levées.
#[tokio::test]
async fn extractions_left_by_a_crash_are_settled_at_start() {
    let base = tempfile::tempdir().unwrap();
    let downloads = base.path().join("dl");
    std::fs::create_dir(&downloads).unwrap();
    let dest = downloads.to_str().unwrap();
    {
        let engine = Engine::start(config(base.path(), Duration::ZERO)).unwrap();
        testing::stop(&engine).await;
    }
    {
        let mut conn = store::open(&base.path().join("auro.db")).unwrap();
        let archive = downloads.join("a.zip");
        std::fs::write(&archive, photos()).unwrap();
        let archive = archive.to_str().unwrap();
        for (id, staging) in [
            ("x1", ".auro-extract-x1"),
            ("x2", ".auro-extract-x2"),
            ("x3", ".auro-extract-x3"),
        ] {
            extractions::insert(
                &conn,
                &NewExtraction {
                    id,
                    task_id: None,
                    history_id: None,
                    file_index: None,
                    archive,
                    dest_dir: dest,
                    staging,
                    by_rule: false,
                    confirm: false,
                    total_bytes: Some(13),
                    dest_tree: None,
                    archive_name: None,
                },
            )
            .unwrap();
            extractions::set_running(&conn, id).unwrap();
        }
        // x1 : arrêté pendant l'écriture.
        std::fs::create_dir_all(downloads.join(".auro-extract-x1/sous")).unwrap();
        std::fs::write(downloads.join(".auro-extract-x1/sous/b.txt"), b"sec").unwrap();
        // x2 : renommé, mais la fin n'est pas notée.
        let name = crate::claims::reserve(&conn, &downloads, "a", &[], false, "x2").unwrap();
        assert_eq!(name, "a");
        extractions::set_committing(&conn, "x2", "a", false, 13, &serde_json::json!({})).unwrap();
        std::fs::create_dir(downloads.join("a")).unwrap();
        std::fs::write(downloads.join("a/a.txt"), b"premier").unwrap();
        // x3 : renommage refusé, échec noté, arrêt avant l'effacement de son dossier.
        let refused = ExtractFailure {
            code: "EXTRACT_FAILED".into(),
            cause: Some("io".into()),
            message: "destination déjà prise".into(),
        };
        extractions::finish(&mut conn, "x3", ExtractState::Failed, None, Some(&refused)).unwrap();
        std::fs::create_dir(downloads.join(".auro-extract-x3")).unwrap();
        std::fs::write(downloads.join(".auro-extract-x3/a.txt"), b"premier").unwrap();
        // Une extraction de la CLI, sans moteur, en cours dans le même dossier.
        std::fs::create_dir(downloads.join(".auro-extract-cli-42")).unwrap();
        recover(&mut conn, None).unwrap();
        let x3 = extractions::get(&conn, "x3").unwrap().unwrap();
        assert_eq!(x3.state, ExtractState::Failed);
        let x1 = extractions::get(&conn, "x1").unwrap().unwrap();
        assert_eq!(x1.state, ExtractState::Interrupted);
        let x2 = extractions::get(&conn, "x2").unwrap().unwrap();
        assert_eq!(x2.state, ExtractState::Done);
        assert_eq!(x2.dest_name.as_deref(), Some("a"));
    }
    assert_eq!(names(&downloads), [".auro-extract-cli-42", "a", "a.zip"]);
    assert_eq!(claims_left(base.path()), 0);
    // Le moteur démarre ensuite sans rien trouver à reprendre.
    let engine = Engine::start(config(base.path(), Duration::ZERO)).unwrap();
    assert!(engine.extractions().await.unwrap().is_empty());
    testing::stop(&engine).await;
    assert_eq!(names(&downloads), [".auro-extract-cli-42", "a", "a.zip"]);
}

/// Une connexion à jeton n'extrait qu'une archive sous le dossier des téléchargements.
#[tokio::test]
async fn a_token_extracts_only_under_the_download_folder() {
    let base = tempfile::tempdir().unwrap();
    let inside = base.path().join("dl");
    let outside = base.path().join("ailleurs");
    std::fs::create_dir(&inside).unwrap();
    std::fs::create_dir(&outside).unwrap();
    let engine = Engine::start(config(base.path(), Duration::ZERO)).unwrap();
    engine
        .set_download_dir(Some(inside.to_str().unwrap().to_owned()))
        .await
        .unwrap();
    let out_task = downloaded(&engine, &outside, photos(), "dehors.zip").await;
    let in_task = downloaded(&engine, &inside, photos(), "dedans.zip").await;
    let remote = engine.restricted(true).unwrap();
    let err = remote.extract(of_task(&out_task), false).await.unwrap_err();
    assert!(matches!(err, EngineError::DestForbidden), "{err}");
    let mut events = engine.subscribe();
    let started = remote.extract(of_task(&in_task), false).await.unwrap();
    wait_extract(&mut events, &started.id, ExtractState::Done).await;
    assert!(inside.join("dedans/a.txt").is_file());
    assert_eq!(names(&outside), ["dehors.zip"]);
    testing::stop(&engine).await;
}

/// Moteur dont la corbeille est un dossier d'essai.
fn engine_with_trash(dir: &Path, pace: Duration) -> Engine {
    let mut config = config(dir, pace);
    config.transfer.recycle = crate::recycle::Recycle::Folder(dir.join("corbeille"));
    Engine::start(config).unwrap()
}

fn and_trash() -> ExtractAsk {
    ExtractAsk {
        trash: true,
        ..ExtractAsk::default()
    }
}

/// Le bilan de l'extraction `id` une fois le sort de l'archive noté (`trashed`).
async fn wait_trash(events: &mut broadcast::Receiver<Event>, id: &str) -> serde_json::Value {
    timeout(WAIT, async {
        loop {
            match events.recv().await {
                Ok(Event::Extract { extraction, .. }) if extraction.id == id => {
                    if let Some(report) = extraction.report
                        && report.get("trashed").is_some()
                    {
                        return report;
                    }
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("moteur arrêté"),
            }
        }
    })
    .await
    .expect("sort de l'archive jamais noté")
}

/// Une entrée laissée de côté (chemin dangereux ici) n'existe plus que dans l'archive :
/// elle ne va pas à la corbeille (audit de la phase 10, Q1).
#[tokio::test]
async fn an_archive_with_entries_left_out_is_never_trashed() {
    let dir = tempfile::tempdir().unwrap();
    let dl = dir.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let engine = engine_with_trash(dir.path(), Duration::ZERO);
    let bytes = zip_raw(
        &[],
        &[
            ZipFile::stored("a.txt", b"premier"),
            ZipFile::stored("../perdu.txt", b"seul exemplaire"),
        ],
    );
    let id = downloaded(&engine, &dl, bytes, "photos.zip").await;
    let mut events = engine.subscribe();
    let started = engine
        .extract_with(of_task(&id), and_trash())
        .await
        .unwrap();
    let report = wait_trash(&mut events, &started.id).await;
    assert_eq!(report["skippedUnsafe"], 1);
    assert_eq!(report["trashed"], false, "{report}");
    assert_eq!(report["trashKept"], "skipped");
    assert!(
        report["trashError"].is_string(),
        "dit aussi aux clients plus anciens"
    );
    assert_eq!(names(&dl), ["photos", "photos.zip"]);
    assert!(!dir.path().join("corbeille").exists());
    testing::stop(&engine).await;
}

/// L'archive remplacée pendant son extraction par un autre fichier du même nom : ce
/// fichier-là n'est pas mis à la corbeille (audit de la phase 10, Q5).
#[tokio::test]
async fn another_file_under_the_name_of_the_archive_is_never_trashed() {
    let dir = tempfile::tempdir().unwrap();
    let dl = dir.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    // La dernière lecture du fichier est bien avant la fin : pause après les octets écrits.
    let mut config = config(dir.path(), Duration::ZERO);
    config.transfer.recycle = crate::recycle::Recycle::Folder(dir.path().join("corbeille"));
    config.transfer.extract_commit_pace = Duration::from_millis(1500);
    let engine = Engine::start(config).unwrap();
    let id = downloaded(&engine, &dl, photos(), "photos.zip").await;
    let mut events = engine.subscribe();
    let started = engine
        .extract_with(of_task(&id), and_trash())
        .await
        .unwrap();
    timeout(WAIT, async {
        loop {
            let now = engine.extraction(&started.id).await.unwrap().unwrap();
            if now.done_bytes >= 13 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("rien d'écrit");
    std::fs::write(dl.join("photos.zip"), b"un autre fichier, seul exemplaire").unwrap();
    let report = wait_trash(&mut events, &started.id).await;
    assert_eq!(report["trashed"], false, "{report}");
    assert_eq!(report["trashKept"], "changed");
    assert_eq!(
        std::fs::read(dl.join("photos.zip")).unwrap(),
        b"un autre fichier, seul exemplaire"
    );
    testing::stop(&engine).await;
}

/// Une seule extraction à la fois par archive, et 100 en attente au plus (audit de la
/// phase 10, Q6) ; une place rendue se reprend.
#[tokio::test]
async fn the_queue_of_extractions_is_bounded() {
    let dir = tempfile::tempdir().unwrap();
    let dl = dir.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    // Une seconde par morceau de 256 Kio : les deux premières ne finissent pas d'elles-mêmes.
    let engine = engine_with_trash(dir.path(), Duration::from_secs(1));
    let id = downloaded(&engine, &dl, big(8), "gros.zip").await;
    let first = engine.extract(of_task(&id), false).await.unwrap();
    let again = engine.extract(of_task(&id), false).await.unwrap_err();
    assert!(again.to_string().contains("déjà en cours"), "{again}");

    // D'autres archives, dans la bibliothèque ; seule la première, qui tourne, est grosse.
    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    let mut sources = Vec::new();
    for i in 0..102 {
        let path = dl.join(format!("copie{i}.zip"));
        std::fs::write(&path, if i == 0 { big(8) } else { photos() }).unwrap();
        let entry = format!("entree{i}");
        conn.execute(
            "INSERT INTO history (id, display_name, final_path, finished_at, final_state)
             VALUES (?1, ?2, ?3, 1, 'completed')",
            rusqlite::params![entry, format!("copie{i}.zip"), path.to_str().unwrap()],
        )
        .unwrap();
        sources.push(ExtractSource::History(entry));
    }
    let mut last = String::new();
    // Une de plus tourne, puis 100 attendent.
    for source in &sources[..101] {
        last = engine.extract(source.clone(), false).await.unwrap().id;
    }
    let refused = engine
        .extract(sources[101].clone(), false)
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("100"), "{refused}");
    engine.cancel_extract(&last).await.unwrap();
    engine.extract(sources[101].clone(), false).await.unwrap();

    // Celle de la tâche, annulée puis finie, se relance.
    let mut events = engine.subscribe();
    engine.cancel_extract(&first.id).await.unwrap();
    wait_extract(&mut events, &first.id, ExtractState::Canceled).await;
    testing::stop(&engine).await;
}

/// Une archive jugée suspecte s'extrait à la main, mais son résultat est suspect comme elle
/// (audit de la phase 10, Q8) : le bureau ne l'ouvre pas ; jugée saine, rien ne change.
#[tokio::test]
async fn the_result_of_a_suspect_archive_is_suspect() {
    let dir = tempfile::tempdir().unwrap();
    let dl = dir.path().join("dl");
    std::fs::create_dir(&dl).unwrap();
    let engine = engine_with_trash(dir.path(), Duration::ZERO);
    let id = downloaded(&engine, &dl, photos(), "photos.zip").await;
    let mut events = engine.subscribe();
    let started = engine.extract(of_task(&id), false).await.unwrap();
    wait_extract(&mut events, &started.id, ExtractState::Done).await;
    let folder = dl.join("photos");
    let folder = folder.to_str().unwrap();
    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    for (table, other) in [("tasks", "history"), ("history", "tasks")] {
        conn.execute(
            &format!("UPDATE {table} SET scan_state = 'suspect', scan_at = 5"),
            [],
        )
        .unwrap();
        conn.execute(
            &format!("UPDATE {other} SET scan_state = NULL, scan_at = NULL"),
            [],
        )
        .unwrap();
        assert!(
            engine.path_is_suspect(folder, "a.txt").await.unwrap(),
            "verdict de {table}"
        );
    }
    conn.execute("UPDATE history SET scan_state = 'clean', scan_at = 6", [])
        .unwrap();
    assert!(!engine.path_is_suspect(folder, "a.txt").await.unwrap());
    testing::stop(&engine).await;
}
