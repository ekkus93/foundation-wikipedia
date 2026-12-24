package org.foundationlibrary.reader

import androidx.compose.ui.platform.LocalDensity
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.material3.MaterialTheme
import android.net.Uri
import android.widget.VideoView
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.delay

internal const val AV_PLAYER_TAG = "av-player"

/** Sent with every stream request, as Wikimedia asks of automated clients. */
private const val STREAM_USER_AGENT =
    "FoundationLibrary/0.1 (+https://github.com/ekkus93/foundation-wikipedia)"

/** How long one address may take to start playing before it is given up. */
internal const val CONNECT_TIMEOUT_MILLIS = 30_000L

/** `95000` → `1:35`, `5753000` → `1:35:53`. */
internal fun playbackClock(millis: Int): String {
    val seconds = (millis.coerceAtLeast(0) / 1000)
    val (h, m, s) = Triple(seconds / 3600, seconds / 60 % 60, seconds % 60)
    return if (h > 0) "%d:%02d:%02d".format(h, m, s) else "%d:%02d".format(m, s)
}

/**
 * MOBPACK-003 in-app player: streams one audio or video file from
 * Wikimedia's media servers after the reader tapped "Play online" (and
 * accepted the one-time notice). Nothing is saved. [streams] are tried in
 * order; when none can be played the reader is told, and offered the browser.
 */
@Composable
fun AvPlayer(
    title: String,
    video: Boolean,
    streams: List<String>,
    onOpenInBrowser: () -> Unit,
    onClose: () -> Unit,
) {
    var attempt by remember { mutableIntStateOf(0) }
    var prepared by remember { mutableStateOf(false) }
    var playing by remember { mutableStateOf(false) }
    var failed by remember { mutableStateOf(streams.isEmpty()) }
    var position by remember { mutableIntStateOf(0) }
    var duration by remember { mutableIntStateOf(0) }
    var seeking by remember { mutableStateOf<Float?>(null) }
    var player by remember { mutableStateOf<VideoView?>(null) }
    var sought by remember { mutableFloatStateOf(0f) }

    // Follow the playback position while the player is open.
    LaunchedEffect(prepared) {
        while (prepared) {
            player?.let { view ->
                position = view.currentPosition
                playing = view.isPlaying
            }
            delay(500)
        }
    }
    // A stream that neither starts nor fails (a stalled connection) is
    // given up after a while: the next address is tried, or the reader told.
    LaunchedEffect(attempt) {
        delay(CONNECT_TIMEOUT_MILLIS)
        if (!prepared && !failed) {
            player?.stopPlayback()
            if (attempt + 1 < streams.size) attempt += 1 else failed = true
        }
    }
    DisposableEffect(Unit) {
        onDispose { player?.stopPlayback() }
    }

    // The player is black in both themes, so it takes the dark palette: the
    // light theme's ink blue is hard to read on black (REM-016.3).
    MaterialTheme(colorScheme = InkAndPaperDark, typography = MaterialTheme.typography) {
        Dialog(
            onDismissRequest = onClose,
            properties = DialogProperties(usePlatformDefaultWidth = false),
        ) {
            Column(
                modifier = Modifier.fillMaxSize()
                    .background(Color.Black)
                    .safeDrawingPadding()
                    .focusRing()
                    .testTag(AV_PLAYER_TAG)
                    .semantics { paneTitle = if (video) "Video player" else "Audio player" },
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth().padding(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Text(
                        title,
                        color = Color.White,
                        style = MaterialTheme.typography.titleMedium,
                        modifier = Modifier.weight(1f),
                    )
                    PaperButton(onClick = onClose, icon = Icons.Filled.Close) { Text("Close") }
                }
                Box(modifier = Modifier.fillMaxWidth().weight(1f), contentAlignment = Alignment.Center) {
                    if (!failed) {
                        AndroidView(
                            modifier = Modifier.fillMaxWidth(),
                            factory = { context ->
                                VideoView(context).apply {
                                    keepScreenOn = true
                                    contentDescription = if (video) "Video" else "Audio"
                                    setOnPreparedListener { media ->
                                        duration = media.duration.coerceAtLeast(0)
                                        prepared = true
                                        start()
                                        playing = true
                                    }
                                    setOnCompletionListener { playing = false }
                                    // Try the next address; say so when none is left.
                                    setOnErrorListener { _, _, _ ->
                                        prepared = false
                                        if (attempt + 1 < streams.size) attempt += 1 else failed = true
                                        true
                                    }
                                    player = this
                                }
                            },
                            update = { view ->
                                val stream = streams.getOrNull(attempt)
                                if (stream != null && view.tag != stream) {
                                    view.tag = stream
                                    view.setVideoURI(
                                        Uri.parse(stream),
                                        mapOf("User-Agent" to STREAM_USER_AGENT),
                                    )
                                }
                            },
                        )
                    }
                    when {
                        failed -> Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            modifier = Modifier.padding(24.dp),
                        ) {
                            // An icon as well as words: never colour alone.
                            Icon(Icons.Filled.Warning, contentDescription = null, tint = Color.White)
                            Text(
                                "This could not be played here.",
                                color = Color.White,
                                modifier = Modifier.padding(vertical = 12.dp),
                            )
                            PaperButton(onClick = onOpenInBrowser) { Text("Open in browser") }
                        }
                        !prepared -> Column(horizontalAlignment = Alignment.CenterHorizontally) {
                            CircularProgressIndicator(
                                modifier = Modifier.semantics { contentDescription = "Loading" },
                            )
                            Text(
                                "Connecting to Wikimedia…",
                                color = Color.White,
                                modifier = Modifier.padding(top = 12.dp),
                            )
                        }
                    }
                }
                if (prepared && !failed) {
                    val shown = seeking?.let { (it * duration).toInt() } ?: position
                    PlayerControls(
                        playing = playing,
                        shown = shown,
                        duration = duration,
                        value = seeking ?: if (duration > 0) position.toFloat() / duration else 0f,
                        onToggle = {
                            player?.let { view ->
                                if (view.isPlaying) view.pause() else view.start()
                                playing = view.isPlaying
                            }
                        },
                        onSeek = {
                            seeking = it
                            sought = it
                        },
                        onSeekDone = {
                            player?.seekTo((sought * duration).toInt())
                            position = (sought * duration).toInt()
                            seeking = null
                        },
                    )
                }
            }
        }
    }
}

