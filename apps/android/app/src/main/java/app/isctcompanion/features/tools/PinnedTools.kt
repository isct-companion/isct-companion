package app.isctcompanion.features.tools

import android.content.Context
import android.content.SharedPreferences
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Map
import androidx.compose.material.icons.rounded.Pin
import androidx.compose.material.icons.rounded.Print
import androidx.compose.material.icons.rounded.Wifi
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.vector.ImageVector

/** What the tool bar offers. [id] is what a device stores. */
internal enum class Tool(val id: String, val label: String, val icon: ImageVector) {
    Map("map", "toolbar.map", Icons.Rounded.Map),
    Print("print", "toolbar.print", Icons.Rounded.Print),
    Wifi("wifi", "toolbar.wifi", Icons.Rounded.Wifi),
    Code("code", "toolbar.code", Icons.Rounded.Pin),
}

/** The tools that stay in the bar, in their order. Kept on this device, as
 * the desktop keeps its site tabs. */
internal object PinnedTools {
    const val LIMIT = 4
    private const val KEY = "pinned"
    private var store: SharedPreferences? = null

    var tools by mutableStateOf(listOf(Tool.Map, Tool.Print, Tool.Wifi))
        private set

    fun attach(context: Context) {
        val preferences = context.getSharedPreferences("isct-companion-tools", Context.MODE_PRIVATE)
        store = preferences
        val stored = preferences.getString(KEY, null) ?: return
        tools = stored.split(',').mapNotNull { id -> Tool.entries.firstOrNull { it.id == id } }
    }

    /** Takes [tool] out of the bar, or puts it last while there is room. */
    fun toggle(tool: Tool) {
        tools = when {
            tool in tools -> tools - tool
            tools.size < LIMIT -> tools + tool
            else -> return
        }
        store?.edit()?.putString(KEY, tools.joinToString(",") { it.id })?.apply()
    }
}
