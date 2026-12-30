package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException

/** The cloud journal and the backup operations that update it. */
internal class CloudBackup(
    private val clockWarning: () -> Unit,
    private val session: () -> Session?,
    private val refreshWorkspace: suspend () -> Unit,
) {
    var state: SyncState? by mutableStateOf(null)
        private set

    private fun apply(snapshot: SyncState) {
        if (snapshot.clockSkew && state?.clockSkew != true) clockWarning()
        state = snapshot
    }

    suspend fun refresh() {
        val session = session() ?: return
        (runCatching { session.cloudState().value() }.getOrNull() as? OperationResult.Cloud)
            ?.let { apply(it.state) }
    }

    /** Turning Drive on first shows Google's consent; Core keeps it off with
     * the reason if that fails. */
    suspend fun setEnabled(provider: CloudProvider, enabled: Boolean) =
        cloudOperation { it.setCloudEnabled(provider, enabled) }

    suspend fun setAutomatic(automatic: Boolean) = cloudOperation { it.setCloudAutomatic(automatic) }

    suspend fun sync(direction: Direction) {
        cloudOperation { it.syncCloud(direction) }
        refreshWorkspace()
    }

    /** What restoring the cloud version would change here. */
    suspend fun previewRestore(id: String): RestorePreview? {
        val session = session() ?: throw sessionClosed()
        return (session.previewCloudRestore(id).value() as? OperationResult.RestorePreview)?.preview
    }

    /** Restores a cloud version or a local recovery file, on every connected device. */
    suspend fun restore(id: String) {
        val session = session() ?: throw sessionClosed()
        session.restoreCloud(id).value()
        refresh()
        refreshWorkspace()
    }

    /** The current workspace as a backup file (the desktop's Export). */
    suspend fun export(): String? {
        val session = session() ?: throw sessionClosed()
        return (session.exportBackup().value() as? OperationResult.Text)?.value
    }

    /** Imports a backup file; Core saves a recovery file first and publishes
     * the import like any restore. Core rejects anything that is not a backup. */
    suspend fun importBackup(text: String) {
        val session = session() ?: return
        session.importBackup(text).value()
        refresh()
        refreshWorkspace()
    }

    /** The school-login backup in Drive, as Core reads it; null without a
     * session or when Drive cannot be reached. */
    suspend fun credentialBackupState(): CredentialBackupState? {
        val session = session() ?: return null
        return try {
            (session.credentialBackupState().value() as? OperationResult.CredentialBackup)?.state
        } catch (error: CancellationException) {
            throw error
        } catch (error: Exception) {
            null
        }
    }

    /** Core restores the Drive copy with [password]; without one it encrypts
     * this device's logins under it. Throws Core's reason (a wrong password, a
     * short new one). */
    suspend fun enableCredentialBackup(password: String) {
        (session() ?: throw sessionClosed()).enableCredentialBackup(password).value()
    }

    /** Encrypts the Drive copy again under [new], once [current] opened it. */
    suspend fun changeCredentialBackupPassword(current: String, new: String) {
        (session() ?: throw sessionClosed()).changeCredentialBackupPassword(current, new).value()
    }

    /** Deletes the Drive copy, which turns the sync off on every device. */
    suspend fun deleteCredentialBackup() {
        (session() ?: throw sessionClosed()).deleteCredentialBackup().value()
    }

    /** Forgets this device's password; the Drive file stays for other devices. */
    suspend fun disableCredentialBackup() {
        (session() ?: throw sessionClosed()).disableCredentialBackup().value()
    }

    private suspend fun cloudOperation(start: (Session) -> Operation) {
        val session = session() ?: throw sessionClosed()
        try {
            (start(session).value() as? OperationResult.Cloud)?.let { apply(it.state) }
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
        val session = session() ?: return
        for (provider in providers) session.setCloudEnabled(provider, true).value()
        session.syncCloud(Direction.PULL).value()
        refresh()
        refreshWorkspace()
    }
}
