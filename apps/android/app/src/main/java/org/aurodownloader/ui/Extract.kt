package org.aurodownloader.ui

import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import org.aurodownloader.AuroApp
import org.aurodownloader.R
import org.aurodownloader.engine.EngineError
import org.aurodownloader.engine.Extraction
import org.aurodownloader.engine.extractParams
import org.json.JSONObject

// Extraction d'une archive sous Android (phase 10, SPEC §7.28, lot 5) : écran « Extraire
// l'archive » (destination dite en clair, alertes lues par `archive.list`, mot de passe sans
// écho, confirmation d'une bombe, « Supprimer l'archive ensuite », avancement, résultat), et
// section « Dernière extraction » des détails et de la fiche de la bibliothèque. Mêmes
// règles et mêmes textes que la boîte de la page (`ui/src/main.js`, `ui/src/model.js`).

/** La liste lue avant l'extraction : ce qu'il faut demander, et ce qui se montre. */
private sealed interface Listing {
    data object Waiting : Listing
    data class Unreadable(val text: String, val info: Boolean) : Listing
    data class Read(val summary: String, val alerts: List<String>, val password: Boolean, val confirm: Boolean) : Listing
}

/** Résumé, alertes et champs d'après `archive.list` (comme `extractFields` de la page). */
private fun Context.listing(json: JSONObject, suspect: Boolean): Listing.Read {
    val format = when (val f = json.optString("format")) {
        "zip" -> "ZIP"
        "tar" -> "TAR"
        else -> f
    }
    val total = if (json.isNull("totalSize") || !json.has("totalSize")) null else json.optLong("totalSize")
    val size = total?.let { getString(R.string.archive_size, bytes(it)) } ?: getString(R.string.archive_size_unknown)
    val a = json.optJSONObject("alerts") ?: JSONObject()
    val alerts = mutableListOf<String>()
    // Verdict de l'antivirus rappelé (audit de la phase 10, Q8) : extraire reste permis.
    if (suspect) alerts += getString(R.string.extract_suspect)
    if (json.optBoolean("listEncrypted")) alerts += getString(R.string.archive_list_encrypted)
    a.optInt("executables").takeIf { it > 0 }?.let { alerts += getString(R.string.archive_executables, it) }
    a.optInt("unsafePaths").takeIf { it > 0 }?.let { alerts += getString(R.string.archive_unsafe_paths, it) }
    val bomb = !a.isNull("bomb") && a.has("bomb")
    if (bomb) {
        alerts += getString(
            when (a.optString("bomb")) {
                "entryRatio" -> R.string.archive_bomb_entry
                "freeSpace" -> R.string.archive_bomb_space
                else -> R.string.archive_bomb_ratio
            },
        )
    }
    a.optInt("encrypted").takeIf { it > 0 }?.let { alerts += getString(R.string.archive_encrypted, it) }
    var summary = getString(R.string.extract_summary, format, size)
    if (alerts.isNotEmpty()) summary = getString(R.string.archive_alerts_below, summary, alerts.size)
    return Listing.Read(
        summary,
        alerts,
        password = json.optBoolean("listEncrypted") || a.optInt("encrypted") > 0,
        confirm = bomb,
    )
}

/** Refus d'`archive.list` montré : texte et s'il ne s'agit que d'une information. */
private fun Context.unreadable(error: Throwable, document: Boolean): Listing.Unreadable {
    val code = (error as? EngineError)?.code
    return when {
        code == "ARCHIVE_UNSUPPORTED" && document && error.message?.contains("document en ligne") == true ->
            Listing.Unreadable(getString(R.string.archive_online), info = true)
        else -> Listing.Unreadable(refusalText(code) ?: getString(R.string.refused, error.message ?: ""), info = false)
    }
}

/** Texte d'un refus d'`archive.list` ou d'`extract.start` sans champ à corriger. */
private fun Context.refusalText(code: String?): String? = when (code) {
    "ARCHIVE_UNSUPPORTED" -> getString(R.string.archive_unsupported)
    "ARCHIVE_DAMAGED" -> getString(R.string.archive_damaged)
    "FILE_MISSING" -> getString(R.string.archive_file_missing)
    "EXTRACT_BUSY" -> getString(R.string.extract_busy)
    else -> null
}

