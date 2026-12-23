//! Tests de l'extraction : la réponse de yt-dlp lue, ses erreurs nettoyées, et un faux
//! yt-dlp (`testing::tools::fake_ytdlp`) pour le lancement.

use serde_json::json;

use super::*;
use crate::testing::tools::fake_ytdlp;

/// Réponse de `yt-dlp -J` réduite à ce que le moteur lit, sur le modèle d'une vraie page
/// (vidéo et audio séparés, HLS, DRM, sous-titres).
fn sample() -> Value {
    json!({
        "_type": "video",
        "id": "abc",
        "title": "Un film libre",
        "duration": 596.5,
        "extractor": "peertube",
        "extractor_key": "PeerTube",
        "thumbnail": "https://exemple.org/vignette.jpg",
        "subtitles": {
            "fr": [{"ext": "vtt", "url": "https://exemple.org/fr.vtt"}],
            "en": [{"ext": "vtt", "url": "https://exemple.org/en.vtt"}],
            // Seulement en HLS : le moteur ne sait pas le télécharger, il n'est pas proposé.
            "es": [{"ext": "vtt", "url": "https://exemple.org/es.m3u8",
                    "protocol": "m3u8_native"}]
        },
        "automatic_captions": {"de": [{"ext": "vtt", "url": "https://exemple.org/de.vtt"}]},
        "formats": [
            {"format_id": "a1", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2",
             "tbr": 128.0, "filesize": 9_000_000, "protocol": "https",
             "url": "https://exemple.org/a1"},
            {"format_id": "v720", "ext": "mp4", "vcodec": "avc1.64001f", "acodec": "none",
             "width": 1280, "height": 720, "fps": 25.0, "tbr": 2500.0,
             "filesize_approx": 180_000_000.0, "protocol": "https", "format_note": "720p"},
            {"format_id": "hls-1080", "ext": "mp4", "vcodec": "avc1", "acodec": "mp4a.40.2",
             "width": 1920, "height": 1080, "protocol": "m3u8_native"},
            {"format_id": "drm", "ext": "mp4", "vcodec": "avc1", "acodec": "mp4a",
             "protocol": "https", "has_drm": "maybe"},
            {"ext": "mp4", "protocol": "https"}
        ]
    })
}

#[test]
fn a_ytdlp_answer_is_read() {
    let probe = parse_probe(&sample()).unwrap();
    assert_eq!(probe.title, "Un film libre");
    assert_eq!(probe.duration_s, Some(596.5));
    assert_eq!(probe.extractor.as_deref(), Some("PeerTube"));
    assert_eq!(
        probe.subtitles,
        ["en", "fr"],
        "sans les sous-titres automatiques"
    );
    assert_eq!(
        probe.formats.len(),
        4,
        "un format sans identifiant est écarté"
    );
    let audio = &probe.formats[0];
    assert_eq!(audio.vcodec, None);
    assert_eq!(audio.acodec.as_deref(), Some("mp4a.40.2"));
    assert_eq!(
        (audio.filesize, audio.filesize_approx),
        (Some(9_000_000), false)
    );
    let video = &probe.formats[1];
    assert_eq!((video.width, video.height), (Some(1280), Some(720)));
    assert_eq!(video.acodec, None);
    assert_eq!(
        (video.filesize, video.filesize_approx),
        (Some(180_000_000), true)
    );
    assert_eq!(video.note.as_deref(), Some("720p"));
    assert_eq!(probe.formats[2].protocol, "m3u8_native");
    assert!(!probe.formats[2].drm);
    assert!(probe.formats[3].drm, "« maybe » compte comme protégé");
}

