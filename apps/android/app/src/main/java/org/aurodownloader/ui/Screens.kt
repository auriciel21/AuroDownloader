package org.aurodownloader.ui

import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.aurodownloader.AuroApp
import org.aurodownloader.Destination
import org.aurodownloader.R
import org.aurodownloader.engine.HistoryEntry
import org.aurodownloader.engine.Task
import org.aurodownloader.engine.ToEnter
import org.aurodownloader.engine.TorrentFile
import org.aurodownloader.engine.hasAddress
import org.json.JSONObject
import java.io.File

/** Icône « pause », absente du jeu d'icônes de base. */
private val PauseIcon: ImageVector = ImageVector.Builder("Pause", 24.dp, 24.dp, 24f, 24f).apply {
    path(fill = SolidColor(Color.Black)) {
        moveTo(6f, 5f); lineTo(10f, 5f); lineTo(10f, 19f); lineTo(6f, 19f); close()
        moveTo(14f, 5f); lineTo(18f, 5f); lineTo(18f, 19f); lineTo(14f, 19f); close()
    }
}.build()

/** Limites de débit proposées, en octets par seconde ; `null` : aucune. */
/** Partage des torrents (`torrent.ratioLimit`, SPEC §7.16) : ratios proposés, `null` sans limite. */
private const val RATIO_KEY = "torrent.ratioLimit"
private val RATIOS: List<Double?> = listOf(0.0, 0.5, 1.0, 2.0, 3.0, null)

/** Durée de partage au plus (`torrent.seedLimitS`, F-20, SPEC §7.32), en secondes ; `null` sans limite. */
private const val SEED_TIME_KEY = "torrent.seedLimitS"
private val SEED_TIMES: List<Long?> = listOf(0L, 3_600L, 21_600L, 86_400L, 259_200L, 604_800L, null)

/** Limites d'envoi proposées : plus basses que celles de la réception (connexion d'un
 * téléphone, envoi qui gêne la navigation). */
private val UPLOAD_LIMITS: List<Long?> = listOf(null, 100L shl 10, 256L shl 10, 512L shl 10, 1L shl 20, 2L shl 20, 5L shl 20)

private val LIMITS: List<Long?> =listOf(null, 256L shl 10, 1L shl 20, 2L shl 20, 5L shl 20, 10L shl 20, 20L shl 20, 50L shl 20)

@Composable
fun AuroTheme(content: @Composable () -> Unit) {
    val dark = isSystemInDarkTheme()
    val context = LocalContext.current
    val colors = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S ->
            if (dark) dynamicDarkColorScheme(context) else dynamicLightColorScheme(context)
        dark -> darkColorScheme()
        else -> lightColorScheme()
    }
    // Certaines palettes dynamiques donnent au texte sur le fond une couleur bien plus
    // terne qu'aux surfaces (tablette Teclast, Android 15) : le même texte partout.
    MaterialTheme(colorScheme = colors.copy(onBackground = colors.onSurface), content = content)
}

/**
 * Écrans de l'application : liste, détails d'un téléchargement, bibliothèque (onglets du bas,
 * SPEC §7.23), fiche d'une entrée, statistiques, réglages ; ajout par une boîte.
 */
