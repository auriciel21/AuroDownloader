//! Archive enregistrée dans un document (SPEC §7.28, lot 5), avec l'hôte fait d'un dossier
//! ordinaire ([`FolderHost`]) : extraction à côté de l'archive dans son arborescence,
//! numérotation, suppression ensuite, annulation pendant la copie, fournisseur en ligne,
//! reprise au démarrage.

use std::path::PathBuf;
use std::sync::Arc;

use super::*;
use crate::export::{DocumentHost, Documents, FolderHost};
use crate::recycle::Recycle;
use crate::scheduler::{AddTask, ExportRequest};
use crate::store::history::HistoryFilter;

/// Un dossier d'essai : la base, le dossier d'attente, la « carte » de l'hôte et son
/// dossier `Archives`.
struct Setup {
    dir: tempfile::TempDir,
    host: Arc<FolderHost>,
}

impl Setup {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("carte/Archives")).unwrap();
        let host = Arc::new(FolderHost::new(dir.path().join("carte")));
        Setup { dir, host }
    }

    fn staging(&self) -> PathBuf {
        self.dir.path().join("attente")
    }

    fn tree(&self) -> PathBuf {
        self.dir.path().join("carte/Archives")
    }

    fn engine(&self, pace: Duration) -> Engine {
        let mut config = config(self.dir.path(), pace);
        config.transfer.documents = Some(Documents {
            host: Arc::clone(&self.host) as Arc<dyn DocumentHost>,
            staging: self.staging(),
            pace: None,
        });
        // Comme sous Android : pas de corbeille, la suppression.
        config.transfer.recycle = Recycle::Delete;
        Engine::start(config).unwrap()
    }

    /// Ce que contient le dossier d'attente (dossiers temporaires des extractions).
    fn staged(&self) -> Vec<String> {
        match std::fs::read_dir(self.staging()) {
            Ok(_) => names(&self.staging()),
            Err(_) => Vec::new(),
        }
    }
}

