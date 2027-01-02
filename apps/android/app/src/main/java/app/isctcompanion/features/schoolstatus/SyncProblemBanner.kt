package app.isctcompanion.features.schoolstatus

import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.size
import app.isctcompanion.design.signInReasonText
import app.isctcompanion.design.retryWaitText
import app.isctcompanion.design.Theme
import app.isctcompanion.design.t
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.font.FontWeight
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import androidx.compose.foundation.clickable
import androidx.compose.material3.OutlinedButton
import androidx.compose.runtime.rememberCoroutineScope
import kotlinx.coroutines.launch
import app.isctcompanion.core.SignInRecovery
import app.isctcompanion.features.settings.SchoolPageRecovery

/** "Needs you" (Sync feedback level 3): a failed read with Retry, or an
 * account to sign in to again. */
@Composable
fun SyncProblemBanner(problem: SyncProblem) {
    val model = LocalModel.current
    val navigator = LocalNavigator.current
    var expanded by remember { mutableStateOf(false) }
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(Theme.radiusSurface))
            .background(Theme.colors.dangerSoft)
            .clickable(enabled = problem.explains, onClickLabel = t("syncStatus.showExplanation")) { expanded = !expanded }
            .padding(start = Theme.rowX, end = Theme.space2),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
            Icon(Icons.Rounded.ErrorOutline, null, tint = Theme.colors.danger, modifier = Modifier.size(20.dp))
            Text(problem.text, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.ink, modifier = Modifier.weight(1f).padding(vertical = Theme.space4))
            val profile = problem.signIn
            val retry = problem.retry
            if (profile != null) {
                TextButton(onClick = { navigator.openSettings(profile) }) { Text(t("syncStatus.signIn"), fontWeight = FontWeight.SemiBold) }
            } else if (retry != null) {
                TextButton(onClick = { model.sync.retry(retry) }) { Text(t("common.retry"), fontWeight = FontWeight.SemiBold) }
            }
        }
        if (expanded) SyncExplanationPanel(problem)
    }
}

/** The reason's explanation (Core's words) and, for an account, the button it
 * names; a failure's Retry is on the banner already. */
@Composable
private fun SyncExplanationPanel(problem: SyncProblem) {
    val model = LocalModel.current
    val scope = rememberCoroutineScope()
    val presentation = problem.presentation
    val profile = problem.signIn
    Column(Modifier.padding(end = Theme.space5, bottom = Theme.space5), verticalArrangement = Arrangement.spacedBy(Theme.space4)) {
        if (presentation != null && profile != null) {
            signInReasonText(presentation)?.let {
                Text(it, style = MaterialTheme.typography.bodySmall, color = Theme.colors.ink)
            }
            Row(horizontalArrangement = Arrangement.spacedBy(Theme.space4)) {
                SchoolPageRecovery(profile, presentation)
                if (SignInRecovery.RETRY in presentation.recovery) {
                    val wait = retryWaitText(presentation)
                    OutlinedButton(onClick = { scope.launch { model.notices.attempt { model.accounts.retry(profile) } } }, enabled = wait == null) {
                        Text(wait ?: t("common.retry"))
                    }
                }
            }
        } else problem.explanation?.let { explanation ->
            Text(t(explanation), style = MaterialTheme.typography.bodySmall, color = Theme.colors.ink)
        }
    }
}
