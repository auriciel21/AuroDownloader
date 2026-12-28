package org.aurodownloader.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.aurodownloader.AuroApp
import org.aurodownloader.Destination
import org.aurodownloader.R
import org.aurodownloader.engine.MetalinkSheet
import org.aurodownloader.engine.Task
import org.aurodownloader.engine.TaskSource
import org.aurodownloader.engine.canAddMirror
import org.aurodownloader.engine.isWebAddress

// Metalink et miroirs (SPEC §7.7 et §4.4, phase 11, étape 3, lot 2).

/** Fichiers d'un Metalink ouvert, à cocher, avec ceux que le moteur a écartés et pourquoi. */
@Composable
fun MetalinkDialog(app: AuroApp, sheet: MetalinkSheet) {
    val context = LocalContext.current
    val files = sheet.files.value
    val close = { app.metalink.value = null }
    AlertDialog(
        // Un appui à côté ou « Retour » ferme ; pas pendant l'ajout, dont le bilan se perdrait.
        onDismissRequest = { if (!sheet.busy.value) close() },
        modifier = Modifier.safeDrawingPadding(),
        title = { Text(stringResource(R.string.metalink_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(sheet.name, style = MaterialTheme.typography.bodySmall)
                val target = sheet.dest ?: app.tree.value
                if (target is Destination.Tree) {
                    Note(stringResource(R.string.metalink_folder_note, app.defaultFolder().path))
                }
                // Zones annoncées, présentes d'avance : la lecture puis son résultat, les refus.
                Text(
                    when {
                        files != null -> stringResource(R.string.metalink_count, files.size)
                        sheet.error.value.isEmpty() -> stringResource(R.string.metalink_reading)
                        else -> ""
                    },
                    Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
                ErrorZone(sheet.error.value)
                if (files != null) {
                    if (files.size > 1) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            // « Tout cocher » laisse décochés ceux déjà téléchargés (SPEC §7.29).
                            TextButton(onClick = { sheet.chosen.value += files.map { it.index }.toSet() - sheet.known.value }) {
                                Text(stringResource(R.string.check_all))
                            }
                            TextButton(onClick = { sheet.chosen.value = emptySet() }) { Text(stringResource(R.string.check_none)) }
                        }
                    }
                    LazyColumn(Modifier.weight(1f, fill = false)) {
                        items(files, key = { it.index }) { file ->
                            val text = file.size?.let { stringResource(R.string.metalink_size, file.path, context.bytes(it)) } ?: file.path
                            CheckRow(
                                if (file.index in sheet.known.value) stringResource(R.string.metalink_known, text) else text,
                                checked = file.index in sheet.chosen.value,
                                enabled = !sheet.busy.value,
                            ) { on -> sheet.chosen.value = if (on) sheet.chosen.value + file.index else sheet.chosen.value - file.index }
                        }
                        items(sheet.ignored.value) { (name, reason) -> Note(stringResource(R.string.metalink_ignored, name, reason)) }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = { app.addMetalink(sheet) }, enabled = !files.isNullOrEmpty() && !sheet.busy.value) {
                Text(stringResource(R.string.add))
            }
        },
        dismissButton = {
            TextButton(onClick = close, enabled = !sheet.busy.value) { Text(stringResource(R.string.cancel)) }
        },
    )
}

/**
 * Sources d'un téléchargement HTTP dans ses détails : la référence et ses miroirs quand il y en
 * a plusieurs, et « Ajouter un miroir… » tant qu'il en accepte. Relues toutes les deux secondes
 * pendant le téléchargement, application à l'écran.
 */
@Composable
internal fun SourcesSection(app: AuroApp, task: Task, say: (String) -> Unit) {
    if (task.kind != "http") return
    var sources by remember(task.id) { mutableStateOf<List<TaskSource>>(emptyList()) }
    var reload by remember(task.id) { mutableIntStateOf(0) }
    LaunchedEffect(task.id, task.state, reload) {
        while (true) {
            if (app.background.visible) app.sources(task.id) { sources = it }
            if (task.state != "active") break
            delay(2_000)
        }
    }
    if (sources.size > 1) {
        Text(
            stringResource(R.string.sources),
            style = MaterialTheme.typography.titleMedium,
            modifier = Modifier.semantics { heading() },
        )
        for (source in sources) {
            Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
                val role = if (source.rank == 0) stringResource(R.string.source_main) else stringResource(R.string.source_mirror, source.rank)
                val state = when (source.state) {
                    "ok" -> stringResource(R.string.source_ok)
                    "slow" -> stringResource(R.string.source_slow)
                    "failed" -> stringResource(R.string.source_failed)
                    else -> stringResource(R.string.source_unknown)
                }
                val why = source.lastError?.takeIf { source.state != "ok" }
                val bad = if (source.badPieces > 0) " · " + stringResource(R.string.source_bad_pieces, source.badPieces) else ""
                Text("$role — " + (why?.let { stringResource(R.string.source_why, state, it) } ?: state) + bad)
                Note(source.url)
            }
        }
    }
    if (!canAddMirror(task, sources)) return
    var adding by rememberSaveable(task.id) { mutableStateOf(false) }
    OutlinedButton(onClick = { adding = true }, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.mirror_add)) }
    if (adding) {
        val added = stringResource(R.string.mirror_added)
        MirrorDialog(
            dismiss = { adding = false },
            add = { url, done ->
                app.addMirror(task.id, url) { error ->
                    if (error == null) {
                        adding = false
                        reload += 1
                        say(added)
                    }
                    done(error)
                }
            },
        )
    }
}

/** L'adresse d'un miroir ; le refus du moteur (autre fichier, adresse injoignable) s'y affiche. */
@Composable
private fun MirrorDialog(dismiss: () -> Unit, add: (String, (Throwable?) -> Unit) -> Unit) {
    val context = LocalContext.current
    var url by rememberSaveable { mutableStateOf("") }
    var error by rememberSaveable { mutableStateOf("") }
    var checking by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = dismiss,
        properties = FORM_DIALOG,
        modifier = Modifier.safeDrawingPadding(),
        title = { Text(stringResource(R.string.mirror_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Note(stringResource(R.string.mirror_note))
                OutlinedTextField(
                    value = url,
                    onValueChange = {
                        url = it
                        error = ""
                    },
                    label = { Text(stringResource(R.string.address)) },
                    singleLine = true,
                    isError = error.isNotEmpty(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    modifier = Modifier.fillMaxWidth(),
                )
                ErrorZone(error)
                Text(
                    if (checking) stringResource(R.string.mirror_checking) else "",
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
        },
        confirmButton = {
            TextButton(
                enabled = !checking,
                onClick = {
                    if (!isWebAddress(url)) {
                        error = context.getString(R.string.mirror_scheme)
                    } else {
                        error = ""
                        checking = true
                        add(url.trim()) { refusal ->
                            checking = false
                            if (refusal != null) error = context.getString(R.string.refused, refusal.message ?: "")
                        }
                    }
                },
            ) { Text(stringResource(R.string.add)) }
        },
        dismissButton = { TextButton(onClick = dismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