/// Sous-titres (F-24) : `.srt` préféré, puis WebVTT ; formats propres à un site, HLS et
/// codes de langue étranges écartés ; texte donné en ligne accepté ; en-têtes du format,
/// sinon de la page.
#[test]
fn subtitles_are_picked_by_format_and_protocol() {
    let answer = json!({
        "title": "t", "format_id": "0", "ext": "mp4", "protocol": "https",
        "url": "https://exemple.org/v.mp4",
        "http_headers": {"User-Agent": "ua-page"},
        "subtitles": {
            "fr": [{"ext": "json3", "url": "https://exemple.org/fr.json3"},
                   {"ext": "vtt", "url": "https://exemple.org/fr.vtt"},
                   {"ext": "srt", "url": "https://exemple.org/fr.srt",
                    "http_headers": {"User-Agent": "ua-sous-titre"}}],
            "en": [{"ext": "vtt", "url": "https://exemple.org/en.vtt"}],
            "de": [{"ext": "srt", "data": "1\n00:00:00,000 --> 00:00:01,000\nHallo\n"}],
            "es": [{"ext": "vtt", "url": "https://exemple.org/es.m3u8",
                    "protocol": "m3u8_native"}],
            "it": [{"ext": "srv3", "url": "https://exemple.org/it.srv3"}],
            "pt": [{"ext": "vtt", "url": "ftp://exemple.org/pt.vtt"}],
            "../x": [{"ext": "vtt", "url": "https://exemple.org/x.vtt"}]
        }
    });
    let resolution = parse_resolution(&answer).unwrap();
    let mut got: Vec<(String, String)> = resolution
        .subtitles
        .iter()
        .map(|s| (s.language.clone(), s.ext.clone()))
        .collect();
    got.sort();
    assert_eq!(
        got,
        [
            ("de".to_owned(), "srt".to_owned()),
            ("en".into(), "vtt".into()),
            ("fr".into(), "srt".into()),
        ]
    );
    let by = |lang: &str| {
        resolution
            .subtitles
            .iter()
            .find(|s| s.language == lang)
            .unwrap()
            .source
            .clone()
    };
    assert_eq!(
        by("fr"),
        SubtitleSource::Url {
            url: "https://exemple.org/fr.srt".into(),
            headers: vec![("User-Agent".into(), "ua-sous-titre".into())],
        }
    );
    assert_eq!(
        by("en"),
        SubtitleSource::Url {
            url: "https://exemple.org/en.vtt".into(),
            headers: vec![("User-Agent".into(), "ua-page".into())],
        },
        "en-têtes de la page"
    );
    assert!(matches!(by("de"), SubtitleSource::Data(t) if t.contains("Hallo")));
    // `media.probe` ne propose que les mêmes langues.
    assert_eq!(parse_probe(&answer).unwrap().subtitles, ["de", "en", "fr"]);
}

/// Audit V3 et V21 : une extension hostile ne sort jamais du dossier (elle devient `bin`),
/// et un flux n'est direct que si son adresse est en HTTP(S).
#[test]
fn hostile_extensions_and_non_http_streams_are_refused() {
    let answer = json!({
        "title": "t", "duration": 1.0,
        "requested_formats": [
            {"format_id": "v", "ext": "mp4/../../x", "vcodec": "avc1", "acodec": "none",
             "protocol": "https", "url": "https://exemple.org/v.mp4"},
            {"format_id": "a", "ext": "m4a", "vcodec": "none", "acodec": "mp4a",
             "protocol": "https", "url": "ftp://exemple.org/a.m4a"}
        ]
    });
    let resolution = parse_resolution(&answer).unwrap();
    assert_eq!(resolution.streams[0].ext, "bin");
    assert!(resolution.streams[0].direct);
    assert_eq!(resolution.streams[1].ext, "m4a");
    assert!(
        !resolution.streams[1].direct,
        "adresse FTP : pas une tâche interne"
    );
    for bad in ["", "a b", "trèslongueextension", "mp4\\x", ".mp4"] {
        let probe = parse_probe(&json!({"title": "t", "format_id": "0", "ext": bad,
                                        "protocol": "https"}))
        .unwrap();
        assert!(
            probe.formats[0].ext.is_empty() || probe.formats[0].ext == "bin",
            "{bad:?} → {}",
            probe.formats[0].ext
        );
    }
}