@Composable
fun AuroScreens(app: AuroApp, open: (Task) -> Unit, entryActions: EntryActions) {
    if (!app.running) {
        Text(stringResource(R.string.engine_failed, app.failure ?: ""), Modifier.padding(24.dp))
        return
    }
    var screen by rememberSaveable { mutableStateOf("list") }
    // Écran où revenir en quittant les réglages : la liste, la bibliothèque ou les projets.
    var settingsBack by rememberSaveable { mutableStateOf("list") }
    var adding by rememberSaveable { mutableStateOf(false) }
    // Adresse écrite dans la boîte d'ajout : gardée quand « Voir le contenu » la ferme, puis
    // la boîte revient avec elle.
    var addUrl by rememberSaveable { mutableStateOf("") }
    // Contenu d'une archive (SPEC §7.25, étape 5c) : ce qui est lu (`ArchiveSource.save`) et
    // où revenir (« add » : la boîte d'ajout ; sinon un écran).
    var archive by rememberSaveable { mutableStateOf<String?>(null) }
    // Secret à saisir après un import (phase 10, étape 2) : identifiants (site, nom) ou
    // destination des notifications (nom), ouverts une fois dans leur rubrique.
    var enterSite by rememberSaveable { mutableStateOf<String?>(null) }
    var enterUser by rememberSaveable { mutableStateOf<String?>(null) }
    var enterNotify by rememberSaveable { mutableStateOf<String?>(null) }
    var archiveBack by rememberSaveable { mutableStateOf("list") }
    val showArchive: (ArchiveSource, String) -> Unit = { source, from ->
        archive = source.save()
        archiveBack = from
        screen = "archive"
    }
    val closeArchive = {
        archive = null
        if (archiveBack == "add") {
            screen = "list"
            adding = true
        } else {
            screen = archiveBack
        }
    }
    // Extraction d'une archive (SPEC §7.28, lot 5) : ce qui est extrait et l'écran où revenir
    // (celui d'où « Extraire… » a été touché ; depuis le contenu de l'archive, celui d'où le
    // contenu avait été ouvert).
    var extracting by rememberSaveable { mutableStateOf<String?>(null) }
    var extractBack by rememberSaveable { mutableStateOf("list") }
    val showExtract: (ArchiveSource, String) -> Unit = { source, from ->
        extracting = source.save()
        extractBack = if (from == "archive") archiveBack else from
        if (from == "archive") archive = null
        screen = "extract"
    }
    val closeExtract = {
        extracting = null
        screen = extractBack
    }
    // Dossier de ce téléchargement-là, choisi dans la boîte d'ajout (`null` : celui des
    // réglages) : un chemin, ou une destination document (adresse de l'arbre et nom lisible,
    // SPEC §7.5 bis) ; et la raison d'un dossier refusé, montrée dans la boîte.
    var addPath by rememberSaveable { mutableStateOf<String?>(null) }
    var addTree by rememberSaveable { mutableStateOf<String?>(null) }
    var addLabel by rememberSaveable { mutableStateOf<String?>(null) }
    var addFolderError by rememberSaveable { mutableStateOf("") }
    val tree = addTree
    val treeLabel = addLabel
    val path = addPath
    val addDest: Destination? = when {
        tree != null && treeLabel != null -> Destination.Tree(tree, treeLabel)
        path != null -> Destination.Folder(path)
        else -> null
    }
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val report: (Throwable?) -> Unit = { error ->
        if (error != null) {
            scope.launch { snackbar.showSnackbar(context.getString(R.string.refused, error.message ?: "")) }
        }
    }
    BackHandler(enabled = screen != "list") {
        when {
            screen == "archive" -> closeArchive()
            screen == "extract" -> closeExtract()
            screen.startsWith("entry:") || screen == "stats" -> screen = "library"
            screen == "settings" -> screen = settingsBack
            screen in SETTINGS_SECTIONS -> screen = "settings"
            screen.startsWith(SCREEN_PROJECT) -> screen = "projects"
            else -> screen = "list"
        }
    }
    // Onglets du bas : la bibliothèque est relue quand on y revient depuis la liste (des
    // téléchargements ont pu finir), pas au retour d'une fiche.
    val tabs: @Composable () -> Unit = {
        MainTabs(current = screen) { tab ->
            if (tab == "library" && screen != "library") app.library.loadedKey = null
            screen = tab
        }
    }

    val scan = app.linkScan.value
    when {
        // Analyse de liens (SPEC §4.4) : par-dessus l'écran en cours, qui revient à sa fermeture.
        scan != null -> LinksScreen(app, scan, added = { screen = "list" })
        // Chaque écran montre les refus dans sa propre zone de messages (`snackbar`) : sans
        // elle, un refus dans les détails ou les réglages restait invisible (essai du
        // 2026-11-10).
        screen == "settings" -> SettingsScreen(app, snackbar, back = { screen = settingsBack }, report = report, open = { screen = it })
        screen == SCREEN_LOGINS -> LoginsScreen(
            app,
            snackbar,
            back = { screen = "settings" },
            prefill = enterSite?.let { ToEnter("login", null, it, enterUser) },
            prefillUsed = {
                enterSite = null
                enterUser = null
            },
        )
        screen == SCREEN_HOST_KEYS -> HostKeysScreen(app, snackbar, back = { screen = "settings" })
        screen == SCREEN_VIRUSTOTAL -> VirusTotalScreen(app, snackbar, back = { screen = "settings" })
        screen == SCREEN_NOTIFY -> NotifyScreen(
            app,
            snackbar,
            back = { screen = "settings" },
            openName = enterNotify,
            openUsed = { enterNotify = null },
        )
        screen == SCREEN_SETTINGS_FILE -> SettingsFileScreen(
            app,
            snackbar,
            back = { screen = "settings" },
            enter = { secret ->
                if (secret.kind == "login") {
                    enterSite = secret.site
                    enterUser = secret.username
                    screen = SCREEN_LOGINS
                } else {
                    enterNotify = secret.name
                    screen = SCREEN_NOTIFY
                }
            },
        )
        screen == "library" -> LibraryScreen(
            app,
            snackbar,
            entry = { screen = "entry:$it" },
            stats = { screen = "stats" },
            settings = {
                settingsBack = "library"
                screen = "settings"
            },
            tabs = tabs,
        )
        screen.startsWith("entry:") -> EntryScreen(
            app,
            snackbar,
            screen.removePrefix("entry:"),
            entryActions,
            say = { text -> scope.launch { snackbar.showSnackbar(text) } },
            back = { screen = "library" },
            viewArchive = { showArchive(it, screen) },
            extract = { showExtract(it, screen) },
        )
        screen == "stats" -> StatsScreen(app, back = { screen = "library" })
        screen == "projects" -> ProjectsScreen(
            app,
            snackbar,
            edit = { screen = SCREEN_PROJECT + it },
            settings = {
                settingsBack = "projects"
                screen = "settings"
            },
            tabs = tabs,
        )
        screen.startsWith(SCREEN_PROJECT) -> ProjectEditScreen(
            app,
            snackbar,
            screen.removePrefix(SCREEN_PROJECT),
            back = { screen = "projects" },
        )
        screen == "archive" && archive != null -> ArchiveScreen(
            app,
            ArchiveSource.load(archive!!),
            back = closeArchive,
            extract = { showExtract(it, "archive") },
        )
        screen == "extract" && extracting != null -> ExtractScreen(app, ArchiveSource.load(extracting!!), back = closeExtract)
        screen.startsWith("details:") -> DetailsScreen(
            app,
            snackbar,
            screen.removePrefix("details:"),
            back = { screen = "list" },
            open = open,
            openPage = entryActions.openPage,
            say = { text -> scope.launch { snackbar.showSnackbar(text) } },
            report = report,
            viewArchive = { showArchive(it, screen) },
            extract = { showExtract(it, screen) },
        )
        else -> ListScreen(
            app,
            snackbar = snackbar,
            details = { screen = "details:$it" },
            settings = {
                settingsBack = "list"
                screen = "settings"
            },
            add = {
                addPath = null
                addTree = null
                addLabel = null
                addFolderError = ""
                addUrl = ""
                adding = true
            },
            report = report,
            tabs = tabs,
        )
    }
    val added: (Throwable?) -> Unit = { error ->
        if (error == null) {
            scope.launch { snackbar.showSnackbar(context.getString(R.string.added)) }
        } else {
            report(error)
        }
    }
    // Fichier `.torrent` ou Metalink choisi par le sélecteur du système (étape 5e). Les fournisseurs ne
    // connaissent pas tous son type : tous les fichiers sont proposés, le contenu est vérifié.
    val pickTorrent = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) app.addFile(uri, addDest, added)
    }
    val pickAddFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) {
            app.acceptFolder(tree) { result ->
                result.fold(
                    { dest ->
                        addPath = (dest as? Destination.Folder)?.path
                        addTree = (dest as? Destination.Tree)?.uri
                        addLabel = (dest as? Destination.Tree)?.label
                        addFolderError = ""
                    },
                    { addFolderError = it.message ?: "" },
                )
            }
        }
    }
    // Coffre des secrets mis de côté au démarrage (SPEC §4.4) : dit une fois.
    if (app.vaultNotice.value) {
        AlertDialog(
            onDismissRequest = app::vaultNoticeRead,
            title = { Text(stringResource(R.string.vault_reset_title)) },
            text = { Text(stringResource(R.string.vault_reset_text)) },
            confirmButton = { TextButton(onClick = app::vaultNoticeRead) { Text(stringResource(android.R.string.ok)) } },
        )
    }
    app.metalink.value?.let { MetalinkDialog(app, it) }
    UpdateDialog(app, entryActions.openPage)
    val question = app.already.value
    if (question != null) {
        AlreadyDialog(
            question,
            dismiss = { app.already.value = null },
            confirm = {
                app.already.value = null
                app.add(question.url, question.dest, done = added)
            },
        )
    }
    if (adding) {
        val folder = addDest?.label ?: app.folderLabel()
        AddDialog(
            url = addUrl,
            changeUrl = { addUrl = it },
            dismiss = { adding = false },
            confirm = { url ->
                adding = false
                // Déjà téléchargé : la question ci-dessous au lieu d'un refus (SPEC §7.23).
                app.addChecked(url, addDest, added)
            },
            chooseTorrent = {
                adding = false
                pickTorrent.launch(arrayOf("application/x-bittorrent", "application/octet-stream", "*/*"))
            },
            viewArchive = { address ->
                adding = false
                showArchive(ArchiveSource.ofUrl(address), "add")
            },
            analyze = { text ->
                adding = false
                app.scanLinks(text, addDest)
            },
            folder = folder,
            folderError = addFolderError,
            changeFolder = {
                // Le sélecteur s'ouvre sur le dossier par chemin en vigueur, s'il y en a un.
                val start = when (addDest) {
                    is Destination.Folder -> addDest.path
                    is Destination.Tree -> null
                    null -> app.downloads.settings["downloads.dir"]?.toString()?.takeIf { app.tree.value == null }
                }
                pickAddFolder.launch(app.pickerStart(start))
            },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ListScreen(
    app: AuroApp,
    snackbar: SnackbarHostState,
    details: (String) -> Unit,
    settings: () -> Unit,
    add: () -> Unit,
    report: (Throwable?) -> Unit,
    tabs: @Composable () -> Unit,
) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.app_name)) },
                actions = {
                    // Nom sur le bouton lui-même : posé sur l'icône, TalkBack lisait l'icône, qui ne
                    // réagit pas (essai TalkBack du 2026-11-18).
                    val settingsLabel = stringResource(R.string.settings)
                    IconButton(onClick = settings, modifier = Modifier.semantics { contentDescription = settingsLabel }) {
                        Icon(Icons.Filled.Settings, contentDescription = null)
                    }
                },
            )
        },
        floatingActionButton = {
            // Forme à contenu libre : celle à `text` et `icon` retire le texte de l'arbre
            // d'accessibilité, et le bouton restait sans nom pour TalkBack (essai du 2026-11-18).
            // Ici le texte se fond dans le bouton, comme pour un bouton ordinaire.
            ExtendedFloatingActionButton(onClick = add) {
                Icon(Icons.Filled.Add, contentDescription = null)
                Spacer(Modifier.width(12.dp))
                Text(stringResource(R.string.add))
            }
        },
        bottomBar = tabs,
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        val tasks = app.downloads.list()
        val listState = rememberLazyListState()
        // Un téléchargement ajouté se place en tête : la liste y remonte si l'on regardait le
        // haut, sans quoi elle garderait en vue l'ancienne première ligne et le cacherait.
        val first = tasks.firstOrNull()?.id
        LaunchedEffect(first) {
            if (listState.firstVisibleItemIndex <= 1) listState.animateScrollToItem(0)
        }
        // Réseau qui ne convient pas : les téléchargements attendent (SPEC §7.15).
        val waiting = app.background.waiting.value
        Column(Modifier.padding(padding)) {
        UpdateBanner(app)
        if (waiting != null) {
            Text(
                stringResource(waiting),
                color = MaterialTheme.colorScheme.onSecondaryContainer,
                modifier = Modifier
                    .fillMaxWidth()
                    .background(MaterialTheme.colorScheme.secondaryContainer)
                    .padding(horizontal = 16.dp, vertical = 10.dp),
            )
        }
        if (app.downloads.loaded.value && tasks.isEmpty()) {
            Text(stringResource(R.string.empty), Modifier.padding(24.dp))
        } else {
            LazyColumn(state = listState, contentPadding = PaddingValues(bottom = 96.dp)) {
                items(tasks, key = { it.id }) { task ->
                    TaskRow(
                        task,
                        open = { details(task.id) },
                        toggle = when {
                            task.canPause -> { -> app.act("task.pause", task.id, done = report) }
                            task.canResume -> { -> app.act("task.resume", task.id, done = report) }
                            else -> null
                        },
                    )
                    HorizontalDivider()
                }
            }
        }
        }
    }
}

