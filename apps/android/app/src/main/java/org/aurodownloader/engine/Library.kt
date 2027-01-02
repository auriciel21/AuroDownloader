package org.aurodownloader.engine

import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import org.json.JSONArray
import org.json.JSONObject

/**
 * Fichiers d'un torrent ou d'une copie de site qui répondent à la recherche (SPEC §7.37) :
 * leur nombre, et les chemins des trois premiers au plus.
 */
data class Inside(val count: Int, val names: List<String>) {
    /** Nom du premier fichier trouvé, sans ses dossiers. */
    val first get() = names.first().substringAfterLast('/')

    companion object {
        /** Champ `inside` d'une entrée ; `null` : trouvée autrement, ou rien à montrer. */
        fun fieldOf(json: JSONObject): Inside? {
            val inside = json.optJSONObject("inside") ?: return null
            val list = inside.optJSONArray("names") ?: return null
            val names = (0 until list.length()).map { list.optString(it) }.filter { it.isNotEmpty() }
            if (names.isEmpty()) return null
            return Inside(maxOf(inside.optInt("count"), names.size), names)
        }
    }
}

/**
 * Une entrée de la bibliothèque (`history.list`, SPEC §6.5 et §7.23) : un téléchargement
 * fini, gardé après le retrait de sa tâche.
 */
data class HistoryEntry(
    val id: String,
    val taskId: String?,
    val name: String,
    /** Chemin du fichier, ou adresse `content://` d'un document (SPEC §7.5 bis). */
    val finalPath: String?,
    val totalBytes: Long?,
    val host: String?,
    /** `completed`, `failed` ou `cancelled`. */
    val finalState: String,
    val sha256: String?,
    val finishedAt: Long,
    val url: String?,
    val pageUrl: String?,
    val tags: List<String>,
    val note: String?,
    /** `http`, `torrent`, `media`, `site`, ou `null` (entrée ancienne). */
    val kind: String?,
    /** Fichier encore là (vrai), introuvable (faux), inconnu ou sans fichier (`null`). */
    val present: Boolean?,
    /** Verdict de l'antivirus (SPEC §7.26) : `clean`, `suspect`, `error`, `pending`. */
    val scanState: String?,
    /** Nom de la menace, ou raison d'une erreur d'analyse. */
    val scanDetail: String?,
    /** Dernière extraction de l'archive (SPEC §7.28), ou `null`. */
    val extract: Extraction? = null,
    /** Fichiers contenus qui répondent à la recherche, sinon `null`. */
    val inside: Inside? = null,
) {
    val isSuspect get() = scanState == "suspect"
    val isDocument get() = finalPath?.startsWith("content://") == true

    /** Un fichier qu'on peut ouvrir ou partager : là, jamais suspect, pas une copie de site. */
    val canOpen get() = finalPath != null && present == true && !isSuspect && kind != "site"

    /** Page d'origine : `http` ou `https` seulement. */
    val page: String?
        get() = pageUrl?.takeIf { it.startsWith("http://", true) || it.startsWith("https://", true) }

    /**
     * Retélécharger (comme `redoParams` de `ui/src/model.js`) : l'adresse d'origine d'un
     * fichier HTTP(S), FTP, SFTP ou d'un torrent ; jamais une vidéo ni une copie de site,
     * qu'Android ne télécharge pas.
     */
    val canRedo get() = url != null && (kind == null || kind == "http" || kind == "torrent")

    companion object {
        fun from(json: JSONObject): HistoryEntry {
            val scan = json.optJSONObject("scan")
            val tags = json.optJSONArray("tags") ?: JSONArray()
            return HistoryEntry(
                id = json.getString("historyId"),
                taskId = json.text("taskId"),
                name = json.text("displayName") ?: json.getString("historyId"),
                finalPath = json.text("finalPath"),
                totalBytes = if (json.isNull("totalBytes")) null else json.optLong("totalBytes"),
                host = json.text("sourceHost"),
                finalState = json.optString("finalState"),
                sha256 = json.text("sha256"),
                finishedAt = json.optLong("finishedAt"),
                url = json.text("url"),
                pageUrl = json.text("pageUrl"),
                tags = (0 until tags.length()).map { tags.optString(it) }.filter { it.isNotEmpty() },
                note = json.text("note"),
                kind = json.text("kind"),
                present = if (json.has("present") && !json.isNull("present")) json.optBoolean("present") else null,
                scanState = scan?.text("state"),
                scanDetail = scan?.text("detail"),
                extract = Extraction.fieldOf(json),
                inside = Inside.fieldOf(json),
            )
        }

        private fun JSONObject.text(key: String): String? =
            if (has(key) && !isNull(key)) optString(key).takeIf { it.isNotEmpty() } else null
    }
}

/** Rapport de VirusTotal sur l'empreinte d'un fichier (`scan.virustotal`, SPEC §7.26). */
data class VirusTotalReport(
    val found: Boolean,
    val malicious: Int,
    val suspicious: Int,
    val total: Int,
    val lastAnalysis: Long?,
    /** Page du rapport, HTTPS seulement ; `null` pour un fichier inconnu. */
    val link: String?,
) {
    companion object {
        fun from(json: JSONObject): VirusTotalReport {
            val malicious = json.optInt("malicious")
            val suspicious = json.optInt("suspicious")
            return VirusTotalReport(
                found = json.optBoolean("found"),
                malicious = malicious,
                suspicious = suspicious,
                total = malicious + suspicious + json.optInt("harmless") + json.optInt("undetected"),
                lastAnalysis = json.long("lastAnalysis"),
                link = json.text("link")?.takeIf { it.startsWith("https://") },
            )
        }
    }
}

