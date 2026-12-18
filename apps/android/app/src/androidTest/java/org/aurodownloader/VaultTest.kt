package org.aurodownloader

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.aurodownloader.engine.VaultKey
import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Coffre des secrets par le Keystore (SPEC §4.4, phase 10, étape 2) : la clé du coffre se
 * garde chiffrée par le vrai Keystore de l'appareil et se relit à l'identique ; un fichier
 * abîmé ou une clé du Keystore perdue donnent une clé neuve ; et le moteur de l'application
 * range un mot de passe dans son coffre en fichier, chiffré.
 */
@RunWith(AndroidJUnit4::class)
class VaultTest {
    private val app get() = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as AuroApp

    private fun call(method: String, params: JSONObject): JSONObject {
        val done = CountDownLatch(1)
        var reply: Result<JSONObject>? = null
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            app.engine.call(method, params) { reply = it; done.countDown() }
        }
        if (!done.await(30, TimeUnit.SECONDS)) fail("$method : pas de réponse du moteur")
        return reply!!.getOrThrow()
    }

    @Test
    fun laCleDuCoffreSeGardeParLeKeystore() {
        // Alias et fichier d'essai : la vraie clé de l'application n'est pas touchée.
        val key = VaultKey(alias = "auro-vault-essai", fileName = "vault-essai.key")
        val file = File(app.filesDir, "vault-essai.key")
        key.forget(app)
        try {
            val first = assertNotNull32(key.load(app))
            assertTrue(file.exists())
            assertFalse("jamais en clair dans le fichier", contains(file.readBytes(), first))
            assertArrayEquals("relue à l'identique", first, key.load(app))

            // Fichier abîmé : clé neuve, gardée à son tour.
            val damaged = file.readBytes().also { it[it.size - 1] = (it[it.size - 1].toInt() xor 1).toByte() }
            file.writeBytes(damaged)
            val second = assertNotNull32(key.load(app))
            assertFalse(second.contentEquals(first))
            assertArrayEquals(second, key.load(app))

            // Clé du Keystore perdue (fichier gardé) : clé neuve aussi.
            java.security.KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.deleteEntry("auro-vault-essai")
            val third = assertNotNull32(key.load(app))
            assertFalse(third.contentEquals(second))
            assertArrayEquals(third, key.load(app))
        } finally {
            key.forget(app)
        }
        assertFalse(file.exists())
    }

    @Test
    fun unMotDePasseVaAuCoffreEnFichier() {
        val vault = File(app.filesDir, "auro.vault")
        assertTrue("clé de l'application gardée", File(app.filesDir, "vault.key").exists())
        val login = call(
            "login.set",
            JSONObject().put("site", "essai-coffre.exemple.org").put("username", "moi").put("password", "s3cr3t-du-coffre"),
        )
        try {
            assertTrue("coffre en fichier écrit", vault.exists())
            assertFalse("chiffré", contains(vault.readBytes(), "s3cr3t".toByteArray()))
        } finally {
            call("login.delete", JSONObject().put("loginId", login.getString("loginId")))
        }
        assertEquals("identifiant d'essai retiré", 0, countSite(call("login.list", JSONObject())))
    }

    private fun countSite(list: JSONObject): Int {
        val items = list.getJSONArray("items")
        return (0 until items.length()).count { items.getJSONObject(it).getString("site") == "essai-coffre.exemple.org" }
    }

    private fun assertNotNull32(key: ByteArray?): ByteArray {
        assertNotNull("Keystore disponible", key)
        assertEquals(VaultKey.KEY_LEN, key!!.size)
        return key
    }

    private fun contains(haystack: ByteArray, needle: ByteArray): Boolean =
        (0..haystack.size - needle.size).any { i -> needle.indices.all { haystack[i + it] == needle[it] } }
}