/** Cause d'une extraction en échec ou refusée (comme `extractFailure` de la page), ou `null`. */
private fun Context.failureText(e: Extraction): String? {
    if (e.errorCode == "EXTRACT_FAILED") {
        return when (e.errorCause) {
            "damaged" -> getString(R.string.extract_damaged)
            "size" -> getString(R.string.extract_size)
            "disk_full" -> getString(R.string.extract_disk_full)
            "entries" -> getString(R.string.extract_entries)
            "io" -> getString(R.string.extract_io)
            else -> null
        }
    }
    return when (e.errorCode) {
        "EXTRACT_PASSWORD_NEEDED" -> getString(R.string.extract_password_needed)
        "EXTRACT_BAD_PASSWORD" -> getString(R.string.extract_bad_password)
        "EXTRACT_CONFIRM" -> getString(R.string.extract_bomb_confirm)
        else -> refusalText(e.errorCode)
    }
}

/** Bilan d'une extraction finie : nombres non nuls, dans l'ordre de la page. */
private fun Context.reportNotes(report: Extraction.Report?): List<String> {
    val r = report ?: return emptyList()
    return listOf(
        r.skippedUnsafe to R.string.extract_skipped_unsafe,
        r.skippedEncrypted to R.string.extract_skipped_encrypted,
        r.skippedMethod to R.string.extract_skipped_method,
        r.renamed to R.string.extract_renamed,
        r.executables to R.string.archive_executables,
    ).filter { it.first > 0 }.map { (count, text) -> getString(text, count.toInt()) }
}

/** Fichiers, dossiers et taille d'une extraction finie. */
private fun Context.counts(report: Extraction.Report?): String =
    getString(R.string.extract_counts, (report?.files ?: 0).toInt(), (report?.dirs ?: 0).toInt(), bytes(report?.bytes ?: 0))

/** Où se trouve le résultat : le chemin, ou le nom lisible d'un document. */
private fun resultPlace(path: String): String = where(path)

/** Avancement d'une extraction en cours, d'après son étape (annoncé quand il change). */
private fun Context.stepText(e: Extraction): String = when (e.state) {
    "queued" -> getString(R.string.extract_queued)
    "committing" -> getString(if (e.copiedBytes != null) R.string.extract_copying else R.string.extract_committing)
    else -> getString(R.string.extract_running)
}

/** Fin d'une extraction : annoncée par la zone du résumé. */
private fun Context.endText(e: Extraction): String = when (e.state) {
    "done" -> getString(R.string.extract_finished, counts(e.report))
    "canceled" -> getString(R.string.extract_canceled)
    "interrupted" -> getString(R.string.extract_interrupted)
    else -> failureText(e) ?: getString(R.string.extract_failed, e.errorMessage ?: e.state)
}

/** Ligne de la suppression de l'archive demandée : faite, en échec, ou en cours. */
private fun Context.deletionText(report: Extraction.Report?, asked: Boolean): String? = when {
    report?.trashed == true -> getString(R.string.extract_deleted)
    report?.trashKept == "skipped" -> getString(
        R.string.extract_kept_skipped,
        (report.skippedUnsafe + report.skippedEncrypted + report.skippedMethod).toInt(),
    )
    report?.trashKept == "changed" -> getString(R.string.extract_kept_changed)
    report?.trashError != null -> getString(R.string.extract_delete_failed, report.trashError)
    asked -> getString(R.string.extract_deleting)
    else -> null
}

