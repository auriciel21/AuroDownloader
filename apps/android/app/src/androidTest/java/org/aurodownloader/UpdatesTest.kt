package org.aurodownloader

import android.content.Context
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.junit4.accessibility.enableAccessibilityChecks
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.test.ext.junit.runners.AndroidJUnit4
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestRule
import org.junit.runner.RunWith
import java.io.File
import java.security.MessageDigest

/**
 * Nouvelle version de l'application (SPEC §7.35) : lecture de `latest.json`, refus d'un APK
 * qui ne convient pas, et parcours complet avec des serveurs locaux, jusqu'à la porte de
 * l'installateur d'Android (jamais ouvert : rien n'est installé par ces tests).
 */
@RunWith(AndroidJUnit4::class)
class UpdatesTest {
    @get:Rule(order = 0)
    val permissions: TestRule = StorageTest.permissions()

    @get:Rule(order = 1)
    val rule = createAndroidComposeRule<MainActivity>()

    private val app get() = rule.activity.application as AuroApp
    private val hash = "a".repeat(64)

    private fun latest(version: String, url: String, sha256: String = hash, size: Long = 10) = JSONObject()
        .put("version", version).put("notes", "Corrections.\n")
        .put("android", JSONObject().put("url", url).put("sha256", sha256).put("size", size)).toString()

    @Test
    fun seuleLaPublicationDeCetteVersionDonneUnApk() {
        val good = "$RELEASES/download/v9.1.0/AuroDownloader_9.1.0_arm64.apk"
        val release = parseRelease(latest("9.1.0", good))
        assertEquals(Release("9.1.0", "Corrections.", ReleaseApk(good, hash, 10)), release)
        assertEquals("$RELEASES/tag/v9.1.0", release.page)
        for (bad in listOf(
            latest("9.1.0", "https://exemple.org/AuroDownloader_9.1.0_arm64.apk"),
            latest("9.1.0", good.replace("https:", "http:")),
            latest("9.1.0", good.replace("v9.1.0", "v9.0.0")),
            latest("9.1.0", "$RELEASES/download/v9.1.0/../../../../autre/projet.apk"),
            latest("9.1.0", good, sha256 = "abc"),
            latest("9.1.0", good, size = 0),
            """{"version":"9.1.0"}""",
        )) assertNull(bad, parseRelease(bad).apk)
        assertThrows(IllegalArgumentException::class.java) { parseRelease("""{"version":"9.1.0/../x"}""") }
        assertThrows(Exception::class.java) { parseRelease("<html>") }
    }

    @Test
    fun lesVersionsSeComparentParNombres() {
        assertTrue(isNewer("0.10.0", "0.9.9"))
        assertTrue(isNewer("1.0.0", "0.99.99"))
        assertFalse(isNewer("0.5.0", "0.5.0"))
        assertFalse(isNewer("0.4.9", "0.5.0"))
        assertFalse(isNewer("0.6", "0.5.0"))
        assertFalse(isNewer("0.6.0", "?"))
    }

    @Test
    fun unApkQuiNeConvientPasEstRefuseAvecSaRaison() {
        val junk = File(rule.activity.cacheDir, "essai-faux.apk").apply { writeText("pas un APK") }
        try {
            assertEquals(R.string.update_unreadable, app.updates.refusal(junk))
        } finally {
            junk.delete()
        }
        // L'application elle-même : bonne signature, mais pas plus récente.
        assertEquals(R.string.update_not_newer, app.updates.refusal(File(app.applicationInfo.sourceDir)))
    }

    @Test
    fun bandeauBoiteTelechargementPuisMenage() {
        rule.enableAccessibilityChecks()
        val bytes = ByteArray(300_000) { (it * 7).toByte() }
        val sha256 = MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
        fun text(id: Int, vararg args: Any) = rule.activity.getString(id, *args)
        fun inDialog(id: Int) = hasText(text(id)) and hasClickAction() and hasAnyAncestor(isDialog())
        val prefs = app.getSharedPreferences("updates", Context.MODE_PRIVATE)
        Server(Bytes(bytes)).use { files ->
            val json = latest("9.1.0", "http://127.0.0.1:${files.port}/essai-maj.apk", sha256, bytes.size.toLong())
            Server(Bytes(json.toByteArray()), "application/json").use { site ->
                try {
                    rule.runOnUiThread { app.updates.checkTrial("http://127.0.0.1:${site.port}/latest.json") }
                    rule.waitUntil(20_000) { app.updates.shown.value }
                    rule.waitUntil(10_000) { rule.onAllNodes(inDialog(R.string.update_download)).fetchSemanticsNodes().isNotEmpty() }
                    rule.onNodeWithText("Corrections.").assertExists()
                    rule.onNode(inDialog(R.string.close)).performClick()
                    // Boîte fermée : le bandeau reste, et y ramène.
                    rule.onNodeWithText(text(R.string.update_available, "9.1.0")).assertExists()
                    rule.onNodeWithText(text(R.string.update_see)).performClick()
                    rule.onNode(inDialog(R.string.update_download)).performClick()
                    rule.waitUntil(60_000) { app.updates.ready() != null }
                    val apk = app.updates.ready()!!
                    assertTrue("hors du dossier privé", apk.path.startsWith(app.filesDir.path))
                    assertTrue(apk.readBytes().contentEquals(bytes))
                    // Sans l'accord donné dans les réglages d'Android, seul « Autoriser… » est proposé.
                    if (!app.updates.allowed.value) {
                        rule.waitUntil(10_000) { rule.onAllNodes(inDialog(R.string.update_allow)).fetchSemanticsNodes().isNotEmpty() }
                    }
                    val task = app.updates.task!!.id
                    rule.runOnUiThread { app.updates.postpone() }
                    rule.waitForIdle()
                    assertNull("« Plus tard » laisse le bandeau", app.updates.banner)
                    // Au démarrage qui suit l'installation : tâche, fichier et entrée retirés.
                    prefs.edit().putString("taskVersion", "0.0.1").commit()
                    rule.runOnUiThread { Updates(app) }
                    rule.waitUntil(20_000) { task !in app.downloads.tasks }
                    assertFalse("APK laissé", apk.exists())
                    var left: Boolean? = null
                    rule.waitUntil(20_000) {
                        rule.runOnUiThread { app.entryOfTask(task) { left = it != null } }
                        left == false
                    }
                    rule.waitUntil(5_000) { !apk.parentFile!!.exists() }
                } finally {
                    rule.runOnUiThread { app.updates.close() }
                    prefs.edit().clear().commit()
                }
            }
        }
    }
}
