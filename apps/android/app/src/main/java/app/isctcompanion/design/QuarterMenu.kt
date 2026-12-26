package app.isctcompanion.design

import androidx.compose.foundation.layout.Box
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue

/** Stands for every quarter in a [QuarterMenu] that offers it. */
internal const val ALL_QUARTERS = "all"

/** The quarter a page shows, in its top bar. [terms] is oldest first; the
 * menu lists the newest first. */
@Composable
internal fun QuarterMenu(selected: String?, terms: List<String>, choose: (String) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    val all = t("lectures.allQuarters")
    val label = { term: String -> if (term == ALL_QUARTERS) all else term }
    Box {
        TextButton(onClick = { expanded = true }) { Text(selected?.let(label) ?: t("common.quarter")) }
        DropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            for (term in terms.asReversed()) {
                DropdownMenuItem(
                    text = { Text(label(term)) },
                    trailingIcon = { if (term == selected) Icon(Icons.Rounded.Check, null) },
                    onClick = {
                        choose(term)
                        expanded = false
                    },
                )
            }
        }
    }
}
