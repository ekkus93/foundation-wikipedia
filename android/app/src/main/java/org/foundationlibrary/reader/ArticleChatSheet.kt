@file:OptIn(ExperimentalLayoutApi::class)

package org.foundationlibrary.reader

import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Surface
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material3.Icon
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.material.icons.automirrored.filled.Send
import android.content.Context
import android.os.SystemClock
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import kotlinx.coroutines.delay
import org.foundationlibrary.reader.rust.RustLocalAi
import uniffi.wiki_ffi.ChatProgressUpdate
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import org.foundationlibrary.reader.rust.HostedAiKeyMissingException
import org.foundationlibrary.reader.rust.RustChatHistory
import org.foundationlibrary.reader.rust.RustHostedAi
import uniffi.wiki_ffi.ChatAnswer
import uniffi.wiki_ffi.ChatAnswerPart
import uniffi.wiki_ffi.ChatException
import uniffi.wiki_ffi.ChatPassage
import uniffi.wiki_ffi.ChatTurn
import uniffi.wiki_ffi.OnDeviceChatProblem
import uniffi.wiki_ffi.ChatLocality
import uniffi.wiki_ffi.HostedAiProvider
import uniffi.wiki_ffi.LocalAiException
import uniffi.wiki_ffi.ArticleChat

/** One chat history store per process. */
object ChatHistoryHolder {
    private val lock = Mutex()
    private var history: RustChatHistory? = null

    suspend fun get(context: Context): RustChatHistory = lock.withLock {
        history ?: RustChatHistory.open(context).also { history = it }
    }
}

/** The last model name used per provider; not secret, never a key. */
object HostedAiModelPreference {
    private const val FILE = "foundation_hosted_ai"

    private fun key(provider: HostedAiProvider) = "model_${provider.name}"

    fun load(context: Context, provider: HostedAiProvider): String = try {
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE).getString(key(provider), null).orEmpty()
    } catch (_: ClassCastException) {
        ""
    }

    fun save(context: Context, provider: HostedAiProvider, model: String) {
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit()
            .putString(key(provider), model.trim()).apply()
    }
}

/** Past response timings per destination and model, for time estimates. */
object ModelTimingPreference {
    private const val FILE = "foundation_ai_timing"

    private fun key(destination: String, model: String) = "$destination|$model".take(400)

    fun load(context: Context, destination: String, model: String): ModelTiming? = try {
        ModelTiming.decode(
            context.getSharedPreferences(FILE, Context.MODE_PRIVATE).getString(key(destination, model), null),
        )
    } catch (_: ClassCastException) {
        null
    }

    fun record(context: Context, destination: String, model: String, sample: ModelTiming) {
        val updated = load(context, destination, model)?.plus(sample) ?: sample
        context.getSharedPreferences(FILE, Context.MODE_PRIVATE).edit()
            .putString(key(destination, model), updated.encode()).apply()
    }
}

/** Where a question can be asked: a hosted provider or the saved local model. */
sealed interface ChatChoice {
    val label: String

    data class Hosted(val provider: HostedAiProvider) : ChatChoice {
        override val label: String get() = provider.label()
    }

    data class Local(val local: LocalAiChoice) : ChatChoice {
        override val label: String get() = "${local.model} (local)"
    }

    /** LOCAL-002: the downloaded model chosen in Settings, run on this phone. */
    data class OnDevice(val modelId: String) : ChatChoice {
        override val label: String get() = "$modelId (on this phone, no network)"
    }
}

/**
 * User-facing text for a failed chat request. Never includes key material.
 * [onDevice]: the request went to the on-device model (LOCAL-003).
 */
