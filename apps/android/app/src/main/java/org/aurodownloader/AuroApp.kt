package org.aurodownloader

import android.Manifest
import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.Handler
import android.os.Looper
import android.os.storage.StorageManager
import android.provider.DocumentsContract
import android.util.Base64
import android.util.Log
import android.widget.Toast
import androidx.compose.runtime.mutableStateOf
import org.aurodownloader.engine.Accounts
import org.aurodownloader.engine.Downloads
import org.aurodownloader.engine.EngineClient
import org.aurodownloader.engine.EngineError
import org.aurodownloader.engine.Extraction
import org.aurodownloader.engine.HistoryEntry
import org.aurodownloader.engine.BATCH_CHUNK
import org.aurodownloader.engine.Library
import org.aurodownloader.engine.LibraryStats
import org.aurodownloader.engine.LinkScan
import org.aurodownloader.engine.MetalinkFile
import org.aurodownloader.engine.MetalinkSheet
import org.aurodownloader.engine.NativeEngine
import org.aurodownloader.engine.PageLink
import org.aurodownloader.engine.Projects
import org.aurodownloader.engine.Task
import org.aurodownloader.engine.TaskSource
import org.aurodownloader.engine.ToEnter
import org.aurodownloader.engine.TorrentFile
import org.aurodownloader.engine.VaultKey
import org.aurodownloader.engine.VirusTotalReport
import org.aurodownloader.engine.isMetalinkUrl
import org.aurodownloader.engine.long
import org.aurodownloader.engine.looksLikeXml
import org.aurodownloader.engine.scanRequest
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * Où un téléchargement s'enregistre : un dossier écrit par chemin, ou une destination
 * document (SPEC §7.5 bis), où le moteur copie le fichier à la fin depuis le dossier
 * d'attente de l'application.
 */
sealed interface Destination {
    /** Ce que l'interface montre : le chemin, ou le nom lisible de l'emplacement. */
    val label: String

    data class Folder(val path: String) : Destination {
        override val label: String get() = path
    }

    data class Tree(val uri: String, override val label: String) : Destination
}

/**
 * Le processus de l'application : le moteur y démarre une fois (SPEC §4.4), avec un
 * client et l'état des téléchargements partagés par l'interface et, plus tard, le
 * service d'arrière-plan.
 */
class AuroApp : Application() {
    /** Raison d'un échec du démarrage du moteur ; `null` s'il tourne. */
    var failure: String? = null
        private set
    lateinit var engine: EngineClient
        private set
    lateinit var downloads: Downloads
        private set
    lateinit var background: Background
        private set
    lateinit var library: Library
        private set
    lateinit var accounts: Accounts
        private set
    lateinit var projects: Projects
        private set

    /** Nouvelle version de l'application (SPEC §7.35). */
    lateinit var updates: Updates
        private set

    override fun onCreate() {
        super.onCreate()
        // Dossier d'attente des destinations documents (SPEC §7.5 bis) : dans le dossier de
        // l'application sur le stockage partagé, écrit sans permission ; absent si ce
        // stockage manque (pas de destination document).
        val staging = getExternalFilesDir(null)?.resolve("attente")?.path
        documents = staging != null
        // Coffre des secrets (SPEC §4.4) : sa clé, gardée chiffrée par le Keystore.
        val vaultKey = VaultKey().load(this)
        vaultUnavailable.value = vaultKey == null
        val reason = NativeEngine.start(this, filesDir.resolve("auro.db").path, staging, vaultKey)
        if (reason.isNotEmpty()) {
            failure = reason
            Log.e(TAG, "moteur non démarré : $reason")
            return
        }
        // Coffre mis de côté : dit une fois, même si l'écran ne s'ouvre que plus tard.
        if (NativeEngine.vaultSetAside()) noticePrefs.edit().putBoolean(VAULT_SET_ASIDE, true).apply()
        vaultNotice.value = noticePrefs.getBoolean(VAULT_SET_ASIDE, false)
        engine = EngineClient()
        downloads = Downloads(engine)
        library = Library(engine)
        accounts = Accounts(engine)
        projects = Projects(engine)
        background = Background(this)
        updates = Updates(this)
        downloads.onCompleted = { task ->
            // L'APK d'une mise à jour reste dans le dossier privé : rien à indexer.
            if (!updates.isOurs(task)) index(task)
            if (!background.visible) background.notifyEnd(task, failed = false)
        }
        downloads.onExtracted = { extraction ->
            indexExtraction(extraction)
            // Archive supprimée ensuite : la bibliothèque la relira introuvable.
            library.loadedKey = null
        }
        loadTree()
        chooseFolder()
    }

    val running get() = failure == null

    /** Faux si le moteur n'a pas de dossier d'attente : pas de destination document. */
    var documents = false
        private set

    // ---------- Actions ----------

    /**
     * Ajoute un téléchargement ; [done] reçoit l'erreur du moteur, ou `null`. Attend que le
     * dossier soit réglé ([chooseFolder]) : avant, le moteur n'a pas de dossier où écrire.
     * [check] : le moteur vérifie la bibliothèque (`checkDuplicate`, SPEC §7.23).
     */
    fun add(url: String, dest: Destination? = null, check: Boolean = false, done: (Throwable?) -> Unit = {}) {
        val text = url.trim()
        addSource(JSONObject().put("url", text), dest, torrent = text.startsWith("magnet:", ignoreCase = true), check, done)
    }

    /**
     * Une adresse déjà téléchargée, en attente de la réponse de l'utilisateur à « Télécharger
     * quand même ? » : [entry] est l'entrée trouvée dans la bibliothèque (`data.entry`).
     */
    data class Already(val url: String, val dest: Destination?, val entry: HistoryEntry?)

    /** Question « déjà téléchargé » à poser par la fenêtre ; `null` : aucune. */
    val already = mutableStateOf<Already?>(null)

    /**
     * Ajout demandé par l'utilisateur (boîte « Ajouter », lien partagé ou ouvert) : le moteur
     * vérifie la bibliothèque (SPEC §7.23, « Déjà téléchargé ») ; une adresse déjà téléchargée
     * n'est pas ajoutée, la question est posée par la fenêtre ([already]) et [done] n'est pas
     * appelé. « Télécharger » refait l'ajout sans vérification. L'adresse d'un Metalink ouvre
     * la liste de ses fichiers ([metalink]), sans appeler [done] non plus.
     */
    fun addChecked(url: String, dest: Destination? = null, done: (Throwable?) -> Unit = {}) {
        // Un Metalink décrit des fichiers à choisir (SPEC §4.4, phase 11) : il s'ouvre.
        if (isMetalinkUrl(url)) return openMetalink(url.trim(), dest)
        add(url, dest, check = true) { error ->
            val refusal = error as? EngineError
            if (refusal?.code == "ALREADY_DOWNLOADED") {
                val entry = refusal.data?.optJSONObject("entry")?.let { runCatching { HistoryEntry.from(it) }.getOrNull() }
                already.value = Already(url.trim(), dest, entry)
            } else {
                done(error)
            }
        }
    }

    // ---------- Metalink et miroirs (SPEC §7.7 et §4.4, phase 11) ----------

    /** Metalink à montrer par la fenêtre ; `null` : aucun. */
    val metalink = mutableStateOf<MetalinkSheet?>(null)

    /** Ouvre le Metalink d'une adresse HTTP(S), que le moteur lit lui-même. */
    fun openMetalink(url: String, dest: Destination? = null) {
        val sheet = MetalinkSheet(url, dest)
        metalink.value = sheet
        background.whenUsable { readMetalink(sheet, JSONObject().put("url", url)) }
    }

