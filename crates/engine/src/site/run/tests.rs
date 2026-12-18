//! Copie d'un site (SPEC §7.18 ter) sur un faux site local, par le planificateur.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use tokio::time::timeout;

use crate::net::Client;
use crate::scheduler::{AddTask, Config, DISK_RECHECK, Engine, Planning, SiteRequest};
use crate::store::site::{self as store_site, ItemState};
use crate::store::tasks::TaskState;
use crate::testing::{Request, Server, reply, serve};
use crate::transfer::Options;

const WAIT: Duration = Duration::from_secs(60);
const HTML: &str = "text/html; charset=utf-8";

fn engine(dir: &Path) -> Engine {
    Engine::start(Config {
        db_path: dir.join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            site_spacing: Duration::from_millis(5),
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap()
}

type Pages = HashMap<String, (String, Vec<u8>)>;

/// Un faux site : `{base}` vaut l'adresse du serveur (`127.0.0.1`), `{other}` la même vue
/// sous un autre nom d'hôte (`localhost`). Un chemin absent répond `404`. Chaque réponse
/// porte un `ETag` tiré de son contenu, et `If-None-Match` qui le donne reçoit `304`
/// (mise à jour, SPEC §7.18 quater).
struct Site {
    server: Server,
    table: Arc<Mutex<Pages>>,
}

fn etag_of(body: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    body.hash(&mut hasher);
    format!("\"{:x}-{:x}\"", body.len(), hasher.finish())
}

impl Site {
    fn new(pages: &[(&str, &str, &[u8])]) -> Site {
        Self::with(pages, |_| None)
    }

    fn with(
        pages: &[(&str, &str, &[u8])],
        special: impl Fn(&Request) -> Option<crate::testing::Reply> + Send + Sync + 'static,
    ) -> Site {
        let base = Arc::new(OnceLock::<String>::new());
        let table: Arc<Mutex<Pages>> = Arc::default();
        let (b, t) = (Arc::clone(&base), Arc::clone(&table));
        let server = serve(move |r| {
            if let Some(answer) = special(r) {
                return answer;
            }
            let base = b.get().cloned().unwrap_or_default();
            let other = base.replace("127.0.0.1", "localhost");
            match t.lock().unwrap().get(&r.path) {
                Some((kind, body)) => {
                    let body = if kind.starts_with("text/") {
                        String::from_utf8_lossy(body)
                            .replace("{base}", &base)
                            .replace("{other}", &other)
                            .into_bytes()
                    } else {
                        body.clone()
                    };
                    let etag = etag_of(&body);
                    if r.header("If-None-Match") == Some(etag.as_str()) {
                        return reply("304 Not Modified", &[("ETag", &etag)], b"");
                    }
                    reply(
                        "200 OK",
                        &[
                            ("Content-Type", kind.as_str()),
                            ("Content-Length", &body.len().to_string()),
                            ("ETag", &etag),
                        ],
                        &body,
                    )
                }
                None => reply("404 Not Found", &[("Content-Length", "0")], b""),
            }
        });
        base.set(server.base.clone()).unwrap();
        for (path, kind, body) in pages {
            table
                .lock()
                .unwrap()
                .insert((*path).to_owned(), ((*kind).to_owned(), body.to_vec()));
        }
        Site { server, table }
    }

    /// Change (ou retire, sans contenu) une page du site.
    fn set(&self, path: &str, page: Option<(&str, &[u8])>) {
        let mut table = self.table.lock().unwrap();
        match page {
            Some((kind, body)) => {
                table.insert(path.to_owned(), (kind.to_owned(), body.to_vec()));
            }
            None => {
                table.remove(path);
            }
        }
    }

    /// Ajoute du texte à la fin d'une page.
    fn append(&self, path: &str, extra: &[u8]) {
        let mut table = self.table.lock().unwrap();
        table.get_mut(path).expect(path).1.extend_from_slice(extra);
    }

    /// En-têtes `If-None-Match` des requêtes faites pour `path`.
    fn conditions(&self, path: &str) -> Vec<Option<String>> {
        self.server
            .requests()
            .iter()
            .filter(|r| r.path == path)
            .map(|r| r.header("If-None-Match").map(str::to_owned))
            .collect()
    }

    fn url(&self, path: &str) -> String {
        self.server.url(path)
    }

    /// Dossier de l'hôte du site dans la copie (`127.0.0.1+port`), et celui de l'autre nom.
    fn hosts(&self) -> (String, String) {
        let url = reqwest::Url::parse(&self.server.base).unwrap();
        let port = url.port().unwrap();
        (format!("127.0.0.1+{port}"), format!("localhost+{port}"))
    }

    fn asked(&self, path: &str) -> usize {
        self.server
            .requests()
            .iter()
            .filter(|r| r.path == path)
            .count()
    }
}

fn request(site: &Site, depth: u8, files: &[&str]) -> SiteRequest {
    SiteRequest {
        page_url: site.url("/"),
        depth: Some(depth),
        files: files.iter().map(|f| site.url(f)).collect(),
        ..SiteRequest::default()
    }
}

async fn add(engine: &Engine, dest: &Path, site: SiteRequest) -> String {
    engine
        .add(AddTask {
            site: Some(site),
            dest_dir: Some(dest.to_string_lossy().into_owned()),
            ..AddTask::default()
        })
        .await
        .unwrap()
}

/// Attend un état terminal (ou celui donné) de la tâche.
async fn wait(engine: &Engine, id: &str, states: &[TaskState]) -> crate::store::tasks::TaskRow {
    timeout(WAIT, async {
        loop {
            let task = engine.get(id).await.unwrap();
            if states.contains(&task.state) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("copie trop longue")
}

async fn finished(engine: &Engine, id: &str) -> crate::store::tasks::TaskRow {
    wait(engine, id, &[TaskState::Completed, TaskState::Failed]).await
}

fn read(path: &Path) -> String {
    String::from_utf8(std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
        .unwrap()
}

/// Valeurs des attributs `href`, `src` et `srcset` (adresses seules) d'une page copiée.
fn attribute_links(html: &str) -> Vec<String> {
    let mut out = Vec::new();
    for key in [" href=\"", " src=\"", " srcset=\""] {
        let mut rest = html;
        while let Some(at) = rest.find(key) {
            rest = &rest[at + key.len()..];
            let end = rest.find('"').unwrap_or(rest.len());
            let value = &rest[..end];
            if key == " srcset=\"" {
                out.extend(
                    value
                        .split(',')
                        .filter_map(|c| c.split_whitespace().next())
                        .map(str::to_owned),
                );
            } else {
                out.push(value.to_owned());
            }
        }
    }
    out
}

/// Les liens locaux des pages et styles copiés : chacun mène à un fichier de la copie, et
/// il ne reste aucun fichier provisoire.
fn assert_local_links_lead_somewhere(root: &Path) {
    let mut checked = 0;
    for path in walk(root) {
        let name = path.to_string_lossy().to_string();
        assert!(
            !name.ends_with(".part") && !name.ends_with(".rewrite"),
            "fichier provisoire resté : {name}"
        );
        let bytes = std::fs::read(&path).unwrap();
        let urls: Vec<String> = if name.ends_with(".css") {
            super::css::refs(&bytes)
                .into_iter()
                .map(|r| r.url)
                .collect()
        } else if name.ends_with(".html") {
            attribute_links(&String::from_utf8_lossy(&bytes))
        } else {
            continue;
        };
        let base = reqwest::Url::from_file_path(&path).unwrap();
        for url in urls {
            if url.contains("://") || url.starts_with('#') || url.starts_with("mailto:") {
                continue;
            }
            let target = base.join(&url).unwrap();
            let file = target.to_file_path().unwrap();
            assert!(file.is_file(), "{name} : lien local sans fichier : {url}");
            checked += 1;
        }
    }
    assert!(checked > 0, "aucun lien local vérifié");
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nimage";

fn full_site() -> Site {
    let index = br#"<!doctype html><html><head><title>Accueil</title>
<link rel="stylesheet" href="/style.css" integrity="sha384-x">
<script src="app.js"></script></head><body>
<a href="a.html#haut">A</a> <a href="/b/">B</a> <a href="/private/p.html">prive</a>
<img src="/img/logo.png" srcset="/img/logo.png 1x, /img/absent.png 2x">
<img src="{other}/cdn/pic.png">
<a href="/files/doc.pdf">pdf</a> <a href="/files/autre.zip">zip</a>
<a href="{other}/page.html">ailleurs</a> <a href="mailto:x@y">m</a>
</body></html>"#;
    Site::new(&[
        ("/", HTML, index),
        (
            "/a.html",
            HTML,
            br#"<html><head></head><body><a href="/">accueil</a> <a href="/loin.html">loin</a></body></html>"#,
        ),
        (
            "/b/",
            HTML,
            br#"<html><body><img src="../img/logo.png"><a href="/a.html">a</a></body></html>"#,
        ),
        ("/loin.html", HTML, b"<html>niveau 2</html>"),
        ("/private/p.html", HTML, b"<html>interdit</html>"),
        (
            "/style.css",
            "text/css",
            br#"@import "more.css"; body { background: url(img/bg.png) } @font-face { src: url("/fonts/f.woff2") }"#,
        ),
        ("/more.css", "text/css", b"p { color: red }"),
        ("/app.js", "application/javascript", b"console.log('x')"),
        ("/img/logo.png", "image/png", PNG),
        ("/img/bg.png", "image/png", PNG),
        ("/fonts/f.woff2", "font/woff2", b"wOF2"),
        ("/cdn/pic.png", "image/png", PNG),
        ("/files/doc.pdf", "application/pdf", b"%PDF-1.7 document"),
        ("/files/autre.zip", "application/zip", b"PK"),
        ("/robots.txt", "text/plain", b"User-agent: *\nDisallow: /private/\n"),
    ])
}

/// Un projet de fichiers seuls (SPEC §7.18 quater) : les pages lues sans être gardées, les
/// fichiers retenus par ses filtres à plat dans le dossier, les autres ignorés.
#[tokio::test]
async fn a_files_only_copy_takes_the_files_of_its_filters_and_nothing_else() {
    let site = full_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(
        &engine,
        dir.path(),
        SiteRequest {
            files_only: true,
            filters: Some(store_site::Filters {
                extensions: vec!["PDF".into()],
                ..store_site::Filters::default()
            }),
            ..request(&site, 1, &[])
        },
    )
    .await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let (main, _) = site.hosts();
    let root = dir.path().join(&main);
    assert_eq!(
        std::fs::read(root.join("doc.pdf")).unwrap(),
        b"%PDF-1.7 document"
    );
    let mut left: Vec<String> = std::fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(
        left,
        ["doc.pdf"],
        "ni page, ni ressource, ni dossier provisoire"
    );
    assert_eq!(site.asked("/img/logo.png"), 0);
    assert_eq!(site.asked("/style.css"), 0);
    assert_eq!(site.asked("/files/autre.zip"), 0);
    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    let zip = store_site::items(&conn, &id)
        .unwrap()
        .into_iter()
        .find(|i| i.url.ends_with("autre.zip"))
        .unwrap();
    assert_eq!(zip.state, ItemState::Ignored);
    assert_eq!(zip.error.as_deref(), Some(store_site::reason::FILTERED));
    let counts = store_site::counts(&conn, &id).unwrap();
    assert_eq!((counts.pages, counts.resources, counts.files), (3, 0, 1));
    assert!(counts.files_only);
    // Aucune page gardée : pas de page de départ à ouvrir.
    assert_eq!(store_site::load_job(&conn, &id).unwrap().start_path, None);
    crate::testing::stop(&engine).await;
}

/// Analyse antivirus (SPEC §7.26) : les fichiers cochés d'une copie, chacun à sa fin, pas
/// ses pages ni la copie elle-même ; un verdict suspect est gardé avec l'élément et annoncé
/// sans nouvelle révision (les clients ne voient pas ces tâches).
#[tokio::test]
async fn checked_files_are_scanned_but_not_the_pages() {
    use crate::scheduler::{Event, Include};
    let site = full_site();
    site.set(
        "/files/doc.pdf",
        Some(("application/pdf", b"%PDF-1.7 EVIL")),
    );
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let log = dir.path().join("analyses.txt");
    let log_text = log.to_str().unwrap().to_owned();
    let (program, args) = if cfg!(windows) {
        (
            r"C:\Windows\System32\cmd.exe".to_owned(),
            vec![
                "/c".to_owned(),
                format!("echo x>>{log_text}& findstr /c:EVIL {{chemin}} >nul && exit 1 || exit 0"),
            ],
        )
    } else {
        (
            "/bin/sh".to_owned(),
            vec![
                "-c".to_owned(),
                format!(r#"echo x >> "{log_text}"; grep -q EVIL "$1" && exit 1; exit 0"#),
                "sh".to_owned(),
                "{chemin}".to_owned(),
            ],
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
    let mut events = engine.subscribe();
    let id = add(
        &engine,
        dir.path(),
        request(&site, 1, &["/files/doc.pdf", "/files/autre.zip"]),
    )
    .await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    assert!(task.scan.is_none(), "la copie elle-même n'est pas analysée");
    assert_eq!(
        read(&log).lines().count(),
        2,
        "deux fichiers cochés, aucune page"
    );
    let details = engine
        .details(
            &id,
            Include {
                items: true,
                ..Include::default()
            },
        )
        .await
        .unwrap();
    let site_details = details.site.unwrap();
    let verdict = |end: &str| {
        let item = site_details
            .items
            .as_ref()
            .unwrap()
            .iter()
            .find(|i| i.url.ends_with(end))
            .unwrap();
        site_details
            .scans
            .get(item.child_id.as_deref().unwrap())
            .map(|v| v.state.clone())
    };
    assert_eq!(verdict("doc.pdf").as_deref(), Some("suspect"));
    assert_eq!(verdict("autre.zip").as_deref(), Some("clean"));
    // Le fichier suspect reste à sa place dans la copie.
    let (main, _) = site.hosts();
    assert!(
        dir.path()
            .join(&main)
            .join(&main)
            .join("files/doc.pdf")
            .is_file()
    );
    // Annoncé pour les notifications, sans révision nouvelle pour les clients.
    let mut internal = None;
    while let Ok(event) = events.try_recv() {
        if let Event::Scanned {
            scan: Some(scan),
            internal: true,
            ..
        } = event
            && scan.state == "suspect"
        {
            internal = Some(scan);
        }
    }
    assert!(internal.is_some(), "verdict suspect annoncé");
    crate::testing::stop(&engine).await;
}

/// Un filtre de taille : la taille lue avant le téléchargement ; hors des bornes, le
/// fichier est ignoré.
#[tokio::test]
async fn a_size_filter_reads_the_size_before_downloading() {
    let site = full_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(
        &engine,
        dir.path(),
        SiteRequest {
            filters: Some(store_site::Filters {
                min_size: Some(10),
                ..store_site::Filters::default()
            }),
            ..request(&site, 1, &[])
        },
    )
    .await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let (main, _) = site.hosts();
    let root = dir.path().join(&main);
    assert!(root.join(&main).join("files/doc.pdf").is_file());
    assert!(!root.join(&main).join("files/autre.zip").exists());
    let index = read(&root.join(&main).join("index.html"));
    assert!(index.contains(r#"<a href="files/doc.pdf">"#), "{index}");
    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    let zip = store_site::items(&conn, &id)
        .unwrap()
        .into_iter()
        .find(|i| i.url.ends_with("autre.zip"))
        .unwrap();
    assert_eq!(
        (zip.state, zip.error.as_deref()),
        (ItemState::Ignored, Some(store_site::reason::FILTERED))
    );
    crate::testing::stop(&engine).await;
}

/// Mise à jour sur place (SPEC §7.18 quater) : pages relues, ressource inchangée gardée par
/// `304`, ressource et fichier changés remplacés, ressource disparue gardée et toujours
/// liée en local ; une nouvelle page copiée.
#[tokio::test]
async fn an_update_keeps_what_did_not_change_and_replaces_the_rest() {
    let site = full_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(&engine, dir.path(), request(&site, 1, &["/files/doc.pdf"])).await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let (main, _) = site.hosts();
    let root = dir.path().join(&main).join(&main);

    site.set(
        "/a.html",
        Some((
            HTML,
            br#"<html><body><a href="/">accueil</a> <a href="/neuf.html">neuf</a> nouvelle</body></html>"#,
        )),
    );
    site.set("/neuf.html", Some((HTML, b"<html>neuve</html>")));
    site.append("/", br#"<a href="/neuf.html">neuf</a>"#);
    site.set("/img/bg.png", Some(("image/png", b"\x89PNG autre fond")));
    site.set("/fonts/f.woff2", None);
    site.set(
        "/files/doc.pdf",
        Some(("application/pdf", b"%PDF-1.7 document, seconde version")),
    );
    // Un brut laissé par un arrêt (entre l'enregistrement d'un élément et l'effacement de
    // son brut) : effacé avant la fin de la mise à jour.
    std::fs::write(root.join("img/logo.png.part"), b"brut").unwrap();
    engine.update_site(&id).await.unwrap();
    // En cours : une seconde mise à jour est refusée.
    assert!(engine.update_site(&id).await.is_err());
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    assert_eq!(
        task.file_name.as_deref(),
        Some(main.as_str()),
        "même dossier"
    );

    assert!(read(&root.join("a.html")).contains("nouvelle"));
    assert!(read(&root.join("neuf.html")).contains("neuve"));
    assert_eq!(
        std::fs::read(root.join("img/bg.png")).unwrap(),
        b"\x89PNG autre fond"
    );
    assert_eq!(
        std::fs::read(root.join("files/doc.pdf")).unwrap(),
        b"%PDF-1.7 document, seconde version"
    );
    // Disparue du site : gardée, et le style la lie toujours en local.
    assert_eq!(std::fs::read(root.join("fonts/f.woff2")).unwrap(), b"wOF2");
    assert!(read(&root.join("style.css")).contains(r#"url("fonts/f.woff2")"#));
    // Inchangée : redemandée sous condition, gardée.
    let asked = site.conditions("/img/logo.png");
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked[0].is_none() && asked[1].is_some(), "{asked:?}");
    assert_eq!(std::fs::read(root.join("img/logo.png")).unwrap(), PNG);
    assert!(!root.join("img/logo.png.part").exists());
    // Le fichier non coché reste en ligne à la mise à jour aussi.
    assert!(!root.join("files/autre.zip").exists());
    assert_eq!(site.asked("/files/autre.zip"), 0);
    assert!(!dir.path().join(&main).join(".auro-maj").exists());
    assert_local_links_lead_somewhere(&dir.path().join(&main));

    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    let counts = store_site::counts(&conn, &id).unwrap();
    // logo.png, pic.png (autre hôte) et app.js : inchangés.
    assert_eq!(counts.unchanged, 3, "{counts:?}");
    assert_eq!(counts.files, 1, "{counts:?}");
    assert_eq!(
        counts.failed, 2,
        "absent.png et la police disparue : {counts:?}"
    );
    let job = store_site::load_job(&conn, &id).unwrap();
    assert_eq!(job.run, 2);
    crate::testing::stop(&engine).await;
}

#[tokio::test]
async fn a_site_is_copied_with_its_resources_and_its_links_rewritten() {
    let site = full_site();
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("copies");
    std::fs::create_dir(&dest).unwrap();
    let engine = engine(dir.path());
    let id = add(&engine, &dest, request(&site, 1, &["/files/doc.pdf"])).await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let (main, other) = site.hosts();
    let root = dest.join(task.file_name.as_deref().unwrap());
    assert_eq!(task.file_name.as_deref(), Some(main.as_str()));

    let index = read(&root.join(&main).join("index.html"));
    assert!(index.contains(r#"<a href="a.html#haut">"#), "{index}");
    assert!(index.contains(r#"<a href="b/index.html">"#), "{index}");
    assert!(
        index.contains(r#"<link rel="stylesheet" href="style.css" >"#),
        "{index}"
    );
    assert!(index.contains(r#"<script src="app.js">"#), "{index}");
    assert!(
        index.contains(&format!(
            r#"srcset="img/logo.png 1x, {} 2x""#,
            site.url("/img/absent.png")
        )),
        "{index}"
    );
    assert!(
        index.contains(&format!(r#"<img src="../{other}/cdn/pic.png">"#)),
        "{index}"
    );
    assert!(index.contains(r#"<a href="files/doc.pdf">"#), "{index}");
    assert!(index.contains(&format!(
        r#"<a href="{}">zip"#,
        site.url("/files/autre.zip")
    )));
    assert!(index.contains(&format!(
        r#"<a href="{}">prive"#,
        site.url("/private/p.html")
    )));
    let other_page = site.url("/page.html").replace("127.0.0.1", "localhost");
    assert!(
        index.contains(&format!(r#"<a href="{other_page}">ailleurs"#)),
        "{index}"
    );
    assert!(index.contains(r#"<a href="mailto:x@y">"#));

    let a = read(&root.join(&main).join("a.html"));
    assert!(a.contains(r#"<head><meta charset="utf-8"></head>"#), "{a}");
    assert!(a.contains(r#"<a href="index.html">"#), "{a}");
    assert!(
        a.contains(&format!(r#"<a href="{}">loin"#, site.url("/loin.html"))),
        "{a}"
    );
    let b = read(&root.join(&main).join("b").join("index.html"));
    assert!(b.contains(r#"<img src="../img/logo.png">"#), "{b}");
    assert!(b.contains(r#"<a href="../a.html">"#), "{b}");
    let css = read(&root.join(&main).join("style.css"));
    assert_eq!(
        css,
        r#"@import "more.css"; body { background: url("img/bg.png") } @font-face { src: url("fonts/f.woff2") }"#
    );
    assert_eq!(
        std::fs::read(root.join(&main).join("img/bg.png")).unwrap(),
        PNG
    );
    assert_eq!(
        std::fs::read(root.join(&other).join("cdn/pic.png")).unwrap(),
        PNG
    );
    assert_eq!(
        std::fs::read(root.join(&main).join("files/doc.pdf")).unwrap(),
        b"%PDF-1.7 document"
    );
    assert!(!root.join(&main).join("files/autre.zip").exists());
    assert!(!root.join(&main).join("loin.html").exists());
    assert_local_links_lead_somewhere(&root);
    // robots.txt respecté, page au-delà de la profondeur jamais lue, fichier non coché
    // jamais téléchargé.
    assert_eq!(site.asked("/private/p.html"), 0);
    assert_eq!(site.asked("/loin.html"), 0);
    assert_eq!(site.asked("/files/autre.zip"), 0);
    assert_eq!(site.asked("/img/logo.png"), 1);

    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    let job = store_site::load_job(&conn, &id).unwrap();
    assert_eq!(job.stop.as_deref(), Some("finished"));
    assert_eq!(
        job.start_path.as_deref(),
        Some(format!("{main}/index.html").as_str())
    );
    let counts = store_site::counts(&conn, &id).unwrap();
    assert_eq!((counts.pages, counts.files, counts.failed), (3, 1, 1));
    // Les liens laissés en ligne par choix, chacun avec sa raison, à part des échecs
    // techniques (décision de l'utilisateur du 2026-11-27).
    let mut ignored: Vec<(String, String)> = store_site::items(&conn, &id)
        .unwrap()
        .into_iter()
        .filter(|i| i.state == ItemState::Ignored)
        .map(|i| (i.url, i.error.unwrap_or_default()))
        .collect();
    ignored.sort();
    let mut expected = vec![
        (site.url("/files/autre.zip"), "NOT_TICKED".to_owned()),
        (site.url("/loin.html"), "DEPTH".to_owned()),
        (site.url("/private/p.html"), "ROBOTS".to_owned()),
        (other_page.clone(), "OFFSITE".to_owned()),
    ];
    expected.sort();
    assert_eq!(ignored, expected);
    assert_eq!(counts.ignored, 4);
    let history = engine
        .history(crate::store::history::HistoryFilter::default())
        .await
        .unwrap();
    assert_eq!(history.len(), 1);
    assert_eq!(
        history[0].final_path.as_deref(),
        Some(root.to_str().unwrap())
    );
    crate::testing::stop(&engine).await;
}

#[tokio::test]
async fn a_second_copy_goes_to_a_new_folder() {
    let site = Site::new(&[("/", HTML, b"<html>x</html>")]);
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let first = add(&engine, dir.path(), request(&site, 1, &[])).await;
    let first = finished(&engine, &first).await;
    let second = add(&engine, dir.path(), request(&site, 1, &[])).await;
    let second = finished(&engine, &second).await;
    let (main, _) = site.hosts();
    assert_eq!(first.file_name.as_deref(), Some(main.as_str()));
    assert_eq!(second.file_name, Some(format!("{main} (1)")));
    assert!(
        dir.path()
            .join(format!("{main} (1)"))
            .join(&main)
            .join("index.html")
            .is_file()
    );
    crate::testing::stop(&engine).await;
}

#[tokio::test]
async fn the_page_limit_stops_reading_pages_but_keeps_their_resources() {
    let mut pages: Vec<(String, String)> = vec![(
        "/".into(),
        (1..=6)
            .map(|i| format!(r#"<a href="/p{i}.html">{i}</a>"#))
            .collect::<String>(),
    )];
    for i in 1..=6 {
        pages.push((format!("/p{i}.html"), format!(r#"<img src="/i{i}.png">"#)));
        pages.push((format!("/i{i}.png"), "png".into()));
    }
    let table: Vec<(&str, &str, &[u8])> = pages
        .iter()
        .map(|(p, b)| {
            let kind = if p.ends_with(".png") {
                "image/png"
            } else {
                HTML
            };
            (p.as_str(), kind, b.as_bytes())
        })
        .collect();
    let site = Site::new(&table);
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(
        &engine,
        dir.path(),
        SiteRequest {
            max_pages: Some(3),
            ..request(&site, 1, &[])
        },
    )
    .await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    assert_eq!(
        store_site::load_job(&conn, &id).unwrap().stop.as_deref(),
        Some("maxPages")
    );
    let items = store_site::items(&conn, &id).unwrap();
    let read_pages: Vec<_> = items
        .iter()
        .filter(|i| i.kind == store_site::ItemKind::Page && i.state == ItemState::Done)
        .collect();
    assert_eq!(read_pages.len(), 3);
    // Chaque page lue a son image.
    let images = items
        .iter()
        .filter(|i| i.kind == store_site::ItemKind::Resource && i.state == ItemState::Done)
        .count();
    assert_eq!(images, 2);
    let pages_asked = (1..=6)
        .filter(|i| site.asked(&format!("/p{i}.html")) > 0)
        .count();
    assert_eq!(pages_asked, 2);
    crate::testing::stop(&engine).await;
}

#[tokio::test]
async fn dead_links_and_oversized_resources_stay_online() {
    let html =
        br#"<html><img src="/mort.png"><img src="/enorme.png"><a href="/x.html">x</a></html>"#;
    let site = Site::with(&[("/", HTML, html), ("/x.html", HTML, b"<p>")], |r| {
        (r.path == "/enorme.png").then(|| {
            reply(
                "200 OK",
                &[
                    ("Content-Type", "image/png"),
                    ("Content-Length", "62914560"),
                ],
                b"",
            )
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(&engine, dir.path(), request(&site, 1, &[])).await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let (main, _) = site.hosts();
    let root = dir.path().join(&main);
    let index = read(&root.join(&main).join("index.html"));
    assert!(
        index.contains(&format!(r#"<img src="{}">"#, site.url("/mort.png"))),
        "{index}"
    );
    assert!(
        index.contains(&format!(r#"<img src="{}">"#, site.url("/enorme.png"))),
        "{index}"
    );
    assert!(index.contains(r#"<a href="x.html">"#), "{index}");
    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    let errors: Vec<_> = store_site::items(&conn, &id)
        .unwrap()
        .into_iter()
        .filter_map(|i| i.error)
        .collect();
    assert_eq!(errors, ["HTTP_STATUS", "TOO_BIG"]);
    assert!(!root.join(&main).join("enorme.png.part").exists());
    crate::testing::stop(&engine).await;
}

/// Une page sans type annoncé (serveur de fichiers) : du HTML si elle commence par une
/// balise, sinon son lien reste en ligne (essai réel du 2026-11-26 sur deb.debian.org).
#[tokio::test]
async fn a_page_without_a_type_is_html_only_if_it_starts_with_a_tag() {
    let html =
        br#"<html><a href="/LISEZMOI">l</a> <a href="/notes">n</a> <a href="/vide">v</a></html>"#;
    let site = Site::with(&[("/", HTML, html)], |r| {
        let body: &[u8] = match r.path.as_str() {
            "/LISEZMOI" => b"Texte brut, sans balise.\n<p> plus loin",
            "/notes" => b"\xEF\xBB\xBF\n  <!doctype html><p>notes</p>",
            "/vide" => b"  \n ",
            _ => return None,
        };
        Some(reply(
            "200 OK",
            &[("Content-Length", &body.len().to_string())],
            body,
        ))
    });
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(&engine, dir.path(), request(&site, 1, &[])).await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let (main, _) = site.hosts();
    let root = dir.path().join(&main);
    let index = read(&root.join(&main).join("index.html"));
    assert!(
        index.contains(&format!(r#"<a href="{}">"#, site.url("/LISEZMOI"))),
        "{index}"
    );
    assert!(index.contains(r#"<a href="notes.html">"#), "{index}");
    assert!(
        index.contains(&format!(r#"<a href="{}">"#, site.url("/vide"))),
        "{index}"
    );
    assert!(read(&root.join(&main).join("notes.html")).contains("<p>notes</p>"));
    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    let errors: Vec<_> = store_site::items(&conn, &id)
        .unwrap()
        .into_iter()
        .filter_map(|i| i.error)
        .collect();
    assert_eq!(errors, ["NOT_HTML", "NOT_HTML"]);
    // Laissés en ligne, pas en échec.
    let counts = store_site::counts(&conn, &id).unwrap();
    assert_eq!((counts.pages, counts.failed, counts.ignored), (2, 0, 2));
    assert!(!root.join(&main).join("LISEZMOI.html").exists());
    crate::testing::stop(&engine).await;
}

#[test]
fn the_start_of_a_page_without_a_type_is_recognised() {
    use super::looks_like_html;
    assert_eq!(looks_like_html(b""), None);
    assert_eq!(looks_like_html(b"  \r\n"), None);
    assert_eq!(looks_like_html(b" <html>"), Some(true));
    assert_eq!(looks_like_html(b"\xEF\xBB\xBF<!DOCTYPE html>"), Some(true));
    assert_eq!(looks_like_html(b"\xFF\xFE<\x00"), Some(true));
    assert_eq!(looks_like_html(b"What's in /debian/doc?"), Some(false));
    assert_eq!(looks_like_html(b"\xEF\xBB\xBFtexte"), Some(false));
}

#[tokio::test]
async fn a_start_page_that_is_not_html_fails_the_copy() {
    let site = Site::new(&[("/", "application/zip", b"PK")]);
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(&engine, dir.path(), request(&site, 1, &[])).await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Failed);
    assert_eq!(task.error_code.as_deref(), Some("SITE_NOT_HTML"));
    crate::testing::stop(&engine).await;
}

#[tokio::test]
async fn bad_requests_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let base = SiteRequest {
        page_url: "https://exemple.org/".into(),
        ..SiteRequest::default()
    };
    for bad in [
        SiteRequest {
            depth: Some(0),
            ..base.clone()
        },
        SiteRequest {
            depth: Some(6),
            ..base.clone()
        },
        SiteRequest {
            max_pages: Some(2001),
            ..base.clone()
        },
        SiteRequest {
            max_bytes: Some(1000),
            ..base.clone()
        },
        SiteRequest {
            max_bytes: Some(21 << 30),
            ..base.clone()
        },
        SiteRequest {
            exclude: Some("(".into()),
            ..base.clone()
        },
        SiteRequest {
            files: vec!["ftp://exemple.org/a".into()],
            ..base.clone()
        },
        SiteRequest {
            page_url: "file:///etc/passwd".into(),
            ..base.clone()
        },
    ] {
        let refused = engine
            .add(AddTask {
                site: Some(bad.clone()),
                dest_dir: Some(dir.path().to_string_lossy().into_owned()),
                ..AddTask::default()
            })
            .await;
        assert!(refused.is_err(), "accepté : {bad:?}");
    }
    let with_name = engine
        .add(AddTask {
            site: Some(base),
            file_name: Some("x".into()),
            ..AddTask::default()
        })
        .await;
    assert!(with_name.is_err());
    crate::testing::stop(&engine).await;
}

#[tokio::test]
async fn a_paused_copy_resumes_where_it_was() {
    let mut body = String::new();
    for i in 0..20 {
        body.push_str(&format!(r#"<img src="/i{i}.png">"#));
    }
    let mut table: Vec<(String, String, Vec<u8>)> =
        vec![("/".into(), HTML.into(), body.into_bytes())];
    for i in 0..20 {
        table.push((
            format!("/i{i}.png"),
            "image/png".into(),
            format!("image {i}").into_bytes(),
        ));
    }
    let rows: Vec<(&str, &str, &[u8])> = table
        .iter()
        .map(|(p, k, b)| (p.as_str(), k.as_str(), b.as_slice()))
        .collect();
    let site = Site::with(&rows, |r| {
        if r.path.ends_with(".png") {
            std::thread::sleep(Duration::from_millis(40));
        }
        None
    });
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(&engine, dir.path(), request(&site, 1, &[])).await;
    // Quelques images copiées, puis la pause.
    timeout(WAIT, async {
        loop {
            let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
            if store_site::counts(&conn, &id).unwrap().resources >= 3 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    engine.pause(&id).await.unwrap();
    wait(&engine, &id, &[TaskState::Paused]).await;
    let asked_before: usize = (0..20).map(|i| site.asked(&format!("/i{i}.png"))).sum();
    assert!(asked_before < 20, "tout était lu avant la pause");
    engine.resume(&id).await.unwrap();
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let (main, _) = site.hosts();
    let root = dir.path().join(&main).join(&main);
    for i in 0..20 {
        assert_eq!(
            std::fs::read(root.join(format!("i{i}.png"))).unwrap(),
            format!("image {i}").into_bytes()
        );
    }
    assert_eq!(site.asked("/"), 1, "la page lue n'est pas relue");
    assert_local_links_lead_somewhere(&dir.path().join(&main));
    crate::testing::stop(&engine).await;
}

/// Une pause pendant l'étape finale d'une lecture (vidage, nom final), puis la reprise
/// aussitôt : la pause attend cette étape. Sinon, elle renommait le `.part` que la reprise
/// récrivait, et la copie finissait en échec, « No such file or directory » (CI du
/// 2026-12-18, `a_paused_copy_resumes_where_it_was`).
#[tokio::test]
async fn a_pause_waits_for_the_last_step_of_its_reads() {
    let mut body = String::new();
    for i in 0..6 {
        body.push_str(&format!(r#"<img src="/i{i}.png">"#));
    }
    let mut table: Vec<(String, String, Vec<u8>)> =
        vec![("/".into(), HTML.into(), body.into_bytes())];
    for i in 0..6 {
        table.push((
            format!("/i{i}.png"),
            "image/png".into(),
            format!("image {i}").into_bytes(),
        ));
    }
    let rows: Vec<(&str, &str, &[u8])> = table
        .iter()
        .map(|(p, k, b)| (p.as_str(), k.as_str(), b.as_slice()))
        .collect();
    let site = Site::with(&rows, |_| None);
    let port = reqwest::Url::parse(&site.url("/")).unwrap().port().unwrap();
    super::SLOW_FINISH
        .lock()
        .unwrap()
        .push((port, Duration::from_millis(400)));
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(&engine, dir.path(), request(&site, 1, &[])).await;
    // Une image lue : son étape finale dure 400 ms ; la pause tombe dedans.
    timeout(WAIT, async {
        while (0..6).all(|i| site.asked(&format!("/i{i}.png")) == 0) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    engine.pause(&id).await.unwrap();
    wait(&engine, &id, &[TaskState::Paused]).await;
    engine.resume(&id).await.unwrap();
    let task = finished(&engine, &id).await;
    super::SLOW_FINISH
        .lock()
        .unwrap()
        .retain(|(p, _)| *p != port);
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let (main, _) = site.hosts();
    let root = dir.path().join(&main).join(&main);
    for i in 0..6 {
        assert_eq!(
            std::fs::read(root.join(format!("i{i}.png"))).unwrap(),
            format!("image {i}").into_bytes()
        );
    }
    crate::testing::stop(&engine).await;
}

#[tokio::test]
async fn removing_a_copy_deletes_only_what_it_wrote() {
    let site = full_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(&engine, dir.path(), request(&site, 1, &["/files/doc.pdf"])).await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed);
    let root: PathBuf = dir.path().join(task.file_name.as_deref().unwrap());
    let (main, _) = site.hosts();
    let mine = root.join(&main).join("img").join("mien.txt");
    std::fs::write(&mine, b"a moi").unwrap();
    engine.remove(&id, true).await.unwrap();
    assert!(mine.is_file(), "un fichier de l'utilisateur a été effacé");
    assert!(!root.join(&main).join("index.html").exists());
    assert!(!root.join(&main).join("files").exists());
    assert!(!root.join(&main).join("img").join("logo.png").exists());
    // Il ne reste que le chemin du fichier gardé.
    let mut left = Vec::new();
    for entry in walk(&root) {
        left.push(entry.strip_prefix(&root).unwrap().to_path_buf());
    }
    assert_eq!(left, [Path::new(&main).join("img").join("mien.txt")]);
    crate::testing::stop(&engine).await;
}

#[tokio::test]
async fn a_restarted_copy_starts_again_from_an_empty_folder() {
    let site = full_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    let id = add(&engine, dir.path(), request(&site, 1, &["/files/doc.pdf"])).await;
    let first = finished(&engine, &id).await;
    assert_eq!(first.state, TaskState::Completed);
    engine.restart(&id, false).await.unwrap();
    let again = finished(&engine, &id).await;
    assert_eq!(
        again.state,
        TaskState::Completed,
        "{:?}",
        again.error_detail
    );
    assert_eq!(again.file_name, first.file_name);
    assert_eq!(site.asked("/"), 2);
    let root = dir.path().join(again.file_name.as_deref().unwrap());
    assert_local_links_lead_somewhere(&root);
    crate::testing::stop(&engine).await;
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out.sort();
    out
}

/// Garde du réseau local (audit G1, décision du 2026-12-01) : une page de départ publique
/// (simulée : `site_start_public`) qui cite une ressource ou un fichier coché sur une
/// adresse locale d'un autre hôte (`localhost`) ne fait envoyer aucune requête vers eux ;
/// ils restent en ligne, en échec `ADDRESS_FORBIDDEN`. Ceux de son propre hôte se copient.
#[tokio::test]
async fn a_public_page_never_makes_the_engine_read_the_local_network() {
    let site = Site::new(&[
        (
            "/",
            HTML,
            br#"<html><body><img src="/img/ici.png"><img src="{other}/box/reboot.png">
<a href="{other}/box/config.zip">c</a></body></html>"#,
        ),
        ("/img/ici.png", "image/png", PNG),
        ("/box/reboot.png", "image/png", PNG),
        ("/box/config.zip", "application/zip", b"PK"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start(Config {
        db_path: dir.path().join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            site_spacing: Duration::from_millis(5),
            site_start_public: true,
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap();
    let other_file = site
        .url("/box/config.zip")
        .replace("127.0.0.1", "localhost");
    let id = add(
        &engine,
        dir.path(),
        SiteRequest {
            files: vec![other_file],
            ..request(&site, 1, &[])
        },
    )
    .await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    assert_eq!(site.asked("/box/reboot.png"), 0);
    assert_eq!(site.asked("/box/config.zip"), 0);
    assert_eq!(site.asked("/img/ici.png"), 1);
    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    let refused: Vec<_> = store_site::items(&conn, &id)
        .unwrap()
        .into_iter()
        .filter(|i| i.url.contains("/box/"))
        .map(|i| (i.state, i.error))
        .collect();
    assert_eq!(
        refused,
        vec![(ItemState::Failed, Some("ADDRESS_FORBIDDEN".to_owned())); 2]
    );
    let (main, _) = site.hosts();
    let index = read(&dir.path().join(&main).join(&main).join("index.html"));
    assert!(index.contains(r#"src="img/ici.png""#), "{index}");
    assert!(
        index.contains("http://localhost:"),
        "lien resté en ligne : {index}"
    );
    crate::testing::stop(&engine).await;
}

/// Un faux site dont `/prive/` demande les identifiants (Digest, `moi` et `secret`) ; il
/// note chaque requête qui en portait.
fn protected_site() -> (Site, Arc<Mutex<Vec<String>>>) {
    let with_auth: Arc<Mutex<Vec<String>>> = Arc::default();
    let seen = Arc::clone(&with_auth);
    let site = Site::with(
        &[
            (
                "/",
                HTML,
                br#"<html><body><a href="/prive/index.html">p</a> <a href="/prive/doc.pdf">d</a></body></html>"#,
            ),
            ("/prive/index.html", HTML, b"<html>page protegee</html>"),
            ("/prive/doc.pdf", "application/pdf", b"%PDF-1.7 protege"),
        ],
        move |r| {
            if r.header("authorization").is_some() {
                seen.lock().unwrap().push(r.path.clone());
            }
            if !r.path.starts_with("/prive/") {
                return None;
            }
            let ok = r.header("authorization").is_some_and(|v| {
                crate::net::auth::digest_valid(v, &r.method, "moi", "secret", "n1")
            });
            (!ok).then(|| {
                reply(
                    "401 Unauthorized",
                    &[
                        (
                            "WWW-Authenticate",
                            r#"Digest realm="essai", qop="auth", nonce="n1", algorithm=MD5"#,
                        ),
                        ("Content-Length", "0"),
                    ],
                    b"",
                )
            })
        },
    );
    (site, with_auth)
}

async fn save_login(engine: &Engine, site: &Site) {
    engine
        .set_login(crate::scheduler::LoginChange {
            id: None,
            site: site.url("/prive/"),
            username: "moi".into(),
            password: Some("secret".into()),
            allow_plain: None,
            key_path: None,
        })
        .await
        .unwrap();
}

/// Identifiants des sites (SPEC §7.18 ter, audit G2) : une copie ajoutée par une connexion à
/// jeton lit le site sans eux, même avec le réseau privé ouvert (`remote.allowPrivate`),
/// fichier coché compris ; sur le canal local, la page et le fichier protégés se copient.
#[tokio::test]
async fn a_copy_added_with_a_token_never_uses_the_site_logins() {
    let (site, with_auth) = protected_site();
    let dir = tempfile::tempdir().unwrap();
    let downloads = dir.path().join("telechargements");
    std::fs::create_dir(&downloads).unwrap();
    let engine = engine(dir.path());
    save_login(&engine, &site).await;
    engine
        .set_download_dir(Some(downloads.to_string_lossy().into_owned()))
        .await
        .unwrap();

    let remote = engine.restricted(true).unwrap();
    let id = remote
        .add(AddTask {
            site: Some(request(&site, 1, &["/prive/doc.pdf"])),
            ..AddTask::default()
        })
        .await
        .unwrap();
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    assert!(with_auth.lock().unwrap().is_empty(), "{with_auth:?}");
    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    let states: Vec<_> = store_site::items(&conn, &id)
        .unwrap()
        .into_iter()
        .filter(|i| i.url.contains("/prive/"))
        .map(|i| i.state)
        .collect();
    assert_eq!(states, vec![ItemState::Failed; 2]);

    let local = add(&engine, dir.path(), request(&site, 1, &["/prive/doc.pdf"])).await;
    let task = finished(&engine, &local).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let root = dir.path().join(task.file_name.as_deref().unwrap());
    let (main, _) = site.hosts();
    assert!(read(&root.join(&main).join("prive/index.html")).contains("protegee"));
    assert_eq!(
        std::fs::read(root.join(&main).join("prive/doc.pdf")).unwrap(),
        b"%PDF-1.7 protege"
    );
    crate::testing::stop(&engine).await;
}

/// La taille d'un fichier protégé se lit avec les identifiants du site, comme son
/// téléchargement (audit G13) : un filtre de taille le garde.
#[tokio::test]
async fn a_size_filter_reads_a_protected_file_with_the_site_login() {
    let (site, _) = protected_site();
    let dir = tempfile::tempdir().unwrap();
    let engine = engine(dir.path());
    save_login(&engine, &site).await;
    let id = add(
        &engine,
        dir.path(),
        SiteRequest {
            files_only: true,
            filters: Some(store_site::Filters {
                min_size: Some(4),
                ..store_site::Filters::default()
            }),
            ..request(&site, 1, &[])
        },
    )
    .await;
    let task = finished(&engine, &id).await;
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let root = dir.path().join(task.file_name.as_deref().unwrap());
    assert_eq!(
        std::fs::read(root.join("doc.pdf")).unwrap(),
        b"%PDF-1.7 protege"
    );
    crate::testing::stop(&engine).await;
}

/// Mesure (audit G8, ignorée par défaut ; en `--release`) : une copie de 190 pages qui
/// citent chacune 100 images, soit 19 190 éléments servis en local, sans pause entre deux
/// lectures. `AURO_SITE_PAGES` et `AURO_SITE_IMAGES` changent la taille.
#[tokio::test(flavor = "multi_thread")]
#[ignore]
async fn measure_a_copy_of_twenty_thousand_items() {
    let env = |name: &str, default: usize| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let (pages, images) = (env("AURO_SITE_PAGES", 190), env("AURO_SITE_IMAGES", 100));
    let site = Site::with(&[], move |r| {
        let html = |body: String| {
            reply(
                "200 OK",
                &[
                    ("Content-Type", HTML),
                    ("Content-Length", &body.len().to_string()),
                ],
                body.as_bytes(),
            )
        };
        if r.path == "/" {
            return Some(html(
                (0..pages)
                    .map(|p| format!(r#"<a href="/p{p}.html">{p}</a>"#))
                    .collect(),
            ));
        }
        if let Some(p) = r
            .path
            .strip_prefix("/p")
            .and_then(|p| p.strip_suffix(".html"))
        {
            return Some(html(
                (0..images)
                    .map(|i| format!(r#"<img src="/img/{p}-{i}.png">"#))
                    .collect(),
            ));
        }
        r.path.starts_with("/img/").then(|| {
            reply(
                "200 OK",
                &[
                    ("Content-Type", "image/png"),
                    ("Content-Length", &PNG.len().to_string()),
                ],
                PNG,
            )
        })
    });
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start(Config {
        db_path: dir.path().join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            site_spacing: Duration::ZERO,
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap();
    let started = std::time::Instant::now();
    let id = add(
        &engine,
        dir.path(),
        SiteRequest {
            max_pages: Some(u32::try_from(pages + 1).unwrap()),
            max_bytes: Some(20 << 30),
            ..request(&site, 1, &[])
        },
    )
    .await;
    let task = timeout(Duration::from_secs(3600), async {
        loop {
            let task = engine.get(&id).await.unwrap();
            if matches!(task.state, TaskState::Completed | TaskState::Failed) {
                return task;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("copie trop longue");
    let elapsed = started.elapsed();
    assert_eq!(task.state, TaskState::Completed, "{:?}", task.error_detail);
    let conn = crate::store::open(&dir.path().join("auro.db")).unwrap();
    let counts = store_site::counts(&conn, &id).unwrap();
    let requests = site.server.requests().len();
    println!(
        "copie de {} pages et {} ressources ({requests} requêtes) en {:.1} s, soit {:.2} ms par élément",
        counts.pages,
        counts.resources,
        elapsed.as_secs_f64(),
        elapsed.as_secs_f64() * 1000.0 / (counts.pages + counts.resources) as f64
    );
    crate::testing::stop(&engine).await;
}
