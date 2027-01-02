package org.aurodownloader.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.DateRange
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import org.aurodownloader.AuroApp
import org.aurodownloader.R
import org.aurodownloader.engine.EngineError
import org.aurodownloader.engine.HistoryEntry
import org.aurodownloader.engine.Inside
import org.aurodownloader.engine.VirusTotalReport
import org.aurodownloader.engine.LIBRARY_PERIODS
import org.aurodownloader.engine.LIBRARY_TYPES
import org.aurodownloader.engine.LibraryStats
import org.aurodownloader.engine.StatsRow
import java.io.File
import java.text.SimpleDateFormat
import java.util.Locale

/** Ce que l'activité fait pour une entrée : ouvrir, partager, ouvrir une page web. */
class EntryActions(
    val open: (HistoryEntry) -> Unit,
    val share: (HistoryEntry) -> Unit,
    val openPage: (String) -> Unit,
)

/** Icône « télécharger » (flèche vers un plateau), absente du jeu d'icônes de base. */
private val DownloadIcon: ImageVector = ImageVector.Builder("Download", 24.dp, 24.dp, 24f, 24f).apply {
    path(fill = SolidColor(Color.Black)) {
        moveTo(11f, 4f); lineTo(13f, 4f); lineTo(13f, 12.2f); lineTo(16.6f, 8.6f); lineTo(18f, 10f)
        lineTo(12f, 16f); lineTo(6f, 10f); lineTo(7.4f, 8.6f); lineTo(11f, 12.2f); close()
        moveTo(5f, 18f); lineTo(19f, 18f); lineTo(19f, 20f); lineTo(5f, 20f); close()
    }
}.build()

/**
 * Onglets du bas (SPEC §7.23, « Bibliothèque sous Android », décision : onglets en bas ;
 * « Projets », phase 10, étape 2) : `list`, `library`, `projects`. Le texte nomme chaque
 * onglet ; l'icône n'a pas de nom à elle (essai TalkBack du 2026-11-18).
 */
@Composable
fun MainTabs(current: String, choose: (String) -> Unit) {
    NavigationBar {
        NavigationBarItem(
            selected = current == "list",
            onClick = { choose("list") },
            icon = { Icon(DownloadIcon, contentDescription = null) },
            label = { Text(stringResource(R.string.tab_downloads)) },
        )
        NavigationBarItem(
            selected = current == "library",
            onClick = { choose("library") },
            icon = { Icon(Icons.AutoMirrored.Filled.List, contentDescription = null) },
            label = { Text(stringResource(R.string.tab_library)) },
        )
        NavigationBarItem(
            selected = current == "projects",
            onClick = { choose("projects") },
            icon = { Icon(Icons.Filled.DateRange, contentDescription = null) },
            label = { Text(stringResource(R.string.tab_projects)) },
        )
    }
}

/** Nom lisible d'un type de fichier (`rules::CATEGORIES`). */
internal fun Context.typeName(type: String?): String = when (type) {
    "video" -> getString(R.string.type_video)
    "music" -> getString(R.string.type_music)
    "documents" -> getString(R.string.type_documents)
    "compressed" -> getString(R.string.type_compressed)
    "images" -> getString(R.string.type_images)
    "programs" -> getString(R.string.type_programs)
    "other" -> getString(R.string.type_other)
    else -> type ?: "?"
}

private fun Context.periodName(days: Int): String = when (days) {
    7 -> getString(R.string.period_week)
    30 -> getString(R.string.period_month)
    else -> getString(R.string.period_year)
}

/** Marques d'une entrée : introuvable, suspect, échec ou annulé. */
private fun Context.marks(entry: HistoryEntry): List<String> = buildList {
    if (entry.present == false) add(getString(R.string.entry_missing))
    if (entry.isSuspect) add(getString(R.string.entry_suspect))
    when (entry.finalState) {
        "failed" -> add(getString(R.string.state_failed))
        "cancelled" -> add(getString(R.string.state_cancelled))
    }
}

/** « Contient : notice.pdf et 3 autres » (SPEC §7.37). */
private fun Context.insideText(inside: Inside): String {
    val more = inside.count - 1
    return if (more == 0) getString(R.string.entry_inside, inside.first)
    else resources.getQuantityString(R.plurals.entry_inside_more, more, inside.first, more)
}