fun chatErrorMessage(error: Throwable, onDevice: Boolean = false): String = when (error) {
    is HostedAiKeyMissingException -> "Save an API key for this provider in Settings › AI Assistant."
    is ChatException.InvalidInput -> "Enter a question and a valid model name."
    is ChatException.InvalidKey -> "The saved API key is not valid. Replace it in Settings › AI Assistant."
    is ChatException.NotInstalled -> "This article is no longer in your offline packs."
    is ChatException.VerificationFailed -> "The installed article failed verification."
    is ChatException.NoEvidence ->
        "No part of this article matches the question, so nothing was sent. Try rephrasing."
    is ChatException.ConsentRequired -> "Nothing was sent."
    is ChatException.PreviewChanged, is ChatException.AlreadySent ->
        "The article or question changed. Review the request again."
    is ChatException.Cancelled -> "Stopped. No answer was shown."
    is ChatException.WorkingOffline -> WORK_OFFLINE_BLOCKS_CHAT
    is ChatException.NotReady -> "Secure connections are not available on this device yet."
    is ChatException.Rejected ->
        "The model refused the request or the server rejected it. " +
            "Check the model name (and the API key for a hosted provider), or try again."
    is ChatException.Timeout ->
        if (onDevice) {
            "The on-device model took too long and was stopped. The phone may be slowing " +
                "down to cool off; try again later or ask a shorter question."
        } else {
            "The provider did not respond in time."
        }
    is ChatException.Network -> "Could not connect securely. Check the network connection."
    is ChatException.InvalidResponse -> "The provider sent an unexpected response."
    is ChatException.Unverifiable ->
        "The answer's citations did not match this article, so it is not shown."
    is ChatException.Storage -> "Chat history could not be saved."
    is ChatException.OnDeviceUnavailable -> onDeviceUnavailableText(error.reason)
    is ChatException.OnDeviceFailed ->
        "The on-device model stopped with an error, probably for lack of memory. Nothing was " +
            "sent anywhere. Close other apps and try again."
    is ChatException.ConversationTooLong ->
        "The question and the article passages it needs fill this model's memory for a " +
            "conversation, so nothing was sent. Ask a shorter question, select less text, " +
            "or use a model with a larger context."
    is ChatException.OutputLimit ->
        "The model ran out of room before it finished an answer, so nothing is shown. This " +
            "often happens when a model spends its whole limit thinking. Try a shorter " +
            "question or a model that thinks less."
    is ChatException.SelectionNotFound ->
        "The selected text was not found within one paragraph of this article. " +
            "Select text inside a single paragraph."
    is LocalAiException -> localAiErrorMessage(error)
    is LinkageError -> "Chat is not available in this build."
    else -> "Something went wrong with the chat request."
}

/** Why the on-device model cannot answer now; nothing was sent anywhere. */
fun onDeviceUnavailableText(reason: OnDeviceChatProblem): String = when (reason) {
    OnDeviceChatProblem.NO_MODEL_CHOSEN ->
        "No on-device model is chosen. Choose one in Settings › AI Assistant."
    OnDeviceChatProblem.MODEL_MISSING ->
        "The on-device model's file is missing or changed. Verify or download it again in " +
            "Settings › AI Assistant."
    OnDeviceChatProblem.PHONE_UNQUALIFIED -> "This phone cannot run the chosen on-device model."
    OnDeviceChatProblem.LOW_MEMORY ->
        "Too little memory is free to load the on-device model. Close other apps and try again."
    OnDeviceChatProblem.TOO_HOT ->
        "The phone is too hot to run the on-device model. Try again once it has cooled down."
    OnDeviceChatProblem.LOAD_FAILED ->
        "The on-device model could not be loaded. Verify it in Settings › AI Assistant."
} + " Nothing was sent."

private fun HostedAiProvider.label() = when (this) {
    HostedAiProvider.ANTHROPIC -> "Anthropic"
    HostedAiProvider.OPEN_AI -> "OpenAI"
}

internal fun ChatAnswer.toExchange(question: String): ChatExchange = when (this) {
    is ChatAnswer.InsufficientEvidence -> ChatExchange.insufficient(question)
    is ChatAnswer.Supported -> ChatExchange.supported(
        question,
        parts.map { part ->
            when (part) {
                is ChatAnswerPart.Text -> RawAnswerPart.Text(part.text)
                is ChatAnswerPart.Citation -> RawAnswerPart.Cite(
                    part.passage.blockId,
                    part.passage.headingPath,
                    part.passage.excerpt,
                )
            }
        },
    )
}

/**
 * MOB-003 article chat (sheet content). Every request is reviewed first: the
 * destination, model, question, any reader selection and the exact passages
 * (and earlier turns) are shown, and nothing leaves the device until the
 * user taps Send. While the model works, a progress bar and an estimate of
 * the time left are shown (learned from earlier replies of the same model),
 * with the text received so far as a draft labelled "citations not checked
 * yet": its citation markers are placeholders, never links. The draft is
 * replaced by the checked answer, or removed if the check fails, and is
 * never saved. Answers are shown only after Rust has validated every citation against the
 * article revision; tapping a citation shows that passage in the reader.
 */
