package org.aurodownloader.engine

import org.json.JSONArray
import org.json.JSONObject
import java.net.URI

/**
 * Projets sous Android (phase 10, étape 2, SPEC §4.4 et §7.18 quater) : la liste vient de
 * [Downloads] (instantané et `project.updated`) ; ici, les actions et les paramètres de
 * `project.set` lus de l'éditeur.
 */

/** Nom d'un projet : 100 caractères au plus (`scheduler::projects`, `MAX_PROJECT_NAME` de la page). */
const val MAX_PROJECT_NAME = 100

/** Pages lues au plus par passage d'un nouveau projet (valeur du champ de la page). */
const val DEFAULT_PROJECT_PAGES = 200

/** Éléments d'un flux pris au premier passage : 5 par défaut, 100 au plus. */
const val DEFAULT_FEED_FIRST = 5
const val MAX_FEED_FIRST = 100

/** Intervalle d'un programme, en minutes : 15 minutes à 7 jours. */
const val MIN_EVERY = 15
const val MAX_EVERY = 7 * 24 * 60

/**
 * Pages à ne pas ouvrir, par défaut, comme `linkscan::crawl::DEFAULT_EXCLUDE` (comparé par
 * `linkscan::crawl::tests`).
 */
const val DEFAULT_EXCLUDE = "(?i)logout|signout|deconnexion|déconnexion|[?&;]C=[NMSD][;&]O=[AD]"

/**
 * Extensions de chaque type de fichier, recopiées de `ui/src/model.js` (`EXTENSIONS`) et
 * comparées par `rules::tests` ; l'ordre des puces est celui de la bibliothèque.
 */
val TYPE_EXTENSIONS = mapOf(
    "compressed" to "7z ace arj bz2 cab gz lz lzma rar tar tbz2 tgz txz xz z zip zst",
    "documents" to "chm csv djvu doc docx epub md mobi odp ods odt pdf pps ppt pptx rtf txt xls xlsx",
    "images" to "avif bmp gif heic ico jpeg jpg png psd svg tif tiff webp",
    "music" to "aac aif aiff alac ape flac m4a mid mp3 mpa oga opus ra wav wma",
    "programs" to "apk appimage appx bat deb dmg exe flatpak img iso jar msi msix msu pkg rpm run sh snap",
    "video" to "3gp asf avi flv m2ts m4v mkv mov mp4 mpe mpeg mpg ogv qt rm rmvb ts vob webm wmv",
)

/** Programme d'un projet : à heure fixe (`time`, jours de 1 à 7 ; aucun : une fois), ou à intervalle (`every`, minutes). */
data class ProjectSchedule(val time: String?, val days: List<Int>, val every: Int?) {
    fun json(): JSONObject = if (every != null) {
        JSONObject().put("every", every)
    } else {
        JSONObject().put("time", time).put("days", JSONArray(days))
    }

    companion object {
        fun from(o: JSONObject?): ProjectSchedule? {
            if (o == null) return null
            if (o.has("every")) return ProjectSchedule(null, emptyList(), o.optInt("every"))
            val days = o.optJSONArray("days") ?: JSONArray()
            return ProjectSchedule(o.optString("time"), (0 until days.length()).map { days.optInt(it) }, null)
        }
    }
}

/**
 * Un projet du moteur, tel quel : [raw] garde ce que l'éditeur ne montre pas, rendu à
 * `project.set` quand on le modifie (expression, tailles, dossier, file…).
 */
class Project(val raw: JSONObject) {
    val id: String get() = raw.optString("projectId")
    val name: String get() = raw.optString("name")
    val pageUrl: String get() = raw.optString("pageUrl")
    val isFeed: Boolean get() = raw.optString("kind") == "feed"
    val copySite: Boolean get() = raw.optBoolean("copySite")
    /** Abonnement vidéo : yt-dlp, absent sous Android (SPEC §4.4). */
    val videos: Boolean get() = raw.optString("feedMode") == "videos"
    val paused: Boolean get() = raw.optBoolean("paused")
    val schedule: ProjectSchedule? get() = ProjectSchedule.from(raw.optJSONObject("schedule"))
    val nextRunAt: Long? get() = raw.long("nextRunAt")
    val lastRunAt: Long? get() = raw.long("lastRunAt")
    val taskId: String? get() = raw.text("taskId")
    val destDir: String? get() = raw.text("destDir")
    val depth: Int get() = raw.optInt("depth", 1)
    val newOnly: Boolean get() = raw.optBoolean("newOnly")
    val firstItems: Int get() = if (raw.isNull("firstItems")) DEFAULT_FEED_FIRST else raw.optInt("firstItems")
    val extensions: List<String>
        get() {
            val list = raw.optJSONObject("filters")?.optJSONArray("extensions") ?: return emptyList()
            return (0 until list.length()).map { list.optString(it) }
        }
    private val feed: JSONObject? get() = raw.optJSONObject("feed")
    val feedFound: Int? get() = feed?.takeUnless { it.isNull("found") }?.optInt("found")
    val feedError: String? get() = feed?.text("error")
    val feedCheckedAt: Long? get() = feed?.long("checkedAt")