/**
 * Écran « Extraire l'archive » ; [back] : la flèche et le geste du système. Quitter l'écran
 * n'arrête pas l'extraction : « Annuler l'extraction » l'annule. Le mot de passe n'est gardé
 * qu'en mémoire, le temps de l'appel (jamais dans l'état sauvegardé de l'écran).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ExtractScreen(app: AuroApp, source: ArchiveSource, back: () -> Unit) {
    val context = LocalContext.current
    val key = source.save()
    // L'extraction lancée depuis cet écran : gardée après une rotation, suivie par `Downloads`.
    var extractId by rememberSaveable(key) { mutableStateOf<String?>(null) }
    var deleteAsked by rememberSaveable(key) { mutableStateOf(false) }
    var listing by remember(key) { mutableStateOf<Listing>(Listing.Waiting) }
    var password by remember(key) { mutableStateOf("") }
    var confirm by rememberSaveable(key) { mutableStateOf(false) }
    var delete by rememberSaveable(key) { mutableStateOf(false) }
    // Refus d'`extract.start` : lié au champ qu'il vise, avant que le focus y aille.
    var passwordError by remember(key) { mutableStateOf("") }
    var confirmError by remember(key) { mutableStateOf("") }
    var refusal by remember(key) { mutableStateOf("") }
    var forcePassword by remember(key) { mutableStateOf(false) }
    var forceConfirm by remember(key) { mutableStateOf(false) }
    var starting by remember(key) { mutableStateOf(false) }
    var focusAsk by remember(key) { mutableIntStateOf(0) }
    var focusTarget by remember(key) { mutableStateOf("") }
    val passwordFocus = remember { FocusRequester() }
    val confirmFocus = remember { FocusRequester() }
    // Dernier état connu : `Downloads` peut oublier une extraction après une resynchronisation.
    var seen by remember(key) { mutableStateOf<Extraction?>(null) }
    val live = extractId?.let { app.downloads.extractions[it] }
    if (live != null && live != seen) seen = live
    val extraction = seen?.takeIf { it.id == extractId }

    LaunchedEffect(key) {
        // Écran rendu après un redémarrage du processus : l'extraction n'est plus connue
        // (le moteur arrêté l'a laissée interrompue) ; le formulaire revient.
        if (extractId != null && app.downloads.extractions[extractId] == null && seen == null) extractId = null
        if (extractId != null) return@LaunchedEffect
        app.listArchive(JSONObject(source.params).put("limit", 1)) { reply ->
            listing = reply.fold({ context.listing(it, source.suspect) }, { context.unreadable(it, source.document) })
        }
    }
    LaunchedEffect(focusAsk) {
        if (focusAsk == 0) return@LaunchedEffect
        try { (if (focusTarget == "password") passwordFocus else confirmFocus).requestFocus() } catch (_: IllegalStateException) {}
    }

    val start = start@{
        val read = listing as? Listing.Read ?: return@start
        if (starting) return@start
        passwordError = ""
        confirmError = ""
        refusal = ""
        starting = true
        val showPassword = read.password || forcePassword
        val showConfirm = read.confirm || forceConfirm
        val wantDelete = delete && !source.torrent
        val params = extractParams(
            JSONObject(source.params),
            password = if (showPassword) password else "",
            delete = wantDelete,
            confirm = showConfirm && confirm,
        )
        app.startExtract(params) { reply ->
            starting = false
            // Jamais gardé : le moteur l'a reçu, ou l'a refusé.
            password = ""
            reply.fold(
                { started ->
                    deleteAsked = wantDelete
                    seen = app.downloads.extractions[started.id] ?: started
                    extractId = started.id
                },
                { error ->
                    when (val code = (error as? EngineError)?.code) {
                        "EXTRACT_PASSWORD_NEEDED", "EXTRACT_BAD_PASSWORD" -> {
                            forcePassword = true
                            passwordError = context.getString(
                                if (code == "EXTRACT_BAD_PASSWORD") R.string.extract_bad_password else R.string.extract_password_needed,
                            )
                            focusTarget = "password"
                            focusAsk++
                        }
                        "EXTRACT_CONFIRM" -> {
                            forceConfirm = true
                            confirmError = context.getString(R.string.extract_bomb_confirm)
                            focusTarget = "confirm"
                            focusAsk++
                        }
                        else -> refusal = context.refusalText(code) ?: context.getString(R.string.refused, error.message ?: "")
                    }
                },
            )
        }
    }

    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.extract_title)) },
                navigationIcon = {
                    val backLabel = stringResource(R.string.back)
                    IconButton(onClick = back, modifier = Modifier.semantics { contentDescription = backLabel }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = null)
                    }
                },
            )
        },
    ) { padding ->
        Column(
            Modifier.padding(padding).verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(source.label, style = MaterialTheme.typography.titleMedium)
            // Zone annoncée présente d'avance : lecture, résumé, étape, fin, ou refus.
            val read = listing as? Listing.Read
            val (summary, warn) = when {
                extraction != null && extraction.active -> context.stepText(extraction) to false
                extraction != null -> context.endText(extraction) to (extraction.state == "failed")
                refusal.isNotEmpty() -> refusal to true
                else -> when (val l = listing) {
                    Listing.Waiting -> readingText(source) to false
                    is Listing.Unreadable -> l.text to !l.info
                    is Listing.Read -> l.summary to false
                }
            }
            Text(
                summary,
                color = if (warn) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
            when {
                extraction == null && read != null -> ExtractForm(
                    read,
                    torrent = source.torrent,
                    password = password,
                    changePassword = {
                        password = it
                        passwordError = ""
                    },
                    showPassword = read.password || forcePassword,
                    passwordError = passwordError,
                    passwordFocus = passwordFocus,
                    confirm = confirm,
                    changeConfirm = {
                        confirm = it
                        confirmError = ""
                    },
                    showConfirm = read.confirm || forceConfirm,
                    confirmError = confirmError,
                    confirmFocus = confirmFocus,
                    delete = delete,
                    changeDelete = { delete = it },
                    starting = starting,
                    start = start,
                )
                extraction != null && extraction.active -> {
                    val total = extraction.totalBytes
                    val done = extraction.copiedBytes ?: extraction.doneBytes
                    if (total != null && total > 0) {
                        LinearProgressIndicator(
                            progress = { (done.toDouble() / total).coerceIn(0.0, 1.0).toFloat() },
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Note(stringResource(R.string.extract_bytes, context.bytes(done), context.bytes(total)))
                    } else {
                        LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                        Note(context.bytes(done))
                    }
                    Note(stringResource(R.string.extract_leave_note))
                    OutlinedButton(onClick = { app.cancelExtract(extraction.id) }, modifier = Modifier.fillMaxWidth()) {
                        Text(stringResource(R.string.extract_cancel))
                    }
                }
                extraction != null && extraction.state == "done" -> {
                    extraction.path?.let {
                        Text(stringResource(R.string.extract_result), style = MaterialTheme.typography.titleSmall, modifier = Modifier.semantics { heading() })
                        Text(resultPlace(it))
                    }
                    val notes = context.reportNotes(extraction.report)
                    val deletion = context.deletionText(extraction.report, deleteAsked)
                    for (line in notes) Text("• $line")
                    // Suppression de l'archive, annoncée à part : elle arrive après la fin.
                    if (deletion != null) {
                        Text(deletion, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                    }
                }
            }
        }
    }
}

/** Le formulaire avant l'extraction : destination, alertes, champs utiles, « Extraire ». */
@Composable
private fun ExtractForm(
    read: Listing.Read,
    torrent: Boolean,
    password: String,
    changePassword: (String) -> Unit,
    showPassword: Boolean,
    passwordError: String,
    passwordFocus: FocusRequester,
    confirm: Boolean,
    changeConfirm: (Boolean) -> Unit,
    showConfirm: Boolean,
    confirmError: String,
    confirmFocus: FocusRequester,
    delete: Boolean,
    changeDelete: (Boolean) -> Unit,
    starting: Boolean,
    start: () -> Unit,
) {
    if (read.alerts.isNotEmpty()) {
        Text(stringResource(R.string.archive_alerts), style = MaterialTheme.typography.titleSmall, modifier = Modifier.semantics { heading() })
        for (alert in read.alerts) Text("• $alert", color = MaterialTheme.colorScheme.error)
    }
    Note(stringResource(R.string.extract_where))
    if (showPassword) {
        OutlinedTextField(
            value = password,
            onValueChange = changePassword,
            label = { Text(stringResource(R.string.extract_password)) },
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
            isError = passwordError.isNotEmpty(),
            supportingText = {
                Text(passwordError.ifEmpty { stringResource(R.string.extract_password_note) })
            },
            modifier = Modifier
                .fillMaxWidth()
                .focusRequester(passwordFocus)
                .semantics { if (passwordError.isNotEmpty()) error(passwordError) },
        )
    }
    if (showConfirm) {
        CheckRow(
            stringResource(R.string.extract_confirm),
            confirm,
            modifier = Modifier
                .focusRequester(confirmFocus)
                .semantics { if (confirmError.isNotEmpty()) error(confirmError) },
            change = changeConfirm,
        )
        if (confirmError.isNotEmpty()) ErrorZone(confirmError)
    }
    if (!torrent) {
        CheckRow(stringResource(R.string.extract_delete), delete, change = changeDelete)
        Note(stringResource(R.string.extract_delete_note))
    }
    Spacer(Modifier.height(4.dp))
    Button(onClick = start, enabled = !starting, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(R.string.extract_go))
    }
}

