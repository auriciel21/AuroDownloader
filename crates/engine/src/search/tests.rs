use proptest::prelude::*;
use serde_json::Value;

use super::*;

/// Le jeu d'exemples commun aux deux lecteurs (la page le lit aussi :
/// `ui/tests/search.test.js`).
#[test]
fn every_shared_example_reads_as_expected() {
    let examples: Value = serde_json::from_str(include_str!("examples.json")).unwrap();
    let examples = examples["examples"].as_array().unwrap();
    assert!(examples.len() > 50);
    for example in examples {
        let input = example["input"].as_str().unwrap();
        let got: Vec<Value> = parse(input).iter().map(Term::to_json).collect();
        assert_eq!(
            Value::Array(got),
            example["terms"],
            "texte saisi : {input:?}"
        );
    }
}

#[test]
fn fold_drops_case_and_accents_and_keeps_lengths() {
    assert_eq!(fold("Déjà Vu"), "deja vu");
    assert_eq!(fold("ÉLÈVE çà Ñ"), "eleve ca n");
    assert_eq!(fold("Ελληνικά"), "ελληνικα");
    // Décomposé en « I » et un point combinant, retiré : « i », comme la page.
    assert_eq!(fold("İ"), "i");
    assert_eq!(fold("ß"), "ß");
    assert_eq!(fold("日本"), "日本");
    assert_eq!(fold("😀a"), "😀a");
    // Une marque isolée changerait la longueur : gardée, comme la page.
    assert_eq!(fold("e\u{301}"), "e\u{301}");
}

#[test]
fn dates_give_their_first_day() {
    let date = |t: &str| match parse(t).remove(0).what {
        What::Since(w) | What::Before(w) => w.date_text(),
        other => panic!("{other:?}"),
    };
    assert_eq!(date("depuis:2026").as_deref(), Some("2026-01-01"));
    assert_eq!(date("avant:2026-3").as_deref(), Some("2026-03-01"));
    assert_eq!(date("since:2024-02-29").as_deref(), Some("2024-02-29"));
    assert_eq!(date("since:30j"), None);
}

proptest! {
    /// Texte quelconque : jamais d'échec, jamais plus de MAX_TERMS termes, jamais de terme
    /// vide.
    #[test]
    fn any_text_reads_without_failing(text in "\\PC{0,200}") {
        let terms = parse(&text);
        prop_assert!(terms.len() <= MAX_TERMS);
        for term in terms {
            if let What::Text(t) = &term.what {
                prop_assert!(!t.is_empty());
            }
        }
    }

    /// Des caractères de la syntaxe en grand nombre.
    #[test]
    fn syntax_characters_read_without_failing(text in "[-\"': ,.<>=0-9a-zKMGTioé\t]{0,300}") {
        prop_assert!(parse(&text).len() <= MAX_TERMS);
    }
}
