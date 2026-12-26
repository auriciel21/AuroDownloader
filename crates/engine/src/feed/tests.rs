use proptest::prelude::*;

use super::*;

fn base() -> Url {
    Url::parse("https://podcast.example/flux/rss.xml").unwrap()
}

const TODAY: Day = Day {
    year: 2026,
    month: 12,
    day: 4,
};

const PODCAST: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<rss version="2.0" xmlns:media="http://search.yahoo.com/mrss/" xmlns:itunes="http://www.itunes.com/dtds/podcast-1.0.dtd">
  <channel>
    <title>Mon   podcast</title>
    <link>https://podcast.example/</link>
    <item>
      <title>Épisode 12 : la suite &amp; la fin</title>
      <link>https://podcast.example/12</link>
      <guid isPermaLink="false">ep-12</guid>
      <pubDate>Tue, 01 Dec 2026 23:30:00 -0500</pubDate>
      <description><![CDATA[<p>Notes <b>longues</b></p>]]></description>
      <enclosure url="https://cdn.example/ep12.mp3?src=rss" length="12345678" type="audio/mpeg"/>
      <media:content url="https://cdn.example/ep12.mp3?src=rss" fileSize="12345678" type="audio/mpeg"/>
      <media:group>
        <media:title>Autre titre</media:title>
        <media:content url="https://cdn.example/ep12.mp4" type="video/mp4"/>
      </media:group>
      <itunes:title>Titre iTunes</itunes:title>
    </item>
    <item>
      <title>Notes de lecture</title>
      <link>/notes/11.pdf</link>
      <pubDate>Sat, 28 Nov 2026 08:15:00 GMT</pubDate>
    </item>
    <item>
      <title>Une page</title>
      <link>https://podcast.example/page</link>
    </item>
  </channel>
</rss>"#;

#[test]
fn a_podcast_feed_gives_its_episodes_with_their_files() {
    let feed = parse(PODCAST.as_bytes(), &base()).unwrap();
    assert_eq!(feed.format, Format::Rss);
    assert_eq!(feed.title.as_deref(), Some("Mon   podcast"));
    assert_eq!(feed.items.len(), 3);

    let ep = &feed.items[0];
    assert_eq!(ep.key, "ep-12");
    assert_eq!(ep.title.as_deref(), Some("Épisode 12 : la suite & la fin"));
    assert_eq!(
        ep.link.as_ref().unwrap().as_str(),
        "https://podcast.example/12"
    );
    let published = ep.published.unwrap();
    assert_eq!(published.unix_ms, 1_796_185_800_000, "23 h 30 à New York");
    assert_eq!(
        published.day.iso(),
        "2026-12-01",
        "le jour écrit dans le flux"
    );
    let urls: Vec<&str> = ep.enclosures.iter().map(|e| e.url.as_str()).collect();
    assert_eq!(
        urls,
        [
            "https://cdn.example/ep12.mp3?src=rss",
            "https://cdn.example/ep12.mp4"
        ],
        "media:content en double écarté, celui de media:group gardé"
    );
    assert_eq!(ep.enclosures[0].length, Some(12_345_678));
    assert_eq!(ep.enclosures[0].mime.as_deref(), Some("audio/mpeg"));

    // Sans guid : le lien, résolu sur l'adresse du flux.
    let notes = &feed.items[1];
    assert_eq!(notes.key, "https://podcast.example/notes/11.pdf");
    assert_eq!(notes.published.unwrap().unix_ms, 1_795_853_700_000);
    assert!(feed.items[2].published.is_none());
}

/// Le document en ISO-8859-1 : chaque caractère sur un octet.
fn latin1(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).expect("caractère de Latin-1"))
        .collect()
}

