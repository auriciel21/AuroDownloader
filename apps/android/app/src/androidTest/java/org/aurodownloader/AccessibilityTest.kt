package org.aurodownloader

import android.accessibilityservice.AccessibilityServiceInfo
import android.content.Intent
import android.graphics.Rect
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityWindowInfo
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasClickAction
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.junit4.accessibility.enableAccessibilityChecks
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.tryPerformAccessibilityChecks
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.aurodownloader.engine.HistoryEntry
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TestRule
import org.junit.runner.RunWith

/**
 * Accessibilité de l'application (étape 7c, SPEC 9.1, WCAG 2.2 AA) : chaque écran passe les
 * contrôles de l'Accessibility Test Framework de Google (taille des cibles, contrastes,
 * noms lus par TalkBack…), à chaque action et à la demande. L'application tourne pour de
 * vrai (moteur compris) : à lancer sur un appareil dont les données sont à effacer ensuite.
 */
@RunWith(AndroidJUnit4::class)
class AccessibilityTest {
    // La demande d'une permission (notifications, écriture sous Android 8 à 10) ouvrirait
    // une fenêtre du système par-dessus l'écran.
    @get:Rule(order = 0)
    val permissions: TestRule = StorageTest.permissions()

    @get:Rule(order = 1)
    val rule = createAndroidComposeRule<MainActivity>()

    private fun text(id: Int) = rule.activity.getString(id)

    private fun root(): SemanticsNodeInteraction = rule.onRoot()

    /**
     * Ce que lit TalkBack : l'arbre d'accessibilité d'Android, pas l'arbre sémantique de
     * Compose (essai TalkBack du 2026-11-18 : « Ajouter » sans nom, « Réglages » lu sur son
     * icône qui ne réagit pas, alors que Compose et l'ATF les voyaient nommés). Tout élément
     * cliquable porte son nom, ou le tient de textes à l'intérieur, jamais d'une icône seule.
     */
    private fun assertButtonsNamed(where: String) {
        rule.waitForIdle()
        val automation = InstrumentationRegistry.getInstrumentation().uiAutomation
        // Android 8.0 et 10 (CI, 2026-12-12) : après la fermeture de la boîte d'ajout, qui a sa
        // propre fenêtre, la « fenêtre active » restait vide pendant plus de 10 s ; la fenêtre
        // de l'application est alors prise dans la liste des fenêtres (la plus haute, celle
        // qui a le focus d'abord).
        automation.serviceInfo = automation.serviceInfo.apply {
            flags = flags or AccessibilityServiceInfo.FLAG_RETRIEVE_INTERACTIVE_WINDOWS
        }
        var root: AccessibilityNodeInfo? = null
        for (attempt in 0 until 50) {
            root = automation.rootInActiveWindow ?: automation.windows
                .filter { it.type == AccessibilityWindowInfo.TYPE_APPLICATION }
                .let { windows -> windows.firstOrNull { it.isFocused } ?: windows.firstOrNull() }
                ?.root
            if (root != null) break
            Thread.sleep(100)
        }
        val faults = mutableListOf<String>()
        fun bounds(node: AccessibilityNodeInfo) = Rect().also { node.getBoundsInScreen(it) }
        // `view` : partie visible de la zone qui défile autour du nœud, s'il y en a une.
        fun walk(node: AccessibilityNodeInfo?, view: Rect?, visit: (AccessibilityNodeInfo, Rect?) -> Unit) {
            node ?: return
            visit(node, view)
            val inner = if (node.isScrollable) bounds(node) else view
            for (i in 0 until node.childCount) walk(node.getChild(i), inner, visit)
        }
        fun named(node: AccessibilityNodeInfo) = !node.text.isNullOrBlank() || !node.contentDescription.isNullOrBlank()
        walk(root ?: error("$where : aucune fenêtre active"), null) { node, view ->
            if (!node.isClickable || named(node)) return@walk
            val bounds = bounds(node)
            // Coupé par le bord de la zone qui défile : ses textes hors de l'écran ne sont pas
            // publiés par Android ; il est jugé dans une autre vue, une fois à l'écran.
            if (view != null && (bounds.top <= view.top || bounds.bottom >= view.bottom)) return@walk
            val inside = mutableListOf<AccessibilityNodeInfo>()
            for (i in 0 until node.childCount) walk(node.getChild(i), null) { child, _ -> inside += child }
            val texts = inside.filter { !it.text.isNullOrBlank() }
            val icons = inside.filter { !it.isClickable && it.text.isNullOrBlank() && !it.contentDescription.isNullOrBlank() }
            when {
                icons.isNotEmpty() -> faults += "$where : « ${icons.first().contentDescription} » est le nom d'une icône, pas de l'élément cliquable $bounds"
                texts.isEmpty() -> faults += "$where : élément cliquable sans nom $bounds"
            }
        }
        assertTrue(faults.joinToString("\n"), faults.isEmpty())
    }

