package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async

/** The cloud journal and the backup operations that update it. */
class CloudBackup internal constructor(
    private val core: CoreClient,
    private val scope: CoroutineScope,
    private val clockWarning: () -> Unit,
) {
    var state: SyncState? by mutableStateOf(null)
        private set

    private fun apply(snapshot: SyncState) {
        if (snapshot.clockSkew && state?.clockSkew != true) clockWarning()
        state = snapshot
    }

    suspend fun refresh() {
        core.peek { it.cloudState() }?.let(::apply)
    }

    /** Turning Drive on first shows Google's consent; Core keeps it off with
     * the reason if that fails. */
    suspend fun setEnabled(provider: CloudProvider, enabled: Boolean) =
        try {
            cloudOperation { it.setCloudEnabled(provider, enabled) }
        } finally {
            credentialsChanged()
        }

    suspend fun setAutomatic(automatic: Boolean) = cloudOperation { it.setCloudAutomatic(automatic) }

    suspend fun sync(direction: Direction) {
        cloudOperation { it.syncCloud(direction) }
    }

    /** What restoring the cloud version would change here. */
    suspend fun previewRestore(id: String): RestorePreview? {
        return core.call { it.previewCloudRestore(id) }
    }

    /** Restores a cloud version or a local recovery file, on every connected device. */
    suspend fun restore(id: String) {
        core.carryOut { it.restoreCloud(id) }
        refresh()
    }

    /** The current workspace as a backup file (the desktop's Export). */
    suspend fun export(): String? {
        return core.call { it.exportBackup() }
    }

    /** Imports a backup file; Core saves a recovery file first and publishes
     * the import like any restore. Core rejects anything that is not a backup. */
    suspend fun importBackup(text: String) {
        core.carryOut { it.importBackup(text) }
        refresh()
    }

    // Checking the saved password reads and decrypts a Drive file. A local
    // workspace commit says nothing about that file.
    internal var credentialRevision by mutableIntStateOf(0)
        private set
    private var checking: Deferred<CredentialBackupState>? = null

    internal fun checkCredentialsOnReturn() {
        credentialRevision++
    }

    internal fun credentialsChanged() {
        checking = null
        credentialRevision++
    }

    /** A page can leave while Drive is answering. Another reader can join the
     * same request, but only until a write changes the credential state. */
    internal suspend fun credentialBackupState(): CredentialBackupState {
        val pending = checking?.takeIf { it.isActive }
        if (pending != null) return pending.await()
        val request = scope.async { core.call { it.credentialBackupState() } }
        checking = request
        return request.await()
    }

    private suspend fun changeCredentials(work: suspend (Session) -> Unit) {
        core.carryOut { session ->
            try {
                work(session)
            } finally {
                // Even a refusal can mean the password changed elsewhere.
                credentialsChanged()
            }
        }
    }

    /** Core restores the Drive copy with [password]; without one it encrypts
     * this device's logins under it. Throws Core's reason (a wrong password, a
     * short new one). */
    suspend fun enableCredentialBackup(password: String) {
        changeCredentials { it.enableCredentialBackup(password) }
    }

    /** Encrypts the Drive copy again under [new], once [current] opened it. */
    suspend fun changeCredentialBackupPassword(current: String, new: String) {
        changeCredentials { it.changeCredentialBackupPassword(current, new) }
    }

    /** Deletes the Drive copy, which turns the sync off on every device. */
    suspend fun deleteCredentialBackup() {
        changeCredentials { it.deleteCredentialBackup() }
    }

    /** Forgets this device's password; the Drive file stays for other devices. */
    suspend fun disableCredentialBackup() {
        changeCredentials { it.disableCredentialBackup() }
    }

    private suspend fun cloudOperation(change: suspend (Session) -> SyncState) {
        try {
            apply(core.carryOut(change))
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            // A refused switch goes back to what Core kept.
            refresh()
            throw error
        }
    }

    /** After a full reset, as the desktop's: the providers that were on are
     * turned on again, then their copy is pulled. Throws when either fails. */
    suspend fun restoreAfterReset(providers: List<CloudProvider>) {
        core.carryOut { session ->
            for (provider in providers) session.setCloudEnabled(provider, true)
            session.syncCloud(Direction.PULL)
        }
        refresh()
    }
}