/** Chemins des fichiers trouvés, un par ligne, et combien d'autres ne sont pas montrés. */
private fun Context.insideLines(inside: Inside): String {
    val more = inside.count - inside.names.size
    val rest = if (more > 0) listOf(resources.getQuantityString(R.plurals.inside_rest, more, more)) else emptyList()
    return (inside.names + rest).joinToString("\n")
}

/**
 * Bibliothèque : recherche à syntaxe (lue par le moteur), puces Type et Période, entrées
 * par pages de 50 au fil du défilement ; un appui ouvre la fiche d'une entrée.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LibraryScreen(
    app: AuroApp,
    snackbar: SnackbarHostState,
    entry: (String) -> Unit,
    stats: () -> Unit,
    settings: () -> Unit,
    tabs: @Composable () -> Unit,
) {
    val library = app.library
    val context = LocalContext.current
    var help by rememberSaveable { mutableStateOf(false) }
    val key = "${library.search.value}|${library.type.value}|${library.days.value}"
    // Relue quand la recherche ou une puce change (après une pause de la frappe) ; pas au
    // retour d'une fiche, qui garderait sinon sa place dans la liste.
    LaunchedEffect(key) {
        if (library.loadedKey != key) {
            if (library.loaded.value) delay(350)
            library.loadedKey = key
            library.reload()
        }
    }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.tab_library)) },
                actions = {
                    TextButton(onClick = stats) { Text(stringResource(R.string.stats)) }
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
        Column(Modifier.padding(padding)) {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp, top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                OutlinedTextField(
                    value = library.search.value,
                    onValueChange = { library.search.value = it },
                    label = { Text(stringResource(R.string.library_search)) },
                    placeholder = { Text(stringResource(R.string.library_search_hint)) },
                    singleLine = true,
                    modifier = Modifier.weight(1f),
                )
                val helpLabel = stringResource(R.string.search_help)
                IconButton(onClick = { help = true }, modifier = Modifier.semantics { contentDescription = helpLabel }) {
                    Icon(Icons.Filled.Info, contentDescription = null)
                }
            }
            Chips(stringResource(R.string.f_type)) {
                for (type in LIBRARY_TYPES) {
                    val on = library.type.value == type
                    FilterChip(
                        selected = on,
                        onClick = { library.type.value = if (on) null else type },
                        label = { Text(context.typeName(type)) },
                    )
                }
            }
            Chips(stringResource(R.string.f_period)) {
                for (days in LIBRARY_PERIODS) {
                    val on = library.days.value == days
                    FilterChip(
                        selected = on,
                        onClick = { library.days.value = if (on) null else days },
                        label = { Text(context.periodName(days)) },
                    )
                }
            }
            // Refus du moteur (zone annoncée, présente d'avance : docs/ACCESSIBILITE.md).
            Text(
                library.error.value,
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.padding(horizontal = 16.dp).semantics { liveRegion = LiveRegionMode.Polite },
            )
            val entries = library.entries
            if (library.loaded.value && entries.isEmpty() && library.error.value.isEmpty()) {
                Text(stringResource(R.string.library_empty), Modifier.padding(24.dp))
            } else {
                val listState = rememberLazyListState()
                val nearEnd by remember {
                    derivedStateOf {
                        val last = listState.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0
                        last >= listState.layoutInfo.totalItemsCount - 10
                    }
                }
                LaunchedEffect(nearEnd, entries.size) {
                    if (nearEnd && library.hasMore) library.more()
                }
                LazyColumn(state = listState, contentPadding = PaddingValues(bottom = 24.dp)) {
                    items(entries, key = { it.id }) { item ->
                        EntryRow(item, open = { entry(item.id) })
                        HorizontalDivider()
                    }
                }
            }
        }
    }
    if (help) SearchHelp(close = { help = false })
}

/** Une rangée de puces qui défile de côté, précédée de son nom. */
@Composable
internal fun Chips(label: String?, inset: Boolean = true, content: @Composable () -> Unit) {
    // `inset` : marge de la ligne, inutile dans un écran déjà décalé (SubScreen).
    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = if (inset) 16.dp else 0.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (label != null) Text(label, style = MaterialTheme.typography.labelLarge)
        content()
    }
}