    /** Ouvre un Metalink choisi ou reçu, par son contenu. */
    private fun openMetalink(name: String, bytes: ByteArray, dest: Destination?) {
        val sheet = MetalinkSheet(name, dest)
        sheet.data = Base64.encodeToString(bytes, Base64.NO_WRAP)
        metalink.value = sheet
        readMetalink(sheet, JSONObject().put("data", sheet.data))
    }

    private fun readMetalink(sheet: MetalinkSheet, params: JSONObject) {
        engine.call("metalink.read", params) { reply ->
            reply.mapCatching { doc ->
                val list = doc.getJSONArray("files")
                val left = doc.getJSONArray("ignored")
                sheet.data = sheet.data ?: doc.getString("data")
                sheet.ignored.value = (0 until left.length()).map { i ->
                    left.getJSONObject(i).let { it.optString("name") to it.optString("reason") }
                }
                (0 until list.length()).map { MetalinkFile.from(list.getJSONObject(it)) }
            }.fold(
                { files ->
                    knownAddresses(files.map { it.url }) { known ->
                        val already = files.filter { it.url in known }.map { it.index }.toSet()
                        sheet.known.value = already
                        sheet.chosen.value = files.map { it.index }.toSet() - already
                        sheet.files.value = files
                    }
                },
                { sheet.error.value = getString(R.string.refused, it.message ?: "") },
            )
        }
    }

    /**
     * Celles de ces adresses que la bibliothèque a déjà (`history.known`, 1 000 par appel) ; un
     * refus ne marque rien : l'ajout vérifiera.
     */
    fun knownAddresses(urls: List<String>, done: (Set<String>) -> Unit) {
        val found = mutableSetOf<String>()
        val parts = urls.filter { it.isNotEmpty() }.distinct().chunked(1000)
        fun next(i: Int) {
            if (i >= parts.size) return done(found)
            engine.call("history.known", JSONObject().put("urls", JSONArray(parts[i]))) { reply ->
                val known = reply.getOrNull()?.optJSONArray("known") ?: JSONArray()
                for (k in 0 until known.length()) known.optJSONObject(k)?.optString("url")?.let { found += it }
                next(i + 1)
            }
        }
        next(0)
    }

    /**
     * Ajoute les fichiers cochés (`metalink.add`) : vérifiés face à la bibliothèque, sauf ceux
     * marqués « déjà téléchargé » que l'utilisateur a recochés (SPEC §7.29). Tout ajouté, la
     * liste se ferme ; sinon elle garde cochés les seuls refusés, et le dit.
     */
    fun addMetalink(sheet: MetalinkSheet) {
        val chosen = sheet.chosen.value
        if (chosen.isEmpty()) {
            sheet.error.value = getString(R.string.metalink_none)
            return
        }
        sheet.error.value = ""
        sheet.busy.value = true
        val known = sheet.known.value
        val calls = listOf((chosen - known).sorted() to true, (chosen intersect known).sorted() to false)
            .filter { it.first.isNotEmpty() }
        var added = 0
        val refused = mutableSetOf<Int>()
        val already = mutableSetOf<Int>()
        var reason = ""
        afterFolder {
            fun finish() {
                sheet.busy.value = false
                if (refused.isEmpty() && already.isEmpty()) {
                    if (metalink.value === sheet) metalink.value = null
                    Toast.makeText(this, getString(R.string.batch_added, added), Toast.LENGTH_LONG).show()
                    return
                }
                // Ce qui est ajouté quitte la liste : « Ajouter » de nouveau ne le reprend pas.
                sheet.files.value = sheet.files.value?.filter { it.index !in chosen || it.index in refused || it.index in already }
                sheet.known.value = known + already
                sheet.chosen.value = refused
                sheet.error.value = listOfNotNull(
                    if (refused.isEmpty()) getString(R.string.batch_added_short, added)
                    else getString(R.string.batch_refused, added, refused.size, reason),
                    if (already.isEmpty()) null else getString(R.string.batch_known, already.size),
                ).joinToString(" ")
            }
            val target = sheet.dest ?: tree.value
            fun send(i: Int) {
                if (i >= calls.size) return finish()
                val (ranks, check) = calls[i]
                val params = JSONObject().put("data", sheet.data).put("select", JSONArray(ranks))
                when (target) {
                    is Destination.Folder -> params.put("destDir", target.path)
                    is Destination.Tree -> params.put("destTree", target.uri).put("destLabel", target.label)
                    null -> {}
                }
                if (check) params.put("checkDuplicate", true)
                engine.call("metalink.add", params) { reply ->
                    reply.fold(
                        { result ->
                            added += result.optJSONArray("tasks")?.length() ?: 0
                            val errors = result.optJSONArray("errors") ?: JSONArray()
                            for (k in 0 until errors.length()) {
                                val e = errors.getJSONObject(k)
                                if (e.optString("code") == "ALREADY_DOWNLOADED") {
                                    already += e.getInt("index")
                                } else {
                                    refused += e.getInt("index")
                                    if (reason.isEmpty()) reason = e.optString("message")
                                }
                            }
                        },
                        {
                            refused += ranks
                            if (reason.isEmpty()) reason = it.message ?: ""
                        },
                    )
                    send(i + 1)
                }
            }
            if (target == null) ensureDefaultFolder { send(0) } else send(0)
        }
    }

    // ---------- Analyse de liens (SPEC §7.18 et §4.4, phase 11) ----------

    /** Analyse à montrer par la fenêtre, à la place de ses écrans ; `null` : aucune. */
    val linkScan = mutableStateOf<LinkScan?>(null)

    /**
     * Analyse la page de cette adresse, ou les adresses de ce texte ; `false` s'il n'en contient
     * aucune. Rien n'est téléchargé avant « Ajouter ».
     */
    fun scanLinks(text: String, dest: Destination? = null): Boolean {
        val request = scanRequest(text) ?: return false
        val page = request.optString("pageUrl")
        val scan = LinkScan(page.ifEmpty { getString(R.string.links_shared_text) }, dest)
        linkScan.value = scan
        background.whenUsable {
            engine.call("linkscan.run", request) { reply ->
                reply.mapCatching { result ->
                    val list = result.getJSONArray("links")
                    (0 until list.length()).map { PageLink.from(list.getJSONObject(it)) }.distinctBy { it.url }
                }.fold(
                    { links ->
                        knownAddresses(links.map { it.url }) { known ->
                            scan.known.value = known
                            scan.unchecked.value = known
                            scan.status.value = when {
                                links.isEmpty() -> getString(R.string.links_none, scan.label)
                                known.isEmpty() -> getString(R.string.links_found, links.size, scan.label)
                                else -> getString(R.string.links_found, links.size, scan.label) + " " +
                                    getString(R.string.links_known, known.size)
                            }
                            scan.links.value = links
                            probeLinks(scan)
                        }
                    },
                    { scan.error.value = getString(R.string.refused, it.message ?: "") },
                )
            }
        }
        return true
    }

    /**
     * Lit les tailles par lots (`linkscan.probe`), 500 au plus par analyse, tant qu'elle est à
     * l'écran ; un lien classé « page » que le serveur décrit comme un fichier en devient un
     * (décision du 2026-11-11). Rappelée quand un filtre change : d'autres liens se montrent.
     */
    fun probeLinks(scan: LinkScan) {
        if (scan.probing || linkScan.value !== scan) return
        val batch = scan.toSize().map { it.url }
        if (batch.isEmpty()) return
        scan.probing = true
        scan.sized += batch.size
        for (url in batch) scan.sizes[url] = -1
        scan.reading.value = batch.toSet()
        engine.call("linkscan.probe", JSONObject().put("urls", JSONArray(batch))) { reply ->
            scan.probing = false
            scan.reading.value = emptySet()
            // Refus de tout le lot : l'ajout marche sans les tailles, qui restent inconnues.
            val items = reply.getOrNull()?.optJSONArray("items") ?: return@call
            val files = mutableSetOf<String>()
            for (i in 0 until items.length()) {
                val item = items.getJSONObject(i)
                scan.sizes[item.optString("url")] = item.long("size") ?: -1
                if (item.optString("kind") == "file") files += item.optString("url")
            }
            scan.links.value = scan.links.value?.map { if (it.kind == "page" && it.url in files) it.copy(kind = "file") else it }
            probeLinks(scan)
        }
    }

