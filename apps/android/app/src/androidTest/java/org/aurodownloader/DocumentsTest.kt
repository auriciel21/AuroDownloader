package org.aurodownloader

import android.net.Uri
import android.os.Build
import android.provider.DocumentsContract
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.aurodownloader.engine.NativeEngine
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestRule
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Destinations documents (SPEC §7.5 bis, étape B4), sur chaque version d'Android de la CI :
 * un vrai téléchargement par le moteur de l'application, dans le dossier d'attente, puis
 * copié par l'hôte JNI dans un document créé par un vrai `DocumentsProvider` (le
 * fournisseur d'essai de l'APK de débogage, [EssaiDocuments]) ; le document est relu par le
 * `ContentResolver` et comparé octet pour octet. Le fournisseur du système (carte SD) est
 * essayé sur un appareil (étape C).
 */
@RunWith(AndroidJUnit4::class)
class DocumentsTest {
    @get:Rule
    val screen: TestRule = StorageTest.onScreen()

    private val app get() = InstrumentationRegistry.getInstrumentation().targetContext.applicationContext as AuroApp

    /** Dossier `Musique` de l'arbre d'essai, propre à chaque test. */
    private lateinit var folder: File
    private lateinit var tree: Destination.Tree
    private val added = mutableListOf<String>()

    @Before
    fun prepare() {
        assertTrue("Android ${Build.VERSION.SDK_INT} : dossier d'attente absent", app.documents)
        val name = "Musique-${System.nanoTime()}"
        folder = File(app.filesDir, "essai-documents/${EssaiDocuments.ROOT}/$name")
        assertTrue(folder.mkdirs())
        val uri = DocumentsContract.buildTreeDocumentUri(EssaiDocuments.authority(app), "${EssaiDocuments.ROOT}/$name")
        tree = Destination.Tree(uri.toString(), "Essai › Musique")
        EssaiDocuments.refuseCreate = false
    }

    @After
    fun clean() {
        EssaiDocuments.refuseCreate = false
        if (added.isNotEmpty()) {
            val ids = JSONArray()
            added.forEach { ids.put(it) }
            call("task.remove", JSONObject().put("taskIds", ids).put("deleteFiles", true))
        }
        folder.deleteRecursively()
    }

    /** Appel au moteur depuis le fil du test ; les réponses arrivent sur le fil principal. */
    private fun call(method: String, params: JSONObject): JSONObject = reply(method, params).getOrThrow()

