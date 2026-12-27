package org.aurodownloader.engine

import org.json.JSONObject

/**
 * Une extraction d'archive (`extract.updated`, `extract.list`, champ `extract` de `task.get`
 * et de `history.list` ; SPEC §6.5 et §7.28). Archive copiée vers un document (Android,
 * lot 5) : [path] est l'adresse du résultat dans l'arborescence, et l'étape `committing`
 * couvre la copie, dont l'avancement est [copiedBytes].
 */
data class Extraction(
    val id: String,
    val taskId: String?,
    val historyId: String?,
    val fileIndex: Int?,
    /** `queued`, `running`, `committing`, `done`, `failed`, `canceled`, `interrupted`, `refused`. */
    val state: String,
    val byRule: Boolean,
    val totalBytes: Long?,
    val doneBytes: Long,
    val copiedBytes: Long?,
    /** Dossier extrait, ou fichier d'un fichier compressé seul, une fois fini. */
    val path: String?,
    val isFile: Boolean,
    val report: Report?,
    val errorCode: String?,
    /** Cause d'`EXTRACT_FAILED` : `damaged`, `size`, `disk_full`, `entries`, `io`. */
    val errorCause: String?,
    val errorMessage: String?,
    val createdAt: Long,
    val finishedAt: Long?,
) {
    /** Bilan d'une extraction finie. */
    data class Report(
        val files: Long,
        val dirs: Long,
        val bytes: Long,
        val skippedUnsafe: Long,
        val skippedEncrypted: Long,
        val skippedMethod: Long,
        val renamed: Long,
        val executables: Long,
        /** Archive supprimée ensuite (vrai), suppression en échec (faux), pas demandée (`null`). */
        val trashed: Boolean?,
        val trashError: String?,
        /** Archive gardée exprès : `skipped` (entrées non extraites), `changed` (autre fichier). */
        val trashKept: String? = null,
    )

    /** En attente ou en cours : un travail que l'arrière-plan protège (SPEC §7.28, lot 5). */
    val active get() = state in ACTIVE

    /** Le résultat est un document (archive copiée vers une destination document). */
    val inDocument get() = path?.startsWith("content://") == true

    /** Plus récente que [other] (la dernière extraction l'emporte, comme sur la page). */
    fun newerThan(other: Extraction?): Boolean =
        other == null || id == other.id || createdAt > other.createdAt || (createdAt == other.createdAt && id > other.id)

    companion object {
        val ACTIVE = setOf("queued", "running", "committing")

        fun from(json: JSONObject): Extraction {
            val report = json.optJSONObject("report")
            val error = json.optJSONObject("error")
            return Extraction(
                id = json.getString("extractId"),
                taskId = json.text("taskId"),
                historyId = json.text("historyId"),
                fileIndex = if (json.has("fileIndex") && !json.isNull("fileIndex")) json.optInt("fileIndex") else null,
                state = json.optString("state"),
                byRule = json.optBoolean("byRule"),
                totalBytes = if (json.has("totalBytes")) json.long("totalBytes") else null,
                doneBytes = json.optLong("doneBytes"),
                copiedBytes = if (json.has("copiedBytes")) json.long("copiedBytes") else null,
                path = if (json.has("path")) json.text("path") else null,
                isFile = json.optBoolean("isFile"),
                report = report?.let {
                    Report(
                        files = it.optLong("files"),
                        dirs = it.optLong("dirs"),
                        bytes = it.optLong("bytes"),
                        skippedUnsafe = it.optLong("skippedUnsafe"),
                        skippedEncrypted = it.optLong("skippedEncrypted"),
                        skippedMethod = it.optLong("skippedMethod"),
                        renamed = it.optLong("renamed"),
                        executables = it.optLong("executables"),
                        trashed = if (it.has("trashed") && !it.isNull("trashed")) it.optBoolean("trashed") else null,
                        trashError = if (it.has("trashError")) it.text("trashError") else null,
                        trashKept = if (it.has("trashKept")) it.text("trashKept") else null,
                    )
                },
                errorCode = error?.text("code"),
                errorCause = error?.let { if (it.has("cause")) it.text("cause") else null },
                errorMessage = error?.text("message"),
                createdAt = json.optLong("createdAt"),
                finishedAt = if (json.has("finishedAt")) json.long("finishedAt") else null,
            )
        }

        /** Le champ `extract` d'une tâche ou d'une entrée : l'extraction, ou `null`. */
        fun fieldOf(json: JSONObject): Extraction? =
            json.optJSONObject("extract")?.let { runCatching { from(it) }.getOrNull() }
    }
}

/**
 * Paramètres d'`extract.start` (comme `extractParams` de `ui/src/model.js`) : la source
 * (`taskId` et `fileIndex`, ou `historyId`), puis le mot de passe tapé, la suppression et la
 * confirmation, seulement s'ils servent.
 */
fun extractParams(source: JSONObject, password: String, delete: Boolean, confirm: Boolean): JSONObject {
    val params = JSONObject(source.toString())
    if (password.isNotEmpty()) params.put("password", password)
    if (delete) params.put("trash", true)
    if (confirm) params.put("confirm", true)
    return params
}
