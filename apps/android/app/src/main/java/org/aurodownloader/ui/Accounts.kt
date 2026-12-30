package org.aurodownloader.ui

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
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
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.launch
import org.aurodownloader.AuroApp
import org.aurodownloader.R
import org.aurodownloader.engine.ImportItem
import org.aurodownloader.engine.ImportReport
import org.aurodownloader.engine.NOTIFY_DEFAULT_EVENTS
import org.aurodownloader.engine.NOTIFY_EVENTS
import org.aurodownloader.engine.NOTIFY_KINDS
import org.aurodownloader.engine.NotifyTarget
import org.aurodownloader.engine.SavedHostKey
import org.aurodownloader.engine.SiteLogin
import org.aurodownloader.engine.ToEnter
import org.aurodownloader.engine.documentGroups
import org.aurodownloader.engine.settingsFileName
import org.json.JSONObject
import java.time.LocalDate
import java.util.Locale

// Rubriques des Réglages ajoutées à la phase 10, étape 2 (SPEC §4.4) : identifiants de sites,
// clés SSH enregistrées, notifications, export et import des réglages, « À propos ». Un refus
// dans une boîte ouverte s'y affiche, dans une zone annoncée présente d'avance
// (docs/ACCESSIBILITE.md) ; ailleurs, dans la zone de messages de l'écran.

/** Écrans des rubriques, par leur nom dans la navigation de [AuroScreens]. */
const val SCREEN_LOGINS = "logins"
const val SCREEN_HOST_KEYS = "hostkeys"
const val SCREEN_NOTIFY = "notify"
const val SCREEN_SETTINGS_FILE = "settingsfile"
const val SCREEN_VIRUSTOTAL = "virustotal"

/** Lignes des Réglages vers les rubriques ; [open] reçoit le nom de l'écran. */
@Composable
fun AccountRows(app: AuroApp, open: (String) -> Unit) {
    Text(
        stringResource(R.string.accounts_section),
        style = MaterialTheme.typography.titleMedium,
        modifier = Modifier.semantics { heading() },
    )
    Spacer(Modifier.height(4.dp))
    if (app.vaultUnavailable.value) VaultUnavailable(app::resetVault)
    NavRow(stringResource(R.string.logins_title), stringResource(R.string.logins_row_note)) { open(SCREEN_LOGINS) }
    NavRow(stringResource(R.string.host_keys_title), stringResource(R.string.host_keys_row_note)) { open(SCREEN_HOST_KEYS) }
    NavRow(stringResource(R.string.notify_title), stringResource(R.string.notify_row_note)) { open(SCREEN_NOTIFY) }
    NavRow(stringResource(R.string.vt_key_title), stringResource(R.string.vt_key_row_note)) { open(SCREEN_VIRUSTOTAL) }
    NavRow(stringResource(R.string.settings_file_title), stringResource(R.string.settings_file_row_note)) { open(SCREEN_SETTINGS_FILE) }
}

/**
 * La clé du coffre n'a pas pu être lue (SPEC §4.4) : ce que cela change, et, si l'erreur dure,
 * repartir d'un coffre vide après confirmation ([reset], faux si Android le refuse).
 */
@Composable
internal fun VaultUnavailable(reset: () -> Boolean) {
    var asking by rememberSaveable { mutableStateOf(false) }
    // `null` : rien demandé ; sinon fait, ou refusé.
    var done by rememberSaveable { mutableStateOf<Boolean?>(null) }
    val context = LocalContext.current
    Text(stringResource(R.string.vault_unavailable_title), style = MaterialTheme.typography.titleSmall, modifier = Modifier.semantics { heading() })
    Note(stringResource(R.string.vault_unavailable))
    if (done != true) {
        OutlinedButton(onClick = { asking = true }, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.vault_start_empty))
        }
    }
    // Zone annoncée présente d'avance.
    Text(
        when (done) {
            true -> context.getString(R.string.vault_start_empty_done)
            false -> context.getString(R.string.vault_start_empty_failed)
            null -> ""
        },
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
    )
    if (asking) {
        Confirm(
            stringResource(R.string.vault_start_empty_title),
            stringResource(R.string.vault_start_empty_text),
            stringResource(R.string.vault_start_empty_confirm),
            dismiss = { asking = false },
        ) {
            asking = false
            done = reset()
        }
    }
}

