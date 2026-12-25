import { useContext, useEffect, useRef, useState } from "react";
import { AI_SERVER_BLOCKED, WorkOfflineContext, aiServerAllowed } from "./readerOfflineMode";
import { chatTextWithMath } from "./chatMath";
import { escapeCancels, focusOnMount, useReturnFocus } from "./focus";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  DRAFT_LABEL, numberCitations, parseChatPreview, parseChatProgress, parseChatReply,
  shortened, type ChatExchange, type ChatPassage, type ChatPreview, type ChatTurn,
} from "./packChat";
import type { ReaderArticleContext } from "./OnlineReader";
import { HOSTED_LABELS, HOSTED_PROVIDERS, loadHostedModels, type HostedProviderId } from "./hostedModels";

/** A model the user set up: the active local profile or a hosted provider. */
interface ChatChoice {
  provider: "local" | HostedProviderId;
  model: string | null;
  label: string;
}

/** Choices available now; never includes a provider without a saved key. */
async function loadChoices(): Promise<ChatChoice[]> {
  const choices: ChatChoice[] = [];
  try {
    const profiles = await invoke<{ active?: unknown; profiles?: unknown }>("read_local_ai_profiles");
    const active = typeof profiles?.active === "string" ? profiles.active : null;
    const profile = Array.isArray(profiles?.profiles)
      ? (profiles.profiles as Array<Record<string, unknown>>).find((item) => item?.name === active) : undefined;
    if (active && profile && typeof profile.model === "string") {
      choices.push({ provider: "local", model: null, label: `${profile.model} (local, profile ${active})` });
    }
  } catch {
    // No local profile store yet.
  }
  const models = loadHostedModels();
  for (const provider of HOSTED_PROVIDERS) {
    const model = models[provider];
    if (!model) continue;
    try {
      if (await invoke<boolean>("hosted_ai_key_configured", { provider }) === true) {
        choices.push({ provider, model, label: `${HOSTED_LABELS[provider]} ${model} (internet)` });
      }
    } catch {
      // Secure storage unavailable: the provider is not offered.
    }
  }
  return choices;
}

function SentTurns({ label, turns }: { label: string; turns: ChatTurn[] }) {
  return <>{turns.map((turn, index) => <p key={index}>
    {label}: “{turn.question}” — {turn.answer}</p>)}</>;
}

/**
 * UX-002 grounded chat about the current installed-pack article. The user
 * reviews exactly what will be sent (destination, model, passages) before
 * anything leaves the app; the answer's citations open the cited passage of
 * the same revision in the reader.
 */
