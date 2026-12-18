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
class VaultKey(private val alias: String = ALIAS, private val fileName: String = FILE) {

    /**
     * La clé du coffre. Première ouverture, ou clé du Keystore perdue (fichier illisible
     * par elle, clé invalidée) : une clé neuve, enregistrée avant d'être rendue ; le moteur
     * met alors de côté un coffre qu'elle n'ouvre pas, et le dit (SPEC §4.4). `null` si le
     * Keystore ne répond pas : le moteur garde ses secrets en mémoire pour cette fois, et rien
     * n'est touché.
     */
    fun load(context: Context): ByteArray? {
        val file = File(context.filesDir, fileName)
        return try {
            val store = KeyStore.getInstance(PROVIDER).apply { load(null) }
            val wrapping = try {
                store.getKey(alias, null) as? SecretKey
            } catch (e: UnrecoverableKeyException) {
                Log.w(TAG, "clé du Keystore perdue : clé neuve")
                store.deleteEntry(alias)
                null
            }
            if (wrapping != null && file.exists()) {
                try {
                    return unwrap(wrapping, file.readBytes())
                } catch (e: AEADBadTagException) {
                    Log.w(TAG, "clé du coffre illisible : clé neuve")
                } catch (e: KeyPermanentlyInvalidatedException) {
                    Log.w(TAG, "clé du Keystore invalidée : clé neuve")
                    store.deleteEntry(alias)
                } catch (e: UnrecoverableKeyException) {
                    Log.w(TAG, "clé du Keystore perdue : clé neuve")
                    store.deleteEntry(alias)
                } catch (e: BadFile) {
                    Log.w(TAG, "fichier de la clé du coffre abîmé : clé neuve")
                }
            }
            val usable = (if (store.containsAlias(alias)) store.getKey(alias, null) as? SecretKey else null)
                ?: create()
            val fresh = ByteArray(KEY_LEN).also { SecureRandom().nextBytes(it) }
            save(file, wrap(usable, fresh))
            fresh
        } catch (e: GeneralSecurityException) {
            Log.w(TAG, "Keystore indisponible : secrets en mémoire (${e.javaClass.simpleName})")
            null
        } catch (e: IOException) {
            Log.w(TAG, "clé du coffre non enregistrée : secrets en mémoire (${e.javaClass.simpleName})")
            null
        }
    }

    /** Efface la clé du Keystore et son fichier (tests seulement). */
    fun forget(context: Context) {
        File(context.filesDir, fileName).delete()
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
