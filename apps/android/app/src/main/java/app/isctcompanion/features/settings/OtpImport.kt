package app.isctcompanion.features.settings

import app.isctcompanion.core.resultOf
import app.isctcompanion.design.errorText
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.ContentPaste
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.Key
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import app.isctcompanion.LocalModel
import app.isctcompanion.core.OtpImportAccount
import app.isctcompanion.core.SdkException
import app.isctcompanion.core.SavedSecret
import app.isctcompanion.core.ErrorCode
import app.isctcompanion.core.sdkCode
import app.isctcompanion.core.importOtp
import app.isctcompanion.design.Theme
import app.isctcompanion.design.rememberSavedSecret
import app.isctcompanion.design.rememberSecretReveal
import app.isctcompanion.design.t
import com.google.android.gms.common.moduleinstall.ModuleInstall
import com.google.android.gms.common.moduleinstall.ModuleInstallRequest
import com.google.mlkit.vision.barcode.BarcodeScannerOptions
import com.google.mlkit.vision.barcode.BarcodeScanning
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import com.google.mlkit.vision.common.InputImage
import kotlin.coroutines.resume
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.LocalMinimumInteractiveComponentSize
import app.isctcompanion.design.RowOrStack
import androidx.compose.ui.semantics.Role
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import app.isctcompanion.design.ActionButton
import app.isctcompanion.design.ButtonLevel

/** The app sets the sign-in code up at school, or takes a setup that exists. */
private enum class OtpBranch { Enroll, Import }

/** Where an existing setup comes from: an authenticator's export QR, or a
 * pasted secret. */
private enum class OtpSource { Authenticator, Pasted }

/** The OTP setup, as the desktop's chooser: once saved, one line that says
 * codes fill themselves in; otherwise a choice between an authenticator's
 * export QR (Google's code scanner, or a screenshot on this phone) and a
 * pasted setup. Enrollment itself belongs to Core; this field offers
 * the authorized setup entry or imports an existing authenticator. */