    /**
     * Retire les tâches d'essai de ce nom, fichiers compris : même après l'échec d'un test. Le
     * moteur ne retire qu'une tâche terminée, en échec ou annulée (SPEC §5.5) : une tâche encore
     * en cours (attente d'un nouvel essai comprise) est d'abord annulée, comme par « Annuler ».
     * Attend qu'elles aient quitté la liste ; un refus du moteur fait échouer le test.
     */
    private fun removeTasks(app: AuroApp, name: String) {
        val refused = CopyOnWriteArrayList<String>()
        fun note(id: String): (Throwable?) -> Unit = { error -> if (error != null) refused += "$id : ${error.message}" }
        fun ours() = app.downloads.list().filter { it.name == name || it.fileName == name }
        rule.runOnUiThread {
            for (task in ours().filter { !it.canRemove }) {
                app.act("task.cancel", task.id, JSONObject().put("deleteFiles", true), note(task.id))
            }
        }
        rule.waitUntil(20_000) { refused.isNotEmpty() || ours().all { it.canRemove } }
        var ids = emptySet<String>()
        rule.runOnUiThread {
            ids = ours().map { it.id }.toSet()
            for (id in ids) app.act("task.remove", id, JSONObject().put("deleteFiles", true), note(id))
        }
        rule.waitUntil(20_000) { refused.isNotEmpty() || app.downloads.list().none { it.id in ids } }
        assertTrue("tâches d'essai non retirées : $refused", refused.isEmpty())
    }

    @Before
    fun checks() {
        rule.enableAccessibilityChecks()
    }

    @Test
    fun listeAjoutEtReglages() {
        root().tryPerformAccessibilityChecks()
        assertButtonsNamed("liste")

        // Le bouton tient son nom du texte qu'il contient (arbre fusionné, comme TalkBack).
        rule.onNode(hasText(text(R.string.add)) and hasClickAction()).performClick()
        rule.onNode(isDialog()).tryPerformAccessibilityChecks()
        assertButtonsNamed("boîte d'ajout")
        rule.onNodeWithText(text(R.string.cancel)).performClick()

        rule.onNodeWithContentDescription(text(R.string.settings)).performClick()
        checkWholeScreen("réglages")
        rule.onNodeWithContentDescription(text(R.string.back)).performClick()
        root().tryPerformAccessibilityChecks()
    }