#[test]
fn a_single_format_video_and_a_playlist() {
    // Vidéo à format unique : décrite à la racine.
    let single = json!({"title": "t", "format_id": "0", "ext": "webm",
                        "vcodec": "vp9", "acodec": "opus", "protocol": "https"});
    let probe = parse_probe(&single).unwrap();
    assert_eq!(probe.formats.len(), 1);
    assert_eq!(probe.formats[0].ext, "webm");

    let playlist = json!({"_type": "playlist", "entries": []});
    assert!(matches!(
        parse_probe(&playlist),
        Err(ExtractError::Failed(_))
    ));
    assert!(matches!(
        parse_probe(&json!({"title": "rien"})),
        Err(ExtractError::Failed(_))
    ));
}

/// Réponse de `yt-dlp -J --flat-playlist` (SPEC §7.29) : `n` vidéos, sur le modèle d'une
/// liste PeerTube.
fn flat_playlist(n: usize) -> Value {
    let entries: Vec<Value> = (1..=n)
        .map(|i| {
            json!({"_type": "url", "ie_key": "PeerTube", "id": format!("v{i}"),
                   "url": format!("https://exemple.org/w/v{i}"),
                   "title": format!("Épisode {i}"), "duration": 60.0 * i as f64})
        })
        .collect();
    json!({"_type": "playlist", "id": "p1", "title": "Cours / partie 1",
           "extractor_key": "PeerTubePlaylist", "entries": entries})
}

#[test]
fn a_playlist_is_read_entry_by_entry() {
    // Fichiers d'un élément d'Internet Archive (essai réel du 2026-12-23) : chaque entrée
    // donne pour page celle de la liste ; son `url` (le fichier) la remplace. Une même page
    // deux fois : la première seule.
    let item = json!({"_type": "playlist", "title": "Elephants Dream",
        "webpage_url": "https://archive.org/details/ElephantsDream", "entries": [
        {"id": "ed/1", "url": "https://archive.org/download/ElephantsDream/ed_1024.avi",
         "webpage_url": "https://archive.org/details/ElephantsDream", "title": "Elephants Dream"},
        {"id": "ed/2", "url": "https://archive.org/download/ElephantsDream/ed_hd.avi",
         "webpage_url": "https://archive.org/details/ElephantsDream", "title": "Elephants Dream"},
        {"id": "ed/3", "url": "https://archive.org/download/ElephantsDream/ed_hd.avi",
         "webpage_url": "https://archive.org/details/ElephantsDream"},
        {"id": "ed/4", "url": "https://archive.org/details/ElephantsDream"}
    ]});
    let list = parse_playlist(&item).unwrap();
    let pages: Vec<(u32, &str)> = list
        .entries
        .iter()
        .map(|e| (e.index, e.page_url.as_str()))
        .collect();
    assert_eq!(
        pages,
        [
            (1, "https://archive.org/download/ElephantsDream/ed_1024.avi"),
            (2, "https://archive.org/download/ElephantsDream/ed_hd.avi"),
        ]
    );

    let list = parse_playlist(&flat_playlist(3)).unwrap();
    assert_eq!(list.title, "Cours / partie 1");
    // Le titre nettoyé nomme le sous-dossier : jamais de séparateur.
    assert!(!list.folder.contains('/'), "{}", list.folder);
    assert!(
        list.folder.starts_with("Cours _ partie 1"),
        "{}",
        list.folder
    );
    assert_eq!(list.extractor.as_deref(), Some("PeerTubePlaylist"));
    assert!(!list.truncated);
    assert_eq!(list.entries.len(), 3);
    assert_eq!(
        list.entries[1],
        Entry {
            index: 2,
            page_url: "https://exemple.org/w/v2".into(),
            title: Some("Épisode 2".into()),
            duration_s: Some(120.0),
        }
    );

    // Entrées sans page web ou listes imbriquées : ignorées, les rangs gardés ;
    // `webpage_url` passe avant `url` ; titre de contrôle nettoyé.
    let mixed = json!({"_type": "playlist", "title": "\u{7}  ", "entries": [
        {"url": "v1-sans-schema", "title": "a"},
        {"_type": "playlist", "url": "https://exemple.org/autre-liste"},
        {"url": "file:///etc/passwd"},
        {"url": "https://exemple.org/api/3", "webpage_url": "https://exemple.org/w/3",
         "title": "Trois\nlignes", "duration": -1.0},
        null
    ]});
    let list = parse_playlist(&mixed).unwrap();
    assert_eq!(list.title, "Liste de lecture");
    assert_eq!(list.folder, "Liste de lecture");
    assert_eq!(list.entries.len(), 1);
    assert_eq!(list.entries[0].index, 4);
    assert_eq!(list.entries[0].page_url, "https://exemple.org/w/3");
    assert_eq!(list.entries[0].title.as_deref(), Some("Trois lignes"));
    assert_eq!(list.entries[0].duration_s, None);

    // Sans vidéo : refusée.
    assert!(matches!(
        parse_playlist(&json!({"_type": "playlist", "entries": [{"url": "x"}]})),
        Err(ExtractError::Failed(_))
    ));
    assert!(matches!(
        parse_playlist(&json!({"_type": "playlist"})),
        Err(ExtractError::Failed(_))
    ));
}

