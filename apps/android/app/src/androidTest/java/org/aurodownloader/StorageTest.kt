package org.aurodownloader

import android.Manifest
import android.os.Build
import androidx.test.ext.junit.rules.ActivityScenarioRule
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.rule.GrantPermissionRule
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.rules.TestRule
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Écriture dans le dossier des téléchargements, sur chaque version d'Android de la CI
 * (8.0, 10, 13, 14 ; restes d'Android, étape A, 2026-12-12) : un vrai téléchargement par le
 * moteur de l'application, en plusieurs segments écrits en parallèle, depuis un serveur
 * local, dans `Download/AuroDownloader` (le dossier par défaut, SPEC §4.4) ; le fichier
 * fini est comparé octet pour octet. Sous Android 8 à 10, la permission d'écriture est
 * accordée comme le ferait l'utilisateur, après le démarrage de l'application.
 */
@RunWith(AndroidJUnit4::class)
class StorageTest {
    @get:Rule
    val screen: TestRule = onScreen()

    private val app get() = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as AuroApp

    /** Appel au moteur depuis le fil du test ; les réponses arrivent sur le fil principal. */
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
    fun unTelechargementEcritDansLeDossierPublic() {
        // Contenu calculé position par position, jamais en mémoire en entier : sous Android 10,
        // l'émulateur de la CI ne permet que 16 Mio au test (CI du 2026-12-12).
        val body = Content(12L * 1024 * 1024 + 4321, seed = Build.VERSION.SDK_INT)
        val name = "essai-stockage-${System.currentTimeMillis()}.bin"
        val dir = app.defaultFolder()
        Server(body).use { server ->
            val url = "http://127.0.0.1:${server.port}/$name"
            // Comme un ajout de l'utilisateur : par l'application, dans le dossier des réglages.
            val added = CountDownLatch(1)
            var refused: Throwable? = null
            InstrumentationRegistry.getInstrumentation().runOnMainSync {
                app.add(url) { refused = it; added.countDown() }
            }
            if (!added.await(30, TimeUnit.SECONDS)) fail("ajout : pas de réponse")
            refused?.let { throw AssertionError("Android ${Build.VERSION.SDK_INT} : ajout refusé", it) }
            val list = call("task.list", JSONObject()).optJSONArray("items") ?: JSONArray()
            val id = (0 until list.length()).map { list.getJSONObject(it) }
                .firstOrNull { it.optString("displayName") == name || it.optString("fileName") == name }
                ?.optString("taskId") ?: error("tâche ajoutée introuvable")
            try {
                var task = JSONObject()
                val deadline = System.currentTimeMillis() + 120_000
                while (System.currentTimeMillis() < deadline) {
                    task = call("task.get", JSONObject().put("taskId", id))
                    if (task.optString("state") in setOf("completed", "failed")) break
                    Thread.sleep(250)
                }
                assertEquals(
                    "Android ${Build.VERSION.SDK_INT} : ${task.optString("errorCode")} ${task.optString("errorDetail")}",
                    "completed",
                    task.optString("state"),
                )
                val file = File(task.getString("destDir"), task.getString("fileName"))
                assertEquals(dir.canonicalPath, file.parentFile!!.canonicalPath)
                assertEquals("taille du fichier", body.size, file.length())
                assertEquals("premier octet différent", -1L, body.firstDifference(file))
                assertFalse("aucun .part laissé", File(file.path + ".part").exists())
                assertEquals("lu en plusieurs segments", true, server.ranges > 1)
            } finally {
                call("task.remove", JSONObject().put("taskIds", JSONArray().put(id)).put("deleteFiles", true))
            }
        }
    }

    companion object {
        /**
         * Permissions demandées par l'application, accordées d'avance : leur demande ouvrirait
         * une fenêtre du système par-dessus l'écran. Lecture et écriture sous Android 8 à 10
         * (`maxSdkVersion` 29), notifications à partir d'Android 13.
         */
        fun permissions(): TestRule = when {
            Build.VERSION.SDK_INT <= Build.VERSION_CODES.Q ->
                GrantPermissionRule.grant(*MainActivity.STORAGE)
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU ->
                GrantPermissionRule.grant(Manifest.permission.POST_NOTIFICATIONS)
            else -> RuleChain.emptyRuleChain()
        }

        /**
         * Permissions accordées, puis l'application à l'écran pendant le test, comme quand
         * l'utilisateur ajoute un téléchargement : sans fenêtre ni transfert protégé, le moteur
         * ne télécharge pas (SPEC §7.15, `Background`). Avant, ces tests profitaient sans le
         * dire de la protection laissée par une tâche d'un autre test restée à relancer.
         */
        fun onScreen(): TestRule = RuleChain.outerRule(permissions()).around(ActivityScenarioRule(MainActivity::class.java))
    }
}
