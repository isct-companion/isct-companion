package app.isctcompanion.design

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.Scaffold
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import kotlinx.coroutines.launch

/** A tab's page (or a pushed one, with `navigationIcon`): a one-line title bar over scrolling content, pull to
 * refresh when `onRefresh` is given. The content scrolls itself. The bar never grows: Material's large title
 * folded away on scrolling down and opened again at the top, taking the height from the content each time. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TabPage(
    title: String,
    navigationIcon: @Composable () -> Unit = {},
    actions: @Composable RowScope.() -> Unit = {},
    onRefresh: (suspend () -> Unit)? = null,
    content: @Composable () -> Unit,
) {
    Scaffold(
        containerColor = Theme.colors.bg,
        contentWindowInsets = WindowInsets(0, 0, 0, 0),
        topBar = {
            TopAppBar(
                title = { Text(title, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                navigationIcon = navigationIcon,
                actions = actions,
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = Theme.colors.bg, scrolledContainerColor = Theme.colors.bg,
                ),
            )
        },
    ) { padding ->
        Box(Modifier.padding(padding).tapClearsFocus()) {
            if (onRefresh == null) content() else RefreshBox(onRefresh) { content() }
        }
    }
}

/** Material's pull to refresh around a [TabPage]'s scrolling content,
 * spinning until `onRefresh` returns. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun RefreshBox(onRefresh: suspend () -> Unit, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    val scope = rememberCoroutineScope()
    var refreshing by remember { mutableStateOf(false) }
    PullToRefreshBox(
        isRefreshing = refreshing,
        modifier = modifier,
        onRefresh = {
            scope.launch {
                refreshing = true
                try {
                    onRefresh()
                } finally {
                    refreshing = false
                }
            }
        },
    ) { content() }
}

/** The muted line under a page title: date, quarter, week. */
@Composable
fun PageSubtitle(text: String) {
    Text(
        text, style = MaterialTheme.typography.bodyMedium, color = Theme.colors.muted,
    )
}