/** Une ligne de la liste : lue d'un seul tenant par TalkBack, avec son bouton à part. */
@Composable
private fun TaskRow(task: Task, open: () -> Unit, toggle: (() -> Unit)?) {
    val context = LocalContext.current
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = stringResource(R.string.details), onClick = open)
            .padding(start = 16.dp, end = 4.dp, top = 10.dp, bottom = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).semantics(mergeDescendants = true) {}) {
            Text(
                task.name,
                style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(6.dp))
            Progress(task)
            Spacer(Modifier.height(4.dp))
            Text(
                context.summary(task),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        if (toggle != null) {
            val label = stringResource(
                when {
                    task.state == "seeding" -> R.string.stop_seeding
                    task.canPause -> R.string.pause
                    else -> R.string.resume
                },
            )
            IconButton(onClick = toggle, modifier = Modifier.semantics { contentDescription = "$label ${task.name}" }) {
                Icon(if (task.canPause) PauseIcon else Icons.Filled.PlayArrow, contentDescription = null)
            }
        }
    }
}

@Composable
private fun Progress(task: Task) {
    val color = when (task.state) {
        "completed", "seeding" -> Color(0xFF43A047)
        "failed", "cancelled" -> MaterialTheme.colorScheme.error
        "active", "verifying", "post_processing" -> MaterialTheme.colorScheme.primary
        else -> MaterialTheme.colorScheme.outline
    }
    val fraction = task.fraction
    val modifier = Modifier.fillMaxWidth().height(6.dp)
    when {
        fraction != null -> LinearProgressIndicator(progress = { fraction }, modifier = modifier, color = color)
        task.state == "active" -> LinearProgressIndicator(modifier = modifier, color = color)
        else -> LinearProgressIndicator(progress = { 0f }, modifier = modifier, color = color)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DetailsScreen(
    app: AuroApp,
    snackbar: SnackbarHostState,
    id: String,
    back: () -> Unit,
    open: (Task) -> Unit,
    openPage: (String) -> Unit,
    say: (String) -> Unit,
    report: (Throwable?) -> Unit,
    viewArchive: (ArchiveSource) -> Unit,
    extract: (ArchiveSource) -> Unit,
) {
    val task = app.downloads.tasks[id]
    if (task == null) {
        // Retirée entre-temps.
        LaunchedEffect(id) { back() }
        return
    }
    val context = LocalContext.current
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.details)) },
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
            // Dernière extraction de l'archive (ou d'un fichier du torrent) et présence du
            // fichier : lues par `task.get`, puis tenues à jour par les annonces (SPEC §7.28) ;
            // relues à la fin de chaque extraction, qui peut avoir supprimé l'archive.
            var known by remember(task.id) { mutableStateOf<org.aurodownloader.engine.Extraction?>(null) }
            var present by remember(task.id) { mutableStateOf<Boolean?>(null) }
            var seeded by remember(task.id) { mutableStateOf<Long?>(null) }
            val latest = latestExtraction(app, known, task.id, null)
            LaunchedEffect(task.id, task.isFinished, latest?.finishedAt) {
                if (task.isFinished) {
                    app.lastExtraction(task.id) { extraction, here, seconds ->
                        known = extraction
                        present = here
                        seeded = seconds
                    }
                }
            }
            val missing = task.isFinished && present == false
            Text(task.name, style = MaterialTheme.typography.titleLarge)
            Progress(task)
            val state = context.stateText(task)
            Fact(R.string.f_state, if (missing) state + " — " + stringResource(R.string.entry_missing) else state)
            task.fileName?.let { Fact(R.string.f_file, it) }
            // Destination document : l'emplacement choisi, pas le dossier d'attente.
            Fact(R.string.f_folder, task.exportLabel ?: task.destDir)
            Fact(R.string.f_size, task.totalBytes?.let { context.bytes(it) } ?: stringResource(R.string.unknown_size))
            Fact(R.string.f_done, context.doneText(task))
            if (task.state == "active") {
                Fact(R.string.f_rate, context.rate(task.bps))
                context.duration(task.etaS).takeIf { it.isNotEmpty() }?.let { Fact(R.string.f_eta, it) }
            }
            // Torrent : ce qui est envoyé aux autres pairs, et le ratio (SPEC §7.16).
            task.uploadedBytes?.takeIf { task.isTorrent }?.let { sent ->
                val text = task.shareRatio?.let { stringResource(R.string.uploaded_ratio, context.bytes(sent), context.ratio(it)) }
                    ?: context.bytes(sent)
                val rate = if (task.uploadBps > 0) " · " + stringResource(R.string.upload_rate, context.rate(task.uploadBps)) else ""
                Fact(R.string.f_uploaded, text + rate)
            }
            // Temps de partage actif (F-20) : l'avancement, sinon ce qu'a lu `task.get`.
            (task.seededS ?: seeded)?.takeIf { task.isTorrent && task.isFinished && it > 0 }?.let {
                Fact(R.string.f_seeded, context.duration(it))
            }
            task.checksum?.let { sum ->
                val algo = when (sum.optString("algo")) {
                    "sha256" -> "SHA-256"
                    "sha1" -> "SHA-1"
                    "md5" -> "MD5"
                    else -> sum.optString("algo")
                }
                val value = sum.optString("value")
                val source = if (sum.isNull("source")) null else sum.optString("source")
                var text = if (source != null) {
                    stringResource(R.string.checksum_from, algo, value, source)
                } else {
                    stringResource(R.string.checksum_value, algo, value)
                }
                if (task.state == "completed") text = stringResource(R.string.checksum_verified, text)
                Fact(R.string.f_checksum, text)
            }
            Fact(R.string.f_added, context.date(task.createdAt))
            task.errorDetail?.takeIf { task.state == "failed" }?.let {
                Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall)
            }
            // Arrêtée avant de télécharger : même nom et même taille déjà dans la bibliothèque
            // (pause `duplicate`, SPEC §7.23) ; « Reprendre » continue sans revérifier.
            if (task.state == "paused" && task.pauseReason == "duplicate") {
                Text(stringResource(R.string.duplicate_note), style = MaterialTheme.typography.bodySmall)
            }
            // SFTP (SPEC §7.22) : la clé du serveur attend la décision de l'utilisateur.
            if (task.state == "failed" && task.errorCode in setOf("HOST_KEY_UNKNOWN", "HOST_KEY_CHANGED")) {
                HostKey(app, task, report)
            }
            if (task.isTorrent) TorrentFiles(app, task, report, viewArchive, extract)
            // Entrée de la bibliothèque du téléchargement fini : ses tags et sa note (SPEC §4.4,
            // phase 11) ; absente en mode sans historique.
            var entry by remember(task.id) { mutableStateOf<HistoryEntry?>(null) }
            LaunchedEffect(task.id, task.isFinished) {
                if (task.isFinished) app.entryOfTask(task.id) { entry = it } else entry = null
            }
            entry?.let { found ->
                Fact(R.string.f_tags, found.tags.joinToString(", ").ifEmpty { stringResource(R.string.none) })
                found.note?.let { Fact(R.string.f_note, it) }
            }
            SourcesSection(app, task, say)
            LastExtraction(latest)
            Spacer(Modifier.height(8.dp))
            val wide = Modifier.fillMaxWidth()
            if (task.canPause) {
                // Arrêter un torrent qui partage le termine ; ses fichiers restent.
                val label = if (task.state == "seeding") R.string.stop_seeding else R.string.pause
                Button(onClick = { app.act("task.pause", id, done = report) }, modifier = wide) { Text(stringResource(label)) }
            }
            if (task.canResume) {
                val label = if (task.state == "failed") R.string.retry else R.string.resume
                Button(onClick = { app.act("task.resume", id, done = report) }, modifier = wide) { Text(stringResource(label)) }
            }
            // Un fichier seulement : un torrent à plusieurs fichiers est un dossier.
            val name = task.fileName
            val single = remember(task.destDir, name, task.state, present) { name != null && File(task.destDir, name).isFile }
            // Copiée vers une destination document : le document s'ouvre (SPEC §7.5 bis), sauf
            // s'il a disparu (supprimé après son extraction, par exemple).
            val document = task.exportLabel != null && task.state == "completed" && present != false
            if (task.isFinished && (single || document)) {
                Button(onClick = { open(task) }, modifier = wide) { Text(stringResource(R.string.open)) }
            }
            // Contenu d'une archive terminée (SPEC §7.25) : lu sur le disque, ou par le
            // document d'une destination document.
            if (task.isFinished && !task.isTorrent && isArchiveName(name) && (single || document)) {
                val source = ArchiveSource.ofTask(task.id, name ?: task.name, document = task.exportLabel != null)
                OutlinedButton(onClick = { viewArchive(source) }, modifier = wide) { Text(stringResource(R.string.archive_view)) }
                // Extraction (SPEC §7.28) : pas un RAR, seulement listé.
                if (isExtractableName(name)) {
                    OutlinedButton(onClick = { extract(source) }, modifier = wide) { Text(stringResource(R.string.extract_open)) }
                }
            }
            entry?.let { found ->
                TagsButton(app, found, say) { entry = it }
                VirusTotalButton(app, found, openPage)
            }
            // Annuler abandonne le téléchargement : son `.part` part avec lui, comme sur le
            // bureau. Un torrent qui partage s'arrête par « Arrêter le partage ».
            if (task.canCancel && task.state != "seeding") {
                OutlinedButton(
                    onClick = { app.act("task.cancel", id, JSONObject().put("deleteFiles", true), done = report) },
                    modifier = wide,
                ) {
                    Text(stringResource(R.string.cancel_download))
                }
            }
            if (task.canRestart) {
                OutlinedButton(onClick = { app.act("task.restart", id, done = report) }, modifier = wide) {
                    Text(stringResource(R.string.restart))
                }
            }
            // Retirer de la liste : un fichier terminé reste ; le `.part` d'une tâche en échec
            // ou annulée part (sinon il resterait sans tâche, SPEC §6.5), comme sur le bureau.
            if (task.canRemove) {
                val extra = JSONObject().put("deleteFiles", task.state != "completed")
                OutlinedButton(onClick = { app.act("task.remove", id, extra, done = report) }, modifier = wide) {
                    Text(stringResource(R.string.remove))
                }
            }
        }
    }
}

