//! Relais de l'extension navigateur (SPEC §4.5) : messages de la messagerie native,
//! ajouts transmis au moteur avec la portée `add`.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use auro_cli::relay::{self, MAX_INCOMING, read_message, write_message};
use auro_engine::net::Client;
use auro_engine::rpc::local;
use auro_engine::scheduler::{Config, DISK_RECHECK, Engine, Planning};
use auro_engine::testing::{FileSite, serve_file};
use auro_engine::transfer::Options;
use serde_json::{Value, json};
use tokio::io::{AsyncWriteExt, duplex};

/// Point d'accès propre à ce test : sous Windows, le nom de son dossier temporaire distingue
/// les tests du même processus, qui tournent en même temps.
fn endpoint(dir: &std::path::Path) -> String {
    if cfg!(windows) {
        let tag = dir.file_name().unwrap_or_default().to_string_lossy();
        format!(r"\\.\pipe\auro-relay-test-{}-{tag}", std::process::id())
    } else {
        dir.join("relay.sock").to_string_lossy().into_owned()
    }
}

#[test]
fn messages_are_length_prefixed_json() {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(async {
            let (mut a, mut b) = duplex(1 << 16);
            let message = json!({"type": "ping", "id": 7, "texte": "é"});
            write_message(&mut a, &message).await.unwrap();
            assert_eq!(read_message(&mut b).await.unwrap(), Some(message));

            // Longueur hors limite : refusée sans lire la suite.
            a.write_all(&((MAX_INCOMING as u32) + 1).to_ne_bytes())
                .await
                .unwrap();
            assert!(read_message(&mut b).await.is_err());

            // Fin de l'entrée : plus de message.
            drop(a);
            assert_eq!(read_message(&mut b).await.unwrap(), None);
        });
}

