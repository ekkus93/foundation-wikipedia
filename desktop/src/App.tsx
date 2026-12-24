import { LibraryUpgradeBanner } from "./LibraryUpgradeBanner.tsx";
import { useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import AiAssistantSettings from "./AiAssistantSettings";
import HostedAiSettings from "./HostedAiSettings";
import { AboutSettings, AdvancedSettings, GeneralSettings, PrivacySettings, StorageSettings } from "./SettingsPages";
import OfflinePacksSettings from "./OfflinePacksSettings";
import type { RepairAction } from "./packAvailability";
import OfflineArticlePanel from "./OfflineArticlePanel";
import PackBuilder from "./PackBuilder";
import { keepFocus, escapeCancels, useReturnFocus } from "./focus";
import ReaderChatHistory from "./ReaderChatHistory";
import ArticleChat from "./ArticleChat";
import type { ChatExchange } from "./packChat";
import OnlineReader, { type ReaderArticleContext, type ReaderCitationRequest, type ReaderOpenPageRequest } from "./OnlineReader";
import { invoke } from "@tauri-apps/api/core";
import { parseReaderSavedPanel, type ReaderBookmark, type ReaderVisit } from "./readerResponse";
import { MAX_READER_TABS, adjacentReaderTabId, addReaderTab, canCloseReaderTab, closeReaderTab, initialReaderTabs, selectReaderTab, titleReaderTab } from "./readerTabs";
import { READER_ACTIONS, type ReaderAction } from "./readerActions";
import { SETTINGS_SECTIONS, type SettingsSection } from "./settingsSections";
import { THEMES, isTheme, type Theme } from "./theme";
import { TEXT_SIZE_OPTIONS, WIDTH_OPTIONS, parseReaderLayout, type ReaderTextSize, type ReaderWidth } from "./readerLayout";
import { ReaderOfflineMode, WorkOfflineContext, syncNativeWorkOffline } from "./readerOfflineMode";
import { ReaderPersonalDataSession } from "./readerPersonalDataSession";
import { ReaderLatestPreferenceWriter } from "./readerLatestPreferenceWriter";
import { ReaderBookmarkInFlight } from "./readerBookmarkInFlight";
import { bookmarkSavedText, savedPageLabel, savedPageName } from "./bookmarkSavedText";
import { ReaderPrivacyGenerationMonitor } from "./readerPrivacyGeneration";
import { readWithLegacy } from "./legacyStorage";

export default function App() {
  const [expanded, setExpanded] = useState(false);
  const [chatOpen, setChatOpen] = useState(false);
  const [offlinePanelOpen, setOfflinePanelOpen] = useState(false);
  /** Counts requests to open the chat, so each one moves focus into it. */
  const [chatFocus, setChatFocus] = useState(0);
  // UX-002: each article's conversation is kept while the chat is closed.
  const [conversations, setConversations] = useState<Map<string, { exchanges: ChatExchange[]; threadId: number | null }>>(() => new Map());
  const [chatHistoryVersion, setChatHistoryVersion] = useState(0);
  const [selections, setSelections] = useState<Map<number, string>>(() => new Map());
  const [citationRequest, setCitationRequest] = useState<(ReaderCitationRequest & { tabId: number }) | null>(null);
  const [, setArticleVersion] = useState(0);
  const [readerTabs, setReaderTabs] = useState(initialReaderTabs);
  const [readerSessionId, setReaderSessionId] = useState(0);
  // A single offline switch is shared by every existing and future tab.
  const [offlineMode] = useState(() => {
    try {
      return new ReaderOfflineMode(window.localStorage);
    } catch {
      return new ReaderOfflineMode();
    }
  });
  const workOffline = useSyncExternalStore(offlineMode.subscribe, offlineMode.getSnapshot, offlineMode.getSnapshot);
  // The native network gate stops requests already in flight when this turns on.
  useEffect(() => syncNativeWorkOffline(offlineMode, (offline) => invoke<void>("set_work_offline", { offline })), [offlineMode]);
  const [message, setMessage] = useState<string | null>(null);
  const [savedBookmarks, setSavedBookmarks] = useState<ReaderBookmark[]>([]);
  const [recentVisits, setRecentVisits] = useState<ReaderVisit[]>([]);
  const [historyEnabled, setHistoryEnabled] = useState<boolean | null>(null);
  const [historyBusy, setHistoryBusy] = useState(false);
  const [confirmClearHistory, setConfirmClearHistory] = useState(false);
  const [bookmarkOpen, setBookmarkOpen] = useState<(ReaderOpenPageRequest & { tabId: number }) | null>(null);
  const [savedBusy, setSavedBusy] = useState(false);
  const [savedError, setSavedError] = useState<string | null>(null);
  const [savedResult, setSavedResult] = useState<string | null>(null);
  const [confirmClearReading, setConfirmClearReading] = useState(false);
  const clearHistoryOpener = useRef<HTMLButtonElement>(null);
  const clearReadingOpener = useRef<HTMLButtonElement>(null);
  useReturnFocus(confirmClearHistory, clearHistoryOpener, !savedBusy && !historyBusy);
  useReturnFocus(confirmClearReading, clearReadingOpener, !savedBusy);
  const [themeError, setThemeError] = useState<string | null>(null);
  const [textSize, setTextSize] = useState<ReaderTextSize>("standard");
  const [readingWidth, setReadingWidth] = useState<ReaderWidth>("standard");
  const [layoutError, setLayoutError] = useState<string | null>(null);
  const [layoutBusy, setLayoutBusy] = useState(false);
  const [destination, setDestination] = useState<"article" | "settings" | "builder">("article");
  const [settingsSection, setSettingsSection] = useState<SettingsSection | null>(null);
  /** An image-volume repair chosen in an article's banner (REM-014). */
  const [packRepair, setPackRepair] = useState<{ id: number; action: RepairAction } | null>(null);
  const [theme, setTheme] = useState<Theme>(() => {
    try {
      const saved = readWithLegacy(window.localStorage, "foundation-library.theme", "foundation-wikipedia.theme", isTheme);
      return isTheme(saved) ? saved : "system";
    } catch {
      return "system";
    }
  });
  const pendingTabFocusRef = useRef<number | null>(null);
  const tabScrollRef = useRef(new Map<number, number>());
  const tabArticleRef = useRef(new Map<number, ReaderArticleContext>());
  const bookmarkInFlightRef = useRef(new ReaderBookmarkInFlight());
  const personalDataSessionRef = useRef(new ReaderPersonalDataSession());
  const privacyGenerationMonitorRef = useRef(new ReaderPrivacyGenerationMonitor());
  const nextBookmarkOpenId = useRef(1);
  const returnFocusRef = useRef(false);
  const settingsBackRef = useRef<HTMLButtonElement>(null);
  const hubRef = useRef<HTMLDivElement>(null);
  const mainActionRef = useRef<HTMLButtonElement>(null);
  const firstActionRef = useRef<HTMLButtonElement>(null);
  const themeChoiceRevision = useRef(0);
  const themeWriteQueueRef = useRef(new ReaderLatestPreferenceWriter<Theme>());
  const layoutChoiceRevision = useRef(0);

  // A second desktop process can revoke consent or clear reading data while
  // this window is visible. Reconcile on focus, visibility and a bounded
  // visible-window poll; no background/hidden-window SQLite polling.
  useEffect(() => {
    let active = true;
    let latestRequest = 0;
    let inFlight = false;
    function reconcile() {
      if (!active || inFlight) return;
      inFlight = true;
      const request = ++latestRequest;
      void invoke<string>("sync_reader_privacy_generation").then((generation) => {
        if (!active || request !== latestRequest) return;
        const session = personalDataSessionRef.current;
        // A local reset may be in flight. Never acknowledge an external
        // generation while we cannot invalidate the corresponding UI state.
        if (privacyGenerationMonitorRef.current.observe(generation, session.canWrite()) !== "changed") return;
        if (!session.beginReset()) return;
        // The old IPC may never settle; allow a new bookmark after reset.
        // Its late finally must not unlock a newer request.
        bookmarkInFlightRef.current.invalidate();
        try {
          tabScrollRef.current.clear();
          tabArticleRef.current.clear();
          setChatOpen(false);
          setBookmarkOpen(null);
          setReaderTabs(initialReaderTabs());
          setReaderSessionId((id) => id + 1);
          setSavedBookmarks([]);
          setRecentVisits([]);
          setHistoryEnabled(null);
          // Old IPC completions are now session-stale and must not leave
          // loading controls permanently disabled while fresh data reloads.
          setSavedBusy(false);
          setHistoryBusy(false);
          setSavedError(null);
          setConfirmClearHistory(false);
          setConfirmClearReading(false);
          setSavedResult(null);
          setMessage("Reading data changed in another application window; old article previews were cleared.");
        } finally {
          session.finishReset();
        }
      }).catch(() => {
        // Standalone browser preview has no native SQLite state.
      }).finally(() => { inFlight = false; });
    }
    function onVisibilityChange() {
      if (document.visibilityState === "visible") reconcile();
    }
    reconcile();
    window.addEventListener("focus", reconcile);
    document.addEventListener("visibilitychange", onVisibilityChange);
    // A visible but unfocused window must not retain deleted personal data
    // indefinitely. Do not overlap native SQLite reads when one is delayed.
    const poll = window.setInterval(() => {
      if (document.visibilityState === "visible") reconcile();
    }, 5000);
    return () => {
      active = false;
      window.clearInterval(poll);
      window.removeEventListener("focus", reconcile);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, []);

  // SQLite is authoritative when available; preserve the existing browser
  // preference as a fallback for the standalone Vite development shell.
  useEffect(() => {
    let active = true;
    const revision = themeChoiceRevision.current;
    void invoke<string | null>("read_reader_theme")
      .then((saved) => {
        if (active && revision === themeChoiceRevision.current && isTheme(saved)) setTheme(saved);
      }).catch(() => {
        // The standalone browser preview has no native backend.
      });
    return () => { active = false; };
  }, []);

  function chooseTheme(choice: Theme) {
    themeChoiceRevision.current += 1;
    setTheme(choice);
    setThemeError(null);
    // Serialize theme writes: an older IPC must not persist after a newer choice.
    // Only the most recent choice can report a persistence failure.
    void themeWriteQueueRef.current.submit(
      choice,
      (value) => invoke<void>("set_reader_theme", { theme: value }),
      () => setThemeError("Theme applies in this session, but could not be saved to the private settings database."),
    );
  }

  useEffect(() => {
    let active = true;
    const revision = layoutChoiceRevision.current;
    void invoke<unknown>("read_reader_layout")
      .then(parseReaderLayout)
      .then(([size, width]) => {
        if (!active || layoutChoiceRevision.current !== revision) return;
        setTextSize(size);
        setReadingWidth(width);
      }).catch(() => {
        // Browser-only Vite preview has no native private database.
      });
    return () => { active = false; };
  }, []);

  async function chooseTextSize(value: ReaderTextSize) {
    if (layoutBusy) return;
    layoutChoiceRevision.current += 1;
    setLayoutBusy(true);
    setLayoutError(null);
    setTextSize(value);
    try {
      await invoke<void>("set_reader_text_size", { textSize: value });
    } catch {
      setLayoutError("Text size changed for this session, but could not be saved.");
    } finally {
      setLayoutBusy(false);
    }
  }

  async function chooseReadingWidth(value: ReaderWidth) {
    if (layoutBusy) return;
    layoutChoiceRevision.current += 1;
    setLayoutBusy(true);
    setLayoutError(null);
    setReadingWidth(value);
    try {
      await invoke<void>("set_reader_width", { readingWidth: value });
    } catch {
      setLayoutError("Reading width changed for this session, but could not be saved.");
    } finally {
      setLayoutBusy(false);
    }
  }

  useEffect(() => {
    if (!expanded) return;

    // Put keyboard users on the nearest action when opening the speed dial.
    firstActionRef.current?.focus();

    function onEscape(event: KeyboardEvent) {
      if (event.key === "Escape") {
        setExpanded(false);
        mainActionRef.current?.focus();
      }
    }
    function onOutsidePointer(event: PointerEvent) {
      if (!hubRef.current?.contains(event.target as Node)) {
        setExpanded(false);
      }
    }

    // Clicks inside the sandboxed article frame never reach this document,
    // but they move focus out of the hub (as Tab past the last action does).
    function onFocusOut(event: FocusEvent) {
      const next = event.relatedTarget as Node | null;
      if (!next || !hubRef.current?.contains(next)) setExpanded(false);
    }
    const hub = hubRef.current;

    document.addEventListener("keydown", onEscape);
    document.addEventListener("pointerdown", onOutsidePointer);
    hub?.addEventListener("focusout", onFocusOut);
    return () => {
      document.removeEventListener("keydown", onEscape);
      document.removeEventListener("pointerdown", onOutsidePointer);
      hub?.removeEventListener("focusout", onFocusOut);
    };
  }, [expanded]);

  useEffect(() => {
    document.documentElement.dataset.theme = theme;
    try {
      window.localStorage.setItem("foundation-library.theme", theme);
    } catch {
      // The preference remains usable for this session when storage is denied.
    }
  }, [theme]);

  useEffect(() => {
    if (chatFocus > 0) document.querySelector<HTMLElement>(".reader-chat-history")?.focus();
  }, [chatFocus]);

  // A closed tab may contain the focused Close button. Move focus to a
  // surviving article tab after React commits the replacement DOM.
  useLayoutEffect(() => {
    const id = pendingTabFocusRef.current;
    if (id === null) return;
    pendingTabFocusRef.current = null;
    const target = document.querySelector<HTMLButtonElement>(`button[data-reader-tab-id="${id}"]`);
    target?.focus();
  }, [readerTabs]);

  // Restore the outer reading position after switching tabs or returning from Settings.
  // The sandboxed iframe has its own scroll state and is deliberately not given
  // allow-same-origin merely to inspect its internal scroll offset.
  useLayoutEffect(() => {
    if (destination === "article") {
      window.scrollTo(0, tabScrollRef.current.get(readerTabs.activeId) ?? 0);
    }
  }, [destination, readerTabs.activeId]);

  useEffect(() => {
    if (destination === "settings") settingsBackRef.current?.focus();

    if (destination === "article" && returnFocusRef.current) {
      mainActionRef.current?.focus();
      returnFocusRef.current = false;
    }
  }, [destination, settingsSection]);


  useEffect(() => {
    if (destination !== "settings" || settingsSection !== "History & Saved Content") return;
    let active = true;
    const revision = personalDataSessionRef.current.snapshot();
    setSavedBusy(true);
    setSavedError(null);
    void invoke<unknown>("read_reader_saved_panel").then(parseReaderSavedPanel)
      .then(([bookmarks, enabled, visits]) => {
      if (!active || !personalDataSessionRef.current.accepts(revision)) return;
      setSavedBookmarks(bookmarks);
      setHistoryEnabled(enabled);
      setRecentVisits(visits);
    }).catch(() => {
      if (active && personalDataSessionRef.current.accepts(revision)) setSavedError("Saved pages or reading history is unavailable.");
    }).finally(() => { if (active && personalDataSessionRef.current.accepts(revision)) setSavedBusy(false); });
    return () => { active = false; };
  }, [destination, settingsSection, readerSessionId]);

  async function changeHistoryEnabled(enabled: boolean) {
    const session = personalDataSessionRef.current;
    if (savedBusy || historyBusy || historyEnabled === null || !session.canWrite()) return;
    const revision = session.snapshot();
    setHistoryBusy(true);
    setSavedError(null);
    try {
      await invoke<void>("set_reader_history_enabled", { enabled });
      // A second process may have reset privacy state while IPC was pending.
      if (!session.accepts(revision)) return;
      setHistoryEnabled(enabled);
      setSavedResult(enabled ? "Visit history enabled for future article navigation." :
        "Visit history disabled. Previously saved visits remain until deleted.");
    } catch {
      if (session.accepts(revision)) setSavedError("History preference was not changed.");
    } finally {
      if (session.accepts(revision)) setHistoryBusy(false);
    }
  }

  async function clearVisitHistory() {
    const session = personalDataSessionRef.current;
    if (!confirmClearHistory || savedBusy || historyBusy || !session.canWrite()) return;
    const revision = session.snapshot();
    setHistoryBusy(true);
    setSavedError(null);
    try {
      await invoke<number>("clear_reader_history");
      if (!session.accepts(revision)) return;
      setRecentVisits([]);
      setConfirmClearHistory(false);
      setSavedResult("Saved visit history deleted. Bookmarks and installed packs are unchanged.");
    } catch {
      if (session.accepts(revision)) setSavedError("Unable to clear visit history.");
    } finally {
      if (session.accepts(revision)) setHistoryBusy(false);
    }
  }

  async function removeSavedBookmark(project: string, pageId: number) {
    const session = personalDataSessionRef.current;
    if (savedBusy || !session.canWrite()) return;
    const revision = session.snapshot();
    setSavedBusy(true);
    setSavedError(null);
    try {
      await invoke<boolean>("remove_reader_bookmark", { project, pageId });
      if (!session.accepts(revision)) return;
      setSavedBookmarks((rows) => rows.filter(([p, id]) => p !== project || id !== pageId));
    } catch {
      if (session.accepts(revision)) setSavedError("Unable to remove the saved bookmark.");
    } finally {
      if (session.accepts(revision)) setSavedBusy(false);
    }
  }

  function openSavedBookmark(project: string, pageId: number) {
    if (!personalDataSessionRef.current.canWrite()) return;
    // The bookmark list has already been validated at the native IPC boundary.
    // Route the request to the current tab and let its reader enforce offline mode.
    setBookmarkOpen({ id: nextBookmarkOpenId.current++, tabId: readerTabs.activeId, project, pageId });
    setSettingsSection(null);
    setDestination("article");
    setMessage(null);
  }

  async function clearPersonalReadingData() {
    if (!confirmClearReading || savedBusy || !personalDataSessionRef.current.beginReset()) return;
    bookmarkInFlightRef.current.invalidate();
    setSavedBusy(true);
    setSavedError(null);
    setSavedResult(null);
    try {
      await invoke<void>("clear_reader_personal_data");
      setSavedBookmarks([]);
      setRecentVisits([]);
      // The reset invalidates pending preference requests. A fresh saved-state
      // load will recover the authoritative consent value from SQLite.
      setHistoryEnabled(null);
      // Purge mounted article previews and Back/Forward state, not only SQLite.
      tabScrollRef.current.clear();
      tabArticleRef.current.clear();
      setBookmarkOpen(null);
      setReaderTabs(initialReaderTabs());
      setReaderSessionId((id) => id + 1);
      setMessage(null);
      setSavedResult("Saved reading data and in-session article previews were cleared. Installed packs and settings remain unchanged.");
      setConfirmClearReading(false);
    } catch {
      setSavedError("Unable to delete personal reading data. No successful deletion was confirmed.");
    } finally {
      personalDataSessionRef.current.finishReset();
      // A pre-reset history preference/clear may still be pending, but its
      // completion is now session-stale and will not release this busy flag.
      setHistoryBusy(false);
      setSavedBusy(false);
    }
  }

  function rememberTabScroll() {
    tabScrollRef.current.set(readerTabs.activeId, window.scrollY);
  }

  function selectTab(id: number) {
    rememberTabScroll();
    setReaderTabs((state) => selectReaderTab(state, id));
  }

  function addTab() {
    rememberTabScroll();
    setReaderTabs(addReaderTab);
  }

  function closeTab(id: number) {
    // Closing the sole tab (or a stale ID) must not discard its live reader
    // context, scroll position or open conversation.
    if (!canCloseReaderTab(readerTabs, id)) return;
    rememberTabScroll();
    pendingTabFocusRef.current = closeReaderTab(readerTabs, id).activeId;
    tabScrollRef.current.delete(id);
    tabArticleRef.current.delete(id);
    if (id === readerTabs.activeId) setChatOpen(false);
    setReaderTabs((state) => closeReaderTab(state, id));
  }

  function leaveSettings() {
    setConfirmClearReading(false);
    setConfirmClearHistory(false);
    if (settingsSection !== null) {
      setSettingsSection(null);
    } else {
      returnFocusRef.current = true;
      setDestination("article");
    }
  }

  function activate(action: ReaderAction) {
    setExpanded(false);
    mainActionRef.current?.focus();
    if (action === "Chat") {
      if (!tabArticleRef.current.has(readerTabs.activeId)) {
        setMessage("Open a Wikipedia article to view saved conversations for its exact revision.");
      } else {
        setMessage(null);
        setChatOpen(true);
        setChatFocus((count) => count + 1);
      }
    } else if (action === "Settings") {
      rememberTabScroll();
      setSettingsSection(null);
      setDestination("settings");
      setMessage(null);
    } else if (action === "Bookmark") {
      const session = personalDataSessionRef.current;
      const current = tabArticleRef.current.get(readerTabs.activeId);
      if (!session.canWrite()) {
        setMessage("Personal reading data is being cleared. Try bookmarking afterward.");
      } else if (!current) {
        setMessage("Open a Wikipedia article before bookmarking it.");
      } else {
        const operation = bookmarkInFlightRef.current.begin();
        if (operation === null) return;
        const revision = session.snapshot();
        void invoke<boolean>("toggle_reader_bookmark", { project: current.project, pageId: current.pageId, revisionId: current.revisionId, title: current.title })
          .then((saved) => {
            if (session.accepts(revision)) setMessage(saved
              ? "Page bookmark saved. It opens the newest available revision of this page."
              : "Page bookmark removed.");
          })
          .catch(() => {
            if (session.accepts(revision)) setMessage("Bookmark storage unavailable; no offline content was changed.");
          })
          .finally(() => { bookmarkInFlightRef.current.finish(operation); });
      }
    } else if (action === "Offline") {
      if (!tabArticleRef.current.has(readerTabs.activeId)) {
        setMessage("Open a Wikipedia article to save it offline. Work offline is in the reader below.");
      } else {
        setMessage(null);
        setOfflinePanelOpen(true);
      }
    } else {
      setMessage(`${action} is not implemented yet. This screen is a development shell.`);
    }
  }

  return (
    <WorkOfflineContext.Provider value={workOffline}>
    <div className="shell">
      <header className="topbar">
        <div className="brand"><span aria-hidden="true" className="brandmark">FL</span><span>
          <strong>Foundation Library</strong><small>Independent reader for Wikipedia articles · preview</small>
        </span></div>
        <span className="search-hint">Search Wikipedia in the reader below</span>
        <span className="status">Development preview</span>
        {/* PUI-001: Pack Builder is a top-level area, not part of Settings. */}
        <button type="button" className="builder-entry" aria-pressed={destination === "builder"}
          onClick={() => {
            if (destination === "builder") {
              returnFocusRef.current = true;
              setDestination("article");
            } else {
              if (destination === "article") rememberTabScroll();
              setOfflinePanelOpen(false);
              setExpanded(false);
              setDestination("builder");
            }
          }}>{destination === "builder" ? "← Reader" : "Pack Builder"}</button>
      </header>
      <LibraryUpgradeBanner />
      {destination === "builder" && <main className="builder-view" aria-label="Pack Builder" ref={keepFocus}>
        <PackBuilder onClose={() => { returnFocusRef.current = true; setDestination("article"); }} />
      </main>}
      <div className="columns" hidden={destination !== "article"}>
        <nav className="contents" aria-label="Contents">
          <strong>Contents</strong>
          <a href="#overview">Overview</a>
          <a href="#roadmap">Development</a>
        </nav>
        <main>
          <p className="eyebrow">FOUNDATION LIBRARY</p>
          <h1 id="overview">Foundation Library preview</h1>
          <nav className="reader-tabs" role="tablist" aria-label="Open article tabs" onKeyDown={(event) => {
            if (!(event.target instanceof HTMLButtonElement)) return;
            const idText = event.target.dataset.readerTabId;
            if (!idText) return; // Close and New tab buttons keep native keyboard behavior.
            const targetId = adjacentReaderTabId(readerTabs, Number(idText), event.key);
            if (targetId === null) return;
            event.preventDefault();
            selectTab(targetId);
            const target = event.currentTarget.querySelector<HTMLButtonElement>(
              `button[data-reader-tab-id="${targetId}"]`,
            );
            target?.focus();
          }}>
            {readerTabs.tabs.map((tab) => (
              <div className="reader-tab" key={tab.id}>
                <button type="button" role="tab" id={`reader-tab-${tab.id}`} aria-controls={`reader-panel-${tab.id}`} aria-selected={readerTabs.activeId === tab.id} tabIndex={readerTabs.activeId === tab.id ? 0 : -1} data-reader-tab-id={tab.id}
                  onClick={() => selectTab(tab.id)}>
                  {tab.title}
                </button>
                <button type="button" aria-label={`Close tab ${tab.id}: ${tab.title}`}
                  disabled={readerTabs.tabs.length === 1}
                  onClick={() => closeTab(tab.id)}>×</button>
              </div>
            ))}
            <button type="button" disabled={readerTabs.tabs.length >= MAX_READER_TABS}
              onClick={addTab}>+ New tab</button>
          </nav>
          {readerTabs.tabs.map((tab) => (
            <section key={`${readerSessionId}:${tab.id}`} role="tabpanel" id={`reader-panel-${tab.id}`} aria-labelledby={`reader-tab-${tab.id}`} tabIndex={0} ref={keepFocus}
              hidden={readerTabs.activeId !== tab.id}>
              <OnlineReader offlineMode={offlineMode} onRepair={(action) => {
                  setPackRepair((previous) => ({ id: (previous?.id ?? 0) + 1, action }));
                  rememberTabScroll();
                  setSettingsSection("Wikipedia & Offline Data");
                  setDestination("settings");
                }} textSize={textSize} readingWidth={readingWidth} theme={theme} bookmarkRequest={bookmarkOpen?.tabId === tab.id ? bookmarkOpen : null}
                citationRequest={citationRequest?.tabId === tab.id ? citationRequest : null}
                onSelection={(text) => setSelections((previous) => {
                  if ((previous.get(tab.id) ?? "") === text) return previous;
                  const next = new Map(previous);
                  if (text) next.set(tab.id, text); else next.delete(tab.id);
                  return next;
                })}
                onArticleChange={(title, context) => {
                const previous = tabArticleRef.current.get(tab.id);
                if (context) tabArticleRef.current.set(tab.id, context);
                else tabArticleRef.current.delete(tab.id);
                if (previous?.project !== context?.project || previous?.pageId !== context?.pageId ||
                    previous?.revisionId !== context?.revisionId) setArticleVersion((value) => value + 1);
                setReaderTabs((state) => titleReaderTab(state, tab.id, title));
              }} />
            </section>
          ))}
          <h2 id="roadmap">Under development</h2>
          <p>Official pack downloads and some settings are still in development on the desktop.</p>
        </main>
      </div>
      {destination === "settings" && <main className="settings-view" aria-label="Settings" ref={keepFocus}>

        <button className="settings-back" ref={settingsBackRef} onClick={leaveSettings}>
          ← {settingsSection === null ? "Return to article" : "All settings"}
        </button>
        <h1>{settingsSection ?? "Settings"}</h1>
        {settingsSection !== null && <nav className="settings-rail" aria-label="Settings categories">
          {SETTINGS_SECTIONS.map((section) => <button key={section} type="button"
            aria-current={section === settingsSection ? "page" : undefined}
            onClick={() => setSettingsSection(section)}>{section}</button>)}
        </nav>}
        {settingsSection === null ? <nav className="settings-sections" aria-label="Settings sections">
          {SETTINGS_SECTIONS.map((section) => <button key={section} onClick={() => setSettingsSection(section)}>{section} →</button>)}
        </nav> : settingsSection === "Appearance & Reading" ? <fieldset className="theme-choice">
          <legend>Color theme</legend>
          {THEMES.map((choice) => <label key={choice}>
            <input type="radio" name="color-theme" value={choice} checked={theme === choice} onChange={() => chooseTheme(choice)} />
            {choice === "system" ? "Use system setting" : choice === "light" ? "Light" : "Dark"}
          </label>)}
          {themeError && <p role="alert">{themeError}</p>}
          <fieldset className="reading-layout-choice">
            <legend>Article text size</legend>
            {TEXT_SIZE_OPTIONS.map((size) => <label key={size}>
              <input type="radio" name="article-text-size" checked={textSize === size}
                disabled={layoutBusy} onChange={() => void chooseTextSize(size)} />
              {size === "standard" ? "Standard" : size === "small" ? "Small" : "Large"}
            </label>)}
          </fieldset>
          <fieldset className="reading-layout-choice">
            <legend>Article line width</legend>
            {WIDTH_OPTIONS.map((width) => <label key={width}>
              <input type="radio" name="article-reading-width" checked={readingWidth === width}
                disabled={layoutBusy} onChange={() => void chooseReadingWidth(width)} />
              {width === "standard" ? "Standard" : width === "narrow" ? "Narrow" : "Wide"}
            </label>)}
          </fieldset>
          <p>These preferences affect the isolated article preview. Changing them may reset its in-frame scroll position.</p>
          {layoutError && <p role="alert">{layoutError}</p>}
        </fieldset> : settingsSection === "History & Saved Content" ? <section aria-label="Saved page bookmarks">
          <p>Saved Wikipedia page identities only. Bookmarks do not install article text or images for offline use.</p>
          {savedBusy && <p role="status">Loading saved bookmarks…</p>}
          {savedError && <p role="alert">{savedError}</p>}
          {savedResult && <p role="status">{savedResult}</p>}
          {!savedBusy && !savedError && savedBookmarks.length === 0 && <p>No saved pages.</p>}
          <ul>{savedBookmarks.map(([project, pageId, revisionId, savedAt, title]) => <li key={project + ":" + pageId}>
            {savedPageLabel(project, pageId, title)} · saved revision {revisionId}{bookmarkSavedText(savedAt) ? ` · ${bookmarkSavedText(savedAt)}` : ""}{" "}
            <button type="button" disabled={savedBusy}
              aria-label={`Open latest available article for ${savedPageName(project, pageId, title)}`}
              onClick={() => openSavedBookmark(project, pageId)}>Open latest</button>{" "}
            <button type="button" disabled={savedBusy}
              aria-label={`Remove bookmark for ${savedPageName(project, pageId, title)}`}
              onClick={() => void removeSavedBookmark(project, pageId)}>Remove</button>
          </li>)}</ul>
          <p>“Open latest” opens the newest revision available: from live Wikipedia when online, or from the active installed pack when Work offline is on. Bookmarks keep working when a pack is updated to a newer snapshot.</p>
          <h2>Visit history</h2>
          <label><input type="checkbox" checked={historyEnabled === true}
            disabled={savedBusy || historyBusy || historyEnabled === null}
            onChange={(event) => void changeHistoryEnabled(event.target.checked)} />
            Save article visits on this device (off by default)</label>
          <p>Disabling history stops future recording; existing visits remain until cleared.
            Saved visits contain edition, page ID, title, revision and visit time only.</p>
          {!savedBusy && recentVisits.length === 0 && <p>No recorded visits.</p>}
          <ul>{recentVisits.map(([project, pageId, revisionId, visitedAt, title], index) =>
            <li key={index}>{savedPageLabel(project, pageId, title)} · revision {revisionId} · {new Date(visitedAt * 1000).toLocaleString()}{" "}
              <button type="button" disabled={savedBusy || historyBusy}
                onClick={() => openSavedBookmark(project, pageId)}>Open latest</button>
            </li>)}</ul>
          {!confirmClearHistory ? (
            <button type="button" disabled={savedBusy || historyBusy || recentVisits.length === 0}
              onClick={() => setConfirmClearHistory(true)} ref={clearHistoryOpener}>Clear visit history…</button>
          ) : (
            <div role="group" aria-label="Confirm visit history deletion"
              onKeyDown={escapeCancels(() => setConfirmClearHistory(false), savedBusy || historyBusy)}>
              <p>Permanently delete recorded visits? Bookmarks and installed packs will remain.</p>
              <button type="button" disabled={savedBusy || historyBusy}
                onClick={() => void clearVisitHistory()}>Yes, clear visit history</button>
              <button type="button" disabled={savedBusy || historyBusy} autoFocus onClick={() => setConfirmClearHistory(false)}>Cancel</button>
            </div>
          )}
          {!confirmClearReading ? (
            <button type="button" disabled={savedBusy} ref={clearReadingOpener} onClick={() => {
              setSavedResult(null);
              setConfirmClearReading(true);
            }}>Delete personal reading data…</button>
          ) : (
            <div role="group" aria-label="Confirm permanent reading data deletion"
              onKeyDown={escapeCancels(() => setConfirmClearReading(false), savedBusy)}>
              <p>Delete all bookmarks, saved reading positions, visit history and article chats? This cannot be undone. Installed packs and other settings will not be deleted.</p>
              <button type="button" disabled={savedBusy} onClick={() => void clearPersonalReadingData()}>Yes, delete reading data</button>
              <button type="button" disabled={savedBusy} autoFocus onClick={() => setConfirmClearReading(false)}>Cancel</button>
            </div>
          )}
        </section> : settingsSection === "AI Assistant" ? <><AiAssistantSettings offlineMode={offlineMode} /><HostedAiSettings offlineMode={offlineMode} /></>
        : settingsSection === "Wikipedia & Offline Data" ? <OfflinePacksSettings repairRequest={packRepair} />
        : settingsSection === "General" ? <GeneralSettings />
        : settingsSection === "Storage" ? <StorageSettings onOpenPacks={() => setSettingsSection("Wikipedia & Offline Data")} />
        : settingsSection === "Privacy & Network" ? <PrivacySettings offlineMode={offlineMode} onOpenHistory={() => setSettingsSection("History & Saved Content")} />
        : settingsSection === "Advanced" ? <AdvancedSettings />
        : <AboutSettings />}
      </main>}
      {chatOpen && (() => {
        const article = tabArticleRef.current.get(readerTabs.activeId);
        // Keep the same floating panel mounted while Settings is the temporary
        // destination, preserving its minimized, moved and resized state.
        return article ? <div hidden={destination !== "article"}>
          <ReaderChatHistory
            key={`${readerSessionId}:${readerTabs.activeId}:${article.project}:${article.pageId}:${article.revisionId}`}
            article={article} onClose={() => {
              setChatOpen(false);
              mainActionRef.current?.focus();
            }} historyVersion={chatHistoryVersion} chat={(() => {
              const key = `${article.project}:${article.pageId}:${article.revisionId}`;
              const tabId = readerTabs.activeId;
              const conversation = conversations.get(key);
              return <ArticleChat article={article} exchanges={conversation?.exchanges ?? []}
                threadId={conversation?.threadId ?? null}
                onExchange={(exchange, threadId) => {
                  setConversations((previous) => new Map(previous).set(key, {
                    exchanges: [...(previous.get(key)?.exchanges ?? []), exchange], threadId,
                  }));
                  if (threadId !== null) setChatHistoryVersion((value) => value + 1);
                }}
                selection={selections.get(tabId) ?? null}
                onClearSelection={() => setSelections((previous) => {
                  const next = new Map(previous);
                  next.delete(tabId);
                  return next;
                })}
                onCitation={(passage) => setCitationRequest((previous) => ({
                  id: (previous?.id ?? 0) + 1, tabId, project: article.project, pageId: article.pageId,
                  revisionId: article.revisionId, blockId: passage.blockId,
                }))} />;
            })()} />
        </div> : null;
      })()}
      {offlinePanelOpen && destination === "article" && (() => {
        const article = tabArticleRef.current.get(readerTabs.activeId);
        return article ? <OfflineArticlePanel article={article} offlineMode={offlineMode}
          onClose={() => { setOfflinePanelOpen(false); mainActionRef.current?.focus(); }}
          onManagePacks={() => {
            setOfflinePanelOpen(false);
            rememberTabScroll();
            setSettingsSection("Wikipedia & Offline Data");
            setDestination("settings");
          }} /> : null;
      })()}
      {destination === "article" && message && <div className="notice" role="status">
        {message}<button aria-label="Dismiss notice" onClick={() => setMessage(null)}>×</button>
      </div>}
      {destination === "article" && <div className="hub" ref={hubRef}>
        {expanded && <div className="speed-dial" role="group" aria-label="Reader actions" id="reader-action-menu">
          {READER_ACTIONS.map((action, index) => <button key={action} ref={index === 0 ? firstActionRef : undefined} onClick={() => activate(action)}>{action}</button>)}
        </div>}
        <button className="fab" ref={mainActionRef}
          aria-label={expanded ? "Close reader actions" : "Open reader actions"}
          aria-expanded={expanded}
          aria-controls={expanded ? "reader-action-menu" : undefined}
          onClick={() => setExpanded(!expanded)}>{expanded ? "×" : "✦"}</button>
      </div>}
    </div>
    </WorkOfflineContext.Provider>
  );
}
