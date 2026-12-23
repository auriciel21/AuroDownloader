//! Destinations documents (SPEC §7.5 bis), avec l'hôte fait d'un dossier ordinaire
//! ([`FolderHost`]) : copie, échecs et reprise, retrait, retéléchargement, refus, reprise
//! au démarrage.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::broadcast;
use tokio::time::timeout;

use super::{Documents, FolderHost};
use crate::net::Client;
use crate::scheduler::{
    AddTask, Config, DISK_RECHECK, Engine, EngineError, Event, ExportRequest, Planning,
};
use crate::store::exports::ExportState;
use crate::store::history::HistoryFilter;
use crate::store::tasks::{TaskRow, TaskState};
use crate::testing::{FileSite, Server, content, serve_file};

const WAIT: Duration = Duration::from_secs(30);
const LEN: u64 = 300_000;
const LABEL: &str = "Carte SD › Musique";

/// Un dossier d'essai : la base, le dossier d'attente, et la « carte » de l'hôte, avec son
/// dossier `Musique`.
struct Setup {
    dir: tempfile::TempDir,
    host: Arc<FolderHost>,
}

impl Setup {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("carte").join("Musique")).unwrap();
        let host = Arc::new(FolderHost::new(dir.path().join("carte")));
        Setup { dir, host }
    }

    fn staging(&self) -> PathBuf {
        self.dir.path().join("attente")
    }

    fn music(&self) -> PathBuf {
        self.dir.path().join("carte").join("Musique")
    }

    fn engine(&self) -> Engine {
        self.engine_with(Some(Documents {
            host: Arc::clone(&self.host) as Arc<dyn super::DocumentHost>,
            staging: self.staging(),
            pace: None,
        }))
    }

    fn engine_with(&self, documents: Option<Documents>) -> Engine {
        Engine::start(Config {
            db_path: self.dir.path().join("auro.db"),
            client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
            transfer: crate::transfer::Options {
                documents,
                ..crate::transfer::Options::default()
            },
            disk_recheck: DISK_RECHECK,
            planning: Planning::default(),
        })
        .unwrap()
    }

    fn faults(&self, change: impl FnOnce(&mut super::Faults)) {
        change(&mut self.host.faults.lock().unwrap());
    }

    /// Les documents du dossier `Musique`, par nom.
    fn documents(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.music())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Les fichiers du dossier d'attente, par nom.
    fn staged(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.staging()) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

fn site() -> Server {
    serve_file(Arc::new(Mutex::new(FileSite::new(LEN))))
}

fn add(server: &Server, name: &str) -> AddTask {
    AddTask {
        url: server.url(name),
        export: Some(ExportRequest {
            tree_uri: FolderHost::tree("Musique"),
            label: LABEL.to_owned(),
        }),
        ..AddTask::default()
    }
}

/// États suivis par `task_id` jusqu'à `last`, et les octets copiés annoncés.
async fn states_until(
    events: &mut broadcast::Receiver<Event>,
    task_id: &str,
    last: &[TaskState],
) -> (Vec<TaskState>, Vec<u64>) {
    let (mut seen, mut copied) = (Vec::new(), Vec::new());
    let found = timeout(WAIT, async {
        loop {
            match events.recv().await {
                Ok(Event::StateChanged { task_id: t, to, .. }) if t == task_id => {
                    seen.push(to);
                    if last.contains(&to) {
                        return;
                    }
                }
                Ok(Event::Progress {
                    task_id: t,
                    progress,
                    ..
                }) if t == task_id => copied.extend(progress.exported),
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("moteur arrêté"),
            }
        }
    })
    .await;
    assert!(found.is_ok(), "{task_id} : {seen:?}, jamais {last:?}");
    (seen, copied)
}

const END: &[TaskState] = &[TaskState::Completed, TaskState::Failed];