#[test]
fn a_long_playlist_is_cut_at_two_hundred() {
    // yt-dlp en rend une de plus que la limite : la liste est coupée.
    let list = parse_playlist(&flat_playlist(MAX_PLAYLIST + 1)).unwrap();
    assert_eq!(list.entries.len(), MAX_PLAYLIST);
    assert_eq!(list.entries.last().unwrap().index, MAX_PLAYLIST as u32);
    assert!(list.truncated);
    // Exactement la limite : complète, sauf si yt-dlp annonce plus.
    let mut exact = flat_playlist(MAX_PLAYLIST);
    assert!(!parse_playlist(&exact).unwrap().truncated);
    exact["playlist_count"] = json!(450);
    assert!(parse_playlist(&exact).unwrap().truncated);
    // Titres et dossier bornés.
    let long = json!({"_type": "playlist", "title": "é".repeat(500),
                      "entries": [{"url": "https://exemple.org/w/1", "title": "x".repeat(500)}]});
    let list = parse_playlist(&long).unwrap();
    assert_eq!(list.title.chars().count(), 200);
    assert_eq!(list.folder.chars().count(), 100);
    assert_eq!(list.entries[0].title.as_ref().unwrap().len(), 200);
}

#[tokio::test]
async fn a_playlist_is_described_only_when_asked() {
    let dir = tempfile::tempdir().unwrap();
    let ytdlp = fake_ytdlp(dir.path(), &flat_playlist(2).to_string(), "", 0, 0);
    let client = crate::net::Client::new().unwrap();
    let auth = PageAuth::default();
    let page = Page {
        // Adresse de la barre quand la liste joue (PeerTube) : `playlistPosition` en plus.
        url: "https://exemple.org/w/p/p1?playlistPosition=3",
        auth: &auth,
        cookie_dir: dir.path(),
    };
    // Sans `playlist` : refusée comme avant (clients de la version 1).
    let err = probe(&ytdlp, &client, page, PROBE_TIMEOUT)
        .await
        .unwrap_err();
    assert_eq!(err, playlist_refused());
    let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
    assert!(!args.contains("--flat-playlist"), "{args}");
    assert!(
        args.contains("playlistPosition=3"),
        "adresse gardée hors liste : {args}"
    );
    // Avec : lue sans décrire chaque vidéo, une de plus que la limite.
    let Described::Playlist(list) = describe(&ytdlp, &client, page, PROBE_TIMEOUT, true)
        .await
        .unwrap()
    else {
        panic!("une liste attendue");
    };
    assert_eq!(list.entries.len(), 2);
    let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
    for wanted in ["--flat-playlist", "--playlist-end", "201", "--no-playlist"] {
        assert!(args.contains(wanted), "{wanted} absent : {args}");
    }
    // yt-dlp reçoit la liste sans `playlistPosition`, qu'il prendrait dans son identifiant.
    assert!(!args.contains("playlistPosition"), "{args}");
    assert!(
        args.trim_end().ends_with("https://exemple.org/w/p/p1"),
        "{args}"
    );
    // Une vidéo, même avec `playlist` : décrite comme avant.
    let video_dir = tempfile::tempdir().unwrap();
    let ytdlp = fake_ytdlp(video_dir.path(), &sample().to_string(), "", 0, 0);
    let page = Page {
        cookie_dir: video_dir.path(),
        ..page
    };
    assert!(matches!(
        describe(&ytdlp, &client, page, PROBE_TIMEOUT, true).await,
        Ok(Described::Video(p)) if p.title == "Un film libre"
    ));
}

