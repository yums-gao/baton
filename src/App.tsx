import { useCallback, useEffect, useMemo, useRef, useState } from "preact/hooks";
import {
  chatSupportedAgents,
  createHandoff,
  launchHandoff,
  listConversations,
  revealHandoff,
  scanSessions,
} from "./api";
import {
  ArrowIcon,
  CheckIcon,
  CloseIcon,
  CopyIcon,
  FolderIcon,
  HighFiveMark,
  RefreshIcon,
  SearchIcon,
  SettingsIcon,
  WarningIcon,
} from "./components/Icons";
import { Chat } from "./components/Chat";
import { NewChatDialog } from "./components/NewChatDialog";
import type {
  AgentInfo,
  BatonConversation,
  ConversationHandle,
  HandoffMode,
  HandoffResult,
  ProviderId,
  ScanResult,
} from "./types";
import appIconUrl from "../src-tauri/icons/icon.svg";
import "./App.css";

const isMac = /Mac|iPhone|iPad/.test(navigator.platform);

const providerOrder: ProviderId[] = [
  "codex",
  "claude",
  "pi",
  "opencode",
  "kiro",
  "cursor",
  "devin",
  "agy",
];

const providerDetails: Record<
  ProviderId,
  { name: string; short: string; tone: string }
> = {
  codex: { name: "Codex", short: "CX", tone: "blue" },
  claude: { name: "Claude Code", short: "CL", tone: "orange" },
  pi: { name: "Pi", short: "π", tone: "violet" },
  opencode: { name: "OpenCode", short: "OC", tone: "green" },
  kiro: { name: "Kiro CLI", short: "KI", tone: "pink" },
  cursor: { name: "Cursor Agent", short: "CU", tone: "gray" },
  devin: { name: "Devin", short: "DV", tone: "teal" },
  agy: { name: "AGY", short: "AG", tone: "indigo" },
};

type HandoffPhase =
  | "idle"
  | "preparing"
  | "launching"
  | "success"
  | "failure";

function errorMessage(error: unknown) {
  if (error instanceof Error) return error.message;
  if (typeof error === "string") return error;
  return "发生了未知错误";
}

function relativeTime(timestamp: number) {
  const delta = Math.max(0, Date.now() - timestamp);
  const minute = 60_000;
  const hour = 60 * minute;
  const day = 24 * hour;
  if (delta < minute) return "刚刚";
  if (delta < hour) return `${Math.floor(delta / minute)} 分钟前`;
  if (delta < day) return `${Math.floor(delta / hour)} 小时前`;
  if (delta < day * 7) return `${Math.floor(delta / day)} 天前`;
  return new Intl.DateTimeFormat("zh-CN", {
    month: "short",
    day: "numeric",
  }).format(timestamp);
}

