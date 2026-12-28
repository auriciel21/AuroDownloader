package org.aurodownloader.engine

import org.json.JSONArray
import org.json.JSONObject
import java.time.LocalDate

/**
 * Identifiants d'un site (`login.list`, SPEC §7.14), jamais leur mot de passe : seulement s'il
 * est au coffre ([hasPassword], faux s'il est à saisir de nouveau ; `null` : inconnu).
 */
data class SiteLogin(
    val id: String,
    val site: String,
    val username: String,
    val allowPlain: Boolean,
    val keyPath: String?,
    val hasPassword: Boolean?,
) {
    companion object {
        fun from(o: JSONObject) = SiteLogin(
            id = o.getString("loginId"),
            site = o.getString("site"),
            username = o.getString("username"),
            allowPlain = o.optBoolean("allowPlain"),
            keyPath = o.optString("keyPath").takeUnless { o.isNull("keyPath") || it.isEmpty() },
            hasPassword = if (o.has("hasPassword")) o.getBoolean("hasPassword") else null,
        )
    }
}

/** Clé d'un serveur SSH acceptée (`hostkey.list`, SPEC §7.22). */
data class SavedHostKey(val host: String, val port: Int, val algorithm: String, val fingerprint: String) {
    /** « hôte » ou « hôte:port » hors du port 22. */
    val address: String get() = if (port == 22) host else "$host:$port"

    companion object {
        fun from(o: JSONObject) = SavedHostKey(
            host = o.getString("host"),
            port = o.getInt("port"),
            algorithm = o.optString("algorithm"),
            fingerprint = o.optString("fingerprint"),
        )
    }
}

/** Services des notifications du moteur (SPEC §7.24). */
val NOTIFY_KINDS = listOf("ntfy", "gotify", "webhook")

/** Événements, dans l'ordre de la page. */
val NOTIFY_EVENTS = listOf("completed", "failed", "newItems", "queueDone", "diskFull", "suspect")

/** Événements cochés d'une nouvelle destination, comme le moteur sans `events`. */
val NOTIFY_DEFAULT_EVENTS = setOf("failed", "newItems", "diskFull", "suspect")

/** Destination des notifications (`notify.list`), sans son jeton ([hasToken]). */
data class NotifyTarget(
    val id: String,
    val name: String,
    val kind: String,
    val url: String,
    val hasToken: Boolean,
    val events: Set<String>,
    val discreet: Boolean,
    val enabled: Boolean,
    val language: String,
    val lastOkAt: Long?,
    val lastError: String?,
) {
    companion object {
        fun from(o: JSONObject): NotifyTarget {
            val list = o.optJSONArray("events") ?: JSONArray()
            return NotifyTarget(
                id = o.getString("targetId"),
                name = o.getString("name"),
                kind = o.getString("kind"),
                url = o.getString("url"),
                hasToken = o.optBoolean("hasToken"),
                events = (0 until list.length()).map { list.getString(it) }.toSet(),
                discreet = o.optBoolean("discreet"),
                enabled = o.optBoolean("enabled"),
                language = o.optString("language", "fr"),
                lastOkAt = if (o.isNull("lastOkAt")) null else o.optLong("lastOkAt"),
                lastError = o.optString("lastError").takeUnless { o.isNull("lastError") || it.isEmpty() },
            )
        }
    }
}

/** Groupes d'un fichier de réglages (SPEC §7.27), dans l'ordre de la page. */
val SETTINGS_GROUPS = listOf("engine", "rules", "accounts", "library")

/** Ce que l'appareil n'importe pas (SPEC §4.4) : les règles de rangement, l'antivirus. */
val NOT_ON_ANDROID = listOf("rules", "scan")

/** Nom proposé pour l'export : `aurodownloader-reglages-AAAA-MM-JJ.json`. */
fun settingsFileName(day: LocalDate): String = "aurodownloader-reglages-$day.json"

/**
 * Groupes dont le fichier a une section non vide, comme la page : seuls ceux-là se cochent.
 * Le groupe des règles compte ses projets seulement : sous Android, les règles sont écartées.
 */
fun documentGroups(doc: JSONObject): List<String> {
    fun some(key: String) = (doc.optJSONArray(key)?.length() ?: 0) > 0
    val settings = (doc.optJSONObject("settings")?.length() ?: 0) > 0
    return SETTINGS_GROUPS.filter { group ->
        when (group) {
            "engine" -> settings || some("schedules") || some("queues")
            "rules" -> some("projects")
            "accounts" -> some("notify") || some("logins") || some("hostKeys")
            else -> some("library")
        }
    }
}

/**
 * Une valeur de l'aperçu de l'import (audit de la phase 10, Q4) : [field] passe de [from] à
 * [to] ([replaced]), ou vaudra [to] (ajout) ; `null` : aucune valeur.
 */
data class ImportDetail(val field: String, val from: String?, val to: String?, val replaced: Boolean)

