//! Flux HLS chiffrés (décision de l'utilisateur du 2026-12-08) : une vidéo dont une liste
//! HLS porte une clé (`#EXT-X-KEY` ou `#EXT-X-SESSION-KEY` d'une autre méthode que `NONE`,
//! AES-128 compris) n'est jamais téléchargée, pas plus qu'un format protégé par DRM (SPEC
//! §1 et §8.3). yt-dlp ne marque que les DRM (`has_drm`) : le moteur lit lui-même la liste
//! de chaque flux HLS, avec les en-têtes que yt-dlp emploierait, avant de le lui confier,
//! et à la description (`media.probe`) pour le montrer d'avance.
//!
//! Liste de morceaux lue par le moteur (étape « HLS par le moteur », décisions de
//! l'utilisateur du 2026-12-11, SPEC §7.17) : [`parse_media`] rend les morceaux d'une vidéo
//! à la demande non chiffrée, que le moteur télécharge lui-même. Toute autre forme
//! ([`Unsupported`]) repart vers yt-dlp, sauf une liste chiffrée, toujours refusée.

use crate::net::{Client, NetError};

/// Taille maximale d'une liste lue.
pub(crate) const MAX_PLAYLIST: usize = 4 << 20;

/// Listes de variantes lues au plus derrière une liste principale.
const MAX_VARIANTS: usize = 8;

/// Message d'un flux chiffré refusé.
pub const ENCRYPTED: &str = "vidéo protégée (flux chiffré) : refusée";

/// Ce qu'une lecture a trouvé.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Clear,
    Encrypted,
    /// Le serveur n'a pas rendu la liste (statut autre que `200`, ou trop longue).
    Unreadable,
}

/// Valeur de l'attribut `name` d'une liste d'attributs (`NOM=valeur,…`, RFC 8216 §4.2),
/// sans ses guillemets ; les virgules entre guillemets ne coupent pas. La dernière
/// occurrence l'emporte.
fn attribute(attrs: &str, name: &str) -> Option<String> {
    let mut quoted = false;
    let mut start = 0;
    let mut found = None;
    for (i, c) in attrs
        .char_indices()
        .chain(std::iter::once((attrs.len(), ',')))
    {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => {
                let attr = attrs[start..i].trim();
                if let Some((key, value)) = attr.split_once('=')
                    && key.trim().eq_ignore_ascii_case(name)
                {
                    found = Some(value.trim().trim_matches('"').to_owned());
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    found
}

/// La méthode d'une ligne de clé ; `None` si la ligne n'en est pas une.
fn key_method(line: &str) -> Option<Option<String>> {
    let attrs = line
        .strip_prefix("#EXT-X-KEY:")
        .or_else(|| line.strip_prefix("#EXT-X-SESSION-KEY:"))?;
    Some(attribute(attrs, "METHOD"))
}

/// Une liste HLS chiffrée : une clé d'une autre méthode que `NONE` (méthode absente :
/// chiffrée par prudence), ou une protection Adobe (`#EXT-X-FAXS-CM`).
pub fn encrypted(text: &str) -> bool {
    text.lines().map(str::trim).any(|line| {
        line.starts_with("#EXT-X-FAXS-CM:")
            || key_method(line).is_some_and(|m| !m.is_some_and(|m| m.eq_ignore_ascii_case("NONE")))
    })
}

/// Adresses des variantes d'une liste principale (ligne qui suit `#EXT-X-STREAM-INF`),
/// résolues sur `base`.
fn variants(text: &str, base: &reqwest::Url) -> Vec<String> {
    let mut list = Vec::new();
    let mut next = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with("#EXT-X-STREAM-INF") {
            next = true;
        } else if next && !line.is_empty() && !line.starts_with('#') {
            next = false;
            if let Ok(url) = base.join(line)
                && matches!(url.scheme(), "http" | "https")
            {
                list.push(url.to_string());
            }
        }
    }
    list
}

/// Lit la liste HLS `url` avec `headers` et dit si elle est chiffrée ; une liste
/// principale fait lire ses variantes ([`MAX_VARIANTS`] au plus).
pub async fn check(
    client: &Client,
    url: &str,
    headers: &[(String, String)],
) -> Result<Verdict, NetError> {
    let Some((base, bytes)) = client.fetch_small_with(url, headers, MAX_PLAYLIST).await? else {
        return Ok(Verdict::Unreadable);
    };
    let text = String::from_utf8_lossy(&bytes);
    if encrypted(&text) {
        return Ok(Verdict::Encrypted);
    }
    for variant in variants(&text, &base).into_iter().take(MAX_VARIANTS) {
        match client
            .fetch_small_with(&variant, headers, MAX_PLAYLIST)
            .await?
        {
            Some((_, bytes)) if encrypted(&String::from_utf8_lossy(&bytes)) => {
                return Ok(Verdict::Encrypted);
            }
            Some(_) => {}
            None => return Ok(Verdict::Unreadable),
        }
    }
    Ok(Verdict::Clear)
}

/// Un protocole de yt-dlp pour HLS (`m3u8`, `m3u8_native`).
pub fn is_hls(protocol: &str) -> bool {
    protocol.starts_with("m3u8")
}

/// Morceaux au plus d'une liste lue par le moteur : au-delà, yt-dlp (une vidéo de 24 h en
/// morceaux de 2 s en compte 43 200).
pub const MAX_PIECES: usize = 50_000;

/// Plage d'octets d'un morceau (`#EXT-X-BYTERANGE`, `BYTERANGE` de `#EXT-X-MAP`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub start: u64,
    /// Jamais nulle.
    pub len: u64,
}

/// Un morceau : son adresse HTTP(S), résolue sur celle de la liste, et sa plage s'il en a
/// une.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub url: String,
    pub range: Option<ByteRange>,
}

