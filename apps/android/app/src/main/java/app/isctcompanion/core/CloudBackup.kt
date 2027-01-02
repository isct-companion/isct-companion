package app.isctcompanion.core

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CancellationException

/** The cloud journal and the backup operations that update it. */
class CloudBackup internal constructor(private val core: CoreClient, private val clockWarning: () -> Unit) {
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
        cloudOperation { it.setCloudEnabled(provider, enabled) }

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

    /** The school-login backup in Drive, as Core reads it. */
    suspend fun credentialBackupState(): CredentialBackupState = core.call { it.credentialBackupState() }

    /** Core restores the Drive copy with [password]; without one it encrypts
     * this device's logins under it. Throws Core's reason (a wrong password, a
     * short new one). */
    suspend fun enableCredentialBackup(password: String) {
        core.carryOut { it.enableCredentialBackup(password) }
    }

    /** Encrypts the Drive copy again under [new], once [current] opened it. */
    suspend fun changeCredentialBackupPassword(current: String, new: String) {
        core.carryOut { it.changeCredentialBackupPassword(current, new) }
    }

    /** Deletes the Drive copy, which turns the sync off on every device. */
    suspend fun deleteCredentialBackup() {
        core.carryOut { it.deleteCredentialBackup() }
    }

    /** Forgets this device's password; the Drive file stays for other devices. */
    suspend fun disableCredentialBackup() {
        core.carryOut { it.disableCredentialBackup() }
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
