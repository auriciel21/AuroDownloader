//! Le binaire `auro` face à un moteur servi dans le processus du test, sur un point d'accès
//! d'essai (`--endpoint`, `--no-start` : jamais le moteur de l'utilisateur) : torrents,
//! réglages, limite d'envoi et vidéo (faux yt-dlp et ffmpeg de `testing::tools`).

use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use auro_engine::net::Client;
use auro_engine::rpc::local;
use auro_engine::scheduler::{Config, DISK_RECHECK, Engine, Planning};
use auro_engine::transfer::Options;

/// Point d'accès propre à ce test.
fn endpoint(dir: &Path, name: &str) -> String {
    if cfg!(windows) {
        format!(r"\\.\pipe\auro-cli-test-{name}-{}", std::process::id())
    } else {
        dir.join(format!("{name}.sock"))
            .to_string_lossy()
            .into_owned()
    }
}

/// Un moteur servi sur un point d'accès d'essai.
async fn serve(dir: &Path, name: &str, transfer: Options) -> (Engine, String) {
    let engine = Engine::start(Config {
        db_path: dir.join(format!("{name}.db")),
        client: Client::with_timeouts(Duration::from_secs(5), Duration::from_secs(5)).unwrap(),
        transfer,
        disk_recheck: DISK_RECHECK,
        planning: Planning::default(),
    })
    .unwrap();
    let endpoint = endpoint(dir, name);
    tokio::spawn({
        let (engine, endpoint) = (engine.clone(), endpoint.clone());
        async move { local::listen(engine, &endpoint).await }
    });
    // Jusqu'à 10 s : les tests de ce fichier démarrent chacun un moteur en même temps, et
    // 2 s n'ont pas toujours suffi sous Linux (2026-11-17).
    let mut ready = false;
    for _ in 0..500 {
        if local::connect(&endpoint).await.is_ok() {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(ready, "moteur d'essai injoignable sur {endpoint}");
    (engine, endpoint)
}

/// Corbeille d'essai commune (SPEC §7.28, lot 3) : la CLI n'envoie jamais rien à la
/// corbeille de l'utilisateur, même par un test qui oublierait la sienne.
fn spare_trash() -> PathBuf {
    std::env::temp_dir().join("auro-cli-tests-corbeille")
}

/// `auro --endpoint <essai> --no-start <args>`.
async fn auro(endpoint: &str, args: &[&str]) -> Output {
    auro_trash(endpoint, args, &spare_trash()).await
}

/// Comme [`auro`], avec `trash` pour corbeille (`AURO_FAKE_TRASH`).
async fn auro_trash(endpoint: &str, args: &[&str], trash: &Path) -> Output {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_auro"));
    command
        .args(["--endpoint", endpoint, "--no-start"])
        .args(args)
        .env(auro_engine::recycle::FAKE_ENV, trash);
    tokio::task::spawn_blocking(move || command.output().unwrap())
        .await
        .unwrap()
}

/// Comme [`auro`], avec `input` sur l'entrée standard.
async fn auro_input(endpoint: &str, args: &[&str], input: &str) -> Output {
    use std::io::Write as _;
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_auro"));
    command
        .args(["--endpoint", endpoint, "--no-start"])
        .args(args)
        .env(auro_engine::recycle::FAKE_ENV, spare_trash())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
        .await
        .unwrap()
}

/// Archive chiffrée faite par 7-Zip, rangée avec les tests du moteur (mot de passe d'essai
/// `secret-auro`).
fn encrypted_fixture(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/src/extract/tests/chiffrees")
        .join(name);
    std::fs::read(path).unwrap()
}

fn text(out: &Output) -> (String, String) {
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// Comme [`auro`], qui doit réussir ; sa sortie.
async fn ok(endpoint: &str, args: &[&str]) -> String {
    let out = auro(endpoint, args).await;
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "auro {args:?} : {stdout}\n{stderr}");
    stdout
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn torrents_settings_and_upload_limit() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "torrent", Options::default()).await;
    let dest = dir.path().join("dl");
    std::fs::create_dir_all(&dest).unwrap();
    let dest = dest.to_str().unwrap();

    // Un fichier .torrent local : envoyé au moteur, qui en fait une tâche torrent.
    let torrent = auro_engine::testing::swarm::make_torrent(
        "essai",
        &[("a.bin", vec![1; 40_000]), ("b.bin", vec![2; 20_000])],
        false,
    );
    let file = dir.path().join("essai.torrent");
    std::fs::write(&file, torrent).unwrap();
    let added = ok(
        &ep,
        &["add", file.to_str().unwrap(), "-o", dest, "--paused"],
    )
    .await;
    let id = added.split_whitespace().next().unwrap().to_owned();
    let task = engine.get(&id).await.unwrap();
    assert_eq!(task.kind.as_sql(), "torrent");
    let listed = ok(&ep, &["list"]).await;
    assert!(listed.contains("[torrent]"), "{listed}");
    // Fichiers inconnus tant que le torrent n'a pas été préparé.
    let files = ok(&ep, &["files", &id]).await;
    assert!(files.contains("pas encore connus"), "{files}");
    // Rangs mal écrits : refusés par la CLI.
    let bad = auro(&ep, &["files", &id, "--select", "3-1"]).await;
    assert!(!bad.status.success());

    // Réglages : lus, changés, refusés s'ils sont inconnus.
    let all = ok(&ep, &["config"]).await;
    for key in [
        "torrent.ratioLimit",
        "torrent.seedLimitS",
        "torrent.interface",
        "torrent.upnp",
        "media.autoUpdate",
    ] {
        assert!(all.contains(key), "{key} : {all}");
    }
    let ratio = ok(&ep, &["config", "torrent.ratioLimit", "1.5"]).await;
    assert_eq!(ratio.trim(), "torrent.ratioLimit = 1.5");
    let update = ok(&ep, &["config", "media.autoUpdate", "non"]).await;
    assert_eq!(update.trim(), "media.autoUpdate = false");
    let none = ok(&ep, &["config", "torrent.ratioLimit", "none"]).await;
    assert_eq!(none.trim(), "torrent.ratioLimit = aucun");
    // Durée de partage (F-20) : avec des unités, montrée en clair.
    let seed = ok(&ep, &["config", "torrent.seedLimitS", "6h"]).await;
    assert_eq!(seed.trim(), "torrent.seedLimitS = 21600 (6 h)");
    let seed = ok(&ep, &["config", "torrent.seedLimitS", "0"]).await;
    assert_eq!(seed.trim(), "torrent.seedLimitS = 0 (pas de partage)");
    let seed = ok(&ep, &["config", "torrent.seedLimitS", "none"]).await;
    assert_eq!(seed.trim(), "torrent.seedLimitS = aucun");
    let bad = auro(&ep, &["config", "torrent.seedLimitS", "bientôt"]).await;
    assert!(!bad.status.success());
    assert!(text(&bad).1.contains("durée attendue"), "{:?}", text(&bad));
    let unknown = auro(&ep, &["config", "inconnu", "1"]).await;
    assert!(!unknown.status.success());
    assert!(
        text(&unknown).1.contains("réglage inconnu"),
        "{:?}",
        text(&unknown)
    );

    // Limite d'envoi des torrents.
    let upload = ok(&ep, &["limit", "--upload", "500K"]).await;
    assert!(upload.contains("d'envoi des torrents"), "{upload}");
    assert!(upload.contains("500"), "{upload}");
    let shown = ok(&ep, &["limit", "--upload"]).await;
    assert_eq!(shown, upload);

    // Vidéo sans outils : l'état le dit, l'ajout est refusé avec la commande à lancer.
    let tools = ok(&ep, &["video", "tools"]).await;
    assert!(tools.contains("absent"), "{tools}");
    let refused = auro(&ep, &["video", "add", "https://exemple.org/v", "-o", dest]).await;
    assert!(!refused.status.success());
    assert!(
        text(&refused).1.contains("auro video tools --install"),
        "{:?}",
        text(&refused)
    );
    auro_engine::testing::stop(&engine).await;
}

/// Une vidéo suivie par `auro video get` jusqu'au bout, fusion comprise ; un sous-titre
/// manquant est signalé. `auro video info` décrit la page.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_video_is_described_then_followed_through_its_merge() {
    use auro_engine::testing::{content_range, reply, serve as serve_http, tools};
    let video = content_range(0, 200 * 1024);
    let audio = content_range(5_000_000, 50 * 1024);
    let site = serve_http({
        let (video, audio) = (video.clone(), audio.clone());
        move |request| match request.path.as_str() {
            "/v.mp4" => reply("200 OK", &[("Content-Type", "video/mp4")], &video),
            "/a.m4a" => reply("200 OK", &[("Content-Type", "audio/mp4")], &audio),
            "/fr.vtt" => reply("200 OK", &[], b"WEBVTT\n"),
            _ => reply("404 Not Found", &[], b""),
        }
    });
    let v = serde_json::json!({"format_id": "v1", "ext": "mp4", "vcodec": "avc1",
        "acodec": "none", "protocol": "http", "url": site.url("/v.mp4"), "height": 360,
        "filesize": video.len()});
    let a = serde_json::json!({"format_id": "a1", "ext": "m4a", "vcodec": "none",
        "acodec": "mp4a", "protocol": "http", "url": site.url("/a.m4a")});
    let answer = serde_json::json!({
        "title": "Essai CLI", "duration": 6.0, "extractor_key": "Essai",
        "formats": [v, a], "requested_formats": [v, a],
        "subtitles": {"fr": [{"ext": "vtt", "url": site.url("/fr.vtt")}]}
    })
    .to_string();
    let dir = tempfile::tempdir().unwrap();
    let fake: PathBuf = dir.path().join("faux");
    let sources = auro_engine::media::tools::Sources {
        local_ytdlp: Some(tools::fake_ytdlp_answers(&fake, &[&answer])),
        local_ffmpeg: Some(tools::fake_ffmpeg(&fake, "6.0")),
        system_ffmpeg: false,
        ..Default::default()
    };
    let transfer = Options {
        media: auro_engine::media::Options {
            sources,
            dir: None,
            fragment_stall: None,
        },
        ..Options::default()
    };
    let (engine, ep) = serve(dir.path(), "video", transfer).await;
    let dest = dir.path().join("videos");
    std::fs::create_dir_all(&dest).unwrap();

    let info = ok(&ep, &["video", "info", "https://exemple.org/page"]).await;
    for wanted in [
        "Essai CLI",
        "Sous-titres : fr",
        "v1",
        "image",
        "a1",
        "son",
        "360p",
    ] {
        assert!(info.contains(wanted), "{wanted} : {info}");
    }

    let out = auro(
        &ep,
        &[
            "video",
            "get",
            "https://exemple.org/page",
            "-o",
            dest.to_str().unwrap(),
            "--subs",
            "fr,xx",
        ],
    )
    .await;
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("Terminé : "), "{stdout}");
    assert!(stdout.contains("Essai CLI.mp4"), "{stdout}");
    assert!(
        stderr.contains("Attention") && stderr.contains("xx"),
        "sous-titre manquant signalé : {stderr}"
    );
    let mut expected = video.clone();
    expected.extend(&audio);
    assert_eq!(std::fs::read(dest.join("Essai CLI.mp4")).unwrap(), expected);
    assert!(dest.join("Essai CLI.fr.vtt").exists());
    let listed = ok(&ep, &["list"]).await;
    assert!(listed.contains("[vidéo] Essai CLI"), "{listed}");
    auro_engine::testing::stop(&engine).await;
}