    /**
     * Ajoute les liens cochés (`task.addBatch`, 1 000 par appel), vérifiés face à la
     * bibliothèque sauf ceux déjà téléchargés que l'utilisateur a recochés (SPEC §7.29). Le
     * dossier du lot suit les règles d'un ajout : un lien magnet n'a pas de destination document.
     * Tout ajouté, l'analyse se ferme et [done] est appelé ; sinon elle garde les refusés,
     * seuls cochés, et le dit.
     */
    fun addLinks(scan: LinkScan, done: () -> Unit) {
        val chosen = scan.chosen()
        if (chosen.isEmpty() || scan.busy.value) return
        scan.busy.value = true
        scan.error.value = ""
        val refused = mutableSetOf<String>()
        val already = mutableSetOf<String>()
        var added = 0
        var reason = ""
        afterFolder {
            val target = scan.dest.value ?: tree.value
            val aside = target is Destination.Tree && chosen.any { it.kind == "magnet" }
            val parts = chosen.chunked(BATCH_CHUNK)
            fun item(link: PageLink): JSONObject {
                val params = JSONObject().put("sources", JSONArray().put(JSONObject().put("url", link.url)))
                if (link.url !in scan.known.value) params.put("checkDuplicate", true)
                when {
                    target is Destination.Tree && link.kind == "magnet" -> params.put("destDir", defaultFolder().path)
                    target is Destination.Tree -> params.put("destTree", target.uri).put("destLabel", target.label)
                    target is Destination.Folder -> params.put("destDir", target.path)
                }
                return params
            }
            fun finish() {
                scan.busy.value = false
                if (aside && added > 0) {
                    Toast.makeText(this, getString(R.string.torrent_to_default, defaultFolder().path), Toast.LENGTH_LONG).show()
                }
                if (refused.isEmpty() && already.isEmpty()) {
                    Toast.makeText(this, getString(R.string.batch_added, added), Toast.LENGTH_LONG).show()
                    if (linkScan.value === scan) {
                        linkScan.value = null
                        done()
                    }
                    return
                }
                val gone = chosen.map { it.url }.toSet() - refused - already
                val left = scan.links.value.orEmpty().filter { it.url !in gone }
                scan.known.value += already
                scan.links.value = left
                scan.unchecked.value = left.map { it.url }.toSet() - refused
                scan.error.value = listOfNotNull(
                    if (refused.isEmpty()) getString(R.string.batch_added_short, added)
                    else getString(R.string.batch_refused, added, refused.size, reason),
                    if (already.isEmpty()) null else getString(R.string.batch_known, already.size),
                ).joinToString(" ")
            }
            fun send(i: Int) {
                val part = parts.getOrNull(i) ?: return finish()
                engine.call("task.addBatch", JSONObject().put("items", JSONArray(part.map { item(it) }))) { reply ->
                    reply.fold(
                        { result ->
                            added += result.optJSONArray("tasks")?.length() ?: 0
                            val errors = result.optJSONArray("errors") ?: JSONArray()
                            for (k in 0 until errors.length()) {
                                val e = errors.getJSONObject(k)
                                val url = part[e.getInt("index")].url
                                if (e.optString("code") == "ALREADY_DOWNLOADED") {
                                    already += url
                                } else {
                                    refused += url
                                    if (reason.isEmpty()) reason = e.optString("message")
                                }
                            }
                        },
                        {
                            refused += part.map { link -> link.url }
                            if (reason.isEmpty()) reason = it.message ?: ""
                        },
                    )
                    send(i + 1)
                }
            }
            if (aside) {
                val dir = defaultFolder()
                if (!dir.isDirectory && !dir.mkdirs()) Log.e(TAG, "dossier par défaut impossible à créer : ${storageState()}")
            }
            if (target == null) ensureDefaultFolder { send(0) } else send(0)
        }
    }

    /** Sources d'une tâche (`task.get` avec `sources`), la référence d'abord. */
    fun sources(taskId: String, done: (List<TaskSource>) -> Unit) {
        val params = JSONObject().put("taskId", taskId).put("include", JSONArray().put("sources"))
        engine.call("task.get", params) { reply ->
            val list = reply.getOrNull()?.optJSONArray("sources") ?: return@call
            done((0 until list.length()).map { TaskSource.from(list.getJSONObject(it)) }.sortedBy { it.rank })
        }
    }

    /** Ajoute un miroir (`task.addSource`) : le moteur le vérifie, et refuse un autre fichier. */
    fun addMirror(taskId: String, url: String, done: (Throwable?) -> Unit) {
        engine.call("task.addSource", JSONObject().put("taskId", taskId).put("url", url)) { done(it.exceptionOrNull()) }
    }

    /**
     * Ajoute un fichier choisi, partagé ou ouvert : un `.torrent` aussitôt, un Metalink par la
     * liste de ses fichiers ([metalink] ; [done] n'est alors pas appelé). Reconnu à son contenu :
     * les fournisseurs ne connaissent pas tous ces types.
     */
    fun addFile(uri: Uri, dest: Destination? = null, done: (Throwable?) -> Unit = {}) {
        readTorrent(uri) { read ->
            read.fold(
                { bytes ->
                    if (looksLikeXml(bytes)) {
                        openMetalink(uri.lastPathSegment?.substringAfterLast('/') ?: "Metalink", bytes, dest)
                    } else {
                        addTorrent(bytes, dest, done)
                    }
                },
                done,
            )
        }
    }

    /** Ajoute un fichier `.torrent` (son contenu, envoyé en base64, SPEC §7.16). */
    fun addTorrent(bytes: ByteArray, dest: Destination? = null, done: (Throwable?) -> Unit = {}) {
        addSource(JSONObject().put("torrent", Base64.encodeToString(bytes, Base64.NO_WRAP)), dest, torrent = true, check = false, done)
    }

    /**
     * `task.add` d'une source ; [dest] : où ce téléchargement-là s'enregistre, sinon le
     * dossier des réglages ([tree], ou `downloads.dir` du moteur). Un torrent ne va jamais
     * vers une destination document (SPEC §7.5 bis) : il prend alors le dossier par défaut,
     * et l'application le dit.
     */
    private fun addSource(source: JSONObject, dest: Destination?, torrent: Boolean, check: Boolean, done: (Throwable?) -> Unit) {
        val params = JSONObject().put("sources", JSONArray().put(source))
        if (check) params.put("checkDuplicate", true)
        afterFolder {
            val target = dest ?: tree.value
            val send = { notice: String? ->
                engine.call("task.add", params) { reply ->
                    val error = reply.exceptionOrNull()
                    if (error == null && notice != null) Toast.makeText(this, notice, Toast.LENGTH_LONG).show()
                    done(error)
                }
            }
            when {
                target is Destination.Tree && torrent -> {
                    val dir = defaultFolder()
                    if (!dir.isDirectory && !dir.mkdirs()) Log.e(TAG, "dossier par défaut impossible à créer : ${storageState()}")
                    params.put("destDir", dir.path)
                    send(getString(R.string.torrent_to_default, dir.path))
                }
                target is Destination.Tree -> {
                    params.put("destTree", target.uri).put("destLabel", target.label)
                    send(null)
                }
                target is Destination.Folder -> {
                    params.put("destDir", target.path)
                    send(null)
                }
                else -> ensureDefaultFolder { send(null) }
            }
        }
    }

