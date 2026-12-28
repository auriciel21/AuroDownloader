package org.aurodownloader.engine

import androidx.compose.runtime.mutableStateOf
import org.aurodownloader.Destination
import org.json.JSONObject

/** Une source d'un téléchargement HTTP (`task.get` avec `sources`, SPEC §7.7). */
data class TaskSource(
    val url: String,
    /** 0 : la référence ; sinon le numéro du miroir. */
    val rank: Int,
    /** `unknown`, `ok`, `slow` ou `failed`. */
    val state: String,
    val lastError: String?,
    /** Morceaux faux reçus d'elle (F-12). */
    val badPieces: Int,
) {
    companion object {
        fun from(json: JSONObject) = TaskSource(
            url = json.optString("url"),
            rank = json.optInt("rank"),
            state = json.optString("state"),
            lastError = json.text("lastError"),
            badPieces = json.optInt("badPieces"),
        )
    }
}

/** Sources d'une tâche au plus, la référence comprise (SPEC §7.7), comme `ui/src/model.js`. */
const val MAX_SOURCES = 16

private val WEB_ADDRESS = Regex("""^https?://\S+$""", RegexOption.IGNORE_CASE)
private val METALINK_ADDRESS = Regex("""^https?://[^?#\s]*\.(meta4|metalink)([?#]\S*)?$""", RegexOption.IGNORE_CASE)

/** Adresse HTTP ou HTTPS : la seule que prend un miroir. */
fun isWebAddress(text: String): Boolean = WEB_ADDRESS.matches(text.trim())

/** Adresse HTTP(S) d'un Metalink (`isMetalinkUrl` de `ui/src/model.js`) : le moteur la lit. */
fun isMetalinkUrl(text: String): Boolean = METALINK_ADDRESS.matches(text.trim())

/** Type annoncé d'un Metalink (formats 4 et 3). */
fun isMetalinkType(type: String?): Boolean =
    type.equals("application/metalink4+xml", ignoreCase = true) || type.equals("application/metalink+xml", ignoreCase = true)

/** Miroir à ajouter (`canAddMirror` de `ui/src/model.js`) : fichier HTTP ni fini ni annulé. */
fun canAddMirror(task: Task, sources: List<TaskSource>): Boolean =
    task.kind == "http" &&
        task.state in setOf("queued", "active", "paused", "retry_wait", "failed") &&
        sources.isNotEmpty() && sources.size < MAX_SOURCES && isWebAddress(sources[0].url)

/**
 * Un document XML, donc peut-être un Metalink : `<` après une marque d'ordre et des blancs. Le
 * moteur le lit et dit s'il en est un.
 */
fun looksLikeXml(bytes: ByteArray): Boolean {
    var i = 0
    fun at(k: Int) = bytes.getOrNull(k)?.toInt()?.and(0xFF)
    if (at(0) == 0xEF && at(1) == 0xBB && at(2) == 0xBF) i = 3
    while (at(i) in setOf(0x20, 0x09, 0x0A, 0x0D)) i += 1
    return at(i) == '<'.code
}

/** Un fichier décrit par un Metalink (`metalink.read`). */
data class MetalinkFile(val index: Int, val path: String, val size: Long?, val url: String) {
    companion object {
        fun from(json: JSONObject) = MetalinkFile(
            index = json.getInt("index"),
            path = json.optString("path"),
            size = json.long("size"),
            url = json.optJSONArray("urls")?.optString(0) ?: "",
        )
    }
}

/**
 * Un Metalink ouvert, à l'écran jusqu'à « Ajouter » ou « Annuler » : gardé par l'application,
 * pas par la fenêtre, qu'Android recrée quand l'écran tourne. [name] : son nom ou son adresse ;
 * [dest] : où ses fichiers s'enregistreront, sinon le dossier des réglages.
 */
class MetalinkSheet(val name: String, val dest: Destination?) {
    /** Le document lu, en base64 : l'ajout porte sur lui, pas sur une nouvelle lecture. */
    var data: String? = null

    /** `null` : en cours de lecture, ou refusé ([error]). */
    val files = mutableStateOf<List<MetalinkFile>?>(null)

    /** Fichiers écartés par le moteur : nom et raison. */
    val ignored = mutableStateOf<List<Pair<String, String>>>(emptyList())
    val chosen = mutableStateOf<Set<Int>>(emptySet())

    /** Rangs déjà dans la bibliothèque (SPEC §7.29), décochés au départ. */
    val known = mutableStateOf<Set<Int>>(emptySet())
    val error = mutableStateOf("")

    /** Ajout en cours. */
    val busy = mutableStateOf(false)
}
