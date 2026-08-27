import { useCallback, useEffect, useRef, useState } from "preact/hooks";
import {
  cancelRun,
  finishRun,
  sendMessage,
  subscribeToRun,
  updateNativeSession,
} from "../api";
import type {
  BatonConversation,
  EventPayload,
  NormalizedEvent,
} from "../types";
import { FolderIcon, HighFiveMark, Spinner } from "./Icons";

interface ChatMessage {
  role: "user" | "assistant";
  content: string;
}

interface ToolActivity {
  id: string;
  tool: string;
  summary: string;
  detail: string | null;
  status: "running" | "completed";
  exitCode?: number | null;
}

interface UsageInfo {
  inputTokens?: number | null;
  outputTokens?: number | null;
  costUsd?: number | null;
}

interface ChatProps {
  conversation: BatonConversation;
  runId: string | null;
  onConversationUpdated: (conversation: BatonConversation) => void;
}

export function Chat({ conversation, runId: initialRunId, onConversationUpdated }: ChatProps) {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [toolActivities, setToolActivities] = useState<ToolActivity[]>([]);
  const [usage, setUsage] = useState<UsageInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [isRunning, setIsRunning] = useState(initialRunId !== null);
  const [runId, setRunId] = useState<string | null>(initialRunId);
  const [composer, setComposer] = useState("");
  const [reasoning, setReasoning] = useState<string | null>(null);

  const scrollRef = useRef<HTMLDivElement>(null);
  const unlistenRef = useRef<(() => void) | null>(null);
  const assistantBufferRef = useRef<string>("");

  // Auto-scroll to bottom when messages or tool activities change.
  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messages, toolActivities, isRunning, reasoning]);

  // Subscribe to events for the current run.
  useEffect(() => {
    if (!runId) return;
    // Clean up previous subscription.
    if (unlistenRef.current) {
      unlistenRef.current();
      unlistenRef.current = null;
    }

    let cancelled = false;
    subscribeToRun(runId, (payload: EventPayload) => {
      if (cancelled) return;
      handleEvent(payload.event);
    }).then((unlisten) => {
      if (cancelled) {
        unlisten();
      } else {
        unlistenRef.current = unlisten;
      }
    });

    return () => {
      cancelled = true;
      if (unlistenRef.current) {
        unlistenRef.current();
        unlistenRef.current = null;
      }
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [runId]);

  const flushAssistantBuffer = useCallback(() => {
    const buffered = assistantBufferRef.current;
    if (buffered) {
      assistantBufferRef.current = "";
      setMessages((prev) => {
        const last = prev[prev.length - 1];
        if (last && last.role === "assistant") {
          return [...prev.slice(0, -1), { role: "assistant", content: buffered }];
        }
        return [...prev, { role: "assistant", content: buffered }];
      });
    }
  }, []);

  const handleEvent = useCallback(
    (event: NormalizedEvent) => {
      switch (event.type) {
        case "sessionCreated":
          if (event.nativeSessionId) {
            void updateNativeSession(conversation.id, event.nativeSessionId);
            onConversationUpdated({
              ...conversation,
              nativeSessionId: event.nativeSessionId,
            });
          }
          break;
        case "assistantMessage":
          assistantBufferRef.current += event.content;
          // Flush on each chunk — Codex sends complete messages per item.
          flushAssistantBuffer();
          break;
        case "reasoningStatus":
          setReasoning(event.text);
          break;
        case "commandStarted":
          setReasoning(null);
          setToolActivities((prev) => [
            ...prev,
            {
              id: `${prev.length}`,
              tool: "command",
              summary: event.command,
              detail: null,
              status: "running",
            },
          ]);
          break;
        case "commandCompleted":
          setToolActivities((prev) =>
            prev.map((act, i) =>
              i === prev.length - 1 && act.tool === "command"
                ? {
                    ...act,
                    status: "completed",
                    exitCode: event.exitCode,
                    summary: event.command,
                    detail: event.summary,
                  }
                : act,
            ),
          );
          break;
        case "fileChanged":
          setReasoning(null);
          setToolActivities((prev) => [
            ...prev,
            {
              id: `${prev.length}`,
              tool: "file",
              summary: event.path,
              detail: [
                event.added != null ? `+${event.added}` : null,
                event.removed != null ? `-${event.removed}` : null,
              ]
                .filter(Boolean)
                .join(" "),
              status: "completed",
            },
          ]);
          break;
        case "fileRead":
          setReasoning(null);
          setToolActivities((prev) => [
            ...prev,
            {
              id: `${prev.length}`,
              tool: "read",
              summary: event.path,
              detail: null,
              status: "completed",
            },
          ]);
          break;
        case "toolCallStarted":
          setToolActivities((prev) => [
            ...prev,
            {
              id: `${prev.length}`,
              tool: event.tool,
              summary: event.summary,
              detail: null,
              status: "running",
            },
          ]);
          break;
        case "toolCallCompleted":
          setToolActivities((prev) =>
            prev.map((act, i) =>
              i === prev.length - 1
                ? {
                    ...act,
                    status: "completed",
                    detail: event.detail,
                  }
                : act,
            ),
          );
          break;
        case "usage":
          setUsage({
            inputTokens: event.inputTokens,
            outputTokens: event.outputTokens,
            costUsd: event.costUsd,
          });
          break;
        case "error":
          setError(event.message);
          setReasoning(null);
          break;
        case "turnCompleted":
          flushAssistantBuffer();
          setReasoning(null);
          setIsRunning(false);
          setRunId(null);
          void finishRun(
            conversation.id,
            error ? "error" : "idle",
          );
          break;
      }
    },
    [conversation, error, flushAssistantBuffer, onConversationUpdated],
  );

  const handleSend = useCallback(async () => {
    const prompt = composer.trim();
    if (!prompt || isRunning) return;

    setError(null);
    setReasoning(null);
    setComposer("");
    setMessages((prev) => [...prev, { role: "user", content: prompt }]);

    try {
      const handle = await sendMessage({
        conversationId: conversation.id,
        prompt,
      });
      setRunId(handle.runId);
      setIsRunning(true);
      onConversationUpdated(handle.conversation);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setError(msg);
      setIsRunning(false);
    }
  }, [composer, conversation, isRunning, onConversationUpdated]);

  const handleStop = useCallback(async () => {
    if (!runId) return;
    try {
      await cancelRun(runId);
    } catch {
      // Ignore — the process may have already exited.
    }
    setIsRunning(false);
    setRunId(null);
    setReasoning(null);
    flushAssistantBuffer();
  }, [runId, flushAssistantBuffer]);

  const handleKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void handleSend();
    }
  };

  return (
    <section class="chat-surface" aria-label="对话">
      <header class="chat-header">
        <div class="chat-header-info">
          <h2>{conversation.title}</h2>
          <span class="chat-cwd">
            <FolderIcon size={13} /> {conversation.workingDirectory}
          </span>
        </div>
        {usage && (
          <div class="chat-usage">
            {usage.inputTokens != null && <span>↑{usage.inputTokens}</span>}
            {usage.outputTokens != null && <span>↓{usage.outputTokens}</span>}
            {usage.costUsd != null && (
              <span>${usage.costUsd.toFixed(4)}</span>
            )}
          </div>
        )}
      </header>

      <div class="chat-scroll" ref={scrollRef}>
        {messages.length === 0 && toolActivities.length === 0 && !isRunning && (
          <div class="chat-empty">
            <span class="empty-mark"><HighFiveMark size={30} /></span>
            <h2>开始对话</h2>
            <p>在下方输入消息，Codex 会在当前工作目录中工作。</p>
          </div>
        )}

        {messages.map((msg, i) => (
          <div key={i} class={`chat-message is-${msg.role}`}>
            <div class="message-role">{msg.role === "user" ? "你" : "Codex"}</div>
            <div class="message-content">{msg.content}</div>
          </div>
        ))}

        {reasoning && (
          <div class="chat-reasoning">
            <Spinner /> <span>{reasoning}</span>
          </div>
        )}

        {toolActivities.map((act) => (
          <ToolCard key={act.id} activity={act} />
        ))}

        {error && (
          <div class="chat-error">
            <strong>出错了</strong>
            <span>{error}</span>
          </div>
        )}
      </div>

      <footer class="chat-composer">
        <textarea
          value={composer}
          placeholder={isRunning ? "Codex 正在工作…" : "输入消息（Enter 发送，Shift+Enter 换行）"}
          disabled={isRunning}
          onKeyDown={handleKeyDown}
          onInput={(e) => setComposer(e.currentTarget.value)}
          rows={1}
        />
        {isRunning ? (
          <button class="stop-button" type="button" onClick={() => void handleStop()}>
            停止
          </button>
        ) : (
          <button
            class="send-button"
            type="button"
            disabled={!composer.trim()}
            onClick={() => void handleSend()}
          >
            发送
          </button>
        )}
      </footer>
    </section>
  );
}

function ToolCard({ activity }: { activity: ToolActivity }) {
  const icon = activity.tool === "command" ? "▶" : activity.tool === "file" ? "✎" : activity.tool === "read" ? "📖" : "🔧";
  const label =
    activity.tool === "command"
      ? "命令"
      : activity.tool === "file"
        ? "编辑"
        : activity.tool === "read"
          ? "读取"
          : activity.tool;
  return (
    <div class={`tool-card is-${activity.status}`}>
      <span class="tool-icon" aria-hidden="true">{icon}</span>
      <div class="tool-body">
        <span class="tool-label">{label}</span>
        <code class="tool-summary">{activity.summary}</code>
        {activity.detail && <span class="tool-detail">{activity.detail}</span>}
        {activity.status === "running" && <Spinner />}
        {activity.status === "completed" && activity.exitCode != null && (
          <span class={`tool-exit ${activity.exitCode === 0 ? "is-ok" : "is-fail"}`}>
            exit {activity.exitCode}
          </span>
        )}
      </div>
    </div>
  );
}
