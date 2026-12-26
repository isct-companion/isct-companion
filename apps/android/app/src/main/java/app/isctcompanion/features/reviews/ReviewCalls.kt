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
import app.isctcompanion.core.DraftCheck
import app.isctcompanion.core.ErrorCode
import app.isctcompanion.core.ReportReason
import app.isctcompanion.core.ReviewAction
import app.isctcompanion.core.ReviewAnswer
import app.isctcompanion.core.ReviewDraft
import app.isctcompanion.core.ReviewSource
import app.isctcompanion.core.YearCount
import app.isctcompanion.core.courseReviews
import app.isctcompanion.core.sdkCode
import app.isctcompanion.design.NoticeBanner
import app.isctcompanion.design.TabPage
import app.isctcompanion.design.Theme
import app.isctcompanion.design.lookup
import app.isctcompanion.design.t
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
            ask(action)
        } finally {
            running--
        }
    }

    /** The form after a change. It neither locks the page nor takes a failed
     * submit's banner away. */
    suspend fun check(draft: ReviewDraft): DraftCheck? =
        (ask(ReviewAction.Check(draft)) as? ReviewAnswer.Check)?.check

    private suspend fun ask(action: ReviewAction): ReviewAnswer? = try {
        model.courseReviews(action)
    } catch (e: CancellationException) {
        throw e
    } catch (e: Exception) {
        // Closing the owner check (My reviews) is the person's own answer.
        if (e.sdkCode != ErrorCode.CANCELLED) error = AppModel.describe(e)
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

/** Reading and writing reviews need an identity: this says so and leads to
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

    /** Teachers who taught together, or that the author named none. */
    fun teachers(names: List<String>): String =
        names.joinToString("・").ifEmpty { t("courseReviews.noTeacher") }

    /** People of each year, in Core's order; empty when Core counted none. */
    fun years(counts: List<YearCount>): String = counts.joinToString(" · ") { people ->
        when (val year = people.year) {
            null -> t("courseReviews.noYearCount", "count" to people.count)
            else -> t(
                when (people.source) {
                    ReviewSource.APP -> "courseReviews.yearCount"
                    ReviewSource.PAST -> "courseReviews.yearCountPast"
                },
                "year" to year, "count" to people.count,
            )
        }
    }
}
