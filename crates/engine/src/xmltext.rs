//! Texte d'un document XML lu par quick-xml (flux, Metalink).
//!
//! Depuis sa version 0.43, quick-xml ne lit que de l'UTF-8 : un seul octet invalide, même
//! dans un élément ignoré, fait échouer tout le document. Un flux déclaré en ISO-8859-1
//! (vieux podcasts, sites en français) se décode donc ici, avant la lecture.

use std::borrow::Cow;

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};

/// Octets lus au plus pour trouver la déclaration `<?xml … ?>`.
const DECLARATION_MAX: usize = 1024;

/// Le document en UTF-8 : tel quel s'il l'est déjà ; sinon décodé d'après sa marque
/// d'ordre des octets (UTF-8, UTF-16), puis d'après l'encodage déclaré
/// (`<?xml … encoding="…"?>`), à défaut en windows-1252, qui contient ISO-8859-1 (comme
/// les navigateurs). Un octet impossible à décoder devient U+FFFD.
pub fn utf8(bytes: &[u8]) -> Cow<'_, str> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Cow::Borrowed(text);
    }
    if let Some((encoding, bom)) = Encoding::for_bom(bytes) {
        return Cow::Owned(decode(encoding, &bytes[bom..]));
    }
    let encoding = match declared(bytes) {
        // Sans marque, une déclaration lisible en ASCII n'est pas de l'UTF-16.
        Some(e) if e == UTF_16LE || e == UTF_16BE => UTF_8,
        Some(e) => e,
        None => WINDOWS_1252,
    };
    Cow::Owned(decode(encoding, bytes))
}

fn decode(encoding: &'static Encoding, bytes: &[u8]) -> String {
    encoding.decode_without_bom_handling(bytes).0.into_owned()
}

/// L'encodage nommé par la déclaration XML, s'il est connu.
fn declared(bytes: &[u8]) -> Option<&'static Encoding> {
    let head = &bytes[..bytes.len().min(DECLARATION_MAX)];
    let head = head.strip_prefix(b"<?xml")?;
    let end = head.windows(2).position(|w| w == b"?>")?;
    let decl = &head[..end];
    let at = decl.windows(8).position(|w| w == b"encoding")?;
    let rest = decl[at + 8..].trim_ascii_start();
    let rest = rest.strip_prefix(b"=")?.trim_ascii_start();
    let (&quote, rest) = rest.split_first()?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let label = &rest[..rest.iter().position(|&b| b == quote)?];
    Encoding::for_label(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_stays_as_is_without_a_copy() {
        let doc = "<?xml version=\"1.0\"?><a>été</a>";
        assert!(matches!(utf8(doc.as_bytes()), Cow::Borrowed(s) if s == doc));
        let bom = "\u{feff}<a>é</a>";
        assert!(matches!(utf8(bom.as_bytes()), Cow::Borrowed(_)));
    }

    #[test]
    fn the_declared_encoding_decodes_the_document() {
        let doc = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>\xe9t\xe9</a>";
        assert_eq!(
            utf8(doc),
            "<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>été</a>"
        );
        let single = b"<?xml version='1.0' encoding = 'windows-1251' ?><a>\xc0</a>";
        assert!(utf8(single).ends_with("<a>А</a>"), "{}", utf8(single));
    }

    #[test]
    fn without_a_declaration_windows_1252_then_replacement() {
        assert_eq!(utf8(b"<a>\x80 \xe9</a>"), "<a>€ é</a>");
        // Déclaré UTF-8 mais faux : les octets invalides seuls sont remplacés.
        let wrong = b"<?xml version=\"1.0\" encoding=\"utf-8\"?><a>\xe9</a>";
        assert!(utf8(wrong).ends_with("<a>\u{fffd}</a>"));
        // Encodage inconnu : windows-1252.
        let unknown = b"<?xml version=\"1.0\" encoding=\"x-inconnu\"?><a>\xe9</a>";
        assert!(utf8(unknown).ends_with("<a>é</a>"));
    }

    #[test]
    fn utf16_by_its_mark_and_never_by_its_declaration_alone() {
        let text = "<?xml version=\"1.0\" encoding=\"UTF-16\"?><a>é</a>";
        let mut le = vec![0xff, 0xfe];
        le.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(utf8(&le), text);
        let mut be = vec![0xfe, 0xff];
        be.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
        assert_eq!(utf8(&be), text);
        // Déclaration en ASCII qui annonce UTF-16 : lue comme de l'UTF-8.
        let ascii = b"<?xml version=\"1.0\" encoding=\"UTF-16\"?><a>\xe9</a>";
        assert!(utf8(ascii).ends_with("<a>\u{fffd}</a>"));
    }

    #[test]
    fn a_malformed_declaration_falls_back_to_windows_1252() {
        for doc in [
            &b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\xe9"[..],
            b"<?xml version=\"1.0\" encoding=ISO-8859-1?><a>\xe9</a>",
            b"<?xml version=\"1.0\" encoding\xe9",
            b"\xe9",
            b"",
        ] {
            let text = utf8(doc);
            assert!(!text.contains('\u{fffd}') || doc.is_empty(), "{text}");
        }
    }
}
