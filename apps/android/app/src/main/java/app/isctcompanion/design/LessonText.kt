package app.isctcompanion.design

import app.isctcompanion.core.ClassLesson
import app.isctcompanion.core.LessonContent

/** A rail label as the shells word it: Core's lesson number (`labelNumber`)
 * in the UI language, another series (演習 3) as Core labels it. */
private fun lessonName(label: String?, number: UInt?): String =
    if (number != null) t("lms.lessonNumber", "number" to number) else label.orEmpty()

internal val LessonContent.name: String get() = lessonName(label, labelNumber)

/** The lesson's name, when the class has one. */
internal val ClassLesson.lessonTitle: String? get() = label?.let { lessonName(it, labelNumber) }

/** A class's day as the lists and messages name it: `2026/10/05 (Mon)`. */
internal fun classDay(lesson: ClassLesson): String = Format.dayTitle(lesson.date)
