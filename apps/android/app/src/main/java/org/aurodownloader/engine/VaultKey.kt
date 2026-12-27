package org.aurodownloader.engine

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Log
import java.io.File
import java.io.FileOutputStream
import java.io.IOException
import java.security.GeneralSecurityException
import java.security.KeyStore
import java.security.SecureRandom
import java.security.UnrecoverableKeyException
import javax.crypto.AEADBadTagException
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Clé du coffre des secrets du moteur (SPEC §4.4 et §5.1, phase 10, étape 2) : 32 octets
 * tirés au hasard à la première ouverture, qui ouvrent le coffre en fichier du moteur
 * (`<base>.vault`, AES-256-GCM). Elle n'est jamais écrite en clair : le fichier [fileName]
 * du dossier privé de l'application la garde chiffrée par une clé AES-256-GCM du Keystore
 * d'Android ([alias] ; matérielle, jamais exportable, sans authentification de
 * l'utilisateur : le moteur tourne aussi en arrière-plan). La sauvegarde d'Android est
 * coupée (`allowBackup="false"`) : ni l'une ni l'autre ne quittent l'appareil.
 *
 * Format du fichier : [MAGIC], le vecteur d'initialisation (12 octets), puis la clé chiffrée
 * avec son étiquette (48 octets).
 */
class VaultKey(
    private val alias: String = ALIAS,
    private val fileName: String = FILE,
    /** Lecture de la clé du Keystore, `null` si elle est absente (remplacée par les essais). */
    private val readKey: (KeyStore, String) -> SecretKey? = { store, name -> store.getKey(name, null) as? SecretKey },
) {

    /**
     * La clé du coffre. Première ouverture, ou clé vraiment perdue (absente du Keystore,
     * invalidée, ou fichier illisible par elle) : une clé neuve, enregistrée avant d'être
     * rendue ; l'ancien fichier est mis de côté (`.illisible`), et le moteur met de côté un
     * coffre qu'elle n'ouvre pas, et le dit (SPEC §4.4).
     *
     * `null` pour toute autre erreur : le moteur garde ses secrets en mémoire pour cette
     * fois, et rien n'est touché. Android lève [UnrecoverableKeyException] pour toute erreur
     * de son service de clés autre que « clé absente », erreurs passagères comprises : elle
     * ne dit pas que la clé est perdue (audit de la phase 10, Q2). Si l'erreur dure, les
     * Réglages proposent de repartir d'un coffre vide ([reset]).
     */
    fun load(context: Context): ByteArray? {
        val file = File(context.filesDir, fileName)
        return try {
            val store = KeyStore.getInstance(PROVIDER).apply { load(null) }
            var wrapping = readKey(store, alias)
            if (file.exists()) {
                val lost = if (wrapping == null) {
                    "clé du Keystore absente"
                } else {
                    try {
                        return unwrap(wrapping, file.readBytes())
                    } catch (e: AEADBadTagException) {
                        "clé du coffre illisible"
                    } catch (e: KeyPermanentlyInvalidatedException) {
                        store.deleteEntry(alias)
                        wrapping = null
                        "clé du Keystore invalidée"
                    } catch (e: BadFile) {
                        "fichier de la clé du coffre abîmé"
                    }
                }
                Log.w(TAG, "$lost : clé neuve")
                setAside(file)
            }
            val fresh = ByteArray(KEY_LEN).also { SecureRandom().nextBytes(it) }
            save(file, wrap(wrapping ?: create(), fresh))
            fresh
        } catch (e: GeneralSecurityException) {
            Log.w(TAG, "Keystore indisponible : secrets en mémoire (${e.javaClass.simpleName})")
            null
        } catch (e: IOException) {
            Log.w(TAG, "clé du coffre non enregistrée : secrets en mémoire (${e.javaClass.simpleName})")
            null
        } catch (e: RuntimeException) {
            // `ProviderException` et autres erreurs du service de clés, que rien ne déclare.
            Log.w(TAG, "Keystore indisponible : secrets en mémoire (${e.javaClass.simpleName})")
            null
        }
    }

    /**
     * Repart d'un coffre vide au prochain démarrage, à la demande de l'utilisateur, quand la
     * clé ne revient pas : la clé du Keystore est effacée, son fichier mis de côté. Faux si le
     * Keystore le refuse : rien n'est alors mis de côté.
     */
    fun reset(context: Context): Boolean = try {
        KeyStore.getInstance(PROVIDER).apply { load(null) }.deleteEntry(alias)
        val file = File(context.filesDir, fileName)
        if (file.exists()) setAside(file)
        true
    } catch (e: Exception) {
        Log.w(TAG, "coffre non remis à zéro (${e.javaClass.simpleName})")
        false
    }

    private fun setAside(file: File) {
        if (!file.renameTo(asideOf(file))) throw IOException("mise de côté refusée")
    }

    private fun asideOf(file: File) = File(file.parentFile, "${file.name}.illisible")

    /** Efface la clé du Keystore et son fichier (tests seulement). */
    fun forget(context: Context) {
        val file = File(context.filesDir, fileName)
        file.delete()
        asideOf(file).delete()
        KeyStore.getInstance(PROVIDER).apply { load(null) }.deleteEntry(alias)
    }

    private fun create(): SecretKey {
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, PROVIDER)
        generator.init(
            KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setUserAuthenticationRequired(false)
                .build()
        )
        return generator.generateKey()
    }

    private fun wrap(wrapping: SecretKey, key: ByteArray): ByteArray {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, wrapping)
        val iv = cipher.iv
        check(iv.size == IV_LEN) { "vecteur d'initialisation inattendu" }
        return MAGIC + iv + cipher.doFinal(key)
    }

    private fun unwrap(wrapping: SecretKey, bytes: ByteArray): ByteArray {
        if (bytes.size != MAGIC.size + IV_LEN + KEY_LEN + TAG_LEN ||
            !bytes.copyOfRange(0, MAGIC.size).contentEquals(MAGIC)
        ) throw BadFile()
        val iv = bytes.copyOfRange(MAGIC.size, MAGIC.size + IV_LEN)
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.DECRYPT_MODE, wrapping, GCMParameterSpec(TAG_LEN * 8, iv))
        val key = cipher.doFinal(bytes, MAGIC.size + IV_LEN, KEY_LEN + TAG_LEN)
        if (key.size != KEY_LEN) throw BadFile()
        return key
    }

    /** Fichier neuf écrit à côté, vidé sur disque, puis renommé : l'ancien ou le nouveau, jamais un mélange. */
    private fun save(file: File, bytes: ByteArray) {
        val tmp = File(file.parentFile, "$fileName.tmp")
        FileOutputStream(tmp).use {
            it.write(bytes)
            it.fd.sync()
        }
        if (!tmp.renameTo(file)) {
            tmp.delete()
            throw IOException("renommage refusé")
        }
    }

    private class BadFile : Exception()

    companion object {
        private const val TAG = "AuroDownloader"
        private const val PROVIDER = "AndroidKeyStore"
        private const val ALIAS = "auro-vault"
        private const val FILE = "vault.key"
        private const val TRANSFORMATION = "AES/GCM/NoPadding"
        /** Taille de la clé du coffre du moteur (`secrets::file::KEY_LEN`). */
        const val KEY_LEN = 32
        private const val IV_LEN = 12
        private const val TAG_LEN = 16
        private val MAGIC = byteArrayOf('A'.code.toByte(), 'V'.code.toByte(), 'K'.code.toByte(), '1'.code.toByte())
    }
}
