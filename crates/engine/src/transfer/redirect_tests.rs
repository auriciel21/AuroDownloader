//! Redirections (SPEC §7.4, « Redirections ») : les segments d'une exécution vont à
//! l'adresse atteinte, pas au site qui redirige. Site de l'essai réel du 2026-12-04 (Hacker
//! Public Radio) : chaque requête renvoyée vers un miroir pris au hasard, chacun avec son
//! `ETag`.

use std::sync::Mutex;

use super::*;
use crate::store::headers::Stored;
use crate::store::open_in_memory;
use crate::store::tasks::{NewTask, create_task, ensure_queue};
use crate::testing::{FileSite, Request, Server, content, file_handler, reply, serve, serve_file};

const SIZE: usize = 200_000;

/// Quatre connexions imposées : les tests restent déterministes.
fn opts() -> Options {
    Options {
        connections: Some(4),
        min_segment: 16 * 1024,
        buffer: 4096,
        checkpoint_every: Duration::from_millis(20),
        ..Options::default()
    }
}

fn client() -> Client {
    Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap()
}

struct Case {
    conn: Connection,
    task_id: String,
    dir: tempfile::TempDir,
}

impl Case {
    fn new(url: &str, headers: &[crate::store::headers::StoredHeader]) -> Case {
        let mut conn = open_in_memory().unwrap();
        let queue = ensure_queue(&conn, "default").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let (task_id, _) = create_task(
            &mut conn,
            &NewTask {
                queue_id: &queue,
                url,
                display_name: &display_name_for(url),
                dest_dir: dir.path().to_str().unwrap(),
                max_connections: None,
                speed_limit_bps: None,
                idempotency_key: None,
                requested_name: None,
                checksum: None,
                headers,
                parent_id: None,
                public_only: false,
            },
        )
        .unwrap();
        Case { conn, task_id, dir }
    }

    async fn run(&mut self) -> Outcome {
        self.run_opts(&opts()).await
    }

    async fn run_opts(&mut self, opts: &Options) -> Outcome {
        // Émetteur abandonné : aucun arrêt ne sera demandé.
        let (_, stop) = watch::channel(false);
        run(
            &mut self.conn,
            &client(),
            &self.task_id,
            opts,
            stop,
            &mut |_| {},
        )
        .await
        .unwrap()
    }

    fn assert_completed(&self, outcome: &Outcome, name: &str) {
        let path = self.dir.path().join(name);
        assert_eq!(outcome, &Outcome::Completed(path.clone()));
        assert_eq!(std::fs::read(&path).unwrap(), content(SIZE));
    }
}

/// Requêtes de segments (avec `If-Range`) reçues par `server`.
fn segments(server: &Server) -> Vec<Request> {
    server
        .requests()
        .into_iter()
        .filter(|r| r.method == "GET" && r.header("if-range").is_some())
        .collect()
}

/// Site qui renvoie chaque requête vers l'un de ses deux miroirs, à tour de rôle (`next`
/// choisit le suivant) ; même fichier, `ETag` différentes.
struct Redirecting {
    site: Server,
    mirrors: [(Arc<Mutex<FileSite>>, Server); 2],
    next: Arc<AtomicUsize>,
}

fn redirecting() -> Redirecting {
    let mirrors = ["\"miroir-a\"", "\"miroir-b\""].map(|etag| {
        let site = Arc::new(Mutex::new(FileSite::new(SIZE as u64)));
        site.lock().unwrap().etag = Some(etag.into());
        let server = serve_file(Arc::clone(&site));
        (site, server)
    });
    let places = [
        mirrors[0].1.url("/eps/episode.ogg"),
        mirrors[1].1.url("/eps/episode.ogg"),
    ];
    let next = Arc::new(AtomicUsize::new(0));
    let turn = Arc::clone(&next);
    let site = serve(move |_| {
        let place = &places[turn.fetch_add(1, Ordering::SeqCst) % 2];
        reply(
            "302 Found",
            &[("Location", place.as_str()), ("Content-Length", "0")],
            b"",
        )
    });
    Redirecting {
        site,
        mirrors,
        next,
    }
}

impl Redirecting {
    /// Miroir qui a servi les segments, et nombre de segments de chacun.
    fn served(&self) -> (usize, [usize; 2]) {
        let counts = [
            segments(&self.mirrors[0].1).len(),
            segments(&self.mirrors[1].1).len(),
        ];
        assert!(
            counts.contains(&0),
            "segments partagés entre les miroirs : {counts:?}"
        );
        (usize::from(counts[0] == 0), counts)
    }
}

#[tokio::test]
async fn segments_go_to_the_address_the_preparation_reached() {
    let site = redirecting();
    let mut case = Case::new(&site.site.url("/ccdn.php?filename=episode.ogg"), &[]);
    let outcome = case.run().await;
    case.assert_completed(&outcome, "episode.ogg");
    let (_, counts) = site.served();
    assert!(counts.iter().sum::<usize>() >= 4, "{counts:?}");
    assert!(
        segments(&site.site).is_empty(),
        "aucun segment n'est passé par le site qui redirige"
    );
}