/** « Tags et note » d'un téléchargement fini : la boîte de la fiche ; [saved] reçoit l'entrée relue. */
@Composable
private fun TagsButton(app: AuroApp, entry: HistoryEntry, say: (String) -> Unit, saved: (HistoryEntry) -> Unit) {
    val context = LocalContext.current
    var editing by rememberSaveable(entry.id) { mutableStateOf(false) }
    OutlinedButton(onClick = { editing = true }, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(R.string.tags_note))
    }
    if (!editing) return
    TagsDialog(
        entry,
        dismiss = { editing = false },
        save = { tags, note, failed ->
            app.updateEntry(entry.id, tags, note) { reply ->
                reply.fold(
                    {
                        app.library.replace(it)
                        saved(it)
                        editing = false
                        say(context.getString(R.string.tags_saved))
                    },
                    { failed(it.message ?: "") },
                )
            }
        },
    )
}

/**
 * Clé du serveur SSH d'une tâche arrêtée par elle (SFTP, SPEC §7.22) : son empreinte, et
 * « Accepter la clé… » après confirmation ; le moteur relance alors la tâche. Après un
 * redémarrage du moteur, la clé n'est plus en attente : relancer la tâche la remontre.
 */
@Composable
private fun HostKey(app: AuroApp, task: Task, report: (Throwable?) -> Unit) {
    var key by remember(task.id) { mutableStateOf<AuroApp.PendingKey?>(null) }
    var asking by remember(task.id) { mutableStateOf(false) }
    LaunchedEffect(task.id, task.state, task.errorCode) { app.pendingKey(task.id) { key = it } }
    val found = key
    if (found == null) {
        Text(stringResource(R.string.host_key_gone), style = MaterialTheme.typography.bodySmall)
        return
    }
    val fingerprint = "${found.algorithm} ${found.fingerprint}"
    Text(
        stringResource(if (found.changed) R.string.host_key_changed_note else R.string.host_key_unknown_note),
        style = MaterialTheme.typography.bodySmall,
        color = if (found.changed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
    )
    Text(fingerprint, style = MaterialTheme.typography.bodySmall, fontFamily = FontFamily.Monospace)
    Button(onClick = { asking = true }, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(R.string.host_key_accept))
    }
    if (asking) {
        AlertDialog(
            onDismissRequest = { asking = false },
            title = { Text(stringResource(R.string.host_key_confirm_title)) },
            text = {
                Text(stringResource(if (found.changed) R.string.host_key_confirm_changed else R.string.host_key_confirm, fingerprint))
            },
            confirmButton = {
                TextButton(onClick = {
                    asking = false
                    app.acceptKey(found, report)
                }) { Text(stringResource(R.string.host_key_accept_short)) }
            },
            dismissButton = { TextButton(onClick = { asking = false }) { Text(stringResource(R.string.cancel)) } },
        )
    }
}

