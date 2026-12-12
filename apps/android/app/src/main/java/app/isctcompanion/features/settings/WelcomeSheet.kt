package app.isctcompanion.features.settings

import app.isctcompanion.core.Preference
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import app.isctcompanion.LocalModel
import app.isctcompanion.design.Card
import app.isctcompanion.design.Guide
import app.isctcompanion.design.SectionLabel
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import kotlinx.coroutines.launch

/** The first open: the two language choices people did not know were
 * separate, what another device already has, then the way on to the school
 * account. Shown once per device;
 * closing it in any way lets the tips in. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun WelcomeSheet(onClosed: () -> Unit, openSync: () -> Unit, connect: () -> Unit) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val preferences = model.preferences
    fun set(change: Preference) = scope.launch { model.setPreference(change) }
    fun close(then: () -> Unit = {}) {
        scope.launch { state.hide() }.invokeOnCompletion {
            Guide.closeWelcome()
            onClosed()
            then()
        }
    }
    ModalBottomSheet(onDismissRequest = { Guide.closeWelcome(); onClosed() }, sheetState = state, containerColor = Theme.colors.bg) {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = Theme.space8).padding(bottom = Theme.space10),
            verticalArrangement = Arrangement.spacedBy(Theme.space4),
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    t("common.welcomeToIsctCompanion"), style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.Bold,
                    color = Theme.colors.ink, modifier = Modifier.weight(1f),
                )
                TextButton(onClick = { close() }) { Text(t(if (model.needsAccount) "common.later" else "common.done")) }
            }
            Text(t("common.welcomeIntro"), style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted)
            SectionLabel(t("common.appLanguage"))
            Choices(
                listOf("en" to "English", "ja" to "日本語", "zh" to "中文"),
                preferences?.locale ?: "en",
            ) { set(Preference.Locale(it)) }
            SectionLabel(t("common.courseAndSyllabusLanguage"))
            Choices(
                listOf("auto" to t("common.automatic"), "en" to "English", "ja" to "日本語"),
                preferences?.contentLanguage ?: "auto",
            ) { set(Preference.ContentLanguage(it)) }
            if (model.needsAccount) {
                Card(Modifier.padding(top = Theme.space4)) {
                    NavRow(t("syncPrompt.used"), t("syncPrompt.bringOver")) { close(openSync) }
                }
                Button(onClick = { close(connect) }, modifier = Modifier.fillMaxWidth().padding(top = Theme.space8)) {
                    Text(t("common.connectSchoolAccounts"), fontWeight = FontWeight.SemiBold)
                }
            }
        }
    }
}