#[test]
fn a_feed_declared_in_iso_8859_1_is_read() {
    // quick-xml 0.43 ne lit que l'UTF-8 : le flux est décodé avant (`xmltext`), accents des
    // titres compris, et ceux des éléments ignorés (`description`) ne le font plus échouer.
    let doc = PODCAST.replace(r#"encoding="UTF-8""#, r#"encoding="ISO-8859-1""#);
    let feed = parse(&latin1(&doc), &base()).unwrap();
    let same = parse(PODCAST.as_bytes(), &base()).unwrap();
    assert_eq!(feed.title, same.title);
    assert_eq!(feed.items.len(), same.items.len());
    assert_eq!(
        feed.items[0].title.as_deref(),
        Some("Épisode 12 : la suite & la fin")
    );
    let ignored = doc.replace("Notes <b>longues</b>", "Notes très longues");
    assert_eq!(parse(&latin1(&ignored), &base()).unwrap().items.len(), 3);
}

#[test]
fn files_are_the_attachments_the_filters_keep_named_by_date_and_title() {
    let feed = parse(PODCAST.as_bytes(), &base()).unwrap();
    let none = Filters::default();
    let names = |item: &Item, filters: &Filters| -> Vec<(String, Option<String>)> {
        picks(item, filters, None, TODAY)
            .into_iter()
            .map(|p| (p.url.to_string(), p.name))
            .collect()
    };

    // Sans filtre : toutes les pièces jointes ; la seconde numérotée.
    assert_eq!(
        names(&feed.items[0], &none),
        [
            (
                "https://cdn.example/ep12.mp3?src=rss".to_owned(),
                Some("2026-12-01 Épisode 12 : la suite & la fin.mp3".to_owned())
            ),
            (
                "https://cdn.example/ep12.mp4".to_owned(),
                Some("2026-12-01 Épisode 12 : la suite & la fin (2).mp4".to_owned())
            ),
        ]
        .map(|(u, n)| (u, n.map(|n| sanitize(&n, NameRules::native())))),
    );
    // Le filtre d'extension limite aussi les pièces jointes.
    let mp3 = Filters {
        extensions: vec!["mp3".into()],
        ..Filters::default()
    };
    assert_eq!(names(&feed.items[0], &mp3).len(), 1);
    assert!(
        names(&feed.items[0], &mp3)[0]
            .1
            .as_deref()
            .unwrap()
            .ends_with("la fin.mp3"),
        "un seul fichier : pas de numéro"
    );
    // Sans pièce jointe : le lien, seulement s'il passe un filtre d'extension rempli.
    assert!(
        names(&feed.items[1], &none).is_empty(),
        "jamais sans filtre"
    );
    let pdf = Filters {
        extensions: vec!["pdf".into()],
        ..Filters::default()
    };
    assert_eq!(
        names(&feed.items[1], &pdf),
        [(
            "https://podcast.example/notes/11.pdf".to_owned(),
            Some("2026-11-28 Notes de lecture.pdf".to_owned())
        )]
    );
    assert!(
        names(&feed.items[2], &pdf).is_empty(),
        "une page n'est jamais prise"
    );
    // Expression et taille.
    let regex = regex::Regex::new("mp4$").unwrap();
    assert_eq!(picks(&feed.items[0], &none, Some(&regex), TODAY).len(), 1);
    let big = Filters {
        min_size: Some(20_000_000),
        ..Filters::default()
    };
    assert!(
        picks(&feed.items[0], &big, None, TODAY).is_empty(),
        "trop petit, ou taille inconnue"
    );
}

#[test]
fn a_name_comes_from_the_type_when_the_address_has_no_extension() {
    let doc = r#"<rss version="2.0"><channel>
<item><guid>a</guid><enclosure url="https://cdn.example/media/1234" type="audio/x-m4a"/></item>
<item><guid>b</guid><title>Sans type</title><enclosure url="https://cdn.example/media/5678"/></item>
</channel></rss>"#;
    let feed = parse(doc.as_bytes(), &base()).unwrap();
    let first = picks(&feed.items[0], &Filters::default(), None, TODAY);
    assert_eq!(
        first[0].name.as_deref(),
        Some("2026-12-04 1234.m4a"),
        "sans titre ni date : le nom de l'adresse et le jour"
    );
    let second = picks(&feed.items[1], &Filters::default(), None, TODAY);
    assert_eq!(second.len(), 1);
    assert_eq!(
        second[0].name, None,
        "extension inconnue : le nom du serveur"
    );
}

/// Fichier servi par un script (forme réelle de Hacker Public Radio, essai du 2026-12-04) :
/// l'extension vient du type annoncé, pas de `.php`, et passe le filtre.
#[test]
fn a_file_served_by_a_script_takes_the_extension_of_its_type() {
    let doc = r#"<rss version="2.0"><channel>
<item><guid>a</guid><title>Épisode</title><enclosure url="https://hub.example/ccdn.php?filename=/eps/hpr1/hpr1.ogg" length="8991491" type="audio/ogg"/></item>
<item><guid>b</guid><title>Sans type</title><enclosure url="https://hub.example/get.php?id=2"/></item>
</channel></rss>"#;
    let feed = parse(doc.as_bytes(), &base()).unwrap();
    let ogg = Filters {
        extensions: vec!["ogg".into()],
        ..Filters::default()
    };
    let first = picks(&feed.items[0], &ogg, None, TODAY);
    assert_eq!(first.len(), 1, "le filtre ogg garde le fichier");
    assert_eq!(first[0].name.as_deref(), Some("2026-12-04 Épisode.ogg"));
    let second = picks(&feed.items[1], &Filters::default(), None, TODAY);
    assert_eq!(
        second[0].name.as_deref(),
        Some("2026-12-04 Sans type.php"),
        "sans type connu : l'extension de l'adresse, faute de mieux"
    );
    assert!(picks(&feed.items[1], &ogg, None, TODAY).is_empty());
}

#[test]
fn atom_entries_with_enclosure_links() {
    let doc = r#"<?xml version="1.0" encoding="utf-8"?>
<feed xmlns="http://www.w3.org/2005/Atom">
  <title type="text">Le blog</title>
  <id>urn:blog</id>
  <link href="https://blog.example/"/>
  <entry>
    <title>Version 2.0</title>
    <id>urn:uuid:1</id>
    <link rel="alternate" href="/billets/2"/>
    <link rel="enclosure" href="/fichiers/v2.zip" length="2048" type="application/zip"/>
    <link rel="related" href="/ailleurs"/>
    <updated>2026-12-01T12:00:00+02:00</updated>
    <published>2026-12-01T10:00:00Z</published>
    <content type="html">&lt;p&gt;Texte&lt;/p&gt;</content>
  </entry>
  <entry>
    <title>Mise à jour</title>
    <id>urn:uuid:2</id>
    <link href="https://blog.example/billets/1"/>
    <updated>2026-12-01</updated>
  </entry>
</feed>"#;
    let base = Url::parse("https://blog.example/atom.xml").unwrap();
    let feed = parse(doc.as_bytes(), &base).unwrap();
    assert_eq!(feed.format, Format::Atom);
    assert_eq!(feed.title.as_deref(), Some("Le blog"));
    let first = &feed.items[0];
    assert_eq!(first.key, "urn:uuid:1");
    assert_eq!(
        first.link.as_ref().unwrap().as_str(),
        "https://blog.example/billets/2"
    );
    assert_eq!(first.enclosures.len(), 1);
    assert_eq!(
        first.enclosures[0].url.as_str(),
        "https://blog.example/fichiers/v2.zip"
    );
    assert_eq!(
        first.published.unwrap().unix_ms,
        1_796_119_200_000,
        "published d'abord"
    );
    let second = &feed.items[1];
    assert_eq!(
        second.published.unwrap().unix_ms,
        1_796_083_200_000,
        "updated, à minuit"
    );
    assert!(second.enclosures.is_empty());
}

#[test]
fn rss_1_items_are_known_by_their_about() {
    let doc = r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/">
  <channel rdf:about="https://site.example/"><title>Site</title></channel>
  <item rdf:about="https://site.example/doc.pdf">
    <title>Document</title>
    <link>https://site.example/doc.pdf</link>
    <dc:date>2026-11-30T22:00:00Z</dc:date>
  </item>
</rdf:RDF>"#;
    let feed = parse(doc.as_bytes(), &base()).unwrap();
    assert_eq!(feed.format, Format::Rdf);
    assert_eq!(feed.title.as_deref(), Some("Site"));
    assert_eq!(feed.items[0].key, "https://site.example/doc.pdf");
    assert_eq!(feed.items[0].published.unwrap().unix_ms, 1_796_076_000_000);
}

#[test]
fn other_documents_are_refused() {
    assert_eq!(
        parse(b"<!DOCTYPE html><html><body>page</body></html>", &base()),
        Err(FeedError::Xml("déclaration DOCTYPE refusée".into()))
    );
    assert_eq!(
        parse(b"<html><body>page</body></html>", &base()),
        Err(FeedError::NotFeed)
    );
    assert_eq!(parse(b"", &base()), Err(FeedError::NotFeed));
    let entity = r#"<rss><channel><item><title>&xxe;</title></item></channel></rss>"#;
    assert!(matches!(
        parse(entity.as_bytes(), &base()),
        Err(FeedError::Xml(_))
    ));
}

#[test]
fn items_without_anything_to_know_them_by_are_dropped_and_long_keys_hashed() {
    let long = "x".repeat(MAX_KEY + 1);
    let doc = format!(
        r#"<rss><channel>
<item><description>rien</description></item>
<item><guid>{long}</guid></item>
<item><title>Titre seul</title></item>
<item><link>javascript:alert(1)</link><enclosure url="ftp://x.example/f"/></item>
</channel></rss>"#
    );
    let feed = parse(doc.as_bytes(), &base()).unwrap();
    let keys: Vec<&str> = feed.items.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!(keys[0].starts_with("sha256:") && keys[0].len() == 7 + 64);
    assert_eq!(keys[1], "Titre seul|0");
}

#[test]
fn the_newest_come_first_when_every_item_has_a_date() {
    let doc = r#"<rss><channel>
<item><guid>a</guid><pubDate>Mon, 30 Nov 2026 10:00:00 GMT</pubDate></item>
<item><guid>b</guid><pubDate>Tue, 01 Dec 2026 10:00:00 GMT</pubDate></item>
<item><guid>c</guid><pubDate>Sun, 29 Nov 2026 10:00:00 GMT</pubDate></item>
</channel></rss>"#;
    let feed = parse(doc.as_bytes(), &base()).unwrap();
    let order =
        |items: &[Item]| -> String { newest_first(items).iter().map(|i| i.key.as_str()).collect() };
    assert_eq!(order(&feed.items), "bac");
    let mut undated = feed.items.clone();
    undated[2].published = None;
    assert_eq!(
        order(&undated),
        "abc",
        "une date manque : l'ordre du document"
    );
}

#[test]
fn dates_are_read_leniently() {
    let ms = |t: &str| parse_date(t).map(|p| p.unix_ms);
    assert_eq!(
        ms("Tue, 01 Dec 2026 23:30:00 -0500"),
        Some(1_796_185_800_000)
    );
    assert_eq!(ms("01 Dec 2026 23:30 EST"), Some(1_796_185_800_000));
    assert_eq!(
        ms("Tue, 1 December 2026 10:00:00 GMT"),
        Some(1_796_119_200_000)
    );
    assert_eq!(ms("Tue, 01 Dec 26 10:00:00 +0000"), Some(1_796_119_200_000));
    assert_eq!(
        ms("Tue, 01 Dec 2026 10:00:00 CEST"),
        Some(1_796_119_200_000),
        "zone inconnue : UTC"
    );
    assert_eq!(ms("2026-12-01T10:00:00Z"), Some(1_796_119_200_000));
    assert_eq!(ms("2026-12-01T12:00:00.123+02:00"), Some(1_796_119_200_000));
    assert_eq!(ms("2026-12-01 10:00:00+0000"), Some(1_796_119_200_000));
    assert_eq!(ms("2026-12-01"), Some(1_796_083_200_000));
    for bad in [
        "",
        "hier",
        "2026-13-01",
        "2026-02-30T00:00:00Z",
        "31 Fev 2026",
        "1969-12-31",
        "2026-12-01T25:00:00Z",
        "2026-12-01T10:00:00+24:00",
    ] {
        assert_eq!(parse_date(bad), None, "{bad}");
    }
}

/// Garde du réseau local (audit S1) : un flux public (simulé) ne fait pas prendre les
/// fichiers d'un hôte du réseau local, écrit ou nommé `localhost` ; son propre hôte passe ;
/// au-delà de `MAX_CHECKED_HOSTS` hôtes différents, les suivants ne sont pas pris. Adresses
/// écrites en clair seulement : aucune résolution.
#[tokio::test]
async fn a_public_feed_never_names_a_local_host_to_take() {
    let start = Url::parse("http://127.0.0.1:8080/rss.xml").unwrap();
    let guard = LocalGuard::new(&start, false, true).await.expect("garde");
    assert!(
        LocalGuard::new(&start, false, false).await.is_none(),
        "un flux du réseau local garde l'accès au réseau local"
    );
    assert!(
        LocalGuard::new(&start, true, true).await.is_none(),
        "connexion à jeton : le client restreint suffit"
    );
    let item = |n: usize, url: &str| Item {
        key: format!("e{n}"),
        title: None,
        link: None,
        published: None,
        enclosures: vec![Enclosure {
            url: Url::parse(url).unwrap(),
            length: None,
            mime: None,
        }],
    };
    let mut items = vec![
        item(0, "http://127.0.0.1:8080/a.mp3"),
        item(1, "http://192.168.1.1/b.mp3"),
        Item {
            link: Some(Url::parse("http://localhost:8080/c.mp3").unwrap()),
            ..item(2, "http://[::1]/c.mp3")
        },
    ];
    // Hôtes publics : 3 locaux déjà comptés, puis 61 publics vérifiés, puis refusés.
    items.extend((0..70).map(|n| item(10 + n, &format!("http://1.1.{}.{n}/f.mp3", n / 50))));
    let feed = Feed {
        format: Format::Rss,
        title: None,
        items,
    };
    let refused = refused_hosts(&guard, &feed).await;
    for local in ["192.168.1.1", "localhost", "[::1]"] {
        assert_eq!(refused.get(local), Some(&Refusal::LocalNetwork), "{local}");
    }
    assert!(!refused.contains_key("127.0.0.1"), "l'hôte du flux");
    let checked = MAX_CHECKED_HOSTS - 3;
    for n in 0..70 {
        let host = format!("1.1.{}.{n}", n / 50);
        let want = (n >= checked).then_some(&Refusal::TooManyHosts);
        assert_eq!(refused.get(&host), want, "{host}");
    }
}

proptest! {
    #[test]
    fn any_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let _ = parse(&bytes, &base());
    }

    #[test]
    fn any_date_text_never_panics(text in "\\PC{0,40}") {
        let _ = parse_date(&text);
    }

    // Un vrai flux abîmé : jamais de panique, et ce qui est retenu respecte les règles
    // (clé non vide et bornée, adresses HTTP(S), noms sûrs).
    #[test]
    fn damaged_feeds_keep_the_rules(cut in 0usize..1400, at in 0usize..1400, byte in any::<u8>()) {
        let mut bytes = PODCAST.as_bytes().to_vec();
        let at = at.min(bytes.len().saturating_sub(1));
        bytes[at] = byte;
        bytes.truncate(bytes.len().saturating_sub(cut));
        if let Ok(feed) = parse(&bytes, &base()) {
            for item in &feed.items {
                prop_assert!(!item.key.is_empty() && item.key.len() <= MAX_KEY);
                prop_assert!(item.enclosures.len() <= MAX_ENCLOSURES);
                for url in item.enclosures.iter().map(|e| &e.url).chain(item.link.iter()) {
                    prop_assert!(matches!(url.scheme(), "http" | "https"));
                }
                let pdf = Filters { extensions: vec!["pdf".into(), "mp3".into()], ..Filters::default() };
                for filters in [Filters::default(), pdf] {
                    for pick in picks(item, &filters, None, TODAY) {
                        if let Some(name) = pick.name {
                            prop_assert_eq!(&name, &sanitize(&name, NameRules::native()));
                        }
                    }
                }
            }
        }
    }
}