/// Le fichier se télécharge dans le dossier d'attente, puis la copie le met dans le
/// document : la tâche ne se termine qu'ensuite, le dossier d'attente se vide, la
/// bibliothèque garde l'adresse du document. Un second fichier de même nom prend « (1) ».
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_download_is_copied_to_a_document_before_it_completes() {
    let setup = Setup::new();
    let server = site();
    let engine = setup.engine();
    let mut events = engine.subscribe();
    let id = engine.add(add(&server, "/titre.bin")).await.unwrap();
    let task = engine.get(&id).await.unwrap();
    assert_eq!(Path::new(&task.dest_dir), setup.staging());
    let export = task.export.unwrap();
    assert_eq!(
        (export.label.as_str(), export.state),
        (LABEL, ExportState::Waiting)
    );

    let (states, copied) = states_until(&mut events, &id, END).await;
    assert_eq!(
        states,
        [
            TaskState::Active,
            TaskState::Verifying,
            TaskState::PostProcessing,
            TaskState::Completed
        ]
    );
    assert_eq!(copied.last(), Some(&LEN), "{copied:?}");
    assert_eq!(setup.documents(), ["titre.bin"]);
    assert_eq!(
        std::fs::read(setup.music().join("titre.bin")).unwrap(),
        content(LEN as usize)
    );
    assert!(setup.staged().is_empty(), "{:?}", setup.staged());
    let task = engine.get(&id).await.unwrap();
    let export = task.export.unwrap();
    let uri = FolderHost::tree("Musique/titre.bin");
    assert_eq!(export.state, ExportState::Done);
    assert_eq!(export.done_bytes, LEN);
    assert_eq!(export.document_uri.as_deref(), Some(uri.as_str()));
    assert_eq!(export.display_name.as_deref(), Some("titre.bin"));
    let history = engine.history(HistoryFilter::default()).await.unwrap();
    assert_eq!(history[0].final_path.as_deref(), Some(uri.as_str()));
    assert!(
        history[0].sha256.is_some(),
        "empreinte du fichier (SPEC §7.23)"
    );

    // Même nom : le document existant reste, le nouveau prend « (1) ».
    let again = engine.add(add(&server, "/titre.bin")).await.unwrap();
    let (states, _) = states_until(&mut events, &again, END).await;
    assert_eq!(states.last(), Some(&TaskState::Completed));
    assert_eq!(setup.documents(), ["titre (1).bin", "titre.bin"]);
    let export = engine.get(&again).await.unwrap().export.unwrap();
    assert_eq!(export.display_name.as_deref(), Some("titre (1).bin"));

    // « Déplacer/Renommer » : refusé pour une tâche copiée.
    let refused = engine.relocate(&id, None, Some("autre.bin".into())).await;
    assert!(
        matches!(refused, Err(EngineError::InvalidState { .. })),
        "{refused:?}"
    );
    crate::testing::stop(&engine).await;
}