/** Une ligne de la bibliothèque : lue d'un seul tenant par TalkBack. */
@Composable
private fun EntryRow(entry: HistoryEntry, open: () -> Unit) {
    val context = LocalContext.current
    Column(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = stringResource(R.string.entry_sheet), onClick = open)
            .padding(horizontal = 16.dp, vertical = 10.dp)
            .semantics(mergeDescendants = true) {},
    ) {
        Text(
            entry.name,
            style = MaterialTheme.typography.titleMedium,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        // Trouvée par ses fichiers : dit juste après le nom, comme sur le bureau.
        entry.inside?.let {
            Text(
                context.insideText(it),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
        val facts = listOfNotNull(
            entry.totalBytes?.let { context.bytes(it) },
            context.date(entry.finishedAt),
            entry.host,
        )
        Text(facts.joinToString(" · "), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        val marks = context.marks(entry)
        if (marks.isNotEmpty()) {
            Text(marks.joinToString(" · "), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error)
        }
        if (entry.tags.isNotEmpty()) {
            Text(
                stringResource(R.string.entry_tags_line, entry.tags.joinToString(", ")),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** Aide courte de la recherche à syntaxe (Android n'a pas le guide, SPEC §7.23). */
@Composable
private fun SearchHelp(close: () -> Unit) {
    AlertDialog(
        onDismissRequest = close,
        title = { Text(stringResource(R.string.search_help)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                for (line in stringResource(R.string.search_help_text).split('\n')) {
                    Text(line, style = MaterialTheme.typography.bodyMedium)
                }
            }
        },
        confirmButton = { TextButton(onClick = close) { Text(stringResource(R.string.close)) } },
    )
}

/**
 * Fiche d'une entrée : ce que la bibliothèque sait du fichier, et ses actions (SPEC §7.23,
 * décisions de l'utilisateur du 2026-12-18). [say] montre un message dans la zone commune
 * des écrans : celui du retrait s'affiche encore dans la bibliothèque, après la fiche.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun EntryScreen(
    app: AuroApp,
    snackbar: SnackbarHostState,
    id: String,
    actions: EntryActions,
    say: (String) -> Unit,
    back: () -> Unit,
    viewArchive: (ArchiveSource) -> Unit,
    extract: (ArchiveSource) -> Unit,
) {
    val entry = app.library.find(id)
    if (entry == null) {
        LaunchedEffect(id) { back() }
        return
    }
    val context = LocalContext.current
    val refused: (Throwable) -> Unit = { say(context.getString(R.string.refused, it.message ?: "")) }
    var editing by rememberSaveable(id) { mutableStateOf(false) }
    var removing by rememberSaveable(id) { mutableStateOf(false) }
    var deleting by rememberSaveable(id) { mutableStateOf(false) }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.entry_sheet)) },
                navigationIcon = {
                    val backLabel = stringResource(R.string.back)
                    IconButton(onClick = back, modifier = Modifier.semantics { contentDescription = backLabel }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = null)
                    }
                },
            )
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        Column(
            Modifier.padding(padding).verticalScroll(rememberScrollState()).padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(entry.name, style = MaterialTheme.typography.titleLarge)
            val marks = context.marks(entry)
            if (marks.isNotEmpty()) Text(marks.joinToString(" · "), color = MaterialTheme.colorScheme.error)
            entry.inside?.let { Fact(R.string.f_inside, context.insideLines(it)) }
            Fact(R.string.f_size, entry.totalBytes?.let { context.bytes(it) } ?: stringResource(R.string.unknown_size))
            Fact(R.string.f_finished, context.date(entry.finishedAt))
            entry.host?.let { Fact(R.string.f_site, it) }
            entry.url?.let { Fact(R.string.address, it) }
            entry.pageUrl?.let { Fact(R.string.f_page, it) }
            entry.finalPath?.let { Fact(R.string.f_location, where(it)) }
            entry.sha256?.let { Fact("SHA-256", it, mono = true) }
            Fact(R.string.f_scan, context.scanText(entry))
            Fact(R.string.f_tags, entry.tags.joinToString(", ").ifEmpty { stringResource(R.string.none) })
            entry.note?.let { Fact(R.string.f_note, it) }
            // Dernière extraction de l'archive (SPEC §7.28), tenue à jour par les annonces.
            LastExtraction(latestExtraction(app, entry.extract, entry.taskId, entry.id))
            Spacer(Modifier.height(8.dp))
            val wide = Modifier.fillMaxWidth()
            // Un fichier seul : un dossier de torrent ne s'ouvre ni ne se partage.
            val path = entry.finalPath
            val single = remember(path, entry.present) {
                path != null && (entry.isDocument || File(path).isFile)
            }
            if (entry.canOpen && single) {
                Button(onClick = { actions.open(entry) }, modifier = wide) { Text(stringResource(R.string.open)) }
                OutlinedButton(onClick = { actions.share(entry) }, modifier = wide) { Text(stringResource(R.string.share)) }
            }
            // Contenu et extraction d'une archive présente (SPEC §7.25 et §7.28), comme la fiche de
            // la bibliothèque du bureau ; jamais une copie de site.
            if (entry.present == true && single && entry.kind != "site" && isArchiveName(entry.name)) {
                val source = ArchiveSource.ofEntry(entry)
                OutlinedButton(onClick = { viewArchive(source) }, modifier = wide) { Text(stringResource(R.string.archive_view)) }
                if (isExtractableName(entry.name)) {
                    OutlinedButton(onClick = { extract(source) }, modifier = wide) { Text(stringResource(R.string.extract_open)) }
                }
            }
            entry.page?.let { page ->
                OutlinedButton(onClick = { actions.openPage(page) }, modifier = wide) { Text(stringResource(R.string.open_page)) }
            }
            entry.url?.let { url ->
                OutlinedButton(onClick = {
                    val clipboard = context.getSystemService(ClipboardManager::class.java)
                    clipboard?.setPrimaryClip(ClipData.newPlainText(entry.name, url))
                    say(context.getString(R.string.address_copied))
                }, modifier = wide) { Text(stringResource(R.string.copy_address)) }
            }
            OutlinedButton(onClick = { editing = true }, modifier = wide) { Text(stringResource(R.string.tags_note)) }
            VirusTotalButton(app, entry, actions.openPage)
            if (entry.canRedo) {
                OutlinedButton(onClick = {
                    app.add(entry.url ?: "") { error ->
                        if (error == null) say(context.getString(R.string.added)) else refused(error)
                    }
                }, modifier = wide) { Text(stringResource(R.string.restart)) }
            }
            if (entry.present == true && single && entry.kind != "site") {
                OutlinedButton(onClick = { deleting = true }, modifier = wide) { Text(stringResource(R.string.delete_file)) }
            }
            OutlinedButton(onClick = { removing = true }, modifier = wide) { Text(stringResource(R.string.remove_entry)) }
        }
    }
    if (editing) {
        TagsDialog(
            entry,
            dismiss = { editing = false },
            save = { tags, note, failed ->
                app.updateEntry(entry.id, tags, note) { reply ->
                    reply.fold(
                        {
                            app.library.replace(it)
                            editing = false
                            say(context.getString(R.string.tags_saved))
                        },
                        { failed(it.message ?: "") },
                    )
                }
            },
        )
    }
    if (removing) {
        Confirm(
            title = stringResource(R.string.remove_entry),
            text = stringResource(R.string.remove_entry_confirm, entry.name),
            confirm = stringResource(R.string.remove_short),
            dismiss = { removing = false },
            accept = {
                removing = false
                app.removeEntry(entry.id) { error ->
                    if (error == null) {
                        app.library.forget(entry.id)
                        say(context.getString(R.string.entry_removed, entry.name))
                        back()
                    } else {
                        refused(error)
                    }
                }
            },
        )
    }
    if (deleting) {
        Confirm(
            title = stringResource(R.string.delete_file),
            text = stringResource(R.string.delete_file_confirm, entry.name, where(entry.finalPath ?: "")),
            confirm = stringResource(R.string.delete_short),
            dismiss = { deleting = false },
            accept = {
                deleting = false
                app.deleteEntryFile(entry) { result ->
                    result.fold(
                        {
                            app.library.replace(it)
                            say(context.getString(R.string.file_deleted, entry.name))
                        },
                        refused,
                    )
                }
            },
        )
    }
}

/**
 * « Déjà téléchargé » (SPEC §7.23) : l'adresse est déjà dans la bibliothèque ; l'entrée
 * trouvée (nom, date, emplacement), puis « Télécharger » (ajout sans vérification) ou
 * « Annuler ».
 */
@Composable
fun AlreadyDialog(question: AuroApp.Already, dismiss: () -> Unit, confirm: () -> Unit) {
    val context = LocalContext.current
    val entry = question.entry
    val text = if (entry == null) {
        stringResource(R.string.already_text_unknown, question.url)
    } else {
        val place = entry.finalPath?.let { where(it) } ?: stringResource(R.string.none)
        val missing = if (entry.present == false) " — " + stringResource(R.string.entry_missing) else ""
        stringResource(R.string.already_text, entry.name, context.date(entry.finishedAt), place + missing)
    }
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(stringResource(R.string.already_title)) },
        text = { Text(text) },
        confirmButton = { TextButton(onClick = confirm) { Text(stringResource(R.string.download_anyway)) } },
        dismissButton = { TextButton(onClick = dismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Emplacement lisible : le chemin, ou le nom d'un document (sa dernière partie). */
internal fun where(path: String): String =
    if (path.startsWith("content://")) {
        android.net.Uri.decode(path.substringAfterLast('/')).substringAfterLast(':').ifEmpty { path }
    } else {
        path
    }

private fun Context.scanText(entry: HistoryEntry): String = when (entry.scanState) {
    null -> getString(R.string.scan_none)
    "clean" -> getString(R.string.scan_clean)
    "suspect" -> entry.scanDetail?.let { getString(R.string.scan_suspect_named, it) } ?: getString(R.string.scan_suspect)
    "pending" -> getString(R.string.scan_pending)
    else -> getString(R.string.scan_error)
}

/** Une ligne de la fiche : libellé et valeur, lus ensemble. */
@Composable
private fun Fact(label: Int, value: String) = Fact(stringResource(label), value)

@Composable
private fun Fact(label: String, value: String, mono: Boolean = false) {
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
        Text(label, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, style = MaterialTheme.typography.bodyMedium, fontFamily = if (mono) FontFamily.Monospace else null)
    }
}

/**
 * Tags et note d'une entrée (`history.update`) ; le moteur vérifie les limites (32 tags de
 * 64 caractères, note de 4 000) et son refus s'affiche dans la boîte ouverte, dans une zone
 * annoncée présente d'avance (docs/ACCESSIBILITE.md).
 */
@Composable
internal fun TagsDialog(entry: HistoryEntry, dismiss: () -> Unit, save: (List<String>, String, (String) -> Unit) -> Unit) {
    var tags by rememberSaveable(entry.id) { mutableStateOf(entry.tags.joinToString(", ")) }
    var note by rememberSaveable(entry.id) { mutableStateOf(entry.note ?: "") }
    var error by rememberSaveable(entry.id) { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(stringResource(R.string.tags_note)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = tags,
                    onValueChange = { tags = it; error = "" },
                    label = { Text(stringResource(R.string.tags_field)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = note,
                    onValueChange = { note = it; error = "" },
                    label = { Text(stringResource(R.string.f_note)) },
                    minLines = 2,
                    maxLines = 6,
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(
                    error,
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
            }
        },
        confirmButton = {
            TextButton(onClick = {
                val list = tags.split(',').map { it.trim() }.filter { it.isNotEmpty() }
                save(list, note) { error = it }
            }) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onClick = dismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/**
 * « Chercher sur VirusTotal » (SPEC §7.26 et §4.4) : l'empreinte SHA-256 seule part, sur ce
 * geste seulement. Le résultat arrive dans la boîte déjà ouverte, dans une zone annoncée
 * présente d'avance ; [openPage] ouvre le rapport dans le navigateur.
 */
@Composable
internal fun VirusTotalButton(app: AuroApp, entry: HistoryEntry, openPage: (String) -> Unit) {
    if (entry.sha256 == null || entry.kind == "site" || entry.finalState != "completed") return
    val context = LocalContext.current
    var text by rememberSaveable(entry.id) { mutableStateOf<String?>(null) }
    var link by rememberSaveable(entry.id) { mutableStateOf<String?>(null) }
    OutlinedButton(
        onClick = {
            text = context.getString(R.string.vt_searching)
            link = null
            app.virusTotal(entry.id) { reply ->
                // Boîte fermée entre-temps : la réponse ne la rouvre pas.
                if (text != null) {
                    reply.fold(
                        {
                            text = context.reportText(it)
                            link = it.link
                        },
                        { text = context.virusTotalFailure(it) },
                    )
                }
            }
        },
        modifier = Modifier.fillMaxWidth(),
    ) { Text(stringResource(R.string.vt_search)) }
    val shown = text ?: return
    val close = { text = null }
    AlertDialog(
        onDismissRequest = close,
        title = { Text("VirusTotal") },
        text = { Text(shown, Modifier.semantics { liveRegion = LiveRegionMode.Polite }) },
        confirmButton = { TextButton(onClick = close) { Text(stringResource(R.string.close)) } },
        dismissButton = link?.let { page ->
            { TextButton(onClick = { openPage(page) }) { Text(stringResource(R.string.vt_open)) } }
        },
    )
}

private fun Context.reportText(report: VirusTotalReport): String {
    if (!report.found) return getString(R.string.vt_unknown)
    val head = getString(R.string.vt_result, report.malicious, report.total, report.suspicious)
    return report.lastAnalysis?.let { head + " " + getString(R.string.vt_last, date(it)) } ?: head
}

private fun Context.virusTotalFailure(error: Throwable): String = when ((error as? EngineError)?.code) {
    "SCAN_NO_KEY" -> getString(R.string.vt_no_key)
    "SCAN_KEY_REFUSED" -> getString(R.string.vt_key_refused)
    "SCAN_RATE_LIMITED" -> getString(R.string.vt_rate)
    "SOURCE_UNREACHABLE" -> getString(R.string.vt_unreachable)
    else -> getString(R.string.refused, error.message ?: "")
}

/**
 * Statistiques (`history.stats`) sur la recherche et les puces en cours : total, puis par
 * mois, par type et par site, en listes lues d'un tenant (pas de graphique, décision du
 * 2026-12-18).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun StatsScreen(app: AuroApp, back: () -> Unit) {
    val context = LocalContext.current
    var stats by remember { mutableStateOf<LibraryStats?>(null) }
    var failure by remember { mutableStateOf("") }
    LaunchedEffect(Unit) {
        app.stats { reply -> reply.fold({ stats = it }, { failure = it.message ?: "" }) }
    }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.stats)) },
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
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            val library = app.library
            val filtered = library.search.value.isNotBlank() || library.type.value != null || library.days.value != null
            Text(
                stringResource(if (filtered) R.string.stats_scope_filtered else R.string.stats_scope_all),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            val found = stats
            // Total ou refus : annoncé à son arrivée (zone présente d'avance).
            val total = when {
                failure.isNotEmpty() -> context.getString(R.string.refused, failure)
                found == null -> context.getString(R.string.stats_loading)
                found.total.count == 0L -> context.getString(R.string.stats_none)
                else -> context.statsLine(context.getString(R.string.stats_total), found.total)
            }
            Text(total, style = MaterialTheme.typography.titleMedium, modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
            if (found != null && found.total.count > 0) {
                StatsSection(R.string.stats_months, found.months) { context.monthName(it.key) }
                // Sans vitesse par type : `history.stats` ne la donne pas (comme la page).
                StatsSection(R.string.stats_types, found.types, speed = false) { context.typeName(it.key) }
                StatsSection(R.string.stats_sites, found.sites) {
                    when {
                        it.key != null -> it.key
                        it.other -> context.getString(R.string.stats_other_sites)
                        else -> context.getString(R.string.stats_no_site)
                    }
                }
            }
        }
    }
}

@Composable
private fun StatsSection(title: Int, rows: List<StatsRow>, speed: Boolean = true, name: (StatsRow) -> String) {
    if (rows.isEmpty()) return
    val context = LocalContext.current
    Spacer(Modifier.height(8.dp))
    Text(stringResource(title), style = MaterialTheme.typography.titleSmall, modifier = Modifier.semantics { heading() })
    for (row in rows) {
        Text(context.statsLine(name(row), row, speed), style = MaterialTheme.typography.bodyMedium)
    }
}

/** « Nom : 12 fichier(s), 3,4 Gio, 5,2 Mio/s » ; vitesse inconnue : « — » ; sans vitesse (types) : nombre et volume. */
private fun Context.statsLine(name: String, row: StatsRow, speed: Boolean = true): String =
    if (speed) getString(R.string.stats_line, name, row.count, bytes(row.bytes), row.bytesPerSecond?.let { rate(it) } ?: "—")
    else getString(R.string.stats_line_no_speed, name, row.count, bytes(row.bytes))

/** Mois « AAAA-MM » écrit dans la langue de l'appareil (« décembre 2026 ») ; `null` : avant. */
private fun Context.monthName(month: String?): String {
    if (month == null) return getString(R.string.stats_before)
    val locale = resources.configuration.locales[0] ?: Locale.getDefault()
    return runCatching {
        val date = SimpleDateFormat("yyyy-MM", Locale.ROOT).parse(month) ?: return month
        SimpleDateFormat("LLLL yyyy", locale).format(date)
    }.getOrDefault(month)
}