    /**
     * Le document d'une tâche copiée vers une destination document (`task.get`) : son
     * adresse et son nom réel ; `null` s'il n'est pas (ou plus) connu.
     */
    fun document(taskId: String, done: (Pair<Uri, String>?) -> Unit) {
        engine.call("task.get", JSONObject().put("taskId", taskId)) { reply ->
            val export = reply.getOrNull()?.optJSONObject("export")
            val uri = export?.takeUnless { it.isNull("documentUri") }?.optString("documentUri")
            val name = export?.takeUnless { it.isNull("documentName") }?.optString("documentName")
            done(if (uri.isNullOrEmpty() || name.isNullOrEmpty()) null else Uri.parse(uri) to name)
        }
    }

    /**
     * Android 8 à 10 : au premier démarrage, [chooseFolder] passe avant que l'utilisateur
     * accorde la permission d'écriture (demandée par [MainActivity]) ; le dossier par défaut
     * ne peut pas être créé, le moteur refuse donc de le régler (il veut un dossier
     * existant), et chaque ajout était refusé jusqu'au démarrage suivant (tests de la CI sur
     * Android 8.0 et 10, 2026-12-12). Avant chaque ajout qui va dans le dossier des réglages,
     * le dossier par défaut est donc créé s'il manque, et réglé si aucun dossier ne l'est ;
     * un autre dossier choisi par l'utilisateur n'est jamais remplacé. [then] est appelé
     * dans tous les cas : le moteur dit lui-même ce qui ne va pas.
     */
    fun ensureDefaultFolder(then: () -> Unit = {}) {
        engine.call("settings.get") { reply ->
            val values = reply.getOrNull()?.optJSONObject("values")
            val current = values?.takeUnless { it.isNull("downloads.dir") }?.optString("downloads.dir")
                ?.takeUnless { it.isEmpty() }
            val dir = defaultFolder()
            when {
                values == null || (current != null && (current != dir.path || dir.isDirectory)) -> then()
                !dir.isDirectory && !dir.mkdirs() -> {
                    Log.e(TAG, "dossier par défaut impossible à créer : ${storageState()}")
                    then()
                }
                current == null -> setSetting("downloads.dir", dir.path) { then() }
                else -> then()
            }
        }
    }

    /**
     * Lit un fichier `.torrent` ou Metalink choisi ou ouvert (`content:` ou `file:`) hors du fil
     * principal ; une adresse `http(s)` est lue par le moteur (`torrent.fetch`), qui suit son
     * proxy et « Wi-Fi seulement » (audit C16). [done] reçoit son contenu, sur le fil
     * principal. Refusé au-delà de 16 Mio, ou s'il ne commence pas comme un dictionnaire
     * bencode ni comme un document XML.
     */
    fun readTorrent(uri: Uri, done: (Result<ByteArray>) -> Unit) {
        if (uri.scheme == "http" || uri.scheme == "https") {
            // Reçue au démarrage, l'adresse attend que le moteur sache le réseau utilisable.
            background.whenUsable {
                engine.call("torrent.fetch", JSONObject().put("url", uri.toString())) { reply ->
                    done(reply.mapCatching { Base64.decode(it.getString("data"), Base64.DEFAULT) })
                }
            }
            return
        }
        Thread {
            val result = runCatching {
                val input = contentResolver.openInputStream(uri) ?: error(getString(R.string.torrent_unreadable))
                val bytes = input.use { stream ->
                    val out = java.io.ByteArrayOutputStream()
                    val buffer = ByteArray(64 * 1024)
                    while (true) {
                        val n = stream.read(buffer)
                        if (n < 0) break
                        out.write(buffer, 0, n)
                        if (out.size() > MAX_TORRENT_FILE) error(getString(R.string.torrent_too_big))
                    }
                    out.toByteArray()
                }
                if (bytes.isEmpty() || (bytes[0] != 'd'.code.toByte() && !looksLikeXml(bytes))) error(getString(R.string.torrent_invalid))
                bytes
            }
            main.post { done(result) }
        }.start()
    }

    fun act(method: String, taskId: String, extra: JSONObject = JSONObject(), done: (Throwable?) -> Unit = {}) {
        extra.put("taskIds", JSONArray().put(taskId))
        engine.call(method, extra) { reply ->
            // Refus d'une tâche : dans `errors` de la réponse (SPEC §6.4).
            val error = reply.exceptionOrNull() ?: reply.getOrNull()?.optJSONArray("errors")
                ?.optJSONObject(0)?.let { Exception(it.optString("message")) }
            done(error)
        }
    }

    fun setLimit(bps: Long?, done: (Throwable?) -> Unit = {}) {
        engine.call("limits.set", JSONObject().put("downloadBps", bps ?: JSONObject.NULL)) {
            done(it.exceptionOrNull())
        }
    }

    /** Limite d'envoi des torrents ; `null` : aucune. */
    fun setUploadLimit(bps: Long?, done: (Throwable?) -> Unit = {}) {
        engine.call("limits.set", JSONObject().put("uploadBps", bps ?: JSONObject.NULL)) {
            done(it.exceptionOrNull())
        }
    }

    /** Fichiers d'un torrent (`task.get` avec `files`) ; [done] reçoit la liste. */
    fun files(taskId: String, done: (Result<List<TorrentFile>>) -> Unit) {
        val params = JSONObject().put("taskId", taskId).put("include", JSONArray().put("files"))
        engine.call("task.get", params) { reply ->
            done(reply.map { task ->
                val list = task.optJSONArray("files") ?: JSONArray()
                (0 until list.length()).map { TorrentFile.from(list.getJSONObject(it)) }
            })
        }
    }

    /** Contenu d'une archive sans extraction (`archive.list`, SPEC §7.25, étape 5c) : à une
     * adresse avant le téléchargement, ou depuis le fichier d'une tâche terminée (`taskId`,
     * `fileIndex` d'un torrent) ; [done] reçoit la liste, ou le refus du moteur. */
    fun listArchive(params: JSONObject, done: (Result<JSONObject>) -> Unit) {
        engine.call("archive.list", params, done)
    }

    /**
     * Lance une extraction (`extract.start`, SPEC §7.28) ; [done] reçoit l'extraction mise en
     * attente, ou le refus du moteur. Le mot de passe n'est gardé que le temps de l'appel.
     */
    fun startExtract(params: JSONObject, done: (Result<Extraction>) -> Unit) {
        engine.call("extract.start", params) { reply ->
            done(reply.mapCatching { Extraction.from(it) })
        }
    }

    /** Annule une extraction (`extract.cancel`) ; sa fin `canceled` s'annonce ensuite. */
    fun cancelExtract(id: String, done: (Throwable?) -> Unit = {}) {
        engine.call("extract.cancel", JSONObject().put("extractId", id)) { done(it.exceptionOrNull()) }
    }

    /**
     * Dernière extraction d'une tâche (champ `extract` de `task.get`), ou `null`, et `present`
     * (fichier ou document encore là ; `null` : rien de fini, ou l'hôte ne sait pas) ; puis le
     * temps de partage actif d'un torrent, en secondes (`seededS`, F-20).
     */
    fun lastExtraction(taskId: String, done: (Extraction?, Boolean?, Long?) -> Unit) {
        engine.call("task.get", JSONObject().put("taskId", taskId)) { reply ->
            val task = reply.getOrNull()
            // `present` : fichier (ou document) encore là ; null si personne ne le sait.
            val present = task?.takeIf { it.has("present") && !it.isNull("present") }?.optBoolean("present")
            done(task?.let { Extraction.fieldOf(it) }, present, task?.long("seededS"))
        }
    }