@Composable
fun ArticleChatSheet(
    target: ArticleChatTarget?,
    conversation: ChatConversation?,
    onConversation: (ChatConversation) -> Unit,
    saveHistory: Boolean,
    selection: String?,
    onClearSelection: () -> Unit,
    onCitation: (CitationRequest) -> Unit,
    onOpenAiSettings: () -> Unit,
    onClose: () -> Unit,
    compact: Boolean = false,
    active: Boolean = true,
    // Asks for the full-height sheet: at half height there is no room for
    // the expanded "About this chat" text or the request review (A54).
    onNeedRoom: () -> Unit = {},
    /** The unsent question, held by the caller so it outlives recreation. */
    draft: ChatDraft = remember { ChatDraft() },
    /** Model servers are then not asked; the on-device model still is. */
    workOffline: Boolean = false,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val hosted = remember { RustHostedAi(context) }
    val localAi = remember { RustLocalAi() }
    var choices by remember { mutableStateOf<List<ChatChoice>?>(null) }
    var choice by draft::choice
    var model by draft::model
    var question by draft::question
    var preview by remember { mutableStateOf<ArticleChat?>(null) }
    var previewQuestion by remember { mutableStateOf("") }
    // "Summarise earlier chat": the next request first has the model
    // summarise all earlier exchanges but the newest.
    var compactNext by draft::compactNext
    var busy by remember { mutableStateOf(false) }
    var request by remember { mutableStateOf<Job?>(null) }
    var message by draft::message
    // Progress of the request in flight (written from the sending thread).
    var progress by remember { mutableStateOf<ChatProgressUpdate?>(null) }
    var startedAt by remember { mutableLongStateOf(0L) }
    var now by remember { mutableLongStateOf(0L) }
    var timing by remember { mutableStateOf<ModelTiming?>(null) }
    // Sizes of the request in flight, read once at send: the native preview
    // is closed when the request ends and must not be read while drawing.
    var sentPromptChars by remember { mutableLongStateOf(0L) }
    var sentMaxOutputChars by remember { mutableLongStateOf(0L) }
    val blocked = aiServerBlocked(choice, workOffline)
    // Set when the switch stops the request in flight; the unfinished answer
    // is then kept on screen (never saved) until the next request.
    var stoppedByOffline by remember { mutableStateOf(false) }
    var stoppedDraft by remember(target) { mutableStateOf<String?>(null) }

    // Load the models on open and again on return from Settings, where they
    // may have changed. A request being reviewed or in flight keeps its choice.
    LaunchedEffect(active) {
        if (!active) return@LaunchedEffect
        val hostedChoices = try {
            HostedAiProvider.entries.filter { hosted.isKeyConfigured(it) }.map { ChatChoice.Hosted(it) }
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            message = hostedAiErrorMessage(error)
            emptyList()
        } catch (error: LinkageError) {
            message = chatErrorMessage(error)
            emptyList()
        }
        val localChoice = LocalAiPreference.load(context)?.let { ChatChoice.Local(it) }
        val onDeviceChoice = try {
            OnDeviceModelsHolder.get(context).selected()?.let { ChatChoice.OnDevice(it) }
        } catch (ignored: Exception) {
            ignored.rethrowIfCancelled()
            null
        } catch (_: LinkageError) {
            null
        }
        val all = listOfNotNull(onDeviceChoice, localChoice) + hostedChoices
        choices = all
        if (busy || request != null || preview != null) return@LaunchedEffect
        val kept = choice?.takeIf { it in all }
        if (kept == null) {
            choice = all.firstOrNull()
            (choice as? ChatChoice.Hosted)?.let { model = HostedAiModelPreference.load(context, it.provider) }
        }
    }

    LaunchedEffect(selection) {
        if (selection != null && question.isBlank()) question = "What does this mean?"
    }

    // Re-estimate twice a second while waiting, even when no output arrives.
    LaunchedEffect(request) {
        while (request != null) {
            now = SystemClock.elapsedRealtime()
            delay(500)
        }
    }

    // A preview is consent for one exact request: drop it if anything changes.
    fun discardPreview() {
        preview?.close()
        preview = null
    }

    fun keepStoppedAnswer() {
        stoppedDraft = progress?.draft?.takeIf { it.isNotBlank() }
        message = WORK_OFFLINE_STOPPED_ANSWER
    }

    LaunchedEffect(blocked) {
        if (!blocked) return@LaunchedEffect
        discardPreview()
        request?.let {
            stoppedByOffline = true
            it.cancel()
        }
    }

    fun review() {
        val chosen = choice ?: return
        if (aiServerBlocked(chosen, workOffline)) return
        val article = target ?: return
        val text = question.trim()
        if (text.isEmpty() || (chosen is ChatChoice.Hosted && model.isBlank())) return
        // What will be sent has to be readable before it is sent; at half
        // height the review is a strip (A54, 2026-12-22).
        onNeedRoom()
        scope.launch {
            busy = true
            message = null
            stoppedDraft = null
            try {
                val library = OfflineLibraryHolder.get(context)
                val history = if (saveHistory) ChatHistoryHolder.get(context) else null
                val thread = conversation?.takeIf { saveHistory && it.target == article }?.threadId
                val compact = compactNext && thread != null
                discardPreview()
                preview = when (chosen) {
                    is ChatChoice.Hosted -> hosted.prepareArticleChat(
                        library, article.project, article.pageId, text, chosen.provider,
                        model.trim(), history, thread, selection, compact,
                    )
                    is ChatChoice.OnDevice -> OnDeviceModelsHolder.get(context).prepareArticleChat(
                        library, article.project, article.pageId, text, history, thread, selection, compact,
                    )
                    is ChatChoice.Local -> {
                        // Reads the server's model list only; nothing is sent yet.
                        val server = localAi.discover(chosen.local.protocol, chosen.local.endpoint)
                        try {
                            localAi.prepareArticleChat(
                                library, article.project, article.pageId, text, server,
                                chosen.local.model, history, thread, selection, compact,
                            )
                        } finally {
                            server.close()
                        }
                    }
                }
                previewQuestion = text
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                message = chatErrorMessage(error)
            } catch (error: LinkageError) {
                message = chatErrorMessage(error)
            } finally {
                busy = false
            }
        }
    }

    fun send() {
        val chat = preview ?: return
        val article = target ?: return
        val chosen = choice ?: return
        if (aiServerBlocked(chosen, workOffline)) return
        stoppedByOffline = false
        stoppedDraft = null
        val asked = previewQuestion
        val destination = chat.destination()
        val chatModel = chat.model()
        val promptChars = chat.promptChars().toLong()
        sentPromptChars = promptChars
        sentMaxOutputChars = chat.maxOutputTokens().toLong() * 4
        timing = ModelTimingPreference.load(context, destination, chatModel)
        progress = null
        startedAt = SystemClock.elapsedRealtime()
        now = startedAt
        request = scope.launch {
            busy = true
            message = null
            try {
                val onProgress: (ChatProgressUpdate) -> Unit = { progress = it }
                val reply = when (chosen) {
                    is ChatChoice.Hosted -> hosted.send(chat, onProgress)
                    is ChatChoice.Local -> localAi.send(chat, onProgress)
                    is ChatChoice.OnDevice -> OnDeviceModelsHolder.get(context).send(chat, onProgress)
                }
                if (chosen is ChatChoice.Hosted) HostedAiModelPreference.save(context, chosen.provider, chatModel)
                progress?.takeIf { it.finished }?.let { done ->
                    val first = done.firstOutputMs?.toLong()
                    val sample = first?.let {
                        ModelTiming.measured(promptChars, it, done.elapsedMs.toLong(), done.outputChars.toLong())
                    }
                    if (sample != null) ModelTimingPreference.record(context, destination, chatModel, sample)
                }
                val current = ChatConversation.forTarget(conversation, article) ?: ChatConversation(article)
                onConversation(current.withReply(reply.answer.toExchange(asked), reply.threadId))
                question = ""
                compactNext = false
                if (selection != null) onClearSelection()
            } catch (error: CancellationException) {
                if (stoppedByOffline) keepStoppedAnswer() else message = chatErrorMessage(ChatException.Cancelled())
                throw error
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                // Rust may stop the request before the screen cancels it.
                if (error is ChatException.WorkingOffline) {
                    keepStoppedAnswer()
                } else {
                    message = chatErrorMessage(error, onDevice = chosen is ChatChoice.OnDevice)
                }
            } finally {
                discardPreview()
                busy = false
                request = null
                progress = null
            }
        }
    }

    // The progress of a request in flight, with its draft unless [withDraft] is false.
    val inFlight: @Composable (withDraft: Boolean) -> Unit = { withDraft ->
        val update = progress
        val elapsed = (now - startedAt).coerceAtLeast(update?.elapsedMs?.toLong() ?: 0)
        val estimate = ResponseEstimate.of(
            timing,
            sentPromptChars,
            sentMaxOutputChars,
            elapsed,
            update?.firstOutputMs?.toLong(),
            update?.outputChars?.toLong() ?: 0,
            update?.finished ?: false,
        )
        ResponseProgress(estimate, elapsed)
        if (withDraft) update?.draft?.takeIf { it.isNotBlank() }?.let { DraftAnswer(it) }
    }

    // A phone on its side: the sheet's rows are fewer, so that the question
    // and its buttons still fit.
    val short = ReaderChrome.isCompact(LocalConfiguration.current.screenHeightDp)
    Column(
        modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp)
            .padding(bottom = if (short) 8.dp else 16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        // The title wraps in its own cell; Close keeps its width beside it.
        Row(verticalAlignment = Alignment.Top) {
            Text(
                if (target != null) "Ask about “${target.title}”" else "Article chat",
                style = MaterialTheme.typography.titleLarge,
                // Lowered, the title keeps to one line so the status shows.
                maxLines = if (compact) 1 else Int.MAX_VALUE,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f).padding(top = 8.dp),
            )
            if (short && !compact && target != null && !choices.isNullOrEmpty()) {
                TextButton(enabled = !busy, onClick = onOpenAiSettings) { Text("AI settings") }
            }
            TextButton(onClick = onClose) { Text("Close") }
        }
        if (target == null) {
            Text("Open an article from your offline pack first, then ask about it here.")
            return@Column
        }
        if (compact) {
            // Peek height: the article stays usable; show only what is happening.
            val last = conversation?.takeIf { it.target == target }?.exchanges?.lastOrNull()
            when {
                request != null -> inFlight(false)
                message != null -> ErrorLine(message!!, maxLines = 2)
                last != null -> Text(
                    last.segments?.joinToString("") { (it as? ChatSegment.Text)?.text ?: "" }?.trim()
                        ?.let { chatMarkdown(it) }
                        ?: AnnotatedString("The article passages do not answer this question."),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodyMedium,
                )
                else -> Text("Drag up to ask about this article.", style = MaterialTheme.typography.bodyMedium)
            }
            return@Column
        }
        if (selection != null) {
            AppCard(modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Selected text" }) {
                Row(modifier = Modifier.padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                    Note(
                        "Asking about: “${selection.take(160)}${if (selection.length > 160) "…" else ""}”",
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(enabled = !busy, onClick = {
                        discardPreview()
                        onClearSelection()
                    }) { Text("Remove") }
                }
            }
        }
        val available = choices
        when {
            // Nothing else until it is known what can answer, so that no
            // other layout flashes by before the setup message.
            available == null -> {
                Note(
                    "Checking AI models…",
                    modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                )
                return@Column
            }
            available.isEmpty() -> {
                // Scrolls if even the whole sheet is too low for it.
                Column(
                    // The padding keeps the button's shadow inside what scrolls.
                    modifier = Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())
                        .padding(bottom = 6.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Text(
                        "Chat needs a model: one downloaded to this phone, a local or LAN model " +
                            "server (such as Ollama), or a hosted AI provider with an API key. " +
                            "Questions and article excerpts you send go to the model you choose.",
                    )
                    PaperButton(onClick = onOpenAiSettings) { Text("Set up in Settings › AI Assistant") }
                }
                return@Column
            }
        }

        // The chat stays open (and is shown again) behind Settings. Its own
        // line under the title, never beside or over it.
        // (In a short window it is beside Close instead.)
        if (!short) LinkButton(enabled = !busy, onClick = onOpenAiSettings) { Text("AI settings") }

        // Everything between the title and the question scrolls, so the
        // question and buttons stay reachable at half height; it follows new content.
        val chat = preview
        val scroll = rememberScrollState()
        val exchangeCount = conversation?.takeIf { it.target == target }?.exchanges?.size ?: 0
        LaunchedEffect(exchangeCount, preview, request, progress?.draft?.length) {
            scroll.animateScrollTo(scroll.maxValue)
        }
        Column(
            modifier = Modifier.fillMaxWidth().weight(1f, fill = false).verticalScroll(scroll)
                .semantics { contentDescription = "Conversation" },
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (available.size > 1) {
                AppCard(modifier = Modifier.fillMaxWidth()) {
                    available.forEachIndexed { index, option ->
                        if (index > 0) HairlineDivider()
                        Row(
                            modifier = Modifier.choiceRow(selected = choice == option, enabled = !busy) {
                                choice = option
                                if (option is ChatChoice.Hosted) model = HostedAiModelPreference.load(context, option.provider)
                                discardPreview()
                            }.padding(horizontal = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            RadioButton(selected = choice == option, onClick = null, colors = appRadioColors())
                            Text(option.label)
                        }
                    }
                }
            }
            when (val chosen = choice) {
                is ChatChoice.Hosted -> OutlinedTextField(
                    value = draft.modelField,
                    onValueChange = {
                        val changed = it.text != model
                        draft.modelField = it.limited(200)
                        // Moving the cursor changes nothing that would be sent.
                        if (changed) discardPreview()
                    },
                    label = { Text("${chosen.provider.label()} model") },
                    singleLine = true,
                    enabled = !busy,
                    shape = FieldShape,
                    colors = appFieldColors(),
                    modifier = Modifier.fillMaxWidth().typingFocus().fieldName("${chosen.provider.label()} model"),
                )
                is ChatChoice.Local -> Note("Model ${chosen.local.model} at ${chosen.local.endpoint}")
                is ChatChoice.OnDevice ->
                    Note("Model ${chosen.modelId} on this phone. Nothing is sent over the network.")
                null -> {}
            }
            val exchanges = conversation?.takeIf { it.target == target }?.exchanges.orEmpty()
            // The introduction is for an empty chat: once a question is in
            // flight the conversation scrolls to its draft, which would leave
            // the row cut off at the top (a 46 dp touch target on CI).
            if (exchanges.isEmpty() && !busy) {
                var aboutOpen by rememberSaveable { mutableStateOf(false) }
                Row(
                    modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                        .clickable(role = Role.Button) {
                            aboutOpen = !aboutOpen
                            if (aboutOpen) onNeedRoom()
                        }
                        .semantics {
                            contentDescription = "About this chat"
                            stateDescription = if (aboutOpen) "Expanded" else "Collapsed"
                        },
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Text("About this chat", style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
                    Icon(
                        if (aboutOpen) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
                        contentDescription = null,
                    )
                }
                if (aboutOpen) {
                    Text(
                        "Answers use only passages from this article and cite them. " +
                            "To ask about specific text, select it in the article and choose " +
                            "“Ask about this”. " +
                            if (saveHistory) "Chats are saved on this device." else
                                "Chats are not saved (History & Saved Content is off), so " +
                                    "earlier questions are not sent with new ones.",
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
            for (exchange in exchanges) ExchangeView(exchange, target, onCitation)
            val threadSaved = conversation?.takeIf { it.target == target }?.threadId != null
            if (saveHistory && threadSaved && exchanges.size >= 2 && chat == null && request == null) {
                if (compactNext) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            "Earlier questions will be summarised with your next one.",
                            style = MaterialTheme.typography.bodySmall,
                            modifier = Modifier.weight(1f),
                        )
                        TextButton(enabled = !busy, onClick = { compactNext = false }) { Text("Undo") }
                    }
                } else {
                    TextButton(enabled = !busy, onClick = { compactNext = true }) {
                        Text("Summarise earlier chat")
                    }
                }
            }


            if (chat != null && request == null) {
                DisclosureCard(chat, previewQuestion)
            }
            if (request != null) {
                inFlight(true)
            } else {
                stoppedDraft?.let { DraftAnswer(it, STOPPED_DRAFT_LABEL) }
            }
        }
        // The question and its buttons stay at the bottom, always in view.
        OutlinedTextField(
            value = draft.questionField,
            onValueChange = {
                val changed = it.text != question
                draft.questionField = it.limited(2000)
                if (changed) discardPreview()
            },
            label = { Text("Question") },
            maxLines = if (short) 2 else 4,
            enabled = !busy,
            shape = FieldShape,
            colors = appFieldColors(),
            modifier = Modifier.fillMaxWidth().typingFocus().fieldName("Question"),
        )
        // Beside the buttons it explains, and not an error.
        if (blocked && request == null) {
            Note(
                WORK_OFFLINE_BLOCKS_CHAT,
                modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            )
        }
        ChatRequestButtons(
            running = request != null,
            reviewed = chat != null,
            canReview = !busy && !blocked && question.isNotBlank() && choice != null &&
                (choice !is ChatChoice.Hosted || model.isNotBlank()),
            onStop = { request?.cancel() },
            onSend = { send() },
            onDiscard = { discardPreview() },
            onReview = { review() },
        )
        // Progress and errors sit by the buttons, always in view: drawn at the
        // end of the scrolling conversation they were out of sight on a short
        // sheet, so a failed review seemed to do nothing (A54, 2026-11-30).
        if (busy && request == null) {
            ThinProgress(null)
        }
        message?.let {
            ErrorLine(it, textModifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite })
        }
        if (request != null) {
            Text("Closing the chat stops the request.", style = MaterialTheme.typography.bodySmall)
        }
    }
}

/** Stop while a request runs; Send or not once reviewed; otherwise Review. */
@Composable
internal fun ChatRequestButtons(
    running: Boolean,
    reviewed: Boolean,
    canReview: Boolean,
    onStop: () -> Unit,
    onSend: () -> Unit,
    onDiscard: () -> Unit,
    onReview: () -> Unit,
) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        when {
            running -> PaperButton(onClick = onStop, icon = AppIcons.Stop) { Text("Stop") }
            reviewed -> {
                AccentButton(onClick = onSend, icon = Icons.AutoMirrored.Filled.Send) { Text("Send") }
                // The height of the button beside it (a main button's).
                PaperButton(onClick = onDiscard, modifier = Modifier.heightIn(min = 54.dp)) { Text("Don't send") }
            }
            else -> InkButton(enabled = canReview, onClick = onReview, icon = AppIcons.Eye) { Text("Review request") }
        }
    }
}

