package org.aurodownloader

import android.Manifest
import android.os.Build
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.rule.GrantPermissionRule
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test
import org.junit.rules.RuleChain
import org.junit.rules.TestRule
import org.junit.runner.RunWith
import java.io.File
import java.net.InetAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.random.Random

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
    val permissions: TestRule = permissions()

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
        val body = Random(Build.VERSION.SDK_INT).nextBytes(12 * 1024 * 1024 + 4321)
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
                assertArrayEquals("contenu du fichier", body, file.readBytes())
                assertFalse("aucun .part laissé", File(file.path + ".part").exists())
                assertEquals("lu en plusieurs segments", true, server.ranges > 1)
            } finally {
                call("task.remove", JSONObject().put("taskIds", JSONArray().put(id)).put("deleteFiles", true))
            }
        }
    }

    /** Serveur HTTP/1.1 minimal : `HEAD`, `GET`, plages `bytes=a-b` ; une connexion par requête. */
    private class Server(private val body: ByteArray) : AutoCloseable {
        private val socket = ServerSocket(0, 50, InetAddress.getByName("127.0.0.1"))
        val port get() = socket.localPort

        @Volatile
        var ranges = 0
            private set

        init {
            Thread {
                while (!socket.isClosed) {
                    val client = try { socket.accept() } catch (_: Exception) { break }
                    Thread { serve(client) }.start()
                }
            }.start()
        }

        private fun serve(client: Socket) = client.use {
            val reader = client.getInputStream().bufferedReader(Charsets.ISO_8859_1)
            val request = reader.readLine() ?: return
            var range: String? = null
            while (true) {
                val line = reader.readLine() ?: return
                if (line.isEmpty()) break
                if (line.startsWith("range:", ignoreCase = true)) range = line.substringAfter(':').trim()
            }
            var start = 0L
            var end = body.size - 1L
            val partial = range?.startsWith("bytes=") == true
            if (partial) {
                val (a, b) = range!!.removePrefix("bytes=").split('-', limit = 2)
                start = a.toLong()
                if (b.isNotEmpty()) end = minOf(b.toLong(), end)
                ranges += 1
            }
            val length = end - start + 1
            val head = buildString {
                append(if (partial) "HTTP/1.1 206 Partial Content\r\n" else "HTTP/1.1 200 OK\r\n")
                append("Content-Type: application/octet-stream\r\n")
                append("Accept-Ranges: bytes\r\n")
                append("ETag: \"essai\"\r\n")
                append("Content-Length: $length\r\n")
                if (partial) append("Content-Range: bytes $start-$end/${body.size}\r\n")
                append("Connection: close\r\n\r\n")
            }
            val out = client.getOutputStream()
            try {
                out.write(head.toByteArray(Charsets.ISO_8859_1))
                if (!request.startsWith("HEAD ")) out.write(body, start.toInt(), length.toInt())
                out.flush()
            } catch (_: Exception) {
                // Connexion fermée par le moteur (segment redécoupé) : rien à faire.
            }
        }

        override fun close() = socket.close()
    }

    companion object {
        /**
         * Permissions demandées par l'application, accordées d'avance : leur demande ouvrirait
         * une fenêtre du système par-dessus l'écran. Écriture sous Android 8 à 10
         * (`maxSdkVersion` 29), notifications à partir d'Android 13.
         */
        fun permissions(): TestRule = when {
            Build.VERSION.SDK_INT <= Build.VERSION_CODES.Q ->
                GrantPermissionRule.grant(Manifest.permission.WRITE_EXTERNAL_STORAGE)
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU ->
                GrantPermissionRule.grant(Manifest.permission.POST_NOTIFICATIONS)
            else -> RuleChain.emptyRuleChain()
        }
    }
}
