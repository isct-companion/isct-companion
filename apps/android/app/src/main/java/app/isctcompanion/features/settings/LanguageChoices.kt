package app.isctcompanion.features.settings

import androidx.compose.runtime.Composable
import app.isctcompanion.LocalModel
import app.isctcompanion.core.Preference
import app.isctcompanion.design.Choices
import app.isctcompanion.design.t

// Each language in its own script, whatever the app's language is.
private val english = "en" to "English"
private val japanese = "ja" to "日本語"
private val chinese = "zh" to "中文"

/** The app's own language, for the welcome sheet and Settings (iOS's
 * `AppLanguagePicker`). */
@Composable
internal fun AppLanguageChoices(set: (Preference) -> Unit) {
    Choices(listOf(english, japanese, chinese), LocalModel.current.preferences?.locale ?: "en") { set(Preference.Locale(it)) }
}

/** The language of course names and syllabuses; the school writes only
 * English and Japanese (iOS's `CourseLanguagePicker`). */
@Composable
internal fun CourseLanguageChoices(set: (Preference) -> Unit) {
    Choices(
        listOf("auto" to t("common.automatic"), english, japanese),
        LocalModel.current.preferences?.contentLanguage ?: "auto",
    ) { set(Preference.ContentLanguage(it)) }
}