/// Listes de lecture et « déjà téléchargé » partout (SPEC §7.29) : `auro video info` montre
/// les vidéos et marque celles de la bibliothèque ; `auro video add --select` et `--all`
/// les ajoutent numérotées, une vidéo connue sautée ; `auro links --add` et un Metalink
/// sautent aussi un fichier connu, sauf `--force`.
#[cfg(any(windows, target_os = "linux"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn playlists_and_known_files_are_skipped_unless_forced() {
    use auro_engine::testing::{content_range, reply, serve as serve_http, tools};
    let body = content_range(0, 4096);
    let site = serve_http({
        let body = body.clone();
        move |request| match request.path.as_str() {
            "/deux.bin" => reply(
                "200 OK",
                &[("Content-Type", "application/octet-stream")],
                &body,
            ),
            _ => reply("404 Not Found", &[], b""),
        }
    });
    let known = site.url("/deux.bin");
    let answer = serde_json::json!({
        "_type": "playlist", "title": "Cours libre", "extractor_key": "Essai",
        "entries": [
            {"_type": "url", "url": "https://exemple.org/w/1", "title": "Un", "duration": 61.0},
            {"_type": "url", "url": known, "title": "Deux"},
            {"_type": "url", "url": "https://exemple.org/w/3", "title": "Trois"}
        ]
    })
    .to_string();
    let dir = tempfile::tempdir().unwrap();
    let fake: PathBuf = dir.path().join("faux");
    let sources = auro_engine::media::tools::Sources {
        local_ytdlp: Some(tools::fake_ytdlp_answers(&fake, &[&answer])),
        local_ffmpeg: Some(tools::fake_ffmpeg(&fake, "6.0")),
        system_ffmpeg: false,
        ..Default::default()
    };
    let transfer = Options {
        media: auro_engine::media::Options {
            sources,
            dir: None,
            fragment_stall: None,
        },
        ..Options::default()
    };
    let (engine, ep) = serve(dir.path(), "liste", transfer).await;
    let dest = dir.path().join("videos");
    std::fs::create_dir_all(&dest).unwrap();
    let dest_text = dest.to_str().unwrap();
    // Un fichier dans la bibliothèque, dont l'adresse est aussi la page d'une vidéo.
    ok(&ep, &["get", &known, "-o", dest_text]).await;

    let page = "https://exemple.org/w/p/cours";
    let info = ok(&ep, &["video", "info", page]).await;
    for wanted in [
        "Liste de lecture : Cours libre",
        "Vidéos           : 3",
        "Sous-dossier     : Cours libre",
        "1 min 01 s",
        "Deux  (déjà téléchargée)",
        "--select",
    ] {
        assert!(info.contains(wanted), "{wanted} : {info}");
    }

    let added = ok(
        &ep,
        &[
            "video", "add", page, "--select", "1,3", "--paused", "-o", dest_text,
        ],
    )
    .await;
    assert!(
        added.contains("01 Un") && added.contains("03 Trois"),
        "{added}"
    );
    assert!(!added.contains("Deux"), "{added}");
    let all = ok(
        &ep,
        &["video", "add", page, "--all", "--paused", "-o", dest_text],
    )
    .await;
    assert!(all.contains("déjà téléchargé : 02 Deux, le "), "{all}");
    assert!(all.contains("1 déjà téléchargé(s), sauté(s)"), "{all}");
    let forced = ok(
        &ep,
        &[
            "video", "add", page, "--select", "2", "--force", "--paused", "-o", dest_text,
        ],
    )
    .await;
    assert!(
        forced.contains("02 Deux") && !forced.contains("déjà"),
        "{forced}"
    );
    let missing = auro(&ep, &["video", "add", page, "--select", "9", "--paused"]).await;
    let (_, stderr) = text(&missing);
    assert!(
        !missing.status.success() && stderr.contains("rang 9 absent"),
        "{stderr}"
    );
    let listed = ok(&ep, &["list"]).await;
    assert!(
        listed.contains("01 Un") && listed.contains("03 Trois"),
        "{listed}"
    );

    // `auro links --add` : le lien connu sauté, sauf --force.
    let list_file = dir.path().join("liens.txt");
    std::fs::write(&list_file, format!("{known}\n")).unwrap();
    let file_text = list_file.to_str().unwrap();
    let links = ok(
        &ep,
        &["links", file_text, "--add", "--paused", "-o", dest_text],
    )
    .await;
    assert!(
        links.contains(&format!("déjà téléchargé : {known}")),
        "{links}"
    );
    let links = ok(
        &ep,
        &[
            "links", file_text, "--add", "--paused", "--force", "-o", dest_text,
        ],
    )
    .await;
    assert!(!links.contains("déjà téléchargé"), "{links}");

    // Un Metalink : de même.
    let meta = dir.path().join("lot.meta4");
    std::fs::write(
        &meta,
        format!(
            "<?xml version=\"1.0\"?><metalink xmlns=\"urn:ietf:params:xml:ns:metalink\">\
             <file name=\"deux.bin\"><url>{known}</url></file></metalink>"
        ),
    )
    .unwrap();
    let meta_text = meta.to_str().unwrap();
    let skipped = ok(&ep, &["add", meta_text, "--paused", "-o", dest_text]).await;
    assert!(skipped.contains("déjà téléchargé : deux.bin"), "{skipped}");
    let forced = ok(
        &ep,
        &["add", meta_text, "--paused", "--force", "-o", dest_text],
    )
    .await;
    assert!(!forced.contains("déjà"), "{forced}");
    auro_engine::testing::stop(&engine).await;
}

