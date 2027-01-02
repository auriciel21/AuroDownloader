package org.aurodownloader.ui

import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import org.aurodownloader.AuroApp
import org.aurodownloader.R

// Nouvelle version de l'application (SPEC §7.35) : bandeau de la liste, boîte, réglages.

/** Bandeau en haut des téléchargements ; rien sans version plus récente, ou repoussée. */
@Composable
fun UpdateBanner(app: AuroApp) {
    val release = app.updates.banner ?: return
    val color = MaterialTheme.colorScheme.onPrimaryContainer
    Column(
        Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.primaryContainer).padding(horizontal = 16.dp, vertical = 8.dp),
    ) {
        Text(stringResource(R.string.update_available, release.version), color = color)
        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
            TextButton(onClick = app.updates::postpone) { Text(stringResource(R.string.update_later), color = color) }
            TextButton(onClick = app.updates::show) { Text(stringResource(R.string.update_see), color = color) }
        }
    }
}

/** Boîte « Nouvelle version » : nouveautés, téléchargement, puis installateur d'Android. */
@Composable
fun UpdateDialog(app: AuroApp, openPage: (String) -> Unit) {
    val updates = app.updates
    val release = updates.found.value
    if (!updates.shown.value || release == null) return
    val context = LocalContext.current
    val activity = LocalActivity.current
    val task = updates.task
    val ready = updates.ready() != null
    LaunchedEffect(ready) { if (ready && activity != null) updates.readyNow(activity) }
    AlertDialog(
        onDismissRequest = updates::close,
        title = { Text(stringResource(R.string.update_title, release.version)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                // L'état d'abord : les nouveautés peuvent être longues.
                val state = when {
                    release.apk == null -> stringResource(R.string.update_page_only)
                    ready && !updates.allowed.value -> stringResource(R.string.update_allow_note)
                    ready -> stringResource(R.string.update_ready_note)
                    task != null && task.state != "completed" -> context.summary(task)
                    else -> stringResource(R.string.update_download_note, context.bytes(release.apk.size))
                }
                Text(state, Modifier.semantics { if (task == null || ready) liveRegion = LiveRegionMode.Polite })
                if (task != null && !ready && task.state != "completed") {
                    val fraction = task.fraction
                    if (fraction == null) LinearProgressIndicator(Modifier.fillMaxWidth())
                    else LinearProgressIndicator(progress = { fraction }, Modifier.fillMaxWidth())
                }
                updates.error.value?.let {
                    Text(it, Modifier.semantics { liveRegion = LiveRegionMode.Assertive }, color = MaterialTheme.colorScheme.error)
                }
                // Du texte, tel que la publication le donne.
                if (release.notes.isNotEmpty()) Text(release.notes, style = MaterialTheme.typography.bodySmall)
                TextButton(onClick = { openPage(release.page) }) { Text(stringResource(R.string.update_open_page)) }
            }
        },
        confirmButton = {
            when {
                release.apk == null -> {}
                ready -> TextButton(onClick = { activity?.let(updates::install) }) {
                    Text(stringResource(if (updates.allowed.value) R.string.update_install else R.string.update_allow))
                }
                task != null && task.canResume -> TextButton(onClick = {
                    app.act("task.resume", task.id) { refused ->
                        updates.error.value = refused?.let { context.getString(R.string.refused, it.message ?: "") }
                    }
                }) { Text(stringResource(R.string.resume)) }
                task == null || task.state in setOf("completed", "cancelled") ->
                    TextButton(onClick = updates::download, enabled = !updates.busy) { Text(stringResource(R.string.update_download)) }
                else -> {}
            }
        },
        dismissButton = { TextButton(onClick = updates::close) { Text(stringResource(R.string.close)) } },
    )
}

/** Réglages, au-dessus d'« À propos » : recherche automatique et « Rechercher maintenant ». */
@Composable
fun UpdateSettings(app: AuroApp) {
    val updates = app.updates
    Toggle(stringResource(R.string.update_auto), stringResource(R.string.update_auto_note), updates.enabled.value, updates::setEnabled)
    OutlinedButton(
        onClick = { updates.check(manual = true) },
        enabled = !updates.checking.value,
        modifier = Modifier.fillMaxWidth(),
    ) { Text(stringResource(if (updates.checking.value) R.string.update_checking else R.string.update_check)) }
    Text(
        updates.outcome.value ?: "",
        Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}