/** « À propos », en bas des Réglages : versions de l'application et du moteur, éditeur. */
@Composable
fun AboutLines(app: AuroApp) {
    var engine by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(Unit) { app.accounts.engineVersion { engine = it } }
    Text(
        stringResource(R.string.about),
        style = MaterialTheme.typography.titleMedium,
        modifier = Modifier.semantics { heading() },
    )
    Text(stringResource(R.string.about_versions, app.appVersion(), engine ?: "?"))
    Text(stringResource(R.string.about_publisher), color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** Une ligne qui ouvre une rubrique : son titre et ce qu'elle contient, lus ensemble. */
@Composable
internal fun NavRow(title: String, note: String, open: () -> Unit) {
    Column(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .clickable(role = Role.Button, onClick = open)
            .padding(vertical = 8.dp),
    ) {
        Text(title)
        Text(note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Écran d'une rubrique : titre, retour, zone de messages, contenu qui défile. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SubScreen(title: String, snackbar: SnackbarHostState, back: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    Scaffold(
        snackbarHost = { SnackbarHost(snackbar) },
        topBar = {
            TopAppBar(
                title = { Text(title) },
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
            content = content,
        )
    }
}

/** Note sous un titre ou un champ. */
@Composable
internal fun Note(text: String) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** Zone d'erreur d'une boîte : présente d'avance, vide sans refus, annoncée. */
@Composable
internal fun ErrorZone(text: String) {
    Text(
        text,
        color = MaterialTheme.colorScheme.error,
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
    )
}

/** Case à cocher et son libellé, cible entière ; [modifier] : focus demandé, erreur liée. */
@Composable
internal fun CheckRow(
    label: String,
    checked: Boolean,
    enabled: Boolean = true,
    modifier: Modifier = Modifier,
    change: (Boolean) -> Unit,
) {
    Row(
        modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .toggleable(value = checked, enabled = enabled, role = Role.Checkbox, onValueChange = change),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked = checked, onCheckedChange = null, enabled = enabled)
        Spacer(Modifier.width(8.dp))
        Text(label)
    }
}

/** Un choix d'une liste à bouton radio. */
@Composable
internal fun RadioRow(label: String, selected: Boolean, choose: () -> Unit) {
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 48.dp)
            .selectable(selected = selected, role = Role.RadioButton, onClick = choose),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioButton(selected = selected, onClick = null)
        Spacer(Modifier.width(8.dp))
        Text(label)
    }
}

/**
 * Boîte à champs de saisie : elle se rétrécit au-dessus du clavier (`safeDrawingPadding`),
 * son contenu défile et ses boutons restent visibles ; sans cela, le clavier les couvrait
 * (essai sur la tablette du 2026-12-19).
 */
internal val FORM_DIALOG = DialogProperties(decorFitsSystemWindows = false)

/** Boîte ouverte des identifiants, gardée quand l'écran tourne (essai du 2026-12-19). */
private val LOGIN_SAVER = Saver<SiteLogin?, ArrayList<Any?>>(
    save = { it?.let { l -> arrayListOf(l.id, l.site, l.username, l.allowPlain, l.keyPath, l.hasPassword) } },
    restore = { SiteLogin(it[0] as String, it[1] as String, it[2] as String, it[3] as Boolean, it[4] as String?, it[5] as Boolean?) },
)

/** Boîte ouverte d'une destination des notifications, gardée quand l'écran tourne. */
private val NOTIFY_SAVER = Saver<NotifyTarget?, ArrayList<Any?>>(
    save = {
        it?.let { t ->
            arrayListOf(t.id, t.name, t.kind, t.url, t.hasToken, ArrayList(t.events), t.discreet, t.enabled, t.language, t.lastOkAt, t.lastError)
        }
    },
    restore = {
        @Suppress("UNCHECKED_CAST")
        NotifyTarget(
            it[0] as String, it[1] as String, it[2] as String, it[3] as String, it[4] as Boolean,
            (it[5] as List<String>).toSet(), it[6] as Boolean, it[7] as Boolean, it[8] as String, it[9] as Long?, it[10] as String?,
        )
    },
)

/** Une confirmation : [confirm] fait l'action, « Annuler » la laisse. */
@Composable
internal fun Confirm(title: String, text: String, confirm: String, dismiss: () -> Unit, accept: () -> Unit) {
    AlertDialog(
        onDismissRequest = dismiss,
        title = { Text(title) },
        text = { Text(text) },
        confirmButton = { TextButton(onClick = accept) { Text(confirm) } },
        dismissButton = { TextButton(onClick = dismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

// ---------- Identifiants de sites (SPEC §7.14, §7.22) ----------

/**
 * « Identifiants de sites » : liste, ajout, modification, retrait. [prefill] : identifiants à
 * saisir après un import (site et nom), ouverts une fois dans la boîte.
 */
@Composable
fun LoginsScreen(app: AuroApp, snackbar: SnackbarHostState, back: () -> Unit, prefill: ToEnter?, prefillUsed: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val say: (String) -> Unit = { text -> scope.launch { snackbar.showSnackbar(text) } }
    var logins by remember { mutableStateOf<List<SiteLogin>?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    // Boîte ouverte : identifiants modifiés, ou nouveaux (`id` nul).
    var editing by rememberSaveable(stateSaver = LOGIN_SAVER) { mutableStateOf<SiteLogin?>(null) }
    LaunchedEffect(reload) {
        app.accounts.logins { reply ->
            reply.onSuccess { logins = it }.onFailure { say(context.getString(R.string.refused, it.message ?: "")) }
        }
    }
    LaunchedEffect(prefill) {
        if (prefill != null) {
            editing = SiteLogin("", prefill.site ?: "", prefill.username ?: "", false, null, null)
            prefillUsed()
        }
    }
    SubScreen(stringResource(R.string.logins_title), snackbar, back) {
        Note(stringResource(R.string.logins_note))
        Button(onClick = { editing = SiteLogin("", "", "", false, null, null) }, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.login_add))
        }
        val list = logins
        when {
            list == null -> Note(stringResource(R.string.loading))
            list.isEmpty() -> Note(stringResource(R.string.logins_empty))
            else -> for (login in list) {
                HorizontalDivider()
                val status = when {
                    login.hasPassword == false -> stringResource(R.string.login_password_missing)
                    login.keyPath != null -> stringResource(R.string.login_with_key)
                    else -> stringResource(R.string.login_password_saved)
                }
                Column(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .clickable(role = Role.Button) { editing = login }
                        .padding(vertical = 6.dp),
                ) {
                    Text(login.site)
                    Text(
                        stringResource(R.string.login_row, login.username, status),
                        style = MaterialTheme.typography.bodySmall,
                        color = if (login.hasPassword == false) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
    val open = editing
    if (open != null) {
        LoginDialog(
            app,
            open,
            dismiss = { editing = null },
            saved = { login ->
                editing = null
                reload += 1
                app.entered { it.kind == "login" && it.site == login.site }
                say(context.getString(R.string.login_saved, login.site))
            },
            deleted = { site ->
                editing = null
                reload += 1
                say(context.getString(R.string.login_deleted, site))
            },
        )
    }
}

/**
 * Identifiants d'un site : site, nom, mot de passe masqué (vide : gardé), FTP sans
 * chiffrement, clé privée SSH copiée dans l'application. Une clé choisie puis abandonnée est
 * effacée ; l'ancienne l'est quand une autre la remplace, ou que les identifiants partent.
 */
@Composable
private fun LoginDialog(
    app: AuroApp,
    login: SiteLogin,
    dismiss: () -> Unit,
    saved: (SiteLogin) -> Unit,
    deleted: (String) -> Unit,
) {
    val context = LocalContext.current
    val existing = login.id.isNotEmpty()
    var site by rememberSaveable(login.id) { mutableStateOf(login.site) }
    var username by rememberSaveable(login.id) { mutableStateOf(login.username) }
    // Pas `rememberSaveable` : un secret n'entre pas dans l'état gardé par Android.
    var password by remember(login.id) { mutableStateOf("") }
    var allowPlain by rememberSaveable(login.id) { mutableStateOf(login.allowPlain) }
    // Clé choisie dans cette boîte (copiée, pas encore enregistrée), ou l'ancienne retirée.
    var newKey by rememberSaveable(login.id) { mutableStateOf<String?>(null) }
    var dropKey by rememberSaveable(login.id) { mutableStateOf(false) }
    var error by rememberSaveable(login.id) { mutableStateOf("") }
    var confirmDelete by remember { mutableStateOf(false) }
    val close = {
        app.forgetKey(newKey)
        dismiss()
    }
    val pickKey = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            app.copyKey(uri) { copied ->
                copied.onSuccess { path ->
                    app.forgetKey(newKey)
                    newKey = path
                    dropKey = false
                    error = ""
                }.onFailure { error = it.message ?: "" }
            }
        }
    }
    val hasKey = newKey != null || (login.keyPath != null && !dropKey)
    AlertDialog(
        onDismissRequest = close,
        modifier = Modifier.safeDrawingPadding(),
        properties = FORM_DIALOG,
        title = { Text(stringResource(R.string.login_dialog_title)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                OutlinedTextField(
                    value = site,
                    onValueChange = { site = it; error = "" },
                    label = { Text(stringResource(R.string.login_site)) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    modifier = Modifier.fillMaxWidth(),
                )
                Note(stringResource(R.string.login_site_note))
                OutlinedTextField(
                    value = username,
                    onValueChange = { username = it; error = "" },
                    label = { Text(stringResource(R.string.login_username)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                OutlinedTextField(
                    value = password,
                    onValueChange = { password = it; error = "" },
                    label = { Text(stringResource(if (hasKey) R.string.login_passphrase else R.string.login_password)) },
                    singleLine = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (existing && login.hasPassword != false) Note(stringResource(R.string.login_keep_password))
                if (login.hasPassword == false) Note(stringResource(R.string.login_password_missing_note))
                Spacer(Modifier.height(4.dp))
                Text(stringResource(R.string.login_key), style = MaterialTheme.typography.titleSmall)
                Note(
                    when {
                        newKey != null -> stringResource(R.string.login_key_new)
                        hasKey -> stringResource(R.string.login_key_saved)
                        else -> stringResource(R.string.login_key_none)
                    },
                )
                OutlinedButton(onClick = { pickKey.launch(arrayOf("*/*")) }, modifier = Modifier.fillMaxWidth()) {
                    Text(stringResource(R.string.login_key_choose))
                }
                if (hasKey) {
                    TextButton(onClick = {
                        app.forgetKey(newKey)
                        newKey = null
                        dropKey = login.keyPath != null
                    }, modifier = Modifier.fillMaxWidth()) { Text(stringResource(R.string.login_key_remove)) }
                }
                Note(stringResource(R.string.login_key_note))
                CheckRow(stringResource(R.string.login_plain), allowPlain) { allowPlain = it }
                Note(stringResource(R.string.login_plain_note))
                if (existing) {
                    TextButton(onClick = { confirmDelete = true }, modifier = Modifier.fillMaxWidth()) {
                        Text(stringResource(R.string.login_delete), color = MaterialTheme.colorScheme.error)
                    }
                }
                ErrorZone(error)
            }
        },
        confirmButton = {
            TextButton(onClick = {
                if (site.isBlank() || username.isBlank()) {
                    error = context.getString(R.string.login_fields_missing)
                    return@TextButton
                }
                val params = JSONObject().put("site", site.trim()).put("username", username.trim()).put("allowPlain", allowPlain)
                if (existing) params.put("loginId", login.id)
                if (password.isNotEmpty()) params.put("password", password)
                when {
                    newKey != null -> params.put("keyPath", newKey)
                    dropKey -> params.put("keyPath", "")
                }
                app.accounts.setLogin(params) { reply ->
                    reply.onSuccess { done ->
                        // L'ancienne clé, remplacée ou retirée, n'est plus lue par personne.
                        if (login.keyPath != null && login.keyPath != done.keyPath && app.isCopiedKey(login.keyPath)) {
                            app.forgetKey(login.keyPath)
                        }
                        saved(done)
                    }.onFailure { error = it.message ?: "" }
                }
            }) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onClick = close) { Text(stringResource(R.string.cancel)) } },
    )
    if (confirmDelete) {
        Confirm(
            title = stringResource(R.string.login_delete_title),
            text = stringResource(R.string.login_delete_text, login.site),
            confirm = stringResource(R.string.remove_short),
            dismiss = { confirmDelete = false },
        ) {
            confirmDelete = false
            app.accounts.deleteLogin(login.id) { failure ->
                if (failure == null) {
                    app.forgetKey(newKey)
                    app.forgetKey(login.keyPath)
                    deleted(login.site)
                } else {
                    error = failure.message ?: ""
                }
            }
        }
    }
}

// ---------- Clés SSH enregistrées (SPEC §7.22) ----------

/** Clés des serveurs SFTP acceptées ; « Retirer » après confirmation. */
@Composable
fun HostKeysScreen(app: AuroApp, snackbar: SnackbarHostState, back: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val say: (String) -> Unit = { text -> scope.launch { snackbar.showSnackbar(text) } }
    var keys by remember { mutableStateOf<List<SavedHostKey>?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    var removing by remember { mutableStateOf<SavedHostKey?>(null) }
    LaunchedEffect(reload) {
        app.accounts.hostKeys { reply ->
            reply.onSuccess { keys = it }.onFailure { say(context.getString(R.string.refused, it.message ?: "")) }
        }
    }
    SubScreen(stringResource(R.string.host_keys_title), snackbar, back) {
        Note(stringResource(R.string.host_keys_note))
        val list = keys
        when {
            list == null -> Note(stringResource(R.string.loading))
            list.isEmpty() -> Note(stringResource(R.string.host_keys_empty))
            else -> for (key in list) {
                HorizontalDivider()
                Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
                    Text(key.address)
                    Text(
                        "${key.algorithm} ${key.fingerprint}",
                        style = MaterialTheme.typography.bodySmall,
                        fontFamily = FontFamily.Monospace,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                val label = stringResource(R.string.host_key_remove_of, key.address)
                // Le nom sur le texte du bouton : posé sur le bouton, il n'arrive pas jusqu'à l'élément
                // cliquable de l'arbre d'Android (AccessibilityTest) ; le texte y est fusionné.
                TextButton(onClick = { removing = key }) {
                    Text(stringResource(R.string.remove_short), Modifier.semantics { contentDescription = label })
                }
            }
        }
    }
    val key = removing
    if (key != null) {
        Confirm(
            title = stringResource(R.string.host_key_remove_title),
            text = stringResource(R.string.host_key_remove_text, key.address),
            confirm = stringResource(R.string.remove_short),
            dismiss = { removing = null },
        ) {
            removing = null
            app.accounts.removeHostKey(key) { failure ->
                if (failure == null) {
                    reload += 1
                    say(context.getString(R.string.host_key_removed, key.address))
                } else {
                    say(context.getString(R.string.refused, failure.message ?: ""))
                }
            }
        }
    }
}

// ---------- Clé VirusTotal (SPEC §7.26) ----------

/** Clé VirusTotal de l'utilisateur : rangée au coffre, jamais montrée ; « Retirer la clé ». */
@Composable
fun VirusTotalScreen(app: AuroApp, snackbar: SnackbarHostState, back: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val say: (String) -> Unit = { text -> scope.launch { snackbar.showSnackbar(text) } }
    var saved by remember { mutableStateOf<Boolean?>(null) }
    // Pas `rememberSaveable` : un secret n'entre pas dans l'état gardé par Android.
    var key by remember { mutableStateOf("") }
    var error by remember { mutableStateOf("") }
    val refused: (Throwable) -> Unit = { error = context.getString(R.string.refused, it.message ?: "") }
    LaunchedEffect(Unit) { app.accounts.hasVirusTotalKey { it.fold({ has -> saved = has }, refused) } }
    SubScreen(stringResource(R.string.vt_key_title), snackbar, back) {
        Note(stringResource(R.string.vt_key_note))
        Text(
            when (saved) {
                null -> stringResource(R.string.loading)
                true -> stringResource(R.string.vt_key_set)
                false -> stringResource(R.string.vt_key_unset)
            },
        )
        OutlinedTextField(
            value = key,
            onValueChange = {
                key = it
                error = ""
            },
            label = { Text(stringResource(R.string.vt_key_title)) },
            singleLine = true,
            isError = error.isNotEmpty(),
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
            modifier = Modifier.fillMaxWidth(),
        )
        ErrorZone(error)
        Button(
            onClick = {
                val typed = key.trim()
                if (typed.isEmpty()) {
                    error = context.getString(R.string.vt_key_empty)
                } else {
                    app.accounts.setVirusTotalKey(typed) { reply ->
                        reply.fold(
                            {
                                saved = it
                                key = ""
                                say(context.getString(R.string.vt_key_saved))
                            },
                            refused,
                        )
                    }
                }
            },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.save)) }
        if (saved == true) {
            OutlinedButton(
                onClick = {
                    app.accounts.setVirusTotalKey(null) { reply ->
                        reply.fold(
                            {
                                saved = it
                                say(context.getString(R.string.vt_key_removed))
                            },
                            refused,
                        )
                    }
                },
                modifier = Modifier.fillMaxWidth(),
            ) { Text(stringResource(R.string.vt_key_remove)) }
        }
    }
}

// ---------- Notifications (SPEC §7.24) ----------

/** Libellé d'un événement des notifications. */
private fun eventLabel(event: String): Int = when (event) {
    "completed" -> R.string.notify_event_completed
    "failed" -> R.string.notify_event_failed
    "newItems" -> R.string.notify_event_new_items
    "queueDone" -> R.string.notify_event_queue_done
    "diskFull" -> R.string.notify_event_disk_full
    // Jamais proposé ici (pas de rangement sous Android) : destination importée du bureau.
    "tidied" -> R.string.notify_event_tidied
    else -> R.string.notify_event_suspect
}

private fun kindLabel(kind: String): Int = when (kind) {
    "ntfy" -> R.string.notify_kind_ntfy
    "gotify" -> R.string.notify_kind_gotify
    else -> R.string.notify_kind_webhook
}

/**
 * « Notifications » : destinations ntfy, Gotify ou webhook, « Essayer », ajout, modification,
 * retrait. [openName] : destination dont le jeton est à saisir après un import, ouverte une fois.
 */
@Composable
fun NotifyScreen(app: AuroApp, snackbar: SnackbarHostState, back: () -> Unit, openName: String?, openUsed: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val say: (String) -> Unit = { text -> scope.launch { snackbar.showSnackbar(text) } }
    var targets by remember { mutableStateOf<List<NotifyTarget>?>(null) }
    var reload by remember { mutableIntStateOf(0) }
    // Boîte ouverte : destination modifiée, ou nouvelle (`id` vide).
    var editing by rememberSaveable(stateSaver = NOTIFY_SAVER) { mutableStateOf<NotifyTarget?>(null) }
    LaunchedEffect(reload) {
        app.accounts.notifyTargets { reply ->
            reply.onSuccess { list ->
                targets = list
                if (openName != null) {
                    list.firstOrNull { it.name == openName }?.let { editing = it }
                    openUsed()
                }
            }.onFailure { say(context.getString(R.string.refused, it.message ?: "")) }
        }
    }
    val language = if (Locale.getDefault().language == "fr") "fr" else "en"
    SubScreen(stringResource(R.string.notify_title), snackbar, back) {
        Note(stringResource(R.string.notify_note))
        Button(
            onClick = {
                editing = NotifyTarget("", "", "ntfy", "", false, NOTIFY_DEFAULT_EVENTS, false, true, language, null, null)
            },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.notify_add)) }
        val list = targets
        when {
            list == null -> Note(stringResource(R.string.loading))
            list.isEmpty() -> Note(stringResource(R.string.notify_empty))
            else -> for (target in list) {
                HorizontalDivider()
                val state = when {
                    !target.enabled -> stringResource(R.string.notify_disabled)
                    target.lastError != null -> stringResource(R.string.notify_last_error, target.lastError)
                    target.lastOkAt != null -> stringResource(R.string.notify_last_ok, context.date(target.lastOkAt))
                    else -> stringResource(R.string.notify_enabled)
                }
                Column(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .clickable(role = Role.Button) { editing = target }
                        .padding(vertical = 6.dp),
                ) {
                    Text(target.name)
                    Text(
                        stringResource(R.string.notify_row, stringResource(kindLabel(target.kind)), state),
                        style = MaterialTheme.typography.bodySmall,
                        color = if (target.lastError != null && target.enabled) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                val label = stringResource(R.string.notify_test_of, target.name)
                TextButton(
                    onClick = {
                        app.accounts.testNotify(target.id) { reply ->
                            reply.onSuccess { failure ->
                                say(
                                    if (failure == null) context.getString(R.string.notify_test_ok, target.name)
                                    else context.getString(R.string.notify_test_failed, target.name, failure),
                                )
                                reload += 1
                            }.onFailure { say(context.getString(R.string.refused, it.message ?: "")) }
                        }
                    },
                ) { Text(stringResource(R.string.notify_test), Modifier.semantics { contentDescription = label }) }
            }
        }
    }
    val open = editing
    if (open != null) {
        NotifyDialog(
            app,
            open,
            dismiss = { editing = null },
            saved = { target, tokenGiven ->
                editing = null
                reload += 1
                if (tokenGiven) app.entered { it.kind == "notifyToken" && it.name == target.name }
                say(context.getString(R.string.notify_saved, target.name))
            },
            deleted = { name ->
                editing = null
                reload += 1
                say(context.getString(R.string.notify_deleted, name))
            },
        )
    }
}

/** Une destination des notifications : comme la boîte de la page (Options › Notifications). */
@Composable
private fun NotifyDialog(
    app: AuroApp,
    target: NotifyTarget,
    dismiss: () -> Unit,
    saved: (NotifyTarget, Boolean) -> Unit,
    deleted: (String) -> Unit,
) {
    val context = LocalContext.current
    val existing = target.id.isNotEmpty()
    var name by rememberSaveable(target.id) { mutableStateOf(target.name) }
    var kind by rememberSaveable(target.id) { mutableStateOf(target.kind) }
    var url by rememberSaveable(target.id) { mutableStateOf(target.url) }
    // Pas `rememberSaveable` : un secret n'entre pas dans l'état gardé par Android.
    var token by remember(target.id) { mutableStateOf("") }
    var dropToken by rememberSaveable(target.id) { mutableStateOf(false) }
    var events by rememberSaveable(target.id) { mutableStateOf(target.events.toList()) }
    var discreet by rememberSaveable(target.id) { mutableStateOf(target.discreet) }
    var enabled by rememberSaveable(target.id) { mutableStateOf(target.enabled) }
    var language by rememberSaveable(target.id) { mutableStateOf(target.language) }
    var error by rememberSaveable(target.id) { mutableStateOf("") }
    var confirmDelete by remember { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = dismiss,
        modifier = Modifier.safeDrawingPadding(),
        properties = FORM_DIALOG,
        title = { Text(stringResource(R.string.notify_dialog_title)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it; error = "" },
                    label = { Text(stringResource(R.string.notify_name)) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Text(stringResource(R.string.notify_kind), style = MaterialTheme.typography.titleSmall)
                Column(Modifier.selectableGroup()) {
                    for (choice in NOTIFY_KINDS) {
                        RadioRow(stringResource(kindLabel(choice)), kind == choice) { kind = choice; error = "" }
                    }
                }
                OutlinedTextField(
                    value = url,
                    onValueChange = { url = it; error = "" },
                    label = { Text(stringResource(R.string.notify_url)) },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri),
                    modifier = Modifier.fillMaxWidth(),
                )
                Note(
                    stringResource(
                        when (kind) {
                            "ntfy" -> R.string.notify_url_ntfy
                            "gotify" -> R.string.notify_url_gotify
                            else -> R.string.notify_url_webhook
                        },
                    ),
                )
                OutlinedTextField(
                    value = token,
                    onValueChange = { token = it; error = "" },
                    label = { Text(stringResource(R.string.notify_token)) },
                    singleLine = true,
                    enabled = !dropToken,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password),
                    modifier = Modifier.fillMaxWidth(),
                )
                Note(
                    stringResource(if (kind == "gotify") R.string.notify_token_gotify else R.string.notify_token_optional) +
                        if (target.hasToken) " " + stringResource(R.string.notify_token_keep) else "",
                )
                if (target.hasToken) {
                    CheckRow(stringResource(R.string.notify_token_drop), dropToken) { dropToken = it; if (it) token = "" }
                }
                Text(stringResource(R.string.notify_events), style = MaterialTheme.typography.titleSmall)
                for (event in NOTIFY_EVENTS) {
                    CheckRow(stringResource(eventLabel(event)), event in events) { on ->
                        events = if (on) events + event else events - event
                        error = ""
                    }
                }
                Note(stringResource(R.string.notify_events_note))
                Text(stringResource(R.string.notify_language), style = MaterialTheme.typography.titleSmall)
                Column(Modifier.selectableGroup()) {
                    RadioRow("Français", language == "fr") { language = "fr" }
                    RadioRow("English", language == "en") { language = "en" }
                }
                CheckRow(stringResource(R.string.notify_discreet), discreet) { discreet = it }
                Note(stringResource(R.string.notify_discreet_note))
                Row(
                    Modifier
                        .fillMaxWidth()
                        .heightIn(min = 48.dp)
                        .toggleable(value = enabled, role = Role.Switch) { enabled = it },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text(stringResource(R.string.notify_enabled_switch), Modifier.weight(1f))
                    Switch(checked = enabled, onCheckedChange = null)
                }
                if (existing) {
                    TextButton(onClick = { confirmDelete = true }, modifier = Modifier.fillMaxWidth()) {
                        Text(stringResource(R.string.notify_delete), color = MaterialTheme.colorScheme.error)
                    }
                }
                ErrorZone(error)
            }
        },
        confirmButton = {
            TextButton(onClick = {
                when {
                    name.isBlank() || url.isBlank() -> error = context.getString(R.string.notify_fields_missing)
                    events.isEmpty() -> error = context.getString(R.string.notify_events_missing)
                    else -> {
                        val params = JSONObject()
                            .put("name", name.trim())
                            .put("kind", kind)
                            .put("url", url.trim())
                            .put("events", org.json.JSONArray(NOTIFY_EVENTS.filter { it in events }))
                            .put("discreet", discreet)
                            .put("enabled", enabled)
                            .put("language", language)
                        if (existing) params.put("targetId", target.id)
                        when {
                            dropToken -> params.put("token", JSONObject.NULL)
                            token.isNotEmpty() -> params.put("token", token)
                        }
                        app.accounts.setNotify(params) { reply ->
                            reply.onSuccess { saved(it, token.isNotEmpty()) }.onFailure { error = it.message ?: "" }
                        }
                    }
                }
            }) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onClick = dismiss) { Text(stringResource(R.string.cancel)) } },
    )
    if (confirmDelete) {
        Confirm(
            title = stringResource(R.string.notify_delete_title),
            text = stringResource(R.string.notify_delete_text, target.name),
            confirm = stringResource(R.string.remove_short),
            dismiss = { confirmDelete = false },
        ) {
            confirmDelete = false
            app.accounts.removeNotify(target.id) { failure ->
                if (failure == null) deleted(target.name) else error = failure.message ?: ""
            }
        }
    }
}

// ---------- Export et import des réglages (SPEC §7.27, §4.4) ----------

private fun groupLabel(group: String): Int = when (group) {
    "engine" -> R.string.group_engine
    "rules" -> R.string.group_projects
    "accounts" -> R.string.group_accounts
    else -> R.string.group_library
}

private fun itemKindLabel(kind: String): Int = when (kind) {
    "setting" -> R.string.kind_setting
    "proxy" -> R.string.kind_proxy
    "scan" -> R.string.kind_scan
    "schedule" -> R.string.kind_schedule
    "queue" -> R.string.kind_queue
    "rule" -> R.string.kind_rule
    "project" -> R.string.kind_project
    "notify" -> R.string.kind_notify
    "login" -> R.string.kind_login
    "hostKey" -> R.string.kind_host_key
    else -> R.string.kind_entry
}

private fun actionLabel(action: String): Int = when (action) {
    "add" -> R.string.action_add
    "replace" -> R.string.action_replace
    "skip" -> R.string.action_skip
    else -> R.string.action_failed
}

/** Raisons et avertissements de `settings.import`, comme la page ; un code inconnu tel quel. */
private fun noteLabel(code: String): Int? = when (code) {
    "INVALID" -> R.string.note_invalid
    "NOT_IMPORTED" -> R.string.note_not_imported
    "UNKNOWN_SETTING" -> R.string.note_unknown_setting
    "DIR_MISSING" -> R.string.note_dir_missing
    "PATH_OTHER_SYSTEM" -> R.string.note_path_other_system
    "PATH_MISSING" -> R.string.note_path_missing
    "PASSWORD_NEEDED" -> R.string.note_password_needed
    "TOKEN_NEEDED" -> R.string.note_token_needed
    "KEY_DIFFERENT" -> R.string.note_key_different
    "NOTE_KEPT" -> R.string.note_note_kept
    "KEEP_DAYS_SHORTER" -> R.string.note_keep_days_shorter
    "PLAIN_NOT_IMPORTED" -> R.string.note_plain_not_imported
    "COMMAND_DISABLED" -> R.string.note_command_disabled
    "TRASH_DISABLED" -> R.string.note_trash_disabled
    "AGE_NOT_IMPORTED" -> R.string.note_age_not_imported
    "ANTIVIRUS_DISABLED" -> R.string.note_antivirus_disabled
    "END_ACTION_DISABLED" -> R.string.note_end_action_disabled
    "NOTIFY_DISABLED" -> R.string.note_notify_disabled
    "PAUSED" -> R.string.note_paused
    "QUEUE_MISSING" -> R.string.note_queue_missing
    "SCHEDULE_MISSING" -> R.string.note_schedule_missing
    "NOT_ON_THIS_DEVICE" -> R.string.note_not_on_this_device
    else -> null
}

/** Ce que [toEnter] demande, lisiblement. */
@Composable
private fun secretText(secret: ToEnter): String = when (secret.kind) {
    "login" -> stringResource(R.string.enter_login, secret.username ?: "", secret.site ?: "")
    "notifyToken" -> stringResource(R.string.enter_notify_token, secret.name ?: "")
    "proxyPassword" -> stringResource(R.string.enter_proxy)
    else -> secret.kind
}

/**
 * « Exporter et importer les réglages » : export par le sélecteur d'Android ; import d'un
 * fichier choisi, groupes cochés, aperçu, puis « Importer » ; secrets à saisir ensuite.
 * [enter] ouvre la rubrique où saisir un secret.
 */
@Composable
fun SettingsFileScreen(app: AuroApp, snackbar: SnackbarHostState, back: () -> Unit, enter: (ToEnter) -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val say: (String) -> Unit = { text -> scope.launch { snackbar.showSnackbar(text) } }
    val file = app.importing.value
    var groups by rememberSaveable(file?.name) { mutableStateOf(file?.let { documentGroups(it.document) } ?: emptyList()) }
    var report by remember(file) { mutableStateOf<ImportReport?>(null) }
    var busy by remember { mutableStateOf(false) }
    // Erreur d'un fichier refusé, ou de l'import : annoncée.
    var failure by rememberSaveable { mutableStateOf("") }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("application/json")) { uri ->
        if (uri != null) {
            app.accounts.export { reply ->
                reply.onSuccess { document ->
                    app.writeSettingsFile(uri, document) { error ->
                        say(
                            if (error == null) context.getString(R.string.export_done)
                            else context.getString(R.string.refused, error.message ?: ""),
                        )
                    }
                }.onFailure { say(context.getString(R.string.refused, it.message ?: "")) }
            }
        }
    }
    val pick = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            app.readSettingsFile(uri) { read ->
                read.onSuccess {
                    failure = ""
                    app.importing.value = it
                }.onFailure { failure = it.message ?: "" }
            }
        }
    }
    val preview = { chosen: List<String> ->
        val doc = file
        if (doc != null && chosen.isNotEmpty()) {
            app.accounts.import(doc.document, chosen, app.projectDir(), apply = false) { reply ->
                reply.onSuccess { report = it }.onFailure { failure = it.message ?: "" }
            }
        } else {
            report = null
        }
    }
    LaunchedEffect(file, groups) { if (report?.applied != true) preview(groups) }
    SubScreen(stringResource(R.string.settings_file_title), snackbar, back) {
        Note(stringResource(R.string.settings_file_note))
        Button(onClick = { export.launch(settingsFileName(LocalDate.now())) }, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.export_settings))
        }
        Note(stringResource(R.string.export_note))
        OutlinedButton(
            onClick = { pick.launch(arrayOf("application/json", "text/*", "application/octet-stream", "*/*")) },
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.import_settings)) }
        Note(stringResource(R.string.import_android_note))
        ErrorZone(failure)
        if (file != null) ImportPart(app, file, groups, report, busy, change = { groups = it }, run = {
            busy = true
            app.accounts.import(file.document, groups, app.projectDir(), apply = true) { reply ->
                busy = false
                reply.onSuccess { done ->
                    report = done
                    if (done.toEnter.isNotEmpty()) app.toEnter.value = (app.toEnter.value + done.toEnter).distinct()
                    say(importSummary(context, done))
                }.onFailure { failure = it.message ?: "" }
            }
        }, close = { app.importing.value = null })
        val secrets = app.toEnter.value
        if (secrets.isNotEmpty()) {
            HorizontalDivider()
            Text(
                stringResource(R.string.to_enter_title),
                style = MaterialTheme.typography.titleSmall,
                modifier = Modifier.semantics { heading() },
            )
            Note(stringResource(R.string.to_enter_note))
            for (secret in secrets) {
                val text = secretText(secret)
                Column(Modifier.fillMaxWidth()) {
                    Text(text)
                    if (secret.kind == "login" || secret.kind == "notifyToken") {
                        val label = stringResource(R.string.enter_of, text)
                        TextButton(onClick = { enter(secret) }) {
                            Text(stringResource(R.string.enter), Modifier.semantics { contentDescription = label })
                        }
                    } else {
                        Note(stringResource(R.string.enter_proxy_note))
                    }
                }
            }
            TextButton(onClick = { app.toEnter.value = emptyList() }) { Text(stringResource(R.string.to_enter_clear)) }
        }
    }
}

/** Phrase de fin d'un import : ajouts, remplacements, refus. */
private fun importSummary(context: android.content.Context, report: ImportReport): String {
    val added = report.items.count { it.action == "add" }
    val replaced = report.items.count { it.action == "replace" }
    val failed = report.items.count { it.action == "failed" }
    return if (failed > 0) context.getString(R.string.import_done_failed, added, replaced, failed)
    else context.getString(R.string.import_done, added, replaced)
}

/** Le fichier choisi : son origine, ses groupes à cocher, l'aperçu ou le résultat. */
@Composable
private fun ImportPart(
    app: AuroApp,
    file: AuroApp.ImportFile,
    groups: List<String>,
    report: ImportReport?,
    busy: Boolean,
    change: (List<String>) -> Unit,
    run: () -> Unit,
    close: () -> Unit,
) {
    val context = LocalContext.current
    val doc = file.document
    HorizontalDivider()
    Text(
        stringResource(R.string.import_file, file.name),
        style = MaterialTheme.typography.titleSmall,
        modifier = Modifier.semantics { heading() },
    )
    val origin = listOfNotNull(
        doc.optLong("exportedAt").takeIf { it > 0 }?.let { context.getString(R.string.import_exported_on, context.date(it)) },
        doc.optString("platform").takeIf { it.isNotEmpty() }?.let { context.getString(R.string.import_from, systemName(it)) },
        doc.optString("appVersion").takeIf { it.isNotEmpty() }?.let { context.getString(R.string.import_version, it) },
    ).joinToString(", ")
    if (origin.isNotEmpty()) Note(origin)
    val present = documentGroups(doc)
    if (present.isEmpty()) {
        Note(stringResource(R.string.import_nothing))
    } else {
        Text(stringResource(R.string.import_groups), style = MaterialTheme.typography.titleSmall)
        for (group in present) {
            val count = report?.items?.count { it.group == group && it.writes } ?: 0
            val label = stringResource(groupLabel(group)) + if (report != null && group in groups) " " + stringResource(R.string.import_changes, count) else ""
            CheckRow(label, group in groups, enabled = report?.applied != true) { on ->
                change(if (on) groups + group else groups - group)
            }
        }
    }
    if (report != null) {
        Text(
            stringResource(if (report.applied) R.string.import_changed else R.string.import_will_change),
            style = MaterialTheme.typography.titleSmall,
            modifier = Modifier.semantics { heading() },
        )
        val shown = report.items.filter { it.action != "same" }
        if (shown.isEmpty()) Note(stringResource(R.string.import_no_change))
        for (item in shown) ImportLine(item)
        val same = report.items.count { it.action == "same" }
        if (same > 0) Note(stringResource(R.string.import_same, same))
        if (!report.applied && report.toEnter.isNotEmpty()) {
            Text(stringResource(R.string.to_enter_title), style = MaterialTheme.typography.titleSmall)
            for (secret in report.toEnter) Text("• " + secretText(secret))
        }
        if (!report.applied) {
            Button(
                onClick = run,
                enabled = !busy && groups.isNotEmpty() && report.items.any { it.writes },
                modifier = Modifier.fillMaxWidth(),
            ) { Text(stringResource(R.string.import_run)) }
        }
    } else if (present.isNotEmpty() && groups.isEmpty()) {
        Note(stringResource(R.string.import_tick_group))
    }
    TextButton(onClick = close, modifier = Modifier.fillMaxWidth()) {
        Text(stringResource(if (report?.applied == true) R.string.close else R.string.import_forget))
    }
}

/** Libellés des champs de l'aperçu, comme la page (`IMPORT_FIELD_LABELS`) ; un autre garde son nom. */
private fun fieldLabel(field: String): Int? = when (field) {
    "url" -> R.string.field_url
    "mode" -> R.string.field_mode
    "exceptions" -> R.string.field_exceptions
    "username" -> R.string.field_username
    "kind" -> R.string.field_kind
    "enabled" -> R.string.field_enabled
    "pageUrl" -> R.string.field_page
    "destDir" -> R.string.field_folder
    "allowPlain" -> R.string.field_allow_plain
    "keyPath" -> R.string.field_key
    else -> null
}

/** Une ligne de l'aperçu : sorte, nom, action, valeurs, raison et avertissements. */
@Composable
internal fun ImportLine(item: ImportItem) {
    val notes = (listOfNotNull(item.reason) + item.warnings).map { code ->
        noteLabel(code)?.let { stringResource(it) } ?: code
    }
    // Une règle peut n'avoir pas de nom : « Règle (sans nom) », jamais « Règle «  » ».
    val head = if (item.name.isBlank()) {
        stringResource(R.string.import_line_unnamed, stringResource(itemKindLabel(item.kind)), stringResource(actionLabel(item.action)))
    } else {
        stringResource(R.string.import_line, stringResource(itemKindLabel(item.kind)), item.name, stringResource(actionLabel(item.action)))
    }
    val changes = if (item.action == "replace" && item.changes > 0) " " + stringResource(R.string.import_changes, item.changes) else ""
    Column(Modifier.fillMaxWidth().semantics(mergeDescendants = true) {}) {
        Text(head + changes, style = MaterialTheme.typography.bodyMedium)
        // Les valeurs, et pas seulement leur nombre (audit de la phase 10, Q4).
        for (d in item.details) {
            val none = stringResource(R.string.none)
            val label = fieldLabel(d.field)?.let { stringResource(it) } ?: d.field
            Text(
                if (d.replaced) stringResource(R.string.import_value_replaced, label, d.from ?: none, d.to ?: none)
                else stringResource(R.string.import_value_added, label, d.to ?: none),
                style = MaterialTheme.typography.bodySmall,
            )
        }
        val detail = (notes + listOfNotNull(item.detail)).joinToString(" ; ")
        if (detail.isNotEmpty()) {
            Text(
                detail,
                style = MaterialTheme.typography.bodySmall,
                color = if (item.action == "failed") MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

private fun systemName(platform: String): String = when (platform) {
    "windows" -> "Windows"
    "linux" -> "Linux"
    "macos" -> "macOS"
    "android" -> "Android"
    else -> platform
}