/// Miroirs (SPEC §7.7, phase 6) : `auro get --mirror` les donne au moteur, qui les vérifie ;
/// `auro mirror` montre les sources et en ajoute une.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn metalink_files_are_shown_added_and_followed() {
    use std::sync::{Arc, Mutex};

    use auro_engine::testing::{FileSite, content, content_sha256, serve_file};
    const LEN: u64 = 200_000;
    let site = || serve_file(Arc::new(Mutex::new(FileSite::new(LEN))));
    let (reference, mirror) = (site(), site());
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "metalink", Options::default()).await;
    let dest = dir.path().join("dl");
    std::fs::create_dir_all(&dest).unwrap();
    let dest = dest.to_str().unwrap();
    let doc = format!(
        r#"<?xml version="1.0"?>
<metalink xmlns="urn:ietf:params:xml:ns:metalink">
  <file name="a.bin"><size>{LEN}</size><hash type="sha-256">{}</hash>
    <url>{}</url><url>{}</url></file>
  <file name="lot/b.bin"><url>{}</url></file>
  <file name="../c.bin"><url>{}</url></file>
</metalink>"#,
        content_sha256(LEN),
        reference.url("/a.bin"),
        mirror.url("/a.bin"),
        reference.url("/b.bin"),
        reference.url("/c.bin"),
    );
    let file = dir.path().join("lot.meta4");
    std::fs::write(&file, doc).unwrap();
    let file = file.to_str().unwrap();

    let shown = ok(&ep, &["metalink", file]).await;
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines[0], "Metalink 4", "{shown}");
    assert!(
        lines[1].contains("0  a.bin") && lines[1].contains("sha256, 2 sources"),
        "{shown}"
    );
    assert!(
        lines[2].contains("1  lot/b.bin") && lines[2].contains("taille inconnue"),
        "{shown}"
    );
    assert!(
        lines[3].starts_with("écarté : ../c.bin  nom refusé"),
        "{shown}"
    );
    // Les deux fichiers, suivis ensemble jusqu'au bout.
    let got = ok(&ep, &["get", file, "-o", dest]).await;
    assert!(got.contains("a.bin") && got.contains("lot/b.bin"), "{got}");
    for path in ["a.bin", "lot/b.bin"] {
        assert_eq!(
            std::fs::read(Path::new(dest).join(path)).unwrap(),
            content(LEN as usize),
            "{path}"
        );
    }
    // Un seul fichier choisi, en pause (déjà téléchargé : --force, SPEC §7.29) ; une
    // empreinte ou un rang hors Metalink : refusés.
    let added = ok(
        &ep,
        &[
            "add", file, "-o", dest, "--select", "1", "--paused", "--force",
        ],
    )
    .await;
    assert_eq!(added.lines().count(), 1, "{added}");
    assert!(added.trim_end().ends_with("lot/b.bin"), "{added}");
    for args in [
        vec![
            "add",
            file,
            "-o",
            dest,
            "--checksum",
            "md5:098f6bcd4621d373cade4e832627b4f6",
        ],
        vec!["add", &reference.url("/x.bin"), "-o", dest, "--select", "0"],
        vec!["add", file, "-o", dest, "--select", "7"],
    ] {
        let refused = auro(&ep, &args).await;
        assert!(!refused.status.success(), "{args:?}");
    }
    auro_engine::testing::stop(&engine).await;
}

#[tokio::test]
async fn links_of_a_page_or_a_list_are_filtered_and_added() {
    use std::sync::{Arc, Mutex};

    use auro_engine::testing::{FileSite, reply, serve as serve_http, serve_file};
    let small = serve_file(Arc::new(Mutex::new(FileSite::new(1000))));
    let big = serve_file(Arc::new(Mutex::new(FileSite::new(300_000))));
    let html = format!(
        r#"<a href="{}">a</a> <a href="{}">b</a> <a href="{}">c</a> <a href="suite.html">page</a> <a href="SHA256SUMS">sommes</a>"#,
        small.url("/a.iso"),
        big.url("/b.iso"),
        big.url("/c.zip"),
    );
    // SHA256SUMS : sans extension, mais servi en texte : un fichier.
    let page = serve_http(move |r| match r.path.as_str() {
        "/SHA256SUMS" => reply(
            "200 OK",
            &[("Content-Type", "text/plain"), ("Content-Length", "4")],
            b"abcd",
        ),
        _ => reply("200 OK", &[("Content-Type", "text/html")], html.as_bytes()),
    });
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "liens", Options::default()).await;
    let dest = dir.path().join("dl");
    std::fs::create_dir_all(&dest).unwrap();
    let dest = dest.to_str().unwrap();

    // Toute la page, pages masquées : quatre fichiers avec leur taille, dont SHA256SUMS,
    // reconnu comme un fichier par son type.
    let shown = ok(&ep, &["links", &page.url("/liste.html")]).await;
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines.len(), 5, "{shown}");
    assert!(
        lines[3].contains("4 o") && lines[3].contains("SHA256SUMS"),
        "{shown}"
    );
    assert!(
        lines[0].contains("1000 o") && lines[0].contains("a.iso"),
        "{shown}"
    );
    assert!(
        lines[4].contains("4 lien(s) gardé(s), 1 écarté(s)"),
        "{shown}"
    );
    // Extension, taille, expression.
    let iso = ok(
        &ep,
        &["links", &page.url("/"), "-e", ".ISO", "--min-size", "100K"],
    )
    .await;
    assert!(
        iso.lines().next().unwrap().contains("b.iso") && iso.lines().count() == 2,
        "{iso}"
    );
    let regex = ok(
        &ep,
        &["links", &page.url("/"), "--regex", r"/c\.", "--no-sizes"],
    )
    .await;
    assert!(regex.starts_with("   0           ?  c.zip"), "{regex}");
    let all = ok(&ep, &["links", &page.url("/"), "--all", "--no-sizes"]).await;
    assert!(all.contains("suite.html"), "{all}");

    // Une liste CSV importée, ajoutée.
    let list = dir.path().join("liste.csv");
    std::fs::write(
        &list,
        format!(
            "url;nom\n{};a\n\"{}\";c\n",
            small.url("/a.iso"),
            big.url("/c.zip")
        ),
    )
    .unwrap();
    let added = ok(
        &ep,
        &[
            "links",
            list.to_str().unwrap(),
            "--add",
            "-o",
            dest,
            "--paused",
        ],
    )
    .await;
    // Les lignes d'ajout (« tâche  adresse ») suivent la liste, qui commence par des espaces.
    let ids: Vec<&str> = added
        .lines()
        .filter(|l| !l.starts_with(' ') && l.contains("://"))
        .collect();
    assert_eq!(ids.len(), 2, "{added}");
    let listed = ok(&ep, &["list"]).await;
    assert_eq!(
        listed
            .lines()
            .filter(|l| l.contains("En pause") || l.contains("paused"))
            .count(),
        2,
        "{listed}"
    );
    // Ni adresse ni fichier ; expression illisible ; filtre de taille sans tailles.
    for args in [
        vec!["links", "absent.txt"],
        vec!["links", list.to_str().unwrap(), "--regex", "("],
        vec![
            "links",
            list.to_str().unwrap(),
            "--no-sizes",
            "--min-size",
            "1K",
        ],
    ] {
        assert!(!auro(&ep, &args).await.status.success(), "{args:?}");
    }
    auro_engine::testing::stop(&engine).await;
}