function formatSize(bytes: number | null) {
  if (bytes == null) return null;
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function shortWorkspace(workspace: string | null) {
  if (!workspace) return "工作区未知";
  const parts = workspace.split(/[\\/]/).filter(Boolean);
  if (parts.length < 2) return workspace;
  return `…/${parts.slice(-2).join("/")}`;
}

function sessionElementId(key: string) {
  return `session-${encodeURIComponent(key)}`;
}

function ProviderBadge({ provider, size = "regular" }: {
  provider: ProviderId;
  size?: "small" | "regular";
}) {
  const detail = providerDetails[provider];
  return (
    <span class={`provider-badge provider-${detail.tone} is-${size}`} aria-hidden="true">
      {detail.short}
    </span>
  );
}

function Spinner() {
  return <span class="spinner" aria-hidden="true" />;
}

export default function App() {
  const [scan, setScan] = useState<ScanResult | null>(null);
  const [scanError, setScanError] = useState<string | null>(null);
  const [isScanning, setIsScanning] = useState(true);
  const [query, setQuery] = useState("");
  const [providerFilter, setProviderFilter] = useState<ProviderId | null>(null);
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [target, setTarget] = useState<ProviderId | null>(null);
  const [mode, setMode] = useState<HandoffMode>("compact");
  const [phase, setPhase] = useState<HandoffPhase>("idle");
  const [handoff, setHandoff] = useState<HandoffResult | null>(null);
  const [handoffError, setHandoffError] = useState<string | null>(null);
  const [liveMessage, setLiveMessage] = useState("正在扫描本地会话");
  const [showSpinner, setShowSpinner] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsKeyboardOpen, setSettingsKeyboardOpen] = useState(false);
  const [copyLabel, setCopyLabel] = useState("复制启动命令");
  const [successMotion, setSuccessMotion] = useState(false);
  const [conversations, setConversations] = useState<BatonConversation[]>([]);
  const [chatAgents, setChatAgents] = useState<ProviderId[]>([]);
  const [newChatOpen, setNewChatOpen] = useState(false);
  const [activeChat, setActiveChat] = useState<{
    conversation: BatonConversation;
    runId: string | null;
  } | null>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const dialogRef = useRef<HTMLDialogElement>(null);
  const operationIdRef = useRef(0);
  const activeOperationRef = useRef<number | null>(null);
  const copyResetRef = useRef<number | null>(null);

  const selected = useMemo(
    () => scan?.sessions.find((session) => session.key === selectedKey) ?? null,
    [scan, selectedKey],
  );

  const installedTargets = useMemo(
    () => new Set(scan?.agents.filter((agent) => agent.installed).map((agent) => agent.id)),
    [scan],
  );

  const presentProviders = useMemo(() => {
    if (!scan) return [];
    const seen = new Set(scan.sessions.map((session) => session.provider));
    return providerOrder.filter((provider) => seen.has(provider));
  }, [scan]);

  const visibleSessions = useMemo(() => {
    if (!scan) return [];
    const term = query.trim().toLocaleLowerCase();
    return scan.sessions.filter((session) => {
      if (providerFilter && session.provider !== providerFilter) return false;
      if (!term) return true;
      return [
        session.title,
        session.workspace ?? "",
        session.branch ?? "",
        providerDetails[session.provider].name,
      ].some((value) => value.toLocaleLowerCase().includes(term));
    });
  }, [providerFilter, query, scan]);

  const canHandoff = Boolean(
    selected &&
    selected.workspace &&
    target &&
    target !== selected.provider &&
    installedTargets.has(target),
  );

  const handoffBusy = phase === "preparing" || phase === "launching";

  const focusSession = useCallback((key: string) => {
    window.requestAnimationFrame(() => {
      document.getElementById(sessionElementId(key))?.focus({ preventScroll: true });
    });
  }, []);

  const doScan = useCallback(async () => {
    if (activeOperationRef.current !== null) return;
    setIsScanning(true);
    setScanError(null);
    setLiveMessage(scan ? "正在刷新本地会话" : "正在扫描本地会话");
    try {
      const next = await scanSessions();
      setScan(next);
      setSelectedKey((current) =>
        next.sessions.some((session) => session.key === current)
          ? current
          : (next.sessions[0]?.key ?? null),
      );
      setProviderFilter((current) =>
        current && next.sessions.some((session) => session.provider === current)
          ? current
          : null,
      );
      setLiveMessage(
        next.sessions.length > 0
          ? `已找到 ${next.sessions.length} 个本地会话`
          : "没有找到本地会话",
      );
    } catch (error) {
      const message = errorMessage(error);
      setScanError(message);
      setLiveMessage(`扫描失败：${message}`);
    } finally {
      setIsScanning(false);
    }
  }, [scan]);

  useEffect(() => {
    void doScan();
    // Initial discovery runs once; explicit refreshes use the toolbar action.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Load Baton conversations and chat-supported agents on mount.
  useEffect(() => {
    void (async () => {
      try {
        const [convs, agents] = await Promise.all([
          listConversations(),
          chatSupportedAgents(),
        ]);
        setConversations(convs);
        setChatAgents(agents);
      } catch {
        // Non-fatal — the handoff view still works without chat.
      }
    })();
  }, []);

  useEffect(() => {
    const busy = isScanning || phase === "preparing" || phase === "launching";
    if (!busy) {
      setShowSpinner(false);
      return;
    }
    const timer = window.setTimeout(() => setShowSpinner(true), 250);
    return () => window.clearTimeout(timer);
  }, [isScanning, phase]);

  useEffect(() => {
    if (!selected) {
      setTarget(null);
      return;
    }
    if (target && target !== selected.provider && installedTargets.has(target)) return;
    setTarget(
      providerOrder.find(
        (provider) => provider !== selected.provider && installedTargets.has(provider),
      ) ?? null,
    );
  }, [installedTargets, selected, target]);

  useEffect(() => {
    if (activeOperationRef.current !== null) return;
    setPhase((current) =>
      current === "success" || current === "failure" ? "idle" : current,
    );
    setHandoff(null);
    setHandoffError(null);
  }, [mode, selectedKey, target]);

  useEffect(() => {
    if (!selectedKey) return;
    if (visibleSessions.some((session) => session.key === selectedKey)) return;
    setSelectedKey(visibleSessions[0]?.key ?? null);
  }, [selectedKey, visibleSessions]);

  useEffect(() => {
    if (!selectedKey) return;
    document.getElementById(sessionElementId(selectedKey))?.scrollIntoView({ block: "nearest" });
  }, [selectedKey]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (settingsOpen && !dialog.open) dialog.showModal();
    if (!settingsOpen && dialog.open) dialog.close();
  }, [settingsOpen]);

  useEffect(() => {
    return () => {
      if (copyResetRef.current != null) {
        window.clearTimeout(copyResetRef.current);
      }
    };
  }, []);

  const openSettings = useCallback((fromKeyboard: boolean) => {
    setSettingsKeyboardOpen(fromKeyboard);
    setSettingsOpen(true);
  }, []);

  const handleNewChat = useCallback((handle: ConversationHandle) => {
    setNewChatOpen(false);
    setConversations((prev) => [handle.conversation, ...prev]);
    setActiveChat({ conversation: handle.conversation, runId: handle.runId });
    setSelectedKey(null);
  }, []);

  const handleConversationUpdated = useCallback(
    (updated: BatonConversation) => {
      setConversations((prev) =>
        prev.map((c) => (c.id === updated.id ? updated : c)),
      );
      setActiveChat((current) =>
        current && current.conversation.id === updated.id
          ? { ...current, conversation: updated }
          : current,
      );
    },
    [],
  );

  const selectConversation = useCallback((conv: BatonConversation) => {
    setSelectedKey(null);
    setActiveChat({ conversation: conv, runId: null });
  }, []);

  const selectDiscoveredSession = useCallback((key: string) => {
    setActiveChat(null);
    setSelectedKey(key);
  }, []);

  const doHandoff = useCallback(async (fromKeyboard = false) => {
    if (
      !selected ||
      !target ||
      !canHandoff ||
      isScanning ||
      activeOperationRef.current !== null
    ) return;

    const operationId = ++operationIdRef.current;
    const request = {
      sourceKey: selected.key,
      target,
      mode,
    };
    activeOperationRef.current = operationId;

    const isCurrentOperation = () => activeOperationRef.current === operationId;
    const finishOperation = () => {
      if (isCurrentOperation()) activeOperationRef.current = null;
    };

    setHandoff(null);
    setHandoffError(null);
    setCopyLabel("复制启动命令");
    setSuccessMotion(false);
    setPhase("preparing");
    setLiveMessage(`正在为 ${providerDetails[request.target].name} 准备接力包`);
    try {
      const result = await createHandoff(
        request.sourceKey,
        request.target,
        request.mode,
      );
      if (!isCurrentOperation()) return;
      setHandoff(result);
      setPhase("launching");
      setLiveMessage(`接力包已就绪，正在打开 ${providerDetails[request.target].name}`);
      try {
        const launched = await launchHandoff(result.launcherPath);
        if (!isCurrentOperation()) return;
        setSuccessMotion(!fromKeyboard);
        setPhase("success");
        setLiveMessage(
          launched.message || `已打开 ${providerDetails[request.target].name}`,
        );
        finishOperation();
      } catch (error) {
        if (!isCurrentOperation()) return;
        const message = errorMessage(error);
        setPhase("failure");
        setHandoffError(message);
        setLiveMessage(`接力包已生成，但启动失败：${message}`);
        finishOperation();
      }
    } catch (error) {
      if (!isCurrentOperation()) return;
      const message = errorMessage(error);
      setPhase("failure");
      setHandoffError(message);
      setLiveMessage(`接力失败：${message}`);
      finishOperation();
    }
  }, [canHandoff, isScanning, mode, selected, target]);

  const retryLaunch = async () => {
    if (
      !handoff ||
      !target ||
      isScanning ||
      activeOperationRef.current !== null
    ) return;
    const operationId = ++operationIdRef.current;
    const retryHandoff = handoff;
    const retryTarget = target;
    activeOperationRef.current = operationId;
    const isCurrentOperation = () => activeOperationRef.current === operationId;
    setPhase("launching");
    setHandoffError(null);
    setLiveMessage(`正在重新打开 ${providerDetails[retryTarget].name}`);
    try {
      const launched = await launchHandoff(retryHandoff.launcherPath);
      if (!isCurrentOperation()) return;
      setPhase("success");
      setSuccessMotion(false);
      setLiveMessage(
        launched.message || `已打开 ${providerDetails[retryTarget].name}`,
      );
      activeOperationRef.current = null;
    } catch (error) {
      if (!isCurrentOperation()) return;
      const message = errorMessage(error);
      setPhase("failure");
      setHandoffError(message);
      setLiveMessage(`仍未能打开 ${providerDetails[retryTarget].name}：${message}`);
      activeOperationRef.current = null;
    }
  };

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const command = event.metaKey || event.ctrlKey;
      const key = event.key.toLocaleLowerCase();
      const dialogOpen = settingsOpen || Boolean(dialogRef.current?.open) || newChatOpen;

      if (dialogOpen) {
        if (command && (key === "k" || event.key === "," || event.key === "Enter" || key === "n")) {
          event.preventDefault();
        }
        return;
      }

      if (command && key === "n") {
        event.preventDefault();
        setNewChatOpen(true);
        return;
      }

      if (command && key === "k") {
        event.preventDefault();
        if (handoffBusy) return;
        searchRef.current?.focus();
        searchRef.current?.select();
        return;
      }
      if (command && event.key === ",") {
        event.preventDefault();
        openSettings(true);
        return;
      }
      if (command && event.key === "Enter") {
        event.preventDefault();
        void doHandoff(true);
        return;
      }
      if (event.key === "Escape" && query) {
        setQuery("");
        searchRef.current?.focus();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [doHandoff, handoffBusy, openSettings, query, settingsOpen]);

  const onListKeyDown = (event: KeyboardEvent) => {
    if (handoffBusy || visibleSessions.length === 0) return;
    const current = visibleSessions.findIndex((session) => session.key === selectedKey);
    let next = current;
    if (event.key === "ArrowDown") next = Math.min(visibleSessions.length - 1, current + 1);
    else if (event.key === "ArrowUp") next = Math.max(0, current < 0 ? 0 : current - 1);
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = visibleSessions.length - 1;
    else return;
    event.preventDefault();
    const nextKey = visibleSessions[Math.max(0, next)].key;
    setSelectedKey(nextKey);
    focusSession(nextKey);
  };

  const revealResult = async () => {
    if (!handoff) return;
    try {
      await revealHandoff(handoff.markdownPath);
      setLiveMessage("已在访达中显示接力包");
    } catch (error) {
      const message = errorMessage(error);
      setHandoffError(message);
      setLiveMessage(`无法显示接力包：${message}`);
    }
  };

  const copyCommand = async () => {
    if (!handoff) return;
    try {
      await navigator.clipboard.writeText(handoff.launchCommand);
      setCopyLabel("已复制");
      setLiveMessage("启动命令已复制到剪贴板");
      if (copyResetRef.current != null) {
        window.clearTimeout(copyResetRef.current);
      }
      copyResetRef.current = window.setTimeout(() => {
        setCopyLabel("复制启动命令");
        copyResetRef.current = null;
      }, 1800);
    } catch {
      setLiveMessage("复制失败，请从接力包目录手动运行启动器");
    }
  };

  const unavailableReason = !selected
    ? "先选择一个源会话"
    : !selected.workspace
      ? "这个会话的工作区已不可用"
    : !canHandoff
      ? "没有可用的目标 Agent"
      : null;

  const activeVisibleKey = visibleSessions.some(
    (session) => session.key === selectedKey,
  )
    ? selectedKey
    : null;
  const focusableVisibleKey = activeVisibleKey ?? visibleSessions[0]?.key ?? null;

  return (
    <main class="app-shell" aria-label="接力棒">
      <header class="toolbar">
        <div class="brand">
          <span class="brand-mark app-icon"><img src={appIconUrl} alt="" /></span>
          <span>接力棒</span>
        </div>
        <div class="toolbar-status">
          {isScanning && scan && <><Spinner /> 正在刷新</>}
          {!isScanning && scan && <span>仅在本机读取</span>}
        </div>
        <div class="toolbar-actions">
          <button
            class="new-chat-button"
            type="button"
            aria-label="新建对话"
            title="新建对话（⌘N）"
            disabled={handoffBusy}
            onClick={() => setNewChatOpen(true)}
          >
            <HighFiveMark size={16} />
            <span>新对话</span>
          </button>
          <button
            class="icon-button"
            type="button"
            aria-label="重新扫描会话"
            title="重新扫描"
            disabled={isScanning || handoffBusy}
            onClick={() => void doScan()}
          >
            <RefreshIcon />
          </button>
          <button
            class="icon-button"
            type="button"
            aria-label="打开设置"
            title="设置（⌘,）"
            onClick={(event) => openSettings(event.detail === 0)}
          >
            <SettingsIcon />
          </button>
        </div>
      </header>

      <div class="workspace">
        <aside class="sidebar" aria-label="本地会话">
          <div class="sidebar-head">
            <div class="sidebar-title-row">
              <h1>对话</h1>
              {conversations.length > 0 && (
                <span class="count-badge">{conversations.length}</span>
              )}
            </div>

            {conversations.length > 0 && (
              <div class="conversation-list" role="listbox" aria-label="Baton 对话">
                {conversations.map((conv) => (
                  <button
                    key={conv.id}
                    class={`conversation-item${activeChat?.conversation.id === conv.id ? " is-active" : ""}`}
                    type="button"
                    role="option"
                    aria-selected={activeChat?.conversation.id === conv.id}
                    onClick={() => selectConversation(conv)}
                  >
                    <ProviderBadge provider={conv.agent} size="small" />
                    <span class="session-copy">
                      <span class="session-title">{conv.title}</span>
                      <span class="session-meta">
                        {shortWorkspace(conv.workingDirectory)} · {relativeTime(conv.updatedAtMs)}
                      </span>
                    </span>
                    {conv.status === "running" && <Spinner />}
                  </button>
                ))}
              </div>
            )}

            <div class="sidebar-divider">
              <span>发现的会话</span>
            </div>

            <div class="sidebar-title-row">
              {scan && (
                <span class="count-badge">
                  {query.trim() || providerFilter
                    ? `${visibleSessions.length}/${scan.sessions.length}`
                    : scan.sessions.length}
                </span>
              )}
            </div>
            <label class="search-field">
              <SearchIcon size={15} />
              <span class="sr-only">搜索会话</span>
              <input
                ref={searchRef}
                type="search"
                value={query}
                placeholder="搜索会话"
                aria-keyshortcuts="Meta+K Control+K"
                disabled={handoffBusy}
                onInput={(event) => setQuery(event.currentTarget.value)}
                onKeyDown={(event) => {
                  if (
                    handoffBusy ||
                    event.key !== "ArrowDown" ||
                    visibleSessions.length === 0
                  ) return;
                  event.preventDefault();
                  const key = focusableVisibleKey ?? visibleSessions[0].key;
                  setSelectedKey(key);
                  focusSession(key);
                }}
              />
              <kbd>{isMac ? "⌘K" : "Ctrl+K"}</kbd>
            </label>
            {presentProviders.length > 1 && (
              <div class="agent-filters" role="toolbar" aria-label="按 Agent 筛选">
                {presentProviders.map((provider) => (
                  <button
                    key={provider}
                    class={`agent-filter${providerFilter === provider ? " is-active" : ""}`}
                    type="button"
                    aria-pressed={providerFilter === provider}
                    aria-label={providerDetails[provider].name}
                    title={providerDetails[provider].name}
                    disabled={handoffBusy}
                    onClick={() =>
                      setProviderFilter((current) => (current === provider ? null : provider))
                    }
                  >
                    <ProviderBadge provider={provider} size="small" />
                  </button>
                ))}
              </div>
            )}
          </div>

          <div
            class="session-list"
            role="listbox"
            aria-label="会话列表"
            aria-busy={isScanning}
            aria-disabled={handoffBusy}
            onKeyDown={onListKeyDown}
          >
            {isScanning && !scan && (
              <div class="list-state">{showSpinner && <Spinner />}<span>扫描 Agent 会话…</span></div>
            )}
            {scanError && !scan && (
              <div class="list-state is-error">
                <WarningIcon />
                <span>无法读取会话</span>
              </div>
            )}
            {scan && scan.sessions.length === 0 && (
              <div class="list-state">
                <span class="empty-mark"><HighFiveMark /></span>
                <strong>还没有本地会话</strong>
                <span>使用任一支持的 Agent 后，再回来扫描。</span>
              </div>
            )}
            {scan && scan.sessions.length > 0 && visibleSessions.length === 0 && (
              <div class="list-state">
                <strong>没有匹配结果</strong>
                <button
                  class="text-button"
                  type="button"
                  onClick={() => {
                    setQuery("");
                    setProviderFilter(null);
                  }}
                >清除筛选</button>
              </div>
            )}
            {visibleSessions.map((session) => (
              <button
                key={session.key}
                id={sessionElementId(session.key)}
                class="session-item"
                type="button"
                role="option"
                aria-label={`${session.title || "无标题会话"}，${providerDetails[session.provider].name}，${shortWorkspace(session.workspace)}，更新于 ${new Date(session.updatedAtMs).toLocaleString("zh-CN")}`}
                aria-selected={selectedKey === session.key}
                disabled={handoffBusy}
                tabIndex={focusableVisibleKey === session.key ? 0 : -1}
                onClick={() => selectDiscoveredSession(session.key)}
                onFocus={() => {
                  if (!handoffBusy && selectedKey !== session.key) {
                    selectDiscoveredSession(session.key);
                  }
                }}
              >
                <ProviderBadge provider={session.provider} size="small" />
                <span class="session-copy">
                  <span class="session-title">{session.title || "无标题会话"}</span>
                  <span class="session-meta">
                    {shortWorkspace(session.workspace)} · {relativeTime(session.updatedAtMs)}
                  </span>
                </span>
              </button>
            ))}
          </div>

          {scan && (
            <div class="sidebar-foot">
              上次扫描 {relativeTime(scan.scannedAtMs)}
            </div>
          )}
        </aside>

        {activeChat ? (
          <Chat
            conversation={activeChat.conversation}
            runId={activeChat.runId}
            onConversationUpdated={handleConversationUpdated}
          />
        ) : (
        <section class="relay-surface" aria-label="会话接力">
          {scanError && (
            <div class="notice notice-error" role="alert">
              <WarningIcon />
              <div><strong>本地服务连接失败</strong><span>{scanError}</span></div>
              <button class="secondary-button" type="button" disabled={isScanning || handoffBusy} onClick={() => void doScan()}>重试</button>
            </div>
          )}
          {scan && scan.issues.length > 0 && (
            <details class="notice notice-warning">
              <summary><WarningIcon /> {scan.issues.length} 个 Agent 未能完整扫描</summary>
              <ul>
                {scan.issues.map((issue) => (
                  <li key={issue.provider}><strong>{providerDetails[issue.provider].name}：</strong>{issue.message}</li>
                ))}
              </ul>
            </details>
          )}

          <div class="relay-scroll">
            {!selected && !isScanning && !scanError && (
              <div class="main-empty">
                <span class="empty-mark"><HighFiveMark size={30} /></span>
                <h2>选择一段会话</h2>
                <p>从左侧选择源会话，再把上下文交给另一个 Agent。</p>
              </div>
            )}

            {selected && (
              <div class="relay-content">
                <header class="relay-heading">
                  <div>
                    <span class="eyebrow">源会话</span>
                    <h2>{selected.title || "无标题会话"}</h2>
                  </div>
                  <ProviderBadge provider={selected.provider} />
                </header>

                <div class="source-facts" aria-label="源会话信息">
                  <span><FolderIcon /> {shortWorkspace(selected.workspace)}</span>
                  {selected.branch && <span class="mono">⑂ {selected.branch}</span>}
                  {selected.messageCount != null && <span>{selected.messageCount} 条消息</span>}
                  {formatSize(selected.sizeBytes) && <span>{formatSize(selected.sizeBytes)}</span>}
                </div>

                <div class="relay-direction" aria-hidden="true">
                  <span>{providerDetails[selected.provider].name}</span>
                  <span class="direction-line">
                    <span class="high-five-connector"><HighFiveMark size={22} /></span>
                  </span>
                  <span>{target ? providerDetails[target].name : "选择接棒 Agent"}</span>
                </div>

                <fieldset class="target-section" disabled={handoffBusy} aria-busy={handoffBusy}>
                  <legend>
                    <span class="section-label">交给谁</span>
                    <span>选择接下来工作的 Agent</span>
                  </legend>
                  <div class="target-grid">
                    {providerOrder.map((provider) => {
                      const agent = scan?.agents.find((item) => item.id === provider);
                      const isSource = provider === selected.provider;
                      const available = Boolean(agent?.installed) && !isSource;
                      return (
                        <label key={provider} class={`target-option${available ? "" : " is-unavailable"}${handoffBusy ? " is-locked" : ""}`}>
                          <input
                            type="radio"
                            name="target"
                            value={provider}
                            checked={target === provider}
                            disabled={!available}
                            onChange={() => setTarget(provider)}
                          />
                          <ProviderBadge provider={provider} size="small" />
                          <span class="target-copy">
                            <strong>{agent?.name ?? providerDetails[provider].name}</strong>
                            <small>{isSource ? "当前 Agent" : agent?.installed ? "已就绪" : "未安装"}</small>
                          </span>
                          <span class="radio-mark"><CheckIcon size={13} /></span>
                        </label>
                      );
                    })}
                  </div>
                </fieldset>

                <fieldset class="mode-section" disabled={handoffBusy} aria-busy={handoffBusy}>
                  <legend>
                    <span class="section-label">接力方式</span>
                    <span>源数据始终保持只读</span>
                  </legend>
                  <div class="mode-options">
                    <label>
                      <input type="radio" name="mode" value="compact" checked={mode === "compact"} onChange={() => setMode("compact")} />
                      <span><strong>精简</strong><small>首个任务与最近 20 条</small></span>
                    </label>
                    <label>
                      <input type="radio" name="mode" value="full" checked={mode === "full"} onChange={() => setMode("full")} />
                      <span><strong>完整</strong><small>全部可读取的对话文本</small></span>
                    </label>
                  </div>
                </fieldset>

                {phase === "success" && handoff && (
                  <div class={`result-panel is-success${successMotion ? " with-motion" : ""}`} role="status">
                    <span class="result-icon"><HighFiveMark size={22} /></span>
                    <div class="result-copy">
                      <strong>接力棒已经递出</strong>
                      <span>{handoff.messageCount} 条消息 · {formatSize(handoff.sizeBytes)} · 已在新终端打开</span>
                      {handoff.warnings.length > 0 && <small>{handoff.warnings.join(" · ")}</small>}
                    </div>
                    <div class="result-actions">
                      <button class="secondary-button" type="button" onClick={() => void revealResult()}>显示接力包</button>
                      <button class="secondary-button" type="button" onClick={() => void copyCommand()}><CopyIcon size={14} />{copyLabel}</button>
                    </div>
                  </div>
                )}

                {phase === "failure" && (
                  <div class="result-panel is-failure" role="alert">
                    <span class="result-icon"><WarningIcon /></span>
                    <div class="result-copy">
                      <strong>{handoff ? "接力包已生成，但没能打开 Agent" : "没能生成接力包"}</strong>
                      <span>{handoffError}</span>
                    </div>
                    {handoff && (
                      <div class="result-actions">
                        <button class="secondary-button" type="button" disabled={isScanning || handoffBusy} onClick={() => void retryLaunch()}>重新打开</button>
                        <button class="secondary-button" type="button" onClick={() => void revealResult()}>显示接力包</button>
                        <button class="secondary-button" type="button" onClick={() => void copyCommand()}><CopyIcon size={14} />{copyLabel}</button>
                      </div>
                    )}
                  </div>
                )}
              </div>
            )}
          </div>

          <footer class="handoff-footer">
            <div class="footer-summary">
              {selected && target ? (
                <><ProviderBadge provider={selected.provider} size="small" /><ArrowIcon size={15} /><ProviderBadge provider={target} size="small" /><span>{mode === "compact" ? "精简接力" : "完整接力"}</span></>
              ) : (
                <span>{unavailableReason ?? "选择源会话和接棒 Agent"}</span>
              )}
            </div>
            <button
              class="primary-button"
              type="button"
              disabled={!canHandoff || isScanning || handoffBusy}
              aria-keyshortcuts="Meta+Enter Control+Enter"
              onClick={(event) => void doHandoff(event.detail === 0)}
            >
              {showSpinner && (phase === "preparing" || phase === "launching") && <Spinner />}
              {phase === "preparing" ? "正在准备" : phase === "launching" ? "正在打开" : "递出接力棒"}
              {phase !== "preparing" && phase !== "launching" && <HighFiveMark size={17} />}
            </button>
          </footer>
        </section>
        )}
      </div>

      <div class="sr-only" aria-live="polite" aria-atomic="true">{liveMessage}</div>

      <dialog
        ref={dialogRef}
        class="settings-dialog"
        data-keyboard-open={settingsKeyboardOpen ? "true" : "false"}
        aria-labelledby="settings-title"
        onCancel={() => setSettingsOpen(false)}
        onClose={() => setSettingsOpen(false)}
        onClick={(event) => {
          if (event.target === dialogRef.current) setSettingsOpen(false);
        }}
      >
        <div class="dialog-panel">
          <header class="dialog-head">
            <div><span class="eyebrow">本机环境</span><h2 id="settings-title">Agent 状态</h2></div>
            <button class="icon-button" type="button" aria-label="关闭设置" onClick={() => setSettingsOpen(false)}><CloseIcon /></button>
          </header>
          <p class="dialog-intro">接力棒自动查找本机命令和只读会话目录，不会上传数据。</p>
          <div class="agent-status-list">
            {(scan?.agents ?? providerOrder.map((id) => ({ id, name: providerDetails[id].name, installed: false, executable: null, sessionPath: null, handoffKind: "" }) satisfies AgentInfo)).map((agent) => (
              <div key={agent.id} class="agent-status-row">
                <ProviderBadge provider={agent.id} size="small" />
                <div><strong>{agent.name}</strong><span>{agent.executable ?? "未找到命令"}</span></div>
                <span class={`status-pill ${agent.installed ? "is-ready" : ""}`}>{agent.installed ? "已就绪" : "未安装"}</span>
              </div>
            ))}
          </div>
          <footer class="dialog-footer">
            <span>{isMac ? "⌘," : "Ctrl+,"} 打开 · Esc 关闭</span>
            <button class="secondary-button" type="button" disabled={isScanning || handoffBusy} onClick={() => void doScan()}><RefreshIcon size={14} />重新扫描</button>
          </footer>
        </div>
      </dialog>

      <NewChatDialog
        open={newChatOpen}
        agents={chatAgents}
        defaultDirectory={typeof document !== "undefined" ? document.body.dataset.homeDir ?? "~" : "~"}
        onClose={() => setNewChatOpen(false)}
        onCreated={handleNewChat}
      />
    </main>
  );
}
