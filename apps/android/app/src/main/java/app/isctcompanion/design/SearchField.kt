package app.isctcompanion.design

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Cancel
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction

/** The search box above a list, with its clear button. */
@Composable
fun SearchField(query: String, prompt: String, change: (String) -> Unit) {
    val focus = LocalFocusManager.current
    OutlinedTextField(
        query, change,
        placeholder = { Text(prompt) },
        leadingIcon = { Icon(Icons.Rounded.Search, null) },
        trailingIcon = {
            if (query.isNotEmpty()) IconButton(onClick = { change("") }) { Icon(Icons.Rounded.Cancel, t("common.clear")) }
        },
        singleLine = true,
        shape = RoundedCornerShape(Theme.radiusControl),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        // Compose gives Search no default action.
        keyboardActions = KeyboardActions(onSearch = { focus.clearFocus() }),
        modifier = Modifier.fillMaxWidth(),
    )
}