@Composable
fun OtpImportField(
    saved: Boolean,
    verifiedAccount: Boolean,
    canShowCode: Boolean,
    setup: String,
    openSetup: () -> Unit,
    onSetup: (String) -> Unit,
) {
    val context = LocalContext.current
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    var changing by remember { mutableStateOf(false) }
    var branch by remember { mutableStateOf(OtpBranch.Enroll) }
    var source by remember { mutableStateOf(OtpSource.Authenticator) }
    // The link is the second factor itself, so it is copied like a password.
    val savedSetup = rememberSavedSecret(SavedSecret.OTP_LINK)
    var choices by remember { mutableStateOf<List<OtpImportAccount>>(emptyList()) }
    // What was read: the account's name, or "" for a bare secret.
    var label by remember { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var editing by remember { mutableStateOf(false) }

    // A good read from a scan, a photo or a paste folds the chooser into one
    // line. A typed entry read as the field loses focus stays open: that is
    // often the tap on Save and Connect, which must not move under the finger.
    fun choose(account: OtpImportAccount, fold: Boolean = true) {
        onSetup(account.setup)
        choices = emptyList()
        label = name(account)
        // What was read shows in the paste field when Change opens it again.
        branch = OtpBranch.Import
        source = OtpSource.Pasted
        changing = !fold
    }

    // `pasted` text is a setup link or secret, not a QR code, so a payload
    // Core cannot read is worded for what the person gave.
    fun read(payload: String, pasted: Boolean = false, fold: Boolean = true) {
        error = null
        try {
            val accounts = importOtp(payload)
            if (accounts.size == 1) choose(accounts.first(), fold) else choices = accounts
        } catch (failure: SdkException) {
            error = if (pasted && failure.sdkCode == ErrorCode.OTP_IMPORT_INVALID) {
                t("settings.credentialImport.notASetupLinkOrSecret")
            } else {
                errorText(failure)
            }
        }
    }

    val photo = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        scope.launch {
            val payload = qrPayload(context, uri)
            if (payload == null) error = t("settings.credentialImport.noQRCodeFoundChoose") else read(payload)
        }
    }

    if (saved && !changing && setup.isEmpty()) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            Icon(Icons.Rounded.CheckCircle, null, tint = Theme.colors.ok, modifier = Modifier.size(20.dp))
            Text(t(if (verifiedAccount) "settings.credentialImport.codesAreFilledInFor" else "otpEnrollment.savedOnDevice"), color = Theme.colors.ink, modifier = Modifier.weight(1f))
            TextButton(onClick = { changing = true }) { Text(t("settings.credentialImport.change")) }
        }
        if (canShowCode) SchoolOtpCodeRow()
        // A QR on this screen cannot be scanned by this phone, so the
        // `otpauth://` link goes straight to the installed authenticator.
        if (verifiedAccount && canShowCode) {
            ChipRow {
                SourceChip(t("settings.credentialImport.addToAuthenticator"), Icons.Rounded.Key) {
                    scope.launch {
                        error = null
                        resultOf { model.accounts.readSecret(SavedSecret.OTP_LINK) }
                            .onSuccess { link ->
                                try {
                                    context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(link)))
                                } catch (missing: ActivityNotFoundException) {
                                    error = t("settings.credentialImport.noAuthenticatorAppOnThis")
                                }
                            }
                            // Closing the system's prompt is the person's own answer.
                            .onFailure { if (it.sdkCode != ErrorCode.CANCELLED) error = errorText(it) }
                    }
                }
                SourceChip(
                    t(if (savedSetup.copied) "settings.credentialImport.copied" else "settings.credentialImport.copySetup"),
                    Icons.Rounded.ContentCopy, enabled = !savedSetup.busy, onClick = savedSetup::copy,
                )
            }
        }
        Hint(t(if (verifiedAccount) "settings.credentialImport.ifYouResetOTPAt" else "otpEnrollment.connectBeforeExport"))
        error?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.danger) }
        return
    }
    val read = label?.takeIf { setup.isNotEmpty() }
        ?.let { t("settings.credentialImport.readAccountReadyOnceConnected", "account" to it.ifEmpty { t("settings.credentialImport.otpSecret") }) }
    if (read != null && !changing) {
        // A good read folds the chooser into one line, like a saved setup;
        // Change opens it again to fix a wrong image or link.
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            Icon(Icons.Rounded.CheckCircle, null, tint = Theme.colors.ok, modifier = Modifier.size(20.dp))
            Text(read, color = Theme.colors.ok, modifier = Modifier.weight(1f))
            TextButton(onClick = { changing = true }) { Text(t("settings.credentialImport.change")) }
        }
        return
    }
    Column(verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        OtpBranchCard(branch == OtpBranch.Enroll, t("otpEnrollment.help"), t("otpEnrollment.helpHint"), { branch = OtpBranch.Enroll }) {
            ActionButton(t("otpEnrollment.start"), {
                model.notices.confirm(t("otpEnrollment.help"), t("otpEnrollment.start"),
                    t("otpEnrollment.confirm"), destructive = true, run = openSetup)
            }, level = ButtonLevel.Secondary)
        }
        OtpBranchCard(branch == OtpBranch.Import, t("otpEnrollment.import"), t("otpEnrollment.importHint"), { branch = OtpBranch.Import }) {
            // Side by side while both labels fit whole, else one per line as
            // wide as the card: a segmented row halves the width and wraps
            // the longer label into a taller segment than its neighbour.
            RowOrStack(Modifier.selectableGroup()) {
                listOf(OtpSource.Authenticator to t("settings.credentialImport.sourceAuthenticator"), OtpSource.Pasted to t("settings.credentialImport.sourceTitechApp")).forEach { (value, title) ->
                    val selected = source == value
                    // The card is accent-soft once chosen, which is also
                    // Material's selected-chip fill, and a selected chip
                    // drops its border: fill the chosen one with the accent
                    // and keep a border of the same width on both. Each fills
                    // its whole touch target, so the two read as one group,
                    // taller than the scan and photo chips that follow them.
                    // A radio circle, as on the two ways in above, says that
                    // exactly one of the two applies.
                    FilterChip(
                        selected = selected, onClick = { source = value },
                        modifier = Modifier.height(LocalMinimumInteractiveComponentSize.current),
                        shape = RoundedCornerShape(Theme.radiusControl),
                        label = { Text(title) },
                        leadingIcon = {
                            RadioButton(
                                selected, onClick = null, modifier = Modifier.size(20.dp),
                                colors = RadioButtonDefaults.colors(selectedColor = Theme.colors.accentInk, unselectedColor = Theme.colors.muted),
                            )
                        },
                        colors = FilterChipDefaults.filterChipColors(
                            labelColor = Theme.colors.ink,
                            selectedContainerColor = Theme.colors.accent,
                            selectedLabelColor = Theme.colors.accentInk,
                        ),
                        border = FilterChipDefaults.filterChipBorder(
                            enabled = true, selected = selected,
                            borderColor = Theme.colors.line, selectedBorderColor = Theme.colors.accent,
                        ),
                    )
                }
            }
            if (source == OtpSource.Authenticator) {
                ChipRow {
                    SourceChip(t("settings.credentialImport.scanQR"), Icons.Rounded.QrCodeScanner) {
                        scope.launch {
                            when (val result = scanQr(context)) {
                                null -> Unit
                                else -> result.fold(::read) { error = t("settings.credentialImport.couldNotOpenTheScanner") }
                            }
                        }
                    }
                    SourceChip(t("settings.credentialImport.fromPhoto"), Icons.Rounded.Image) {
                        photo.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                    }
                }
                SourceHint(t("settings.credentialImport.exportFromGoogleAuthenticator"), OtpGuide.Google)
            } else {
                val reveal = rememberSecretReveal()
                fun readTyped() {
                    if (setup.isNotBlank() && label == null && error == null) read(setup, pasted = true, fold = false)
                }
                OutlinedTextField(
                    setup, { onSetup(it); label = null; error = null }, singleLine = true,
                    label = { Text(t("settings.credentialImport.otpauthOrSecretKey")) },
                    // Masked like a password, but not typed as one: Autofill must not offer
                    // the school login here.
                    visualTransformation = reveal.transformation,
                    trailingIcon = { reveal.Toggle() },
                    keyboardOptions = KeyboardOptions(
                        capitalization = KeyboardCapitalization.None, autoCorrectEnabled = false, keyboardType = KeyboardType.Ascii,
                        imeAction = ImeAction.Done,
                    ),
                    // A finished entry is read at once, like a paste; saving is only
                    // for whether the school accepts it.
                    keyboardActions = KeyboardActions(onDone = {
                        defaultKeyboardAction(ImeAction.Done)
                        readTyped()
                    }),
                    modifier = Modifier.fillMaxWidth().onFocusChanged { focus ->
                        if (editing && !focus.isFocused) readTyped()
                        editing = focus.isFocused
                    },
                )
                SourceChip(t("settings.credentialImport.paste"), Icons.Rounded.ContentPaste) {
                    clipboardText(context)?.let { read(it, pasted = true) } ?: run { error = t("settings.credentialImport.theClipboardIsEmpty") }
                }
                SourceHint(t("settings.credentialImport.pasteFromTitechApp"), OtpGuide.TitechApp)
            }
        }
    }
    read?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.ok) }
    error?.let { Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.danger) }
    // Opened with Change: fold back to the setup just read, or drop a wrong
    // entry and keep the saved one.
    if (changing && read != null) {
        TextButton(onClick = { changing = false }) { Text(t("settings.credentialImport.collapse")) }
    }
    if (saved) {
        TextButton(onClick = {
            onSetup("")
            label = null
            error = null
            changing = false
        }) { Text(t("settings.credentialImport.keepTheSavedSetup")) }
    }
    if (choices.isNotEmpty()) {
        AlertDialog(
            onDismissRequest = { choices = emptyList() },
            title = { Text(t("settings.credentialImport.whichAccountShouldBeUsed")) },
            text = {
                Column {
                    for (account in choices) {
                        Text(
                            name(account),
                            modifier = Modifier.fillMaxWidth().clickable { choose(account) }.padding(vertical = Theme.space6),
                        )
                    }
                }
            },
            confirmButton = {},
            dismissButton = { TextButton(onClick = { choices = emptyList() }) { Text(t("common.cancel")) } },
        )
    }
}