#[test]
fn the_position_in_a_peertube_list_is_dropped() {
    let cases = [
        (
            "https://framatube.org/w/p/d8ca79f9?playlistPosition=1",
            Some("https://framatube.org/w/p/d8ca79f9"),
        ),
        (
            "https://tube.example/videos/watch/playlist/abc?playlistPosition=4&start=10",
            Some("https://tube.example/videos/watch/playlist/abc?start=10"),
        ),
        // Sans le paramètre, ou hors d'une liste PeerTube : adresse passée telle quelle.
        ("https://framatube.org/w/p/d8ca79f9", None),
        ("https://framatube.org/w/p/d8ca79f9?start=10", None),
        ("https://exemple.org/watch?playlistPosition=1", None),
        ("https://exemple.org/w/p/?playlistPosition=1", None),
        ("https://exemple.org/w/p/a/b?playlistPosition=1", None),
        ("pas une adresse", None),
    ];
    for (url, wanted) in cases {
        assert_eq!(peertube_list_address(url).as_deref(), wanted, "{url}");
    }
}

#[test]
fn error_messages_never_cite_an_address() {
    let stderr = b"WARNING: [generic] something\n\
        ERROR: [generic] Unable to download webpage: HTTP Error 404: Not Found \
        (caused by <HTTPError 404: https://secret.example/page?token=abc>)\n";
    let message = error_message(stderr);
    assert!(!message.contains("secret.example"), "{message}");
    assert!(!message.contains("token"), "{message}");
    assert!(message.contains("HTTP Error 404"), "{message}");
    assert!(message.contains("<adresse>"), "{message}");
    assert!(!message.starts_with("ERROR"), "{message}");
    // Sans ligne `ERROR:`, la dernière ligne ; long, raccourci.
    assert_eq!(error_message(b"premiere\nderniere\n"), "derniere");
    assert_eq!(error_message(b""), "yt-dlp a échoué sans message");
    assert!(error_message("x".repeat(1000).as_bytes()).chars().count() <= 301);
}

#[tokio::test]
async fn ytdlp_is_run_with_the_address_after_the_options() {
    let dir = tempfile::tempdir().unwrap();
    let ytdlp = fake_ytdlp(dir.path(), &sample().to_string(), "", 0, 0);
    let probe = probe(
        &ytdlp,
        &crate::net::Client::new().unwrap(),
        Page {
            url: "https://exemple.org/video/1",
            auth: &PageAuth::default(),
            cookie_dir: dir.path(),
        },
        PROBE_TIMEOUT,
    )
    .await
    .unwrap();
    assert_eq!(probe.title, "Un film libre");
    let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
    for wanted in [
        "--ignore-config",
        "--no-cache-dir",
        "-J",
        "--no-playlist",
        "--write-subs",
    ] {
        assert!(args.contains(wanted), "{wanted} absent : {args}");
    }
    let end = args.trim_end();
    assert!(
        end.ends_with("-- https://exemple.org/video/1")
            || end.ends_with("--\nhttps://exemple.org/video/1"),
        "l'adresse vient après `--` : {args}"
    );
}