#[tokio::test]
async fn mirrors_are_given_checked_and_shown() {
    use std::sync::{Arc, Mutex};

    use auro_engine::testing::{FileSite, Pace, serve_file_paced};
    const LEN: u64 = 1024 * 1024;
    let site = |shift: u64, pace: Option<Pace>| {
        serve_file_paced(
            Arc::new(Mutex::new(FileSite {
                shift,
                ..FileSite::new(LEN)
            })),
            pace,
        )
    };
    // Référence lente : les miroirs se valident pendant le téléchargement (étape 1b).
    let slow = Pace {
        chunk: 16 * 1024,
        delay: Duration::from_millis(30),
    };
    let (reference, good, other) = (site(0, Some(slow)), site(0, None), site(3, None));
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "miroirs", Options::default()).await;
    let dest = dir.path().join("dl");
    std::fs::create_dir_all(&dest).unwrap();
    let dest = dest.to_str().unwrap();

    let (r, g, o) = (
        reference.url("/f.bin"),
        good.url("/f.bin"),
        other.url("/f.bin"),
    );
    ok(&ep, &["get", &r, "-o", dest, "--mirror", &g, "-m", &o]).await;
    assert_eq!(
        std::fs::read(Path::new(dest).join("f.bin")).unwrap(),
        auro_engine::testing::content(LEN as usize)
    );
    let listed = ok(&ep, &["list"]).await;
    let id = listed.split_whitespace().next().unwrap().to_owned();
    let shown = ok(&ep, &["mirror", &id]).await;
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines.len(), 3, "{shown}");
    assert!(
        lines[0].contains("référence") && lines[0].contains("bonne"),
        "{shown}"
    );
    assert!(
        lines[1].contains("miroir") && lines[1].contains("bonne"),
        "{shown}"
    );
    assert!(
        lines[2].contains("écartée") && lines[2].contains("contenu différent"),
        "{shown}"
    );
    // Plusieurs adresses et des miroirs : refusé par la CLI.
    let both = auro(&ep, &["add", &r, &g, "-o", dest, "--mirror", &o]).await;
    assert!(!both.status.success());
    // Une tâche en pause, pas encore préparée : le miroir attend sa vérification.
    let added = ok(
        &ep,
        &["add", &reference.url("/g.bin"), "-o", dest, "--paused"],
    )
    .await;
    let paused = added.split_whitespace().next().unwrap().to_owned();
    ok(&ep, &["mirror", &paused, &good.url("/g.bin")]).await;
    let shown = ok(&ep, &["mirror", &paused]).await;
    assert!(
        shown
            .lines()
            .nth(1)
            .is_some_and(|l| l.contains("à vérifier")),
        "{shown}"
    );
    auro_engine::testing::stop(&engine).await;
}

/// Jetons de l'interface distante (SPEC §7.19) : créés avec leur portée, montrés une seule
/// fois, listés sans leur valeur, révoqués par nom ou identifiant ; `admin` refusé.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn tokens_are_created_listed_and_revoked() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "jetons", Options::default()).await;
    assert!(ok(&ep, &["token", "list"]).await.contains("Aucun jeton."));
    let created = ok(&ep, &["token", "create", "téléphone"]).await;
    assert!(created.contains("portée control"), "{created}");
    let secret = created
        .lines()
        .find(|l| l.starts_with("auro_"))
        .expect("jeton affiché")
        .to_owned();
    ok(&ep, &["token", "create", "tableau", "--scope", "read"]).await;
    let refused = auro(&ep, &["token", "create", "x", "--scope", "admin"]).await;
    assert!(!refused.status.success());
    let listed = ok(&ep, &["token", "list"]).await;
    assert!(
        listed.contains("téléphone") && listed.contains("tableau"),
        "{listed}"
    );
    assert!(listed.contains("jamais"), "{listed}");
    assert!(!listed.contains(&secret), "{listed}");
    assert!(engine.authenticate(&secret).await.unwrap().is_some());

    let revoked = ok(&ep, &["token", "revoke", "téléphone"]).await;
    assert!(revoked.contains("révoqué"), "{revoked}");
    assert!(engine.authenticate(&secret).await.unwrap().is_none());
    let unknown = auro(&ep, &["token", "revoke", "téléphone"]).await;
    assert!(!unknown.status.success());
    let id = engine.tokens().await.unwrap()[0].id.clone();
    ok(&ep, &["token", "revoke", &id]).await;
    assert!(ok(&ep, &["token", "list"]).await.contains("Aucun jeton."));
    auro_engine::testing::stop(&engine).await;
}

/// `auro remote` (SPEC §7.19) : l'écoute suit les réglages ; hors de la boucle locale,
/// elle reste fermée faute de TLS.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_remote_interface_is_opened_moved_and_closed() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "distante", Options::default()).await;
    tokio::spawn(auro_engine::remote::run(engine.clone()));
    let status = ok(&ep, &["remote"]).await;
    assert!(
        status.contains("coupée") && status.contains("127.0.0.1:7380"),
        "{status}"
    );
    assert!(status.contains("refusé"), "{status}");

    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let listen = format!("127.0.0.1:{port}");
    let opened = ok(&ep, &["remote", "enable", "--listen", &listen]).await;
    assert!(
        opened.contains(&format!("ouverte sur {listen}"))
            && opened.contains(&format!("http://{listen}")),
        "{opened}"
    );
    assert!(tokio::net::TcpStream::connect(&listen).await.is_ok());

    // Noms ajoutés : remplacés, vérifiés, effacés.
    let named = ok(&ep, &["remote", "hosts", "NAS.maison", "192.168.1.9"]).await;
    assert!(
        named.contains("Noms ajoutés : nas.maison, 192.168.1.9")
            && named.contains(&format!("http://nas.maison:{port}")),
        "{named}"
    );
    assert!(
        !auro(&ep, &["remote", "hosts", "pas un nom"])
            .await
            .status
            .success()
    );
    let cleared = ok(&ep, &["remote", "hosts", "--clear"]).await;
    assert!(!cleared.contains("Noms ajoutés"), "{cleared}");
    // Certificat fourni : chemins rendus absolus ; puis retour à celui du moteur.
    let provided = ok(
        &ep,
        &["remote", "cert", "--file", "c.pem", "--key", "k.pem"],
    )
    .await;
    let cert = std::path::absolute("c.pem").unwrap();
    assert!(
        provided.contains(&format!("Certificat fourni : {}", cert.display())),
        "{provided}"
    );
    let generated = ok(&ep, &["remote", "cert", "--generated"]).await;
    assert!(!generated.contains("Certificat fourni"), "{generated}");
    assert!(
        !auro(&ep, &["remote", "cert", "--file", "c.pem"])
            .await
            .status
            .success()
    );

    let private = ok(&ep, &["remote", "allow-private", "on"]).await;
    assert!(private.contains("permis"), "{private}");
    // Hors de la boucle locale : en TLS ; cette adresse n'est pas à la machine.
    let refused = ok(&ep, &["remote", "enable", "--listen", "192.0.2.10:7380"]).await;
    assert!(
        refused.contains("fermée") && refused.contains("écoute impossible"),
        "{refused}"
    );
    let closed = ok(&ep, &["remote", "disable"]).await;
    assert!(closed.contains("coupée"), "{closed}");
    let bad = auro(&ep, &["remote", "enable", "--listen", "pas-une-adresse"]).await;
    assert!(!bad.status.success());
    auro_engine::testing::stop(&engine).await;
}

/// `auro proxy` (F-07) : montré, choisi (mot de passe lu sur l'entrée standard), retiré ;
/// une adresse refusée ne change rien.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_proxy_is_shown_set_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "proxy", Options::default()).await;
    assert!(ok(&ep, &["proxy"]).await.contains("celui du système"));
    let set = ok(
        &ep,
        &[
            "proxy",
            "manual",
            "socks5://127.0.0.1:1080",
            "--except",
            "localhost,.lan",
        ],
    )
    .await;
    assert!(
        set.contains("socks5://127.0.0.1:1080") && set.contains("localhost, .lan"),
        "{set}"
    );
    // Avec un identifiant : le mot de passe par l'entrée standard, jamais affiché.
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_auro"));
    command
        .args([
            "--endpoint",
            &ep,
            "--no-start",
            "proxy",
            "manual",
            "http://127.0.0.1:3128",
        ])
        .args(["--user", "moi", "--password-stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped());
    let mut child = command.spawn().unwrap();
    use std::io::Write as _;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"secret-du-proxy\n")
        .unwrap();
    let out = tokio::task::spawn_blocking(move || child.wait_with_output().unwrap())
        .await
        .unwrap();
    let shown = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && shown.contains("coffre"), "{shown}");
    assert!(!shown.contains("secret-du-proxy"));
    let refused = auro(&ep, &["proxy", "manual", "ftp://p.lan:21"]).await;
    assert!(!refused.status.success());
    assert!(ok(&ep, &["proxy"]).await.contains("http://127.0.0.1:3128"));
    assert!(ok(&ep, &["proxy", "none"]).await.contains("aucun"));
    auro_engine::testing::stop(&engine).await;
}