export default function ArticleChat({ article, exchanges, threadId, onExchange, selection, onClearSelection, onCitation }: {
  article: ReaderArticleContext;
  exchanges: ChatExchange[];
  /** The saved conversation this chat continues, if any. */
  threadId: number | null;
  onExchange: (exchange: ChatExchange, threadId: number | null) => void;
  selection: string | null;
  onClearSelection: () => void;
  onCitation: (passage: ChatPassage) => void;
}) {
  const [question, setQuestion] = useState("");
  const [preview, setPreview] = useState<ChatPreview | null>(null);
  const [sending, setSending] = useState<number | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [choices, setChoices] = useState<ChatChoice[] | null>(null);
  const [choiceIndex, setChoiceIndex] = useState(0);
  const sendingRef = useRef<number | null>(null);
  const reviewButton = useRef<HTMLButtonElement>(null);
  useReturnFocus(preview !== null || sending !== null, reviewButton, !busy);
  sendingRef.current = sending;

  useEffect(() => {
    if (selection && !question.trim()) setQuestion("What does this mean?");
  }, [selection]);

  useEffect(() => {
    let current = true;
    void loadChoices().then((loaded) => {
      if (current) setChoices(loaded);
    });
    return () => { current = false; };
  }, []);
  const choice = choices?.[choiceIndex] ?? null;
  const offline = useContext(WorkOfflineContext);
  const blockedOffline = choice !== null && !aiServerAllowed(offline);
  /** The unfinished answer of a request the switch stopped; never saved. */
  const [stopped, setStopped] = useState<string | null>(null);
  const offlineRef = useRef(offline);
  offlineRef.current = offline;
  const draftRef = useRef(draft);
  draftRef.current = draft;

  // Turning Work offline on drops a review and stops the request in flight.
  useEffect(() => {
    if (!offline) return;
    if (preview) cancelReview(preview);
    if (sendingRef.current !== null) void invoke("cancel_pack_chat", { id: sendingRef.current });
  }, [offline]);

  useEffect(() => {
    let stop: (() => void) | null = null;
    let cancelled = false;
    void listen<unknown>("pack-chat-progress", (event) => {
      const progress = parseChatProgress(event.payload);
      if (progress && progress.id === sendingRef.current) setDraft(progress.draft);
    }).then((unlisten) => {
      if (cancelled) unlisten();
      else stop = unlisten;
    });
    return () => {
      cancelled = true;
      stop?.();
    };
  }, []);

  if (article.source !== "pack") {
    return <section className="article-chat" aria-label="Ask about this article">
      <p>Chat answers questions from an article's own text, which needs the article from an installed pack.
        Turn on <em>Work offline</em> and open the article from an installed pack.</p>
    </section>;
  }

  function cancelReview(pending: ChatPreview) {
    void invoke("cancel_pack_chat", { id: pending.id });
    setPreview(null);
    setMessage("Nothing was sent.");
  }

  async function review() {
    setBusy(true);
    setMessage(null);
    try {
      if (!choice) throw new Error("Set up a local or hosted model in Settings › AI Assistant first.");
      if (blockedOffline) throw new Error(AI_SERVER_BLOCKED);
      setStopped(null);
      setPreview(parseChatPreview(await invoke<unknown>("prepare_pack_chat", {
        project: article.project, pageId: article.pageId, question, selection,
        provider: choice.provider, model: choice.model, threadId,
      })));
    } catch (error) {
      setMessage(String(error));
    } finally {
      setBusy(false);
    }
  }

  async function send(pending: ChatPreview) {
    if (!aiServerAllowed(offline)) {
      setMessage(AI_SERVER_BLOCKED);
      return;
    }
    const asked = question.trim();
    setPreview(null);
    setSending(pending.id);
    setDraft(null);
    setMessage(null);
    setStopped(null);
    try {
      const reply = parseChatReply(await invoke<unknown>("send_pack_chat", { id: pending.id }));
      onExchange({ question: asked, answer: reply.answer }, reply.threadId ?? threadId);
      setQuestion("");
      if (selection) onClearSelection();
    } catch (error) {
      if (offlineRef.current) {
        setStopped(draftRef.current);
        setMessage("Stopped: Work offline was turned on.");
      } else {
        setMessage(String(error));
      }
    } finally {
      setSending(null);
      setDraft(null);
    }
  }

  return <section className="article-chat" aria-label="Ask about this article">
    <ol className="article-chat-exchanges" aria-label="Conversation">
      {exchanges.map((exchange, index) => {
        if (exchange.answer.kind !== "supported") {
          return <li key={index}><p className="article-chat-question">{exchange.question}</p>
            <p>The article passages do not answer this question.</p></li>;
        }
        const { segments, citations } = numberCitations(exchange.answer.parts);
        return <li key={index}>
          <p className="article-chat-question">{exchange.question}</p>
          <p>{segments.map((segment, part) => segment.kind === "text" ? <span key={part}>{chatTextWithMath(segment.text)}</span>
            : <sup key={part}>[{segment.number}]</sup>)}</p>
          <div className="article-chat-citations">
            {citations.map(({ number, passage }) => <button type="button" key={number}
              aria-label={`[${number}] ${passage.headingPath.join(" › ") || "Introduction"}: show cited passage, ${passage.excerpt.slice(0, 80)}`}
              onClick={() => onCitation(passage)}>[{number}] {passage.headingPath.join(" › ") || "Introduction"}</button>)}
          </div>
        </li>;
      })}
    </ol>
    {sending !== null && <div className="article-chat-draft" aria-live="polite">
      <p className="article-chat-draft-label">{DRAFT_LABEL}</p>
      <p>{draft ? chatTextWithMath(draft) : "Waiting for the model…"}</p>
      <button type="button" onClick={() => void invoke("cancel_pack_chat", { id: sending })}>Stop</button>
    </div>}
    {stopped && sending === null && <div className="article-chat-draft">
      <p className="article-chat-draft-label">Stopped, unfinished – citations not checked</p>
      <p>{chatTextWithMath(stopped)}</p>
    </div>}
    {message && <p role="status">{message}</p>}
    {selection && <p className="article-chat-selection">Asking about: “{selection.slice(0, 200)}{selection.length > 200 ? "…" : ""}”
      <button type="button" onClick={onClearSelection} aria-label="Stop asking about the selection">×</button></p>}
    {preview ? <div className="article-chat-review" role="group" aria-label="Request review" ref={focusOnMount}
      onKeyDown={escapeCancels(() => cancelReview(preview))}>
      <p><strong>This will be sent to {preview.destination}, on {preview.locality === "this device" ? "this device" : preview.locality === "local network" ? "your local network" : "the internet"} (model {preview.model}, {preview.locality === "internet" ? "provider" : "profile"} {preview.profile}):</strong></p>
      {preview.locality === "internet" && <p className="article-chat-internet">This request goes over the internet to {preview.profile}, a company outside this app.</p>}
      <p>Question: “{question.trim()}”</p>
      {preview.selectedPassage && <p>Your selection is in the passage from {preview.selectedPassage.headingPath.join(" › ") || "Introduction"}, which is always included.</p>}
      <p>{preview.passages.length} passage{preview.passages.length === 1 ? "" : "s"} from “{preview.articleTitle}”, revision {preview.revisionId}:</p>
      <ul>{preview.passages.map((passage) => <li key={passage.blockId}>
        {passage.headingPath.join(" › ") || "Introduction"}: {shortened(passage.excerpt)}</li>)}</ul>
      {preview.turnsToSummarise.length > 0 && <p>First, the model will summarise the {preview.turnsToSummarise.length} oldest
        earlier exchange{preview.turnsToSummarise.length === 1 ? "" : "s"} of this chat. The summary is saved with the chat and
        sent in their place.</p>}
      {preview.summary !== null && <p>Also a summary of the earlier conversation in this chat.</p>}
      {preview.priorTurns.length > 0 && <p>Also {preview.priorTurns.length} earlier
        question{preview.priorTurns.length === 1 ? " and answer" : "s and answers"} from this chat.</p>}
      <details className="article-chat-full">
        <summary>Show the full text that is sent</summary>
        {preview.passages.map((passage) => <p key={passage.blockId}>
          {passage.headingPath.join(" › ") || "Introduction"}: {passage.excerpt}</p>)}
        {preview.summary !== null && <p>Summary of earlier conversation: {preview.summary}</p>}
        <SentTurns label="Summarised first" turns={preview.turnsToSummarise} />
        <SentTurns label="Sent with the question" turns={preview.priorTurns} />
      </details>
      <p className="article-chat-note">{preview.saved
        ? "A supported answer and this question will be saved in your private history on this device."
        : "This conversation will not be saved: reading history is off (Settings › History & Saved Content)."}</p>
      <button type="button" disabled={!aiServerAllowed(offline)} onClick={() => void send(preview)}>Send</button>
      <button type="button" onClick={() => cancelReview(preview)}>Cancel</button>
    </div> : sending === null && <form onSubmit={(event) => { event.preventDefault(); void review(); }}>
      {choices !== null && choices.length === 0 && <p>No model is set up. Add a local model or a hosted provider's key and model in Settings › AI Assistant.</p>}
      {choices !== null && choices.length > 0 && <label htmlFor="article-chat-provider">Ask
        <select id="article-chat-provider" value={choiceIndex} onChange={(event) => setChoiceIndex(Number(event.target.value))}>
          {choices.map((option, index) => <option key={option.provider} value={index}>{option.label}</option>)}
        </select>
      </label>}
      {choice && choice.provider !== "local" && <p className="article-chat-note">This sends your question and article passages over the internet to {HOSTED_LABELS[choice.provider]}. You will see exactly what is sent before it goes.</p>}
      <label htmlFor="article-chat-question">Question</label>
      <textarea id="article-chat-question" value={question} maxLength={2000} rows={3}
        onChange={(event) => setQuestion(event.target.value)} />
      {blockedOffline && <p className="article-chat-note" role="status">{AI_SERVER_BLOCKED} The switch is in Settings › Privacy &amp; Network.</p>}
      <button type="submit" ref={reviewButton} disabled={busy || !question.trim() || !choice || blockedOffline}>Review request</button>
      <p className="article-chat-note">Your question and the article text are not sent until you review the request and choose Send.</p>
    </form>}
  </section>;
}