#[tokio::test]
async fn a_failing_ytdlp_gives_its_message_without_the_address() {
    let dir = tempfile::tempdir().unwrap();
    let ytdlp = fake_ytdlp(
        dir.path(),
        "",
        "ERROR: [generic] Unsupported URL: https://exemple.org/rien\n",
        1,
        0,
    );
    let err = probe(
        &ytdlp,
        &crate::net::Client::new().unwrap(),
        Page {
            url: "https://exemple.org/rien",
            auth: &PageAuth::default(),
            cookie_dir: dir.path(),
        },
        PROBE_TIMEOUT,
    )
    .await
    .unwrap_err();
    assert_eq!(
        err,
        ExtractError::Failed("[generic] Unsupported URL: <adresse>".into())
    );
}

#[tokio::test]
async fn a_slow_ytdlp_is_stopped_at_its_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let ytdlp = fake_ytdlp(dir.path(), "", "", 0, 20);
    let started = std::time::Instant::now();
    let err = probe(
        &ytdlp,
        &crate::net::Client::new().unwrap(),
        Page {
            url: "https://exemple.org/lent",
            auth: &PageAuth::default(),
            cookie_dir: dir.path(),
        },
        Duration::from_millis(500),
    )
    .await
    .unwrap_err();
    assert_eq!(err, ExtractError::Timeout);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[tokio::test]
async fn garbage_output_and_a_missing_program_are_errors() {
    let dir = tempfile::tempdir().unwrap();
    let ytdlp = fake_ytdlp(dir.path(), "pas du JSON", "", 0, 0);
    assert!(matches!(
        probe(
            &ytdlp,
            &crate::net::Client::new().unwrap(),
            Page {
                url: "https://exemple.org/x",
                auth: &PageAuth::default(),
                cookie_dir: dir.path()
            },
            PROBE_TIMEOUT
        )
        .await,
        Err(ExtractError::Failed(_))
    ));
    assert!(matches!(
        probe(
            &dir.path().join("absent"),
            &crate::net::Client::new().unwrap(),
            Page {
                url: "https://exemple.org/x",
                auth: &PageAuth::default(),
                cookie_dir: dir.path()
            },
            PROBE_TIMEOUT
        )
        .await,
        Err(ExtractError::Launch(_))
    ));
}

/// Détection des vidéos (2026-12-08) : le `Referer` en option, les cookies par un fichier
/// effacé à la fin, jamais dans la ligne de commande ; une liste HLS chiffrée, lue avec le
/// cookie de la page, marque son format protégé.
#[tokio::test]
async fn page_headers_reach_ytdlp_and_an_encrypted_list_is_marked() {
    use crate::testing::{reply, serve};
    let server = serve(|r| {
        let allowed = r.header("cookie") == Some("session=abc")
            && r.header("referer") == Some("https://cours.example/lecon");
        match r.path.as_str() {
            _ if !allowed => reply("403 Forbidden", &[], b""),
            "/v/clair.m3u8" => reply(
                "200 OK",
                &[],
                b"#EXTM3U\n#EXTINF:4,\na.ts\n#EXT-X-ENDLIST\n",
            ),
            "/v/maitre.m3u8" => reply(
                "200 OK",
                &[],
                b"#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nchiffre.m3u8\n",
            ),
            "/v/chiffre.m3u8" => reply(
                "200 OK",
                &[],
                b"#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"cle\"\n#EXTINF:4,\na.ts\n",
            ),
            _ => reply("404 Not Found", &[], b""),
        }
    });
    let format = |id: &str, path: &str| {
        json!({"format_id": id, "ext": "mp4", "protocol": "m3u8_native",
               "vcodec": "avc1", "acodec": "mp4a", "url": server.url(path)})
    };
    let answer = json!({"title": "Leçon", "formats": [
        format("clair", "/v/clair.m3u8"),
        format("chiffre", "/v/maitre.m3u8"),
    ]});
    let dir = tempfile::tempdir().unwrap();
    let ytdlp = fake_ytdlp(dir.path(), &answer.to_string(), "", 0, 0);
    let cookies = dir.path().join("cookies");
    let page_url = server.url("/v/index.m3u8");
    let auth = PageAuth::new(
        &page_url,
        &[
            ("Cookie".to_owned(), "session=abc".to_owned()),
            (
                "Referer".to_owned(),
                "https://cours.example/lecon".to_owned(),
            ),
        ],
    );
    let probe = probe(
        &ytdlp,
        &crate::net::Client::new().unwrap(),
        Page {
            url: &page_url,
            auth: &auth,
            cookie_dir: &cookies,
        },
        PROBE_TIMEOUT,
    )
    .await
    .unwrap();
    let drm: Vec<(&str, bool)> = probe
        .formats
        .iter()
        .map(|f| (f.format_id.as_str(), f.drm))
        .collect();
    assert_eq!(drm, [("clair", false), ("chiffre", true)]);
    let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
    assert!(
        args.contains("Referer:https://cours.example/lecon"),
        "{args}"
    );
    assert!(args.contains("--cookies"), "{args}");
    assert!(
        !args.contains("session=abc"),
        "le cookie dans la commande : {args}"
    );
    // Le fichier des cookies est effacé une fois yt-dlp fini.
    assert_eq!(std::fs::read_dir(&cookies).unwrap().count(), 0);
}