/// Une liste de morceaux que le moteur sait télécharger : écrits bout à bout, après
/// l'en-tête d'initialisation des morceaux fMP4 (`#EXT-X-MAP`), ils font le flux.
#[derive(Debug, Clone, PartialEq)]
pub struct Playlist {
    pub init: Option<Piece>,
    pub pieces: Vec<Piece>,
    /// Somme des durées annoncées (`#EXTINF`), en secondes.
    pub duration_s: f64,
}

/// Pourquoi une liste n'est pas lue par le moteur : elle repart vers yt-dlp
/// (décision de l'utilisateur du 2026-12-11), sauf [`Unsupported::Encrypted`], refusée.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsupported {
    /// Pas une liste HLS (`#EXTM3U` absent en tête).
    NotHls,
    /// Liste principale (variantes) plutôt que liste de morceaux.
    Main,
    /// Liste sans fin (`#EXT-X-ENDLIST` absent : direct, ou mise à jour partielle).
    Live,
    /// Clé de chiffrement : jamais téléchargée, ni par le moteur ni par yt-dlp.
    Encrypted,
    /// Morceau manquant (`#EXT-X-GAP`) ou liste d'images clés seulement.
    Gap,
    /// En-tête d'initialisation qui change en cours de liste.
    InitChanges,
    /// Plage d'octets illisible ou sans origine.
    Range,
    /// Adresse d'un morceau illisible, ou autre que HTTP(S).
    Address,
    /// Aucun morceau, ou plus de [`MAX_PIECES`].
    Size,
}

impl Unsupported {
    /// Raison lisible, pour le journal.
    pub fn reason(self) -> &'static str {
        match self {
            Self::NotHls => "pas une liste HLS",
            Self::Main => "liste principale",
            Self::Live => "liste sans fin",
            Self::Encrypted => ENCRYPTED,
            Self::Gap => "morceaux manquants ou images clés seules",
            Self::InitChanges => "en-tête d'initialisation qui change",
            Self::Range => "plage d'octets illisible",
            Self::Address => "adresse d'un morceau illisible",
            Self::Size => "nombre de morceaux hors limites",
        }
    }
}

