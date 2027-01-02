//! Recherche à syntaxe (phase 9, étape 1, SPEC §7.23, « Recherche à syntaxe ») : lecture du
//! texte saisi en termes, tous exigés. Mots comparés sans casse ni accents ([`fold`]),
//! `"phrase"`, `-exclusion`, mots-clés `site:`, `tag:`, `type:`, `ext:`, `fichier:`, tailles
//! (`>4G`), dates (`depuis:`, `avant:`), `état:`, `analyse:` et `doublon`. Un mot-clé inconnu ou illisible est
//! cherché comme du texte : la lecture n'échoue jamais.
//!
//! La page a le même lecteur (`ui/src/model.js`, `parseSearch`) ; les deux sont vérifiés par
//! le même jeu d'exemples, `search/examples.json`. Toute règle changée ici se recopie là-bas.

use serde_json::{Value, json};
use unicode_general_category::{GeneralCategory, get_general_category};
use unicode_normalization::UnicodeNormalization;

/// Plus grand nombre de termes lus ; les suivants sont ignorés.
pub const MAX_TERMS: usize = 32;

/// Plus grande taille ou durée lisible : au-delà, les deux lecteurs (nombres flottants de
/// JavaScript) ne compteraient plus juste.
const MAX_SAFE: f64 = 9_007_199_254_740_992.0;

/// Un terme de la recherche ; `not` : exclu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    pub not: bool,
    pub what: What,
}

/// Ce que demande un terme. Les textes sont déjà passés par [`fold`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// Mot ou phrase cherché dans le texte de l'entrée.
    Text(String),
    /// Hôte ou l'un de ses sous-domaines (un au moins).
    Site(Vec<String>),
    /// Tag égal (un au moins).
    Tag(Vec<String>),
    /// Type de fichier (`rules::CATEGORIES`).
    Type(Vec<&'static str>),
    /// Fin du nom du fichier, après un point (`iso`, `tar.gz`).
    Ext(Vec<String>),
    /// Nom d'un fichier contenu, torrent ou copie de site (un au moins ; SPEC §7.37).
    File(Vec<String>),
    /// Taille comparée, en octets.
    Size(Cmp, u64),
    /// Fini (ou ajouté) à partir de ce moment.
    Since(When),
    /// Fini (ou ajouté) strictement avant ce moment.
    Before(When),
    /// Groupe d'états : `completed`, `failed`, `cancelled`, `queued`, `active`, `paused`,
    /// `seeding`.
    State(Vec<&'static str>),
    /// Doublon (SPEC §7.23, audit B3).
    Duplicate,
    /// Verdict de l'analyse antivirus (SPEC §7.26) : `clean`, `suspect`, `error` ou
    /// `none` (aucun verdict).
    Scan(Vec<&'static str>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cmp {
    Gt,
    Ge,
    Lt,
    Le,
}

impl Cmp {
    pub fn sql(self) -> &'static str {
        match self {
            Cmp::Gt => ">",
            Cmp::Ge => ">=",
            Cmp::Lt => "<",
            Cmp::Le => "<=",
        }
    }
}

/// Moment d'une date : début d'une année, d'un mois ou d'un jour (heure locale), ou tant de
/// jours avant maintenant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    Date {
        year: u16,
        month: Option<u8>,
        day: Option<u8>,
    },
    Days(u64),
}

impl When {
    /// La date au format de SQLite (`AAAA-MM-JJ`), mois et jour manquants au premier.
    pub fn date_text(&self) -> Option<String> {
        match *self {
            When::Date { year, month, day } => Some(format!(
                "{year:04}-{:02}-{:02}",
                month.unwrap_or(1),
                day.unwrap_or(1)
            )),
            When::Days(_) => None,
        }
    }

    fn json(&self) -> Value {
        match *self {
            When::Date { year, month, day } => {
                let mut text = format!("{year:04}");
                if let Some(m) = month {
                    text.push_str(&format!("-{m:02}"));
                }
                if let Some(d) = day {
                    text.push_str(&format!("-{d:02}"));
                }
                json!({ "date": text })
            }
            When::Days(days) => json!({ "days": days }),
        }
    }
}

impl Term {
    /// Forme du jeu d'exemples commun aux deux lecteurs.
    pub fn to_json(&self) -> Value {
        let mut value = match &self.what {
            What::Text(t) => json!({ "text": t }),
            What::Site(v) => json!({ "site": v }),
            What::Tag(v) => json!({ "tag": v }),
            What::Type(v) => json!({ "type": v }),
            What::Ext(v) => json!({ "ext": v }),
            What::File(v) => json!({ "file": v }),
            What::Size(cmp, bytes) => json!({ "size": cmp.sql(), "bytes": bytes }),
            What::Since(w) => json!({ "since": w.json() }),
            What::Before(w) => json!({ "before": w.json() }),
            What::State(v) => json!({ "state": v }),
            What::Duplicate => json!({ "duplicate": true }),
            What::Scan(v) => json!({ "scan": v }),
        };
        if self.not {
            value["not"] = Value::Bool(true);
        }
        value
    }
}

