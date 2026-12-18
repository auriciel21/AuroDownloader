//! Liaison JNI avec la classe Kotlin `org.aurodownloader.engine.NativeEngine` :
//!
//! - `startEngine(context: Context, db: String, staging: String, vaultKey: ByteArray?):
//!   String` : initialise la vérification des certificats d'Android (HTTPS), puis démarre
//!   le moteur sur la base `db`, avec les documents de l'application et son dossier
//!   d'attente `staging` (SPEC §7.5 bis ; vide : pas de destination document) et la clé
//!   de son coffre en fichier (SPEC §4.4 ; `null` : secrets en mémoire) ; rend `""`, ou la
//!   raison d'un échec ;
//! - `vaultSetAside(): Boolean` : vrai si la clé n'ouvrait plus le coffre, mis de côté au
//!   démarrage (les mots de passe sont à saisir de nouveau) ;
//! - `send(message: String)` : un message JSON-RPC pour le moteur ;
//! - `stop()` : arrête le moteur, ses tâches enregistrées ;
//! - en retour, le moteur appelle `NativeEngine.onMessage(message: String)` (statique),
//!   depuis l'un de ses fils, pour chaque réponse et chaque notification ; et les méthodes
//!   statiques des documents (`crate::documents`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use auro_engine::export::Documents;

use jni::errors::{Error, ThrowRuntimeExAndDefault};
use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::refs::Reference as _;
use jni::{EnvUnowned, jni_sig, jni_str};
use zeroize::Zeroizing;

use crate::Host;
use crate::documents::AndroidDocuments;

/// Le moteur du processus : un seul, démarré par `startEngine`.
static HOST: Mutex<Option<Host>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_aurodownloader_engine_NativeEngine_startEngine<'caller>(
    mut unowned: EnvUnowned<'caller>,
    class: JClass<'caller>,
    context: JObject<'caller>,
    db: JString<'caller>,
    staging: JString<'caller>,
    vault_key: JByteArray<'caller>,
) -> JString<'caller> {
    unowned
        .with_env(|env| -> Result<JString<'caller>, Error> {
            let mut host = HOST.lock().unwrap_or_else(|e| e.into_inner());
            if host.is_some() {
                return env.new_string("");
            }
            // Avant toute requête : sans elle, le vérificateur panique au premier
            // certificat (SPEC §7.5).
            rustls_platform_verifier::android::init_with_env(env, context)?;
            auro_engine::net::platform_tls_ready();
            let db = db.try_to_string(env)?;
            let staging = staging.try_to_string(env)?;
            let vm = env.get_java_vm()?;
            let documents = if staging.is_empty() {
                None
            } else {
                Some(Documents {
                    host: Arc::new(AndroidDocuments::new(
                        vm.clone(),
                        env.new_global_ref(&class)?,
                    )),
                    staging: PathBuf::from(staging),
                    pace: None,
                })
            };
            let class = env.new_global_ref(class)?;
            let on_message = move |line: String| {
                let _ = vm.attach_current_thread(|env| -> Result<(), Error> {
                    let message = env.new_string(line)?;
                    env.call_static_method(
                        &class,
                        jni_str!("onMessage"),
                        jni_sig!("(Ljava/lang/String;)V"),
                        &[JValue::Object(&message)],
                    )?;
                    Ok(())
                });
            };
            // La clé du coffre, 32 octets, effacée de la mémoire après l'ouverture ; une
            // clé d'une autre taille compte comme absente (secrets en mémoire).
            let key = if vault_key.is_null() {
                None
            } else {
                Zeroizing::new(env.convert_byte_array(&vault_key)?)
                    .as_slice()
                    .try_into()
                    .ok()
                    .map(Zeroizing::<[u8; auro_engine::secrets::file::KEY_LEN]>::new)
            };
            match Host::start(Path::new(&db), documents, key.as_deref(), on_message) {
                Ok(started) => {
                    *host = Some(started);
                    env.new_string("")
                }
                Err(reason) => env.new_string(reason),
            }
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_aurodownloader_engine_NativeEngine_vaultSetAside<'caller>(
    mut unowned: EnvUnowned<'caller>,
    _class: JClass<'caller>,
) -> bool {
    unowned
        .with_env(|_env| -> Result<bool, Error> {
            Ok(HOST
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_some_and(Host::vault_set_aside))
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_org_aurodownloader_engine_NativeEngine_send<'caller>(
    mut unowned: EnvUnowned<'caller>,
    _class: JClass<'caller>,
    message: JString<'caller>,
) {
    unowned
        .with_env(|env| -> Result<(), Error> {
            let message = message.try_to_string(env)?;
            if let Some(host) = HOST.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                host.send(&message);
            }
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
}