/** Champs montrés d'un ajout, ceux qui agissent sur l'appareil (`IMPORT_ADD_FIELDS` de `ui/src/model.js`, sans les règles, jamais importées ici). */
private val IMPORT_ADD_FIELDS = mapOf(
    "proxy" to listOf("mode", "url", "exceptions", "username"),
    "project" to listOf("pageUrl", "destDir"),
    "notify" to listOf("kind", "url"),
)

/** Une valeur en clair : texte tel quel, liste jointe par des virgules, `null` si vide. */
private fun plainValue(value: Any?): String? = when (value) {
    null, JSONObject.NULL -> null
    is JSONArray -> (0 until value.length()).mapNotNull { plainValue(value.opt(it)) }.joinToString(", ").ifEmpty { null }
    else -> value.toString()
}

/** Changements feuille par feuille : un objet (`match`, `rules` d'une plage) est déplié. */
private fun leafChanges(field: String, from: Any?, to: Any?, out: MutableList<ImportDetail>) {
    if (from is JSONObject || to is JSONObject) {
        val a = from as? JSONObject ?: JSONObject()
        val b = to as? JSONObject ?: JSONObject()
        for (key in (a.keys().asSequence() + b.keys().asSequence()).distinct()) leafChanges("$field.$key", a.opt(key), b.opt(key), out)
        return
    }
    val (old, new) = plainValue(from) to plainValue(to)
    if (old != new) out += ImportDetail(field, old, new, replaced = true)
}

/**
 * Valeurs d'un élément de `settings.import`, comme `importDetails` de `ui/src/model.js` :
 * l'ancienne et la nouvelle valeur de chaque champ remplacé (réglages compris), ce qu'un ajout
 * fera ; rien pour un élément écarté, refusé ou identique.
 */
fun importDetails(item: JSONObject): List<ImportDetail> {
    val out = mutableListOf<ImportDetail>()
    when (item.optString("action")) {
        "replace" -> {
            val changes = item.optJSONArray("changes") ?: JSONArray()
            for (i in 0 until changes.length()) {
                val change = changes.optJSONObject(i) ?: continue
                leafChanges(change.optString("field"), change.opt("from"), change.opt("to"), out)
            }
        }
        "add" -> {
            val value = item.optJSONObject("value") ?: JSONObject()
            for (field in IMPORT_ADD_FIELDS[item.optString("kind")].orEmpty()) {
                val to = plainValue(value.opt(field))?.ifEmpty { null } ?: continue
                out += ImportDetail(field, null, to, replaced = false)
            }
        }
    }
    return out
}

/** Un élément de l'aperçu ou du résultat d'un import (`settings.import`). */
data class ImportItem(
    val group: String,
    val kind: String,
    val name: String,
    val action: String,
    val reason: String?,
    val detail: String?,
    val changes: Int,
    val warnings: List<String>,
    /** Ce que l'import écrira, valeur par valeur. */
    val details: List<ImportDetail> = emptyList(),
) {
    /** Ajouté ou remplacé : écrit par l'import. */
    val writes: Boolean get() = action == "add" || action == "replace"

    companion object {
        fun from(o: JSONObject): ImportItem {
            val warnings = o.optJSONArray("warnings") ?: JSONArray()
            return ImportItem(
                group = o.optString("group"),
                kind = o.optString("kind"),
                name = o.optString("name"),
                action = o.optString("action"),
                reason = o.optString("reason").takeUnless { o.isNull("reason") || it.isEmpty() },
                detail = o.optString("detail").takeUnless { o.isNull("detail") || it.isEmpty() },
                changes = o.optJSONArray("changes")?.length() ?: 0,
                warnings = (0 until warnings.length()).map { warnings.getString(it) },
                details = importDetails(o),
            )
        }
    }
}

/**
 * Secret à saisir après un import (`toEnter`) : mot de passe d'identifiants ([site],
 * [username]), jeton d'une destination ([name]), mot de passe du proxy.
 */
data class ToEnter(val kind: String, val name: String?, val site: String?, val username: String?) {
    companion object {
        fun from(o: JSONObject) = ToEnter(
            kind = o.optString("kind"),
            name = o.optString("name").takeUnless { o.isNull("name") || it.isEmpty() },
            site = o.optString("site").takeUnless { o.isNull("site") || it.isEmpty() },
            username = o.optString("username").takeUnless { o.isNull("username") || it.isEmpty() },
        )
    }
}

/** Aperçu ([applied] faux) ou résultat d'un import. */
data class ImportReport(val items: List<ImportItem>, val toEnter: List<ToEnter>, val applied: Boolean) {
    companion object {
        fun from(o: JSONObject): ImportReport {
            val items = o.optJSONArray("items") ?: JSONArray()
            val secrets = o.optJSONArray("toEnter") ?: JSONArray()
            return ImportReport(
                items = (0 until items.length()).map { ImportItem.from(items.getJSONObject(it)) },
                toEnter = (0 until secrets.length()).map { ToEnter.from(secrets.getJSONObject(it)) },
                applied = o.optBoolean("applied"),
            )
        }
    }
}

