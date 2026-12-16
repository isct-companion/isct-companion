package app.isctcompanion.core

import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.CancellationSignal
import app.isctcompanion.design.t
import kotlin.coroutines.resume
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext

/** The system's check that the phone's owner is there, in front of every
 * saved secret Core reads out: a fingerprint or face, or the screen lock
 * instead. The platform's own prompt does both on every supported version
 * (Android 14 and later), so androidx.biometric adds nothing here. */
class OwnerCheck(private val context: Context) : NativeOwnerCheck {
    override suspend fun verify(): OwnerCheckAnswer {
        if (context.getSystemService(KeyguardManager::class.java)?.isDeviceSecure != true) return OwnerCheckAnswer.NoDeviceLock
        return withContext(Dispatchers.Main) { ask() }
    }

    private suspend fun ask(): OwnerCheckAnswer = suspendCancellableCoroutine { waiting ->
        fun answer(value: OwnerCheckAnswer) { if (waiting.isActive) waiting.resume(value) }
        val closing = CancellationSignal()
        waiting.invokeOnCancellation { closing.cancel() }
        BiometricPrompt.Builder(context)
            .setTitle(t("settings.secrets.promptTitle"))
            .setAllowedAuthenticators(Authenticators.BIOMETRIC_WEAK or Authenticators.DEVICE_CREDENTIAL)
            .build()
            .authenticate(closing, context.mainExecutor, object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) = answer(OwnerCheckAnswer.Confirmed)

                // One unrecognized finger or face is not an error: the prompt stays.
                override fun onAuthenticationError(code: Int, message: CharSequence) = answer(
                    when (code) {
                        BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED,
                        BiometricPrompt.BIOMETRIC_ERROR_CANCELED -> OwnerCheckAnswer.Cancelled
                        BiometricPrompt.BIOMETRIC_ERROR_NO_DEVICE_CREDENTIAL -> OwnerCheckAnswer.NoDeviceLock
                        else -> OwnerCheckAnswer.Failed("BiometricPrompt error $code")
                    },
                )
            })
    }
}
