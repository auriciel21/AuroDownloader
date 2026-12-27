package org.aurodownloader.ui

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import org.aurodownloader.AuroApp
import org.aurodownloader.R
import org.aurodownloader.engine.EngineError
import org.aurodownloader.engine.HistoryEntry
import org.json.JSONObject

// Contenu d'une archive sans extraction (phase 9, SPEC §7.25, étape 5c) : bouton « Voir le
// contenu » de la boîte d'ajout, des détails d'une tâche terminée et des fichiers d'un
// torrent ; écran « Contenu de l'archive » : résumé, alertes, puis toutes les entrées reçues
// (10 000 au plus) dans une liste paresseuse, sans tri ni filtre en v1.

/** Extensions qui proposent « Voir le contenu » : recopie d'`ARCHIVE_EXTENSIONS`
 * (`ui/src/model.js`), comparée par `extension/tests/archive.test.cjs`. */
val ARCHIVE_EXTENSIONS = listOf(
    "zip", "7z", "rar", "tar", "tgz", "txz", "tbz2", "tbz", "tzst", "gz", "xz", "bz2", "zst",
    "jar", "apk", "cbz", "cbr",
)

/** Le nom (ou le chemin) porte une extension d'archive. */
fun isArchiveName(name: String?): Boolean {
    val base = name?.split('/', '\\')?.last() ?: return false
    val dot = base.lastIndexOf('.')
    return dot > 0 && base.substring(dot + 1).lowercase() in ARCHIVE_EXTENSIONS
}

/** Extensions d'une archive compressée d'un bloc (TAR compressé, fichier compressé seul) :
 * sa liste ne se lit qu'en la décompressant en entier (comme `WHOLE_READ_EXTENSIONS` de
 * `ui/src/model.js`). */
val WHOLE_READ_EXTENSIONS = listOf("tgz", "txz", "tbz2", "tbz", "tzst", "gz", "xz", "bz2", "zst")

/** La lecture de la liste de cette archive peut être longue : l'attente le dit. */
fun readsWhole(name: String?): Boolean {
    val base = name?.split('/', '\\')?.last() ?: return false
    val dot = base.lastIndexOf('.')
    return dot > 0 && base.substring(dot + 1).lowercase() in WHOLE_READ_EXTENSIONS
}

/** Texte de l'attente de la liste d'une archive de l'appareil ou d'une adresse. */
@Composable
fun readingText(source: ArchiveSource): String = stringResource(
    if (source.onDevice && readsWhole(source.label)) R.string.archive_reading_whole else R.string.archive_reading,
)

/** Le moteur extrait ce nom d'archive (SPEC §7.28) : un RAR est seulement listé, jamais
 * extrait (comme `isExtractableName` de `ui/src/model.js`). */
fun isExtractableName(name: String?): Boolean {
    if (!isArchiveName(name)) return false
    val ext = name!!.substringAfterLast('.').lowercase()
    return ext != "rar" && ext != "cbr"
}

/** Une seule adresse lisible par le moteur avant le téléchargement (HTTP(S), FTP(S), SFTP)
 * dans le champ d'ajout : elle, sinon `null` (comme `archiveAddress` de la page). */
fun archiveAddress(text: String): String? {
    val words = text.split(Regex("\\s+")).filter { it.isNotEmpty() }
    val only = words.singleOrNull() ?: return null
    return if (Regex("^(https?|ftps?|sftp)://\\S", RegexOption.IGNORE_CASE).containsMatchIn(only)) only else null
}

/** Ce que l'écran lit : les paramètres d'`archive.list` (et d'`extract.start`), le nom
 * montré, si la source est une destination document (un refus `ARCHIVE_UNSUPPORTED` y vient
 * alors d'un fournisseur en ligne) et si c'est un fichier d'un torrent (jamais supprimé après
 * l'extraction, SPEC §7.28) ; [suspect] : jugée suspecte par l'antivirus. Gardé sous forme de texte, pour survivre à une rotation. */
data class ArchiveSource(val params: String, val label: String, val document: Boolean = false, val torrent: Boolean = false, val suspect: Boolean = false) {
    fun save(): String = JSONObject().put("params", params).put("label", label).put("document", document)
        .put("torrent", torrent).put("suspect", suspect).toString()

    /** Une archive déjà sur l'appareil (pas une adresse) : elle peut s'extraire. */
    val onDevice get() = !JSONObject(params).has("url")