    /** Copie complète d'un site, ou abonnement vidéo : faits au bureau, sans éditeur ici. */
    val editable: Boolean get() = !copySite && !videos

    /** Lecture d'un flux lancée et pas encore finie (`feedPass` de la page). */
    val feedReading: Boolean
        get() {
            val run = lastRunAt ?: return false
            val checked = feedCheckedAt
            return isFeed && (checked == null || checked < run)
        }
}

/** Ordre de la liste : par nom, sans casse. */
fun sortedProjects(projects: Collection<Project>): List<Project> =
    projects.sortedWith(compareBy<Project> { it.name.lowercase() }.thenBy { it.id })

/** Extensions écrites dans un champ : séparées par des virgules ou des espaces, sans point, en minuscules, sans doublon. */
fun splitExtensions(text: String): List<String> =
    text.split(Regex("[\\s,;]+")).map { it.trim().trimStart('.').lowercase() }.filter { it.isNotEmpty() }.distinct()

/** Les types dont toutes les extensions sont dans [extensions], et les extensions qui restent. */
fun typesOf(extensions: List<String>): Pair<Set<String>, List<String>> {
    val wanted = extensions.toSet()
    val types = TYPE_EXTENSIONS.filterValues { list -> list.split(" ").all { it in wanted } }.keys
    val covered = types.flatMap { TYPE_EXTENSIONS.getValue(it).split(" ") }.toSet()
    return types to extensions.filter { it !in covered }
}

/** Extensions des types cochés, puis celles écrites à la main. */
fun extensionsOf(types: Set<String>, extra: String): List<String> =
    (TYPE_EXTENSIONS.filterKeys { it in types }.values.flatMap { it.split(" ") } + splitExtensions(extra)).distinct()

/**
 * Sous-dossier d'un nouveau projet, à son nom : caractères refusés par un système de fichiers
 * (`/ \ : * ? " < > |`, contrôles) remplacés par `_`, sans point ni espace aux bouts.
 */
fun folderName(name: String): String {
    val cleaned = name.map { c -> if (c < ' ' || c in "/\\:*?\"<>|") '_' else c }.joinToString("")
        .trim(' ', '.')
    return cleaned.ifEmpty { "_" }.take(MAX_PROJECT_NAME)
}

/** Champs de l'éditeur d'un projet. `mode` du programme : `manual`, `time` ou `every`. */
data class ProjectForm(
    val feed: Boolean,
    val name: String,
    val url: String,
    val types: Set<String>,
    val extra: String,
    val depth: Int,
    val newOnly: Boolean,
    val first: String,
    val mode: String,
    val time: String,
    val days: Set<Int>,
    val every: String,
    val hours: Boolean,
) {
    companion object {
        /** Un nouveau projet : fichiers d'une page à la main, flux toutes les heures (comme la page). */
        fun blank(feed: Boolean) = ProjectForm(
            feed = feed, name = "", url = "", types = emptySet(), extra = "", depth = 1, newOnly = false,
            first = DEFAULT_FEED_FIRST.toString(), mode = if (feed) "every" else "manual", time = "03:00",
            days = (1..7).toSet(), every = "1", hours = true,
        )

        fun of(p: Project): ProjectForm {
            val (types, rest) = typesOf(p.extensions)
            val s = p.schedule
            val minutes = s?.every ?: 60
            val hours = minutes % 60 == 0
            return ProjectForm(
                feed = p.isFeed, name = p.name, url = p.pageUrl, types = types, extra = rest.joinToString(", "),
                depth = p.depth.coerceIn(1, 5), newOnly = p.newOnly, first = p.firstItems.toString(),
                mode = when {
                    s == null -> "manual"
                    s.every != null -> "every"
                    else -> "time"
                },
                time = s?.time ?: "03:00", days = s?.days?.toSet() ?: (1..7).toSet(),
                every = (if (hours) minutes / 60 else minutes).toString(), hours = hours,
            )
        }
    }
}

/** Paramètres de `project.set`, ou la raison d'un refus (`name`, `url`, `first`, `time`, `every`). */
sealed class ProjectParams {
    data class Ready(val params: JSONObject) : ProjectParams()
    data class Refused(val field: String) : ProjectParams()
}