    /** Choisit les fichiers d'un torrent à télécharger (`task.setFiles`, rangs). */
    fun setFiles(taskId: String, selected: List<Int>, done: (Throwable?) -> Unit = {}) {
        val ranks = JSONArray()
        selected.forEach { ranks.put(it) }
        engine.call("task.setFiles", JSONObject().put("taskId", taskId).put("selected", ranks)) {
            done(it.exceptionOrNull())
        }
    }

    fun setSetting(key: String, value: Any?, done: (Throwable?) -> Unit = {}) {
        val values = JSONObject().put(key, value ?: JSONObject.NULL)
        engine.call("settings.set", JSONObject().put("values", values)) { done(it.exceptionOrNull()) }
    }

    // ---------- Bibliothèque (SPEC §7.23, « Bibliothèque sous Android ») ----------

    /** Tags et note d'une entrée (`history.update`) ; [done] reçoit l'entrée relue. */
    fun updateEntry(id: String, tags: List<String>, note: String, done: (Result<HistoryEntry>) -> Unit) {
        val list = JSONArray()
        tags.forEach { list.put(it) }
        val params = JSONObject().put("historyId", id).put("tags", list).put("note", note)
        engine.call("history.update", params) { reply -> done(reply.map { HistoryEntry.from(it) }) }
    }

    /**
     * L'entrée de la bibliothèque d'une tâche finie, la plus récente (`history.list`, filtre
     * `taskId`) ; `null` : aucune (mode sans historique, entrée retirée).
     */
    fun entryOfTask(taskId: String, done: (HistoryEntry?) -> Unit) {
        engine.call("history.list", JSONObject().put("taskId", taskId).put("limit", 1)) { reply ->
            done(reply.getOrNull()?.optJSONArray("items")?.optJSONObject(0)?.let { HistoryEntry.from(it) })
        }
    }

    /** Rapport de VirusTotal sur l'empreinte du fichier d'une entrée, seule envoyée (SPEC §7.26). */
    fun virusTotal(entryId: String, done: (Result<VirusTotalReport>) -> Unit) {
        engine.call("scan.virustotal", JSONObject().put("historyId", entryId)) { reply ->
            done(reply.map { VirusTotalReport.from(it) })
        }
    }

    /** Retire une entrée de la bibliothèque (`history.remove`) ; son fichier reste. */
    fun removeEntry(id: String, done: (Throwable?) -> Unit) {
        engine.call("history.remove", JSONObject().put("historyId", id)) { done(it.exceptionOrNull()) }
    }

    /** Statistiques sur la recherche et les puces en cours (`history.stats`). */
    fun stats(done: (Result<LibraryStats>) -> Unit) {
        engine.call("history.stats", library.params()) { reply -> done(reply.map { LibraryStats.from(it) }) }
    }

    /**
     * « Effacer le fichier » d'une entrée : par l'application, comme « Mettre à la corbeille »
     * du bureau (SPEC §7.23) ; un fichier par son chemin, un document par son fournisseur.
     * Refusé tant que sa tâche est dans la liste sans être finie (torrent qui partage
     * compris). Le chemin est relu au moteur juste avant (il suit « Déplacer/Renommer ») ;
     * [done] reçoit l'entrée marquée introuvable, sur le fil principal.
     */
    fun deleteEntryFile(entry: HistoryEntry, done: (Result<HistoryEntry>) -> Unit) {
        val task = entry.taskId?.let { downloads.tasks[it] }
        if (task != null && task.state !in setOf("completed", "failed", "cancelled")) {
            done(Result.failure(Exception(getString(R.string.delete_busy))))
            return
        }
        val sha = entry.sha256
        if (sha == null) {
            deletePath(entry, entry.finalPath, done)
            return
        }
        engine.call("history.list", JSONObject().put("sha256", sha).put("limit", 50)) { reply ->
            val items = reply.getOrNull()?.optJSONArray("items") ?: JSONArray()
            val fresh = (0 until items.length()).map { HistoryEntry.from(items.getJSONObject(it)) }.firstOrNull { it.id == entry.id }
            deletePath(entry, fresh?.finalPath ?: entry.finalPath, done)
        }
    }

    private fun deletePath(entry: HistoryEntry, path: String?, done: (Result<HistoryEntry>) -> Unit) {
        if (path == null) {
            done(Result.failure(Exception(getString(R.string.archive_file_missing))))
            return
        }
        Thread {
            val result = runCatching {
                if (path.startsWith("content://")) {
                    try {
                        if (!DocumentsContract.deleteDocument(contentResolver, Uri.parse(path))) error(getString(R.string.delete_failed))
                    } catch (e: java.io.FileNotFoundException) {
                        // Déjà effacé : l'entrée est introuvable de toute façon.
                    } catch (e: SecurityException) {
                        error(getString(R.string.document_unknown))
                    }
                } else {
                    val file = File(path)
                    // Un fichier seul : jamais un dossier (torrent à plusieurs fichiers).
                    if (file.isDirectory) error(getString(R.string.delete_folder))
                    if (file.exists() && !file.delete()) error(getString(R.string.delete_failed))
                    // Retiré de l'index des fichiers d'Android (MediaStore) : un fichier absent
                    // relu par l'indexeur en sort.
                    MediaScannerConnection.scanFile(this, arrayOf(path), null, null)
                }
                Log.i(TAG, "fichier d'une entrée de la bibliothèque effacé")
                entry.copy(finalPath = path, present = false)
            }
            main.post { done(result) }
        }.start()
    }

    // ---------- Clés des serveurs SSH (SFTP, SPEC §7.22, étape 6d) ----------

    /** Clé d'un serveur SSH vue par le moteur, en attente de la décision de l'utilisateur. */
    data class PendingKey(
        val host: String,
        val port: Int,
        val algorithm: String,
        val fingerprint: String,
        val changed: Boolean,
    )

    /**
     * Clé en attente du serveur de la tâche `taskId` (adresse `sftp://`), ou `null` : autre
     * adresse, ou clé plus en attente (le moteur ne la garde qu'en mémoire).
     */
    fun pendingKey(taskId: String, done: (PendingKey?) -> Unit) {
        val params = JSONObject().put("taskId", taskId).put("include", JSONArray().put("sources"))
        engine.call("task.get", params) { reply ->
            val url = reply.getOrNull()?.optJSONArray("sources")?.optJSONObject(0)?.optString("url")
            val uri = url?.let { runCatching { android.net.Uri.parse(it) }.getOrNull() }
            val name = uri?.host
            if (uri?.scheme?.lowercase() != "sftp" || name.isNullOrEmpty()) {
                done(null)
                return@call
            }
            val host = name.trim('[', ']').lowercase()
            val port = if (uri.port > 0) uri.port else 22
            engine.call("hostkey.list") { keys ->
                val pending = keys.getOrNull()?.optJSONArray("pending") ?: JSONArray()
                val found = (0 until pending.length()).map { pending.getJSONObject(it) }
                    .firstOrNull { it.optString("host") == host && it.optInt("port") == port }
                done(found?.let {
                    PendingKey(host, port, it.optString("algorithm"), it.optString("fingerprint"), it.optBoolean("changed"))
                })
            }
        }
    }

    /** Accepte la clé ; le moteur relance les tâches qu'elle bloquait. */
    fun acceptKey(key: PendingKey, done: (Throwable?) -> Unit = {}) {
        val params = JSONObject().put("host", key.host).put("port", key.port).put("fingerprint", key.fingerprint)
        engine.call("hostkey.accept", params) { done(it.exceptionOrNull()) }
    }