    companion object {
        fun ofUrl(url: String) = ArchiveSource(JSONObject().put("url", url).toString(), url.substringAfterLast('/').substringBefore('?').ifEmpty { url })

        fun ofTask(taskId: String, label: String, document: Boolean, fileIndex: Int? = null): ArchiveSource {
            val params = JSONObject().put("taskId", taskId)
            if (fileIndex != null) params.put("fileIndex", fileIndex)
            return ArchiveSource(params.toString(), label, document, torrent = fileIndex != null)
        }

        /** Le fichier d'une entrée de la bibliothèque (`historyId`). */
        fun ofEntry(entry: HistoryEntry) = ArchiveSource(
            JSONObject().put("historyId", entry.id).toString(),
            entry.name,
            entry.isDocument,
            torrent = entry.kind == "torrent",
            suspect = entry.isSuspect,
        )

        fun load(saved: String): ArchiveSource {
            val json = JSONObject(saved)
            return ArchiveSource(
                json.getString("params"),
                json.getString("label"),
                json.optBoolean("document"),
                json.optBoolean("torrent"),
                json.optBoolean("suspect"),
            )
        }
    }
}

/** Une entrée d'`archive.list`. */
private class Entry(json: JSONObject) {
    val path: String = json.optString("path").let { if (json.optBoolean("dir") && !it.endsWith("/")) "$it/" else it }
    val dir = json.optBoolean("dir")
    val size: Long? = if (json.isNull("size") || !json.has("size")) null else json.optLong("size")
    val modified: Long? = if (json.isNull("modified") || !json.has("modified")) null else json.optLong("modified")
    val executable = json.optBoolean("executable")
    val link = json.optBoolean("link")
    val unsafePath = json.optBoolean("unsafePath") && !link
    val encrypted = json.optBoolean("encrypted")
}

/** Ce qu'il advient de la lecture. */
private sealed interface Reading {
    data object Waiting : Reading
    data class Refused(val text: String, val info: Boolean) : Reading
    class Read(val summary: String, val alerts: List<String>, val entries: List<Entry>) : Reading
}

/** Texte du résumé d'en-tête et des alertes, dans l'ordre de la page. */
private fun Context.read(listing: JSONObject): Reading.Read {
    val format = when (val f = listing.optString("format")) {
        "zip" -> "ZIP"
        "rar" -> "RAR"
        "tar" -> "TAR"
        else -> f
    }
    val count = if (listing.isNull("entryCount")) null else listing.optInt("entryCount")
    val total = if (listing.isNull("totalSize") || !listing.has("totalSize")) null else listing.optLong("totalSize")
    val parts = listOf(
        getString(R.string.archive_format, format),
        count?.let { getString(R.string.archive_count, it) } ?: getString(R.string.archive_count_unknown),
        total?.let { getString(R.string.archive_size, bytes(it)) } ?: getString(R.string.archive_size_unknown),
        getString(R.string.archive_of, bytes(listing.optLong("archiveSize"))),
    )
    val list = listing.optJSONArray("entries")
    val entries = (0 until (list?.length() ?: 0)).map { Entry(list!!.getJSONObject(it)) }
    val a = listing.optJSONObject("alerts") ?: JSONObject()
    val alerts = mutableListOf<String>()
    if (listing.optBoolean("listEncrypted")) alerts += getString(R.string.archive_list_encrypted)
    a.optInt("executables").takeIf { it > 0 }?.let { alerts += getString(R.string.archive_executables, it) }
    a.optInt("unsafePaths").takeIf { it > 0 }?.let { alerts += getString(R.string.archive_unsafe_paths, it) }
    if (!a.isNull("bomb") && a.has("bomb")) {
        alerts += getString(
            when (a.optString("bomb")) {
                "entryRatio" -> R.string.archive_bomb_entry
                "freeSpace" -> R.string.archive_bomb_space
                else -> R.string.archive_bomb_ratio
            },
        )
    }
    a.optInt("encrypted").takeIf { it > 0 }?.let { alerts += getString(R.string.archive_encrypted, it) }
    if (listing.optBoolean("multiVolume")) alerts += getString(R.string.archive_multi_volume)
    if (listing.optBoolean("truncated")) {
        alerts += if (count != null && count > entries.size) {
            getString(R.string.archive_cut, entries.size, count)
        } else {
            getString(R.string.archive_incomplete, entries.size)
        }
    }
    var summary = parts.joinToString(", ") + "."
    if (alerts.isNotEmpty()) summary = getString(R.string.archive_alerts_below, summary, alerts.size)
    return Reading.Read(summary, alerts, entries)
}

/** Message d'un fournisseur de documents en ligne (`Engine::list_document_archive`,
 * `crates/engine/src/scheduler.rs`) : le seul refus `ARCHIVE_UNSUPPORTED` d'un document qui
 * ne juge pas l'archive elle-même. */
private const val ONLINE_DOCUMENT = "document en ligne"