/// `auro rules` (F-32, SPEC §7.21) : ajoutées, montrées, déplacées, désactivées, retirées ;
/// `auro get --auto` passe par le dossier des téléchargements et les règles, `-o` non.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rules_are_managed_and_auto_follows_them() {
    use std::sync::{Arc, Mutex};

    use auro_engine::testing::{FileSite, content, serve_file};
    let site = serve_file(Arc::new(Mutex::new(FileSite::new(5000))));
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "rules", Options::default()).await;
    let downloads = dir.path().join("dl");
    std::fs::create_dir_all(&downloads).unwrap();
    ok(&ep, &["dir", downloads.to_str().unwrap()]).await;
    assert!(ok(&ep, &["rules"]).await.contains("Aucune règle"));

    let added = ok(
        &ep,
        &[
            "rules",
            "add",
            "--name",
            "Images",
            "--type",
            "images,iso",
            "--folder",
            "Rangées/Images",
            "--rename",
            "{date}-{nom}.{ext}",
        ],
    )
    .await;
    assert!(
        added.contains("1. Images") && added.contains("type images, iso"),
        "{added}"
    );
    #[cfg(windows)]
    let program = r"C:\Outils\analyse.exe";
    #[cfg(not(windows))]
    let program = "/usr/bin/analyse";
    let added = ok(
        &ep,
        &[
            "rules",
            "add",
            "--name",
            "Tout",
            "--exec",
            program,
            "--arg",
            "--scan",
            "--arg",
            "{chemin}",
            "--timeout",
            "30",
            "--disabled",
        ],
    )
    .await;
    assert!(
        added.contains("2. Tout  [désactivée]") && added.contains("--scan {chemin} (délai 30 s)"),
        "{added}"
    );
    // Refusées : rien ne change.
    for bad in [
        &["rules", "add", "--folder", "../haut"][..],
        &["rules", "add", "--rename", "{inconnue}"],
        &["rules", "add", "--url-regex", "("],
        &["rules", "remove", "9"],
        &["rules", "enable", "inconnue"],
    ] {
        assert!(!auro(&ep, bad).await.status.success(), "{bad:?}");
    }
    let moved = ok(&ep, &["rules", "move", "Tout", "1"]).await;
    assert!(
        moved.contains("1. Tout") && moved.contains("2. Images"),
        "{moved}"
    );
    ok(&ep, &["rules", "enable", "1"]).await;
    let removed = ok(&ep, &["rules", "remove", "Tout"]).await;
    assert!(
        !removed.contains("Tout") && removed.contains("1. Images"),
        "{removed}"
    );

    // --auto : rangé par la règle ; -o : là où on le dit, sous le nom du serveur.
    let auto = ok(&ep, &["get", &site.url("/photo.png"), "--auto"]).await;
    let placed = downloads.join("Rangées").join("Images");
    let names: Vec<String> = std::fs::read_dir(&placed)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 1, "{names:?} ; {auto}");
    assert!(names[0].ends_with("-photo.png"), "{names:?}");
    assert_eq!(
        std::fs::read(placed.join(&names[0])).unwrap(),
        content(5000)
    );
    let here = dir.path().join("ici");
    std::fs::create_dir_all(&here).unwrap();
    ok(
        &ep,
        // Déjà dans la bibliothèque (F-46) : --force pour la télécharger de nouveau.
        &[
            "get",
            &site.url("/photo.png"),
            "-o",
            here.to_str().unwrap(),
            "--force",
        ],
    )
    .await;
    assert!(here.join("photo.png").is_file());
    assert!(
        !auro(&ep, &["get", &site.url("/x.png"), "--auto", "-o", "."])
            .await
            .status
            .success()
    );
    auro_engine::testing::stop(&engine).await;
}

/// `auro diagnostic` (N-12) : le rapport et les journaux nettoyés, montrés ; enregistrés
/// en archive avec --save, jamais par-dessus un fichier. `auro config logs.level`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_diagnostic_is_shown_then_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "diagnostic", Options::default()).await;
    let set = ok(&ep, &["config", "logs.level", "debug"]).await;
    assert!(set.contains("debug"), "{set}");
    let shown = ok(&ep, &["diagnostic"]).await;
    assert!(
        shown.contains("Rapport")
            && shown.contains("\"logs.level\": \"debug\"")
            && shown.contains("--save"),
        "{shown}"
    );
    let archive = dir.path().join("diagnostic.zip");
    let archive_text = archive.to_string_lossy().into_owned();
    let saved = ok(&ep, &["diagnostic", "--save", &archive_text]).await;
    assert!(saved.contains("Enregistré"), "{saved}");
    assert!(archive.is_file());
    let again = auro(&ep, &["diagnostic", "--save", &archive_text]).await;
    assert!(!again.status.success(), "jamais par-dessus un fichier");
    auro_engine::testing::stop(&engine).await;
}

/// `auro plugin` (SPEC §7.20) : permissions montrées avant toute installation, installé
/// avec --yes, liens d'une page, ajout direct d'une page, ajout de liens choisis, retrait.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plugins_are_shown_installed_used_and_removed() {
    use auro_engine::testing::plugin_files::{fetch_call, packed, plugin};

    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "plugins", Options::default()).await;
    let server = auro_engine::testing::serve(|request| {
        auro_engine::testing::reply(
            if request.path == "/page" {
                "200 OK"
            } else {
                "404 Not Found"
            },
            &[("Content-Length", "0")],
            b"",
        )
    });
    let addr: std::net::SocketAddr = server.base.trim_start_matches("http://").parse().unwrap();
    engine.plugins_resolve_to("fichiers.exemple", addr);
    engine.plugins_resolve_to("multi.exemple", addr);
    let manifest = |id: &str, site: &str| {
        format!(
            r#"{{"abi": 1, "id": "{id}", "name": "{id}", "version": "1", "sites": ["{site}"], "fetch": ["{site}"]}}"#
        )
    };
    let page = r#"{"url": "http://fichiers.exemple/page"}"#;
    let one = r#"{"links": [{"url": "https://cdn.exemple/f.iso", "name": "f.iso", "size": 2048}]}"#;
    let single = plugin(
        &manifest("org.essai.un", "fichiers.exemple"),
        &[one, page],
        &format!("(drop {}) {}", fetch_call(1, page), packed(0, one)),
        "",
    );
    let two = r#"{"links": [{"url": "https://cdn.exemple/a.iso", "name": "a.iso"},
        {"url": "https://cdn.exemple/b.iso", "name": "b.iso"}]}"#;
    let several = plugin(
        &manifest("org.essai.deux", "multi.exemple"),
        &[two],
        &packed(0, two),
        "",
    );
    let (file_one, file_two) = (dir.path().join("un.wasm"), dir.path().join("deux.wasm"));
    std::fs::write(&file_one, single).unwrap();
    std::fs::write(&file_two, several).unwrap();
    let path = |p: &Path| p.to_string_lossy().into_owned();

    // Montré, pas installé sans --yes.
    let shown = ok(&ep, &["plugin", "install", &path(&file_one)]).await;
    assert!(
        shown.contains("Pages prises en charge : fichiers.exemple")
            && shown.contains("Empreinte SHA-256")
            && shown.contains("--yes"),
        "{shown}"
    );
    assert!(ok(&ep, &["plugin", "list"]).await.contains("Aucun plugin."));
    for file in [&file_one, &file_two] {
        let done = ok(&ep, &["plugin", "install", &path(file), "--yes"]).await;
        assert!(done.contains("Installé et activé"), "{done}");
    }
    let listed = ok(&ep, &["plugin", "list"]).await;
    assert!(
        listed.contains("org.essai.un") && listed.contains("org.essai.deux"),
        "{listed}"
    );

    let links = ok(&ep, &["plugin", "resolve", "https://multi.exemple/x"]).await;
    assert!(
        links.contains("0. a.iso") && links.contains("1. b.iso"),
        "{links}"
    );
    let dest = dir.path().join("dl");
    std::fs::create_dir_all(&dest).unwrap();
    // Ajout direct : un lien, gardé ; plusieurs, refusé avec la marche à suivre.
    let added = ok(
        &ep,
        &[
            "add",
            "http://fichiers.exemple/page",
            "-o",
            &path(&dest),
            "--paused",
        ],
    )
    .await;
    assert!(!added.is_empty(), "{added}");
    let refused = auro(&ep, &["add", "https://multi.exemple/x", "-o", &path(&dest)]).await;
    let (_, stderr) = text(&refused);
    assert!(
        !refused.status.success() && stderr.contains("auro plugin resolve"),
        "{stderr}"
    );
    let picked = ok(
        &ep,
        &[
            "plugin",
            "add",
            "https://multi.exemple/x",
            "--select",
            "1",
            "-o",
            &path(&dest),
            "--paused",
        ],
    )
    .await;
    assert!(picked.contains("Ajouté : lien 1"), "{picked}");
    let tasks = ok(&ep, &["list"]).await;
    assert!(
        tasks.contains("f.iso") && tasks.contains("b.iso") && !tasks.contains("a.iso"),
        "{tasks}"
    );

    assert!(
        ok(&ep, &["plugin", "disable", "org.essai.deux"])
            .await
            .contains("désactivé")
    );
    assert!(ok(&ep, &["plugin", "list"]).await.contains(", désactivé"));
    ok(&ep, &["plugin", "remove", "org.essai.deux"]).await;
    assert!(
        !ok(&ep, &["plugin", "list"])
            .await
            .contains("org.essai.deux")
    );
    assert!(
        !auro(&ep, &["plugin", "remove", "org.essai.deux"])
            .await
            .status
            .success()
    );
    auro_engine::testing::stop(&engine).await;
}

