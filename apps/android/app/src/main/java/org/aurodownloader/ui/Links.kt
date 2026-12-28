package org.aurodownloader.ui

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import org.aurodownloader.AuroApp
import org.aurodownloader.Destination
import org.aurodownloader.R
import org.aurodownloader.engine.LIBRARY_TYPES
import org.aurodownloader.engine.LinkScan
import org.aurodownloader.engine.PageLink

/**
 * Écran « Analyser les liens » (SPEC §4.4, phase 11, étape 3, lot 3) : les liens d'une page ou
 * d'un texte, filtrés par type et par nom, cochés, ajoutés ensemble dans un même dossier. Les
 * filtres défilent avec la liste : sur un petit écran, ils la cacheraient. [added] : tout ajouté.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun LinksScreen(app: AuroApp, scan: LinkScan, added: () -> Unit) {
    val context = LocalContext.current
    val close = { app.linkScan.value = null }
    // Pas pendant l'ajout : son bilan se perdrait.
    BackHandler { if (!scan.busy.value) close() }
    val links = scan.links.value
    val types = scan.types.value
    val query = scan.query.value
    val shown = remember(links, types, query) { scan.shown() }
    val unchecked = scan.unchecked.value
    val chosen = remember(shown, unchecked) { shown.count { it.url !in unchecked } }
    LaunchedEffect(types, query) { app.probeLinks(scan) }
    val pickFolder = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocumentTree()) { tree ->
        if (tree != null) {
            app.acceptFolder(tree) { result ->
                result.fold(
                    {
                        scan.dest.value = it
                        scan.folderError.value = ""
                    },
                    { scan.folderError.value = it.message ?: "" },
                )
            }
        }
    }
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(stringResource(R.string.links_analyze)) },
                navigationIcon = {
                    val backLabel = stringResource(R.string.back)
                    IconButton(onClick = close, enabled = !scan.busy.value, modifier = Modifier.semantics { contentDescription = backLabel }) {
                        Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = null)
                    }
                },
            )
        },
        bottomBar = {
            if (!links.isNullOrEmpty()) {
                Surface(tonalElevation = 3.dp) {
                    Row(
                        Modifier.fillMaxWidth().navigationBarsPadding().padding(horizontal = 16.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Text(
                            stringResource(R.string.links_count, chosen, shown.size, links.size),
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.weight(1f),
                        )
                        Spacer(Modifier.width(8.dp))
                        Button(onClick = { app.addLinks(scan, added) }, enabled = chosen > 0 && !scan.busy.value) {
                            Text(stringResource(R.string.links_add, chosen))
                        }
                    }
                }
            }
        },
    ) { padding ->
        LazyColumn(Modifier.padding(padding), contentPadding = PaddingValues(bottom = 24.dp)) {
            item(key = "entete") {
                Column(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    // Zones annoncées, présentes d'avance : la lecture puis son résultat, les refus.
                    Text(
                        when {
                            links != null -> scan.status.value
                            scan.error.value.isEmpty() -> stringResource(R.string.links_reading)
                            else -> scan.label
                        },
                        Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    )
                    ErrorZone(scan.error.value)
                    if (!links.isNullOrEmpty()) {
                        val folder = scan.dest.value ?: app.tree.value
                        Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
                            Text(stringResource(R.string.save_in), style = MaterialTheme.typography.labelMedium)
                            Text(folder?.label ?: app.folderLabel(), style = MaterialTheme.typography.bodyMedium)
                        }
                        OutlinedButton(
                            onClick = { pickFolder.launch(app.pickerStart((folder as? Destination.Folder)?.path)) },
                            enabled = !scan.busy.value,
                            modifier = Modifier.fillMaxWidth(),
                        ) { Text(stringResource(R.string.folder_change)) }
                        ErrorZone(scan.folderError.value)
                        OutlinedTextField(
                            value = query,
                            onValueChange = { scan.query.value = it },
                            label = { Text(stringResource(R.string.links_filter)) },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Chips(stringResource(R.string.f_type), inset = false) {
                            // Seulement les types présents : une puce sans aucun lien ne sert à rien.
                            val present = remember(links) { links.filter { it.kind != "page" }.map { it.type }.toSet() }
                            for (type in LIBRARY_TYPES + "other") {
                                val on = type in types
                                if (!on && type !in present) continue
                                FilterChip(
                                    selected = on,
                                    onClick = { scan.types.value = if (on) types - type else types + type },
                                    label = { Text(context.typeName(type)) },
                                )
                            }
                        }
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            // Sur les liens montrés ; ceux déjà téléchargés restent décochés (SPEC §7.29).
                            TextButton(onClick = { scan.unchecked.value -= shown.map { it.url }.toSet() - scan.known.value }) {
                                Text(stringResource(R.string.check_all))
                            }
                            TextButton(onClick = { scan.unchecked.value += shown.map { it.url } }) { Text(stringResource(R.string.check_none)) }
                        }
                        if (shown.isEmpty()) Text(stringResource(R.string.links_nothing_shown))
                    }
                }
            }
            items(shown, key = { it.url }) { link ->
                LinkRow(scan, link, checked = link.url !in unchecked)
                HorizontalDivider()
            }
        }
    }
}

/** Un lien : sa case, son nom, puis sa taille et son adresse ; lu d'un seul tenant par TalkBack. */
@Composable
private fun LinkRow(scan: LinkScan, link: PageLink, checked: Boolean) {
    val context = LocalContext.current
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .toggleable(value = checked, enabled = !scan.busy.value, role = Role.Checkbox) { on ->
                scan.unchecked.value = if (on) scan.unchecked.value - link.url else scan.unchecked.value + link.url
            }
            .padding(horizontal = 16.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked = checked, onCheckedChange = null, enabled = !scan.busy.value)
        Spacer(Modifier.width(8.dp))
        Column(Modifier.weight(1f)) {
            Text(link.name.ifEmpty { link.url }, maxLines = 2, overflow = TextOverflow.Ellipsis)
            val size = scan.sizes[link.url]?.takeIf { it >= 0 }
            val facts = listOfNotNull(
                if (link.url in scan.known.value) stringResource(R.string.links_already) else null,
                when {
                    size != null -> context.bytes(size)
                    link.url in scan.reading.value -> stringResource(R.string.links_size_reading)
                    else -> null
                },
                link.url,
            )
            Text(
                facts.joinToString(" · "),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
