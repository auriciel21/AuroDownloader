package org.aurodownloader.ui

import android.content.Context
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.aurodownloader.AuroApp
import org.aurodownloader.R
import org.aurodownloader.engine.LIBRARY_TYPES
import org.aurodownloader.engine.MAX_PROJECT_NAME
import org.aurodownloader.engine.Project
import org.aurodownloader.engine.ProjectForm
import org.aurodownloader.engine.ProjectParams
import org.aurodownloader.engine.ProjectSchedule
import org.aurodownloader.engine.folderName
import org.aurodownloader.engine.projectParams
import org.aurodownloader.engine.sortedProjects
import java.io.File
import java.time.DayOfWeek
import java.time.format.TextStyle
import java.util.Locale

/** Éditeur d'un nouveau projet (`project:new`) ou d'un projet enregistré (`project:<id>`). */
const val SCREEN_PROJECT = "project:"
const val NEW_PROJECT = "new"

/**
 * Onglet « Projets » (phase 10, étape 2, SPEC §4.4) : les projets du moteur, chacun lu d'un
 * tenant ; le toucher ouvre ses actions. « Nouveau projet » ouvre l'éditeur.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ProjectsScreen(
    app: AuroApp,
    snackbar: SnackbarHostState,
    edit: (String) -> Unit,
    settings: () -> Unit,
    tabs: @Composable () -> Unit,
) {
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.tab_projects)) },
                actions = {
                    val settingsLabel = stringResource(R.string.settings)
                    IconButton(onClick = settings, modifier = Modifier.semantics { contentDescription = settingsLabel }) {
                        Icon(Icons.Filled.Settings, contentDescription = null)
                    }
                },
            )
        },
        bottomBar = tabs,
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        Column(
            Modifier.padding(padding).verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Note(stringResource(R.string.projects_note))
            Button(onClick = { edit(NEW_PROJECT) }, modifier = Modifier.fillMaxWidth()) {
                Text(stringResource(R.string.project_new))
            }
            val list = sortedProjects(app.downloads.projects.values)
            if (list.isEmpty()) Note(stringResource(R.string.projects_empty))
            for (project in list) {
                HorizontalDivider()
                ProjectRow(project) { chosen = project.id }
            }
        }
    }
    val project = chosen?.let { app.downloads.projects[it] }
    if (project != null) {
        ProjectDialog(app, snackbar, project, close = { chosen = null }, edit = {
            chosen = null
            edit(project.id)
        })
    }
}

/** Une ligne : nom, sorte et programme, état ; lue d'un seul tenant. */
@Composable
private fun ProjectRow(project: Project, open: () -> Unit) {
    val context = LocalContext.current
    Column(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clickable(role = Role.Button, onClick = open)
            .padding(vertical = 6.dp),
    ) {
        Text(project.name)
        Text(
            stringResource(R.string.project_line, context.kindName(project), context.scheduleText(project.schedule)),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        val state = context.stateLine(project)
        Text(
            state,
            style = MaterialTheme.typography.bodySmall,
            color = if (project.feedError != null && !project.feedReading) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** Actions d'un projet : lancer, pause ou reprise, modifier, supprimer ; refus dans la boîte. */
@Composable
private fun ProjectDialog(app: AuroApp, snackbar: SnackbarHostState, project: Project, close: () -> Unit, edit: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var error by rememberSaveable(project.id) { mutableStateOf("") }
    var confirmDelete by remember { mutableStateOf(false) }
    val say: (String) -> Unit = { text -> scope.launch { snackbar.showSnackbar(text) } }
    val refused: (Throwable) -> Unit = { error = context.getString(R.string.refused, it.message ?: "") }
    AlertDialog(
        onDismissRequest = close,
        title = { Text(project.name) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(stringResource(R.string.project_line, context.kindName(project), context.scheduleText(project.schedule)))
                Text(context.stateLine(project), style = MaterialTheme.typography.bodySmall)
                Text(stringResource(R.string.project_address, project.pageUrl), style = MaterialTheme.typography.bodySmall)
                project.destDir?.let { Text(stringResource(R.string.project_folder, it), style = MaterialTheme.typography.bodySmall) }
                when {
                    project.videos -> Note(stringResource(R.string.project_videos_note))
                    project.copySite -> Note(stringResource(R.string.project_site_note))
                }
                ErrorZone(error)
                if (!project.videos) {
                    OutlinedButton(onClick = {
                        error = ""
                        app.projects.run(project.id) { reply ->
                            reply.onSuccess {
                                close()
                                say(context.getString(R.string.project_started, project.name))
                            }.onFailure(refused)
                        }
                    }, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.project_run)) }
                }
                OutlinedButton(onClick = {
                    error = ""
                    val pause = !project.paused
                    app.projects.pause(project.id, pause) { failure ->
                        if (failure == null) {
                            close()
                            say(context.getString(if (pause) R.string.project_paused_done else R.string.project_resumed, project.name))
                        } else {
                            refused(failure)
                        }
                    }
                }, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(if (project.paused) R.string.project_resume else R.string.project_pause))
                }
                if (project.editable) {
                    OutlinedButton(onClick = edit, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.project_edit)) }
                }
                OutlinedButton(onClick = { confirmDelete = true }, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.project_delete))
                }
            }
        },
        confirmButton = { TextButton(onClick = close) { Text(stringResource(R.string.close)) } },
    )
    if (confirmDelete) {
        Confirm(
            title = stringResource(R.string.project_delete_title),
            text = stringResource(R.string.project_delete_text, project.name),
            confirm = stringResource(R.string.project_delete_confirm),
            dismiss = { confirmDelete = false },
        ) {
            confirmDelete = false
            app.projects.delete(project.id) { failure ->
                if (failure == null) {
                    close()
                    say(context.getString(R.string.project_deleted, project.name))
                } else {
                    refused(failure)
                }
            }
        }
    }
}