/// Une copie ratée (écriture refusée, taille différente, création refusée) met la tâche en
/// `failed`, `EXPORT_FAILED`, sans document partiel, le fichier gardé dans le dossier
/// d'attente ; « Reprendre » refait seulement la copie, sans rien retélécharger. Un
/// document relu différent (support défectueux) échoue de même ; un fournisseur en ligne
/// n'est pas relu.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_copy_keeps_the_file_and_resuming_copies_again_only() {
    let setup = Setup::new();
    let server = site();
    let engine = setup.engine();
    let mut events = engine.subscribe();
    setup.faults(|f| f.write = true);
    let id = engine.add(add(&server, "/a.bin")).await.unwrap();
    let (states, _) = states_until(&mut events, &id, END).await;
    assert_eq!(states.last(), Some(&TaskState::Failed));
    let failed = |task: &TaskRow, expected: &str| {
        assert_eq!(task.state, TaskState::Failed);
        assert_eq!(task.error_code.as_deref(), Some(super::FAILED));
        let detail = task.error_detail.clone().unwrap();
        assert!(detail.contains(expected), "{detail}");
        assert!(
            !detail.contains("content://"),
            "jamais l'adresse : {detail}"
        );
        let export = task.export.clone().unwrap();
        assert_eq!(export.state, ExportState::Waiting);
        assert_eq!(export.document_uri, None);
    };
    failed(&engine.get(&id).await.unwrap(), "copie impossible");
    assert!(setup.documents().is_empty(), "{:?}", setup.documents());
    assert_eq!(setup.staged(), ["a.bin"]);
    let requests = server.requests().len();

    // Taille annoncée différente.
    setup.faults(|f| {
        f.write = false;
        f.size = Some(1);
    });
    engine.resume(&id).await.unwrap();
    states_until(&mut events, &id, END).await;
    failed(&engine.get(&id).await.unwrap(), "au lieu de");
    assert!(setup.documents().is_empty(), "{:?}", setup.documents());

    // Création refusée (permission perdue).
    setup.faults(|f| {
        f.size = None;
        f.create = true;
    });
    engine.resume(&id).await.unwrap();
    states_until(&mut events, &id, END).await;
    failed(&engine.get(&id).await.unwrap(), "création du document");

    // Support défectueux : le document relu diffère (relecture, décision du 2026-12-14).
    setup.faults(|f| {
        f.create = false;
        f.damage = true;
    });
    engine.resume(&id).await.unwrap();
    states_until(&mut events, &id, END).await;
    failed(&engine.get(&id).await.unwrap(), "support défectueux");
    assert!(setup.documents().is_empty(), "{:?}", setup.documents());
    assert_eq!(setup.staged(), ["a.bin"]);

    // Fournisseur en ligne : jamais relu (sans quoi la panne laissée l'aurait abîmé), la
    // copie seule.
    setup.faults(|f| f.online = true);
    engine.resume(&id).await.unwrap();
    let (states, _) = states_until(&mut events, &id, END).await;
    assert_eq!(states.last(), Some(&TaskState::Completed));
    assert_eq!(server.requests().len(), requests, "rien retéléchargé");
    assert_eq!(setup.documents(), ["a.bin"]);
    assert_eq!(
        std::fs::read(setup.music().join("a.bin")).unwrap(),
        content(LEN as usize)
    );
    assert!(setup.staged().is_empty());
    crate::testing::stop(&engine).await;
}

/// Ce que `task.add` refuse : sans documents chez l'hôte, avec un dossier, un torrent, une
/// adresse d'arbre ou un nom invalides.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refused_destinations() {
    let setup = Setup::new();
    let server = site();
    {
        let engine = setup.engine_with(None);
        let refused = engine.add(add(&server, "/a.bin")).await;
        assert!(
            matches!(refused, Err(EngineError::CapabilityMissing(_))),
            "{refused:?}"
        );
        assert!(!engine.documents());
        crate::testing::stop(&engine).await;
    }
    let engine = setup.engine();
    assert!(engine.documents());
    let bad = |task: AddTask| {
        let engine = engine.clone();
        async move {
            let refused = engine.add(task).await;
            assert!(
                matches!(refused, Err(EngineError::BadRequest(_))),
                "{refused:?}"
            );
        }
    };
    let dir = setup.dir.path().to_string_lossy().into_owned();
    bad(AddTask {
        dest_dir: Some(dir),
        ..add(&server, "/a.bin")
    })
    .await;
    bad(AddTask {
        sub_dir: vec!["sous".into()],
        ..add(&server, "/a.bin")
    })
    .await;
    bad(AddTask {
        url: "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".into(),
        ..add(&server, "/a.bin")
    })
    .await;
    for (tree_uri, label) in [
        ("file:///sdcard/Music", LABEL),
        ("content://x/\u{7}", LABEL),
        (FolderHost::tree("Musique").as_str(), ""),
        (FolderHost::tree("Musique").as_str(), &"x".repeat(201)),
        (FolderHost::tree("Musique").as_str(), "a\nb"),
    ] {
        bad(AddTask {
            export: Some(ExportRequest {
                tree_uri: tree_uri.to_owned(),
                label: label.to_owned(),
            }),
            ..add(&server, "/a.bin")
        })
        .await;
    }
    let (tasks, _) = engine.list(Default::default()).await.unwrap();
    assert!(tasks.is_empty(), "rien d'ajouté : {tasks:?}");
    crate::testing::stop(&engine).await;
}

