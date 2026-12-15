//! Flux RSS, Atom et podcasts (F-47, SPEC §7.23, étape 8.5b) : le document lu, ses éléments
//! (clé, titre, lien, date, pièces jointes), et les fichiers à prendre pour chacun.
//!
//! Formats lus : RSS 2.0 (et 0.9x), RSS 1.0 (RDF) et Atom 1.0. Pièces jointes : `enclosure`
//! de RSS, `link rel="enclosure"` d'Atom, `media:content` de Media RSS. Le XML est lu sans
//! DTD ni entité autre que les cinq prédéfinies et les références de caractère, comme un
//! Metalink ; les espaces de noms ne sont pas résolus : un élément se reconnaît à son nom
//! local et à sa place.
//!
//! Décisions de l'utilisateur (2026-12-04) : pour chaque élément, ses pièces jointes, sinon
//! son lien s'il passe un filtre d'extension rempli ; les filtres, s'ils sont remplis,
//! limitent aussi les pièces jointes ; fichiers nommés « date titre.ext ».

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};
use reqwest::Url;
use sha2::{Digest, Sha256};

use crate::net::filename::{NameRules, sanitize};
use crate::net::reach::LocalGuard;
use crate::store::site::Filters;

/// Taille maximale d'un flux lu (un flux de podcast avec ses notes peut peser plusieurs Mio).
pub const MAX_LEN: usize = 16 << 20;
/// Éléments lus au plus ; les suivants (les plus anciens, le plus souvent) sont ignorés.
pub const MAX_ITEMS: usize = 2000;
/// Pièces jointes gardées au plus par élément.
const MAX_ENCLOSURES: usize = 16;
/// Clé d'un élément gardée telle quelle jusqu'à cette longueur, sinon son empreinte.
const MAX_KEY: usize = 512;
/// Titre gardé dans un nom de fichier, en caractères.
const MAX_TITLE: usize = 120;

/// Format du document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// RSS 2.0 et les versions 0.9x (`<rss>`).
    Rss,
    /// RSS 1.0 (`<rdf:RDF>`).
    Rdf,
    /// Atom 1.0 (`<feed>`).
    Atom,
}

/// Un flux lu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub format: Format,
    pub title: Option<String>,
    /// Dans l'ordre du document.
    pub items: Vec<Item>,
}

/// Un élément (un épisode, un article).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Ce qui le reconnaît d'un passage à l'autre : `guid` ou `id`, sinon son lien, sinon
    /// sa première pièce jointe, sinon son titre et sa date ; empreinte au-delà de
    /// [`MAX_KEY`] octets.
    pub key: String,
    pub title: Option<String>,
    pub link: Option<Url>,
    pub published: Option<Published>,
    /// Sans doublon, dans l'ordre du document.
    pub enclosures: Vec<Enclosure>,
}

/// Date d'un élément.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Published {
    /// Millisecondes Unix.
    pub unix_ms: i64,
    /// Jour tel qu'écrit dans le flux (à son fuseau) : celui du nom du fichier.
    pub day: Day,
}

/// Un jour du calendrier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub year: i32,
    pub month: u8,
    pub day: u8,
}

