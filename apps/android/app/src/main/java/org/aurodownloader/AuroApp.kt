package org.aurodownloader

import android.Manifest
import android.app.Application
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
import org.aurodownloader.engine.Downloads
import org.aurodownloader.engine.EngineClient
import org.aurodownloader.engine.NativeEngine
import org.aurodownloader.engine.Task
import org.aurodownloader.engine.TorrentFile
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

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

    override fun onCreate() {
        super.onCreate()
        val reason = NativeEngine.start(this, filesDir.resolve("auro.db").path)
        if (reason.isNotEmpty()) {
            failure = reason
            Log.e(TAG, "moteur non démarré : $reason")
            return
        }
        engine = EngineClient()
        downloads = Downloads(engine)
        background = Background(this)
        downloads.onCompleted = { task ->
            index(task)
            if (!background.visible) background.notifyEnd(task, failed = false)
        }
        chooseFolder()
    }

    val running get() = failure == null

    // ---------- Actions ----------

    /**
     * Ajoute un téléchargement ; [done] reçoit l'erreur du moteur, ou `null`. Attend que le
     * dossier soit réglé ([chooseFolder]) : avant, le moteur n'a pas de dossier où écrire.
     */
    fun add(url: String, destDir: String? = null, done: (Throwable?) -> Unit = {}) {
        addSource(JSONObject().put("url", url.trim()), destDir, done)
    }

    /** Ajoute un fichier `.torrent` (son contenu, envoyé en base64, SPEC §7.16). */
    fun addTorrent(bytes: ByteArray, destDir: String? = null, done: (Throwable?) -> Unit = {}) {
        addSource(JSONObject().put("torrent", Base64.encodeToString(bytes, Base64.NO_WRAP)), destDir, done)
    }

    /** `task.add` d'une source ; [destDir] : dossier choisi pour ce téléchargement, sinon celui des réglages. */
    private fun addSource(source: JSONObject, destDir: String?, done: (Throwable?) -> Unit) {
        val params = JSONObject().put("sources", JSONArray().put(source))
        if (destDir != null) params.put("destDir", destDir)
        afterFolder {
            val send = { engine.call("task.add", params) { done(it.exceptionOrNull()) } }
            if (destDir == null) ensureDefaultFolder(send) else send()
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
     * Lit un fichier `.torrent` choisi ou ouvert (`content:` ou `file:`) hors du fil
     * principal ; une adresse `http(s)` est lue par le moteur (`torrent.fetch`), qui suit son
     * proxy et « Wi-Fi seulement » (audit C16). [done] reçoit son contenu, sur le fil
     * principal. Refusé au-delà de 16 Mio, ou s'il ne commence pas comme un dictionnaire
     * bencode (une page d'erreur, par exemple).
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
                if (bytes.isEmpty() || bytes[0] != 'd'.code.toByte()) error(getString(R.string.torrent_invalid))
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

    // ---------- Choix d'un dossier (décision de l'utilisateur du 2026-12-02) ----------
    //
    // Le sélecteur de dossiers du système (`ACTION_OPEN_DOCUMENT_TREE`) choisit ; le moteur
    // écrit toujours par chemins ordinaires, sans permission spéciale. Android ne le permet
    // que dans certains dossiers (sous « Download » et « Documents ») : un essai d'écriture
    // le vérifie avant d'accepter le dossier.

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
     * Le dossier choisi par le sélecteur, s'il est accepté : chemin connu, créé au besoin,
     * et un fichier `.part` d'essai écrit puis effacé (Android refuse ailleurs que sous
     * « Download » et « Documents », et le type d'un `.part` hors de ces dossiers). Hors du
     * fil principal ; [done] reçoit le chemin ou la raison du refus, sur le fil principal.
     */
    fun acceptFolder(tree: Uri, done: (Result<String>) -> Unit) {
        val dir = folderOf(tree)
        if (dir == null) {
            done(Result.failure(Exception(getString(R.string.folder_unknown))))
            return
        }
        Thread {
            val result = runCatching {
                if (!dir.isDirectory && !dir.mkdirs()) error(getString(R.string.folder_refused))
                val probe = File(dir, ".auro-essai-${System.nanoTime()}.part")
                try {
                    probe.writeBytes(ByteArray(1))
                } catch (e: Exception) {
                    error(getString(R.string.folder_refused))
                } finally {
                    probe.delete()
                }
                dir.path
            }
            main.post { done(result) }
        }.start()
    }

    /** Règle le dossier des nouveaux téléchargements (`downloads.dir`). */
    fun setFolder(path: String, done: (Throwable?) -> Unit) = setSetting("downloads.dir", path, done)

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
        MediaScannerConnection.scanFile(this, paths.toTypedArray(), null) { _, uri ->
            Log.i(TAG, "indexé : tâche ${task.id}, ${if (uri != null) "ok" else "échec"}")
        }
    }

    private val main = Handler(Looper.getMainLooper())

    companion object {
        const val TAG = "AuroDownloader"
        /** Fournisseurs du sélecteur dont un dossier se traduit en chemin. */
        private const val EXTERNAL_STORAGE = "com.android.externalstorage.documents"
        private const val DOWNLOADS_PROVIDER = "com.android.providers.downloads.documents"

        /** Plus gros fichier `.torrent` lu : celui du moteur, comparé par les tests de
         *  l'application de bureau (`opened.rs`, audit C29). */
        const val MAX_TORRENT_FILE = 16 * 1024 * 1024
    }
}