/// Audit C7, C9, C11, C12 : refus immédiats, adresse affichée sans mot de passe, tâche
/// retirée pendant le suivi, codes de sortie.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refusals_addresses_and_exit_codes() {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use auro_engine::testing::{FileSite, serve_file};
    let dir = tempfile::tempdir().unwrap();

    // C7 : un point d'accès d'essai sans base est refusé tout de suite, sans attendre
    // `aurod` (qui refuserait de démarrer).
    let lonely = endpoint(dir.path(), "sans-base");
    let started = Instant::now();
    let out = auro(&lonely, &["engine", "start"]).await;
    let (_, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("engine start --db <base>"), "{stderr}");
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "{:?}",
        started.elapsed()
    );

    let (engine, ep) = serve(dir.path(), "codes", Options::default()).await;
    let dest = dir.path().join("dl");
    std::fs::create_dir_all(&dest).unwrap();
    let dest = dest.to_str().unwrap();

    // C9 : un identifiant inconnu est refusé au lieu d'être attendu pour toujours.
    let (status, stderr) = ended(watcher(&ep, "inconnue")).await;
    assert_eq!(status, Some(1), "{stderr}");
    assert!(stderr.contains("tâche inconnue : inconnue"), "{stderr}");

    // C11 : le mot de passe d'une adresse n'est jamais affiché.
    let added = ok(
        &ep,
        &[
            "add",
            "ftp://moi:secret@127.0.0.1:9/f.bin",
            "-o",
            dest,
            "--paused",
        ],
    )
    .await;
    assert!(!added.contains("secret"), "{added}");
    assert!(added.contains("ftp://127.0.0.1:9/f.bin"), "{added}");

    // C12 : un Metalink en partie refusé ajoute le reste, et sort en échec (1).
    let site = serve_file(Arc::new(Mutex::new(FileSite::new(1000))));
    std::fs::write(Path::new(dest).join("pris"), b"un fichier, pas un dossier").unwrap();
    let doc = format!(
        r#"<?xml version="1.0"?>
<metalink xmlns="urn:ietf:params:xml:ns:metalink">
  <file name="a.bin"><url>{}</url></file>
  <file name="pris/b.bin"><url>{}</url></file>
</metalink>"#,
        site.url("/a.bin"),
        site.url("/b.bin"),
    );
    let file = dir.path().join("part.meta4");
    std::fs::write(&file, doc).unwrap();
    let out = auro(
        &ep,
        &["add", file.to_str().unwrap(), "-o", dest, "--paused"],
    )
    .await;
    let (stdout, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stdout}\n{stderr}");
    assert!(stdout.contains("a.bin"), "{stdout}");
    assert!(stderr.contains("refusé : pris/b.bin"), "{stderr}");
    assert!(stderr.contains("1 fichier(s) refusé(s)"), "{stderr}");

    // Une tâche annulée pendant le suivi l'arrête normalement (code 0). Adresse
    // injoignable : la tâche reste en cours (nouvelles tentatives).
    let added = ok(&ep, &["add", "http://127.0.0.1:9/attente.bin", "-o", dest]).await;
    let id = added.split_whitespace().next().unwrap().to_owned();
    let watch = watcher(&ep, &id);
    tokio::time::sleep(Duration::from_secs(3)).await;
    let cancelled = auro(&ep, &["cancel", &id]).await;
    let (status, stderr) = ended(watch).await;
    assert!(cancelled.status.success(), "{:?}", text(&cancelled));
    assert_eq!(status, Some(0), "{stderr}");
    assert!(stderr.contains("cancelled"), "{stderr}");

    // C12 : Ctrl-C (SIGINT) pendant le suivi : code 130.
    #[cfg(unix)]
    {
        let added = ok(&ep, &["add", "http://127.0.0.1:9/ctrl-c.bin", "-o", dest]).await;
        let id = added.split_whitespace().next().unwrap().to_owned();
        let child = watcher(&ep, &id);
        tokio::time::sleep(Duration::from_secs(3)).await;
        let sent = std::process::Command::new("kill")
            .args(["-INT", &child.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success());
        let (status, stderr) = ended(child).await;
        assert_eq!(status, Some(130), "{stderr}");
    }
    auro_engine::testing::stop(&engine).await;
}

/// Déjà téléchargé (F-46, SPEC §7.23) : la même adresse est refusée (code 1), avec le
/// fichier et `--force` ; `--force` la télécharge ; un fichier de même nom et de même taille
/// venu d'une autre adresse s'arrête avant de télécharger ; `auro history --duplicates`
/// montre les copies.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn already_downloaded_files_are_refused_unless_forced() {
    use std::sync::{Arc, Mutex};

    use auro_engine::testing::{FileSite, serve_file};
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "doublons", Options::default()).await;
    let site = serve_file(Arc::new(Mutex::new(FileSite::new(4096))));
    let dest = dir.path().join("dl");
    std::fs::create_dir_all(&dest).unwrap();
    let dest = dest.to_str().unwrap();
    let url = site.url("/doc.pdf");
    ok(&ep, &["get", &url, "-o", dest]).await;

    let out = auro(&ep, &["get", &url, "-o", dest]).await;
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{stdout}
{stderr}"
    );
    assert!(
        stderr.contains("déjà dans la bibliothèque") && stderr.contains("--force"),
        "{stderr}"
    );
    assert!(stderr.contains("doc.pdf"), "{stderr}");
    ok(&ep, &["get", &url, "-o", dest, "--force"]).await;

    let out = auro(&ep, &["get", &site.url("/copie/doc.pdf"), "-o", dest]).await;
    let (stdout, stderr) = text(&out);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{stdout}
{stderr}"
    );
    assert!(
        stderr.contains("même nom et de même taille") && stderr.contains("auro resume"),
        "{stderr}"
    );

    let shown = ok(&ep, &["history", "--duplicates"]).await;
    assert!(
        shown.contains("doc.pdf") && shown.contains("doc (1).pdf"),
        "{shown}"
    );
    // Recherche à syntaxe (phase 9, SPEC §7.23), lue par le moteur.
    let shown = ok(&ep, &["history", "doublon", "type:document", "ext:PDF"]).await;
    assert!(
        shown.contains("doc.pdf") && shown.contains("doc (1).pdf"),
        "{shown}"
    );
    let shown = ok(&ep, &["history", "doc -doublon"]).await;
    assert!(!shown.contains("doc.pdf"), "{shown}");
    let shown = ok(&ep, &["history", "ext:iso", "--duplicates"]).await;
    assert!(!shown.contains("doc"), "{shown}");

    // Une entrée retirée par ses derniers caractères (phase 10) : son fichier reste.
    let copy = engine
        .history(auro_engine::store::history::HistoryFilter::default())
        .await
        .unwrap()
        .into_iter()
        .find(|h| h.display_name == "doc (1).pdf")
        .unwrap();
    let short = &copy.id[copy.id.len() - 8..];
    let shown = ok(&ep, &["history", "remove", short]).await;
    assert!(shown.contains("retirée de la bibliothèque"), "{shown}");
    let shown = ok(&ep, &["history"]).await;
    assert!(
        shown.contains("doc.pdf") && !shown.contains("doc (1).pdf"),
        "{shown}"
    );
    assert!(Path::new(copy.final_path.as_deref().unwrap()).exists());
    let out = auro(&ep, &["history", "remove", short]).await;
    let (_, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("aucune entrée"), "{stderr}");
    auro_engine::testing::stop(&engine).await;
}