#[tokio::test]
async fn the_relay_adds_downloads_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let downloads = tempfile::tempdir().unwrap();
    let site = serve_file(Arc::new(Mutex::new(FileSite::new(4096))));
    let engine = Engine::start(Config {
        db_path: dir.path().join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options::default(),
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap();
    engine
        .set_download_dir(Some(downloads.path().to_str().unwrap().to_owned()))
        .await
        .unwrap();
    let endpoint = endpoint(dir.path());
    tokio::spawn({
        let (engine, endpoint) = (engine.clone(), endpoint.clone());
        async move { local::listen(engine, &endpoint).await }
    });
    // À l'écoute avant le premier message : sinon le relais lancerait un vrai `aurod`.
    for _ in 0..100 {
        if local::connect(&endpoint).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Le navigateur : une entrée et une sortie du relais.
    let (mut browser, relay_side) = duplex(1 << 16);
    let (relay_in, relay_out) = tokio::io::split(relay_side);
    let serving = tokio::spawn({
        let endpoint = endpoint.clone();
        async move { relay::serve(relay_in, relay_out, &endpoint).await }
    });
    let mut ask = async |message: Value| -> Value {
        write_message(&mut browser, &message).await.unwrap();
        read_message(&mut browser).await.unwrap().unwrap()
    };

    let pong = ask(json!({"type": "ping", "id": 1})).await;
    assert_eq!(pong["ok"], true);
    assert_eq!(pong["id"], 1);

    let add = json!({
        "type": "add",
        "id": 2,
        "url": site.url("/extension.bin"),
        "requestId": "dl-42",
        "paused": true,
    });
    let first = ask(add.clone()).await;
    assert_eq!(first["ok"], true, "{first}");
    let task_id = first["taskId"].as_str().unwrap().to_owned();
    // Un nouvel essai de l'extension : la même tâche.
    let again = ask(add).await;
    assert_eq!(again["taskId"], task_id.as_str());

    // Dans le dossier du moteur, en pause comme demandé.
    let task = engine.get(&task_id).await.unwrap();
    assert_eq!(task.dest_dir, downloads.path().to_str().unwrap());
    assert_eq!(task.state.as_sql(), "paused");
    assert_eq!(engine.list(Default::default()).await.unwrap().0.len(), 1);

    // Avec les en-têtes de la page : envoyés au serveur.
    let with_page = ask(json!({
        "type": "add",
        "url": site.url("/connecte.bin"),
        "requestId": "dl-43",
        "headers": {"Cookie": "session=1", "Referer": "https://exemple.org/", "User-Agent": "Navigateur/1"},
    }))
    .await;
    assert_eq!(with_page["ok"], true, "{with_page}");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    let sent = loop {
        if let Some(r) = site
            .requests()
            .into_iter()
            .find(|r| r.path == "/connecte.bin")
        {
            break r;
        }
        assert!(tokio::time::Instant::now() < deadline, "aucune requête");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    assert_eq!(sent.header("cookie"), Some("session=1"));
    assert_eq!(sent.header("referer"), Some("https://exemple.org/"));
    assert_eq!(sent.header("user-agent"), Some("Navigateur/1"));

    // Déjà dans la bibliothèque (F-46, étape 8.4c) : une fois le fichier fini, la même
    // adresse est refusée si l'extension demande la vérification, sans l'entrée (portée
    // `add`) ; sans la demande (extension plus ancienne), ajoutée comme avant.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    while engine
        .history(Default::default())
        .await
        .unwrap()
        .iter()
        .all(|h| h.url.as_deref() != Some(site.url("/connecte.bin").as_str()))
    {
        assert!(tokio::time::Instant::now() < deadline, "jamais fini");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let checked = ask(json!({
        "type": "add",
        "url": site.url("/connecte.bin"),
        "requestId": "dl-44",
        "checkDuplicate": true,
    }))
    .await;
    assert_eq!(checked["ok"], false, "{checked}");
    assert_eq!(checked["code"], "ALREADY_DOWNLOADED", "{checked}");
    assert!(checked.get("entry").is_none(), "{checked}");
    let old = ask(json!({"type": "add", "url": site.url("/connecte.bin"), "requestId": "dl-45", "paused": true})).await;
    assert_eq!(old["ok"], true, "{old}");
    // Une vidéo (SPEC §7.29) : sa page comparée de même, seulement sur demande.
    let video = ask(json!({
        "type": "video",
        "pageUrl": site.url("/connecte.bin"),
        "requestId": "v-44",
        "checkDuplicate": true,
    }))
    .await;
    assert_eq!(video["ok"], false, "{video}");
    assert_eq!(video["code"], "ALREADY_DOWNLOADED", "{video}");

    // Lien neuf attendu (SPEC §7.13 bis) : le téléchargement capté remplace l'adresse de la
    // tâche, sans en ajouter ; un autre fichier s'ajoute à part ; une adresse que le moteur ne
    // peut pas lire reste au navigateur.
    let count = engine.list(Default::default()).await.unwrap().0.len();
    engine.start_refresh(&task_id).await.unwrap();
    let taken = ask(json!({
        "type": "add",
        "url": site.url("/extension.bin?neuf=1"),
        "requestId": "dl-50",
        "pageUrl": "https://exemple.org/dossier/page",
        "checkDuplicate": true,
    }))
    .await;
    assert_eq!(taken["ok"], true, "{taken}");
    assert_eq!(taken["refresh"], "taken", "{taken}");
    assert_eq!(taken["taskId"], task_id.as_str());
    let page = engine.origin_page(&task_id).await.unwrap();
    assert_eq!(page.as_deref(), Some("https://exemple.org/dossier/page"));
    let after = engine.list(Default::default()).await.unwrap().0.len();
    assert_eq!(after, count);

    for (message, code) in [
        (json!({"type": "add"}), "BAD_MESSAGE"),
        (
            json!({"type": "add", "url": "https://x/a", "headers": "Cookie: a"}),
            "BAD_MESSAGE",
        ),
        (
            json!({"type": "add", "url": "https://x/a", "headers": {"Host": "y"}}),
            "INVALID_PARAMS",
        ),
        (json!({"url": "https://x"}), "BAD_MESSAGE"),
        (json!({"type": "remove", "taskId": task_id}), "UNKNOWN_TYPE"),
        (json!({"type": "add", "url": "ftp:/rien"}), "URL_INVALID"),
    ] {
        let reply = ask(message.clone()).await;
        assert_eq!(reply["ok"], false, "{message}");
        assert_eq!(reply["code"], code, "{message} : {reply}");
    }

    drop(browser);
    serving.await.unwrap().unwrap();
    auro_engine::testing::stop(&engine).await;
}

/// Étape 5d (SPEC §4.5) : liens magnet et `.torrent` en base64 (sans en-têtes de page :
/// le moteur les refuse pour un torrent), puis vidéo d'une page décrite et ajoutée.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_relay_adds_torrents_and_page_videos() {
    use auro_engine::testing::tools;
    use base64::Engine as _;
    let dir = tempfile::tempdir().unwrap();
    let downloads = tempfile::tempdir().unwrap();
    let answer = json!({
        "title": "Essai du relais", "duration": 6.0, "extractor_key": "Essai",
        "formats": [
            {"format_id": "v1", "ext": "mp4", "vcodec": "avc1", "acodec": "none",
             "protocol": "http", "url": "http://127.0.0.1:9/v.mp4", "height": 720,
             "filesize": 1000},
            {"format_id": "a1", "ext": "m4a", "vcodec": "none", "acodec": "mp4a",
             "protocol": "http", "url": "http://127.0.0.1:9/a.m4a"}
        ],
        "subtitles": {"fr": [{"ext": "vtt", "url": "http://127.0.0.1:9/fr.vtt"}]}
    })
    .to_string();
    let fake = dir.path().join("faux");
    let sources = auro_engine::media::tools::Sources {
        local_ytdlp: Some(tools::fake_ytdlp_answers(&fake, &[&answer])),
        local_ffmpeg: Some(tools::fake_ffmpeg(&fake, "6.0")),
        system_ffmpeg: false,
        ..Default::default()
    };
    let engine = Engine::start(Config {
        db_path: dir.path().join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            media: auro_engine::media::Options {
                sources,
                dir: None,
                fragment_stall: None,
            },
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap();
    engine
        .set_download_dir(Some(downloads.path().to_str().unwrap().to_owned()))
        .await
        .unwrap();
    let endpoint = format!("{}-5d", endpoint(dir.path()));
    tokio::spawn({
        let (engine, endpoint) = (engine.clone(), endpoint.clone());
        async move { local::listen(engine, &endpoint).await }
    });
    for _ in 0..100 {
        if local::connect(&endpoint).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (mut browser, relay_side) = duplex(1 << 16);
    let (relay_in, relay_out) = tokio::io::split(relay_side);
    let serving = tokio::spawn({
        let endpoint = endpoint.clone();
        async move { relay::serve(relay_in, relay_out, &endpoint).await }
    });
    let mut ask = async |message: Value| -> Value {
        write_message(&mut browser, &message).await.unwrap();
        read_message(&mut browser).await.unwrap().unwrap()
    };

    // Lien magnet cliqué dans une page.
    let magnet = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=essai.iso";
    let added =
        ask(json!({"type": "add", "url": magnet, "requestId": "magnet-1", "paused": true})).await;
    assert_eq!(added["ok"], true, "{added}");
    let task = engine.get(added["taskId"].as_str().unwrap()).await.unwrap();
    assert_eq!(task.display_name, "essai.iso");

    // `.torrent` lu par l'extension.
    let mut metainfo =
        b"d4:infod6:lengthi3e4:name5:x.bin12:piece lengthi16384e6:pieces20:".to_vec();
    metainfo.extend([7u8; 20]);
    metainfo.extend_from_slice(b"ee");
    let encoded = base64::engine::general_purpose::STANDARD.encode(&metainfo);
    let added =
        ask(json!({"type": "add", "torrent": encoded, "requestId": "t-1", "paused": true})).await;
    assert_eq!(added["ok"], true, "{added}");
    let task = engine.get(added["taskId"].as_str().unwrap()).await.unwrap();
    assert_eq!(task.display_name, "x.bin");

    for (message, code) in [
        (
            json!({"type": "add", "url": magnet, "torrent": encoded}),
            "BAD_MESSAGE",
        ),
        (
            json!({"type": "add", "url": "magnet:?xt=urn:btih:1123456789abcdef0123456789abcdef01234567",
                   "headers": {"Referer": "https://exemple.org/"}}),
            "INVALID_PARAMS",
        ),
        (json!({"type": "probe"}), "BAD_MESSAGE"),
        (
            json!({"type": "video", "pageUrl": "https://exemple.org/v", "format": 3}),
            "BAD_MESSAGE",
        ),
        (
            json!({"type": "video", "pageUrl": "https://exemple.org/v", "subtitles": "fr"}),
            "BAD_MESSAGE",
        ),
        (
            json!({"type": "probe", "pageUrl": "https://exemple.org/v", "headers": "x"}),
            "BAD_MESSAGE",
        ),
        (
            json!({"type": "video", "pageUrl": "https://exemple.org/v", "headers": ["x"]}),
            "BAD_MESSAGE",
        ),
        // Une vidéo n'accepte que Referer, User-Agent et Cookie.
        (
            json!({"type": "probe", "pageUrl": "https://exemple.org/v",
                   "headers": {"Authorization": "Basic eDp5"}}),
            "INVALID_PARAMS",
        ),
    ] {
        let reply = ask(message.clone()).await;
        assert_eq!(reply["ok"], false, "{message}");
        assert_eq!(reply["code"], code, "{message} : {reply}");
    }

    // Vidéo de la page : décrite (formats réduits), puis ajoutée.
    let probe = ask(json!({"type": "probe", "id": 5, "pageUrl": "https://exemple.org/v"})).await;
    assert_eq!(probe["ok"], true, "{probe}");
    assert_eq!(probe["id"], 5);
    assert_eq!(probe["title"], "Essai du relais");
    assert_eq!(probe["subtitles"], json!(["fr"]));
    let formats = probe["formats"].as_array().unwrap();
    assert_eq!(formats.len(), 2);
    assert_eq!(formats[0]["height"], 720);
    assert_eq!(formats[0]["filesize"], 1000);
    assert!(formats[0].get("url").is_none() && formats[0].get("protocol").is_none());
    let added = ask(json!({
        "type": "video", "pageUrl": "https://exemple.org/v", "requestId": "v-1",
        "format": "bv*[height<=720]+ba/b[height<=720]", "subtitles": ["fr"],
        "title": "Essai du relais",
    }))
    .await;
    assert_eq!(added["ok"], true, "{added}");
    let task = engine.get(added["taskId"].as_str().unwrap()).await.unwrap();
    assert_eq!(task.kind.as_sql(), "media");
    assert_eq!(task.dest_dir, downloads.path().to_str().unwrap());

    // Un flux repéré dans l'onglet (détection des vidéos, 0.2.2) : décrit et ajouté avec
    // les en-têtes de la page.
    let page = json!({"Referer": "https://exemple.org/lecon", "Cookie": "session=1",
                      "User-Agent": "UA/1"});
    let probe = ask(
        json!({"type": "probe", "pageUrl": "https://exemple.org/flux.m3u8",
                           "headers": page}),
    )
    .await;
    assert_eq!(probe["ok"], true, "{probe}");
    let added = ask(
        json!({"type": "video", "pageUrl": "https://exemple.org/flux.m3u8",
                           "requestId": "v-2", "headers": page}),
    )
    .await;
    assert_eq!(added["ok"], true, "{added}");
    let task = engine.get(added["taskId"].as_str().unwrap()).await.unwrap();
    assert_eq!(task.kind.as_sql(), "media");

    drop(browser);
    serving.await.unwrap().unwrap();
    auro_engine::testing::stop(&engine).await;
}

/// Liste de lecture (SPEC §7.29) : décrite seulement si l'extension le demande, réduite à
/// son titre et au nombre de ses vidéos ; refusée sinon, comme avant.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_relay_reports_a_playlist_only_when_asked() {
    use auro_engine::testing::tools;
    let dir = tempfile::tempdir().unwrap();
    let answer = json!({
        "_type": "playlist", "title": "Cours libre", "playlist_count": 340,
        "entries": [
            {"_type": "url", "url": "https://exemple.org/w/1", "title": "Un"},
            {"_type": "url", "url": "https://exemple.org/w/2", "title": "Deux"}
        ]
    })
    .to_string();
    let sources = auro_engine::media::tools::Sources {
        local_ytdlp: Some(tools::fake_ytdlp_answers(
            &dir.path().join("faux"),
            &[&answer],
        )),
        ..Default::default()
    };
    let engine = Engine::start(Config {
        db_path: dir.path().join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options {
            media: auro_engine::media::Options {
                sources,
                dir: None,
                fragment_stall: None,
            },
            ..Options::default()
        },
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap();
    let endpoint = format!("{}-liste", endpoint(dir.path()));
    tokio::spawn({
        let (engine, endpoint) = (engine.clone(), endpoint.clone());
        async move { local::listen(engine, &endpoint).await }
    });
    for _ in 0..100 {
        if local::connect(&endpoint).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (mut browser, relay_side) = duplex(1 << 16);
    let (relay_in, relay_out) = tokio::io::split(relay_side);
    let serving = tokio::spawn({
        let endpoint = endpoint.clone();
        async move { relay::serve(relay_in, relay_out, &endpoint).await }
    });
    let mut ask = async |message: Value| -> Value {
        write_message(&mut browser, &message).await.unwrap();
        read_message(&mut browser).await.unwrap().unwrap()
    };

    let page = "https://exemple.org/w/p/cours";
    let old = ask(json!({"type": "probe", "pageUrl": page})).await;
    assert_eq!(old["ok"], false, "{old}");
    assert_eq!(old["code"], "EXTRACTOR_FAILED", "{old}");
    let list = ask(json!({"type": "probe", "id": 9, "pageUrl": page, "playlist": true})).await;
    assert_eq!(
        list,
        json!({"ok": true, "id": 9,
               "playlist": {"title": "Cours libre", "count": 2, "truncated": true}})
    );

    drop(browser);
    serving.await.unwrap().unwrap();
    auro_engine::testing::stop(&engine).await;
}

/// Contenu d'une archive avant le téléchargement (SPEC §7.25, étape 9.5c) : 2 000 entrées
/// au plus, le nombre total gardé, les en-têtes de la page envoyés au serveur ; refus du
/// moteur transmis.
#[tokio::test]
async fn the_relay_lists_an_archive_at_its_address() {
    use std::io::Write as _;
    let zip = {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for i in 0..2_500 {
            w.start_file(format!("dossier/fichier-{i:04}.txt"), options)
                .unwrap();
            w.write_all(b"x").unwrap();
        }
        w.finish().unwrap().into_inner()
    };
    let (ranged, _) = auro_engine::testing::serve_bytes(zip.clone(), true);
    let (plain, _) = auro_engine::testing::serve_bytes(zip, false);
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start(Config {
        db_path: dir.path().join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options::default(),
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap();
    let endpoint = endpoint(dir.path());
    tokio::spawn({
        let (engine, endpoint) = (engine.clone(), endpoint.clone());
        async move { local::listen(engine, &endpoint).await }
    });
    for _ in 0..100 {
        if local::connect(&endpoint).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let (mut browser, relay_side) = duplex(1 << 16);
    let (relay_in, relay_out) = tokio::io::split(relay_side);
    let serving = tokio::spawn({
        let endpoint = endpoint.clone();
        async move { relay::serve(relay_in, relay_out, &endpoint).await }
    });
    let mut ask = async |message: Value| -> Value {
        write_message(&mut browser, &message).await.unwrap();
        read_message(&mut browser).await.unwrap().unwrap()
    };

    let listed = ask(json!({
        "type": "archive",
        "id": 3,
        "url": ranged.url("/lot.zip"),
        "headers": {"Referer": "https://exemple.org/page", "User-Agent": "Navigateur/1"},
    }))
    .await;
    assert_eq!(listed["ok"], true, "{listed}");
    assert_eq!(listed["id"], 3);
    assert_eq!(listed["format"], "zip");
    assert_eq!(listed["entryCount"], 2_500);
    assert_eq!(listed["truncated"], true);
    let entries = listed["entries"].as_array().unwrap();
    assert_eq!(entries.len(), relay::ARCHIVE_ENTRIES as usize);
    assert_eq!(entries[0]["path"], "dossier/fichier-0000.txt");
    assert!(
        ranged
            .requests()
            .iter()
            .all(|r| r.header("referer") == Some("https://exemple.org/page")),
        "en-têtes de la page"
    );

    for (message, code) in [
        (json!({"type": "archive"}), "BAD_MESSAGE"),
        (
            json!({"type": "archive", "url": ranged.url("/lot.zip"), "headers": "Cookie: a"}),
            "BAD_MESSAGE",
        ),
        (
            json!({"type": "archive", "url": plain.url("/lot.zip")}),
            "ARCHIVE_AFTER_DOWNLOAD",
        ),
    ] {
        let reply = ask(message.clone()).await;
        assert_eq!(reply["ok"], false, "{message}");
        assert_eq!(reply["code"], code, "{message} : {reply}");
    }

    drop(browser);
    serving.await.unwrap().unwrap();
    auro_engine::testing::stop(&engine).await;
}

/// Une réponse qui dépasserait la limite du navigateur perd ses dernières entrées, pas sa
/// forme : le reste de l'objet est gardé, `truncated` devient vrai.
#[test]
fn a_long_listing_is_cut_to_fit_the_browser() {
    let long = "n".repeat(1_000);
    let entries: Vec<Value> = (0..100)
        .map(|i| json!({"path": format!("{long}{i}"), "dir": false}))
        .collect();
    let listing = json!({
        "format": "zip",
        "entryCount": 100,
        "entries": entries,
        "truncated": false,
        "alerts": {"executables": 0},
    });
    let whole = relay::fit_listing(listing.clone(), usize::MAX);
    assert_eq!(whole["ok"], true);
    assert_eq!(whole["truncated"], false);
    assert_eq!(whole["entries"].as_array().unwrap().len(), 100);

    let budget = 20_000;
    let cut = relay::fit_listing(listing, budget);
    assert!(cut.to_string().len() <= budget, "{}", cut.to_string().len());
    let kept = cut["entries"].as_array().unwrap();
    assert!((15..20).contains(&kept.len()), "{}", kept.len());
    assert_eq!(kept[0]["path"], format!("{long}0"));
    assert_eq!(cut["truncated"], true);
    assert_eq!(cut["entryCount"], 100);
    assert_eq!(cut["alerts"]["executables"], 0);
}

/// Liens de la page ouverte (SPEC §7.30) : donnés au moteur ; l'application est lancée
/// quand aucune ne les écoute, jamais quand une les écoute ni quand il n'y a aucun lien.
#[tokio::test]
async fn the_relay_hands_page_links_and_opens_the_app_when_none_listens() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start(Config {
        db_path: dir.path().join("auro.db"),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer: Options::default(),
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap();
    let endpoint = endpoint(dir.path());
    // Un point d'accès d'essai ne fait jamais lancer l'application réelle.
    if std::env::var_os("AURO_DESKTOP").is_none() {
        assert!(relay::desktop_command(&endpoint).is_none());
    }
    tokio::spawn({
        let (engine, endpoint) = (engine.clone(), endpoint.clone());
        async move { local::listen(engine, &endpoint).await }
    });
    for _ in 0..100 {
        if local::connect(&endpoint).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // Lancements simulés : lancée, introuvable, en échec, puis lancée.
    let opened = Arc::new(AtomicUsize::new(0));
    let opener: relay::AppOpener = Box::new({
        let opened = Arc::clone(&opened);
        move || match opened.fetch_add(1, Ordering::SeqCst) {
            1 => Ok(false),
            2 => Err(std::io::Error::other("refusé")),
            _ => Ok(true),
        }
    });
    let (mut browser, relay_side) = duplex(1 << 16);
    let (relay_in, relay_out) = tokio::io::split(relay_side);
    let serving = tokio::spawn({
        let relay = relay::Relay::new(endpoint.clone()).with_app_opener(opener);
        async move { relay::serve_relay(relay, relay_in, relay_out).await }
    });
    let mut ask = async |message: Value| -> Value {
        write_message(&mut browser, &message).await.unwrap();
        read_message(&mut browser).await.unwrap().unwrap()
    };
    let page = json!({
        "type": "links",
        "id": 9,
        "pageUrl": "https://exemple.org/page",
        "title": "Page",
        "userAgent": "Navigateur/1",
        "documents": [{"url": "https://exemple.org/page", "html": "<a href=\"a.zip\">a</a><a href=\"b.zip\">b</a>"}],
    });
    for app in ["started", "missing", "failed"] {
        let reply = ask(page.clone()).await;
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["id"], 9);
        assert_eq!(reply["count"], 2);
        assert_eq!(reply["cut"], false);
        assert_eq!(reply["app"], app, "{reply}");
    }
    assert_eq!(opened.load(Ordering::SeqCst), 3);

    // L'application écoute : rien n'est lancé.
    let mut app = auro_cli::client::Rpc::open(
        &endpoint,
        &auro_cli::client::Session {
            name: "aurodownloader",
            scope: None,
        },
    )
    .await
    .unwrap();
    app.call("events.subscribe", json!({"topics": ["links"]}))
        .await
        .unwrap();
    let reply = ask(page.clone()).await;
    assert_eq!(reply["app"], "listening", "{reply}");
    assert_eq!(opened.load(Ordering::SeqCst), 3);

    // Aucun lien : ni `app`, ni lancement.
    let reply = ask(json!({
        "type": "links",
        "pageUrl": "https://exemple.org/vide",
        "selection": true,
        "documents": [{"url": "https://exemple.org/vide", "html": "<p>rien</p>"}],
    }))
    .await;
    assert_eq!(reply["count"], 0, "{reply}");
    assert!(reply.get("app").is_none(), "{reply}");

    // L'application prend le dernier envoi, avec son User-Agent.
    let taken = app.call("linkscan.take", json!({})).await.unwrap();
    assert_eq!(taken["offer"]["userAgent"], "Navigateur/1");
    assert_eq!(taken["offer"]["links"].as_array().unwrap().len(), 2);

    for (message, code) in [
        (json!({"type": "links", "documents": []}), "BAD_MESSAGE"),
        (
            json!({"type": "links", "pageUrl": "https://exemple.org/", "documents": "<a>"}),
            "BAD_MESSAGE",
        ),
        (
            json!({"type": "links", "pageUrl": "https://exemple.org/", "documents": [], "title": 3}),
            "BAD_MESSAGE",
        ),
        (
            json!({"type": "links", "pageUrl": "https://exemple.org/", "documents": [], "selection": "oui"}),
            "BAD_MESSAGE",
        ),
        (
            json!({"type": "links", "pageUrl": "chrome://extensions", "documents": [{"url": "chrome://extensions", "html": ""}]}),
            "INVALID_PARAMS",
        ),
    ] {
        let reply = ask(message.clone()).await;
        assert_eq!(reply["ok"], false, "{message}");
        assert_eq!(reply["code"], code, "{message} : {reply}");
    }

    drop(app);
    drop(browser);
    serving.await.unwrap().unwrap();
    auro_engine::testing::stop(&engine).await;
}
