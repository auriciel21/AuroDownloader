package org.aurodownloader

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.aurodownloader.engine.DEFAULT_EXCLUDE
import org.aurodownloader.engine.Project
import org.aurodownloader.engine.ProjectForm
import org.aurodownloader.engine.ProjectParams
import org.aurodownloader.engine.folderName
import org.aurodownloader.engine.projectParams
import org.aurodownloader.engine.typesOf
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * Projets sous Android (phase 10, étape 2, lot 4, SPEC §4.4) : champs refusés, nouveau projet
 * rangé dans un sous-dossier à son nom, et projet modifié qui garde ce que l'éditeur ne montre
 * pas (expression, tailles, pages, dossier), avec le vrai moteur de l'application.
 */
@RunWith(AndroidJUnit4::class)
class ProjectsTest {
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

    private fun saved(id: String): Project {
        val items = call("project.list", JSONObject()).getJSONArray("items")
        for (i in 0 until items.length()) {
            if (items.getJSONObject(i).optString("projectId") == id) return Project(items.getJSONObject(i))
        }
        fail("projet $id absent")
        throw IllegalStateException()
    }

    private fun ready(result: ProjectParams): JSONObject = (result as? ProjectParams.Ready)?.params
        ?: throw AssertionError("refusé : $result")

    @Test
    fun lesChampsFauxSontRefuses() {
        val good = ProjectForm.blank(feed = false).copy(name = "Docs", url = "https://exemple.org/docs/")
        assertTrue(projectParams(good, null, null) is ProjectParams.Ready)
        val refusals = mapOf(
            good.copy(name = "  ") to "name",
            good.copy(name = "x".repeat(101)) to "name",
            good.copy(url = "ftp://exemple.org/") to "url",
            good.copy(url = "pas une adresse") to "url",
            good.copy(mode = "time", time = "24:00") to "time",
            good.copy(mode = "every", every = "14", hours = false) to "every",
            good.copy(mode = "every", every = "169", hours = true) to "every",
            good.copy(feed = true, first = "101") to "first",
        )
        for ((form, field) in refusals) assertEquals(form.toString(), ProjectParams.Refused(field), projectParams(form, null, null))
        // Types complets reconnus, extensions qui restent gardées à part.
        val (types, rest) = typesOf(listOf("mp3", "pdf") + "aac aif aiff alac ape flac m4a mid mp3 mpa oga opus ra wav wma".split(" "))
        assertEquals(setOf("music"), types)
        assertEquals(listOf("pdf"), rest)
        assertEquals("a_b_ c", folderName(" a/b: c. "))
        assertEquals("_", folderName(".."))
    }

    @Test
    fun unProjetModifieGardeCeQueLEditeurNeMontrePas() {
        val base = File(app.cacheDir, "projets-essai").apply { deleteRecursively(); mkdirs() }
        var id: String? = null
        try {
            // Nouveau : sous-dossier à son nom nettoyé, exclusions par défaut, à la main.
            val form = ProjectForm.blank(feed = false).copy(
                name = "Essai: docs", url = "https://exemple.invalid/docs/", types = setOf("documents"), extra = ".ISO",
                depth = 2, newOnly = true,
            )
            id = call("project.set", ready(projectParams(form, null, base.path))).getString("projectId")
            val created = saved(id)
            assertEquals(File(base, "Essai_ docs").path, created.destDir)
            assertTrue(File(base, "Essai_ docs").isDirectory)
            assertEquals(2, created.depth)
            assertTrue(created.newOnly)
            assertEquals(DEFAULT_EXCLUDE, created.raw.optString("exclude"))
            assertEquals(null, created.schedule)
            assertTrue("iso" in created.extensions && "pdf" in created.extensions)

            // Ce que l'éditeur ne montre pas, écrit à côté (bureau, import) : expression, tailles, pages.
            val outside = JSONObject(created.raw.toString()).apply {
                remove("nextRunAt"); remove("taskId"); remove("lastRunAt"); remove("lastSkippedAt"); remove("publicOnly")
                remove("feed"); remove("paused"); remove("firstItems"); remove("feedMode"); remove("video")
                put("maxPages", 37)
                put("filters", getJSONObject("filters").put("regex", "rapport").put("minSize", 1024))
            }
            call("project.set", outside)
            val before = saved(id)
            assertEquals(37, before.raw.optInt("maxPages"))

            // Modifié par l'éditeur : nom, programme, types ; le reste ne bouge pas.
            val edit = ProjectForm.of(before).copy(name = "Docs du soir", mode = "time", time = "21:15", days = setOf(1, 3), types = emptySet(), extra = "epub")
            assertEquals("documents gardés comme un type", setOf("documents"), ProjectForm.of(before).types)
            call("project.set", ready(projectParams(edit, before, base.path)))
            val after = saved(id)
            assertEquals("Docs du soir", after.name)
            assertEquals(File(base, "Essai_ docs").path, after.destDir)
            assertEquals(37, after.raw.optInt("maxPages"))
            assertEquals("rapport", after.raw.getJSONObject("filters").optString("regex"))
            assertEquals(1024L, after.raw.getJSONObject("filters").optLong("minSize"))
            assertEquals(listOf("epub"), after.extensions)
            assertEquals("21:15", after.schedule?.time)
            assertEquals(listOf(1, 3), after.schedule?.days)
            assertFalse("aucun sous-dossier de plus", File(base, "Essai_ docs/Docs du soir").exists())

            // Flux : premiers éléments ; à intervalle.
            val feed = ProjectForm.blank(feed = true).copy(name = "Balado", url = "https://flux.invalid/rss", first = "0")
            val feedId = call("project.set", ready(projectParams(feed, null, base.path))).getString("projectId")
            val created2 = saved(feedId)
            assertTrue(created2.isFeed)
            assertEquals(0, created2.firstItems)
            assertEquals(60, created2.schedule?.every)
            call("project.delete", JSONObject().put("projectId", feedId))
        } finally {
            id?.let { call("project.delete", JSONObject().put("projectId", it)) }
            base.deleteRecursively()
        }
    }
}
