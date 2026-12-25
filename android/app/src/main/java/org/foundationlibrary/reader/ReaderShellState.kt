package org.foundationlibrary.reader

/**
 * Presentation-only reader shell state. This does not authorize network access,
 * claim installed offline media, or change the native content trust boundary.
 */
enum class ReaderSettingsCategory(val title: String) {
    GENERAL("General"),
    APPEARANCE_READING("Appearance & Reading"),
    AI_ASSISTANT("AI Assistant"),
    WIKIPEDIA_OFFLINE_DATA("Wikipedia & Offline Data"),
    STORAGE("Storage"),
    HISTORY_SAVED_CONTENT("History & Saved Content"),
    PRIVACY_NETWORK("Privacy & Network"),
    ADVANCED("Advanced"),
    ABOUT("About"),
    ;

    companion object {
        /** The Settings menu's pages: not those with nothing to set yet. */
        val inMenu: List<ReaderSettingsCategory> get() = entries - GENERAL - ADVANCED
    }
}

/**
 * How much of the screen the chat sheet takes (MOB-003). At [PEEK] only its
 * title and status show and the article stays usable; [FULL] covers it.
 */
enum class ChatSheetHeight { PEEK, HALF, FULL }

data class ReaderShellState(
    val offline: Boolean = false,
    val settingsOpen: Boolean = false,
    val actionsOpen: Boolean = false,
    val settingsCategory: ReaderSettingsCategory? = null,
    val chatOpen: Boolean = false,
    val chatHeight: ChatSheetHeight = ChatSheetHeight.HALF,
    /** The pack manager was opened from the reader, so Back returns there. */
    val settingsFromReader: Boolean = false,
) {
    fun toggleActions(): ReaderShellState =
        if (settingsOpen || chatOpen) this else copy(actionsOpen = !actionsOpen)

    fun dismissActions(): ReaderShellState = copy(actionsOpen = false)

    /** Open the chat sheet. Opening it sends nothing; each request is reviewed first. */
    fun showChat(): ReaderShellState =
        if (settingsOpen) this else copy(chatOpen = true, actionsOpen = false, chatHeight = ChatSheetHeight.HALF)

    fun closeChat(): ReaderShellState = copy(chatOpen = false, chatHeight = ChatSheetHeight.HALF)

    /** Resize an open chat sheet (drag, handle tap or accessibility action). */
    fun resizeChat(height: ChatSheetHeight): ReaderShellState =
        if (chatOpen) copy(chatHeight = height) else this

    /** The article is hidden from accessibility only when the sheet covers it. */
    val readerCovered: Boolean get() = actionsOpen || (chatShown && chatHeight == ChatSheetHeight.FULL)

    fun withOffline(enabled: Boolean): ReaderShellState =
        copy(offline = enabled, actionsOpen = false)

    /** Settings covers an open chat, which is shown again on return. */
    fun showSettings(): ReaderShellState =
        copy(settingsOpen = true, settingsCategory = null, actionsOpen = false, settingsFromReader = false)

    /**
     * Straight from the reader to the pack manager (the images notice and the
     * offline copy sheet), with no Settings menu in between.
     */
    fun showPackManager(): ReaderShellState = copy(
        settingsOpen = true,
        settingsCategory = ReaderSettingsCategory.WIKIPEDIA_OFFLINE_DATA,
        actionsOpen = false,
        settingsFromReader = true,
    )

    /** The chat sheet is on screen (open and not under Settings). */
    val chatShown: Boolean get() = chatOpen && !settingsOpen

    /** Leave Settings for the reader (and any chat it covered). */
    fun closeSettings(): ReaderShellState =
        copy(settingsOpen = false, settingsCategory = null, settingsFromReader = false)

    fun openSettingsCategory(category: ReaderSettingsCategory): ReaderShellState =
        if (!settingsOpen) this else copy(settingsCategory = category, actionsOpen = false)

    fun back(): ReaderShellState = when {
        settingsFromReader && settingsOpen -> closeSettings()
        settingsCategory != null -> copy(settingsCategory = null)
        settingsOpen -> copy(settingsOpen = false)
        // Back closes an open chat at any height. The lowered (peek) sheet
        // is reached by dragging or by following a citation, not by Back.
        chatOpen -> closeChat()
        actionsOpen -> copy(actionsOpen = false)
        else -> this
    }

    companion object {
        /**
         * The state after the activity is recreated. Expanded actions are not
         * restored. An open chat is, from [ChatSession]: it is held in memory,
         * so after process death it is closed.
         */
        fun restore(
            offline: Boolean,
            settingsOpen: Boolean,
            categoryName: String? = null,
            chatOpen: Boolean = false,
            chatHeight: ChatSheetHeight = ChatSheetHeight.HALF,
            settingsFromReader: Boolean = false,
        ): ReaderShellState = ReaderShellState(
            offline = offline,
            chatOpen = chatOpen,
            chatHeight = if (chatOpen) chatHeight else ChatSheetHeight.HALF,
            settingsOpen = settingsOpen,
            settingsFromReader = settingsOpen && settingsFromReader,
            settingsCategory = if (settingsOpen) {
                ReaderSettingsCategory.entries.firstOrNull { it.name == categoryName }
            } else {
                null
            },
        )
    }
}

/**
 * Versioned, non-secret Android setting. Unknown/corrupt values are treated as
 * offline rather than unexpectedly permitting future network-capable readers
 * to fetch content. A missing setting defaults to online-first.
 */
internal data class ReaderOfflineUpdate(val offline: Boolean, val saved: Boolean)

internal object ReaderOfflinePreference {
    const val FILE = "foundation_reader_settings"
    const val KEY = "work_offline"
    private const val ONLINE = "v1:online"
    private const val OFFLINE = "v1:offline"

    fun encode(offline: Boolean): String = if (offline) OFFLINE else ONLINE

    fun decode(value: String?): Boolean = when (value) {
        null, ONLINE -> false
        OFFLINE -> true
        else -> true
    }

    /**
     * A failed write must never allow a requested online transition. Retain
     * offline mode until the preference can be committed successfully.
     */
    fun update(requestedOffline: Boolean, persist: (String) -> Boolean): ReaderOfflineUpdate {
        val saved = try {
            persist(encode(requestedOffline))
        } catch (_: RuntimeException) {
            false
        }
        return ReaderOfflineUpdate(offline = if (saved) requestedOffline else true, saved = saved)
    }
}

/**
 * Privacy-sensitive Android consent preference. Missing, malformed and future
 * values must never silently opt the user into recording reading history.
 * This does not implement history storage or authorize a network request.
 */
internal data class ReaderHistoryConsentUpdate(val enabled: Boolean, val saved: Boolean)

internal object ReaderHistoryPreference {
    const val KEY = "save_reading_history"
    private const val ENABLED = "v1:enabled"
    private const val DISABLED = "v1:disabled"

    fun encode(enabled: Boolean): String = if (enabled) ENABLED else DISABLED

    fun decode(value: String?): Boolean = value == ENABLED

    /**
     * Commit consent before presenting it as enabled. A failed opt-in never
     * authorizes recording; a failed revocation disables the current session
     * and must be reported because a previous durable choice may remain.
     */
    fun update(requested: Boolean, persist: (String) -> Boolean): ReaderHistoryConsentUpdate {
        val saved = try {
            persist(encode(requested))
        } catch (_: RuntimeException) {
            false
        }
        return ReaderHistoryConsentUpdate(enabled = saved && requested, saved = saved)
    }
}
