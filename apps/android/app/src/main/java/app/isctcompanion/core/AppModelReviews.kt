package app.isctcompanion.core

import kotlinx.coroutines.CancellationException

/** The anonymous identity: Core answers where it stands, or runs [action].
 * `Enrol` and `Replace` open Google's sign-in in the browser
 * ([ExamBrowserOpener]); cancelling the caller cancels the operation, which
 * ends that sign-in in Core too. */
internal suspend fun AppModel.identity(action: IdentityAction): IdentityAnswer {
    val session = session ?: throw sessionClosed()
    val operation = session.identity(action)
    return try {
        (operation.value() as OperationResult.Identity).answer
    } catch (cancelled: CancellationException) {
        // `value()` only stops waiting; Core's sign-in listens on until cancelled.
        runCatching { operation.cancel() }
        throw cancelled
    } finally {
        // A sign-in's browser is over, whichever way it ended.
        if (action is IdentityAction.Enrol || action is IdentityAction.Replace) SignInService.stop(context)
    }
}

/** Course reviews: pages, texts, the form and the person's own reviews.
 * `Mine` runs the phone's owner check inside Core ([OwnerCheck]). */
internal suspend fun AppModel.courseReviews(action: ReviewAction): ReviewAnswer {
    val session = session ?: throw sessionClosed()
    return (session.courseReviews(action).value() as OperationResult.CourseReviews).answer
}