/// `auro extract` par le moteur (SPEC §7.28) : l'archive d'une tâche, puis celle d'une
/// entrée de la bibliothèque, extraites à côté d'elles sans rien remplacer ; liste et
/// annulation.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn archives_are_extracted_by_the_engine() {
    use std::io::Write as _;

    let zip = {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        w.start_file("a.txt", options).unwrap();
        w.write_all(b"premier").unwrap();
        w.start_file("sous/b.txt", options).unwrap();
        w.write_all(b"second").unwrap();
        w.finish().unwrap().into_inner()
    };
    let (server, _) = auro_engine::testing::serve_bytes(zip, true);
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "extraction", Options::default()).await;
    let dest = dir.path().join("dl");
    std::fs::create_dir_all(&dest).unwrap();
    ok(
        &ep,
        &[
            "get",
            &server.url("/photos.zip"),
            "-o",
            dest.to_str().unwrap(),
        ],
    )
    .await;
    let entry = engine
        .history(auro_engine::store::history::HistoryFilter::default())
        .await
        .unwrap()
        .into_iter()
        .find(|h| h.display_name == "photos.zip")
        .unwrap();
    let task = entry.task_id.clone().unwrap();

    let shown = ok(&ep, &["extract", &task]).await;
    assert!(
        shown.contains("Extrait : ") && shown.contains("photos"),
        "{shown}"
    );
    assert!(shown.contains("2 fichier(s)"), "{shown}");
    assert_eq!(
        std::fs::read(dest.join("photos").join("sous").join("b.txt")).unwrap(),
        b"second"
    );
    let shown = ok(&ep, &["extract", &entry.id, "--history"]).await;
    assert!(shown.contains("photos (1)"), "{shown}");
    assert!(dest.join("photos (1)").join("a.txt").is_file());
    let shown = ok(&ep, &["extract", "--list"]).await;
    assert!(shown.contains("Aucune extraction"), "{shown}");

    let out = auro(&ep, &["extract", "--cancel", "inconnue"]).await;
    let (_, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("EXTRACT_NOT_FOUND"), "{stderr}");
    let out = auro(&ep, &["extract", &task, "--history", "--file", "0"]).await;
    assert_eq!(out.status.code(), Some(1));
    let out = auro(&ep, &["extract"]).await;
    assert_eq!(out.status.code(), Some(2), "cible exigée");
    auro_engine::testing::stop(&engine).await;
}

/// Petite archive ZIP de deux fichiers.
fn two_file_zip() -> Vec<u8> {
    use std::io::Write as _;
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    w.start_file("a.txt", options).unwrap();
    w.write_all(b"premier").unwrap();
    w.start_file("sous/b.txt", options).unwrap();
    w.write_all(b"second").unwrap();
    w.finish().unwrap().into_inner()
}

/// Noms des fichiers d'un dossier, triés ; vide s'il n'existe pas.
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// `auro rules add --extract --trash-archive` (SPEC §7.28, lot 3) : une archive ajoutée
/// avec --auto est extraite puis mise à la corbeille par sa règle ; `auro extract --trash`
/// par le moteur et sans moteur. Corbeilles d'essai seulement.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rule_extracts_and_extract_trashes_the_archive() {
    let (server, _) = auro_engine::testing::serve_bytes(two_file_zip(), true);
    let dir = tempfile::tempdir().unwrap();
    let engine_trash = dir.path().join("corbeille-moteur");
    let options = Options {
        recycle: auro_engine::recycle::Recycle::Folder(engine_trash.clone()),
        ..Options::default()
    };
    let (engine, ep) = serve(dir.path(), "regle-extraction", options).await;
    let downloads = dir.path().join("dl");
    std::fs::create_dir_all(&downloads).unwrap();
    ok(&ep, &["dir", downloads.to_str().unwrap()]).await;

    let out = auro(&ep, &["rules", "add", "--trash-archive"]).await;
    assert_eq!(out.status.code(), Some(2), "--trash-archive sans --extract");
    let added = ok(
        &ep,
        &[
            "rules",
            "add",
            "--name",
            "Archives",
            "--type",
            "compressed",
            "--extract",
            "--trash-archive",
        ],
    )
    .await;
    assert!(
        added.contains("extraire l'archive, puis la mettre à la corbeille"),
        "{added}"
    );
    // Déplacer la règle la reprend telle quelle (`rules.set` reçoit `extract`).
    ok(&ep, &["rules", "disable", "Archives"]).await;
    let shown = ok(&ep, &["rules", "enable", "Archives"]).await;
    assert!(shown.contains("puis la mettre à la corbeille"), "{shown}");

    let got = ok(&ep, &["get", &server.url("/photos.zip"), "--auto"]).await;
    assert_eq!(
        std::fs::read(downloads.join("photos").join("sous").join("b.txt")).unwrap(),
        b"second",
        "{got}"
    );
    assert!(!downloads.join("photos.zip").exists());
    assert_eq!(names_in(&engine_trash), ["photos.zip"]);

    // À la demande, par le moteur : règle retirée, archive gardée puis mise à la corbeille.
    ok(&ep, &["rules", "remove", "Archives"]).await;
    let here = dir.path().join("ici");
    std::fs::create_dir_all(&here).unwrap();
    ok(
        &ep,
        &[
            "get",
            &server.url("/autre.zip"),
            "-o",
            here.to_str().unwrap(),
            "--force",
        ],
    )
    .await;
    assert!(here.join("autre.zip").is_file());
    let task = engine
        .history(auro_engine::store::history::HistoryFilter::default())
        .await
        .unwrap()
        .into_iter()
        .find(|h| h.display_name == "autre.zip")
        .and_then(|h| h.task_id)
        .unwrap();
    let shown = ok(&ep, &["extract", &task, "--trash"]).await;
    assert!(shown.contains("Archive mise à la corbeille."), "{shown}");
    assert!(here.join("autre").join("a.txt").is_file());
    assert!(!here.join("autre.zip").exists());
    assert_eq!(names_in(&engine_trash), ["autre.zip", "photos.zip"]);

    // Sans moteur : la corbeille d'essai donnée à la CLI.
    let cli_trash = dir.path().join("corbeille-cli");
    let local = dir.path().join("local.zip");
    std::fs::write(&local, two_file_zip()).unwrap();
    let out = auro_trash(
        &ep,
        &["extract", local.to_str().unwrap(), "--trash"],
        &cli_trash,
    )
    .await;
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stdout}{stderr}");
    assert!(stdout.contains("Archive mise à la corbeille."), "{stdout}");
    assert!(
        dir.path()
            .join("local")
            .join("sous")
            .join("b.txt")
            .is_file()
    );
    assert_eq!(names_in(&cli_trash), ["local.zip"]);

    // Un fichier laissé de côté : l'archive est gardée (audit de la phase 10, Q1).
    let partial = dir.path().join("partiel.zip");
    std::fs::write(&partial, encrypted_fixture("mixed.zip")).unwrap();
    let out = auro_trash(
        &ep,
        &[
            "extract",
            partial.to_str().unwrap(),
            "--no-password",
            "--trash",
        ],
        &cli_trash,
    )
    .await;
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stdout}{stderr}");
    assert!(
        stdout.contains("Archive gardée : 1 entrée(s) non extraite(s)."),
        "{stdout}"
    );
    assert!(partial.is_file());
    assert_eq!(names_in(&cli_trash), ["local.zip"]);

    for bad in [
        &["extract", "--list", "--trash"][..],
        &["extract", "--cancel", "x", "--trash"],
    ] {
        assert_eq!(auro(&ep, bad).await.status.code(), Some(2), "{bad:?}");
    }
    auro_engine::testing::stop(&engine).await;
}

