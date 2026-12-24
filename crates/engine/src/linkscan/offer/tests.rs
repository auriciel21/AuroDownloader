use super::*;

fn incoming(page: &str, documents: &[(&str, &str)]) -> Incoming {
    Incoming {
        page_url: page.to_owned(),
        documents: documents
            .iter()
            .map(|(u, h)| ((*u).to_owned(), (*h).to_owned()))
            .collect(),
        ..Incoming::default()
    }
}

fn urls(links: &[OfferLink]) -> Vec<&str> {
    links.iter().map(|l| l.link.url.as_str()).collect()
}

#[test]
fn the_page_and_its_frames_are_read_in_order_without_duplicates() {
    let (summary, links, _) = read(incoming(
        "https://exemple.org/page#haut",
        &[
            (
                "https://exemple.org/page",
                r#"<a href="a.zip">A</a><img src="/i.png"><iframe src="https://cadre.net/c"></iframe>"#,
            ),
            (
                "https://cadre.net/c",
                r#"<a href="b.iso">B</a><a href="https://exemple.org/a.zip">A encore</a>"#,
            ),
            // Un cadre sans adresse web : ses liens relatifs partent de la page.
            ("about:blank", r#"<a href="c.pdf">C</a>"#),
        ],
    ))
    .unwrap();
    assert_eq!(
        urls(&links),
        [
            "https://exemple.org/a.zip",
            "https://exemple.org/i.png",
            "https://cadre.net/c",
            "https://cadre.net/b.iso",
            "https://exemple.org/c.pdf",
        ]
    );
    assert_eq!(summary.count, 5);
    assert_eq!(summary.page_url, "https://exemple.org/page");
    assert!(!summary.cut && !summary.selection);
    // Le premier trouvé garde son Referer : a.zip vient de la page.
    assert_eq!(
        links[0].referer.as_deref(),
        Some("https://exemple.org/page")
    );
    // Lien d'un cadre vers son propre site : l'adresse du cadre.
    assert_eq!(links[3].referer.as_deref(), Some("https://cadre.net/c"));
}

#[test]
fn the_referer_is_what_a_browser_would_send() {
    let (_, links, _) = read(incoming(
        "https://exemple.org/dossier/page?q=1",
        &[(
            "https://moi:secret@exemple.org/dossier/page?q=1#ancre",
            concat!(
                r#"<a href="/f.zip">même origine</a>"#,
                r#"<a href="https://ailleurs.net/g.zip">autre origine</a>"#,
                r#"<a href="http://exemple.org/h.zip">vers HTTP</a>"#,
                r#"<a href="magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567">m</a>"#,
            ),
        )],
    ))
    .unwrap();
    let referers: Vec<Option<&str>> = links.iter().map(|l| l.referer.as_deref()).collect();
    assert_eq!(
        referers,
        [
            Some("https://exemple.org/dossier/page?q=1"),
            Some("https://exemple.org/"),
            None,
            None,
        ]
    );
    // De HTTP vers HTTPS : l'origine, comme ailleurs.
    let (_, links, _) = read(incoming(
        "http://exemple.org/p",
        &[(
            "http://exemple.org/p",
            r#"<a href="https://exemple.org/x.zip">x</a>"#,
        )],
    ))
    .unwrap();
    assert_eq!(links[0].referer.as_deref(), Some("http://exemple.org/"));
}

#[test]
fn only_a_web_page_is_accepted() {
    for page in [
        "file:///C:/page.html",
        "chrome://extensions",
        "pas une adresse",
        "",
    ] {
        assert_eq!(
            read(incoming(page, &[("https://exemple.org/", "")])).unwrap_err(),
            OfferError::BadPage,
            "{page}"
        );
    }
    assert_eq!(
        read(incoming("https://exemple.org/", &[])).unwrap_err(),
        OfferError::NoDocument
    );
}

#[test]
fn documents_beyond_the_limits_are_cut() {
    // Un document trop long est coupé entre deux caractères ; ses premiers liens restent.
    let mut html = String::from(r#"<a href="debut.zip">d</a>"#);
    while html.len() < MAX_DOCUMENT {
        html.push('é');
    }
    html.push_str(r#"<a href="fin.zip">f</a>"#);
    let (summary, links, _) = read(incoming(
        "https://exemple.org/",
        &[("https://exemple.org/", html.as_str())],
    ))
    .unwrap();
    assert!(summary.cut);
    assert_eq!(urls(&links), ["https://exemple.org/debut.zip"]);

    // Trop de documents : les suivants sont laissés.
    let many: Vec<(String, String)> = (0..MAX_DOCUMENTS + 3)
        .map(|i| {
            (
                "https://exemple.org/".to_owned(),
                format!(r#"<a href="f{i}.zip">f</a>"#),
            )
        })
        .collect();
    let (summary, links, _) = read(Incoming {
        page_url: "https://exemple.org/".into(),
        documents: many,
        ..Incoming::default()
    })
    .unwrap();
    assert!(summary.cut);
    assert_eq!(links.len(), MAX_DOCUMENTS);

    // Le total : quatre documents pleins, le cinquième n'est pas lu.
    let full = format!(r#"<a href="x.zip">x</a>{}"#, " ".repeat(MAX_DOCUMENT));
    let documents: Vec<(String, String)> = (0..5)
        .map(|i| (format!("https://exemple.org/{i}/"), full.clone()))
        .collect();
    let (summary, links, _) = read(Incoming {
        page_url: "https://exemple.org/".into(),
        documents,
        ..Incoming::default()
    })
    .unwrap();
    assert!(summary.cut);
    assert_eq!(links.len(), 4);

    // Ce que l'extension a déjà laissé se dit aussi.
    let (summary, _, _) = read(Incoming {
        cut: true,
        ..incoming("https://exemple.org/", &[("https://exemple.org/", "")])
    })
    .unwrap();
    assert!(summary.cut);
}

#[test]
fn title_and_user_agent_are_one_short_line() {
    let (summary, _, user_agent) = read(Incoming {
        title: Some("  Titre\n\tsur\u{0}deux   lignes ".into()),
        user_agent: Some(format!("Mozilla/5.0\r\nX: y {}", "a".repeat(1000))),
        selection: true,
        ..incoming("https://exemple.org/", &[("https://exemple.org/", "")])
    })
    .unwrap();
    assert_eq!(summary.title.as_deref(), Some("Titre sur deux lignes"));
    let user_agent = user_agent.unwrap();
    assert!(user_agent.starts_with("Mozilla/5.0 X: y aaa"));
    assert!(user_agent.len() <= MAX_USER_AGENT);
    assert!(!user_agent.contains(['\r', '\n']));
    assert!(summary.selection);
    let (summary, _, user_agent) = read(Incoming {
        title: Some(" \n ".into()),
        user_agent: Some(String::new()),
        ..incoming("https://exemple.org/", &[("https://exemple.org/", "")])
    })
    .unwrap();
    assert_eq!((summary.title, user_agent), (None, None));
}

fn summary(page: &str) -> Summary {
    Summary {
        id: String::new(),
        page_url: page.to_owned(),
        title: None,
        count: 0,
        selection: false,
        cut: false,
    }
}

#[test]
fn offers_are_taken_once_and_forgotten_when_old_or_too_many() {
    let offers = Offers::default();
    let first = offers.put(summary("https://un.org/"), Vec::new(), None);
    let second = offers.put(summary("https://deux.org/"), Vec::new(), None);
    assert_ne!(first.id, second.id);
    // Par identifiant, une seule fois.
    assert_eq!(
        offers.take(Some(&first.id)).unwrap().summary.page_url,
        "https://un.org/"
    );
    assert!(offers.take(Some(&first.id)).is_none());
    // Sans identifiant : le plus récent.
    let third = offers.put(summary("https://trois.org/"), Vec::new(), None);
    assert_eq!(offers.take(None).unwrap().summary.id, third.id);
    assert_eq!(offers.take(None).unwrap().summary.id, second.id);
    assert!(offers.take(None).is_none());

    // Un de trop : le plus ancien est oublié.
    let ids: Vec<String> = (0..MAX_OFFERS + 1)
        .map(|i| {
            offers
                .put(summary(&format!("https://{i}.org/")), Vec::new(), None)
                .id
        })
        .collect();
    assert!(offers.take(Some(&ids[0])).is_none());
    assert!(offers.take(Some(&ids[1])).is_some());

    // Trop vieux : oublié.
    let offers = Offers::default();
    let start = Instant::now();
    let mut s = summary("https://vieux.org/");
    offers.put_at(&mut s, Vec::new(), None, start);
    assert!(offers.take_at(None, start + LIFETIME).is_none());
    let mut s = summary("https://jeune.org/");
    offers.put_at(&mut s, Vec::new(), None, start);
    assert!(
        offers
            .take_at(None, start + LIFETIME - Duration::from_secs(1))
            .is_some()
    );
}

#[test]
fn listeners_are_counted_while_they_listen() {
    let offers = Arc::new(Offers::default());
    assert_eq!(offers.listeners(), 0);
    let a = offers.listen();
    let b = offers.listen();
    assert_eq!(offers.listeners(), 2);
    drop(a);
    assert_eq!(offers.listeners(), 1);
    drop(b);
    assert_eq!(offers.listeners(), 0);
}
