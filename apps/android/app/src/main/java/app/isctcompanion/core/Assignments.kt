package app.isctcompanion.core

import android.util.Log
import app.isctcompanion.design.t
import app.isctcompanion.shared.screenNow
import kotlinx.coroutines.CancellationException

/** The assignments: reading them, and what the person marks on them. */
class Assignments internal constructor(private val core: CoreClient) {
    suspend fun board(term: String): AssignmentBoard =
        core.held<WorkspaceQueryResult.AssignmentBoard>(
            "board/$term", WorkspaceQuery.AssignmentBoard(screenNow().toString(), term),
        ).v1

    /** One assignment with its LMS text and files, for the in-app page; null
     * once it is gone. */
    suspend fun detail(id: String): AssignmentDetail? =
        core.held<WorkspaceQueryResult.AssignmentDetail>("assignmentDetail/$id", WorkspaceQuery.AssignmentDetail(id)).v1

    /** A deadline's countdown as of now; null when it cannot be had, and the
     * chip keeps what it shows until its list is read again. */
    suspend fun countdown(at: String): TaskDeadlineView? = try {
        core.ask<WorkspaceQueryResult.DeadlineDisplay>(WorkspaceQuery.DeadlineDisplay(at, screenNow().toString())).v1
    } catch (error: CancellationException) {
        throw error
    } catch (error: Exception) {
        Log.w("isct", "deadline display", error)
        null
    }

    // Every status change offers Undo, which commits the opposite change.
    fun setHidden(item: DeadlineItem, hidden: Boolean) = core.change(
        mark(item, hidden = hidden),
        UndoAction(t(if (hidden) "app.hidTitle" else "app.shownTitle", "title" to item.title), mark(item, hidden = !hidden)),
    )

    fun setPinned(item: DeadlineItem, pinned: Boolean) = core.change(
        mark(item, pinned = pinned),
        UndoAction(t(if (pinned) "app.pinnedTitle" else "app.unpinnedTitle", "title" to item.title), mark(item, pinned = !pinned)),
    )

    /** For work the LMS never hears of, such as a report handed in on paper. */
    fun setDone(item: DeadlineItem, done: Boolean) = core.change(
        mark(item, done = done),
        UndoAction(t(if (done) "app.markedDoneTitle" else "app.markedNotDoneTitle", "title" to item.title), mark(item, done = !done)),
    )

    private fun mark(item: DeadlineItem, hidden: Boolean? = null, pinned: Boolean? = null, done: Boolean? = null) =
        WorkspaceIntent.SetAssignmentMark(item.assignmentId, hidden, pinned, done)

    /** Queues this selection for the LMS draft page the person will save. */
    internal suspend fun handIn(selection: SharedInbox.Selection, assignmentId: String): PreparedHandIn {
        val messages = UploadMessages(
            t("failure.preparingYourLMSUpload"),
            t("failure.filesSentToTheUpload"),
            t("failure.theUploadAreaIsNot"),
            t("failure.handInRefused"),
            t("failure.handInTooManyFiles"),
            t("failure.handInFileTooLarge"),
        )
        val files = selection.files.map { SharedFile(it.file.path, it.name) }
        return core.call { it.prepareHandIn(assignmentId, files, messages) }
    }
}