/// Retrait : le fichier d'attente part toujours ; le document, seulement avec les
/// fichiers. Retéléchargement : un nouveau document.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn remove_and_restart() {
    let setup = Setup::new();
    let server = site();
    let engine = setup.engine();
    let mut events = engine.subscribe();
    let id = engine.add(add(&server, "/b.bin")).await.unwrap();
    states_until(&mut events, &id, END).await;
    assert_eq!(setup.documents(), ["b.bin"]);

    // Retéléchargée, avec les fichiers : l'ancien document part, un nouveau le remplace.
    engine.restart(&id, true).await.unwrap();
    let (states, _) = states_until(&mut events, &id, END).await;
    assert_eq!(states.last(), Some(&TaskState::Completed));
    wait_for(|| setup.documents() == ["b.bin"]).await;
    // Sans les fichiers : l'ancien reste, le nouveau prend « (1) ».
    engine.restart(&id, false).await.unwrap();
    states_until(&mut events, &id, END).await;
    assert_eq!(setup.documents(), ["b (1).bin", "b.bin"]);

    // Retirée sans les fichiers : les documents restent.
    engine.remove(&id, false).await.unwrap();
    assert_eq!(setup.documents(), ["b (1).bin", "b.bin"]);

    // En échec puis retirée : le fichier d'attente part, même sans les fichiers.
    setup.faults(|f| f.create = true);
    let failed = engine.add(add(&server, "/c.bin")).await.unwrap();
    let (states, _) = states_until(&mut events, &failed, END).await;
    assert_eq!(states.last(), Some(&TaskState::Failed));
    assert_eq!(setup.staged(), ["c.bin"]);
    engine.remove(&failed, false).await.unwrap();
    assert!(setup.staged().is_empty(), "{:?}", setup.staged());

    // Terminée puis retirée avec les fichiers : le document part.
    setup.faults(|f| f.create = false);
    let done = engine.add(add(&server, "/d.bin")).await.unwrap();
    states_until(&mut events, &done, END).await;
    assert!(setup.documents().contains(&"d.bin".to_owned()));
    engine.remove(&done, true).await.unwrap();
    wait_for(|| !setup.documents().contains(&"d.bin".to_owned())).await;
    crate::testing::stop(&engine).await;
}

/// Reprise : un document partiel noté au journal (arrêt pendant la copie) est effacé avant
/// la copie suivante ; un fichier d'attente resté après une copie faite (arrêt avant son
/// effacement) part au démarrage.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn recovery_of_an_interrupted_copy() {
    let setup = Setup::new();
    let server = site();
    let partial = FolderHost::tree("Musique/e.bin");
    let id = {
        let engine = setup.engine();
        let mut events = engine.subscribe();
        setup.faults(|f| f.create = true);
        let id = engine.add(add(&server, "/e.bin")).await.unwrap();
        states_until(&mut events, &id, END).await;
        crate::testing::stop(&engine).await;
        id
    };
    // Ce qu'un arrêt pendant la copie laisse : la ligne `copying` avec l'adresse d'un
    // document partiel.
    {
        let conn = crate::store::open(&setup.dir.path().join("auro.db")).unwrap();
        crate::store::exports::begin(&conn, &id).unwrap();
        crate::store::exports::set_document(&conn, &id, &partial, "e.bin").unwrap();
    }
    std::fs::write(setup.music().join("e.bin"), b"partiel").unwrap();
    setup.faults(|f| f.create = false);
    let engine = setup.engine();
    let mut events = engine.subscribe();
    let export = engine.get(&id).await.unwrap().export.unwrap();
    assert_eq!(export.state, ExportState::Copying);
    engine.resume(&id).await.unwrap();
    let (states, _) = states_until(&mut events, &id, END).await;
    assert_eq!(states.last(), Some(&TaskState::Completed));
    // Le partiel effacé d'abord : le nouveau document reprend son nom.
    assert_eq!(setup.documents(), ["e.bin"]);
    assert_eq!(
        std::fs::read(setup.music().join("e.bin")).unwrap(),
        content(LEN as usize)
    );
    crate::testing::stop(&engine).await;

    // Le fichier d'attente d'une copie faite, revenu (arrêt avant son effacement).
    std::fs::write(setup.staging().join("e.bin"), b"reste").unwrap();
    std::fs::write(setup.staging().join("e.bin.part"), b"reste").unwrap();
    let engine = setup.engine();
    assert!(setup.staged().is_empty(), "{:?}", setup.staged());
    assert_eq!(engine.get(&id).await.unwrap().state, TaskState::Completed);
    crate::testing::stop(&engine).await;
}