    // ---------- Dossier et index ----------

    /**
     * Dossier des téléchargements (décision du 2026-11-08) : `Download/AuroDownloader` dans
     * le dossier public, écrit par des chemins ordinaires. Réglé au premier démarrage, ou
     * s'il a disparu ; un dossier choisi ensuite n'est pas remplacé.
     *
     * Le moteur n'a pas de dossier « Téléchargements » du système à prendre par défaut sous
     * Android : un ajout arrivé avant ce réglage serait refusé (premier démarrage par un
     * lien partagé, essai du 2026-11-09). Les ajouts attendent donc la fin de ce réglage
     * ([afterFolder]), réussi ou non.
     */
    private fun chooseFolder() {
        engine.call("settings.get") { reply ->
            val values = reply.getOrNull()?.optJSONObject("values")
            val current = values?.takeUnless { it.isNull("downloads.dir") }?.optString("downloads.dir")
            if (values == null || (!current.isNullOrEmpty() && File(current).isDirectory)) {
                folderSettled()
                return@call
            }
            val wanted = defaultFolder()
            if (!wanted.mkdirs() && !wanted.isDirectory) {
                Log.e(TAG, "dossier impossible à créer : $wanted")
            }
            setSetting("downloads.dir", wanted.path) { folderSettled() }
        }
    }

    // Fil principal seulement : les réponses du moteur y arrivent, et les ajouts en partent.
    private var folderReady = false
    private val waitingForFolder = mutableListOf<() -> Unit>()

    private fun afterFolder(action: () -> Unit) {
        if (folderReady) action() else waitingForFolder += action
    }

    private fun folderSettled() {
        folderReady = true
        val waiting = waitingForFolder.toList()
        waitingForFolder.clear()
        waiting.forEach { it() }
    }

    /** État du stockage partagé, pour le journal (aucun nom de fichier, SPEC 8.2). */
    private fun storageState(): String {
        val granted = { permission: String -> checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED }
        val legacy = if (Build.VERSION.SDK_INT == Build.VERSION_CODES.Q) {
            @Suppress("DEPRECATION")
            Environment.isExternalStorageLegacy().toString()
        } else {
            "-"
        }
        return "Android ${Build.VERSION.SDK_INT}, lecture ${granted(Manifest.permission.READ_EXTERNAL_STORAGE)}, " +
            "écriture ${granted(Manifest.permission.WRITE_EXTERNAL_STORAGE)}, ancien stockage $legacy, " +
            "état ${Environment.getExternalStorageState()}"
    }