/// Texte comparé sans casse ni accents, comme `fold` de la page : chaque caractère
/// décomposé (NFD), ses marques retirées, puis en minuscules ; gardé tel quel si le résultat
/// change de longueur (en unités UTF-16, comme en JavaScript).
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        // Le cas courant, sans décomposition : des milliers de noms de fichiers (SPEC §7.37).
        if c.is_ascii() {
            out.push(c.to_ascii_lowercase());
            continue;
        }
        let folded: String = std::iter::once(c)
            .nfd()
            .filter(|m| !is_mark(*m))
            .flat_map(char::to_lowercase)
            .collect();
        if folded.encode_utf16().count() == c.len_utf16() {
            out.push_str(&folded);
        } else {
            out.push(c);
        }
    }
    out
}

fn is_mark(c: char) -> bool {
    matches!(
        get_general_category(c),
        GeneralCategory::NonspacingMark
            | GeneralCategory::SpacingMark
            | GeneralCategory::EnclosingMark
    )
}

/// Séparateurs des termes (la même liste que la page).
fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{a0}' | '\u{3000}')
}

/// Termes du texte saisi, [`MAX_TERMS`] au plus.
pub fn parse(text: &str) -> Vec<Term> {
    let chars: Vec<char> = text.chars().collect();
    let mut terms = Vec::new();
    let mut i = 0;
    while i < chars.len() && terms.len() < MAX_TERMS {
        if is_space(chars[i]) {
            i += 1;
            continue;
        }
        let mut not = false;
        if chars[i] == '-' && chars.get(i + 1).is_some_and(|c| !is_space(*c)) {
            not = true;
            i += 1;
        }
        if chars[i] == '"' {
            // Phrase : jusqu'au guillemet suivant, ou jusqu'à la fin.
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != '"' {
                i += 1;
            }
            let phrase: String = chars[start..i].iter().collect();
            i += 1;
            let phrase = fold(phrase.trim_matches(is_space));
            if !phrase.is_empty() {
                terms.push(Term {
                    not,
                    what: What::Text(phrase),
                });
            }
            continue;
        }
        // Mot : jusqu'à un espace hors guillemets ; les guillemets du mot sont retirés
        // (`tag:"science fiction"`), le premier deux-points hors guillemets sépare le
        // mot-clé.
        let mut word = String::new();
        let mut colon = None;
        let mut quoted = false;
        let mut in_quotes = false;
        while i < chars.len() && (in_quotes || !is_space(chars[i])) {
            let c = chars[i];
            i += 1;
            if c == '"' {
                in_quotes = !in_quotes;
                quoted = true;
                continue;
            }
            if c == ':' && colon.is_none() && !in_quotes {
                colon = Some(word.len());
            }
            word.push(c);
        }
        if word.is_empty() {
            continue;
        }
        let what = read_word(&word, colon, quoted).unwrap_or_else(|| What::Text(fold(&word)));
        terms.push(Term { not, what });
    }
    terms
}

fn read_word(word: &str, colon: Option<usize>, quoted: bool) -> Option<What> {
    if let Some(at) = colon.filter(|at| *at > 0) {
        let value = &word[at + 1..];
        return match fold(&word[..at]).as_str() {
            "site" => list(value, no_dot).map(What::Site),
            "tag" => list(value, |v| Some(v.to_owned())).map(What::Tag),
            "type" => list(value, type_of).map(What::Type),
            "ext" => list(value, no_dot).map(What::Ext),
            "fichier" | "file" => list(value, |v| Some(v.to_owned())).map(What::File),
            "depuis" | "since" => when(value).map(What::Since),
            "avant" | "before" => when(value).map(What::Before),
            "etat" | "state" => list(value, state_of).map(What::State),
            "analyse" | "scan" => list(value, scan_of).map(What::Scan),
            _ => None,
        };
    }
    if word.starts_with(['<', '>']) {
        return size(word);
    }
    if !quoted
        && matches!(
            fold(word).as_str(),
            "doublon" | "doublons" | "duplicate" | "duplicates"
        )
    {
        return Some(What::Duplicate);
    }
    None
}