/// Une reprise repart du site : sa première requête cherche l'adresse, les autres
/// l'attendent puis y vont. Si le site l'envoie alors vers l'autre miroir, ses validateurs
/// diffèrent : pause `file_changed`, comme avant (décision du 2026-12-04).
#[tokio::test]
async fn a_resumed_task_asks_the_site_once_then_follows_the_mirror_it_reached() {
    for same_mirror in [true, false] {
        let site = redirecting();
        for (mirror, _) in &site.mirrors {
            let mut mirror = mirror.lock().unwrap();
            mirror.cut_responses = 4;
            mirror.cut_after = 20_000;
        }
        let mut case = Case::new(&site.site.url("/ccdn.php"), &[]);
        // Connexions coupées sans être rouvertes (SPEC §7.7) : la tâche attend un nouvel
        // essai, qui repart du site.
        let no_reopen = Options {
            reopens: 0,
            ..opts()
        };
        let outcome = case.run_opts(&no_reopen).await;
        assert!(matches!(outcome, Outcome::RetryLater { .. }), "{outcome:?}");
        for (_, server) in &site.mirrors {
            server.settle().await;
        }
        let (first, before) = site.served();
        let asked = site.site.requests().len();

        let chosen = if same_mirror { first } else { 1 - first };
        site.next.store(chosen, Ordering::SeqCst);
        let outcome = case.run().await;
        if same_mirror {
            assert_eq!(
                site.site.requests().len(),
                asked + 1,
                "une seule requête au site qui redirige"
            );
            case.assert_completed(&outcome, "episode.ogg");
            let (again, after) = site.served();
            assert_eq!(again, first);
            assert!(after[first] > before[first], "{before:?} {after:?}");
        } else {
            assert_eq!(outcome, Outcome::FileChanged);
        }
    }
}

/// Une adresse atteinte refusée (lien signé expiré) : la requête repart du site, et les
/// suivantes vont à la nouvelle adresse.
#[tokio::test]
async fn a_refused_address_is_asked_again_from_the_site() {
    let mirror = Arc::new(Mutex::new(FileSite::new(SIZE as u64)));
    let files = file_handler(Arc::clone(&mirror));
    // Le premier lien signé que les segments utilisent expire après deux d'entre eux (la
    // préparation peut en avoir demandé deux au site).
    let expiring: Arc<Mutex<(Option<String>, usize)>> = Arc::default();
    let seen = Arc::clone(&expiring);
    let server = serve(move |r| {
        if r.header("if-range").is_some() {
            let mut seen = seen.lock().unwrap();
            let first = seen.0.get_or_insert_with(|| r.path.clone()).clone();
            if first == r.path {
                seen.1 += 1;
                if seen.1 > 2 {
                    return reply("403 Forbidden", &[("Content-Length", "0")], b"");
                }
            }
        }
        files(r)
    });
    let base = server.url("");
    let signed = Arc::new(AtomicUsize::new(0));
    let site = serve(move |_| {
        let place = format!("{base}/signe/{}", signed.fetch_add(1, Ordering::SeqCst) + 1);
        reply(
            "302 Found",
            &[("Location", place.as_str()), ("Content-Length", "0")],
            b"",
        )
    });
    let mut case = Case::new(&site.url("/fichier.bin"), &[]);
    let outcome = case.run().await;
    let first = expiring.lock().unwrap().0.clone().unwrap();
    case.assert_completed(&outcome, first.trim_start_matches("/signe/"));
    let paths: Vec<String> = segments(&server).into_iter().map(|r| r.path).collect();
    let refused = paths.iter().filter(|p| **p == first).count();
    assert!(refused > 2, "{paths:?}");
    assert!(
        paths.iter().any(|p| *p != first),
        "nouvelle adresse demandée au site : {paths:?}"
    );
}

/// Les secrets de la tâche ne partent pas vers l'adresse atteinte sur une autre origine,
/// comme pendant une redirection (audit T7) ; le `User-Agent`, si.
#[tokio::test]
async fn secrets_stay_with_the_site_when_the_address_is_elsewhere() {
    let site = redirecting();
    let headers = [
        ("Cookie".to_owned(), Stored::Plain("session=secrete".into())),
        ("User-Agent".to_owned(), Stored::Plain("Essai/1.0".into())),
    ];
    let mut case = Case::new(&site.site.url("/ccdn.php"), &headers);
    let outcome = case.run().await;
    case.assert_completed(&outcome, "episode.ogg");
    assert!(
        site.site
            .requests()
            .iter()
            .all(|r| r.header("cookie") == Some("session=secrete")),
        "le site qui redirige reçoit le cookie"
    );
    let (mirror, _) = site.served();
    let sent = segments(&site.mirrors[mirror].1);
    assert!(!sent.is_empty());
    for r in &sent {
        assert_eq!(r.header("cookie"), None);
        assert_eq!(r.header("user-agent"), Some("Essai/1.0"));
    }
}