/// Seule fenêtre sans journal (SPEC §7.5 bis) : un arrêt entre la création du document et
/// l'enregistrement de son adresse laisse un document vide, inconnu du moteur ; la copie
/// suivante en crée un autre, sans toucher au premier.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stop_between_creation_and_journal_leaves_an_empty_document() {
    let setup = Setup::new();
    let server = site();
    let id = {
        let engine = setup.engine();
        let mut events = engine.subscribe();
        setup.faults(|f| f.create = true);
        let id = engine.add(add(&server, "/v.bin")).await.unwrap();
        states_until(&mut events, &id, END).await;
        crate::testing::stop(&engine).await;
        id
    };
    // Ce que cet arrêt laisse : la ligne `copying` sans adresse, et le document vide.
    {
        let conn = crate::store::open(&setup.dir.path().join("auro.db")).unwrap();
        crate::store::exports::begin(&conn, &id).unwrap();
    }
    std::fs::write(setup.music().join("v.bin"), b"").unwrap();
    setup.faults(|f| f.create = false);
    let engine = setup.engine();
    let mut events = engine.subscribe();
    let export = engine.get(&id).await.unwrap().export.unwrap();
    assert_eq!(export.state, ExportState::Copying);
    assert_eq!(export.document_uri, None);
    engine.resume(&id).await.unwrap();
    let (states, _) = states_until(&mut events, &id, END).await;
    assert_eq!(states.last(), Some(&TaskState::Completed));
    assert_eq!(setup.documents(), ["v (1).bin", "v.bin"]);
    assert_eq!(
        std::fs::read(setup.music().join("v (1).bin")).unwrap(),
        content(LEN as usize)
    );
    assert!(
        std::fs::read(setup.music().join("v.bin"))
            .unwrap()
            .is_empty()
    );
    let export = engine.get(&id).await.unwrap().export.unwrap();
    assert_eq!(export.display_name.as_deref(), Some("v (1).bin"));
    assert!(setup.staged().is_empty(), "{:?}", setup.staged());
    crate::testing::stop(&engine).await;
}

