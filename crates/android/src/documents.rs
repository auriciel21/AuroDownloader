//! Documents de l'application Android (SPEC §7.5 bis, étape B3) : [`DocumentHost`] par
//! JNI. Le moteur n'ouvre jamais un document lui-même : il demande à la classe Kotlin
//! `org.aurodownloader.engine.NativeEngine` (méthodes statiques, `ContentResolver` de
//! l'application) de le créer, de l'effacer ou d'en lire la taille :
//!
//! - `createDocument(tree: String, name: String): String` ;
//! - `deleteDocument(uri: String): String` ;
//! - `documentSize(uri: String): Long` : la taille, ou `-1` si le fournisseur ne la donne pas ;
//! - `openDocument(uri: String): String` : ouverture en lecture pour la relecture après la
//!   copie (stockage de l'appareil seulement, 2026-12-14) ;
//! - `documentExists(uri: String): Int` : `1` présent, `0` absent, `-1` inconnu (bibliothèque,
//!   phase 10).
//!
//! Les réponses textuelles se lisent dans [`crate::reply`]. Le descripteur d'un document
//! créé est détaché par l'application (`ParcelFileDescriptor.detachFd`) : il appartient au
//! moteur, qui le ferme. Appelé depuis des fils bloquants du moteur, attachés à la machine
//! virtuelle.

use std::fs::File;
use std::io;
use std::os::fd::FromRawFd;

use auro_engine::export::{Created, DocumentHost};
use jni::errors::Error;
use jni::objects::{JClass, JString, JValue};
use jni::refs::Global;
use jni::{Env, JavaVM, jni_sig, jni_str};

use crate::reply;

/// Les documents vus par l'application : la machine virtuelle et la classe `NativeEngine`.
pub struct AndroidDocuments {
    vm: JavaVM,
    class: Global<JClass<'static>>,
}

impl AndroidDocuments {
    pub fn new(vm: JavaVM, class: Global<JClass<'static>>) -> Self {
        AndroidDocuments { vm, class }
    }
}

impl DocumentHost for AndroidDocuments {
    fn create(&self, tree_uri: &str, name: &str) -> io::Result<Created> {
        let text = self
            .vm
            .attach_current_thread(|env: &mut Env| -> Result<String, Error> {
                let tree = env.new_string(tree_uri)?;
                let name = env.new_string(name)?;
                let reply = env
                    .call_static_method(
                        &self.class,
                        jni_str!("createDocument"),
                        jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljava/lang/String;"),
                        &[JValue::Object(&tree), JValue::Object(&name)],
                    )?
                    .l()?;
                env.cast_local::<JString>(reply)?.try_to_string(env)
            })
            .map_err(failure)?;
        let created = reply::created(&text)?;
        // SAFETY: l'application a détaché ce descripteur de son `ParcelFileDescriptor`
        // (`detachFd`) pour le donner au moteur ; personne d'autre ne le ferme.
        let file = unsafe { File::from_raw_fd(created.fd) };
        Ok(Created {
            uri: created.uri,
            name: created.name,
            file,
        })
    }

    fn delete(&self, document_uri: &str) -> io::Result<()> {
        let text = self
            .vm
            .attach_current_thread(|env: &mut Env| -> Result<String, Error> {
                let uri = env.new_string(document_uri)?;
                let reply = env
                    .call_static_method(
                        &self.class,
                        jni_str!("deleteDocument"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                        &[JValue::Object(&uri)],
                    )?
                    .l()?;
                env.cast_local::<JString>(reply)?.try_to_string(env)
            })
            .map_err(failure)?;
        reply::deleted(&text)
    }

    fn size(&self, document_uri: &str) -> io::Result<Option<u64>> {
        let size = self
            .vm
            .attach_current_thread(|env: &mut Env| -> Result<i64, Error> {
                let uri = env.new_string(document_uri)?;
                env.call_static_method(
                    &self.class,
                    jni_str!("documentSize"),
                    jni_sig!("(Ljava/lang/String;)J"),
                    &[JValue::Object(&uri)],
                )?
                .j()
            })
            .map_err(failure)?;
        Ok(u64::try_from(size).ok())
    }

    fn open_read(&self, document_uri: &str) -> io::Result<Option<File>> {
        let text = self
            .vm
            .attach_current_thread(|env: &mut Env| -> Result<String, Error> {
                let uri = env.new_string(document_uri)?;
                let reply = env
                    .call_static_method(
                        &self.class,
                        jni_str!("openDocument"),
                        jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"),
                        &[JValue::Object(&uri)],
                    )?
                    .l()?;
                env.cast_local::<JString>(reply)?.try_to_string(env)
            })
            .map_err(failure)?;
        Ok(reply::opened(&text)?.map(|fd| {
            // SAFETY: l'application a détaché ce descripteur (`detachFd`) pour le donner au
            // moteur ; personne d'autre ne le ferme.
            unsafe { File::from_raw_fd(fd) }
        }))
    }

    fn exists(&self, document_uri: &str) -> io::Result<Option<bool>> {
        Ok(reply::existence(self.ask_exists(document_uri)?))
    }
}

impl AndroidDocuments {
    fn ask_exists(&self, document_uri: &str) -> io::Result<i32> {
        self.vm
            .attach_current_thread(|env: &mut Env| -> Result<i32, Error> {
                let uri = env.new_string(document_uri)?;
                env.call_static_method(
                    &self.class,
                    jni_str!("documentExists"),
                    jni_sig!("(Ljava/lang/String;)I"),
                    &[JValue::Object(&uri)],
                )?
                .i()
            })
            .map_err(failure)
    }
}

/// Échec de l'appel lui-même (exception Java non rattrapée, mémoire) : sans son texte, qui
/// pourrait citer l'adresse (SPEC §8.2).
fn failure(error: Error) -> io::Error {
    let what = match error {
        Error::CaughtJavaException { .. } | Error::JavaException => "exception de l'application",
        _ => "appel de l'application impossible",
    };
    io::Error::other(what)
}
