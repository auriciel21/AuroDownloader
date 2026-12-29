//! Notification du système après un passage du rangement selon l'âge (SPEC §7.33) : ce que
//! les règles ont déplacé, mis à la corbeille, ou n'ont pas pu y mettre.
//!
//! Rien pour un passage qui n'a fait que laisser des fichiers que l'utilisateur a lui-même
//! modifiés ou déplacés, comme pour les destinations de la section 7.24.

use serde_json::Value;

/// Noms montrés au plus ; les autres sont comptés.
const NAMES: usize = 3;
/// Longueur d'un nom montré.
const NAME_CHARS: usize = 60;

/// Titre et texte d'un passage (`params` de `tidy.done`), dans la langue de l'interface ;
/// `None` : rien à dire.
pub fn tidied(params: &Value, lang: &str) -> Option<(String, String)> {
    let count = |key: &str| params[key].as_u64().unwrap_or(0);
    let (moved, trashed, refused) = (count("moved"), count("trashed"), count("refused"));
    let done = moved + trashed;
    if done + refused == 0 {
        return None;
    }
    let fr = lang == "fr";
    let mut parts = Vec::new();
    if moved > 0 {
        parts.push(match (fr, moved) {
            (true, 1) => "1 fichier déplacé".to_owned(),
            (true, n) => format!("{n} fichiers déplacés"),
            (false, 1) => "1 file moved".to_owned(),
            (false, n) => format!("{n} files moved"),
        });
    }
    if trashed > 0 {
        parts.push(if fr {
            format!("{trashed} à la corbeille")
        } else {
            format!("{trashed} to the recycle bin")
        });
    }
    if refused > 0 {
        parts.push(match (fr, refused) {
            (true, 1) => "1 refusé par la corbeille".to_owned(),
            (true, n) => format!("{n} refusés par la corbeille"),
            (false, n) => format!("{n} refused by the recycle bin"),
        });
    }
    let mut body = parts.join(", ");
    let names: Vec<String> = params["names"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .take(NAMES)
        .map(short)
        .collect();
    if !names.is_empty() {
        body.push_str(if fr { " : " } else { ": " });
        body.push_str(&names.join(", "));
        if done > names.len() as u64 {
            body.push('…');
        }
    }
    let title = if fr {
        "Rangement selon l'âge"
    } else {
        "Tidying by age"
    };
    Some((title.to_owned(), body))
}

/// Un nom sans caractère de contrôle, coupé s'il est long.
fn short(name: &str) -> String {
    let mut chars = name.chars().filter(|c| !c.is_control());
    let mut out: String = chars.by_ref().take(NAME_CHARS).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tidying_pass_is_told_in_the_interface_language() {
        let report = json!({"moved": 1, "trashed": 4, "refused": 1, "kept": 3, "postponed": 0,
            "names": ["a.iso", "b\n.iso", "c.iso", "d.iso", "e.iso"]});
        assert_eq!(
            tidied(&report, "fr").unwrap(),
            (
                "Rangement selon l'âge".to_owned(),
                "1 fichier déplacé, 4 à la corbeille, 1 refusé par la corbeille : a.iso, b.iso, c.iso…"
                    .to_owned()
            )
        );
        assert_eq!(
            tidied(&json!({"moved": 2, "names": ["a", "b"]}), "en")
                .unwrap()
                .1,
            "2 files moved: a, b"
        );
        let long = tidied(&json!({"moved": 1, "names": ["x".repeat(200)]}), "fr").unwrap();
        assert!(
            long.1.ends_with('…') && long.1.chars().count() < 100,
            "{}",
            long.1
        );
    }

    #[test]
    fn files_the_user_changed_are_not_told() {
        let kept =
            json!({"moved": 0, "trashed": 0, "refused": 0, "kept": 2, "postponed": 1, "names": []});
        assert_eq!(tidied(&kept, "fr"), None);
        assert_eq!(tidied(&json!({}), "en"), None);
    }
}