    /** Réponse du moteur, refus compris. */
    private fun reply(method: String, params: JSONObject): Result<JSONObject> {
        val done = CountDownLatch(1)
        var reply: Result<JSONObject>? = null
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            app.engine.call(method, params) { reply = it; done.countDown() }
        }
        if (!done.await(30, TimeUnit.SECONDS)) fail("$method : pas de réponse du moteur")
        return reply!!
    }

    /** Ajoute [url] vers l'arbre d'essai, comme un ajout de l'utilisateur ; rend la tâche. */
    private fun add(url: String, name: String): String {
        val answered = CountDownLatch(1)
        var refused: Throwable? = null
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            app.add(url, tree) { refused = it; answered.countDown() }
        }
        if (!answered.await(30, TimeUnit.SECONDS)) fail("ajout : pas de réponse")
        refused?.let { throw AssertionError("Android ${Build.VERSION.SDK_INT} : ajout refusé", it) }
        val list = call("task.list", JSONObject()).optJSONArray("items") ?: JSONArray()
        val id = (0 until list.length()).map { list.getJSONObject(it) }
            .firstOrNull { (it.optString("displayName") == name || it.optString("fileName") == name) && it.optString("taskId") !in added }
            ?.optString("taskId") ?: error("tâche ajoutée introuvable")
        added += id
        return id
    }

    /** Attend que la tâche [id] soit terminée ou en échec ; rend `task.get`. */
    private fun settle(id: String): JSONObject {
        var task = JSONObject()
        val deadline = System.currentTimeMillis() + 120_000
        while (System.currentTimeMillis() < deadline) {
            task = call("task.get", JSONObject().put("taskId", id))
            if (task.optString("state") in setOf("completed", "failed")) return task
            Thread.sleep(250)
        }
        fail("Android ${Build.VERSION.SDK_INT} : tâche ni terminée ni en échec (${task.optString("state")})")
        return task
    }

    private fun assertCopied(task: JSONObject, body: Content, expectedName: String) {
        val where = "Android ${Build.VERSION.SDK_INT}"
        assertEquals("$where : ${task.optString("errorCode")} ${task.optString("errorDetail")}", "completed", task.optString("state"))
        val export = task.getJSONObject("export")
        assertEquals("done", export.getString("state"))
        assertEquals("Essai › Musique", export.getString("label"))
        assertEquals(expectedName, export.getString("documentName"))
        val document = Uri.parse(export.getString("documentUri"))
        assertEquals(EssaiDocuments.authority(app), document.authority)
        // Relu comme le ferait une autre application, par le fournisseur.
        val resolver = app.contentResolver
        val difference = resolver.openInputStream(document)!!.use { body.firstDifference(it) }
        assertEquals("$where : premier octet différent", -1L, difference)
        assertEquals("$where : taille du document", body.size, File(folder, expectedName).length())
        // Le fichier d'attente est parti avec la fin de la copie.
        val staged = File(task.getString("destDir"), task.getString("fileName"))
        assertFalse("$where : fichier d'attente laissé", staged.exists())
        assertFalse("$where : .part laissé", File(staged.path + ".part").exists())
    }

    @Test
    fun unTelechargementSeCopieDansLeDocumentChoisi() {
        val body = Content(6L * 1024 * 1024 + 777, seed = Build.VERSION.SDK_INT)
        val name = "essai-document-${System.currentTimeMillis()}.bin"
        Server(body).use { server ->
            val url = "http://127.0.0.1:${server.port}/$name"
            val first = add(url, name)
            assertCopied(settle(first), body, name)

            // L'interface voit la destination et la fin de la copie.
            InstrumentationRegistry.getInstrumentation().runOnMainSync {
                val task = app.downloads.tasks[first]
                assertNotNull(task)
                assertEquals("Essai › Musique", task!!.exportLabel)
            }

            // Même nom une seconde fois : un autre document, jamais d'écrasement.
            val second = add("$url?encore", name)
            val stem = name.removeSuffix(".bin")
            assertCopied(settle(second), body, "$stem (1).bin")
            assertEquals("premier document intact", body.size, File(folder, name).length())

            // Retirer avec les fichiers efface le document (par l'hôte, sans attendre).
            call("task.remove", JSONObject().put("taskIds", JSONArray().put(second)).put("deleteFiles", true))
            added -= second
            val gone = System.currentTimeMillis() + 30_000
            while (File(folder, "$stem (1).bin").exists() && System.currentTimeMillis() < gone) Thread.sleep(100)
            assertFalse("document retiré effacé", File(folder, "$stem (1).bin").exists())
            assertTrue("l'autre document reste", File(folder, name).exists())
        }
    }

    @Test
    fun uneCopieRefuseeSeRelanceSansRetelecharger() {
        val body = Content(3L * 1024 * 1024 + 99, seed = Build.VERSION.SDK_INT + 1)
        val name = "essai-refus-${System.currentTimeMillis()}.bin"
        Server(body).use { server ->
            EssaiDocuments.refuseCreate = true
            val id = add("http://127.0.0.1:${server.port}/$name", name)
            val failed = settle(id)
            assertEquals("failed", failed.optString("state"))
            assertEquals("EXPORT_FAILED", failed.optString("errorCode"))
            // Le fichier reste dans le dossier d'attente, complet ; aucun document partiel.
            val staged = File(failed.getString("destDir"), failed.getString("fileName"))
            assertEquals("fichier d'attente gardé", body.size, staged.length())
            assertEquals("aucun document", 0, folder.listFiles()?.size ?: 0)
            // L'interface voit la raison de l'échec sans rechargement (essai du 2026-12-14).
            val reason = failed.optString("errorDetail")
            assertTrue("raison donnée par le moteur", reason.isNotEmpty())
            var shown: String? = null
            val seen = System.currentTimeMillis() + 10_000
            while (shown != reason && System.currentTimeMillis() < seen) {
                InstrumentationRegistry.getInstrumentation().runOnMainSync {
                    shown = app.downloads.tasks[id]?.errorDetail
                }
                if (shown != reason) Thread.sleep(100)
            }
            assertEquals("raison montrée dans les détails", reason, shown)

            // « Relancer » refait seulement la copie : plus aucune requête au serveur.
            EssaiDocuments.refuseCreate = false
            val requests = server.requests
            call("task.resume", JSONObject().put("taskIds", JSONArray().put(id)))
            assertCopied(settle(id), body, name)
            assertEquals("pas de nouveau téléchargement", requests, server.requests)
        }
    }

    /**
     * Contenu d'une archive copiée vers un document (SPEC §7.25, étape 5c) : le moteur ne lit
     * que les documents du stockage de l'appareil (`NativeEngine.openDocument`) ; le
     * fournisseur d'essai, comme Drive ou Nextcloud, en est un autre : refus
     * `ARCHIVE_UNSUPPORTED`, « document en ligne », sans rien retélécharger.
     */
    @Test
    fun lArchiveDUnDocumentEnLigneNEstPasLue() {
        val zip = essaiZip()
        val name = "essai-archive-${System.currentTimeMillis()}.zip"
        Server(Bytes(zip)).use { server ->
            val id = add("http://127.0.0.1:${server.port}/$name", name)
            val task = settle(id)
            assertEquals("${task.optString("errorCode")} ${task.optString("errorDetail")}", "completed", task.optString("state"))
            assertEquals("document copié", zip.size.toLong(), File(folder, name).length())
            val requests = server.requests
            val refused = reply("archive.list", JSONObject().put("taskId", id)).exceptionOrNull()
            val error = refused as? org.aurodownloader.engine.EngineError
            assertNotNull("Android ${Build.VERSION.SDK_INT} : lu alors que le fournisseur est en ligne", error)
            assertEquals("ARCHIVE_UNSUPPORTED", error!!.code)
            assertTrue(error.message ?: "", error.message?.contains("document en ligne") == true)
            // Ni extraite (SPEC §7.28, lot 5) : même refus, rien d'écrit dans l'arbre.
            val extract = reply("extract.start", JSONObject().put("taskId", id)).exceptionOrNull() as? org.aurodownloader.engine.EngineError
            assertNotNull("Android ${Build.VERSION.SDK_INT} : extraction acceptée", extract)
            assertEquals("ARCHIVE_UNSUPPORTED", extract!!.code)
            assertEquals("rien d'écrit dans l'arbre", listOf(name), folder.list()?.toList())
            assertEquals("rien de retéléchargé", requests, server.requests)
        }
    }

    /**
     * Méthodes de l'hôte pour l'extraction vers un document (SPEC §7.28, lot 5), appelées par
     * le moteur à travers JNI : un dossier caché créé dans l'arbre, un document créé dedans,
     * l'enfant retrouvé par son nom, le dossier renommé (un nom pris refusé), puis effacé avec
     * son contenu, par un vrai `DocumentsProvider`.
     */
    @Test
    fun lHoteCreeTrouveRenommeEtEffaceUnDossier() {
        fun parts(reply: String) = reply.split('\n')
        val made = parts(NativeEngine.createDirectory(tree.uri, ".auro-extract-essai"))
        assertEquals(made.toString(), "ok", made[0])
        assertEquals(".auro-extract-essai", made[2])
        val hidden = made[1]
        assertTrue("dossier créé", File(folder, ".auro-extract-essai").isDirectory)

        val doc = parts(NativeEngine.createDocument(hidden, "lisez-moi.txt"))
        assertEquals(doc.toString(), "ok", doc[0])
        android.os.ParcelFileDescriptor.adoptFd(doc[1].toInt()).use { fd ->
            java.io.FileOutputStream(fd.fileDescriptor).write("Bonjour".toByteArray())
        }
        assertEquals("Bonjour", File(folder, ".auro-extract-essai/lisez-moi.txt").readText())

        assertEquals("enfant retrouvé", "ok\n$hidden", NativeEngine.findDocument(tree.uri, ".auro-extract-essai"))
        assertEquals("enfant absent", "", NativeEngine.findDocument(tree.uri, "photos"))

        assertTrue(File(folder, "pris").mkdir())
        assertFalse("nom pris refusé", NativeEngine.renameDocument(hidden, "pris").startsWith("ok"))
        val renamed = parts(NativeEngine.renameDocument(hidden, "photos"))
        assertEquals(renamed.toString(), "ok", renamed[0])
        assertEquals("photos", renamed[2])
        assertEquals("Bonjour", File(folder, "photos/lisez-moi.txt").readText())
        assertFalse("ancien nom parti", File(folder, ".auro-extract-essai").exists())
        assertEquals("nouveau nom retrouvé", "ok\n${renamed[1]}", NativeEngine.findDocument(tree.uri, "photos"))

        assertEquals("dossier effacé", "", NativeEngine.deleteDocument(renamed[1]))
        assertFalse("contenu effacé avec le dossier", File(folder, "photos").exists())
    }
}
