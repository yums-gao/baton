import { useEffect, useRef, useState } from "preact/hooks";
import { startConversation } from "../api";
import type {
  ConversationHandle,
  ProviderId,
} from "../types";
import { CloseIcon, FolderIcon, HighFiveMark, Spinner } from "./Icons";

interface NewChatDialogProps {
  open: boolean;
  agents: ProviderId[];
  defaultDirectory: string;
  onClose: () => void;
  onCreated: (handle: ConversationHandle) => void;
}

export function NewChatDialog({
  open,
  agents,
  defaultDirectory,
  onClose,
  onCreated,
}: NewChatDialogProps) {
  const [agent, setAgent] = useState<ProviderId | null>(null);
  const [directory, setDirectory] = useState(defaultDirectory);
  const [prompt, setPrompt] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const dialogRef = useRef<HTMLDialogElement>(null);
  const promptRef = useRef<HTMLTextAreaElement>(null);

  // Reset state when dialog opens.
  useEffect(() => {
    if (open) {
      setAgent(agents[0] ?? null);
      setDirectory(defaultDirectory);
      setPrompt("");
      setError(null);
      setBusy(false);
    }
  }, [open, agents, defaultDirectory]);

  // Show/hide the <dialog> element.
  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open && !dialog.open) dialog.showModal();
    if (!open && dialog.open) dialog.close();
  }, [open]);

  // Focus the prompt textarea when the dialog opens.
  useEffect(() => {
    if (open) {
      requestAnimationFrame(() => promptRef.current?.focus());
    }
  }, [open]);

  const handleCreate = async () => {
    if (!agent || !directory.trim() || !prompt.trim() || busy) return;
    setBusy(true);
    setError(null);
    try {
      const handle = await startConversation({
        agent,
        workingDirectory: directory.trim(),
        prompt: prompt.trim(),
      });
      onCreated(handle);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setError(msg);
      setBusy(false);
    }
  };

  const handleKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void handleCreate();
    }
    if (e.key === "Escape") {
      e.preventDefault();
      onClose();
    }
  };

  return (
    <dialog
      ref={dialogRef}
      class="new-chat-dialog"
      aria-labelledby="new-chat-title"
      onCancel={onClose}
      onClose={onClose}
      onClick={(e) => {
        if (e.target === dialogRef.current) onClose();
      }}
    >
      <div class="dialog-panel">
        <header class="dialog-head">
          <div>
            <span class="eyebrow">新建对话</span>
            <h2 id="new-chat-title">开始一段新会话</h2>
          </div>
          <button
            class="icon-button"
            type="button"
            aria-label="关闭"
            onClick={onClose}
          >
            <CloseIcon />
          </button>
        </header>

        <div class="new-chat-body">
          <fieldset class="new-chat-field">
            <legend>选择 Agent</legend>
            <div class="agent-picker">
              {agents.map((id) => (
                <label key={id} class={`agent-pick${agent === id ? " is-selected" : ""}`}>
                  <input
                    type="radio"
                    name="chat-agent"
                    value={id}
                    checked={agent === id}
                    onChange={() => setAgent(id)}
                  />
                  <span>{agentName(id)}</span>
                </label>
              ))}
              {agents.length === 0 && (
                <span class="no-agents">没有可用的聊天 Agent</span>
              )}
            </div>
          </fieldset>

          <label class="new-chat-field">
            <span class="field-label">工作目录</span>
            <span class="dir-input">
              <FolderIcon size={15} />
              <input
                type="text"
                value={directory}
                placeholder="/path/to/project"
                onInput={(e) => setDirectory(e.currentTarget.value)}
                onKeyDown={handleKeyDown}
              />
            </span>
          </label>

          <label class="new-chat-field">
            <span class="field-label">第一条消息</span>
            <textarea
              ref={promptRef}
              value={prompt}
              placeholder="描述你想让 Agent 做什么…"
              rows={3}
              onKeyDown={handleKeyDown}
              onInput={(e) => setPrompt(e.currentTarget.value)}
            />
          </label>

          {error && (
            <div class="new-chat-error">
              <strong>无法创建会话</strong>
              <span>{error}</span>
            </div>
          )}
        </div>

        <footer class="dialog-footer">
          <span class="dialog-hint">Enter 发送 · Esc 取消</span>
          <div class="dialog-actions">
            <button class="secondary-button" type="button" onClick={onClose} disabled={busy}>
              取消
            </button>
            <button
              class="primary-button"
              type="button"
              disabled={!agent || !directory.trim() || !prompt.trim() || busy}
              onClick={() => void handleCreate()}
            >
              {busy && <Spinner />}
              {busy ? "正在启动…" : "开始对话"}
              {!busy && <HighFiveMark size={16} />}
            </button>
          </div>
        </footer>
      </div>
    </dialog>
  );
}

function agentName(id: ProviderId): string {
  const names: Record<ProviderId, string> = {
    codex: "Codex",
    claude: "Claude Code",
    pi: "Pi",
    opencode: "OpenCode",
    kiro: "Kiro CLI",
    cursor: "Cursor Agent",
    devin: "Devin",
    agy: "AGY",
  };
  return names[id] ?? id;
}
