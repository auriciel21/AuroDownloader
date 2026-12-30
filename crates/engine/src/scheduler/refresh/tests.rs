//! Lien neuf attendu du navigateur (SPEC §7.13 bis).

use std::path::Path;
use std::sync::{Arc, Mutex};

use tokio::sync::broadcast;
use tokio::time::timeout;

use super::super::{Config, DISK_RECHECK, Planning};
use super::*;
use crate::net::Client;
use crate::testing::{FileSite, Pace, Server, content, serve_file, serve_file_paced};
use crate::transfer::Options;

const LIMIT: Duration = Duration::from_secs(30);
const SIZE: usize = 1024 * 1024;
const PAGE: &str = "https://exemple.org/dossier/page?id=3";

fn engine(dir: &Path) -> Engine {
    engine_with(dir, crate::secrets::Vault::memory())
}

fn engine_with(dir: &Path, vault: crate::secrets::Vault) -> Engine {
    Engine::start(Config {
        db_path: dir.join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            connections: Some(1),
            buffer: 4096,
            checkpoint_every: Duration::from_millis(20),
            vault,
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap()
}

fn site(len: usize) -> Server {
    serve_file(Arc::new(Mutex::new(FileSite::new(len as u64))))
}

/// Attend une étape de l'attente de `id`.
async fn step(events: &mut broadcast::Receiver<Event>, id: &str) -> Step {
    timeout(LIMIT, async {
        loop {
            match events.recv().await {
                Ok(Event::Refresh { task_id, step, .. }) if task_id == id => return step,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("moteur arrêté"),
            }
        }
    })
    .await
    .expect("aucune annonce")
}

async fn until(engine: &Engine, id: &str, ready: impl Fn(&store::tasks::TaskRow) -> bool) {
    timeout(LIMIT, async {
        while !ready(&engine.get(id).await.unwrap()) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("état jamais atteint");
}

fn add(dir: &Path, url: &str) -> AddTask {
    AddTask {
        url: url.to_owned(),
        dest_dir: Some(dir.to_str().unwrap().to_owned()),
        page_url: Some(format!("{PAGE}#liens")),
        ..AddTask::default()
    }
}

/// Une tâche commencée puis mise en pause, avec un cookie de son site ; et ce site.
async fn stopped(engine: &Engine, dir: &Path) -> (String, Server) {
    let pace = Pace {
        chunk: 16 * 1024,
        delay: Duration::from_millis(20),
    };
    let old = serve_file_paced(Arc::new(Mutex::new(FileSite::new(SIZE as u64))), Some(pace));
    let id = engine
        .add(AddTask {
            headers: vec![("Cookie".into(), "ancien=1".into())],
            ..add(dir, &old.url("/film.bin"))
        })
        .await
        .unwrap();
    until(engine, &id, |t| t.done_bytes > 0).await;
    engine.pause(&id).await.unwrap();
    until(engine, &id, |t| t.state == TaskState::Paused).await;
    (id, old)
}

fn offered(url: String) -> Offered {
    Offered {
        url,
        headers: vec![("Cookie".into(), "neuf=1".into())],
        page_url: Some("https://exemple.org/neuve".into()),
        idempotency_key: Some("dl-1".into()),
    }
}

/// Un autre fichier s'ajoute à part, une adresse illisible reste au navigateur, et rien ne
/// change dans la tâche ; le bon lien la fait reprendre où elle en était, avec ses propres
/// cookies.
#[tokio::test]
async fn the_next_link_of_the_browser_replaces_an_expired_one() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    engine
        .set_download_dir(Some(dir.path().to_str().unwrap().to_owned()))
        .await
        .unwrap();
    let (id, old) = stopped(&engine, dir.path()).await;
    let done = engine.get(&id).await.unwrap().done_bytes;
    let mut events = engine.subscribe();
    let fresh = site(SIZE);

    // Personne n'attend : ajout ordinaire.
    let outcome = engine.offer_refresh(offered(fresh.url("/a.bin"))).await;
    assert_eq!(outcome.unwrap(), Outcome::NotWaiting);
    assert!(fresh.requests().is_empty());

    let view = engine.start_refresh(&id).await.unwrap();
    assert_eq!(view.page_url.as_deref(), Some(PAGE), "sans son ancre");
    assert_eq!(engine.refresh_wait(), Some(view.clone()));
    assert_eq!(step(&mut events, &id).await, Step::Waiting);

    let other = site(SIZE / 2);
    let outcome = engine.offer_refresh(offered(other.url("/autre.bin"))).await;
    let Outcome::Added(added) = outcome.unwrap() else {
        panic!("autre fichier pris");
    };
    assert_eq!(
        step(&mut events, &id).await,
        Step::Mismatch {
            added: added.clone(),
            expected: SIZE as u64,
            found: Some(SIZE as u64 / 2)
        }
    );
    assert_eq!(engine.get(&added).await.unwrap().state, TaskState::Paused);

    let dead = engine.offer_refresh(offered("http://127.0.0.1:1/x".into()));
    assert!(matches!(dead.await, Err(EngineError::SourceUnreachable(_))));
    assert_eq!(step(&mut events, &id).await, Step::Unreachable);

    // La tâche n'a pas bougé, l'attente non plus.
    let conn = store::open(&dir.path().join("auro.db")).unwrap();
    let url = store::tasks::primary_source(&conn, &id).unwrap().url;
    assert_eq!(url, old.url("/film.bin"));
    assert_eq!(engine.refresh_wait(), Some(view));

    let outcome = engine.offer_refresh(offered(fresh.url("/neuf.bin"))).await;
    assert_eq!(outcome.unwrap(), Outcome::Taken(id.clone()));
    assert_eq!(step(&mut events, &id).await, Step::Taken);
    assert_eq!(engine.refresh_wait(), None);
    until(&engine, &id, |t| t.state == TaskState::Completed).await;
    assert!(std::fs::read(dir.path().join("film.bin")).unwrap() == content(SIZE));
    let requests = fresh.requests();
    assert!(
        requests
            .iter()
            .all(|r| r.header("cookie") == Some("neuf=1")),
        "cookies du lien neuf seulement"
    );
    // Reprise où elle en était : jamais les premiers octets redemandés en entier.
    assert!(done > 0);
    assert!(
        requests.iter().any(|r| r
            .header("range")
            .is_some_and(|v| !v.starts_with("bytes=0-"))),
        "reprise depuis le début"
    );
    assert_eq!(
        engine.origin_page(&id).await.unwrap().as_deref(),
        Some("https://exemple.org/neuve")
    );
    // Terminée, elle n'attend plus de lien.
    assert!(matches!(
        engine.start_refresh(&id).await,
        Err(EngineError::InvalidState { .. })
    ));
    drop(conn);
    crate::testing::stop(&engine).await;
}

/// Une attente à la fois ; annulée, échue ou sans objet, le lien suivant s'ajoute comme
/// d'habitude.
#[tokio::test]
async fn a_wait_ends_by_itself_and_never_takes_a_late_link() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let paused = |name: &str| AddTask {
        start_paused: true,
        ..add(dir.path(), &format!("http://127.0.0.1:1/{name}"))
    };
    let first = engine.add(paused("a.bin")).await.unwrap();
    let second = engine.add(paused("b.bin")).await.unwrap();
    let mut events = engine.subscribe();

    engine.start_refresh(&first).await.unwrap();
    engine.start_refresh(&second).await.unwrap();
    assert_eq!(step(&mut events, &first).await, Step::Waiting);
    assert_eq!(step(&mut events, &first).await, Step::Cancelled);
    assert_eq!(engine.refresh_wait().unwrap().task_id, second);
    assert!(!engine.cancel_refresh(&first));
    assert!(engine.cancel_refresh(&second));
    assert_eq!(engine.refresh_wait(), None);

    let mut events = engine.subscribe();
    engine
        .start_refresh_for(&first, Duration::from_millis(50))
        .await
        .unwrap();
    assert_eq!(step(&mut events, &first).await, Step::Waiting);
    assert_eq!(step(&mut events, &first).await, Step::Expired);
    let fresh = site(SIZE);
    let late = engine.offer_refresh(offered(fresh.url("/c.bin"))).await;
    assert_eq!(late.unwrap(), Outcome::NotWaiting);

    // Tâche annulée pendant l'attente : le lien n'est pas pour elle.
    engine.start_refresh(&first).await.unwrap();
    engine.cancel(&first, false).await.unwrap();
    let outcome = engine.offer_refresh(offered(fresh.url("/c.bin"))).await;
    assert_eq!(outcome.unwrap(), Outcome::NotWaiting);
    assert_eq!(engine.refresh_wait(), None);
    assert!(fresh.requests().is_empty());
    crate::testing::stop(&engine).await;
}

#[test]
fn a_page_keeps_neither_anchor_nor_password() {
    assert_eq!(
        clean_page("https://moi:secret@exemple.org/p?a=1#b").as_deref(),
        Some("https://exemple.org/p?a=1")
    );
    for bad in ["", "page", "file:///c:/x", "chrome://settings", "blob:x"] {
        assert_eq!(clean_page(bad), None, "{bad}");
    }
}

/// Un autre fichier de même taille (volumes d'une archive) : les octets déjà reçus le
/// trahissent. Il s'ajoute à part, la tâche garde son adresse, et le bon lien la finit.
#[tokio::test]
async fn another_file_of_the_same_size_is_never_mixed_in() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    engine
        .set_download_dir(Some(dir.path().to_str().unwrap().to_owned()))
        .await
        .unwrap();
    let (id, old) = stopped(&engine, dir.path()).await;
    let other = {
        let mut site = FileSite::new(SIZE as u64);
        site.shift = 1;
        serve_file(Arc::new(Mutex::new(site)))
    };
    let mut events = engine.subscribe();
    engine.start_refresh(&id).await.unwrap();
    assert_eq!(step(&mut events, &id).await, Step::Waiting);
    let outcome = engine.offer_refresh(offered(other.url("/part2.rar"))).await;
    let Outcome::Added(added) = outcome.unwrap() else {
        panic!("autre fichier pris");
    };
    let size = SIZE as u64;
    assert_eq!(
        step(&mut events, &id).await,
        Step::Mismatch {
            added: added.clone(),
            expected: size,
            found: Some(size)
        }
    );
    assert_eq!(engine.get(&added).await.unwrap().state, TaskState::Paused);
    // Donnée à la main : refusée, rien ne change non plus.
    assert!(engine.set_url(&id, &other.url("/part2.rar")).await.is_err());
    let conn = store::open(&dir.path().join("auro.db")).unwrap();
    let url = store::tasks::primary_source(&conn, &id).unwrap().url;
    assert_eq!(url, old.url("/film.bin"));
    drop(conn);

    let fresh = site(SIZE);
    let outcome = engine.offer_refresh(offered(fresh.url("/neuf.bin"))).await;
    assert_eq!(outcome.unwrap(), Outcome::Taken(id.clone()));
    until(&engine, &id, |t| t.state == TaskState::Completed).await;
    assert!(std::fs::read(dir.path().join("film.bin")).unwrap() == content(SIZE));
    crate::testing::stop(&engine).await;
}

/// Le coffre refuse les cookies du lien neuf : la tâche garde son adresse, ses cookies et sa
/// page, jamais la nouvelle adresse sans ce qui l'ouvre.
#[tokio::test]
async fn a_refusing_vault_leaves_the_task_as_it_was() {
    use crate::secrets::VaultError;
    /// Garde l'ancien cookie, refuse le neuf.
    #[derive(Debug)]
    struct Full;
    impl crate::secrets::Backend for Full {
        fn kind(&self) -> &'static str {
            "plein"
        }
        fn put(&self, _: &str, _: &str, secret: &[u8]) -> Result<(), VaultError> {
            if secret.starts_with(b"neuf") {
                return Err(VaultError("plein".into()));
            }
            Ok(())
        }
        fn get(&self, _: &str, _: &str) -> Result<Option<Vec<u8>>, VaultError> {
            Ok(Some(b"ancien=1".to_vec()))
        }
        fn delete(&self, _: &str, _: &str) -> Result<(), VaultError> {
            Ok(())
        }
        fn ids(&self, _: &str) -> Result<Vec<String>, VaultError> {
            Ok(Vec::new())
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let vault = crate::secrets::Vault::with_backend(Arc::new(Full));
    let engine = engine_with(dir.path(), vault);
    let (id, old) = stopped(&engine, dir.path()).await;
    let read = || {
        let conn = store::open(&dir.path().join("auro.db")).unwrap();
        (
            store::tasks::primary_source(&conn, &id).unwrap().url,
            store::headers::secret_refs(&conn, &id).unwrap(),
            conn.query_row("SELECT page_url FROM tasks WHERE id = ?1", [&id], |r| {
                r.get::<_, Option<String>>(0)
            })
            .unwrap(),
        )
    };
    let before = read();
    assert_eq!(
        (before.0.clone(), before.1.len()),
        (old.url("/film.bin"), 1)
    );
    engine.start_refresh(&id).await.unwrap();
    let fresh = site(SIZE);
    let outcome = engine.offer_refresh(offered(fresh.url("/neuf.bin"))).await;
    // Laissé à l'ajout ordinaire ; la tâche n'a rien pris.
    assert_eq!(outcome.unwrap(), Outcome::NotWaiting);
    assert_eq!(read(), before);
    crate::testing::stop(&engine).await;
}
