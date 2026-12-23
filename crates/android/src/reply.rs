//! Réponses de l'application aux demandes de documents du moteur (SPEC §7.5 bis, étape
//! B3) : texte rendu par les méthodes statiques de `NativeEngine` (Kotlin), lu ici sans
//! dépendre d'Android, pour se tester partout.
//!
//! - création : `"ok\n<descripteur>\n<adresse>\n<nom>"`, ou `"<sorte>\n<raison>"` ;
//! - effacement : `""`, ou `"<sorte>\n<raison>"` ;
//! - ouverture en lecture (relecture, 2026-12-14) : `"ok\n<descripteur>"`, `""` (pas de
//!   relecture : fournisseur en ligne), ou `"<sorte>\n<raison>"` ;
//! - existence (bibliothèque, phase 10) : un nombre, `1` présent, `0` absent, `-1` inconnu ;
//! - dossier créé, document renommé (extraction, SPEC §7.28, lot 5) : `"ok\n<adresse>\n<nom>"`,
//!   ou `"<sorte>\n<raison>"` ; sorte `pris` : le nom est déjà pris ;
//! - enfant cherché par son nom (lot 5) : `"ok\n<adresse>"`, `""` (absent), ou
//!   `"<sorte>\n<raison>"`.
//!
//! Sortes : `absent`, `permission`, `place`, `pris`, `autre`. La raison, écrite par l'application
//! pour l'utilisateur, ne cite jamais l'adresse (SPEC §8.2).

use std::io;

/// Un document créé par l'application : son descripteur détaché, son adresse, son nom réel.
#[derive(Debug, PartialEq, Eq)]
pub struct CreatedReply {
    pub fd: i32,
    pub uri: String,
    pub name: String,
}

/// Lit la réponse d'une création.
pub fn created(reply: &str) -> io::Result<CreatedReply> {
    let Some(rest) = reply.strip_prefix("ok\n") else {
        return Err(refusal(reply));
    };
    let unreadable = || io::Error::other("réponse de l'application illisible");
    // Le nom en dernier : seul champ qui pourrait contenir un saut de ligne.
    let mut parts = rest.splitn(3, '\n');
    let (Some(fd), Some(uri), Some(name)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(unreadable());
    };
    let fd: i32 = fd.parse().map_err(|_| unreadable())?;
    if fd < 0 || !uri.starts_with("content://") || name.is_empty() {
        return Err(unreadable());
    }
    Ok(CreatedReply {
        fd,
        uri: uri.to_owned(),
        name: name.to_owned(),
    })
}

/// Lit la réponse d'une ouverture en lecture : le descripteur détaché, ou `None` quand le
/// fournisseur ne se relit pas.
pub fn opened(reply: &str) -> io::Result<Option<i32>> {
    if reply.is_empty() {
        return Ok(None);
    }
    let Some(fd) = reply.strip_prefix("ok\n") else {
        return Err(refusal(reply));
    };
    match fd.parse::<i32>() {
        Ok(fd) if fd >= 0 => Ok(Some(fd)),
        _ => Err(io::Error::other("réponse de l'application illisible")),
    }
}

/// Lit la réponse d'une création de dossier ou d'un renommage : l'adresse et le nom réel.
pub fn named(reply: &str) -> io::Result<(String, String)> {
    let Some(rest) = reply.strip_prefix("ok\n") else {
        return Err(refusal(reply));
    };
    // Le nom en dernier : seul champ qui pourrait contenir un saut de ligne.
    match rest.split_once('\n') {
        Some((uri, name)) if uri.starts_with("content://") && !name.is_empty() => {
            Ok((uri.to_owned(), name.to_owned()))
        }
        _ => Err(io::Error::other("réponse de l'application illisible")),
    }
}

/// Lit la réponse d'une recherche d'enfant : son adresse, ou `None` s'il est absent.
pub fn found(reply: &str) -> io::Result<Option<String>> {
    if reply.is_empty() {
        return Ok(None);
    }
    let Some(uri) = reply.strip_prefix("ok\n") else {
        return Err(refusal(reply));
    };
    if uri.starts_with("content://") && !uri.contains('\n') {
        Ok(Some(uri.to_owned()))
    } else {
        Err(io::Error::other("réponse de l'application illisible"))
    }
}