/** One of the two ways in, as a radio card: the title and what the way
 * does; only the chosen one shows its controls. */
@Composable
private fun OtpBranchCard(selected: Boolean, title: String, hint: String, select: () -> Unit, content: @Composable ColumnScope.() -> Unit) {
    val colors = Theme.colors
    Column(
        Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(Theme.radiusColumn))
            .background(if (selected) colors.accentSoft else colors.surface),
    ) {
        Row(
            verticalAlignment = Alignment.Top,
            horizontalArrangement = Arrangement.spacedBy(Theme.space2),
            modifier = Modifier
                .fillMaxWidth()
                .selectable(selected, role = Role.RadioButton, onClick = select)
                .padding(end = Theme.space7, top = Theme.space1, bottom = Theme.space6),
        ) {
            RadioButton(selected, onClick = null, modifier = Modifier.padding(Theme.space6).size(20.dp))
            Column(Modifier.weight(1f).padding(top = Theme.space6), verticalArrangement = Arrangement.spacedBy(Theme.space1)) {
                Text(title, color = colors.ink, fontWeight = FontWeight.SemiBold)
                Text(hint, style = MaterialTheme.typography.bodyMedium, color = colors.muted)
            }
        }
        if (selected) {
            Column(
                verticalArrangement = Arrangement.spacedBy(Theme.space4),
                modifier = Modifier.fillMaxWidth().padding(start = 48.dp, end = Theme.space7, bottom = Theme.space7),
                content = content,
            )
        }
    }
}