const val DRAFT_LABEL = "Draft – citations not checked yet"

/**
 * The unchecked text of a request in flight. Not a live region: it changes
 * several times a second, and the checked answer is announced instead.
 */
@Composable
private fun DraftAnswer(draft: String, label: String = DRAFT_LABEL) {
    AppCard(modifier = Modifier.fillMaxWidth().heightIn(max = 240.dp)) {
        Column(
            modifier = Modifier.padding(12.dp).verticalScroll(rememberScrollState()),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                label,
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Text(
                chatMarkdown(draft),
                style = MaterialTheme.typography.bodyMedium,
                fontStyle = FontStyle.Italic,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** The progress bar and the time-left line of a request in flight. */
@Composable
private fun ResponseProgress(estimate: ResponseEstimate, elapsedMs: Long) {
    val fraction = estimate.fraction
    if (fraction == null) {
        ThinProgress(null, Modifier.semantics { contentDescription = "Working" })
    } else {
        ThinProgress(
            fraction,
            Modifier.semantics {
                contentDescription = "About ${(fraction * 100).toInt()} percent done"
            },
        )
    }
    val phase = when (estimate.phase) {
        ResponsePhase.READING -> "Reading the passages"
        ResponsePhase.WRITING -> "Writing the answer"
        ResponsePhase.CHECKING -> "Checking citations"
    }
    val left = when {
        estimate.phase == ResponsePhase.CHECKING -> ""
        estimate.remainingMs != null -> " · " + ResponseEstimate.describe(estimate.remainingMs)
        else -> " · estimating time…"
    }
    val seconds = elapsedMs / 1000
    Text(
        "$phase$left (${seconds / 60}:${"%02d".format(seconds % 60)} so far)",
        style = MaterialTheme.typography.bodySmall,
        modifier = Modifier.semantics { liveRegion = LiveRegionMode.Polite },
    )
}

/** The start of a passage, marked when more of it is sent. */
internal fun shortened(passage: String, length: Int = 280): String =
    if (passage.length > length) passage.take(length) + "…" else passage

/**
 * Everything of the article and the earlier conversation that goes with the
 * question, whole, for the request review.
 */
internal fun fullSentText(
    passages: List<ChatPassage>,
    summary: String?,
    toSummarise: List<ChatTurn>,
    prior: List<ChatTurn>,
): List<String> = buildList {
    for (passage in passages) {
        add("${passage.headingPath.joinToString(" › ").ifEmpty { "Introduction" }}: ${passage.excerpt}")
    }
    summary?.let { add("Summary of earlier conversation: $it") }
    for (turn in toSummarise) add("Summarised first: “${turn.question}” — ${turn.answer}")
    for (turn in prior) add("Sent with the question: “${turn.question}” — ${turn.answer}")
}

@Composable
private fun DisclosureCard(chat: ArticleChat, question: String) {
    val passages = chat.passages()
    val prior = chat.priorTurns()
    val selected = chat.selectedPassage()
    val toSummarise = chat.turnsToSummarise()
    var showFull by remember(chat) { mutableStateOf(false) }
    AppCard(modifier = Modifier.fillMaxWidth().semantics { contentDescription = "Request review" }) {
        Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                if (chat.locality() == ChatLocality.ON_DEVICE) {
                    "This stays on this phone: the on-device model (${chat.model()}) will read:"
                } else {
                    "This will be sent to ${chat.destination()}, ${chat.locality().describe()} " +
                        "(model ${chat.model()}):"
                },
                fontWeight = FontWeight.SemiBold,
            )
            Text("Question: “$question”")
            selected?.let {
                val place = it.headingPath.joinToString(" › ").ifEmpty { "Introduction" }
                Text("Your selection is in the passage from $place, which is always included.")
            }
            Text(
                "${passages.size} passage${if (passages.size == 1) "" else "s"} from " +
                    "“${chat.articleTitle()}”, revision ${chat.revisionId()}:",
            )
            for (passage in passages) {
                val place = passage.headingPath.joinToString(" › ").ifEmpty { "Introduction" }
                Text("• $place: ${shortened(passage.excerpt)}", style = MaterialTheme.typography.bodySmall)
            }
            val summarise = chat.summariseTurns().toInt()
            if (summarise > 0) {
                Text(
                    "First, the model will summarise the $summarise oldest earlier " +
                        "exchange${if (summarise == 1) "" else "s"} of this chat" +
                        (if (chat.summary() != null) " with its earlier summary" else "") +
                        ". The summary is saved with the chat and sent in their place, " +
                        "so the conversation fits what the model can read.",
                )
            } else if (chat.summary() != null) {
                Text("Also a summary of the earlier conversation in this chat.")
            }
            if (prior.isNotEmpty()) {
                Text(
                    "Also ${prior.size} earlier question${if (prior.size == 1) "" else "s"} " +
                        "and answer${if (prior.size == 1) "" else "s"} from this chat.",
                )
            }
            LinkButton(onClick = { showFull = !showFull }) {
                Text(if (showFull) "Hide the full text" else "Show the full text that is sent")
            }
            if (showFull) {
                for (part in fullSentText(passages, chat.summary(), toSummarise, prior)) {
                    Text(part, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
}

@Composable
private fun ExchangeView(
    exchange: ChatExchange,
    target: ArticleChatTarget,
    onCitation: (CitationRequest) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        // The question is the reader's own bubble: ink, set in from the start.
        Surface(
            modifier = Modifier.align(Alignment.End).padding(start = 32.dp),
            shape = RoundedCornerShape(18.dp),
            color = MaterialTheme.colorScheme.primary,
            contentColor = MaterialTheme.colorScheme.onPrimary,
        ) {
            Text(exchange.question, modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp))
        }
        AppCard(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                val segments = exchange.segments
                if (segments == null) {
                    Text("The article passages do not answer this question.")
                    return@Column
                }
                Text(
                    chatMarkdown(
                        segments.joinToString("") { segment ->
                            when (segment) {
                                is ChatSegment.Text -> segment.text
                                is ChatSegment.Cite -> " [${segment.citation.number}]"
                            }
                        }.trim(),
                    ),
                )
                for (citation in exchange.citations) {
                    TextButton(
                        onClick = {
                            onCitation(CitationRequest(target, citation.blockId, System.nanoTime()))
                        },
                        modifier = Modifier.semantics {
                            contentDescription =
                                "Show cited passage ${citation.number}, ${citation.place}, in the article"
                        },
                    ) {
                        Text("[${citation.number}] ${citation.place}", style = MaterialTheme.typography.labelLarge)
                    }
                }
            }
        }
    }
}
