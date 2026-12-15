package app.isctcompanion.features.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import app.isctcompanion.LocalModel
import app.isctcompanion.core.CredentialBackupState
import app.isctcompanion.core.SavedSecret
import app.isctcompanion.core.credentialPasswordLength
import app.isctcompanion.design.Card
import app.isctcompanion.design.HIDDEN_SECRET
import app.isctcompanion.design.RevealButton
import app.isctcompanion.design.SecretCopyButton
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.rememberSavedSecret
import app.isctcompanion.design.rememberSecretReveal
import app.isctcompanion.design.t
import kotlinx.coroutines.launch

/** 登录凭据: school logins in an encrypted Google Drive file, the desktop's
 * credential sync. Core decides what a password does and keeps it only when
 * that succeeded; this shows the state Core reads back. */
@Composable
internal fun BackupCredentials() {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val length = remember { credentialPasswordLength() }
    // Null while Drive is being checked, or when it could not be reached.
    var state by remember { mutableStateOf<CredentialBackupState?>(null) }
    // Password fields show only while setting up, changing or restoring.
    var editing by remember { mutableStateOf(false) }
    var current by remember { mutableStateOf("") }
    var password by remember { mutableStateOf("") }
    var confirmPassword by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    val saved = rememberSavedSecret(SavedSecret.BACKUP_PASSWORD)
    LaunchedEffect(Unit) { state = model.backup.credentialBackupState() }
    val restoring = state == CredentialBackupState.LOCKED
    val changing = editing && state == CredentialBackupState.ON
    val showFields = editing || restoring
    val count = password.codePointCount(0, password.length).toUInt()
    val matches = password == confirmPassword
    // A backup opens with whatever password made it, which earlier versions
    // allowed shorter; only a new password meets the length Core requires.
    val valid = if (restoring) count > 0u
        else count in length.min..length.max && confirmPassword.isNotEmpty() && matches &&
            (!changing || current.isNotEmpty())
    val range = arrayOf<Pair<String, Any>>("min" to length.min.toInt(), "max" to length.max.toInt())

    fun reset() {
        saved.hide()
        current = ""
        password = ""
        confirmPassword = ""
        editing = false
    }
    // Another device may have changed the password or deleted the copy, so the
    // state is read back after a failure too.
    fun run(done: String, work: suspend () -> Unit) {
        scope.launch {
            busy = true
            try {
                if (model.notices.attempt(work)) {
                    reset()
                    model.notices.show(t(done))
                }
                model.backup.credentialBackupState()?.let { next ->
                    if (next != state) reset()
                    state = next
                }
            } finally {
                busy = false
            }
        }
    }
    fun save() = if (changing) {
        run("settings.backup.passwordChanged") { model.backup.changeCredentialBackupPassword(current, password) }
    } else {
        run("settings.backup.loginCredentialsHaveBeenSynced") { model.backup.enableCredentialBackup(password) }
    }
    // Only this device's password is removed; the Drive file stays unlockable.
    fun turnOff() = run("settings.backup.loginCredentialSyncIsDisabled") { model.backup.disableCredentialBackup() }
    fun delete() = model.notices.confirm(
        t("settings.backup.deleteCredentialsConfirm"), t("common.delete"), destructive = true,
    ) {
        run("settings.backup.loginCredentialsAreDeleted") { model.backup.deleteCredentialBackup() }
    }

    val title = if (restoring) t("settings.backup.restoreLoginCredentials") else t("settings.backup.loginCredentialSync")
    val hint = when (state) {
        null -> t("settings.backup.checkingGoogleDrive")
        CredentialBackupState.LOCKED -> t("settings.backup.enterThePasswordSetOn")
        CredentialBackupState.ON -> if (editing) t("settings.backup.chooseANewPassword", *range) else t("settings.extensions.on")
        CredentialBackupState.OFF -> if (editing) t("settings.backup.chooseAPassword", *range) else t("settings.main.off")
    }

    SectionLabel(t("settings.backup.loginCredentials"))
    Card {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = Theme.rowX, vertical = Theme.rowY),
            verticalArrangement = Arrangement.spacedBy(Theme.space4),
        ) {
            Text(title, color = Theme.colors.ink)
            Text(hint, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)
            if (showFields) {
                val reveal = rememberSecretReveal()
                if (changing) {
                    OutlinedTextField(
                        current, { current = it },
                        singleLine = true,
                        enabled = !busy,
                        label = { Text(t("settings.backup.currentPassword")) },
                        visualTransformation = reveal.transformation,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Next),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                OutlinedTextField(
                    password, { password = it },
                    singleLine = true,
                    enabled = !busy,
                    label = {
                        Text(t(if (restoring) "settings.backup.encryptionPassword" else "settings.backup.newPassword"))
                    },
                    visualTransformation = reveal.transformation,
                    trailingIcon = { reveal.Toggle() },
                    keyboardOptions = KeyboardOptions(
                        keyboardType = KeyboardType.Password,
                        imeAction = if (restoring) ImeAction.Done else ImeAction.Next,
                    ),
                    modifier = Modifier.fillMaxWidth(),
                )
                if (!restoring) {
                    OutlinedTextField(
                        confirmPassword, { confirmPassword = it },
                        singleLine = true,
                        enabled = !busy,
                        label = { Text(t("settings.backup.confirmPassword")) },
                        isError = confirmPassword.isNotEmpty() && !matches,
                        supportingText = if (confirmPassword.isNotEmpty() && !matches) {
                            { Text(t("settings.backup.theTwoPasswordsDoNot")) }
                        } else null,
                        // They show or hide together, from the first field's switch.
                        visualTransformation = reveal.transformation,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                Text(
                    t("settings.backup.encryptedWithThisPasswordBefore"),
                    style = MaterialTheme.typography.bodySmall,
                    color = Theme.colors.muted,
                )
            }
            // What another device asks for before it opens the copy.
            if (state == CredentialBackupState.ON && !editing) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text(t("settings.backup.encryptionPassword"), color = Theme.colors.ink)
                        Text(saved.value ?: HIDDEN_SECRET, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted)
                    }
                    RevealButton(saved.value != null, enabled = !saved.busy, onClick = saved::toggle)
                    SecretCopyButton(saved.copied, enabled = !saved.busy, onClick = saved::copy)
                }
            }
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(Theme.space4, Alignment.End),
                modifier = Modifier.fillMaxWidth(),
            ) {
                @Composable
                fun DeleteButton() = TextButton(
                    onClick = ::delete,
                    enabled = !busy,
                    colors = ButtonDefaults.textButtonColors(contentColor = Theme.colors.danger),
                ) { Text(t("common.delete")) }
                when {
                    showFields -> {
                        // A forgotten password is a reason to delete.
                        if (restoring) DeleteButton()
                        else TextButton(onClick = ::reset, enabled = !busy) { Text(t("common.cancel")) }
                        Button(onClick = { save() }, enabled = !busy && valid) {
                            Text(
                                t(
                                    when {
                                        restoring -> "common.restore"
                                        changing -> "common.save"
                                        else -> "settings.backup.turnOn"
                                    },
                                ),
                            )
                        }
                    }
                    state == CredentialBackupState.ON -> {
                        TextButton(onClick = { editing = true }, enabled = !busy) { Text(t("settings.backup.changePassword")) }
                        TextButton(onClick = { turnOff() }, enabled = !busy) { Text(t("settings.backup.turnOff")) }
                        DeleteButton()
                    }
                    state == CredentialBackupState.OFF -> {
                        TextButton(onClick = { editing = true }, enabled = !busy) { Text(t("settings.backup.setUp")) }
                    }
                }
            }
        }
    }
}