impl Day {
    /// `AAAA-MM-JJ`.
    pub fn iso(self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// Une pièce jointe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enclosure {
    pub url: Url,
    /// Taille annoncée (souvent fausse ou nulle : seulement une indication).
    pub length: Option<u64>,
    /// Type annoncé, en minuscules, sans paramètres.
    pub mime: Option<String>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum FeedError {
    #[error("flux illisible : {0}")]
    Xml(String),
    #[error("ce n'est pas un flux RSS ou Atom")]
    NotFeed,
}

/// Ce que rend la lecture d'un flux par le réseau.
#[derive(Debug)]
pub enum Read {
    /// `304` : rien n'a changé depuis la lecture qui a donné les validateurs.
    NotModified,
    Feed {
        feed: Feed,
        /// Validateurs de la réponse, pour la lecture suivante.
        etag: Option<String>,
        last_modified: Option<String>,
        /// L'adresse était une page web : le flux qu'elle annonce, lu à sa place.
        announced: Option<Box<Url>>,
        /// Hôtes cités par le flux dont les fichiers ne sont pas pris (audit S1).
        refused: HashMap<String, Refusal>,
    },
}

/// Hôtes différents de celui du flux vérifiés au plus par la garde du réseau local, à
/// chaque lecture (audit S1) : un flux ordinaire n'en cite que quelques-uns ; au-delà,
/// leurs fichiers ne sont pas pris (pas de résolution sans fin pour un flux hostile).
pub const MAX_CHECKED_HOSTS: usize = 64;

/// Pourquoi les fichiers d'un hôte cité par un flux ne sont pas pris (audit S1, décision de
/// l'utilisateur du 2026-12-05 : comme G1 pour les copies de sites ; l'élément est noté vu).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// Il désigne le réseau local, cité par un flux du réseau public.
    #[error("adresse du réseau local refusée : le flux est sur le réseau public")]
    LocalNetwork,
    /// Au-delà de [`MAX_CHECKED_HOSTS`] hôtes différents.
    #[error(
        "plus de {MAX_CHECKED_HOSTS} hôtes différents dans le flux : les suivants ne sont pas pris"
    )]
    TooManyHosts,
}