/** Types de fichier des puces (ceux des règles, SPEC §7.21, sans « autres »). */
val LIBRARY_TYPES = listOf("video", "music", "documents", "compressed", "images", "programs")

/** Périodes des puces, en jours. */
val LIBRARY_PERIODS = listOf(7, 30, 365)

/**
 * Filtres de `history.list` et `history.stats` : la recherche à syntaxe, lue par le moteur
 * (pas de lecteur en Kotlin, SPEC §7.23), un type et une période au plus ; [now] : l'heure
 * de la demande, en millisecondes.
 */
fun libraryParams(search: String, type: String?, days: Int?, now: Long): JSONObject {
    val params = JSONObject()
    val text = search.trim()
    if (text.isNotEmpty()) params.put("search", text)
    if (type != null) params.put("types", JSONArray().put(type))
    if (days != null) params.put("after", now - days * 86_400_000L)
    return params
}

/** Une ligne des statistiques (`history.stats`) : son libellé brut (mois, type, site). */
data class StatsRow(val key: String?, val other: Boolean, val count: Long, val bytes: Long, val bytesPerSecond: Long?) {
    companion object {
        fun from(json: JSONObject, key: String): StatsRow = StatsRow(
            key = if (json.isNull(key)) null else json.optString(key),
            other = json.optBoolean("other"),
            count = json.optLong("count"),
            bytes = json.optLong("bytes"),
            bytesPerSecond = if (json.isNull("bytesPerSecond")) null else json.optLong("bytesPerSecond"),
        )
    }
}

/** Statistiques de la bibliothèque, sur la recherche et les puces en cours. */
data class LibraryStats(val total: StatsRow, val months: List<StatsRow>, val types: List<StatsRow>, val sites: List<StatsRow>) {
    companion object {
        fun from(json: JSONObject): LibraryStats {
            fun rows(name: String, key: String): List<StatsRow> {
                val list = json.optJSONArray(name) ?: JSONArray()
                return (0 until list.length()).map { StatsRow.from(list.getJSONObject(it), key) }
            }
            return LibraryStats(
                total = StatsRow.from(json.optJSONObject("total") ?: JSONObject(), "month"),
                months = rows("months", "month"),
                types = rows("types", "type"),
                sites = rows("sites", "host"),
            )
        }
    }
}

/**
 * La bibliothèque telle que l'écran la montre : recherche et puces, entrées lues par pages
 * de 50 au fil du défilement. Fil principal seulement (réponses du moteur, Compose).
 */
class Library(private val engine: EngineClient) {
    val search = mutableStateOf("")
    val type = mutableStateOf<String?>(null)
    val days = mutableStateOf<Int?>(null)
    val entries = mutableStateListOf<HistoryEntry>()
    val loading = mutableStateOf(false)
    val loaded = mutableStateOf(false)
    /** Refus du moteur à la dernière lecture (recherche mal écrite…), sinon vide. */
    val error = mutableStateOf("")
    private var cursor: String? = null
    private var generation = 0

    /** Recherche et puces de la dernière lecture (`null` : à relire). */
    var loadedKey: String? = null

    val hasMore get() = cursor != null

    fun params(now: Long = System.currentTimeMillis()) = libraryParams(search.value, type.value, days.value, now)

    /** Relit la première page (recherche ou puces changées, retour à l'écran). */
    fun reload() {
        val asked = ++generation
        loading.value = true
        engine.call("history.list", params().put("limit", PAGE)) { reply ->
            if (asked != generation) return@call
            loading.value = false
            loaded.value = true
            reply.fold(
                { page ->
                    entries.clear()
                    entries.addAll(page.entries())
                    cursor = page.next()
                    error.value = ""
                },
                {
                    entries.clear()
                    cursor = null
                    error.value = it.message ?: ""
                },
            )
        }
    }

    /** Page suivante, si elle existe et qu'aucune lecture n'est en cours. */
    fun more() {
        val from = cursor ?: return
        if (loading.value) return
        val asked = generation
        loading.value = true
        engine.call("history.list", params().put("limit", PAGE).put("cursor", from)) { reply ->
            if (asked != generation) return@call
            loading.value = false
            reply.onSuccess { page ->
                val known = entries.map { it.id }.toSet()
                entries.addAll(page.entries().filter { it.id !in known })
                cursor = page.next()
            }
        }
    }

    fun find(id: String): HistoryEntry? = entries.firstOrNull { it.id == id }

    /**
     * Remplace une entrée relue (tags, note, fichier effacé) ; relue sans la recherche, elle
     * garde les fichiers contenus que celle-ci avait trouvés.
     */
    fun replace(entry: HistoryEntry) {
        val i = entries.indexOfFirst { it.id == entry.id }
        if (i >= 0) entries[i] = entry.copy(inside = entry.inside ?: entries[i].inside)
    }

    fun forget(id: String) {
        entries.removeAll { it.id == id }
    }

    private fun JSONObject.entries(): List<HistoryEntry> {
        val items = optJSONArray("items") ?: JSONArray()
        return (0 until items.length()).map { HistoryEntry.from(items.getJSONObject(it)) }
    }

    private fun JSONObject.next(): String? = if (isNull("nextCursor")) null else optString("nextCursor").takeIf { it.isNotEmpty() }

    companion object {
        const val PAGE = 50
    }
}
