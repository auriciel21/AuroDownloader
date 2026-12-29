//! Notifications de Windows, dont le clic rouvre ou renseigne l'application (SPEC §7.33).
//!
//! Cliquée à l'écran, une notification prévient le programme. Rangée dans le panneau de Windows
//! (délai passé, ou tout de suite avec « Ne pas déranger »), elle ne le prévient plus : garder
//! l'objet n'y change rien (essais du 2026-12-29). Elle porte donc une adresse propre à
//! l'application (`opened::split_click`), déclarée par l'installateur, que Windows ouvre dans
//! les deux cas. L'adresse ne contient qu'un jeton tiré au hasard : l'effet du clic reste ici,
//! en mémoire. Une page web qui ouvre une telle adresse montre la fenêtre, rien de plus.

use std::collections::VecDeque;
use std::sync::Mutex;

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::core::{HSTRING, Result, h};

/// Identifiant de PowerShell : seul à s'afficher pour un exécutable qui n'est pas installé.
pub const POWERSHELL_APP_ID: &str =
    r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe";

/// Clics attendus au plus ; pour une notification plus ancienne, un clic montre la fenêtre.
const KEPT: usize = 20;

type Effect = Box<dyn FnOnce() + Send>;
static WAITING: Mutex<Clicks> = Mutex::new(Clicks(VecDeque::new()));

/// Effets des clics attendus, par jeton ; chacun ne sert qu'une fois.
struct Clicks(VecDeque<(String, Effect)>);

impl Clicks {
    fn wait(&mut self, token: String, effect: Effect) {
        self.0.push_back((token, effect));
        while self.0.len() > KEPT {
            self.0.pop_front();
        }
    }

    fn take(&mut self, token: &str) -> Option<Effect> {
        let at = self.0.iter().position(|(t, _)| t == token)?;
        self.0.remove(at).map(|(_, effect)| effect)
    }
}

/// Effet du clic de cette notification ; rien pour un jeton inconnu ou déjà servi.
pub fn clicked(token: &str) {
    let effect = WAITING.lock().unwrap().take(token);
    if let Some(effect) = effect {
        effect();
    }
}

/// Montre une notification ; `effect` : l'utilisateur l'a cliquée. `scheme` : l'adresse propre
/// à l'application ; pas déclarée pour ce programme, seul un clic à l'écran répond.
pub fn show<F>(app_id: &str, scheme: &str, title: &str, body: &str, effect: F) -> Result<()>
where
    F: FnOnce() + Send + 'static,
{
    let token = uuid::Uuid::new_v4().simple().to_string();
    let address = registered(scheme).then(|| format!("{scheme}:{token}"));
    let toast =
        ToastNotification::CreateToastNotification(&document(title, body, address.as_deref())?)?;
    WAITING
        .lock()
        .unwrap()
        .wait(token.clone(), Box::new(effect));
    toast.Activated(&TypedEventHandler::new(move |_, _| {
        clicked(&token);
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id))?.Show(&toast)
}

/// L'adresse est déclarée à Windows, et pour ce programme : celle d'une autre installation
/// ouvrirait l'autre.
fn registered(scheme: &str) -> bool {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    let command = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(
            format!(r"Software\Classes\{scheme}\shell\open\command"),
            KEY_READ,
        )
        .and_then(|key| key.get_value::<String, _>(""));
    match (command, std::env::current_exe()) {
        (Ok(command), Ok(exe)) => runs(&command, &exe.to_string_lossy()),
        _ => false,
    }
}

/// La commande déclarée lance bien `exe`.
fn runs(command: &str, exe: &str) -> bool {
    command
        .to_lowercase()
        .starts_with(&format!("\"{}\" ", exe.to_lowercase()))
}

/// Le contenu, posé comme du texte : un nom de fichier n'y est jamais lu comme du XML.
fn document(title: &str, body: &str, address: Option<&str>) -> Result<XmlDocument> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(h!(
        "<toast><visual><binding template=\"ToastGeneric\"><text/><text/></binding></visual><audio silent=\"true\"/></toast>"
    ))?;
    let texts = doc.GetElementsByTagName(h!("text"))?;
    texts.Item(0)?.SetInnerText(&HSTRING::from(title))?;
    texts.Item(1)?.SetInnerText(&HSTRING::from(body))?;
    if let Some(address) = address {
        let toast = doc.DocumentElement()?;
        toast.SetAttribute(h!("activationType"), h!("protocol"))?;
        toast.SetAttribute(h!("launch"), &HSTRING::from(address))?;
    }
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    /// Le document seulement : un test ne montre rien à l'utilisateur.
    #[test]
    fn names_are_text_never_markup() {
        let xml = |address| {
            document("Rangement", "a<b>&\"c\".iso", address)
                .unwrap()
                .GetXml()
                .unwrap()
                .to_string_lossy()
        };
        let plain = xml(None);
        assert!(plain.contains("<text>Rangement</text>"), "{plain}");
        assert!(plain.contains("a&lt;b&gt;&amp;"), "{plain}");
        assert_eq!(plain.matches("<text>").count(), 2, "{plain}");
        assert!(!plain.contains("launch"), "{plain}");
        let linked = xml(Some("aurodownloader:0123"));
        assert!(linked.contains("activationType=\"protocol\""), "{linked}");
        assert!(
            linked.contains("launch=\"aurodownloader:0123\""),
            "{linked}"
        );
    }

    /// Un clic annoncé deux fois (événement et adresse) n'agit qu'une fois, un jeton inventé
    /// jamais ; les plus anciens sont oubliés.
    #[test]
    fn a_click_acts_once_and_only_for_a_known_token() {
        let done = Arc::new(AtomicUsize::new(0));
        let mut clicks = Clicks(VecDeque::new());
        for i in 0..50 {
            let done = Arc::clone(&done);
            clicks.wait(
                i.to_string(),
                Box::new(move || {
                    done.fetch_add(i, Ordering::SeqCst);
                }),
            );
        }
        assert_eq!(clicks.0.len(), KEPT);
        assert!(clicks.take("29").is_none());
        assert!(clicks.take("inventé").is_none());
        clicks.take("49").unwrap()();
        assert!(clicks.take("49").is_none());
        assert_eq!(done.load(Ordering::SeqCst), 49);
    }

    #[test]
    fn only_an_address_that_runs_this_program_counts() {
        let exe = r"C:\Apps\Auro\aurodownloader.exe";
        assert!(runs(r#""c:\apps\auro\AuroDownloader.exe" "%1""#, exe));
        assert!(!runs(r#""C:\Autre\aurodownloader.exe" "%1""#, exe));
        assert!(!runs(exe, exe));
    }
}