/**
 * Section « Dernière extraction » des détails d'une tâche et de la fiche de la bibliothèque
 * (comme `extractionLines` de la page) : rien sans extraction.
 */
@Composable
fun LastExtraction(extraction: Extraction?) {
    val e = extraction ?: return
    val context = LocalContext.current
    val lines = remember(e) { context.extractionLines(e) }
    Spacer(Modifier.height(8.dp))
    Text(stringResource(R.string.extract_last), style = MaterialTheme.typography.titleSmall, modifier = Modifier.semantics { heading() })
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
        for (line in lines) Text(line, style = MaterialTheme.typography.bodyMedium)
    }
}

/** Lignes de la dernière extraction : état et date, raison, résultat, bilan, suppression. */
private fun Context.extractionLines(e: Extraction): List<String> {
    val at = date(e.finishedAt ?: e.createdAt)
    val head = when (e.state) {
        "queued" -> getString(R.string.extract_head_queued)
        "running", "committing" -> getString(R.string.extract_head_running)
        "done" -> getString(if (e.byRule) R.string.extract_head_done_rule else R.string.extract_head_done, at)
        "failed" -> getString(if (e.byRule) R.string.extract_head_failed_rule else R.string.extract_head_failed, at)
        "canceled" -> getString(R.string.extract_head_canceled, at)
        "interrupted" -> getString(R.string.extract_head_interrupted, at)
        "refused" -> getString(if (e.byRule) R.string.extract_head_refused_rule else R.string.extract_head_refused, at)
        else -> getString(R.string.extract_head_running)
    }
    val lines = mutableListOf(head)
    if (e.state == "failed" || e.state == "refused") {
        // Refus d'une règle : rien à cocher ni à taper ici.
        val reason = when {
            e.state == "refused" && e.errorCode == "EXTRACT_CONFIRM" -> getString(R.string.extract_refused_bomb)
            e.state == "refused" && e.errorCode == "EXTRACT_PASSWORD_NEEDED" -> getString(R.string.extract_refused_password)
            else -> failureText(e)
        }
        (reason ?: e.errorMessage)?.let { lines += it }
    }
    if (e.state == "done") {
        e.path?.let { lines += resultPlace(it) }
        lines += counts(e.report)
        lines += reportNotes(e.report)
        deletionText(e.report, asked = false)?.let { lines += it }
    }
    return lines
}

/**
 * La plus récente de [known] (lue par `task.get` ou `history.list`) et des extractions vues
 * depuis par [app] pour cette tâche ou cette entrée (une extraction partie de la tâche vaut
 * aussi pour son entrée, et l'inverse, comme sur la page).
 */
fun latestExtraction(app: AuroApp, known: Extraction?, taskId: String?, historyId: String?): Extraction? {
    var best = known
    for (e in app.downloads.extractions.values) {
        val same = if (historyId != null && e.historyId != null) e.historyId == historyId else taskId != null && e.taskId == taskId
        if (same && e.newerThan(best)) best = e
    }
    return best
}
