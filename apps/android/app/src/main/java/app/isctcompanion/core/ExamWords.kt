package app.isctcompanion.core

/* Core sends these as strings; here each has its meaning. */

val ExamView.isQuiz: Boolean get() = kind == "quiz"
val ExamView.isCancelled: Boolean get() = status == "cancelled"

val ExamRequest.isOpen: Boolean get() = status == "open"
val ExamDocument.isAnswer: Boolean get() = role == "answer"