/// Télécharge `bytes` sous le nom `name` vers le dossier `Archives` de la carte.
async fn downloaded_to_tree(engine: &Engine, bytes: Vec<u8>, name: &str) -> String {
    let (server, _) = serve_bytes(bytes, true);
    let mut events = engine.subscribe();
    let id = engine
        .add(AddTask {
            url: server.url(&format!("/{name}")),
            export: Some(ExportRequest {
                tree_uri: FolderHost::tree("Archives"),
                label: "Carte SD › Archives".to_owned(),
            }),
            ..AddTask::default()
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

/// L'archive d'un document s'extrait à côté d'elle, dans son arborescence ; une seconde
/// extraction (depuis la bibliothèque) est numérotée ; « Supprimer l'archive ensuite »
/// l'efface pour de bon ; rien ne reste dans le dossier d'attente.
#[tokio::test]
async fn an_archive_in_a_document_is_extracted_next_to_it() {
    let setup = Setup::new();
    let engine = setup.engine(Duration::ZERO);
    let id = downloaded_to_tree(&engine, photos(), "photos.zip").await;
    let mut events = engine.subscribe();

    let started = engine.extract(of_task(&id), false).await.unwrap();
    assert_eq!(started.archive_name(), "photos.zip");
    assert_eq!(
        started.dest_tree.as_deref(),
        Some(FolderHost::tree("Archives").as_str())
    );
    let json = crate::rpc::extraction_json(&started);
    assert_eq!(json["destDir"], FolderHost::tree("Archives"));
    assert_eq!(json["archiveName"], "photos.zip");
    let done = wait_extract(&mut events, &started.id, ExtractState::Done).await;
    assert_eq!(done.dest_name.as_deref(), Some("photos"));
    let uri = format!("{}/photos", FolderHost::tree("Archives"));
    assert_eq!(done.result_uri.as_deref(), Some(uri.as_str()));
    assert_eq!(crate::rpc::extraction_json(&done)["path"], uri);
    let out = setup.tree().join("photos");
    assert_eq!(std::fs::read(out.join("a.txt")).unwrap(), b"premier");
    assert_eq!(std::fs::read(out.join("sous/b.txt")).unwrap(), b"second");
    assert_eq!(done.report.as_ref().unwrap()["files"], 2);

    // Depuis la bibliothèque, avec la suppression ensuite.
    let history = engine.history(HistoryFilter::default()).await.unwrap();
    let ask = ExtractAsk {
        trash: true,
        ..ExtractAsk::default()
    };
    let again = engine
        .extract_with(ExtractSource::History(history[0].id.clone()), ask)
        .await
        .unwrap();
    wait_extract(&mut events, &again.id, ExtractState::Done).await;
    let trashed = timeout(WAIT, async {
        loop {
            if let Ok(Event::Extract { extraction, .. }) = events.recv().await
                && extraction.id == again.id
                && extraction
                    .report
                    .as_ref()
                    .is_some_and(|r| r.get("trashed").is_some())
            {
                return *extraction;
            }
        }
    })
    .await
    .expect("suppression jamais notée");
    assert_eq!(trashed.report.as_ref().unwrap()["trashed"], true);
    assert_eq!(names(&setup.tree()), ["photos", "photos (1)"]);
    assert!(setup.staged().is_empty(), "{:?}", setup.staged());
    assert_eq!(claims_left(setup.dir.path()), 0);
    testing::stop(&engine).await;
}

/// Annulée pendant la copie : rien ne reste, ni dossier caché dans l'arborescence ni
/// dossier temporaire dans le dossier d'attente ; l'avancement de la copie s'annonce.
#[tokio::test]
async fn a_cancel_during_the_copy_leaves_nothing() {
    let setup = Setup::new();
    let engine = setup.engine(Duration::from_millis(150));
    let id = downloaded_to_tree(&engine, big(4), "gros.zip").await;
    let mut events = engine.subscribe();
    let started = engine.extract(of_task(&id), false).await.unwrap();
    timeout(WAIT, async {
        loop {
            if let Ok(Event::Extract { extraction, .. }) = events.recv().await
                && extraction.id == started.id
                && extraction.copied_bytes.is_some_and(|n| n > 0)
            {
                assert_eq!(extraction.state, ExtractState::Committing);
                return;
            }
        }
    })
    .await
    .expect("copie jamais commencée");
    engine.cancel_extract(&started.id).await.unwrap();
    wait_extract(&mut events, &started.id, ExtractState::Canceled).await;
    assert_eq!(names(&setup.tree()), ["gros.zip"]);
    assert!(setup.staged().is_empty(), "{:?}", setup.staged());
    testing::stop(&engine).await;
}

/// Un fournisseur en ligne ne se lit pas (il retéléchargerait le fichier) ; un document
/// effacé : `FILE_MISSING`. Rien n'est noté.
#[tokio::test]
async fn an_online_or_missing_document_is_refused() {
    let setup = Setup::new();
    let engine = setup.engine(Duration::ZERO);
    let id = downloaded_to_tree(&engine, photos(), "photos.zip").await;
    setup.host.faults.lock().unwrap().online = true;
    let online = engine.extract(of_task(&id), false).await;
    assert!(
        matches!(
            online,
            Err(EngineError::Archive(ArchiveError::Unsupported(_)))
        ),
        "{online:?}"
    );
    setup.host.faults.lock().unwrap().online = false;
    std::fs::remove_file(setup.tree().join("photos.zip")).unwrap();
    let missing = engine.extract(of_task(&id), false).await;
    assert!(
        matches!(missing, Err(EngineError::FileMissing(_))),
        "{missing:?}"
    );
    assert!(engine.extractions().await.unwrap().is_empty());
    testing::stop(&engine).await;
}

/// Au démarrage, une copie laissée par un arrêt brutal : le dossier caché de
/// l'arborescence et le dossier temporaire sont effacés, l'extraction finit `interrupted` ;
/// une copie renommée avant l'arrêt (nom noté présent, dossier caché absent) finit `done`.
#[tokio::test]
async fn a_copy_left_by_a_crash_is_forgotten_at_start() {
    let setup = Setup::new();
    // La base, migrée, avec une copie en cours.
    let engine = setup.engine(Duration::ZERO);
    testing::stop(&engine).await;
    let tree = FolderHost::tree("Archives");
    {
        let conn = store::open(&setup.dir.path().join("auro.db")).unwrap();
        let staging = setup.staging().to_string_lossy().into_owned();
        for (id, hidden) in [("d1", ".auro-extract-d1"), ("d2", ".auro-extract-d2")] {
            extractions::insert(
                &conn,
                &NewExtraction {
                    id,
                    task_id: None,
                    history_id: None,
                    file_index: None,
                    archive: &format!("{tree}/photos.zip"),
                    dest_dir: &staging,
                    staging: hidden,
                    by_rule: false,
                    confirm: false,
                    total_bytes: Some(13),
                    dest_tree: Some(&tree),
                    archive_name: Some("photos.zip"),
                },
            )
            .unwrap();
            extractions::set_running(&conn, id).unwrap();
            extractions::set_copying(&conn, id, false, 13, &serde_json::json!({"files": 2}))
                .unwrap();
        }
        // d1 : arrêtée pendant la copie, nom déjà noté mais pas encore pris.
        extractions::set_dest_name(&conn, "d1", "photos").unwrap();
        // d2 : arrêtée entre le renommage et la fin notée.
        extractions::set_dest_name(&conn, "d2", "photos (1)").unwrap();
    }
    std::fs::create_dir_all(setup.tree().join(".auro-extract-d1/sous")).unwrap();
    std::fs::write(setup.tree().join(".auro-extract-d1/sous/b.txt"), b"sec").unwrap();
    std::fs::create_dir_all(setup.staging().join(".auro-extract-d1")).unwrap();
    std::fs::create_dir_all(setup.tree().join("photos (1)")).unwrap();
    std::fs::write(setup.tree().join("photos (1)/a.txt"), b"premier").unwrap();
    std::fs::create_dir_all(setup.staging().join(".auro-extract-d2")).unwrap();

    let engine = setup.engine(Duration::ZERO);
    let d1 = engine.extraction("d1").await.unwrap().unwrap();
    assert_eq!(d1.state, ExtractState::Interrupted);
    let d2 = engine.extraction("d2").await.unwrap().unwrap();
    assert_eq!(d2.state, ExtractState::Done);
    let uri = format!("{tree}/photos (1)");
    assert_eq!(d2.result_uri.as_deref(), Some(uri.as_str()));
    assert_eq!(names(&setup.tree()), ["photos (1)"]);
    assert!(setup.staged().is_empty(), "{:?}", setup.staged());
    testing::stop(&engine).await;
}