/** Ce que `project.set` reçoit d'un projet enregistré (champs de `project`). */
private val SET_KEYS = listOf(
    "projectId", "name", "pageUrl", "depth", "maxPages", "maxBytes", "exclude", "sameFolder", "ignoreRobots",
    "filters", "copySite", "keepTree", "destDir", "queueId", "newOnly", "kind", "firstItems", "feedMode",
    "video", "titleFilter", "schedule",
)

/** Programme lu des champs, ou `null` s'il est refusé ; `manual` : [JSONObject.NULL]. */
private fun scheduleOf(f: ProjectForm): Any? = when (f.mode) {
    "time" -> if (Regex("^([01]\\d|2[0-3]):[0-5]\\d$").matches(f.time.trim())) {
        ProjectSchedule(f.time.trim(), f.days.filter { it in 1..7 }.sorted(), null).json()
    } else {
        null
    }
    "every" -> {
        val n = f.every.trim().takeIf { Regex("^\\d{1,6}$").matches(it) }?.toInt()
        val minutes = n?.let { if (f.hours) it * 60 else it }
        if (minutes != null && minutes in MIN_EVERY..MAX_EVERY) ProjectSchedule(null, emptyList(), minutes).json() else null
    }
    else -> JSONObject.NULL
}

/**
 * `project.set` d'un projet lu de l'éditeur. [keep] : le projet modifié, dont tout ce que
 * l'éditeur ne montre pas est gardé ; sinon un nouveau projet, rangé dans [folder] sous un
 * sous-dossier à son nom (SPEC §4.4).
 */
fun projectParams(f: ProjectForm, keep: Project?, folder: String?): ProjectParams {
    val name = f.name.trim()
    if (name.isEmpty() || name.codePointCount(0, name.length) > MAX_PROJECT_NAME) return ProjectParams.Refused("name")
    val url = f.url.trim()
    val parsed = try {
        URI(url)
    } catch (e: Exception) {
        null
    }
    if (parsed == null || parsed.scheme?.lowercase() !in setOf("http", "https") || parsed.host.isNullOrEmpty()) {
        return ProjectParams.Refused("url")
    }
    val first = f.first.trim().takeIf { Regex("^\\d{1,3}$").matches(it) }?.toInt()
    if (f.feed && (first == null || first > MAX_FEED_FIRST)) return ProjectParams.Refused("first")
    val schedule = scheduleOf(f) ?: return ProjectParams.Refused(if (f.mode == "time") "time" else "every")
    val params = JSONObject()
    if (keep != null) {
        for (key in SET_KEYS) {
            if (!keep.raw.has(key)) continue
            val value = keep.raw.get(key)
            // Champs d'un flux, nuls pour une copie : absents de `project.set`.
            if (value == JSONObject.NULL && key in setOf("firstItems", "feedMode", "video")) continue
            params.put(key, value)
        }
    } else {
        params.put("kind", if (f.feed) "feed" else "site").put("copySite", false)
        if (!f.feed) {
            params.put("maxPages", DEFAULT_PROJECT_PAGES).put("exclude", DEFAULT_EXCLUDE)
                .put("sameFolder", false).put("ignoreRobots", false).put("keepTree", false)
        }
        if (folder != null) params.put("destDir", folder).put("subDir", folderName(name))
    }
    val filters = JSONObject(keep?.raw?.optJSONObject("filters")?.toString() ?: "{}")
    filters.put("extensions", JSONArray(extensionsOf(f.types, f.extra)))
    for (key in listOf("regex", "minSize", "maxSize")) if (!filters.has(key)) filters.put(key, JSONObject.NULL)
    params.put("name", name).put("pageUrl", url).put("filters", filters).put("schedule", schedule)
    if (f.feed) {
        params.put("firstItems", first)
    } else {
        params.put("depth", f.depth.coerceIn(1, 5)).put("newOnly", f.newOnly)
    }
    return ProjectParams.Ready(params)
}

/** Actions sur les projets ; chaque réponse sur le fil principal. */
class Projects(private val engine: EngineClient) {
    fun set(params: JSONObject, done: (Result<String>) -> Unit) {
        engine.call("project.set", params) { reply -> done(reply.map { it.optString("projectId") }) }
    }

    /** Lance un projet ; rend la tâche de la copie, ou `null` pour un flux. */
    fun run(id: String, done: (Result<String?>) -> Unit) {
        engine.call("project.run", JSONObject().put("projectId", id)) { reply -> done(reply.map { it.text("taskId") }) }
    }

    fun pause(id: String, paused: Boolean, done: (Throwable?) -> Unit) {
        engine.call("project.pause", JSONObject().put("projectId", id).put("paused", paused)) { done(it.exceptionOrNull()) }
    }

    fun delete(id: String, done: (Throwable?) -> Unit) {
        engine.call("project.delete", JSONObject().put("projectId", id)) { done(it.exceptionOrNull()) }
    }
}
