import IsctCore

extension AppModel {
    /// Queues this selection for the LMS draft page the person will save.
    func handIn(_ assignment: String, files: [SharedFile]) async throws -> PreparedHandIn {
        guard let session else { throw SdkError.closed }
        let messages = UploadMessages(
            waiting: t("failure.preparingYourLMSUpload"),
            queued: t("failure.filesSentToTheUpload"),
            failed: t("failure.theUploadAreaIsNot"),
            refused: t("failure.handInRefused"),
            tooManyFiles: t("failure.handInTooManyFiles"),
            fileTooLarge: t("failure.handInFileTooLarge"))
        return try await session.answer {
            try await $0.prepareHandIn(assignmentId: assignment, files: files, messages: messages)
        }
    }

    /// The quarter's current draft targets, for the share extension.
    func shareChoices(_ board: AssignmentBoard) -> SharedInbox.Choices {
        let groups = board.handIn
        let rows = groups.openRows
        let choices = rows.map {
            SharedInbox.Choice(id: $0.assignmentId, title: $0.title, course: $0.courseTitle, due: Format.due($0.dueAt))
        }
        return SharedInbox.Choices(language: Localizer.shared.language, assignments: choices)
    }
}