/**
 * Fichiers d'un torrent (`task.get` avec `files`) : relus quand sa taille ou son état change
 * (métadonnées reçues, choix appliqué). Le choix se modifie tant que le torrent n'est ni reçu
 * ni annulé (`task.setFiles`, au moins un fichier), comme sur le bureau.
 */
@Composable
private fun TorrentFiles(
    app: AuroApp,
    task: Task,
    report: (Throwable?) -> Unit,
    viewArchive: (ArchiveSource) -> Unit,
    extract: (ArchiveSource) -> Unit,
) {
    val context = LocalContext.current
    var files by remember(task.id) { mutableStateOf<List<TorrentFile>?>(null) }
    var chosen by remember(task.id) { mutableStateOf<Set<Int>>(emptySet()) }
    // Choix en cours de l'utilisateur, pas encore appliqué : une relecture ne l'efface pas.
    var dirty by remember(task.id) { mutableStateOf(false) }
    LaunchedEffect(task.id, task.totalBytes, task.state) {
        app.files(task.id) { reply ->
            reply.onSuccess { list ->
                files = list
                if (!dirty) chosen = list.filter { it.selected }.map { it.index }.toSet()
            }
        }
    }
    Spacer(Modifier.height(8.dp))
    Text(stringResource(R.string.torrent_files), style = MaterialTheme.typography.titleSmall)
    val list = files
    if (list.isNullOrEmpty()) {
        Text(stringResource(R.string.torrent_files_wait), style = MaterialTheme.typography.bodySmall)
        return
    }
    val editable = task.canChooseFiles
    val size = list.filter { it.index in chosen }.sumOf { it.length }
    Text(
        stringResource(R.string.torrent_files_summary, chosen.size, context.bytes(size)),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    for (file in list) {
        val on = file.index in chosen
        Row(
            Modifier
                .fillMaxWidth()
                .toggleable(value = on, enabled = editable, role = Role.Checkbox) {
                    chosen = if (it) chosen + file.index else chosen - file.index
                    dirty = true
                }
                .padding(vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Checkbox(checked = on, onCheckedChange = null, enabled = editable)
            Spacer(Modifier.width(8.dp))
            Text(stringResource(R.string.torrent_file_row, file.path, context.bytes(file.length)))
        }
        // Fichier d'archive reçu (torrent terminé ou en partage, fichier choisi) : son contenu.
        if (task.isFinished && file.selected && isArchiveName(file.path)) {
            val name = file.path.substringAfterLast('/')
            val label = stringResource(R.string.archive_view_of, name)
            val source = ArchiveSource.ofTask(task.id, name, document = false, fileIndex = file.index)
            TextButton(
                onClick = { viewArchive(source) },
                modifier = Modifier.padding(start = 32.dp),
            ) { Text(stringResource(R.string.archive_view), Modifier.semantics { contentDescription = label }) }
            if (isExtractableName(name)) {
                val extractLabel = stringResource(R.string.extract_of, name)
                TextButton(
                    onClick = { extract(source) },
                    modifier = Modifier.padding(start = 32.dp),
                ) { Text(stringResource(R.string.extract_open), Modifier.semantics { contentDescription = extractLabel }) }
            }
        }
    }
    if (editable && dirty) {
        Button(
            onClick = {
                if (chosen.isEmpty()) {
                    report(Exception(context.getString(R.string.torrent_files_none)))
                } else {
                    app.setFiles(task.id, chosen.sorted()) { error ->
                        report(error)
                        if (error == null) dirty = false
                    }
                }
            },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.torrent_files_apply)) }
    }
}