/// Pages de vidéos sous licence libre pour les essais réels (décision de l'utilisateur du
/// 2026-11-09 : PeerTube, Wikimedia Commons, Internet Archive ; jamais YouTube).
pub(crate) const FREE_PAGES: [&str; 4] = [
    // Blender Foundation, PeerTube, CC BY-SA, 75 s.
    "https://video.blender.org/w/55bb3q2JuqERvT88aLEYCb",
    // Big Buck Bunny (Blender Foundation, CC BY), Wikimedia Commons ; 31 sous-titres WebVTT.
    "https://commons.wikimedia.org/wiki/File:Big_Buck_Bunny_4K.webm",
    // Big Buck Bunny, Internet Archive.
    "https://archive.org/details/BigBuckBunny_124",
    // « Bruce Schneier introduces FSF EncryptFest » (Free Software Foundation, CC BY,
    // 119 s), PeerTube de Framasoft : HLS, son seul à part, sous-titre anglais.
    FRAMATUBE_PAGE,
];

/// La page de [`FREE_PAGES`] servie en HLS.
pub(crate) const FRAMATUBE_PAGE: &str = "https://framatube.org/w/4Tg9KUhgBQSYB383W7VUKV";

/// Essai réel (ignoré par défaut) : le vrai yt-dlp décrit des pages de vidéos sous licence
/// libre. Outils installés dans `AURO_TOOLS_DIR` s'il est donné (gardés d'un essai à
/// l'autre), sinon dans un dossier temporaire.
/// `cargo test -p auro-engine --lib -- --ignored real_probe --nocapture`
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "Internet : télécharge et lance yt-dlp sur des pages réelles"]
async fn real_probe_of_free_videos() {
    use crate::media::tools::{Sources, Tools};
    let temp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("AURO_TOOLS_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| temp.path().to_path_buf());
    let tools = Tools::open(dir, Sources::default(), crate::net::Client::new().unwrap());
    if tools.status().ytdlp.is_none() {
        assert!(tools.begin_install());
        tools.install(false).await.unwrap();
    }
    let (ytdlp, _running) = tools.ytdlp().await.unwrap();
    for page in FREE_PAGES {
        let started = std::time::Instant::now();
        let probe = probe(
            &ytdlp,
            &crate::net::Client::new().unwrap(),
            Page {
                url: page,
                auth: &PageAuth::default(),
                cookie_dir: temp.path(),
            },
            PROBE_TIMEOUT,
        )
        .await
        .unwrap_or_else(|e| panic!("{page} : {e}"));
        let mut protocols: Vec<&str> = probe.formats.iter().map(|f| f.protocol.as_str()).collect();
        protocols.sort();
        protocols.dedup();
        let best = probe.formats.iter().filter_map(|f| f.height).max();
        eprintln!(
            "{} : « {} », {:?} s, {} formats ({}), hauteur max {:?}, sous-titres {:?}, DRM {}, en {:?}",
            probe.extractor.as_deref().unwrap_or("?"),
            probe.title,
            probe.duration_s,
            probe.formats.len(),
            protocols.join(", "),
            best,
            probe.subtitles,
            probe.formats.iter().any(|f| f.drm),
            started.elapsed()
        );
        assert!(!probe.formats.is_empty());
    }
}

/// Audit V11 : en direct (proxy « aucun »), yt-dlp et ffmpeg qu'il lance n'héritent pas
/// des variables de proxy du système.
#[test]
fn a_direct_route_removes_the_proxy_variables() {
    let client = crate::net::Client::new().unwrap();
    client
        .set_proxy(crate::net::proxy::Effective {
            settings: crate::net::proxy::Settings {
                mode: crate::net::proxy::Mode::None,
                ..crate::net::proxy::Settings::default()
            },
            password: None,
        })
        .unwrap();
    let command = ytdlp_command(std::path::Path::new("yt-dlp"), &client);
    let removed: Vec<String> = command
        .as_std()
        .get_envs()
        .filter(|(_, value)| value.is_none())
        .map(|(key, _)| key.to_string_lossy().into_owned())
        .collect();
    for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"] {
        assert!(
            removed.iter().any(|k| k.eq_ignore_ascii_case(key)),
            "{key} hérité : {removed:?}"
        );
    }
}

