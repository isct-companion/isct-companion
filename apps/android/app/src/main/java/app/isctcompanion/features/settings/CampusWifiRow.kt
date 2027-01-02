package app.isctcompanion.features.settings

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Wifi
import androidx.compose.runtime.Composable
import app.isctcompanion.design.t
import app.isctcompanion.features.tools.rememberCampusWifiSignIn


@Composable
internal fun CampusWifiRow() {
    val signIn = rememberCampusWifiSignIn()
    val label = if (signIn.busy) signIn.stage ?: "common.signingIn" else "tools.campusWifi.signIn"
    ActionRow(t(label), Icons.Rounded.Wifi, enabled = !signIn.busy, onClick = signIn.start)
}