/// L'effacement d'un document se fait hors de la boucle : attendu ici.
async fn wait_for(mut done: impl FnMut() -> bool) {
    timeout(WAIT, async {
        while !done() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("effacement du document jamais fait");
}

/// Contenu d'une archive copiée vers un document (SPEC §7.25, décisions du 2026-12-16) : lu
/// par l'hôte, depuis la tâche et depuis la bibliothèque (qui garde l'adresse du document) ;
/// un fournisseur en ligne n'est pas lu ; un document disparu donne `FILE_MISSING`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_contents_of_an_archive_are_read_from_its_document() {
    use std::io::Write as _;

    use crate::archive::{ArchiveError, Format};
    use crate::scheduler::ArchiveSource;

    let zip = {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        for name in ["lisez-moi.txt", "outil.exe"] {
            w.start_file(name, options).unwrap();
            w.write_all(b"contenu").unwrap();
        }
        w.finish().unwrap().into_inner()
    };
    let len = zip.len().to_string();
    let server = crate::testing::serve(move |r| {
        let body: &[u8] = if r.method == "HEAD" { b"" } else { &zip };
        crate::testing::reply(
            "200 OK",
            &[
                ("Content-Type", "application/zip"),
                ("Content-Length", len.as_str()),
            ],
            body,
        )
    });
    let setup = Setup::new();
    let engine = setup.engine();
    let mut events = engine.subscribe();
    let id = engine.add(add(&server, "/lot.zip")).await.unwrap();
    let (states, _) = states_until(&mut events, &id, END).await;
    assert_eq!(states.last(), Some(&TaskState::Completed));
    assert!(setup.staged().is_empty(), "{:?}", setup.staged());

    let task = ArchiveSource::Task {
        id: id.clone(),
        file_index: None,
    };
    let listed = engine.list_archive(task.clone()).await.unwrap();
    assert_eq!(listed.format, Format::Zip);
    let paths: Vec<&str> = listed.entries.iter().map(|e| e.path.as_str()).collect();
    assert_eq!(paths, ["lisez-moi.txt", "outil.exe"]);
    assert_eq!(listed.alerts.executables, 1);

    let history = engine.history(HistoryFilter::default()).await.unwrap();
    let from_library = engine
        .list_archive(ArchiveSource::History(history[0].id.clone()))
        .await
        .unwrap();
    assert_eq!(from_library.entries.len(), 2);

    // Fournisseur en ligne : pas de lecture, qui retéléchargerait tout le fichier.
    setup.faults(|f| f.online = true);
    let online = engine.list_archive(task.clone()).await;
    assert!(
        matches!(
            online,
            Err(EngineError::Archive(ArchiveError::Unsupported(_)))
        ),
        "{online:?}"
    );
    setup.faults(|f| f.online = false);

    // Document effacé par l'utilisateur.
    std::fs::remove_file(setup.music().join("lot.zip")).unwrap();
    let missing = engine.list_archive(task).await;
    assert!(
        matches!(missing, Err(EngineError::FileMissing(_))),
        "{missing:?}"
    );
    crate::testing::stop(&engine).await;
}

/// L'arborescence d'un document se lit dans son adresse (`…/tree/<arbre>/document/<doc>`) ;
/// celle du faux hôte est son dossier parent (SPEC §7.28, lot 5).
#[test]
fn the_tree_of_a_document_is_read_from_its_address() {
    use super::DocumentHost;

    struct Saf;
    impl DocumentHost for Saf {
        fn create(&self, _: &str, _: &str) -> std::io::Result<super::Created> {
            unimplemented!()
        }
        fn create_dir(&self, _: &str, _: &str) -> std::io::Result<super::Named> {
            unimplemented!()
        }
        fn rename(&self, _: &str, _: &str) -> std::io::Result<super::Named> {
            unimplemented!()
        }
        fn find(&self, _: &str, _: &str) -> std::io::Result<Option<String>> {
            unimplemented!()
        }
        fn delete(&self, _: &str) -> std::io::Result<()> {
            unimplemented!()
        }
        fn size(&self, _: &str) -> std::io::Result<Option<u64>> {
            unimplemented!()
        }
        fn open_read(&self, _: &str) -> std::io::Result<Option<std::fs::File>> {
            unimplemented!()
        }
        fn exists(&self, _: &str) -> std::io::Result<Option<bool>> {
            unimplemented!()
        }
    }
    let tree = "content://com.android.externalstorage.documents/tree/1234-5678%3AArchives";
    assert_eq!(
        Saf.tree_of(&format!(
            "{tree}/document/1234-5678%3AArchives%2Fphotos.zip"
        ))
        .as_deref(),
        Some(tree)
    );
    for refused in [
        "content://fournisseur/document/x",
        "file:///tree/a/document/b",
        &format!("{tree}/document/"),
        tree,
    ] {
        assert_eq!(Saf.tree_of(refused), None, "{refused}");
    }
    let host = FolderHost::new("racine");
    assert_eq!(
        host.tree_of(&FolderHost::tree("Archives/photos.zip"))
            .as_deref(),
        Some(FolderHost::tree("Archives").as_str())
    );
    assert_eq!(host.tree_of(&FolderHost::tree("photos.zip")), None);
}