/** Refus d'`archive.list` montré : texte et s'il ne s'agit que d'une information. */
private fun Context.refusal(error: Throwable?, source: ArchiveSource): Reading.Refused {
    val code = (error as? EngineError)?.code
    return when {
        code == "ARCHIVE_AFTER_DOWNLOAD" -> Reading.Refused(getString(R.string.archive_after_download), info = true)
        code == "ARCHIVE_UNSUPPORTED" && source.document && error.message?.contains(ONLINE_DOCUMENT) == true ->
            Reading.Refused(getString(R.string.archive_online), info = true)
        code == "ARCHIVE_UNSUPPORTED" -> Reading.Refused(getString(R.string.archive_unsupported), info = false)
        code == "ARCHIVE_DAMAGED" -> Reading.Refused(getString(R.string.archive_damaged), info = false)
        code == "FILE_MISSING" -> Reading.Refused(getString(R.string.archive_file_missing), info = false)
        else -> Reading.Refused(getString(R.string.refused, error?.message ?: ""), info = false)
    }
}

/** Écran « Contenu de l'archive » ; [back] : la flèche et le geste du système ; [extract] :
 * « Extraire… » d'une archive déjà sur l'appareil, une fois la liste lue (SPEC §7.28). */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ArchiveScreen(app: AuroApp, source: ArchiveSource, back: () -> Unit, extract: (ArchiveSource) -> Unit) {
    val context = LocalContext.current
    var reading by remember(source) { mutableStateOf<Reading>(Reading.Waiting) }
    LaunchedEffect(source) {
        app.listArchive(JSONObject(source.params)) { reply ->
            reading = reply.fold({ context.read(it) }, { context.refusal(it, source) })
        }
    }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.archive_title)) },
                navigationIcon = {
                    val backLabel = stringResource(R.string.back)
                    IconButton(onClick = back, modifier = Modifier.semantics { contentDescription = backLabel }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = null)
                    }
                },
            )
        },
    ) { padding ->
        val state = reading
        val entries = (state as? Reading.Read)?.entries.orEmpty()
        LazyColumn(Modifier.padding(padding), contentPadding = PaddingValues(16.dp)) {
            item {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(source.label, style = MaterialTheme.typography.titleMedium)
                    // Zone annoncée présente d'avance : la lecture, puis le résumé ou le refus.
                    val (text, warn) = when (state) {
                        Reading.Waiting -> readingText(source) to false
                        is Reading.Refused -> state.text to !state.info
                        is Reading.Read -> state.summary to false
                    }
                    Text(
                        text,
                        color = if (warn) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
                        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    )
                    val alerts = (state as? Reading.Read)?.alerts.orEmpty()
                    if (alerts.isNotEmpty()) {
                        Text(
                            stringResource(R.string.archive_alerts),
                            style = MaterialTheme.typography.titleSmall,
                            modifier = Modifier.semantics { heading() },
                        )
                        for (alert in alerts) Text("• $alert", color = MaterialTheme.colorScheme.error)
                    }
                    if (state is Reading.Read && source.onDevice && isExtractableName(source.label)) {
                        OutlinedButton(onClick = { extract(source) }, modifier = Modifier.fillMaxWidth()) {
                            Text(stringResource(R.string.extract_open))
                        }
                    }
                    if (entries.isNotEmpty()) {
                        Spacer(Modifier.height(4.dp))
                        HorizontalDivider()
                    }
                }
            }
            itemsIndexed(entries, key = { i, _ -> i }) { _, entry ->
                EntryRow(context, entry)
                HorizontalDivider()
            }
        }
    }
}

/** Une entrée : chemin et marques, puis taille et date, lus d'un seul tenant par TalkBack. */
@Composable
private fun EntryRow(context: Context, entry: Entry) {
    val marks = buildList {
        if (entry.executable) add(context.getString(R.string.archive_mark_executable))
        if (entry.unsafePath) add(context.getString(R.string.archive_mark_unsafe_path))
        if (entry.link) add(context.getString(R.string.archive_mark_link))
        if (entry.encrypted) add(context.getString(R.string.archive_mark_encrypted))
    }
    val dash = context.getString(R.string.archive_unknown)
    val size = if (entry.dir || entry.size == null) dash else context.bytes(entry.size)
    val date = entry.modified?.let { context.date(it) } ?: dash
    Column(
        Modifier
            .fillMaxWidth()
            .semantics(mergeDescendants = true) {}
            .padding(vertical = 8.dp),
    ) {
        Text(entry.path, style = MaterialTheme.typography.bodyMedium)
        if (marks.isNotEmpty()) {
            Text(
                marks.joinToString(" · "),
                style = MaterialTheme.typography.bodySmall,
                color = if (entry.executable || entry.unsafePath || entry.link) {
                    MaterialTheme.colorScheme.error
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
            )
        }
        Text(
            "$size · $date",
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