/// Lit la réponse d'une demande d'existence : `None` quand l'application ne sait pas.
pub fn existence(code: i32) -> Option<bool> {
    match code {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

/// Lit la réponse d'un effacement.
pub fn deleted(reply: &str) -> io::Result<()> {
    if reply.is_empty() {
        Ok(())
    } else {
        Err(refusal(reply))
    }
}

/// Refus de l'application, `"<sorte>\n<raison>"`, en erreur d'entrée-sortie.
fn refusal(reply: &str) -> io::Error {
    let (kind, reason) = reply.split_once('\n').unwrap_or(("autre", reply));
    let kind = match kind {
        "absent" => io::ErrorKind::NotFound,
        "permission" => io::ErrorKind::PermissionDenied,
        "place" => io::ErrorKind::StorageFull,
        "pris" => io::ErrorKind::AlreadyExists,
        _ => io::ErrorKind::Other,
    };
    let reason = if reason.is_empty() {
        "refusé par l'application"
    } else {
        reason
    };
    io::Error::new(kind, reason.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn existence_is_yes_no_or_unknown() {
        assert_eq!(existence(1), Some(true));
        assert_eq!(existence(0), Some(false));
        assert_eq!(existence(-1), None);
        assert_eq!(existence(7), None);
    }

    #[test]
    fn a_created_document_gives_its_descriptor_address_and_real_name() {
        let reply = created("ok\n42\ncontent://fournisseur/tree/x/document/y\nv (1).bin").unwrap();
        assert_eq!(
            reply,
            CreatedReply {
                fd: 42,
                uri: "content://fournisseur/tree/x/document/y".into(),
                name: "v (1).bin".into(),
            }
        );
        // Le nom vient en dernier : il garde tout ce qui suit.
        assert_eq!(created("ok\n3\ncontent://a\nb\nc").unwrap().name, "b\nc");
    }

    #[test]
    fn a_malformed_creation_reply_is_refused() {
        for reply in [
            "ok\n",
            "ok\n42",
            "ok\n42\ncontent://a",
            "ok\nx\ncontent://a\nv.bin",
            "ok\n-1\ncontent://a\nv.bin",
            "ok\n42\nfile:///a\nv.bin",
            "ok\n42\ncontent://a\n",
        ] {
            let error = created(reply).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::Other, "{reply:?}");
            assert_eq!(error.to_string(), "réponse de l'application illisible");
        }
    }

    #[test]
    fn a_refusal_keeps_its_kind_and_reason() {
        let cases = [
            ("absent\ndossier introuvable", io::ErrorKind::NotFound),
            (
                "permission\npermission retirée",
                io::ErrorKind::PermissionDenied,
            ),
            ("place\nplus de place", io::ErrorKind::StorageFull),
            ("autre\nfournisseur injoignable", io::ErrorKind::Other),
        ];
        for (reply, kind) in cases {
            let error = created(reply).unwrap_err();
            assert_eq!(error.kind(), kind);
            assert_eq!(error.to_string(), reply.split_once('\n').unwrap().1);
            assert_eq!(deleted(reply).unwrap_err().kind(), kind);
        }
        assert_eq!(created("bizarre").unwrap_err().to_string(), "bizarre");
        assert_eq!(
            deleted("permission\n").unwrap_err().to_string(),
            "refusé par l'application"
        );
        assert!(deleted("").is_ok());
    }

    #[test]
    fn a_named_reply_gives_the_address_and_real_name() {
        assert_eq!(
            named("ok\ncontent://f/tree/x/document/y\nphotos (1)").unwrap(),
            ("content://f/tree/x/document/y".into(), "photos (1)".into())
        );
        for reply in [
            "ok\n",
            "ok\ncontent://a",
            "ok\ncontent://a\n",
            "ok\nfile:///a\nb",
        ] {
            assert_eq!(
                named(reply).unwrap_err().to_string(),
                "réponse de l'application illisible",
                "{reply:?}"
            );
        }
        let taken = named("pris\nnom déjà pris").unwrap_err();
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(taken.to_string(), "nom déjà pris");
    }

    #[test]
    fn a_found_reply_gives_the_address_or_nothing() {
        assert_eq!(
            found("ok\ncontent://f/tree/x/document/y").unwrap(),
            Some("content://f/tree/x/document/y".into())
        );
        assert_eq!(found("").unwrap(), None);
        for reply in ["ok\n", "ok\nfile:///a", "ok\ncontent://a\nb"] {
            assert!(found(reply).is_err(), "{reply:?}");
        }
        assert_eq!(
            found("permission\npermission retirée").unwrap_err().kind(),
            io::ErrorKind::PermissionDenied
        );
    }

    #[test]
    fn an_opened_document_gives_its_descriptor_or_nothing_to_reread() {
        assert_eq!(opened("ok\n7").unwrap(), Some(7));
        assert_eq!(opened("").unwrap(), None);
        for reply in ["ok\n", "ok\nx", "ok\n-1", "ok\n7\n8"] {
            assert_eq!(
                opened(reply).unwrap_err().to_string(),
                "réponse de l'application illisible",
                "{reply:?}"
            );
        }
        let error = opened("absent\ndossier introuvable").unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert_eq!(error.to_string(), "dossier introuvable");
    }
}