/// `<n>[@<o>]` ; `None` si illisible, nul ou hors des entiers.
fn byte_range(value: &str) -> Option<(u64, Option<u64>)> {
    let (len, start) = match value.trim().split_once('@') {
        Some((len, start)) => (len, Some(start.trim().parse::<u64>().ok()?)),
        None => (value, None),
    };
    let len = len.trim().parse::<u64>().ok().filter(|&n| n > 0)?;
    if let Some(start) = start {
        start.checked_add(len)?;
    }
    Some((len, start))
}

/// Une adresse de la liste résolue sur `base`, HTTP(S) seulement.
fn piece_url(base: &reqwest::Url, uri: &str) -> Result<String, Unsupported> {
    match base.join(uri) {
        Ok(url) if matches!(url.scheme(), "http" | "https") && url.host_str().is_some() => {
            Ok(url.to_string())
        }
        _ => Err(Unsupported::Address),
    }
}

/// Lit une liste de morceaux (RFC 8216) d'une vidéo à la demande, adresses résolues sur
/// `base` (adresse de la liste après redirections). Tout ce que le moteur ne sait pas
/// télécharger tel quel est [`Unsupported`].
pub fn parse_media(text: &str, base: &reqwest::Url) -> Result<Playlist, Unsupported> {
    let mut lines = text
        .lines()
        .map(|l| l.trim_start_matches('\u{feff}').trim())
        .filter(|l| !l.is_empty());
    if lines.next() != Some("#EXTM3U") {
        return Err(Unsupported::NotHls);
    }
    let mut init: Option<Piece> = None;
    let mut pieces: Vec<Piece> = Vec::new();
    let mut duration_s = 0.0;
    let mut ended = false;
    // `#EXTINF` et `#EXT-X-BYTERANGE` valent pour l'adresse qui suit.
    let mut pending_s: Option<f64> = None;
    let mut pending_range: Option<(u64, Option<u64>)> = None;
    for line in lines {
        if encrypted(line) {
            return Err(Unsupported::Encrypted);
        }
        let Some(tag) = line.strip_prefix('#') else {
            let url = piece_url(base, line)?;
            let range = match pending_range.take() {
                None => None,
                Some((len, Some(start))) => Some(ByteRange { start, len }),
                // Sans origine : à la suite du morceau précédent, de la même adresse
                // (RFC 8216 §4.3.2.2).
                Some((len, None)) => match pieces.last() {
                    Some(Piece {
                        url: previous,
                        range: Some(r),
                    }) if *previous == url => {
                        let start = r.start + r.len;
                        start.checked_add(len).ok_or(Unsupported::Range)?;
                        Some(ByteRange { start, len })
                    }
                    _ => return Err(Unsupported::Range),
                },
            };
            duration_s += pending_s.take().unwrap_or(0.0);
            pieces.push(Piece { url, range });
            if pieces.len() > MAX_PIECES {
                return Err(Unsupported::Size);
            }
            continue;
        };
        let (name, value) = tag.split_once(':').unwrap_or((tag, ""));
        match name.to_ascii_uppercase().as_str() {
            "EXT-X-STREAM-INF" | "EXT-X-I-FRAME-STREAM-INF" | "EXT-X-MEDIA" => {
                return Err(Unsupported::Main);
            }
            "EXT-X-I-FRAMES-ONLY" | "EXT-X-GAP" => return Err(Unsupported::Gap),
            // Mise à jour partielle d'une liste en direct.
            "EXT-X-SKIP" | "EXT-X-PART" | "EXT-X-PRELOAD-HINT" => return Err(Unsupported::Live),
            "EXT-X-ENDLIST" => ended = true,
            "EXTINF" => {
                let seconds = value.split(',').next().unwrap_or("").trim();
                pending_s = Some(
                    seconds
                        .parse::<f64>()
                        .ok()
                        .filter(|s| s.is_finite() && *s >= 0.0)
                        .unwrap_or(0.0),
                );
            }
            "EXT-X-BYTERANGE" => {
                pending_range = Some(byte_range(value).ok_or(Unsupported::Range)?);
            }
            "EXT-X-MAP" => {
                let uri = attribute(value, "URI").ok_or(Unsupported::Address)?;
                let range = match attribute(value, "BYTERANGE") {
                    None => None,
                    Some(r) => {
                        let (len, start) = byte_range(&r).ok_or(Unsupported::Range)?;
                        let start = start.unwrap_or(0);
                        start.checked_add(len).ok_or(Unsupported::Range)?;
                        Some(ByteRange { start, len })
                    }
                };
                let map = Piece {
                    url: piece_url(base, &uri)?,
                    range,
                };
                // Un seul en-tête, avant le premier morceau ou identique à celui-ci : les
                // morceaux se mettent bout à bout derrière lui.
                match &init {
                    Some(first) if *first == map => {}
                    None if pieces.is_empty() => init = Some(map),
                    _ => return Err(Unsupported::InitChanges),
                }
            }
            _ => {}
        }
    }
    if !ended {
        return Err(Unsupported::Live);
    }
    if pieces.is_empty() {
        return Err(Unsupported::Size);
    }
    Ok(Playlist {
        init,
        pieces,
        duration_s,
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn base() -> reqwest::Url {
        reqwest::Url::parse("https://v.example/hls/720/index.m3u8?t=1").unwrap()
    }

    fn piece(url: &str, range: Option<(u64, u64)>) -> Piece {
        Piece {
            url: url.into(),
            range: range.map(|(start, len)| ByteRange { start, len }),
        }
    }

    #[test]
    fn a_ts_list_gives_its_pieces_in_order() {
        let text = "\u{feff}#EXTM3U\r\n#EXT-X-VERSION:3\r\n#EXT-X-TARGETDURATION:6\r\n\
                    #EXT-X-MEDIA-SEQUENCE:0\r\n#EXT-X-PLAYLIST-TYPE:VOD\r\n\
                    #EXTINF:6.006,\r\nseg0.ts\r\n#EXTINF:6,titre, avec virgule\r\n\
                    /abs/seg1.ts?k=v\r\n#EXT-X-DISCONTINUITY\r\n#EXT-X-KEY:METHOD=NONE\r\n\
                    #EXTINF:2.5,\r\nhttps://cdn.example/seg2.ts\r\n#EXT-X-ENDLIST\r\n";
        let list = parse_media(text, &base()).unwrap();
        assert_eq!(list.init, None);
        assert_eq!(
            list.pieces,
            [
                piece("https://v.example/hls/720/seg0.ts", None),
                piece("https://v.example/abs/seg1.ts?k=v", None),
                piece("https://cdn.example/seg2.ts", None),
            ]
        );
        assert!((list.duration_s - 14.506).abs() < 1e-9);
    }

    #[test]
    fn fmp4_and_byte_ranges() {
        let text = "#EXTM3U\n#EXT-X-VERSION:7\n\
                    #EXT-X-MAP:URI=\"main.mp4\",BYTERANGE=\"720@0\"\n\
                    #EXTINF:4,\n#EXT-X-BYTERANGE:1000@720\nmain.mp4\n\
                    #EXTINF:4,\n#EXT-X-BYTERANGE:500\nmain.mp4\n\
                    #EXT-X-MAP:URI=\"main.mp4\",BYTERANGE=\"720@0\"\n\
                    #EXTINF:1,\nautre.m4s\n#EXT-X-ENDLIST\n";
        let list = parse_media(text, &base()).unwrap();
        assert_eq!(
            list.init,
            Some(piece("https://v.example/hls/720/main.mp4", Some((0, 720))))
        );
        assert_eq!(
            list.pieces,
            [
                piece("https://v.example/hls/720/main.mp4", Some((720, 1000))),
                piece("https://v.example/hls/720/main.mp4", Some((1720, 500))),
                piece("https://v.example/hls/720/autre.m4s", None),
            ]
        );
        // En-tête sans plage : le fichier entier.
        let whole = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:4,\na.m4s\n#EXT-X-ENDLIST\n";
        assert_eq!(
            parse_media(whole, &base()).unwrap().init,
            Some(piece("https://v.example/hls/720/init.mp4", None))
        );
    }

    #[test]
    fn other_forms_go_back_to_ytdlp() {
        let cases: &[(&str, Unsupported)] = &[
            ("", Unsupported::NotHls),
            ("<html></html>\n#EXTM3U\n", Unsupported::NotHls),
            (
                "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\n720.m3u8\n",
                Unsupported::Main,
            ),
            ("#EXTM3U\n#EXTINF:4,\na.ts\n", Unsupported::Live),
            (
                "#EXTM3U\n#EXT-X-PLAYLIST-TYPE:EVENT\n#EXTINF:4,\na.ts\n",
                Unsupported::Live,
            ),
            (
                "#EXTM3U\n#EXT-X-SKIP:SKIPPED-SEGMENTS=3\n#EXT-X-ENDLIST\n",
                Unsupported::Live,
            ),
            (
                "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXTINF:4,\na.ts\n#EXT-X-ENDLIST\n",
                Unsupported::Encrypted,
            ),
            (
                "#EXTM3U\n#EXTINF:4,\na.ts\n#EXT-X-GAP\n#EXTINF:4,\nb.ts\n#EXT-X-ENDLIST\n",
                Unsupported::Gap,
            ),
            (
                "#EXTM3U\n#EXT-X-I-FRAMES-ONLY\n#EXT-X-ENDLIST\n",
                Unsupported::Gap,
            ),
            (
                "#EXTM3U\n#EXT-X-MAP:URI=\"a.mp4\"\n#EXTINF:4,\n1.m4s\n\
                 #EXT-X-MAP:URI=\"b.mp4\"\n#EXTINF:4,\n2.m4s\n#EXT-X-ENDLIST\n",
                Unsupported::InitChanges,
            ),
            (
                "#EXTM3U\n#EXTINF:4,\n1.m4s\n#EXT-X-MAP:URI=\"a.mp4\"\n#EXT-X-ENDLIST\n",
                Unsupported::InitChanges,
            ),
            (
                "#EXTM3U\n#EXT-X-BYTERANGE:100\na.ts\n#EXT-X-ENDLIST\n",
                Unsupported::Range,
            ),
            (
                "#EXTM3U\n#EXT-X-BYTERANGE:100@0\na.ts\n#EXT-X-BYTERANGE:100\nb.ts\n#EXT-X-ENDLIST\n",
                Unsupported::Range,
            ),
            (
                "#EXTM3U\n#EXT-X-BYTERANGE:0@0\na.ts\n#EXT-X-ENDLIST\n",
                Unsupported::Range,
            ),
            (
                "#EXTM3U\n#EXT-X-BYTERANGE:2@18446744073709551615\na.ts\n#EXT-X-ENDLIST\n",
                Unsupported::Range,
            ),
            (
                "#EXTM3U\n#EXTINF:4,\nftp://x/a.ts\n#EXT-X-ENDLIST\n",
                Unsupported::Address,
            ),
            (
                "#EXTM3U\n#EXTINF:4,\ndata:video/mp2t;base64,AA\n#EXT-X-ENDLIST\n",
                Unsupported::Address,
            ),
            ("#EXTM3U\n#EXT-X-ENDLIST\n", Unsupported::Size),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_media(text, &base()), Err(*expected), "{text}");
        }
        let many = format!(
            "#EXTM3U\n{}#EXT-X-ENDLIST\n",
            "#EXTINF:1,\na.ts\n".repeat(MAX_PIECES + 1)
        );
        assert_eq!(parse_media(&many, &base()), Err(Unsupported::Size));
    }

    #[test]
    fn keys_other_than_none_mean_encrypted() {
        let clear = "#EXTM3U\n#EXT-X-VERSION:3\n#EXTINF:4,\na.ts\n#EXT-X-ENDLIST\n";
        assert!(!encrypted(clear));
        assert!(!encrypted("#EXTM3U\n#EXT-X-KEY:METHOD=NONE\na.ts\n"));
        assert!(encrypted(
            "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"https://k.example/key?a=1,b=2\",IV=0x1\na.ts\n"
        ));
        assert!(encrypted(
            "#EXTM3U\n#EXT-X-KEY:URI=\"skd://x\",KEYFORMAT=\"com.apple.streamingkeydelivery\",METHOD=SAMPLE-AES\n"
        ));
        assert!(encrypted(
            "#EXTM3U\n  #EXT-X-SESSION-KEY:METHOD=SAMPLE-AES-CTR,URI=\"data:x\"\n"
        ));
        // Une virgule dans une valeur entre guillemets ne coupe pas l'attribut.
        assert!(!encrypted(
            "#EXT-X-KEY:URI=\"https://k.example/?METHOD=AES-128,x\",METHOD=NONE\n"
        ));
        // Méthode absente : chiffrée par prudence.
        assert!(encrypted("#EXT-X-KEY:URI=\"k\"\n"));
        assert!(encrypted("#EXT-X-FAXS-CM:abc\n"));
        assert!(is_hls("m3u8_native") && is_hls("m3u8") && !is_hls("https"));
    }

    #[test]
    fn variants_of_a_main_list() {
        let base = reqwest::Url::parse("https://v.example/hls/master.m3u8?t=1").unwrap();
        let text = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\n720/index.m3u8\n\
                    #EXT-X-STREAM-INF:BANDWIDTH=2\n\nhttps://cdn.example/1080.m3u8\n\
                    #EXT-X-STREAM-INF:BANDWIDTH=3\nftp://x/y.m3u8\n";
        assert_eq!(
            variants(text, &base),
            [
                "https://v.example/hls/720/index.m3u8",
                "https://cdn.example/1080.m3u8"
            ]
        );
    }

    /// Ce que [`parse_media`] rend respecte ses règles : morceaux HTTP(S), plages non nulles
    /// et sans débordement, nombre borné, durée finie.
    fn check_rules(list: &Playlist) -> Result<(), TestCaseError> {
        prop_assert!(!list.pieces.is_empty() && list.pieces.len() <= MAX_PIECES);
        prop_assert!(list.duration_s.is_finite() && list.duration_s >= 0.0);
        for p in list.init.iter().chain(&list.pieces) {
            prop_assert!(p.url.starts_with("http://") || p.url.starts_with("https://"));
            if let Some(r) = p.range {
                prop_assert!(r.len > 0 && r.start.checked_add(r.len).is_some());
            }
        }
        Ok(())
    }

    proptest! {
        // Des octets quelconques : jamais de panique.
        #[test]
        fn any_text_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
            if let Ok(list) = parse_media(&String::from_utf8_lossy(&bytes), &base()) {
                check_rules(&list)?;
            }
        }

        // Une vraie liste abîmée : lue selon les règles, ou rendue à yt-dlp.
        #[test]
        fn damaged_lists_keep_the_rules(cut in 0usize..400, at in 0usize..400, byte in any::<u8>()) {
            let text = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\",BYTERANGE=\"720@0\"\n\
                        #EXTINF:4.5,\n#EXT-X-BYTERANGE:1000@720\nmain.mp4\n\
                        #EXTINF:4,\n#EXT-X-BYTERANGE:500\nmain.mp4\n\
                        #EXTINF:3,\nhttps://cdn.example/b.m4s?x=1\n#EXT-X-ENDLIST\n";
            let mut bytes = text.as_bytes().to_vec();
            let at = at.min(bytes.len() - 1);
            bytes[at] = byte;
            bytes.truncate(bytes.len().saturating_sub(cut));
            if let Ok(list) = parse_media(&String::from_utf8_lossy(&bytes), &base()) {
                check_rules(&list)?;
            }
        }
    }
}