/** Play or pause, the position slider and the time, under the picture. */
@Composable
internal fun PlayerControls(
    playing: Boolean,
    shown: Int,
    duration: Int,
    value: Float,
    onToggle: () -> Unit,
    onSeek: (Float) -> Unit,
    onSeekDone: () -> Unit,
) {
    val time = "${playbackClock(shown)} / ${playbackClock(duration)}"
    val button = @Composable {
        PaperButton(onClick = onToggle) { Text(if (playing) "Pause" else "Play") }
    }
    val slider = @Composable { modifier: Modifier ->
        Slider(
            value = value,
            onValueChange = onSeek,
            onValueChangeFinished = onSeekDone,
            enabled = duration > 0,
            modifier = modifier.semantics { contentDescription = "Position" },
        )
    }
    val fontScale = LocalDensity.current.fontScale
    // The controls sit on one card with a hairline rim.
    Surface(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp),
        shape = RoundedCornerShape(22.dp),
        color = MaterialTheme.colorScheme.surfaceContainerLowest,
        contentColor = MaterialTheme.colorScheme.onSurface,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
    ) {
    BoxWithConstraints(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp)) {
        // Large text on a narrow screen: the slider takes a line of its own.
        if (maxWidth < 300.dp * fontScale) {
            Column {
                slider(Modifier.fillMaxWidth())
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    button()
                    Text(time, color = MaterialTheme.colorScheme.onSurface)
                }
            }
        } else {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                button()
                slider(Modifier.weight(1f))
                Text(time, color = MaterialTheme.colorScheme.onSurface)
            }
        }
    }
    }
}