    fun defaultFolder(): File =
        File(Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS), "AuroDownloader")

    // ---------- Comptes et réglages (phase 10, étape 2, SPEC §4.4) ----------

    /** Clés privées SSH copiées pour le moteur, qui ne lit pas un document. */
    private val keysDir: File get() = filesDir.resolve("keys")

    /**
     * Copie la clé privée choisie par le sélecteur dans le dossier privé de l'application,
     * sous un nom tiré au hasard ; [done] reçoit son chemin, sur le fil principal. Refusée
     * au-delà de 1 Mio (une clé en fait quelques Kio).
     */
    fun copyKey(uri: Uri, done: (Result<String>) -> Unit) {
        Thread {
            val result = runCatching {
                val bytes = contentResolver.openInputStream(uri)?.use { input ->
                    val out = java.io.ByteArrayOutputStream()
                    val buffer = ByteArray(16 * 1024)
                    while (true) {
                        val n = input.read(buffer)
                        if (n < 0) break
                        out.write(buffer, 0, n)
                        if (out.size() > MAX_KEY_FILE) error(getString(R.string.key_too_big))
                    }
                    out.toByteArray()
                } ?: error(getString(R.string.key_unreadable))
                if (bytes.isEmpty()) error(getString(R.string.key_unreadable))
                if (!keysDir.isDirectory && !keysDir.mkdirs()) error(getString(R.string.key_unreadable))
                val file = File(keysDir, java.util.UUID.randomUUID().toString())
                val tmp = File(keysDir, file.name + ".tmp")
                java.io.FileOutputStream(tmp).use { out ->
                    out.write(bytes)
                    out.fd.sync()
                }
                if (!tmp.renameTo(file)) {
                    tmp.delete()
                    error(getString(R.string.key_unreadable))
                }
                file.path
            }
            main.post { done(result) }
        }.start()
    }

    /** Efface une clé copiée par [copyKey] ; jamais un fichier hors de son dossier. */
    fun forgetKey(path: String?) {
        val file = File(path ?: return)
        if (file.parentFile?.canonicalPath == keysDir.canonicalPath) file.delete()
    }

    /** Une clé copiée par l'application (et non un chemin écrit ailleurs). */
    fun isCopiedKey(path: String?): Boolean =
        path != null && File(path).parentFile?.canonicalPath == keysDir.canonicalPath

    /**
     * Dossier des projets importés (SPEC §4.4) : celui des téléchargements, ou
     * `Download/AuroDownloader` si c'est une destination document ; créé au besoin.
     */
    fun projectDir(): String {
        val path = downloads.settings["downloads.dir"]?.toString()?.takeIf { tree.value == null && it.isNotEmpty() }
        val dir = path?.let(::File) ?: defaultFolder()
        if (!dir.isDirectory && !dir.mkdirs()) Log.e(TAG, "dossier des projets impossible à créer")
        return dir.path
    }

    /** Fichier de réglages choisi, en cours d'import : gardé quand l'écran se recrée. */
    val importing = mutableStateOf<ImportFile?>(null)

    /** Un fichier de réglages lu : son nom et son document. */
    data class ImportFile(val name: String, val document: JSONObject)

    /**
     * Secrets à saisir après le dernier import (`toEnter`), jamais dans le fichier ; listés
     * dans « Exporter et importer les réglages » jusqu'à leur saisie, ou la liste effacée ;
     * jamais gardés ailleurs qu'en mémoire.
     */
    val toEnter = mutableStateOf<List<ToEnter>>(emptyList())

    /** Le secret de [done] a été saisi : il quitte la liste. */
    fun entered(done: (ToEnter) -> Boolean) {
        toEnter.value = toEnter.value.filterNot(done)
    }

    /**
     * Lit un fichier de réglages choisi (16 Mio au plus, comme le moteur) hors du fil
     * principal ; [done] reçoit son nom et son document, ou la raison du refus.
     */
    fun readSettingsFile(uri: Uri, done: (Result<ImportFile>) -> Unit) {
        Thread {
            val result = runCatching {
                val bytes = contentResolver.openInputStream(uri)?.use { input ->
                    val out = java.io.ByteArrayOutputStream()
                    val buffer = ByteArray(64 * 1024)
                    while (true) {
                        val n = input.read(buffer)
                        if (n < 0) break
                        out.write(buffer, 0, n)
                        if (out.size() > MAX_SETTINGS_FILE) error(getString(R.string.import_too_big))
                    }
                    out.toByteArray()
                } ?: error(getString(R.string.import_unreadable))
                val document = runCatching { JSONObject(String(bytes, Charsets.UTF_8)) }
                    .getOrElse { error(getString(R.string.import_not_json)) }
                if (document.optString("format") != "aurodownloader-settings") error(getString(R.string.import_not_settings))
                if (document.optInt("version", 0) > 1) error(getString(R.string.import_newer))
                val name = runCatching {
                    contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                        if (c.moveToFirst()) c.getString(0) else null
                    }
                }.getOrNull() ?: uri.lastPathSegment ?: ""
                ImportFile(name, document)
            }
            main.post { done(result) }
        }.start()
    }

    /** Écrit le document exporté dans le fichier créé par le sélecteur, hors du fil principal. */
    fun writeSettingsFile(uri: Uri, document: JSONObject, done: (Throwable?) -> Unit) {
        Thread {
            val error = runCatching {
                // « wt » remplace un fichier existant ; certains fournisseurs ne connaissent que « w ».
                val out = runCatching { contentResolver.openOutputStream(uri, "wt") }.getOrNull()
                    ?: contentResolver.openOutputStream(uri, "w")
                    ?: error(getString(R.string.export_unwritable))
                out.use { it.write(document.toString(2).toByteArray(Charsets.UTF_8)) }
            }.exceptionOrNull()
            main.post { done(error) }
        }.start()
    }

    /** Version de l'application (« À propos »). */
    fun appVersion(): String =
        runCatching { packageManager.getPackageInfo(packageName, 0).versionName }.getOrNull() ?: "?"

    // ---------- Choix d'un dossier (décisions de l'utilisateur du 2026-12-02 et du 2026-12-13) ----------
    //
    // Le sélecteur de dossiers du système (`ACTION_OPEN_DOCUMENT_TREE`) choisit ; le moteur
    // écrit par chemins ordinaires, sans permission spéciale. Android ne le permet que dans
    // certains dossiers (sous « Download » et « Documents ») : un essai d'écriture le
    // vérifie. Tout autre dossier (carte SD, Nextcloud, Google Drive…) devient une
    // destination document (SPEC §7.5 bis) : l'application garde sa permission et son nom
    // lisible ; le moteur télécharge dans le dossier d'attente puis copie le fichier.

    private val folderPrefs by lazy { getSharedPreferences("folder", Context.MODE_PRIVATE) }

    /** Avis à montrer une fois : coffre des secrets mis de côté (SPEC §4.4). */
    private val noticePrefs by lazy { getSharedPreferences("notices", Context.MODE_PRIVATE) }

    /** Vrai tant que l'avis du coffre mis de côté n'a pas été lu. */
    val vaultNotice = mutableStateOf(false)

    /**
     * La clé du coffre n'a pas pu être lue : secrets en mémoire pour cette fois, rien n'est
     * effacé (SPEC §4.4). Les Réglages le disent.
     */
    val vaultUnavailable = mutableStateOf(false)

    /** Coffre vide au prochain démarrage, à la demande de l'utilisateur ; faux si refusé. */
    fun resetVault(): Boolean = VaultKey().reset(this)

    /** L'avis du coffre mis de côté a été lu : il ne revient plus. */
    fun vaultNoticeRead() {
        noticePrefs.edit().remove(VAULT_SET_ASIDE).apply()
        vaultNotice.value = false
    }

    /**
     * Destination document des réglages (préférence de l'application, le moteur ne garde
     * que `downloads.dir`) ; `null` : le dossier `downloads.dir`.
     */
    val tree = mutableStateOf<Destination.Tree?>(null)

    private fun loadTree() {
        val uri = folderPrefs.getString("tree", null)
        val label = folderPrefs.getString("label", null)
        tree.value = if (uri != null && label != null) Destination.Tree(uri, label) else null
    }

    /** Fait de la destination document [chosen] celle des nouveaux téléchargements. */
    fun setTree(chosen: Destination.Tree) {
        folderPrefs.edit().putString("tree", chosen.uri).putString("label", chosen.label).apply()
        tree.value = chosen
    }

    private fun clearTree() {
        folderPrefs.edit().remove("tree").remove("label").apply()
        tree.value = null
    }

    /** Le dossier des nouveaux téléchargements, tel que l'interface le montre. */
    fun folderLabel(): String = tree.value?.label ?: downloads.settings["downloads.dir"]?.toString() ?: ""

    /**
     * Chemin du dossier qu'un arbre du sélecteur désigne ; `null` si son fournisseur n'est
     * pas le stockage de l'appareil (Google Drive…) ou ne dit pas où il est.
     */
    fun folderOf(tree: Uri): File? {
        val id = runCatching { DocumentsContract.getTreeDocumentId(tree) }.getOrNull() ?: return null
        return when (tree.authority) {
            EXTERNAL_STORAGE -> {
                val root = volumeRoot(id.substringBefore(':')) ?: return null
                val relative = id.substringAfter(':', "")
                if (relative.isEmpty()) root else File(root, relative)
            }
            DOWNLOADS_PROVIDER -> when {
                id.startsWith("raw:") -> File(id.removePrefix("raw:"))
                id == "downloads" -> Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
                else -> null
            }
            else -> null
        }
    }

    /** Racine d'un volume du stockage partagé : `primary`, ou l'identifiant d'une carte SD. */
    private fun volumeRoot(volume: String): File? {
        @Suppress("DEPRECATION")
        if (volume.equals("primary", ignoreCase = true)) return Environment.getExternalStorageDirectory()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            val storage = getSystemService(StorageManager::class.java)
            return storage.storageVolumes.firstOrNull { it.uuid.equals(volume, ignoreCase = true) }?.directory
        }
        return File("/storage", volume).takeIf { it.isDirectory }
    }

    /**
     * Où le sélecteur s'ouvre : le dossier [path] s'il est sur la mémoire de l'appareil
     * (fournisseur du stockage, d'où un chemin se déduit), sinon `null`.
     */
    fun pickerStart(path: String?): Uri? {
        @Suppress("DEPRECATION")
        val root = Environment.getExternalStorageDirectory().path
        if (path == null || !(path == root || path.startsWith("$root/"))) return null
        return DocumentsContract.buildDocumentUri(EXTERNAL_STORAGE, "primary:" + path.removePrefix(root).trimStart('/'))
    }

    /**
     * Le dossier choisi par le sélecteur, s'il est accepté. Un dossier par chemin : chemin
     * connu, créé au besoin, et un fichier `.part` d'essai écrit puis effacé (Android refuse
     * ailleurs que sous « Download » et « Documents », et le type d'un `.part` hors de ces
     * dossiers). Sinon une destination document (SPEC §7.5 bis) : dossier où le fournisseur
     * accepte de nouveaux fichiers, sa permission gardée. Hors du fil principal ; [done]
     * reçoit la destination ou la raison du refus, sur le fil principal.
     */
    fun acceptFolder(tree: Uri, done: (Result<Destination>) -> Unit) {
        val dir = folderOf(tree)
        Thread {
            val result = runCatching<Destination> {
                when {
                    dir != null && writable(dir) -> Destination.Folder(dir.path)
                    !documents -> error(getString(if (dir == null) R.string.folder_unknown else R.string.folder_refused))
                    else -> documentTree(tree)
                }
            }
            main.post { done(result) }
        }.start()
    }

    /** Le dossier [dir] existe ou se crée, et un `.part` d'essai s'y écrit. */
    private fun writable(dir: File): Boolean {
        if (!dir.isDirectory && !dir.mkdirs()) return false
        val probe = File(dir, ".auro-essai-${System.nanoTime()}.part")
        return try {
            probe.writeBytes(ByteArray(1))
            true
        } catch (e: Exception) {
            false
        } finally {
            probe.delete()
        }
    }

    /**
     * Destination document d'un arbre du sélecteur : le fournisseur doit y accepter de
     * nouveaux fichiers ; la permission de lecture et d'écriture est gardée entre les
     * démarrages (une tâche en cours en a besoin jusqu'à sa copie, et « Ouvrir » ensuite).
     */
    private fun documentTree(tree: Uri): Destination.Tree {
        val id = runCatching { DocumentsContract.getTreeDocumentId(tree) }.getOrNull()
            ?: error(getString(R.string.folder_unknown))
        val folder = DocumentsContract.buildDocumentUriUsingTree(tree, id)
        val columns = arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME, DocumentsContract.Document.COLUMN_FLAGS)
        val (name, flags) = runCatching {
            contentResolver.query(folder, columns, null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) (cursor.getString(0) ?: "") to cursor.getInt(1) else null
            }
        }.getOrNull() ?: error(getString(R.string.folder_unreadable))
        if (flags and DocumentsContract.Document.FLAG_DIR_SUPPORTS_CREATE == 0) error(getString(R.string.folder_read_only))
        runCatching {
            contentResolver.takePersistableUriPermission(
                tree,
                Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION,
            )
        }.onFailure { error(getString(R.string.folder_unreadable)) }
        return Destination.Tree(tree.toString(), treeLabel(tree, id, name))
    }

    /**
     * Nom lisible d'un emplacement (200 caractères au plus, protocole) : l'emplacement
     * (« Carte SD », ou le nom du fournisseur : « Drive », « Nextcloud ») et le dossier ;
     * l'emplacement seul pour la racine d'un volume.
     */
    private fun treeLabel(tree: Uri, id: String, name: String): String {
        val place = if (tree.authority == NativeEngine.EXTERNAL_STORAGE) {
            val volume = id.substringBefore(':')
            val storage = getSystemService(StorageManager::class.java)
            val found = if (volume.equals("primary", ignoreCase = true)) {
                storage.primaryStorageVolume
            } else {
                storage.storageVolumes.firstOrNull { it.uuid.equals(volume, ignoreCase = true) }
            }
            if (id.substringAfter(':', "").isEmpty()) return clean(found?.getDescription(this) ?: name)
            found?.getDescription(this)
        } else {
            tree.authority?.let { packageManager.resolveContentProvider(it, 0)?.loadLabel(packageManager)?.toString() }
        }
        return clean(if (place.isNullOrBlank()) name else "$place › $name")
    }

    private fun clean(label: String): String =
        label.filterNot { it.isISOControl() }.trim().ifEmpty { "?" }.take(200)

    /** Règle le dossier des nouveaux téléchargements (`downloads.dir`), dossier par chemin. */
    fun setFolder(path: String, done: (Throwable?) -> Unit) {
        clearTree()
        setSetting("downloads.dir", path, done)
    }

    /** Revient au dossier par défaut, `Download/AuroDownloader`, recréé au besoin. */
    fun resetFolder(done: (Throwable?) -> Unit) {
        val dir = defaultFolder()
        if (!dir.mkdirs() && !dir.isDirectory) Log.e(TAG, "dossier par défaut impossible à créer")
        setFolder(dir.path, done)
    }

    /**
     * Un fichier écrit par son chemin n'entre pas de lui-même dans l'index des fichiers
     * d'Android (MediaStore) : sans cela, il manque aux recherches et aux fichiers récents
     * de l'application Fichiers.
     */
    private fun index(task: Task) {
        // Une destination document : le fournisseur tient son propre index.
        if (task.exportLabel != null) return
        val name = task.fileName ?: return
        val top = File(task.destDir, name)
        // Torrent à plusieurs fichiers : un dossier, dont chaque fichier s'indexe.
        val paths = if (top.isDirectory) {
            top.walkTopDown().filter { it.isFile && !it.name.endsWith(".part") }.map { it.path }.toList()
        } else {
            listOf(top.path)
        }
        if (paths.isEmpty()) return
        // Jamais de chemin dans le journal du système (lisible par adb, rapports de bogue) :
        // l'identifiant de la tâche seulement (audit C25).
        scan(paths, beginIndexing()) { uri ->
            Log.i(TAG, "indexé : tâche ${task.id}, ${if (uri != null) "ok" else "échec"}")
        }
    }

    /**
     * Annonces à l'index d'Android pas encore finies. La protection d'arrière-plan déjà en
     * place dure jusque-là (`Background.refresh`) : à l'essai réel du 2026-12-23, l'application
     * retirée des récentes pendant une extraction, Android l'arrêtait dès la fin de l'extraction
     * (fin de la protection), avant l'indexation. Fil principal seulement.
     */
    var indexing = 0
        private set

    /**
     * Compte une indexation qui commence ; rend la fonction qui la finit (une fois, au plus
     * tard après [INDEX_WAIT_MS]). Appelée sur le fil principal par `onCompleted` ou
     * `onExtracted`, avant que `Background` ne recalcule la protection.
     */
    private fun beginIndexing(): () -> Unit {
        indexing++
        var ended = false
        val end = {
            main.post {
                if (!ended) {
                    ended = true
                    indexing--
                    background.refresh()
                }
            }
            Unit
        }
        main.postDelayed({ end() }, INDEX_WAIT_MS)
        return end
    }

    /** Annonce [paths] à l'index ; [end] quand Android a répondu pour chacun. */
    private fun scan(paths: List<String>, end: () -> Unit, each: (Uri?) -> Unit = {}) {
        if (paths.isEmpty()) return end()
        val left = java.util.concurrent.atomic.AtomicInteger(paths.size)
        MediaScannerConnection.scanFile(this, paths.toTypedArray(), null) { _, uri ->
            each(uri)
            if (left.decrementAndGet() == 0) end()
        }
    }

    /**
     * Fichiers d'une extraction finie dans un dossier ordinaire, annoncés à l'index d'Android
     * comme un téléchargement fini (SPEC §7.28, lot 5) ; un document est indexé par son
     * fournisseur. Hors du fil principal : un dossier extrait peut compter des milliers de
     * fichiers.
     */
    private fun indexExtraction(extraction: Extraction) {
        val path = extraction.path ?: return
        if (extraction.inDocument) return
        val end = beginIndexing()
        Thread {
            val top = File(path)
            val files = if (top.isDirectory) {
                top.walkTopDown().filter { it.isFile }.map { it.path }.toList()
            } else {
                listOf(top.path)
            }
            // Le dossier caché de l'extraction, renommé à la fin : Android en garde la trace
            // sous l'ancien nom tant qu'on ne lui dit pas qu'il n'existe plus (essai réel du
            // 2026-12-23).
            val staging = File(top.parentFile, ".auro-extract-${extraction.id}").path
            // Jamais de chemin dans le journal du système : l'identifiant seulement.
            scan(files + staging, {
                Log.i(TAG, "extraction ${extraction.id} indexée : ${files.size} fichier(s)")
                end()
            })
        }.start()
    }

    private val main = Handler(Looper.getMainLooper())

    companion object {
        const val TAG = "AuroDownloader"
        /** Préférence : coffre des secrets mis de côté, avis pas encore lu (SPEC §4.4). */
        private const val VAULT_SET_ASIDE = "vaultSetAside"
        /** Fournisseurs du sélecteur dont un dossier se traduit en chemin. */
        private const val EXTERNAL_STORAGE = "com.android.externalstorage.documents"
        private const val DOWNLOADS_PROVIDER = "com.android.providers.downloads.documents"

        /** Plus gros fichier `.torrent` lu : celui du moteur, comparé par les tests de
         *  l'application de bureau (`opened.rs`, audit C29). */
        const val MAX_TORRENT_FILE = 16 * 1024 * 1024

        /** Attente la plus longue des réponses de l'index d'Android (`beginIndexing`). */
        private const val INDEX_WAIT_MS = 120_000L

        /** Plus gros fichier de réglages lu : la limite du moteur (`settings.import`). */
        const val MAX_SETTINGS_FILE = 16 * 1024 * 1024

        /** Plus grosse clé privée copiée. */
        const val MAX_KEY_FILE = 1024 * 1024
    }
}