/** Une ligne des détails : libellé et valeur, lus ensemble. */
@Composable
private fun Fact(label: Int, value: String) {
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
        Text(stringResource(label), style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, style = MaterialTheme.typography.bodyMedium)
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SettingsScreen(
    app: AuroApp,
    snackbar: SnackbarHostState,
    back: () -> Unit,
    report: (Throwable?) -> Unit,
    open: (String) -> Unit,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val settings = app.downloads.settings
    val path = settings["downloads.dir"]?.toString() ?: ""
    val chosenTree = app.tree.value
    val folder = chosenTree?.label ?: path
    val folderSet: (Throwable?) -> Unit = { error ->
        if (error != null) {
            report(error)
        } else {
            scope.launch { snackbar.showSnackbar(context.getString(R.string.folder_changed, app.folderLabel())) }
        }
    }
    // Dossier des nouveaux téléchargements, choisi par le sélecteur du système (2026-12-02) :
    // un dossier par chemin, ou une destination document (SPEC §7.5 bis, 2026-12-13).
    val pickFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) {
            app.acceptFolder(tree) { result ->
                result.fold(
                    { dest ->
                        when (dest) {
                            is Destination.Folder -> app.setFolder(dest.path, folderSet)
                            is Destination.Tree -> {
                                app.setTree(dest)
                                folderSet(null)
                            }
                        }
                    },
                    report,
                )
            }
        }
    }
    Scaffold(
        snackbarHost = { SnackbarHost(snackbar) },
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.settings)) },
                navigationIcon = {
                    val backLabel = stringResource(R.string.back)
                    IconButton(onClick = back, modifier = Modifier.semantics { contentDescription = backLabel }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = null)
                    }
                },
            )
        },
    ) { padding ->
        Column(Modifier.padding(padding).verticalScroll(rememberScrollState()).padding(16.dp)) {
            Fact(R.string.folder, folder)
            Spacer(Modifier.height(8.dp))
            OutlinedButton(onClick = { pickFolder.launch(app.pickerStart(path.takeIf { chosenTree == null })) }, modifier = Modifier.fillMaxWidth()) {
                Text(stringResource(R.string.folder_change))
            }
            if (chosenTree != null || path != app.defaultFolder().path) {
                TextButton(onClick = { app.resetFolder(folderSet) }, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.folder_reset))
                }
            }
            Text(
                stringResource(R.string.folder_note),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(16.dp))
            Text(stringResource(R.string.limit), style = MaterialTheme.typography.titleSmall)
            Column(Modifier.selectableGroup()) {
                val current = app.downloads.downloadLimit.value
                for (limit in LIMITS) {
                    val label = limit?.let { context.rate(it) } ?: stringResource(R.string.no_limit)
                    Choice(label, selected = current == limit) { app.setLimit(limit, report) }
                }
            }
            Spacer(Modifier.height(16.dp))
            Toggle(
                label = stringResource(R.string.neighbor),
                note = stringResource(R.string.neighbor_note),
                on = settings["downloads.neighborChecksum"] != false,
                change = { app.setSetting("downloads.neighborChecksum", it, report) },
            )
            Toggle(
                label = stringResource(R.string.preallocate),
                note = stringResource(R.string.preallocate_note),
                on = settings["downloads.preallocate"] != false,
                change = { app.setSetting("downloads.preallocate", it, report) },
            )
            // Préférences de l'application Android (arrière-plan, SPEC §7.15).
            var wifiOnly by remember { mutableStateOf(app.background.wifiOnly) }
            Toggle(
                label = stringResource(R.string.wifi_only),
                note = stringResource(R.string.wifi_only_note),
                on = wifiOnly,
                change = {
                    app.background.wifiOnly = it
                    wifiOnly = it
                },
            )
            var afterBoot by remember { mutableStateOf(app.background.resumeAfterBoot) }
            Toggle(
                label = stringResource(R.string.resume_boot),
                note = stringResource(R.string.resume_boot_note),
                on = afterBoot,
                change = {
                    app.background.resumeAfterBoot = it
                    afterBoot = it
                },
            )
            // Torrents (étape 5e, comme la rubrique BitTorrent du bureau). Pas d'interface
            // réseau sous Android : le VPN d'Android vaut pour toute l'application (décision
            // du 2026-11-10).
            Spacer(Modifier.height(16.dp))
            Text(stringResource(R.string.bittorrent), style = MaterialTheme.typography.titleMedium)
            Spacer(Modifier.height(8.dp))
            Text(stringResource(R.string.seed_after), style = MaterialTheme.typography.titleSmall)
            val ratio = if (settings.containsKey(RATIO_KEY)) (settings[RATIO_KEY] as? Number)?.toDouble() else 1.0
            val ratios = if (ratio in RATIOS) RATIOS else (RATIOS + ratio).sortedBy { it ?: Double.MAX_VALUE }
            Column(Modifier.selectableGroup()) {
                for (value in ratios) {
                    val label = when (value) {
                        null -> stringResource(R.string.seed_unlimited)
                        0.0 -> stringResource(R.string.seed_none)
                        1.0 -> stringResource(R.string.seed_one)
                        else -> stringResource(R.string.seed_upto, context.ratioChoice(value))
                    }
                    Choice(label, selected = ratio == value) { app.setSetting(RATIO_KEY, value, report) }
                }
            }
            Text(
                stringResource(R.string.seed_note),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(16.dp))
            Text(stringResource(R.string.seed_time), style = MaterialTheme.typography.titleSmall)
            val seedTime = (settings[SEED_TIME_KEY] as? Number)?.toLong()
            val seedTimes = if (seedTime in SEED_TIMES) SEED_TIMES else (SEED_TIMES + seedTime).sortedBy { it ?: Long.MAX_VALUE }
            Column(Modifier.selectableGroup()) {
                for (value in seedTimes) {
                    val label = when {
                        value == null -> stringResource(R.string.seed_time_unlimited)
                        value == 0L -> stringResource(R.string.seed_none)
                        value % 86_400 == 0L -> stringResource(R.string.seed_time_days, (value / 86_400).toInt())
                        value % 3_600 == 0L && value < 86_400 -> stringResource(R.string.seed_time_hours, (value / 3_600).toInt())
                        else -> context.duration(value)
                    }
                    Choice(label, selected = seedTime == value) { app.setSetting(SEED_TIME_KEY, value, report) }
                }
            }
            Text(
                stringResource(R.string.seed_time_note),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(Modifier.height(16.dp))
            Text(stringResource(R.string.upload_limit), style = MaterialTheme.typography.titleSmall)
            Column(Modifier.selectableGroup()) {
                val current = app.downloads.uploadLimit.value
                for (limit in UPLOAD_LIMITS) {
                    val label = limit?.let { context.rate(it) } ?: stringResource(R.string.no_limit)
                    Choice(label, selected = current == limit) { app.setUploadLimit(limit, report) }
                }
            }
            // Comptes et réglages du moteur (phase 10, étape 2, SPEC §4.4), puis « À propos ».
            Spacer(Modifier.height(16.dp))
            AccountRows(app, open)
            Spacer(Modifier.height(16.dp))
            UpdateSettings(app)
            Spacer(Modifier.height(16.dp))
            AboutLines(app)
        }
    }
}

