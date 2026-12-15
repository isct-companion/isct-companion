package app.isctcompanion.features.settings

import app.isctcompanion.core.schoolOtpCode
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameMillis
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import app.isctcompanion.LocalModel
import app.isctcompanion.core.SchoolOtpCode
import app.isctcompanion.design.SecretCopyButton
import app.isctcompanion.design.Theme
import app.isctcompanion.design.copySecret
import app.isctcompanion.design.t
import app.isctcompanion.design.tabular
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.isActive

/** The current code in the settings form, always in view: the digits and the
 * button both copy it, and the ring counts down to the next one. */
@Composable
internal fun SchoolOtpCodeRow() {
    val model = LocalModel.current
    val context = LocalContext.current
    var resumed by remember { mutableStateOf(false) }
    var current by remember { mutableStateOf<SchoolOtpCode?>(null) }
    var seconds by remember { mutableStateOf(0L) }
    var copied by remember { mutableStateOf(false) }
    var unavailable by remember { mutableStateOf(false) }

    LifecycleResumeEffect(Unit) {
        resumed = true
        onPauseOrDispose {
            resumed = false
            current = null
        }
    }
    LaunchedEffect(resumed) {
        if (!resumed) return@LaunchedEffect
        unavailable = false
        while (isActive) {
            if ((current?.remainingMillis() ?: 0) <= 0) {
                current = null
                copied = false
                val next = try {
                    model.schoolOtpCode()
                } catch (_: Exception) {
                    null
                }
                currentCoroutineContext().ensureActive()
                if (next == null) {
                    unavailable = true
                    return@LaunchedEffect
                }
                current = next
            }
            seconds = ((current?.remainingMillis() ?: 0) + 999) / 1000
            delay(1000 - System.currentTimeMillis() % 1000)
        }
    }

    if (unavailable) {
        Text(t("settings.otp.codeUnavailable"), color = Theme.colors.muted)
        return
    }
    val visible = current?.takeIf { resumed && seconds > 0 }
    fun copy() {
        val code = visible ?: return
        val remaining = code.remainingMillis()
        if (remaining > 0) copied = copySecret(context, code.otp, remaining)
    }
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(Theme.space6),
        modifier = Modifier.fillMaxWidth(),
    ) {
        OtpDigits(
            visible?.otp ?: "······",
            // The code is the copy target too, as in an authenticator.
            Modifier
                .clip(RoundedCornerShape(Theme.radiusControl))
                .clickable(enabled = visible != null, onClickLabel = t("settings.otp.copyCode"), onClick = ::copy),
        )
        if (visible != null) OtpCountdown(visible, seconds)
        Spacer(Modifier.weight(1f))
        SecretCopyButton(copied, enabled = visible != null, onClick = ::copy)
    }
}

/** Grouped as authenticators show it: 123 456. */
@Composable
private fun OtpDigits(otp: String, modifier: Modifier = Modifier) {
    val half = otp.length / 2
    Text(
        otp.substring(0, half) + "\u2009" + otp.substring(half),
        style = MaterialTheme.typography.headlineSmall.tabular(),
        fontWeight = FontWeight.SemiBold,
        letterSpacing = 2.sp,
        color = Theme.colors.ink,
        maxLines = 1,
        modifier = modifier,
    )
}

/** What is left of the time step: a ring that empties smoothly, the seconds
 * inside it, both in the danger colour for the last five seconds. */
@Composable
private fun OtpCountdown(code: SchoolOtpCode, seconds: Long) {
    val colors = Theme.colors
    val ending = seconds <= 5
    val now by produceState(System.currentTimeMillis(), code) {
        while (true) withFrameMillis { value = System.currentTimeMillis() }
    }
    val left = ((code.expiresAt.toLong() * 1000 - now).toFloat() / (code.period.toLong() * 1000)).coerceIn(0f, 1f)
    val label = t("settings.otp.expiresIn", "seconds" to seconds)
    Box(
        contentAlignment = Alignment.Center,
        modifier = Modifier.size(32.dp).semantics(mergeDescendants = true) { contentDescription = label },
    ) {
        CircularProgressIndicator(
            progress = { left },
            modifier = Modifier.fillMaxSize(),
            color = if (ending) colors.danger else colors.accent,
            trackColor = colors.line,
            strokeWidth = 3.dp,
            strokeCap = StrokeCap.Round,
            gapSize = 0.dp,
        )
        Text(
            seconds.toString(),
            style = MaterialTheme.typography.labelSmall.tabular(),
            fontWeight = FontWeight.SemiBold,
            color = if (ending) colors.danger else colors.muted,
        )
    }
}

private fun SchoolOtpCode.remainingMillis() = expiresAt.toLong() * 1000 - System.currentTimeMillis()
