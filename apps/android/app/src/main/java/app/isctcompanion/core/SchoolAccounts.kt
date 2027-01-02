package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/** The two school accounts: what is saved for each, how its session stands,
 * and signing in and out. */
class SchoolAccounts internal constructor(private val core: CoreClient) {
    private var credentials: SchoolCredentialStatus? by mutableStateOf(null)
    private var sessions: SchoolSessionSnapshot? by mutableStateOf(null)

    /** What is saved for an account; null until Core answered. */
    fun saved(profile: SchoolAuthProfile) = when (profile) {
        SchoolAuthProfile.SCIENCE -> credentials?.science
        SchoolAuthProfile.TOKYO_TECH -> credentials?.tokyoTech
    }

    /** Core's session of an account: state, problem, retry time and
     * maintenance, rendered as they are. */
    fun session(profile: SchoolAuthProfile): SchoolProfileSession? = when (profile) {
        SchoolAuthProfile.SCIENCE -> sessions?.profiles?.science
        SchoolAuthProfile.TOKYO_TECH -> sessions?.profiles?.tokyoTech
    }

    /** First launch: no school account configured yet. */
    val none: Boolean
        get() = SchoolAuthProfile.entries.all { saved(it)?.availability == CredentialAvailability.NOT_CONFIGURED }

    /** "Connect": Core signs in with the entered details and keeps them only
     * when the school accepted them (`Connected`); every other outcome saved
     * nothing. */
    suspend fun connect(profile: SchoolAuthProfile, credentials: SchoolCredentials): SchoolConnectOutcome {
        val outcome = core.carryOut { it.connectSchool(profile, credentials) }
        refresh()
        return outcome
    }

    /** Retry on an account Core holds (`refused`, `needs-web`) or waits on
     * (`unavailable`): Core reads the synced credentials again and signs in
     * once in front; the credentials stay as they are. */
    suspend fun retry(profile: SchoolAuthProfile) = show(core.carryOut { it.retrySchool(profile) })

    /** Forgets an account. Returns once Core's account barrier passed: its
     * reads stopped, and its credentials, cookies and LMS token are gone, with
     * every school web sign-in (the other account's next page writes its own
     * again). */
    suspend fun forget(profile: SchoolAuthProfile) {
        try {
            core.carryOut { it.deleteCredentials(profile) }
        } finally {
            refresh()
        }
    }

    suspend fun otpCode(): SchoolOtpCode? = core.call { it.schoolOtpCode() }

    /** A saved secret in plain text, once the phone confirmed its owner
     * ([OwnerCheck]); throws [ErrorCode.CANCELLED] when the prompt was closed. */
    suspend fun readSecret(secret: SavedSecret): String = core.call { it.readSavedSecret(secret) }

    internal suspend fun refresh() {
        core.peek { it.schoolSession() }?.let(::show)
        refreshSaved()
    }

    internal suspend fun refreshSaved() {
        core.peek { it.credentialStatus() }?.let { credentials = it }
    }

    /** Keeps the higher `revision` of Core's events and reads. */
    internal fun show(snapshot: SchoolSessionSnapshot) {
        val shown = sessions
        if (shown == null || snapshot.revision > shown.revision) sessions = snapshot
    }
}