/**
 * Comptes et réglages du moteur pour l'écran « Réglages » (phase 10, étape 2) : identifiants
 * de sites, clés SSH, notifications, export et import des réglages. Chaque réponse arrive sur
 * le fil principal.
 */
class Accounts(private val engine: EngineClient) {
    fun logins(done: (Result<List<SiteLogin>>) -> Unit) {
        engine.call("login.list") { reply -> done(reply.map { list(it, "items", SiteLogin::from) }) }
    }

    /** `login.set` : [params] porte `site`, `username`, et ce qui change. */
    fun setLogin(params: JSONObject, done: (Result<SiteLogin>) -> Unit) {
        engine.call("login.set", params) { reply -> done(reply.map { SiteLogin.from(it) }) }
    }

    fun deleteLogin(id: String, done: (Throwable?) -> Unit) {
        engine.call("login.delete", JSONObject().put("loginId", id)) { done(it.exceptionOrNull()) }
    }

    fun hostKeys(done: (Result<List<SavedHostKey>>) -> Unit) {
        engine.call("hostkey.list") { reply -> done(reply.map { list(it, "items", SavedHostKey::from) }) }
    }

    fun removeHostKey(key: SavedHostKey, done: (Throwable?) -> Unit) {
        val params = JSONObject().put("host", key.host).put("port", key.port)
        engine.call("hostkey.remove", params) { done(it.exceptionOrNull()) }
    }

    fun notifyTargets(done: (Result<List<NotifyTarget>>) -> Unit) {
        engine.call("notify.list") { reply -> done(reply.map { list(it, "items", NotifyTarget::from) }) }
    }

    fun setNotify(params: JSONObject, done: (Result<NotifyTarget>) -> Unit) {
        engine.call("notify.set", params) { reply -> done(reply.map { NotifyTarget.from(it) }) }
    }

    fun removeNotify(id: String, done: (Throwable?) -> Unit) {
        engine.call("notify.remove", JSONObject().put("targetId", id)) { done(it.exceptionOrNull()) }
    }

    /** « Essayer » : un message aussitôt ; [done] reçoit `null` s'il est passé, sinon l'erreur montrée. */
    fun testNotify(id: String, done: (Result<String?>) -> Unit) {
        engine.call("notify.test", JSONObject().put("targetId", id)) { reply ->
            done(reply.map { if (it.optBoolean("ok")) null else it.optString("error", it.optString("code")) })
        }
    }

    /** Une clé VirusTotal est-elle au coffre ? (`scan.get`, SPEC §7.26 ; la clé ne ressort jamais.) */
    fun hasVirusTotalKey(done: (Result<Boolean>) -> Unit) {
        engine.call("scan.get") { reply -> done(reply.map { it.optBoolean("hasVirustotalKey") }) }
    }

    /** Range la clé VirusTotal au coffre, ou la retire ([key] nul). */
    fun setVirusTotalKey(key: String?, done: (Result<Boolean>) -> Unit) {
        val params = JSONObject().put("virustotalKey", key ?: JSONObject.NULL)
        engine.call("scan.set", params) { reply -> done(reply.map { it.optBoolean("hasVirustotalKey") }) }
    }

    /** Le document de tous les groupes (`settings.export`). */
    fun export(done: (Result<JSONObject>) -> Unit) {
        engine.call("settings.export") { reply -> done(reply.map { it.getJSONObject("document") }) }
    }

    /**
     * `settings.import` sous Android : sans règles ni antivirus, chaque projet rangé dans
     * [projectDir] (sous-dossier à son nom) ; aperçu, ou import avec [apply].
     */
    fun import(document: JSONObject, groups: List<String>, projectDir: String, apply: Boolean, done: (Result<ImportReport>) -> Unit) {
        val params = JSONObject()
            .put("document", document)
            .put("groups", JSONArray(groups))
            .put("projectDir", projectDir)
            .put("without", JSONArray(NOT_ON_ANDROID))
            .put("apply", apply)
        engine.call("settings.import", params) { reply -> done(reply.map { ImportReport.from(it) }) }
    }

    /** Version du moteur (`engine.hello`, sans changer la portée de la connexion). */
    fun engineVersion(done: (String?) -> Unit) {
        val params = JSONObject()
            .put("client", JSONObject().put("name", "auro-android").put("version", "1"))
            .put("protocol", JSONObject().put("min", "1.0").put("max", "1.0"))
        engine.call("engine.hello", params) { reply ->
            done(reply.getOrNull()?.optJSONObject("engine")?.optString("version")?.takeUnless { it.isEmpty() })
        }
    }

    private fun <T> list(reply: JSONObject, key: String, parse: (JSONObject) -> T): List<T> {
        val items = reply.optJSONArray(key) ?: JSONArray()
        return (0 until items.length()).map { parse(items.getJSONObject(it)) }
    }
}
