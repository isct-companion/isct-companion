package app.isctcompanion.features.settings

import androidx.compose.runtime.Composable
import app.isctcompanion.LocalModel
import app.isctcompanion.design.Choices
import app.isctcompanion.design.t

// Each language in its own script, whatever the app's language is.
private val english = "en" to "English"
private val japanese = "ja" to "日本語"
private val chinese = "zh" to "中文"

private val appLanguages = listOf(english, japanese, chinese)

internal fun appLanguageName(locale: String?): String? = appLanguages.firstOrNull { it.first == locale }?.second

/** The app's own language, for the welcome sheet and Settings (iOS's
 * `AppLanguagePicker`). */
@Composable
internal fun AppLanguageChoices() {
    val model = LocalModel.current
    Choices(appLanguages, model.records.preferences?.locale ?: "en") { model.settings.setLocale(it) }
}

/** The language of course names and syllabuses; the school writes only
 * English and Japanese (iOS's `CourseLanguagePicker`). */
@Composable
internal fun CourseLanguageChoices() {
    val model = LocalModel.current
    Choices(
        listOf("auto" to t("common.automatic"), english, japanese),
        model.records.preferences?.contentLanguage ?: "auto",
    ) { model.settings.setContentLanguage(it) }
}
