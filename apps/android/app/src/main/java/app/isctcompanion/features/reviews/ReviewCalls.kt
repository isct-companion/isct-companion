package app.isctcompanion.features.reviews

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import app.isctcompanion.LocalModel
import app.isctcompanion.LocalNavigator
import app.isctcompanion.core.AppModel
import app.isctcompanion.core.ErrorCode
import app.isctcompanion.core.IdentityAction
import app.isctcompanion.core.IdentityAnswer
import app.isctcompanion.core.IdentityStatus
import app.isctcompanion.core.ReportReason
import app.isctcompanion.core.ReviewAction
import app.isctcompanion.core.ReviewAnswer
import app.isctcompanion.core.ReviewSource
import app.isctcompanion.core.TeacherGroup
import app.isctcompanion.core.courseReviews
import app.isctcompanion.core.identity
import app.isctcompanion.core.sdkCode
import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.Theme
import app.isctcompanion.design.lookup
import app.isctcompanion.design.t
import app.isctcompanion.features.pastexams.wire
import kotlinx.coroutines.CancellationException

/** One review page's calls into Core; a failure shows on the page. */
@Stable
internal class ReviewCalls(private val model: AppModel) {
    private var running by mutableIntStateOf(0)
    val busy: Boolean get() = running > 0
    var error by mutableStateOf<String?>(null)

    suspend fun call(action: ReviewAction): ReviewAnswer? {
        running++
        error = null
        return try {
            model.courseReviews(action)
        } catch (e: CancellationException) {
            throw e
        } catch (e: Exception) {
            // Closing the owner check (My reviews) is the person's own answer.
            if (e.sdkCode != ErrorCode.CANCELLED) error = AppModel.describe(e)
            null
        } finally {
            running--
        }
    }

    /** Where this device's identity stands; null when Core could not say. */
    suspend fun identityStatus(): IdentityStatus? = try {
        (model.identity(IdentityAction.Status) as? IdentityAnswer.Status)?.status
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        null
    }
}

@Composable
internal fun rememberReviewCalls(): ReviewCalls {
    val model = LocalModel.current
    return remember(model) { ReviewCalls(model) }
}

/** A review page: a [TabPage] whose failure banner leads its content and
 * stays until dismissed. */
@Composable
internal fun ReviewPage(
    calls: ReviewCalls,
    title: String,
    navigationIcon: @Composable () -> Unit = {},
    actions: @Composable RowScope.() -> Unit = {},
    onRefresh: (suspend () -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    TabPage(title, navigationIcon, actions, onRefresh) {
        Column(Modifier.fillMaxSize()) {
            calls.error?.let {
                NoticeBanner(Theme.colors.dangerSoft, Modifier.padding(horizontal = Theme.gutter, vertical = Theme.space2)) {
                    Text(it, color = Theme.colors.danger)
                    TextButton(onClick = { calls.error = null }) { Text(t("common.close")) }
                }
            }
            Box(Modifier.weight(1f)) { content() }
        }
    }
}

/** Reading texts and writing need an identity: this says so and leads to
 * Settings → Anonymous identity. */
@Composable
internal fun NeedIdentity() {
    val navigator = LocalNavigator.current
    NoticeBanner(Theme.colors.accentSoft) {
        Text(t("courseReviews.needIdentity"), color = Theme.colors.ink)
        TextButton(onClick = { navigator.openIdentity() }) { Text(t("courseReviews.setUpIdentity")) }
    }
}

/** A muted line under what it explains. */
@Composable
internal fun Note(text: String) =
    Text(text, style = MaterialTheme.typography.bodySmall, color = Theme.colors.muted)

/** How every review page names Core's values, from the shared catalogs. */
internal object ReviewLabels {
    /** `grade.no-exam` → `courseReviews.tag.grade.no-exam`; an id this build
     * has no words for reads as itself. */
    fun tag(id: String): String = lookup("courseReviews.tag.$id") ?: id

    fun row(id: String): String = lookup("courseReviews.row.$id") ?: id

    /** A returned text's or a warning's reason code. */
    fun reason(code: String): String = lookup("courseReviews.reason.$code") ?: code

    fun reason(reason: ReportReason): String = reason(reason.name.lowercase().replace('_', '-'))

    fun group(group: TeacherGroup): String = t("courseReviews.group.${group.wire}")

    fun source(source: ReviewSource): String = t("courseReviews.source.${source.wire}")

    /** "2022–2025", one year alone, or nothing without years. */
    fun years(first: UShort?, last: UShort?): String? = when {
        first == null && last == null -> null
        first == null || last == null || first == last -> (first ?: last).toString()
        else -> t("courseReviews.years", "first" to first, "last" to last)
    }
}