/// Valeurs séparées par des virgules, chacune passée par [`fold`] puis lue ; aucune valeur
/// vide gardée, et rien de lu si l'une est illisible.
fn list<T: PartialEq>(value: &str, read: impl Fn(&str) -> Option<T>) -> Option<Vec<T>> {
    let mut out = Vec::new();
    for item in value.split(',') {
        let item = fold(item.trim_matches(is_space));
        if item.is_empty() {
            continue;
        }
        let read = read(&item)?;
        if !out.contains(&read) {
            out.push(read);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Valeur sans ses points de tête (`.iso`, `.exemple.org`) ; `.` seul est illisible.
fn no_dot(value: &str) -> Option<String> {
    let value = value.trim_start_matches('.');
    (!value.is_empty()).then(|| value.to_owned())
}

fn type_of(value: &str) -> Option<&'static str> {
    Some(match value {
        "video" | "videos" => "video",
        "music" | "musique" | "musiques" | "audio" => "music",
        "documents" | "document" => "documents",
        "compressed" | "archive" | "archives" => "compressed",
        "images" | "image" => "images",
        "programs" | "program" | "programme" | "programmes" => "programs",
        "other" | "others" | "autre" | "autres" => "other",
        _ => return None,
    })
}

fn state_of(value: &str) -> Option<&'static str> {
    Some(match value {
        "completed" | "termine" | "terminee" | "termines" | "terminees" | "fini" | "finis" => {
            "completed"
        }
        "failed" | "echec" | "echecs" | "erreur" | "erreurs" => "failed",
        "cancelled" | "canceled" | "annule" | "annulee" | "annules" | "annulees" => "cancelled",
        "queued" | "attente" => "queued",
        "active" | "actif" | "actifs" | "actives" => "active",
        "paused" | "pause" => "paused",
        "seeding" | "partage" => "seeding",
        _ => return None,
    })
}

fn scan_of(value: &str) -> Option<&'static str> {
    Some(match value {
        "clean" | "sain" | "saine" | "sains" | "saines" => "clean",
        "suspect" | "suspects" | "suspecte" | "suspectes" => "suspect",
        "error" | "errors" | "erreur" | "erreurs" => "error",
        "none" | "aucune" | "aucun" => "none",
        _ => return None,
    })
}

/// `>4G`, `>=1.5G`, `<100M`, `<=2Mio` : unités binaires, décimale par point ou virgule.
fn size(word: &str) -> Option<What> {
    let (cmp, rest) = if let Some(r) = word.strip_prefix(">=") {
        (Cmp::Ge, r)
    } else if let Some(r) = word.strip_prefix("<=") {
        (Cmp::Le, r)
    } else if let Some(r) = word.strip_prefix('>') {
        (Cmp::Gt, r)
    } else {
        (Cmp::Lt, word.strip_prefix('<')?)
    };
    let rest = rest.to_ascii_lowercase();
    let digits_end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(rest.len());
    let (number, mut unit) = rest.split_at(digits_end);
    let number = decimal(number)?;
    let mut power = 0;
    if let Some(p) = unit.chars().next().and_then(|c| "kmgt".find(c)) {
        power = p as i32 + 1;
        unit = &unit[1..];
        unit = unit.strip_prefix('i').unwrap_or(unit);
    }
    unit = unit
        .strip_prefix('o')
        .or_else(|| unit.strip_prefix('b'))
        .unwrap_or(unit);
    if !unit.is_empty() {
        return None;
    }
    let bytes = (number * 1024f64.powi(power)).floor();
    (bytes <= MAX_SAFE).then_some(What::Size(cmp, bytes as u64))
}

/// `12`, `1.5`, `1,5` : chiffres, et au plus une partie décimale non vide.
fn decimal(text: &str) -> Option<f64> {
    let (whole, part) = match text.find(['.', ',']) {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(whole) || part.is_some_and(|p| !digits(p)) {
        return None;
    }
    match part {
        Some(p) => format!("{whole}.{p}").parse().ok(),
        None => whole.parse().ok(),
    }
}

/// `2026`, `2026-03`, `2026-03-01`, ou `30j` (`d`), `2s` (`w`), `6m`, `1a` (`y`).
fn when(value: &str) -> Option<When> {
    let value = fold(value);
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if let Some(unit) = value.chars().last().filter(|c| c.is_ascii_alphabetic()) {
        let n = &value[..value.len() - 1];
        if !digits(n) || n.len() > 5 {
            return None;
        }
        let per = match unit {
            'j' | 'd' => 1,
            's' | 'w' => 7,
            'm' => 30,
            'a' | 'y' => 365,
            _ => return None,
        };
        return Some(When::Days(n.parse::<u64>().ok()? * per));
    }
    let mut parts = value.split('-');
    let year = parts.next().filter(|y| y.len() == 4 && digits(y))?;
    let year: u16 = year.parse().ok()?;
    let month = match parts.next() {
        Some(m) if (1..=2).contains(&m.len()) && digits(m) => Some(m.parse::<u8>().ok()?),
        Some(_) => return None,
        None => None,
    };
    let day = match parts.next() {
        Some(d) if (1..=2).contains(&d.len()) && digits(d) => Some(d.parse::<u8>().ok()?),
        Some(_) => return None,
        None => None,
    };
    if parts.next().is_some() || !(1970..=9999).contains(&year) {
        return None;
    }
    if let Some(m) = month {
        if !(1..=12).contains(&m) {
            return None;
        }
        if let Some(d) = day
            && (d < 1 || d > days_in_month(year, m))
        {
            return None;
        }
    }
    Some(When::Date { year, month, day })
}

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => {
            29
        }
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

#[cfg(test)]
mod tests;