/** Rubriques ouvertes depuis les Réglages : « Retour » y revient. */
private val SETTINGS_SECTIONS = setOf(SCREEN_LOGINS, SCREEN_HOST_KEYS, SCREEN_NOTIFY, SCREEN_SETTINGS_FILE, SCREEN_VIRUSTOTAL)

/** Un choix d'une liste à bouton radio. */
@Composable
private fun Choice(label: String, selected: Boolean, choose: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            // Cible de 48 dp au moins (contrôles d'accessibilité, étape 7c).
            .heightIn(min = 48.dp)
            .selectable(selected = selected, role = Role.RadioButton, onClick = choose)
            .padding(vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioButton(selected = selected, onClick = null)
        Spacer(Modifier.width(12.dp))
        Text(label)
    }
}

@Composable
internal fun Toggle(label: String, note: String, on: Boolean, change: (Boolean) -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .toggleable(value = on, role = Role.Switch, onValueChange = change)
            .padding(vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(label)
            Text(note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Spacer(Modifier.width(12.dp))
        Switch(checked = on, onCheckedChange = null)
    }
}

/**
 * Boîte « Ajouter » : une adresse http(s), ftp(s) ou sftp ([url], tenue par l'appelant), un
 * lien magnet, ou un fichier `.torrent` choisi ; [viewArchive] : le contenu de l'archive à
 * l'adresse écrite ; [folder] : où il s'enregistrera, que [changeFolder] change pour ce
 * téléchargement seul ; [folderError] : pourquoi le dossier choisi a été refusé.
 */
@Composable
private fun AddDialog(
    url: String,
    changeUrl: (String) -> Unit,
    dismiss: () -> Unit,
    confirm: (String) -> Unit,
    chooseTorrent: () -> Unit,
    viewArchive: (String) -> Unit,
    analyze: (String) -> Unit,
    folder: String,
    folderError: String,
    changeFolder: () -> Unit,
) {
    var wrong by rememberSaveable { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(stringResource(R.string.add_title)) },
        text = {
            Column {
                OutlinedTextField(
                    value = url,
                    onValueChange = {
                        changeUrl(it)
                        wrong = false
                    },
                    label = { Text(stringResource(R.string.address)) },
                    placeholder = { Text(stringResource(R.string.address_hint)) },
                    singleLine = true,
                    isError = wrong,
                    supportingText = if (wrong) {
                        { Text(stringResource(R.string.address_invalid)) }
                    } else {
                        null
                    },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    modifier = Modifier.fillMaxWidth(),
                )
                // Contenu de l'archive avant de la télécharger (une seule adresse, SPEC §7.25).
                val address = archiveAddress(url)
                OutlinedButton(
                    onClick = { address?.let(viewArchive) },
                    enabled = address != null,
                    modifier = Modifier.fillMaxWidth(),
                ) { Text(stringResource(R.string.archive_view)) }
                // Les liens de cette page (ou de ce texte), à cocher (SPEC §4.4, phase 11).
                OutlinedButton(onClick = { analyze(url) }, enabled = hasAddress(url), modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.links_button))
                }
                Spacer(Modifier.height(8.dp))
                Fact(R.string.save_in, folder)
                OutlinedButton(onClick = changeFolder, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.folder_change))
                }
                // Zone annoncée présente d'avance, vide sans refus (docs/ACCESSIBILITE.md).
                Text(
                    folderError,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
                Spacer(Modifier.height(8.dp))
                OutlinedButton(onClick = chooseTorrent, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.choose_torrent))
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                val text = url.trim()
                val accepted = listOf("http://", "https://", "ftp://", "ftps://", "sftp://", "magnet:?")
                    .any { text.startsWith(it, ignoreCase = true) }
                if (accepted) confirm(text) else wrong = true
            }) { Text(stringResource(R.string.add)) }
        },
        dismissButton = { TextButton(onClick = dismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