/**
 * Éditeur d'un projet « fichiers d'une page » ou d'un flux : nom, adresse, types, profondeur
 * ou premiers éléments, programme. Un nouveau projet va dans le dossier des téléchargements,
 * sous un sous-dossier à son nom ; un projet modifié garde son dossier et ce que l'éditeur ne
 * montre pas.
 */
@Composable
fun ProjectEditScreen(app: AuroApp, snackbar: SnackbarHostState, id: String, back: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val keep = if (id == NEW_PROJECT) null else app.downloads.projects[id]
    if (id != NEW_PROJECT && keep == null) {
        // Supprimé pendant ce temps (autre appareil, import) : rien à modifier.
        SubScreen(stringResource(R.string.project_edit_title), snackbar, back) { Note(stringResource(R.string.project_gone)) }
        return
    }
    val start = keep?.let { ProjectForm.of(it) } ?: ProjectForm.blank(feed = false)
    var feed by rememberSaveable(id) { mutableStateOf(start.feed) }
    var name by rememberSaveable(id) { mutableStateOf(start.name) }
    var url by rememberSaveable(id) { mutableStateOf(start.url) }
    var types by rememberSaveable(id) { mutableStateOf(start.types.toList()) }
    var extra by rememberSaveable(id) { mutableStateOf(start.extra) }
    var depth by rememberSaveable(id) { mutableStateOf(start.depth) }
    var newOnly by rememberSaveable(id) { mutableStateOf(start.newOnly) }
    var first by rememberSaveable(id) { mutableStateOf(start.first) }
    var mode by rememberSaveable(id) { mutableStateOf(start.mode) }
    var time by rememberSaveable(id) { mutableStateOf(start.time) }
    var days by rememberSaveable(id) { mutableStateOf(start.days.toList()) }
    var every by rememberSaveable(id) { mutableStateOf(start.every) }
    var hours by rememberSaveable(id) { mutableStateOf(start.hours) }
    var error by rememberSaveable(id) { mutableStateOf("") }
    var saving by remember { mutableStateOf(false) }
    val folder = remember { if (keep == null) app.projectDir() else null }
    SubScreen(stringResource(if (keep == null) R.string.project_new else R.string.project_edit_title), snackbar, back) {
        if (keep == null) {
            Heading(stringResource(R.string.project_kind))
            Column(Modifier.selectableGroup()) {
                RadioRow(stringResource(R.string.project_kind_files), !feed) {
                    feed = false
                    if (mode == "every" && every == "1" && hours) mode = "manual"
                }
                RadioRow(stringResource(R.string.project_kind_feed), feed) {
                    // Un nouveau flux se lit toutes les heures (comme la page) ; un programme choisi reste.
                    if (!feed && mode == "manual") {
                        mode = "every"
                        every = "1"
                        hours = true
                    }
                    feed = true
                }
            }
        }
        OutlinedTextField(
            value = name,
            onValueChange = { name = it.take(MAX_PROJECT_NAME) },
            label = { Text(stringResource(R.string.project_name)) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        OutlinedTextField(
            value = url,
            onValueChange = { url = it },
            label = { Text(stringResource(if (feed) R.string.project_feed_url else R.string.project_page)) },
            singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
            modifier = Modifier.fillMaxWidth(),
        )
        Heading(stringResource(R.string.project_types))
        Chips(null, inset = false) {
            for (type in LIBRARY_TYPES) {
                val on = type in types
                FilterChip(
                    selected = on,
                    onClick = { types = if (on) types - type else types + type },
                    label = { Text(context.typeName(type)) },
                )
            }
        }
        OutlinedTextField(
            value = extra,
            onValueChange = { extra = it },
            label = { Text(stringResource(R.string.project_extra)) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        Note(stringResource(R.string.project_types_note))
        if (feed) {
            OutlinedTextField(
                value = first,
                onValueChange = { first = it.filter(Char::isDigit).take(3) },
                label = { Text(stringResource(R.string.project_first)) },
                singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                modifier = Modifier.fillMaxWidth(),
            )
        } else {
            Heading(stringResource(R.string.project_depth))
            Chips(null, inset = false) {
                // Le chiffre seul, lu après le titre « Profondeur » : un nom posé sur la puce n'arrive pas
                // jusqu'à l'élément touché dans l'arbre d'Android (AccessibilityTest).
                for (n in 1..5) {
                    FilterChip(selected = depth == n, onClick = { depth = n }, label = { Text(n.toString()) })
                }
            }
            Note(stringResource(R.string.project_depth_note))
            CheckRow(stringResource(R.string.project_new_only), newOnly) { newOnly = it }
            Note(stringResource(R.string.project_new_only_note))
        }
        Heading(stringResource(R.string.project_schedule))
        Column(Modifier.selectableGroup()) {
            RadioRow(stringResource(R.string.schedule_mode_manual), mode == "manual") { mode = "manual" }
            RadioRow(stringResource(R.string.schedule_mode_time), mode == "time") { mode = "time" }
            RadioRow(stringResource(R.string.schedule_mode_every), mode == "every") { mode = "every" }
        }
        when (mode) {
            "time" -> {
                OutlinedTextField(
                    value = time,
                    onValueChange = { time = it.take(5) },
                    label = { Text(stringResource(R.string.project_time)) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.fillMaxWidth(),
                )
                Heading(stringResource(R.string.project_days))
                Chips(null, inset = false) {
                    for (day in 1..7) {
                        val on = day in days
                        FilterChip(
                            selected = on,
                            onClick = { days = if (on) days - day else (days + day).sorted() },
                            label = { Text(DayOfWeek.of(day).getDisplayName(TextStyle.FULL_STANDALONE, Locale.getDefault())) },
                        )
                    }
                }
                Note(stringResource(R.string.project_days_note))
            }
            "every" -> {
                OutlinedTextField(
                    value = every,
                    onValueChange = { every = it.filter(Char::isDigit).take(6) },
                    label = { Text(stringResource(R.string.project_every)) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                    modifier = Modifier.fillMaxWidth(),
                )
                Column(Modifier.selectableGroup()) {
                    RadioRow(stringResource(R.string.unit_minutes), !hours) { hours = false }
                    RadioRow(stringResource(R.string.unit_hours), hours) { hours = true }
                }
                Note(stringResource(R.string.project_every_note))
            }
        }
        Note(stringResource(R.string.project_network_note))
        val shownFolder = keep?.destDir ?: folder?.let { File(it, folderName(name.ifBlank { "…" })).path }
        if (shownFolder != null) Note(stringResource(R.string.project_folder, shownFolder))
        ErrorZone(error)
        Button(enabled = !saving, onClick = {
            val form = ProjectForm(
                feed = feed, name = name, url = url, types = types.toSet(), extra = extra, depth = depth,
                newOnly = newOnly, first = first, mode = mode, time = time, days = days.toSet(), every = every, hours = hours,
            )
            when (val result = projectParams(form, keep, folder)) {
                is ProjectParams.Refused -> error = context.getString(
                    when (result.field) {
                        "name" -> R.string.project_err_name
                        "url" -> R.string.project_err_url
                        "first" -> R.string.project_err_first
                        "time" -> R.string.project_err_time
                        else -> R.string.project_err_every
                    },
                )
                is ProjectParams.Ready -> {
                    error = ""
                    saving = true
                    app.projects.set(result.params) { reply ->
                        saving = false
                        reply.onSuccess {
                            scope.launch { snackbar.showSnackbar(context.getString(R.string.project_saved, name.trim())) }
                            back()
                        }.onFailure { error = context.getString(R.string.refused, it.message ?: "") }
                    }
                }
            }
        }, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.save)) }
    }
}

@Composable
private fun Heading(text: String) {
    Text(text, style = MaterialTheme.typography.titleSmall, modifier = Modifier.semantics { heading() })
}

/** Sorte d'un projet, lisible. */
private fun Context.kindName(p: Project): String = getString(
    when {
        p.videos -> R.string.project_kind_videos
        p.isFeed -> R.string.project_kind_feed
        p.copySite -> R.string.project_kind_site
        else -> R.string.project_kind_files
    },
)

/** Programme lisible : à la main, à heure fixe (jours), à intervalle. */
private fun Context.scheduleText(s: ProjectSchedule?): String {
    if (s == null) return getString(R.string.schedule_manual)
    val every = s.every
    if (every != null) {
        return if (every % 60 == 0) {
            resources.getQuantityString(R.plurals.schedule_every_hours, every / 60, every / 60)
        } else {
            getString(R.string.schedule_every_minutes, every)
        }
    }
    val time = s.time ?: ""
    return when {
        s.days.isEmpty() -> getString(R.string.schedule_once, time)
        s.days.toSet() == (1..7).toSet() -> getString(R.string.schedule_daily, time)
        else -> getString(
            R.string.schedule_days,
            s.days.sorted().joinToString(", ") { DayOfWeek.of(it).getDisplayName(TextStyle.SHORT, Locale.getDefault()) },
            time,
        )
    }
}

/** État d'un projet : lecture en cours, dernier passage d'un flux, pause, prochain passage. */
private fun Context.stateLine(p: Project): String {
    val parts = mutableListOf<String>()
    when {
        p.feedReading -> parts += getString(R.string.project_reading)
        p.isFeed && p.feedError != null -> parts += getString(R.string.project_feed_error, p.feedError ?: "")
        p.isFeed && p.feedFound != null -> parts += resources.getQuantityString(R.plurals.project_feed_found, p.feedFound ?: 0, p.feedFound ?: 0)
    }
    val last = p.lastRunAt
    parts += if (last != null) getString(R.string.project_last, date(last)) else getString(R.string.project_never)
    val next = p.nextRunAt
    when {
        p.paused -> parts += getString(R.string.project_paused)
        next != null -> parts += getString(R.string.project_next, date(next))
    }
    return parts.joinToString(" · ")
}