    /**
     * Tout un écran qui défile, jusqu'en bas : les contrôles ne voient que ce qui est à
     * l'écran, et une ligne coupée par un bord n'est jugée que dans une autre vue. Des pas
     * de 400 px, plus courts que la partie visible, montrent chaque ligne entière au moins
     * une fois.
     */
    private fun checkWholeScreen(where: String) {
        rule.waitForIdle()
        // Un écran court ne défile pas : un seul contrôle.
        // Le défilement de l'écran, pas celui d'une rangée de puces (de côté).
        val vertical = hasScrollAction() and SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange)
        if (rule.onAllNodes(vertical).fetchSemanticsNodes().isEmpty()) {
            root().tryPerformAccessibilityChecks()
            assertButtonsNamed(where)
            return
        }
        val scroller = rule.onNode(vertical)
        var view = 1
        while (true) {
            root().tryPerformAccessibilityChecks()
            assertButtonsNamed("$where, vue $view")
            val range = scroller.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange]
            if (range.value() >= range.maxValue()) break
            assertTrue("$where : défilement sans fin", view < 30)
            scroller.performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 400f) }
            rule.waitForIdle()
            view += 1
        }
    }

    @Test
    fun ligneEtDetailsDUneTache() {
        val app = rule.activity.application as AuroApp
        // Rien n'écoute sur ce port : la tâche échoue vite, ou attend un réseau utilisable.
        // Nom neuf à chaque passage : sur un appareil qui garde ses données (essais réels),
        // la tâche d'un passage précédent reste dans la liste.
        val name = "essai-accessibilite-${System.currentTimeMillis()}.iso"
        try {
            rule.runOnUiThread { app.add("http://127.0.0.1:9/$name") }
            rule.waitUntil(20_000) {
                rule.onAllNodes(hasText(name, substring = true)).fetchSemanticsNodes().isNotEmpty()
            }
            root().tryPerformAccessibilityChecks()
            assertButtonsNamed("liste avec une tâche")

            rule.onNodeWithText(name).performClick()
            rule.waitForIdle()
            root().tryPerformAccessibilityChecks()
            assertButtonsNamed("détails")
            rule.onNodeWithContentDescription(text(R.string.back)).performClick()
        } finally {
            removeTasks(app, name)
        }
    }

    /** Attend l'écran « Contenu de l'archive » lu (résumé « Archive ZIP, … »), puis le contrôle. */
    private fun assertArchiveRead(where: String) {
        val format = text(R.string.archive_format).replace("%1\$s", "ZIP")
        rule.waitUntil(30_000) {
            rule.onAllNodes(hasText(format, substring = true)).fetchSemanticsNodes().isNotEmpty()
        }
        rule.onNode(hasText("outil.exe")).assertExists()
        rule.onNode(hasText(text(R.string.archive_mark_executable))).assertExists()
        root().tryPerformAccessibilityChecks()
        assertButtonsNamed(where)
    }

    /** Contenu d'une archive (SPEC §7.25, étape 5c) : avant le téléchargement, depuis la boîte
     * d'ajout, qui revient avec son adresse ; puis depuis les détails de la tâche terminée. */
    @Test
    fun contenuDUneArchive() {
        val app = rule.activity.application as AuroApp
        Server(Bytes(essaiZip())).use { server ->
            val name = "essai-archive-${System.currentTimeMillis()}.zip"
            try {
                val url = "http://127.0.0.1:${server.port}/$name"
                rule.onNode(hasText(text(R.string.add)) and hasClickAction()).performClick()
                rule.onNode(hasSetTextAction()).performTextInput(url)
                rule.onNode(hasText(text(R.string.archive_view)) and hasClickAction()).performClick()
                assertArchiveRead("contenu d'une archive, avant le téléchargement")
                rule.onNodeWithContentDescription(text(R.string.back)).performClick()
                rule.onNode(isDialog()).assertExists()
                rule.onNode(hasText(url)).assertExists()
                rule.onNodeWithText(text(R.string.cancel)).performClick()

                rule.runOnUiThread { app.add(url) }
                val done = hasText(name, substring = true) and hasText(text(R.string.state_completed), substring = true)
                rule.waitUntil(60_000) { rule.onAllNodes(done).fetchSemanticsNodes().isNotEmpty() }
                rule.onNode(done).performClick()
                rule.onNode(hasText(text(R.string.archive_view)) and hasClickAction()).performScrollTo().performClick()
                assertArchiveRead("contenu d'une archive, après le téléchargement")
                rule.onNodeWithContentDescription(text(R.string.back)).performClick()
                rule.onNode(hasText(text(R.string.details))).assertExists()
            } finally {
                removeTasks(app, name)
            }
        }
    }

    /**
     * Extraction d'une archive (SPEC §7.28, lot 5) : « Extraire… » des détails d'une tâche
     * terminée, l'écran « Extraire l'archive » (alertes, case « Supprimer l'archive
     * ensuite »), puis la fin annoncée, les fichiers écrits à côté de l'archive, et « Dernière
     * extraction » dans les détails. L'archive n'est pas supprimée (case laissée décochée).
     */
    @Test
    fun extraireUneArchive() {
        val app = rule.activity.application as AuroApp
        Server(Bytes(essaiZip())).use { server ->
            val stem = "essai-extraire-${System.currentTimeMillis()}"
            val name = "$stem.zip"
            var dir: java.io.File? = null
            try {
                rule.runOnUiThread { app.add("http://127.0.0.1:${server.port}/$name") }
                val done = hasText(name, substring = true) and hasText(text(R.string.state_completed), substring = true)
                rule.waitUntil(60_000) { rule.onAllNodes(done).fetchSemanticsNodes().isNotEmpty() }
                rule.runOnUiThread { dir = app.downloads.list().first { it.fileName == name }.destDir.let { java.io.File(it) } }
                rule.onNode(done).performClick()
                rule.onNode(hasText(text(R.string.extract_open)) and hasClickAction()).performScrollTo().performClick()

                val go = hasText(text(R.string.extract_go)) and hasClickAction()
                rule.waitUntil(30_000) { rule.onAllNodes(go).fetchSemanticsNodes().isNotEmpty() }
                rule.onNode(hasText(text(R.string.archive_alerts))).assertExists()
                rule.onNode(hasText(text(R.string.extract_delete))).assertExists()
                root().tryPerformAccessibilityChecks()
                assertButtonsNamed("extraire l'archive, avant")

                rule.onNode(go).performScrollTo().performClick()
                val finished = text(R.string.extract_finished).substringBefore("%1\$s")
                rule.waitUntil(60_000) { rule.onAllNodes(hasText(finished, substring = true)).fetchSemanticsNodes().isNotEmpty() }
                root().tryPerformAccessibilityChecks()
                assertButtonsNamed("extraire l'archive, après")
                val out = java.io.File(dir, stem)
                assertTrue("fichier extrait à côté de l'archive", java.io.File(out, "doc/lisez-moi.txt").readText() == "Bonjour")
                assertTrue("archive gardée", java.io.File(dir, name).isFile)

                rule.onNodeWithContentDescription(text(R.string.back)).performClick()
                rule.onNode(hasText(text(R.string.details))).assertExists()
                rule.onNode(hasText(text(R.string.extract_last))).performScrollTo().assertExists()
            } finally {
                dir?.let { java.io.File(it, stem).deleteRecursively() }
                removeTasks(app, name)
            }
        }
    }

    /**
     * Coffre des secrets mis de côté (SPEC §4.4) : l'avis « Mots de passe à saisir de nouveau »
     * est une boîte au bouton nommé, et ne revient plus une fois lu.
     */
    @Test
    fun avisDuCoffreMisDeCote() {
        val app = rule.activity.application as AuroApp
        rule.runOnUiThread { app.vaultNotice.value = true }
        rule.onNode(isDialog()).assertExists()
        rule.onNodeWithText(text(R.string.vault_reset_title)).assertExists()
        rule.onNode(isDialog()).tryPerformAccessibilityChecks()
        assertButtonsNamed("avis du coffre")
        rule.onNodeWithText(rule.activity.getString(android.R.string.ok)).performClick()
        rule.waitForIdle()
        rule.onNode(isDialog()).assertDoesNotExist()
        assertFalse(app.vaultNotice.value)
    }

    /**
     * Clé du coffre non rendue par le Keystore (SPEC §4.4, audit de la phase 10, Q2) : les
     * Réglages le disent, et « Repartir d'un coffre vide… » demande confirmation. Jamais
     * confirmé ici : ce serait le vrai coffre de l'application.
     */
    @Test
    fun motsDePasseIndisponibles() {
        val app = rule.activity.application as AuroApp
        val before = app.vaultUnavailable.value
        rule.runOnUiThread { app.vaultUnavailable.value = true }
        try {
            rule.onNodeWithContentDescription(text(R.string.settings)).performClick()
            rule.onNodeWithText(text(R.string.vault_unavailable_title)).performScrollTo().assertExists()
            checkWholeScreen("mots de passe indisponibles")
            rule.onNode(hasText(text(R.string.vault_start_empty)) and hasClickAction()).performScrollTo().performClick()
            rule.onNode(isDialog()).tryPerformAccessibilityChecks()
            assertButtonsNamed("repartir d'un coffre vide")
            rule.onNodeWithText(text(R.string.cancel)).performClick()
            rule.waitForIdle()
            rule.onNode(isDialog()).assertDoesNotExist()
        } finally {
            rule.runOnUiThread { app.vaultUnavailable.value = before }
        }
    }

    /**
     * Déjà téléchargé (phase 10, étape 1, SPEC §7.23) : la même adresse écrite dans la boîte
     * « Ajouter » pose la question « Télécharger quand même ? » au lieu de l'ajouter ;
     * « Annuler » n'ajoute rien.
     */
    @Test
    fun dejaTelecharge() {
        val app = rule.activity.application as AuroApp
        Server(Bytes(ByteArray(2048) { (it * 7).toByte() })).use { server ->
            val name = "essai-deja-${System.currentTimeMillis()}.bin"
            try {
                val url = "http://127.0.0.1:${server.port}/$name"
                rule.runOnUiThread { app.add(url) }
                val done = hasText(name, substring = true) and hasText(text(R.string.state_completed), substring = true)
                rule.waitUntil(60_000) { rule.onAllNodes(done).fetchSemanticsNodes().isNotEmpty() }

                rule.onNode(hasText(text(R.string.add)) and hasClickAction()).performClick()
                rule.onNode(hasSetTextAction()).performTextInput(url)
                rule.onNode(hasText(text(R.string.add)) and hasClickAction() and hasAnyAncestor(isDialog())).performClick()
                val title = hasText(text(R.string.already_title))
                rule.waitUntil(20_000) { rule.onAllNodes(title).fetchSemanticsNodes().isNotEmpty() }
                rule.onNode(hasText(name, substring = true) and hasAnyAncestor(isDialog())).assertExists()
                rule.onNode(isDialog()).tryPerformAccessibilityChecks()
                assertButtonsNamed("déjà téléchargé")
                rule.onNodeWithText(text(R.string.cancel)).performClick()
                rule.waitUntil(10_000) { rule.onAllNodes(title).fetchSemanticsNodes().isEmpty() }
                rule.runOnUiThread {
                    val same = app.downloads.list().filter { it.fileName == name }
                    assertTrue("une seule tâche : ${same.size}", same.size == 1)
                }
            } finally {
                removeTasks(app, name)
            }
        }
    }

    /**
     * Comptes et réglages (phase 10, étape 2, SPEC §4.4) : identifiants de sites et leur boîte,
     * clés SSH, notifications et la boîte d'une destination, export et import des réglages avec
     * l'aperçu d'un fichier (l'export de l'appareil lui-même).
     */
    @Test
    fun comptesNotificationsEtReglages() {
        val app = rule.activity.application as AuroApp
        val site = "essai-${System.currentTimeMillis()}.example"
        var loginId: String? = null
        rule.runOnUiThread {
            val params = JSONObject().put("site", site).put("username", "moi").put("password", "s3cr3t")
            app.accounts.setLogin(params) { reply -> loginId = reply.getOrThrow().id }
        }
        rule.waitUntil(20_000) { loginId != null }
        try {
            rule.onNodeWithContentDescription(text(R.string.settings)).performClick()
            val section = { title: Int ->
                rule.onNode(hasText(text(title)) and hasClickAction()).performScrollTo().performClick()
                rule.waitForIdle()
            }

            section(R.string.logins_title)
            rule.waitUntil(20_000) { rule.onAllNodes(hasText(site)).fetchSemanticsNodes().isNotEmpty() }
            rule.onNode(hasText(site) and hasText(text(R.string.login_password_saved), substring = true)).assertExists()
            checkWholeScreen("identifiants de sites")
            rule.onNode(hasText(site) and hasClickAction()).performScrollTo().performClick()
            rule.onNode(isDialog()).tryPerformAccessibilityChecks()
            assertButtonsNamed("identifiants d'un site")
            rule.onNodeWithText(text(R.string.cancel)).performClick()
            rule.onNode(hasText(text(R.string.login_add)) and hasClickAction()).performClick()
            rule.onNode(isDialog()).tryPerformAccessibilityChecks()
            assertButtonsNamed("nouveaux identifiants")
            rule.onNodeWithText(text(R.string.cancel)).performClick()
            rule.onNodeWithContentDescription(text(R.string.back)).performClick()

            section(R.string.host_keys_title)
            checkWholeScreen("clés SSH enregistrées")
            rule.onNodeWithContentDescription(text(R.string.back)).performClick()

            section(R.string.notify_title)
            checkWholeScreen("notifications")
            rule.onNode(hasText(text(R.string.notify_add)) and hasClickAction()).performClick()
            rule.onNode(isDialog()).tryPerformAccessibilityChecks()
            assertButtonsNamed("destination des notifications")
            rule.onNodeWithText(text(R.string.cancel)).performClick()
            rule.onNodeWithContentDescription(text(R.string.back)).performClick()

            rule.runOnUiThread {
                app.accounts.export { reply ->
                    app.importing.value = AuroApp.ImportFile("essai.json", reply.getOrThrow())
                }
            }
            rule.waitUntil(20_000) { app.importing.value != null }
            section(R.string.settings_file_title)
            val preview = hasText(text(R.string.import_will_change))
            rule.waitUntil(20_000) { rule.onAllNodes(preview).fetchSemanticsNodes().isNotEmpty() }
            checkWholeScreen("export et import des réglages")
            rule.onNodeWithContentDescription(text(R.string.back)).performClick()
            rule.onNodeWithContentDescription(text(R.string.back)).performClick()
        } finally {
            rule.runOnUiThread {
                app.importing.value = null
                app.accounts.deleteLogin(loginId!!) {}
            }
        }
    }

    /**
     * Détails d'un téléchargement fini (phase 11, étape 3, SPEC §4.4) : tags et note enregistrés
     * et relus, VirusTotal sans clé (rien n'est envoyé), et l'écran de la clé.
     */
    @Test
    fun tagsEtVirusTotalDansLesDetails() {
        val app = rule.activity.application as AuroApp
        // Une clé posée par quelqu'un d'autre ferait partir une vraie requête.
        var hasKey: Boolean? = null
        rule.runOnUiThread { app.accounts.hasVirusTotalKey { hasKey = it.getOrThrow() } }
        rule.waitUntil(20_000) { hasKey != null }
        assumeTrue("clé VirusTotal présente", hasKey == false)
        Server(Bytes(ByteArray(4096) { (it * 7).toByte() })).use { server ->
            val name = "essai-details-${System.currentTimeMillis()}.bin"
            try {
                rule.runOnUiThread { app.add("http://127.0.0.1:${server.port}/$name") }
                val done = hasText(name, substring = true) and hasText(text(R.string.state_completed), substring = true)
                rule.waitUntil(60_000) { rule.onAllNodes(done).fetchSemanticsNodes().isNotEmpty() }
                rule.onNode(done).performClick()

                val edit = hasText(text(R.string.tags_note)) and hasClickAction()
                rule.waitUntil(20_000) { rule.onAllNodes(edit).fetchSemanticsNodes().isNotEmpty() }
                checkWholeScreen("détails d'un téléchargement fini")
                rule.onNode(edit).performScrollTo().performClick()
                rule.onNode(hasText(text(R.string.tags_field)) and hasSetTextAction()).performTextInput("détails, essai")
                rule.onNode(isDialog()).tryPerformAccessibilityChecks()
                rule.onNodeWithText(text(R.string.save)).performClick()
                rule.waitUntil(20_000) { rule.onAllNodes(hasText("détails, essai", substring = true)).fetchSemanticsNodes().isNotEmpty() }

                rule.onNode(hasText(text(R.string.vt_search)) and hasClickAction()).performScrollTo().performClick()
                rule.waitUntil(20_000) { rule.onAllNodes(hasText(text(R.string.vt_no_key))).fetchSemanticsNodes().isNotEmpty() }
                rule.onNode(isDialog()).tryPerformAccessibilityChecks()
                assertButtonsNamed("VirusTotal")
                rule.onNodeWithText(text(R.string.close)).performClick()
                rule.onNodeWithContentDescription(text(R.string.back)).performClick()

                // Le message d'enregistrement couvre un moment le bas de l'écran.
                rule.waitUntil(20_000) { rule.onAllNodes(hasText(text(R.string.tags_saved))).fetchSemanticsNodes().isEmpty() }
                rule.onNodeWithContentDescription(text(R.string.settings)).performClick()
                rule.onNode(hasText(text(R.string.vt_key_title)) and hasClickAction()).performScrollTo().performClick()
                rule.waitUntil(20_000) { rule.onAllNodes(hasText(text(R.string.vt_key_unset))).fetchSemanticsNodes().isNotEmpty() }
                rule.onNode(hasText(text(R.string.save)) and hasClickAction()).performScrollTo().performClick()
                rule.onNodeWithText(text(R.string.vt_key_empty)).assertExists()
                checkWholeScreen("clé VirusTotal")
                rule.onNode(hasSetTextAction()).performTextInput("cle-d-essai")
                rule.onNode(hasText(text(R.string.save)) and hasClickAction()).performScrollTo().performClick()
                val remove = hasText(text(R.string.vt_key_remove)) and hasClickAction()
                rule.waitUntil(20_000) { rule.onAllNodes(remove).fetchSemanticsNodes().isNotEmpty() }
                rule.onNode(remove).performScrollTo().performClick()
                rule.waitUntil(20_000) { rule.onAllNodes(hasText(text(R.string.vt_key_unset))).fetchSemanticsNodes().isNotEmpty() }
                rule.onNodeWithContentDescription(text(R.string.back)).performClick()
                rule.onNodeWithContentDescription(text(R.string.back)).performClick()
            } finally {
                rule.runOnUiThread { app.accounts.setVirusTotalKey(null) {} }
                removeTasks(app, name)
            }
        }
    }

    /**
     * Metalink (phase 11, étape 3, lot 2, SPEC §4.4) : la liste de ses fichiers, un fichier
     * écarté, l'ajout ; puis le même, dont le fichier est marqué « déjà téléchargé » et décoché.
     */
    @Test
    fun fichiersDUnMetalink() {
        val app = rule.activity.application as AuroApp
        val stamp = System.currentTimeMillis()
        val name = "essai-metalink-$stamp.bin"
        val other = "essai-autre-$stamp.bin"
        Server(Bytes(ByteArray(4096) { (it * 5).toByte() })).use { files ->
            val xml = "<?xml version=\"1.0\"?><metalink xmlns=\"urn:ietf:params:xml:ns:metalink\">" +
                listOf(name, other).joinToString("") { "<file name=\"$it\"><size>4096</size><url>http://127.0.0.1:${files.port}/$it</url></file>" } +
                "<file name=\"sans-adresse.bin\"><size>1</size></file></metalink>"
            Server(Bytes(xml.toByteArray())).use { site ->
                val url = "http://127.0.0.1:${site.port}/lot-$stamp.meta4"
                fun row(file: String) = hasText(file, substring = true) and SemanticsMatcher.keyIsDefined(SemanticsProperties.ToggleableState)
                val add = hasText(text(R.string.add)) and hasClickAction() and hasAnyAncestor(isDialog())
                try {
                    rule.runOnUiThread { app.addChecked(url) }
                    rule.waitUntil(30_000) { rule.onAllNodes(row(name)).fetchSemanticsNodes().isNotEmpty() }
                    rule.onNode(hasText("sans-adresse.bin", substring = true)).assertExists()
                    rule.onNode(isDialog()).tryPerformAccessibilityChecks()
                    assertButtonsNamed("Metalink")
                    rule.onNode(row(name)).assertIsOn()
                    rule.onNode(row(other)).performClick()
                    rule.onNode(add).performClick()
                    val done = hasText(name, substring = true) and hasText(text(R.string.state_completed), substring = true)
                    rule.waitUntil(60_000) { rule.onAllNodes(done).fetchSemanticsNodes().isNotEmpty() }
                    assertTrue("le fichier décoché a été ajouté", app.downloads.list().none { it.name == other || it.fileName == other })

                    rule.runOnUiThread { app.addChecked(url) }
                    rule.waitUntil(30_000) { rule.onAllNodes(row(other)).fetchSemanticsNodes().isNotEmpty() }
                    rule.onNode(row(name)).assertIsOff()
                    rule.onNode(row(other)).assertIsOn().performClick()
                    rule.onNode(add).performClick()
                    rule.onNodeWithText(text(R.string.metalink_none)).assertExists()
                    rule.onNodeWithText(text(R.string.cancel)).performClick()
                    rule.waitUntil(10_000) { app.metalink.value == null }
                } finally {
                    rule.runOnUiThread { app.metalink.value = null }
                    removeTasks(app, name)
                    removeTasks(app, other)
                }
            }
        }
    }

    /**
     * Analyse de liens (phase 11, étape 3, lot 3, SPEC §4.4) : depuis la boîte d'ajout, filtre,
     * cases, ajout du seul lien montré et coché ; puis par l'entrée « Analyser les liens » du
     * menu « Partager », où il est marqué « déjà téléchargé » et décoché.
     */
    @Test
    fun analyseDeLiens() {
        val app = rule.activity.application as AuroApp
        val stamp = System.currentTimeMillis()
        val name = "essai-lien-$stamp.zip"
        val other = "essai-lien-$stamp.pdf"
        Server(Bytes(ByteArray(4096) { (it * 11).toByte() })).use { files ->
            val html = "<html><body>" + listOf(name, other, "essai-page-$stamp.html")
                .joinToString("") { "<a href=\"http://127.0.0.1:${files.port}/$it\">$it</a>" } + "</body></html>"
            Server(Bytes(html.toByteArray()), type = "text/html").use { site ->
                val url = "http://127.0.0.1:${site.port}/page-$stamp"
                fun row(file: String) = hasText(file, substring = true) and SemanticsMatcher.keyIsDefined(SemanticsProperties.ToggleableState)
                fun add(count: Int) = hasText(rule.activity.getString(R.string.links_add, count)) and hasClickAction()
                try {
                    rule.onNode(hasText(text(R.string.add)) and hasClickAction()).performClick()
                    rule.onNode(hasSetTextAction() and hasAnyAncestor(isDialog())).performTextInput(url)
                    rule.onNode(isDialog()).tryPerformAccessibilityChecks()
                    rule.onNode(hasText(text(R.string.links_button)) and hasClickAction()).performClick()
                    // Lien du nom d'une page (« .html »), que le serveur décrit comme un fichier :
                    // il devient un fichier et se montre, une fois les tailles lues.
                    rule.waitUntil(30_000) { rule.onAllNodes(add(3)).fetchSemanticsNodes().isNotEmpty() }
                    checkWholeScreen("analyse de liens")
                    rule.runOnUiThread { app.linkScan.value!!.query.value = "lien-$stamp" }
                    rule.waitUntil(10_000) { rule.onAllNodes(add(2)).fetchSemanticsNodes().isNotEmpty() }
                    rule.runOnUiThread { app.linkScan.value!!.types.value = setOf("compressed") }
                    rule.waitUntil(10_000) { rule.onAllNodes(add(1)).fetchSemanticsNodes().isNotEmpty() }
                    rule.onNode(add(1)).performClick()
                    val done = hasText(name, substring = true) and hasText(text(R.string.state_completed), substring = true)
                    rule.waitUntil(60_000) { rule.onAllNodes(done).fetchSemanticsNodes().isNotEmpty() }
                    assertTrue("un lien masqué a été ajouté", app.downloads.list().none { it.name == other || it.fileName == other })

                    val share = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, "Une page\n$url")
                        .setClassName(rule.activity, ShareActivity.SCAN_ALIAS)
                    rule.runOnUiThread { rule.activity.startActivity(share) }
                    rule.waitUntil(30_000) { app.linkScan.value?.links?.value != null }
                    val known = app.linkScan.value!!.known.value
                    assertTrue("lien déjà téléchargé non marqué", known.size == 1 && known.first().endsWith(name))
                    assertTrue("lien déjà téléchargé coché", app.linkScan.value!!.unchecked.value == known)
                } finally {
                    rule.runOnUiThread { app.linkScan.value = null }
                    removeTasks(app, name)
                    removeTasks(app, other)
                }
            }
        }
    }

    /** « Ajouter un miroir… » et les sources d'une tâche en pause (phase 11, étape 3, lot 2). */
    @Test
    fun sourcesEtMiroirs() {
        val app = rule.activity.application as AuroApp
        val name = "essai-miroir-${System.currentTimeMillis()}.bin"
        val body = Bytes(ByteArray(4096) { (it * 3).toByte() })
        Server(body).use { main ->
            Server(body).use { mirror ->
                try {
                    var reply: Result<JSONObject>? = null
                    rule.runOnUiThread {
                        val source = JSONObject().put("url", "http://127.0.0.1:${main.port}/$name")
                        app.engine.call("task.add", JSONObject().put("sources", JSONArray().put(source)).put("startPaused", true)) { reply = it }
                    }
                    rule.waitUntil(20_000) { reply != null }
                    reply!!.getOrThrow()
                    val row = hasText(name, substring = true)
                    rule.waitUntil(20_000) { rule.onAllNodes(row).fetchSemanticsNodes().isNotEmpty() }
                    rule.onNode(row).performClick()
                    val open = hasText(text(R.string.mirror_add)) and hasClickAction()
                    rule.waitUntil(20_000) { rule.onAllNodes(open).fetchSemanticsNodes().isNotEmpty() }
                    rule.onNode(open).performScrollTo().performClick()
                    val field = hasSetTextAction() and hasAnyAncestor(isDialog())
                    val add = hasText(text(R.string.add)) and hasClickAction() and hasAnyAncestor(isDialog())
                    rule.onNode(field).performTextInput("ftp://exemple.invalid/f")
                    rule.onNode(add).performClick()
                    rule.onNodeWithText(text(R.string.mirror_scheme)).assertExists()
                    rule.onNode(isDialog()).tryPerformAccessibilityChecks()
                    assertButtonsNamed("ajouter un miroir")
                    rule.onNode(field).performTextReplacement("http://127.0.0.1:${mirror.port}/$name")
                    rule.onNode(add).performClick()
                    val second = hasText(rule.activity.getString(R.string.source_mirror, 1), substring = true)
                    rule.waitUntil(20_000) { rule.onAllNodes(second).fetchSemanticsNodes().isNotEmpty() }
                    // Le message « Miroir ajouté » couvre un moment le bas de l'écran.
                    rule.waitUntil(20_000) { rule.onAllNodes(hasText(text(R.string.mirror_added))).fetchSemanticsNodes().isEmpty() }
                    checkWholeScreen("sources d'une tâche")
                    rule.onNodeWithContentDescription(text(R.string.back)).performClick()
                } finally {
                    removeTasks(app, name)
                }
            }
        }
    }

    /**
     * Onglet « Projets » (phase 10, étape 2, lot 4, SPEC §4.4) : la liste, les actions d'un
     * flux, son éditeur, puis celui d'un nouveau projet, son erreur et son programme.
     */
    @Test
    fun ongletProjetsEtEditeur() {
        val app = rule.activity.application as AuroApp
        val name = "Essai ${System.currentTimeMillis()}"
        var id: String? = null
        rule.runOnUiThread {
            val params = JSONObject().put("name", name).put("kind", "feed").put("pageUrl", "https://flux.invalid/rss")
                .put("firstItems", 3).put("copySite", false).put("schedule", JSONObject.NULL)
                .put("filters", JSONObject().put("extensions", JSONArray().put("mp3").put("ogg")))
            app.projects.set(params) { reply -> id = reply.getOrThrow() }
        }
        rule.waitUntil(20_000) { id?.let { app.downloads.projects[it] } != null }
        try {
            rule.onNode(hasText(text(R.string.tab_projects)) and hasClickAction()).performClick()
            rule.waitUntil(20_000) { rule.onAllNodes(hasText(name)).fetchSemanticsNodes().isNotEmpty() }
            checkWholeScreen("projets")

            rule.onNode(hasText(name) and hasClickAction()).performScrollTo().performClick()
            rule.onNode(isDialog()).tryPerformAccessibilityChecks()
            assertButtonsNamed("actions d'un projet")
            rule.onNodeWithText(text(R.string.project_edit)).performClick()
            rule.onNode(hasText(text(R.string.project_feed_url))).assertExists()
            checkWholeScreen("éditeur d'un flux")
            rule.onNodeWithContentDescription(text(R.string.back)).performClick()

            rule.onNode(hasText(text(R.string.project_new)) and hasClickAction()).performClick()
            rule.onNode(hasText(text(R.string.save)) and hasClickAction()).performScrollTo().performClick()
            rule.onNodeWithText(text(R.string.project_err_name)).assertExists()
            rule.onNode(hasText(text(R.string.schedule_mode_time)) and hasClickAction()).performScrollTo().performClick()
            checkWholeScreen("nouveau projet, à heure fixe")
            rule.onNodeWithContentDescription(text(R.string.back)).performClick()
        } finally {
            rule.runOnUiThread { app.projects.delete(id!!) {} }
            rule.waitUntil(20_000) { app.downloads.projects[id!!] == null }
        }
        rule.onNode(hasText(text(R.string.tab_downloads)) and hasClickAction()).performClick()
    }

    /**
     * Entrée trouvée par ses fichiers contenus (phase 12, étape 5, SPEC §7.37) : sa ligne et sa
     * fiche le disent, encore après une relecture sans la recherche. Entrée donnée à l'écran
     * telle que le moteur la rend : un vrai torrent demanderait un pair.
     */
    @Test
    fun entreeTrouveeParSesFichiers() {
        val app = rule.activity.application as AuroApp
        val name = "essai-torrent-${System.currentTimeMillis()}"
        val json = JSONObject().put("historyId", name).put("displayName", name).put("kind", "torrent")
            .put("finalState", "completed").put("finishedAt", System.currentTimeMillis())
        val names = JSONArray().put("docs/notice.pdf").put("notice-en.pdf").put("notice-fr.pdf")
        val found = HistoryEntry.from(JSONObject(json.toString()).put("inside", JSONObject().put("count", 5).put("names", names)))
        fun more(id: Int, count: Int, vararg args: Any) = rule.activity.resources.getQuantityString(id, count, *args)
        try {
            rule.onNode(hasText(text(R.string.tab_library)) and hasClickAction()).performClick()
            rule.waitUntil(20_000) { app.library.loaded.value && !app.library.loading.value }
            rule.runOnUiThread {
                app.library.entries.add(0, found)
                app.library.replace(HistoryEntry.from(json))
            }
            val line = more(R.plurals.entry_inside_more, 4, "notice.pdf", 4)
            // La ligne entière, lue d'un seul tenant par TalkBack.
            val row = hasText(name) and hasText(line) and hasClickAction()
            rule.waitUntil(20_000) { rule.onAllNodes(row).fetchSemanticsNodes().isNotEmpty() }
            root().tryPerformAccessibilityChecks()
            rule.onNode(row).performClick()
            val paths = "docs/notice.pdf\nnotice-en.pdf\nnotice-fr.pdf\n" + more(R.plurals.inside_rest, 2, 2)
            rule.onNode(hasText(text(R.string.f_inside)) and hasText(paths)).assertExists()
            checkWholeScreen("fiche trouvée par ses fichiers")
            rule.onNodeWithContentDescription(text(R.string.back)).performClick()
        } finally {
            rule.runOnUiThread { app.library.forget(name) }
        }
        rule.onNode(hasText(text(R.string.tab_downloads)) and hasClickAction()).performClick()
    }

    /**
     * Bibliothèque (phase 10, étape 1, SPEC §7.23) : onglet, aide de la recherche, puce,
     * fiche d'une entrée terminée et ses boîtes (tags et note, retrait), statistiques.
     */
    @Test
    fun bibliothequeFicheEtStatistiques() {
        val app = rule.activity.application as AuroApp
        Server(Bytes(ByteArray(4096) { it.toByte() })).use { server ->
            val name = "essai-bibliotheque-${System.currentTimeMillis()}.bin"
            try {
                rule.runOnUiThread { app.add("http://127.0.0.1:${server.port}/$name") }
                val done = hasText(name, substring = true) and hasText(text(R.string.state_completed), substring = true)
                rule.waitUntil(60_000) { rule.onAllNodes(done).fetchSemanticsNodes().isNotEmpty() }
                val row = hasText(name, substring = true) and hasClickAction()

                rule.onNode(hasText(text(R.string.tab_library)) and hasClickAction()).performClick()
                rule.waitUntil(20_000) { rule.onAllNodes(row).fetchSemanticsNodes().isNotEmpty() }
                root().tryPerformAccessibilityChecks()
                assertButtonsNamed("bibliothèque")

                rule.onNodeWithContentDescription(text(R.string.search_help)).performClick()
                rule.onNode(isDialog()).tryPerformAccessibilityChecks()
                assertButtonsNamed("aide de la recherche")
                rule.onNodeWithText(text(R.string.close)).performClick()

                // Une puce : l'entrée de cette semaine reste.
                rule.onNode(hasText(text(R.string.period_week)) and hasClickAction()).performClick()
                rule.waitUntil(20_000) { rule.onAllNodes(row).fetchSemanticsNodes().isNotEmpty() }
                root().tryPerformAccessibilityChecks()

                rule.onNode(row).performClick()
                rule.onNode(hasText(text(R.string.share)) and hasClickAction()).assertExists()
                checkWholeScreen("fiche")

                rule.onNode(hasText(text(R.string.tags_note)) and hasClickAction()).performScrollTo().performClick()
                rule.onNode(isDialog()).tryPerformAccessibilityChecks()
                assertButtonsNamed("tags et note")
                rule.onNodeWithText(text(R.string.cancel)).performClick()

                rule.onNode(hasText(text(R.string.remove_entry)) and hasClickAction()).performScrollTo().performClick()
                rule.onNode(isDialog()).tryPerformAccessibilityChecks()
                assertButtonsNamed("retrait d'une entrée")
                rule.onNodeWithText(text(R.string.remove_short)).performClick()
                // Retirée : retour à la bibliothèque, sans elle.
                rule.waitUntil(20_000) { rule.onAllNodes(row).fetchSemanticsNodes().isEmpty() }
                rule.onNode(hasText(text(R.string.tab_library)) and hasClickAction()).assertExists()

                // Le message du retrait couvre un moment le bas de la liste : une ligne à moitié
                // cachée passait pour une cible de 46 dp (CI n° 214, Android 14).
                val removed = rule.activity.getString(R.string.entry_removed, name)
                rule.waitUntil(20_000) { rule.onAllNodes(hasText(removed)).fetchSemanticsNodes().isEmpty() }

                rule.onNode(hasText(text(R.string.stats)) and hasClickAction()).performClick()
                rule.waitUntil(20_000) {
                    rule.onAllNodes(hasText(text(R.string.stats_loading))).fetchSemanticsNodes().isEmpty()
                }
                checkWholeScreen("statistiques")
                rule.onNodeWithContentDescription(text(R.string.back)).performClick()
            } finally {
                rule.runOnUiThread { app.library.days.value = null }
                removeTasks(app, name)
            }
        }
    }
}
