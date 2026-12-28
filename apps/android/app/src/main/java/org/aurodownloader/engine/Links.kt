package org.aurodownloader.engine

import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import org.aurodownloader.Destination
import org.json.JSONObject

// Analyse de liens (SPEC §7.18 et §4.4, phase 11, étape 3, lot 3) : mêmes règles que la boîte
// « Liens » de la page (`ui/src/model.js`, `ui/src/main.js`).

/** Tailles lues par analyse, par lot ; liens d'un appel de `task.addBatch` : comme la page. */
const val MAX_SIZED = 500
const val PROBE_CHUNK = 50
const val BATCH_CHUNK = 1000

/** Extensions des pages web : recopie de `linkscan::PAGE_EXTENSIONS`, comparée par ses tests. */
val PAGE_EXTENSIONS = "htm html xhtml shtml php php3 php5 asp aspx jsp jspx cgi pl cfm do action py".split(" ")

private val ONE_ADDRESS = Regex("""^https?://\S+$""", RegexOption.IGNORE_CASE)
private val ANY_ADDRESS = Regex("""(?:https?|ftps?|sftp)://\S+|magnet:\?\S+""", RegexOption.IGNORE_CASE)

/** Un texte qui contient au moins une adresse : de quoi analyser. */
fun hasAddress(text: String): Boolean = ANY_ADDRESS.containsMatchIn(text)

/**
 * Paramètres de `linkscan.run` pour ce texte (`scanRequest` de la page) : une seule adresse
 * HTTP(S) qui n'a pas l'air d'un fichier est une page à lire ; sinon, un texte dont on relève
 * les adresses. Les navigateurs partagent parfois le titre avec l'adresse : une seule adresse
 * dans le texte compte seule. `null` sans adresse.
 */
fun scanRequest(value: String): JSONObject? {
    val found = ANY_ADDRESS.findAll(value).map { it.value }.toList()
    if (found.isEmpty()) return null
    val text = found.singleOrNull() ?: return JSONObject().put("text", value)
    if (ONE_ADDRESS.matches(text)) {
        val last = text.substringAfter("://").substringBefore('?').substringBefore('#').substringAfter('/', "").substringAfterLast('/')
        val dot = last.lastIndexOf('.')
        val ext = if (dot > 0) last.substring(dot + 1).lowercase() else ""
        if (ext in PAGE_EXTENSIONS || !Regex("[a-z0-9]{1,10}").matches(ext)) return JSONObject().put("pageUrl", text)
    }
    return JSONObject().put("text", text)
}

/** Un lien relevé (`linkscan.run`) ; [kind] : `file`, `page` ou `magnet`. */
data class PageLink(val url: String, val name: String, val ext: String?, val kind: String) {
    /** Type de fichier des puces (`category` de la page), `other` à défaut. */
    val type: String = when {
        ext == null -> "other"
        Regex("[rz]\\d\\d|\\d{3}").matches(ext) -> "compressed"
        else -> TYPE_OF[ext] ?: "other"
    }

    companion object {
        private val TYPE_OF = TYPE_EXTENSIONS.flatMap { (type, list) -> list.split(" ").map { it to type } }.toMap()

        fun from(json: JSONObject) = PageLink(
            url = json.getString("url"),
            name = json.optString("name"),
            ext = json.text("ext"),
            kind = json.optString("kind"),
        )
    }
}

/**
 * Une analyse à l'écran, gardée par l'application : la fenêtre, qu'Android recrée quand l'écran
 * tourne, la retrouve avec ses cases. [label] : l'adresse de la page, ou « le texte partagé ».
 */
class LinkScan(val label: String, dest: Destination?) {
    /** `null` : en cours de lecture, ou refusée ([error]). */
    val links = mutableStateOf<List<PageLink>?>(null)
    val status = mutableStateOf("")
    val error = mutableStateOf("")

    /** Liens décochés : tous sont cochés au départ, sauf ceux déjà téléchargés ([known]). */
    val unchecked = mutableStateOf<Set<String>>(emptySet())
    val known = mutableStateOf<Set<String>>(emptySet())

    /** Taille par adresse : absente (pas demandée), -1 (en cours de lecture ou inconnue). */
    val sizes = mutableStateMapOf<String, Long>()
    val reading = mutableStateOf<Set<String>>(emptySet())

    /** Types gardés (aucun : tous) et texte cherché dans le nom ou l'adresse. */
    val types = mutableStateOf<Set<String>>(emptySet())
    val query = mutableStateOf("")

    /** Dossier du lot ; `null` : celui des réglages. */
    val dest = mutableStateOf(dest)
    val folderError = mutableStateOf("")
    val busy = mutableStateOf(false)

    /** Liens dont la taille a été demandée, et lecture en cours : fil principal seulement. */
    var sized = 0
    var probing = false

    /** Ce lien passe les filtres ; une page reste masquée, sauf si [pages]. */
    fun keeps(link: PageLink, pages: Boolean = false): Boolean {
        val text = query.value.trim()
        return (pages || link.kind != "page") &&
            (types.value.isEmpty() || link.type in types.value) &&
            (text.isEmpty() || link.name.contains(text, ignoreCase = true) || link.url.contains(text, ignoreCase = true))
    }

    fun shown(): List<PageLink> = links.value.orEmpty().filter { keeps(it) }

    /** Liens montrés et cochés : ceux que prend « Ajouter ». */
    fun chosen(): List<PageLink> = unchecked.value.let { off -> shown().filter { it.url !in off } }

    /**
     * Prochaines tailles à lire : les liens montrés, puis les pages masquées, que le serveur dira
     * peut-être des fichiers (`SHA256SUMS`, `/download?id=…`). HTTP(S) seulement, comme le moteur.
     */
    fun toSize(): List<PageLink> {
        val waiting = links.value.orEmpty().filter { it.url !in sizes && it.kind != "magnet" && isWebAddress(it.url) }
        return (waiting.filter { keeps(it) } + waiting.filter { it.kind == "page" && keeps(it, pages = true) })
            .take(minOf(PROBE_CHUNK, MAX_SIZED - sized).coerceAtLeast(0))
    }
}