/** One short line on what to bring from the source, beside the button
 * that shows the steps with pictures; the guide's last step says what not to
 * share and what to delete. */
@Composable
private fun SourceHint(text: String, guide: OtpGuide) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
        Box(Modifier.weight(1f)) { Hint(text) }
        OtpGuideButton(guide)
    }
}

@Composable
private fun Hint(text: String) = Text(text, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)

private fun name(account: OtpImportAccount) =
    listOf(account.issuer, account.label).filter { it.isNotEmpty() }.joinToString(" · ")

/** Google's code scanner: its own camera UI from Play services, no camera
 * permission here. `null` when the person backs out. */
private suspend fun scanQr(context: Context): Result<String>? = suspendCancellableCoroutine { done ->
    val options = GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
    val scanner = GmsBarcodeScanning.getClient(context, options)
    // The scanner module downloads on first use; ask for it up front.
    ModuleInstall.getClient(context).installModules(ModuleInstallRequest.newBuilder().addApi(scanner).build())
    scanner.startScan()
        .addOnSuccessListener { code -> done.resume(code.rawValue?.let { Result.success(it) }) }
        .addOnCanceledListener { done.resume(null) }
        .addOnFailureListener { done.resume(Result.failure(it)) }
}

/** The first QR code ML Kit finds in a picked image. */
private suspend fun qrPayload(context: Context, uri: Uri): String? = suspendCancellableCoroutine { done ->
    val image = runCatching { InputImage.fromFilePath(context, uri) }.getOrNull()
    if (image == null) {
        done.resume(null)
        return@suspendCancellableCoroutine
    }
    val scanner = BarcodeScanning.getClient(BarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build())
    scanner.process(image)
        .addOnSuccessListener { codes -> done.resume(codes.firstNotNullOfOrNull { it.rawValue }) }
        .addOnFailureListener { done.resume(null) }
}