/// Audit V12 : des messages démesurés ne gardent que leur fin, où yt-dlp écrit son erreur.
#[tokio::test]
async fn only_the_end_of_long_messages_is_kept() {
    let mut text = "bavardage\n".repeat(20_000).into_bytes();
    text.extend_from_slice(b"ERROR: page introuvable\n");
    let kept = read_tail(&text[..], 1024).await.unwrap();
    assert_eq!(kept.len(), 1024);
    assert_eq!(error_message(&kept), "page introuvable");
}

/// yt-dlp rend une adresse qui n'est pas une page web « comme un lien direct vers une
/// vidéo » : un PDF ouvert dans le navigateur (essai de l'extension du 2026-12-03).
#[test]
fn a_plain_file_is_not_offered_as_a_video() {
    let direct = |ext: &str| {
        json!({"title": "debian-reference.en", "format_id": "0", "ext": ext,
               "direct": true, "protocol": "https",
               "url": format!("https://exemple.org/f.{ext}")})
    };
    for ext in ["pdf", "zip", "iso", "jpg", "exe", "epub"] {
        let refused = parse_probe(&direct(ext)).unwrap_err();
        assert_eq!(
            refused.to_string(),
            format!("cette adresse est un fichier .{ext}, pas une vidéo : à télécharger tel quel"),
        );
        assert!(
            parse_resolution(&direct(ext)).is_err(),
            "ajout direct d'un .{ext}"
        );
    }
    // Un fichier de vidéo ou de son direct, sans codec annoncé, reste une vidéo ; une
    // extension inconnue aussi (`unknown_video` devient `bin`).
    for ext in ["mp4", "webm", "mp3", "m4a", "bin", "unknown_video"] {
        let probe = parse_probe(&direct(ext)).unwrap();
        assert_eq!(probe.formats.len(), 1, ".{ext}");
        assert!(parse_resolution(&direct(ext)).is_ok(), ".{ext}");
    }
    // Un codec annoncé l'emporte sur l'extension.
    let coded = json!({"title": "t", "format_id": "0", "ext": "jpg", "vcodec": "mjpeg",
                       "protocol": "https", "url": "https://exemple.org/v"});
    assert_eq!(parse_probe(&coded).unwrap().formats.len(), 1);
    // Une vraie page : un format d'image (planche de vignettes) parmi les vidéos est
    // seulement retiré.
    let mut page = sample();
    page["formats"]
        .as_array_mut()
        .unwrap()
        .push(json!({"format_id": "sb0", "ext": "jpg", "protocol": "https"}));
    let probe = parse_probe(&page).unwrap();
    assert!(probe.formats.iter().all(|f| f.format_id != "sb0"));
    assert_eq!(
        probe.formats.len(),
        parse_probe(&sample()).unwrap().formats.len()
    );
}
