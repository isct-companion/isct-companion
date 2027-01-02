package app.isctcompanion.design

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color

@Composable
fun NoticeBanner(
    color: Color,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    Column(
        modifier.fillMaxWidth().clip(RoundedCornerShape(Theme.radiusSurface))
            .background(color).padding(Theme.space7),
        verticalArrangement = Arrangement.spacedBy(Theme.space3),
    ) { content() }
}

@Composable
fun NoticeBanner(text: String, color: Color, modifier: Modifier = Modifier, actions: @Composable () -> Unit = {}) {
    NoticeBanner(color, modifier) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(text, style = MaterialTheme.typography.bodyMedium, modifier = Modifier.weight(1f))
            actions()
        }
    }
}