/// `auro extract` d'une archive chiffrée sans moteur (SPEC §7.28, lot 2) : mot de passe par
/// l'entrée standard ; faux : rien d'écrit ; sans terminal ni option, ou `--no-password` :
/// fichiers chiffrés sautés, archive toute chiffrée refusée ; options incompatibles.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn encrypted_archives_are_extracted_with_their_password() {
    let dir = tempfile::tempdir().unwrap();
    let ep = endpoint(dir.path(), "chiffree");
    let seven = dir.path().join("protege.7z");
    std::fs::write(&seven, encrypted_fixture("header.7z")).unwrap();
    let mixed = dir.path().join("melange.zip");
    std::fs::write(&mixed, encrypted_fixture("mixed.zip")).unwrap();
    let seven = seven.to_str().unwrap();
    let mixed = mixed.to_str().unwrap();
    let leftovers = || {
        std::fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".auro-extract")
            })
            .count()
    };

    let out = auro_input(&ep, &["extract", seven, "--password-stdin"], "pas-le-bon\n").await;
    let (stdout, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stdout}{stderr}");
    assert!(stderr.contains("EXTRACT_BAD_PASSWORD"), "{stderr}");
    assert!(!stderr.contains("pas-le-bon") && !stdout.contains("pas-le-bon"));
    assert!(!dir.path().join("protege").exists());
    // Sans terminal ni option : tout est chiffré, refus.
    let out = auro(&ep, &["extract", seven]).await;
    let (_, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("EXTRACT_PASSWORD_NEEDED"), "{stderr}");
    assert!(stderr.contains("--password-stdin"), "{stderr}");

    let out = auro_input(
        &ep,
        &["extract", seven, "--password-stdin"],
        "secret-auro\n",
    )
    .await;
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stdout}{stderr}");
    assert!(!stdout.contains("secret-auro") && !stderr.contains("secret-auro"));
    let text_file =
        std::fs::read_to_string(dir.path().join("protege").join("lisez-moi.txt")).unwrap();
    assert!(text_file.starts_with("Ligne 1 : AuroDownloader"));

    // Un fichier en clair, un chiffré : sans mot de passe, le chiffré est sauté.
    for args in [
        vec!["extract", mixed],
        vec!["extract", mixed, "--no-password"],
    ] {
        let shown = ok(&ep, &args).await;
        assert!(
            shown.contains("1 fichier(s) chiffré(s) sauté(s)"),
            "{shown}"
        );
    }
    assert_eq!(
        std::fs::read(dir.path().join("melange").join("clair.txt")).unwrap(),
        b"en clair\n"
    );
    assert!(!dir.path().join("melange").join("lisez-moi.txt").exists());
    let out = auro_input(
        &ep,
        &["extract", mixed, "--password-stdin"],
        "secret-auro\n",
    )
    .await;
    assert!(out.status.success(), "{:?}", text(&out));
    assert!(
        dir.path()
            .join("melange (2)")
            .join("lisez-moi.txt")
            .is_file()
    );

    let out = auro_input(&ep, &["extract", mixed, "--password-stdin"], "\n").await;
    assert_eq!(out.status.code(), Some(1), "mot de passe vide");
    let out = auro(
        &ep,
        &["extract", mixed, "--password-stdin", "--no-password"],
    )
    .await;
    assert_eq!(out.status.code(), Some(2), "options incompatibles");
    assert_eq!(leftovers(), 0, "dossier temporaire laissé");
}

/// `auro extract <tâche>` d'une archive chiffrée par le moteur (SPEC §7.28, lot 2) : mot de
/// passe par l'entrée standard, faux puis juste ; sans lui, refus.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn encrypted_archives_are_extracted_by_the_engine() {
    let (server, _) = auro_engine::testing::serve_bytes(encrypted_fixture("header.7z"), true);
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "chiffree-moteur", Options::default()).await;
    let dest = dir.path().join("dl");
    std::fs::create_dir_all(&dest).unwrap();
    ok(
        &ep,
        &[
            "get",
            &server.url("/protege.7z"),
            "-o",
            dest.to_str().unwrap(),
        ],
    )
    .await;
    let entry = engine
        .history(auro_engine::store::history::HistoryFilter::default())
        .await
        .unwrap()
        .into_iter()
        .find(|h| h.display_name == "protege.7z")
        .unwrap();
    let task = entry.task_id.clone().unwrap();

    let out = auro(&ep, &["extract", &task]).await;
    let (_, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("EXTRACT_PASSWORD_NEEDED"), "{stderr}");
    let out = auro_input(&ep, &["extract", &task, "--password-stdin"], "pas-le-bon\n").await;
    let (_, stderr) = text(&out);
    assert_eq!(out.status.code(), Some(1), "{stderr}");
    assert!(stderr.contains("EXTRACT_BAD_PASSWORD"), "{stderr}");
    assert!(!dest.join("protege").exists());
    let out = auro_input(
        &ep,
        &["extract", &entry.id, "--history", "--password-stdin"],
        "secret-auro\n",
    )
    .await;
    let (stdout, stderr) = text(&out);
    assert!(out.status.success(), "{stdout}{stderr}");
    assert!(stdout.contains("Extrait : "), "{stdout}");
    assert!(
        dest.join("protege")
            .join("docs")
            .join("petit.bin")
            .is_file()
    );
    auro_engine::testing::stop(&engine).await;
}

/// `auro watch <id>` lancé à part, sa sortie d'erreur gardée.
fn watcher(ep: &str, id: &str) -> std::process::Child {
    std::process::Command::new(env!("CARGO_BIN_EXE_auro"))
        .args(["--endpoint", ep, "--no-start", "watch", id])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap()
}

/// Code de sortie et sortie d'erreur d'un suivi ; jamais d'attente sans fin : au-delà de
/// 20 s, il est tué (code absent) et le test échoue sur son code.
async fn ended(mut child: std::process::Child) -> (Option<i32>, String) {
    use std::io::Read;
    let mut status = None;
    for _ in 0..200 {
        status = child.try_wait().unwrap();
        if status.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut stderr);
    }
    (status.and_then(|s| s.code()), stderr)
}

/// `auro … | head` (essai de migration de la porte de la phase 9) : une sortie fermée avant
/// la fin arrête la CLI sans message, code 141, au lieu d'une panique « Broken pipe ».
#[test]
fn a_closed_output_stops_quietly() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("grand.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let options =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for i in 0..5000 {
        w.start_file(
            format!("dossier/sous-dossier/fichier-{i:05}-au-nom-assez-long.txt"),
            options,
        )
        .unwrap();
        w.write_all(b"x").unwrap();
    }
    w.finish().unwrap();
    let ep = endpoint(dir.path(), "tuyau");
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_auro"))
        .args(["--endpoint", &ep, "--no-start", "archive", "--all"])
        .arg(&path)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // Le début lu, puis la sortie fermée, comme `head`.
    let mut start = [0u8; 100];
    child.stdout.take().unwrap().read_exact(&mut start).unwrap();
    let out = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(141), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
}

/// Rangement selon l'âge (SPEC §7.33) : règle ajoutée, fichier à venir montré, gardé ;
/// demandes incomplètes refusées avant le moteur.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn old_files_are_listed_and_kept() {
    use std::sync::{Arc, Mutex};

    use auro_engine::testing::{FileSite, serve_file};
    let site = serve_file(Arc::new(Mutex::new(FileSite::new(5000))));
    let dir = tempfile::tempdir().unwrap();
    let (engine, ep) = serve(dir.path(), "tidy", Options::default()).await;
    let downloads = dir.path().join("dl");
    std::fs::create_dir_all(&downloads).unwrap();
    ok(&ep, &["dir", downloads.to_str().unwrap()]).await;
    assert!(ok(&ep, &["tidy"]).await.contains("Aucun fichier à ranger"));
    for bad in [
        &["rules", "add", "--after-days", "3"][..],
        &["rules", "add", "--then-trash"],
        &["rules", "add", "--archive-to", "X"],
        &[
            "rules",
            "add",
            "--after-days",
            "3",
            "--then-trash",
            "--archive-to",
            "X",
        ],
        &["rules", "add", "--after-days", "0", "--then-trash"],
    ] {
        assert!(!auro(&ep, bad).await.status.success(), "{bad:?}");
    }
    let shown = ok(
        &ep,
        &[
            "rules",
            "add",
            "--name",
            "Vieux",
            "--after-days",
            "30",
            "--archive-to",
            "Archives",
        ],
    )
    .await;
    assert!(
        shown.contains("après 30 jours : déplacer vers Archives"),
        "{shown}"
    );
    ok(&ep, &["get", &site.url("/vieux.bin"), "--auto"]).await;
    let shown = ok(&ep, &["tidy"]).await;
    assert!(
        shown.contains("À venir :") && shown.contains("vieux.bin") && shown.contains("Archives"),
        "{shown}"
    );
    let listed: serde_json::Value =
        serde_json::from_str(&ok(&ep, &["tidy", "show", "--json"]).await).unwrap();
    let id = listed["waiting"][0]["tidyId"].as_str().unwrap();
    assert!(
        !auro(&ep, &["tidy", "keep", "inconnu1"])
            .await
            .status
            .success()
    );
    let kept = ok(&ep, &["tidy", "keep", &id[id.len() - 8..]]).await;
    assert!(kept.contains("vieux.bin : gardé"), "{kept}");
    let shown = ok(&ep, &["tidy"]).await;
    assert!(shown.contains("laissé : gardé à votre demande"), "{shown}");
    assert!(!auro(&ep, &["tidy", "keep", id]).await.status.success());
    auro_engine::testing::stop(&engine).await;
}