#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    #[error(transparent)]
    Net(#[from] crate::net::NetError),
    #[error("le serveur a répondu {0}")]
    Status(u16),
    #[error("flux de plus de {} Mio", MAX_LEN >> 20)]
    TooLarge,
    #[error(transparent)]
    Feed(#[from] FeedError),
}

/// Lit le flux de `url`, avec les validateurs de la lecture précédente (`304` : rien de
/// neuf). Une page web qui annonce un flux (`<link rel="alternate">`) : ce flux est lu à
/// sa place, une fois. Avec la garde du réseau local (`url` sur le réseau public, audit
/// S1) : un flux annoncé sur le réseau local n'est pas lu (`ADDRESS_FORBIDDEN`), et les
/// hôtes du réseau local cités par le flux sont rendus dans `refused`.
pub(crate) async fn read(
    client: &crate::net::Client,
    url: &Url,
    etag: Option<&str>,
    last_modified: Option<&str>,
    guard: Option<&LocalGuard>,
) -> Result<Read, ReadError> {
    let known = (etag.is_some() || last_modified.is_some()).then_some((etag, last_modified));
    let Some(got) = get(client, url, known).await? else {
        return Ok(Read::NotModified);
    };
    let (feed, got, announced) = match parse(&got.bytes, &got.url) {
        Ok(feed) => (feed, got, None),
        Err(error) => {
            let Some(announced) = crate::site::html::announced_feed(&got.bytes, &got.url) else {
                return Err(error.into());
            };
            if let Some(guard) = guard
                && !guard.allows(&announced).await
            {
                return Err(crate::net::NetError::AddressForbidden.into());
            }
            let Some(got) = get(client, &announced, None).await? else {
                return Err(ReadError::Status(304));
            };
            (parse(&got.bytes, &got.url)?, got, Some(Box::new(announced)))
        }
    };
    let refused = match guard {
        Some(guard) => refused_hosts(guard, &feed).await,
        None => HashMap::new(),
    };
    Ok(Read::Feed {
        feed,
        etag: got.etag,
        last_modified: got.last_modified,
        announced,
        refused,
    })
}

/// Hôtes des liens et des pièces jointes du flux que la garde refuse, dans l'ordre du
/// document : ceux du réseau local, et ceux au-delà de [`MAX_CHECKED_HOSTS`] (audit S1).
async fn refused_hosts(guard: &LocalGuard, feed: &Feed) -> HashMap<String, Refusal> {
    let mut refused = HashMap::new();
    let mut checked = HashSet::new();
    let mut urls: Vec<&Url> = Vec::new();
    for item in &feed.items {
        urls.extend(&item.link);
        urls.extend(item.enclosures.iter().map(|e| &e.url));
    }
    for url in urls {
        let Some(host) = url.host_str() else {
            continue;
        };
        if host == guard.start_host() || !checked.insert(host) {
            continue;
        }
        if checked.len() > MAX_CHECKED_HOSTS {
            refused.insert(host.to_owned(), Refusal::TooManyHosts);
        } else if !guard.allows(url).await {
            refused.insert(host.to_owned(), Refusal::LocalNetwork);
        }
    }
    refused
}

/// Une réponse lue en entier.
struct Got {
    url: Url,
    bytes: Vec<u8>,
    etag: Option<String>,
    last_modified: Option<String>,
}

/// `None` : `304`, seulement avec des validateurs.
async fn get(
    client: &crate::net::Client,
    url: &Url,
    known: Option<(Option<&str>, Option<&str>)>,
) -> Result<Option<Got>, ReadError> {
    let asked = known.is_some();
    match client.open_get(url, None, known).await? {
        crate::net::Opened::Status { status: 304, .. } if asked => Ok(None),
        crate::net::Opened::Status { status, .. } => Err(ReadError::Status(status)),
        crate::net::Opened::Ok {
            final_url,
            length,
            etag,
            last_modified,
            mut body,
            ..
        } => {
            if length.is_some_and(|l| l > MAX_LEN as u64) {
                return Err(ReadError::TooLarge);
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = body.chunk().await? {
                if bytes.len() + chunk.len() > MAX_LEN {
                    return Err(ReadError::TooLarge);
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(Some(Got {
                url: final_url,
                bytes,
                etag,
                last_modified,
            }))
        }
    }
}

/// Lit un flux lu à l'adresse `base` (qui résout ses adresses relatives).
pub fn parse(bytes: &[u8], base: &Url) -> Result<Feed, FeedError> {
    let (format, title, raw) = read_xml(bytes)?;
    let items = raw
        .into_iter()
        .filter_map(|r| finish_item(r, base))
        .collect();
    Ok(Feed {
        format,
        title,
        items,
    })
}

/// Les éléments du plus récent au plus ancien : par date si tous en ont une, sinon dans
/// l'ordre du document (celui des flux, le plus récent d'abord).
pub fn newest_first(items: &[Item]) -> Vec<&Item> {
    let mut sorted: Vec<&Item> = items.iter().collect();
    if sorted.iter().all(|i| i.published.is_some()) {
        sorted.sort_by_key(|i| std::cmp::Reverse(i.published.map(|p| p.unix_ms)));
    }
    sorted
}

/// Un fichier à prendre pour un élément.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub url: Url,
    /// « date titre.ext », nettoyé ; `None` si l'extension est inconnue : le nom du serveur.
    pub name: Option<String>,
}

/// Les fichiers d'un élément : ses pièces jointes que les filtres gardent (toutes sans
/// filtre) ; sans pièce jointe, son lien s'il passe un filtre d'extension rempli.
/// `regex` : l'expression des filtres, compilée ; `today` : le jour d'un élément sans date.
pub fn picks(
    item: &Item,
    filters: &Filters,
    regex: Option<&regex::Regex>,
    today: Day,
) -> Vec<Pick> {
    let regex_keeps = |url: &Url| regex.is_none_or(|r| r.is_match(url.as_str()));
    let found: Vec<(&Url, Option<String>)> = if item.enclosures.is_empty() {
        item.link
            .iter()
            .filter(|_| !filters.extensions.is_empty())
            .map(|url| (url, extension_of(url, None)))
            .filter(|(url, ext)| {
                ext.as_deref()
                    .is_some_and(|e| filters.keeps_extension(Some(e)))
                    && regex_keeps(url)
                    && filters.keeps_size(None)
            })
            .collect()
    } else {
        item.enclosures
            .iter()
            .map(|e| (e, extension_of(&e.url, e.mime.as_deref())))
            .filter(|(e, ext)| {
                filters.keeps_extension(ext.as_deref())
                    && regex_keeps(&e.url)
                    && filters.keeps_size(e.length.filter(|&l| l > 0))
            })
            .map(|(e, ext)| (&e.url, ext))
            .collect()
    };
    let day = item.published.map_or(today, |p| p.day);
    let title = item
        .title
        .as_deref()
        .map(clean_title)
        .filter(|t| !t.is_empty());
    let many = found.len() > 1;
    found
        .into_iter()
        .enumerate()
        .map(|(n, (url, ext))| {
            let name = ext.map(|ext| {
                let title = title.clone().unwrap_or_else(|| stem_of(url));
                let rank = if many && n > 0 {
                    format!(" ({})", n + 1)
                } else {
                    String::new()
                };
                let title = if title.is_empty() {
                    "fichier".into()
                } else {
                    title
                };
                sanitize(
                    &format!("{} {title}{rank}.{ext}", day.iso()),
                    NameRules::native(),
                )
            });
            Pick {
                url: url.clone(),
                name,
            }
        })
        .collect()
}

/// Titre d'une vidéo d'un abonnement (SPEC §7.23, « Abonnements vidéo ») : « AAAA-MM-JJ
/// titre », sans extension (celle du conteneur s'y ajoute à la résolution) ; le jour écrit
/// dans le flux, sinon `today` ; sans titre, « vidéo ».
pub fn video_title(item: &Item, today: Day) -> String {
    let day = item.published.map_or(today, |p| p.day);
    let title = item
        .title
        .as_deref()
        .map(clean_title)
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "vidéo".into());
    sanitize(&format!("{} {title}", day.iso()), NameRules::native())
}

/// Titre d'un nom de fichier : espaces rassemblés, [`MAX_TITLE`] caractères au plus.
fn clean_title(title: &str) -> String {
    let joined = title.split_whitespace().collect::<Vec<_>>().join(" ");
    joined
        .chars()
        .take(MAX_TITLE)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Dernier segment du chemin, sans son extension, décodé.
fn stem_of(url: &Url) -> String {
    let last = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .unwrap_or_default();
    let decoded = percent_encoding::percent_decode_str(last).decode_utf8_lossy();
    let stem = decoded.rsplit_once('.').map_or(&*decoded, |(s, _)| s);
    clean_title(stem)
}

/// Extension d'un fichier : celle de son adresse, sinon celle de son type annoncé. Une
/// adresse de page ou de script (`ccdn.php?filename=…ogg`, courant chez les podcasts) cède
/// au type annoncé, et ne compte que faute de type connu.
pub fn extension_of(url: &Url, mime: Option<&str>) -> Option<String> {
    let last = url.path_segments().and_then(|mut s| s.next_back())?;
    let decoded = percent_encoding::percent_decode_str(last).decode_utf8_lossy();
    match crate::linkscan::extension(&decoded) {
        Some(ext) if !crate::linkscan::PAGE_EXTENSIONS.contains(&ext.as_str()) => Some(ext),
        page => mime.and_then(extension_of_mime).or(page),
    }
}

fn extension_of_mime(mime: &str) -> Option<String> {
    let ext = match mime {
        "audio/mpeg" | "audio/mp3" | "audio/mpeg3" => "mp3",
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => "m4a",
        "audio/aac" | "audio/x-aac" => "aac",
        "audio/ogg" | "application/ogg" => "ogg",
        "audio/opus" => "opus",
        "audio/flac" | "audio/x-flac" => "flac",
        "audio/wav" | "audio/x-wav" => "wav",
        "video/mp4" | "video/x-m4v" => "mp4",
        "video/webm" => "webm",
        "audio/webm" => "weba",
        "video/quicktime" => "mov",
        "application/pdf" => "pdf",
        "application/epub+zip" => "epub",
        "application/zip" => "zip",
        "image/jpeg" => "jpg",
        "image/png" => "png",
        _ => return None,
    };
    Some(ext.to_owned())
}

/// Un élément tel que lu, avant ses adresses.
#[derive(Debug, Default)]
struct RawItem {
    guid: Option<String>,
    /// `rdf:about` (RSS 1.0).
    about: Option<String>,
    title: Option<String>,
    link: Option<String>,
    /// Date de publication (`pubDate`, `published`, `dc:date`) et de mise à jour
    /// (`updated`), la première servant si elle est lisible.
    published: Option<String>,
    updated: Option<String>,
    enclosures: Vec<(String, Option<String>, Option<String>)>,
}

fn finish_item(raw: RawItem, base: &Url) -> Option<Item> {
    let link = raw
        .link
        .as_deref()
        .and_then(|l| crate::site::html::target(base, l));
    let mut seen = HashSet::new();
    let enclosures: Vec<Enclosure> = raw
        .enclosures
        .iter()
        .filter_map(|(url, length, mime)| {
            let url = crate::site::html::target(base, url)?;
            seen.insert(url.to_string()).then(|| Enclosure {
                url,
                length: length.as_deref().and_then(|l| l.trim().parse().ok()),
                mime: mime.as_deref().map(|m| {
                    m.split(';')
                        .next()
                        .unwrap_or_default()
                        .trim()
                        .to_ascii_lowercase()
                }),
            })
        })
        .take(MAX_ENCLOSURES)
        .collect();
    let published = raw
        .published
        .as_deref()
        .and_then(parse_date)
        .or_else(|| raw.updated.as_deref().and_then(parse_date));
    let title = raw
        .title
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|t| !t.is_empty());
    let key = [raw.guid.as_deref(), raw.about.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|k| !k.is_empty())
        .map(str::to_owned)
        .or_else(|| link.as_ref().map(Url::to_string))
        .or_else(|| enclosures.first().map(|e| e.url.to_string()))
        .or_else(|| {
            let title = title.as_deref()?;
            Some(format!("{title}|{}", published.map_or(0, |p| p.unix_ms)))
        })?;
    let key = if key.len() > MAX_KEY {
        let digest = Sha256::digest(key.as_bytes());
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        format!("sha256:{hex}")
    } else {
        key
    };
    Some(Item {
        key,
        title,
        link,
        published,
        enclosures,
    })
}

/// Ce que devient le texte de l'élément ouvert.
enum Pending {
    FeedTitle,
    Title,
    Guid,
    Link,
    Published,
    Updated,
}

/// Lit le XML : le format (d'après la racine), le titre du flux et les éléments bruts.
fn read_xml(bytes: &[u8]) -> Result<(Format, Option<String>, Vec<RawItem>), FeedError> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(false);
    let xml = |e: quick_xml::Error| FeedError::Xml(e.to_string());
    let mut buf = Vec::new();
    // Éléments ouverts : nom local, et nom entier (avec son préfixe).
    let mut stack: Vec<String> = Vec::new();
    let mut format = None;
    let mut feed_title = None;
    let mut items: Vec<RawItem> = Vec::new();
    let mut current: Option<RawItem> = None;
    // Profondeur de l'élément en cours dans la pile.
    let mut item_depth = 0;
    let mut text = String::new();
    let mut pending: Option<Pending> = None;
    loop {
        let event = reader.read_event_into(&mut buf).map_err(xml)?;
        match event {
            Event::Start(ref e) | Event::Empty(ref e) => {
                let empty = matches!(event, Event::Empty(_));
                let local = local_name(e);
                pending = None;
                if stack.is_empty() {
                    if format.is_some() {
                        return Err(FeedError::Xml("plusieurs éléments racine".into()));
                    }
                    format = Some(match local.as_str() {
                        "rss" => Format::Rss,
                        "RDF" => Format::Rdf,
                        "feed" => Format::Atom,
                        _ => return Err(FeedError::NotFeed),
                    });
                } else {
                    let format = format.expect("racine lue");
                    let item_tag = if format == Format::Atom {
                        "entry"
                    } else {
                        "item"
                    };
                    if local == item_tag && current.is_none() {
                        current = Some(RawItem {
                            about: attr(e, "rdf:about")?,
                            ..RawItem::default()
                        });
                        item_depth = stack.len() + 1;
                    } else if let Some(item) = current.as_mut() {
                        let direct = stack.len() == item_depth;
                        open_in_item(format, e, &local, direct, item, &mut pending)?;
                    } else if local == "title"
                        && feed_title.is_none()
                        && matches!(stack.last().map(String::as_str), Some("channel" | "feed"))
                    {
                        pending = Some(Pending::FeedTitle);
                    }
                }
                text.clear();
                if empty {
                    close(
                        stack.len() + 1,
                        &mut current,
                        item_depth,
                        &mut items,
                        &mut pending,
                        &text,
                        &mut feed_title,
                    );
                } else {
                    stack.push(local);
                }
            }
            Event::End(_) => {
                if stack.is_empty() {
                    return Err(FeedError::Xml("élément fermé sans être ouvert".into()));
                }
                close(
                    stack.len(),
                    &mut current,
                    item_depth,
                    &mut items,
                    &mut pending,
                    &text,
                    &mut feed_title,
                );
                stack.pop();
                text.clear();
            }
            Event::Text(t) => {
                if pending.is_some() {
                    let part = t
                        .xml_content(XmlVersion::Implicit1_0)
                        .map_err(|e| FeedError::Xml(e.to_string()))?;
                    text.push_str(&part);
                }
            }
            Event::CData(t) => {
                if pending.is_some() {
                    let part = t.decode().map_err(|e| FeedError::Xml(e.to_string()))?;
                    text.push_str(&part);
                }
            }
            Event::GeneralRef(r) => {
                if pending.is_some() {
                    text.push_str(&resolve_ref(&r)?);
                }
            }
            // Une DTD pourrait déclarer des entités : refusée.
            Event::DocType(_) => {
                return Err(FeedError::Xml("déclaration DOCTYPE refusée".into()));
            }
            Event::Eof => break,
            _ => {}
        }
        if items.len() >= MAX_ITEMS {
            break;
        }
        buf.clear();
    }
    let Some(format) = format else {
        return Err(FeedError::NotFeed);
    };
    Ok((format, feed_title, items))
}

/// Ouverture d'un élément dans un élément du flux ; `direct` : son enfant direct.
fn open_in_item(
    format: Format,
    e: &BytesStart<'_>,
    local: &str,
    direct: bool,
    item: &mut RawItem,
    pending: &mut Option<Pending>,
) -> Result<(), FeedError> {
    let prefixed = e.name().as_ref().contains(&b':');
    match local {
        // Media RSS : `media:content`, n'importe où dans l'élément (`media:group`) ; le
        // `content` d'Atom n'a pas d'attribut `url`.
        "content" if prefixed => {
            if let Some(url) = attr(e, "url")? {
                item.enclosures
                    .push((url, attr(e, "fileSize")?, attr(e, "type")?));
            }
        }
        _ if !direct => {}
        "title" if !prefixed => *pending = Some(Pending::Title),
        "guid" | "id" if !prefixed => *pending = Some(Pending::Guid),
        "link" if format == Format::Atom => {
            let rel = attr(e, "rel")?.unwrap_or_else(|| "alternate".into());
            if let Some(href) = attr(e, "href")? {
                match rel.trim() {
                    "enclosure" => {
                        item.enclosures
                            .push((href, attr(e, "length")?, attr(e, "type")?));
                    }
                    "alternate" if item.link.is_none() => item.link = Some(href),
                    _ => {}
                }
            }
        }
        "link" if !prefixed => *pending = Some(Pending::Link),
        "enclosure" if !prefixed => {
            if let Some(url) = attr(e, "url")? {
                item.enclosures
                    .push((url, attr(e, "length")?, attr(e, "type")?));
            }
        }
        "pubDate" | "published" | "date" | "issued" => *pending = Some(Pending::Published),
        "updated" | "modified" => *pending = Some(Pending::Updated),
        _ => {}
    }
    Ok(())
}

/// Fermeture d'un élément de profondeur `depth` (la racine : 1).
fn close(
    depth: usize,
    current: &mut Option<RawItem>,
    item_depth: usize,
    items: &mut Vec<RawItem>,
    pending: &mut Option<Pending>,
    text: &str,
    feed_title: &mut Option<String>,
) {
    if current.is_some() && depth == item_depth {
        items.extend(current.take());
        *pending = None;
        return;
    }
    let Some(what) = pending.take() else {
        return;
    };
    let value = text.trim().to_owned();
    if value.is_empty() {
        return;
    }
    let Some(item) = current.as_mut() else {
        if let Pending::FeedTitle = what {
            *feed_title = Some(value);
        }
        return;
    };
    let slot = match what {
        Pending::FeedTitle => return,
        Pending::Title => &mut item.title,
        Pending::Guid => &mut item.guid,
        Pending::Link => &mut item.link,
        Pending::Published => &mut item.published,
        Pending::Updated => &mut item.updated,
    };
    if slot.is_none() {
        *slot = Some(value);
    }
}

fn local_name(e: &BytesStart<'_>) -> String {
    String::from_utf8_lossy(e.local_name().as_ref()).into_owned()
}

fn attr(e: &BytesStart<'_>, name: &str) -> Result<Option<String>, FeedError> {
    let found = e
        .try_get_attribute(name)
        .map_err(|err| FeedError::Xml(err.to_string()))?;
    match found {
        None => Ok(None),
        Some(a) => Ok(Some(
            a.normalized_value(XmlVersion::Implicit1_0)
                .map_err(|err| FeedError::Xml(err.to_string()))?
                .into_owned(),
        )),
    }
}

/// `&amp;` et les autres entités prédéfinies, ou une référence de caractère (`&#38;`).
fn resolve_ref(r: &quick_xml::events::BytesRef<'_>) -> Result<Cow<'static, str>, FeedError> {
    if let Some(c) = r
        .resolve_char_ref()
        .map_err(|e| FeedError::Xml(e.to_string()))?
    {
        return Ok(Cow::Owned(c.to_string()));
    }
    let name = r.decode().map_err(|e| FeedError::Xml(e.to_string()))?;
    quick_xml::escape::resolve_predefined_entity(&name)
        .map(Cow::Borrowed)
        .ok_or_else(|| FeedError::Xml(format!("entité inconnue &{name};")))
}

/// Une date de flux : RFC 3339 (Atom, `dc:date`) ou RFC 2822 (RSS), lue avec indulgence.
pub fn parse_date(text: &str) -> Option<Published> {
    let text = text.trim();
    if text.len() > 64 {
        return None;
    }
    if text.as_bytes().get(4) == Some(&b'-') {
        parse_rfc3339(text)
    } else {
        parse_rfc2822(text)
    }
}

fn number<T: std::str::FromStr>(text: &str, len: std::ops::RangeInclusive<usize>) -> Option<T> {
    (len.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

/// `AAAA-MM-JJ[(T| )hh:mm[:ss[.fraction]]][Z|±hh:mm|±hhmm]` ; sans heure, minuit UTC.
fn parse_rfc3339(text: &str) -> Option<Published> {
    let (date, rest) = text.split_at_checked(10)?;
    let mut parts = date.split('-');
    let year = number(parts.next()?, 4..=4)?;
    let month = number(parts.next()?, 2..=2)?;
    let day = number(parts.next()?, 2..=2)?;
    let rest = rest.strip_prefix(['T', 't', ' ']).unwrap_or(rest);
    let (clock, zone) = match rest.find(['Z', 'z', '+', '-']) {
        Some(at) => rest.split_at(at),
        None => (rest, ""),
    };
    let (hour, minute, second) = if clock.is_empty() {
        (0, 0, 0)
    } else {
        let clock = clock.split('.').next()?;
        let mut c = clock.split(':');
        let hour = number(c.next()?, 2..=2)?;
        let minute = number(c.next()?, 2..=2)?;
        let second = c.next().map_or(Some(0), |s| number(s, 2..=2))?;
        if c.next().is_some() {
            return None;
        }
        (hour, minute, second)
    };
    let offset = match zone {
        "" | "Z" | "z" => 0,
        _ => numeric_offset(zone)?,
    };
    build(year, month, day, (hour, minute, second), offset)
}

/// `[Jour,] JJ Mois AAAA hh:mm[:ss] zone` ; zone `±hhmm`, `GMT`, `UT`, `Z` ou celles
/// d'Amérique du Nord ; inconnue, UTC.
fn parse_rfc2822(text: &str) -> Option<Published> {
    let text = text.split_once(',').map_or(text, |(_, rest)| rest);
    let mut words = text.split_whitespace();
    let day = number(words.next()?, 1..=2)?;
    let month_word = words.next()?.to_ascii_lowercase();
    let month = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ]
    .iter()
    .position(|m| month_word.starts_with(m))?;
    let year_word = words.next()?;
    let year: i32 = number(year_word, 2..=4)?;
    let year = match year_word.len() {
        2 if year < 50 => 2000 + year,
        2 => 1900 + year,
        4 => year,
        _ => return None,
    };
    let (hour, minute, second) = match words.next() {
        None => (0, 0, 0),
        Some(clock) => {
            let mut c = clock.split(':');
            let hour = number(c.next()?, 1..=2)?;
            let minute = number(c.next()?, 2..=2)?;
            let second = c.next().map_or(Some(0), |s| number(s, 2..=2))?;
            (hour, minute, second)
        }
    };
    let offset = match words.next() {
        None => 0,
        Some(zone) => match zone.to_ascii_uppercase().as_str() {
            "GMT" | "UT" | "UTC" | "Z" => 0,
            "EDT" => -4 * 3600,
            "EST" | "CDT" => -5 * 3600,
            "CST" | "MDT" => -6 * 3600,
            "MST" | "PDT" => -7 * 3600,
            "PST" => -8 * 3600,
            other => numeric_offset(other).unwrap_or(0),
        },
    };
    build(
        year,
        u8::try_from(month + 1).ok()?,
        day,
        (hour, minute, second),
        offset,
    )
}

/// `±hh:mm` ou `±hhmm`, en secondes.
fn numeric_offset(zone: &str) -> Option<i32> {
    let sign = match zone.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits: String = zone[1..].chars().filter(|&c| c != ':').collect();
    let hours: i32 = number(digits.get(..2)?, 2..=2)?;
    let minutes: i32 = number(digits.get(2..)?, 2..=2)?;
    (hours <= 23 && minutes <= 59).then_some(sign * (hours * 3600 + minutes * 60))
}

fn build(year: i32, month: u8, day: u8, clock: (u8, u8, u8), offset: i32) -> Option<Published> {
    if !(1970..=9999).contains(&year) {
        return None;
    }
    let date =
        time::Date::from_calendar_date(year, time::Month::try_from(month).ok()?, day).ok()?;
    // Une seconde intercalaire (60) compte pour la dernière de la minute.
    let at = date.with_hms(clock.0, clock.1, clock.2.min(59)).ok()?;
    let offset = time::UtcOffset::from_whole_seconds(offset).ok()?;
    let unix_ms = at
        .assume_offset(offset)
        .unix_timestamp()
        .checked_mul(1000)?;
    Some(Published {
        unix_ms,
        day: Day { year, month, day },
    })
}

#[cfg(test)]
mod tests;
