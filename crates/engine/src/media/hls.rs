//! Flux HLS chiffrés (décision de l'utilisateur du 2026-12-08) : une vidéo dont une liste
//! HLS porte une clé (`#EXT-X-KEY` ou `#EXT-X-SESSION-KEY` d'une autre méthode que `NONE`,
//! AES-128 compris) n'est jamais téléchargée, pas plus qu'un format protégé par DRM (SPEC
//! §1 et §8.3). yt-dlp ne marque que les DRM (`has_drm`) : le moteur lit lui-même la liste
//! de chaque flux HLS, avec les en-têtes que yt-dlp emploierait, avant de le lui confier,
//! et à la description (`media.probe`) pour le montrer d'avance.

use crate::net::{Client, NetError};

/// Taille maximale d'une liste lue.
const MAX_PLAYLIST: usize = 4 << 20;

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

/// La méthode d'une ligne de clé ; `None` si la ligne n'en est pas une.
fn key_method(line: &str) -> Option<Option<String>> {
    let attrs = line
        .strip_prefix("#EXT-X-KEY:")
        .or_else(|| line.strip_prefix("#EXT-X-SESSION-KEY:"))?;
    // Attributs séparés par des virgules, hors des valeurs entre guillemets.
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
                if let Some((name, value)) = attr.split_once('=')
                    && name.trim().eq_ignore_ascii_case("METHOD")
                {
                    found = Some(value.trim().trim_matches('"').to_owned());
                }
                start = i + 1;
            }
            _ => {}
        }
    }
    Some(found)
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
