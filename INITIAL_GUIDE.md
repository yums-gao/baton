# Task: Fork Baton and turn it into a Local Multi-Agent Chat Hub

Please work from this existing open-source project:

https://github.com/zjl1985/baton

I do **not** want to build a new application from scratch unless the existing Baton architecture makes reuse genuinely unreasonable.

The goal is to **fork Baton and evolve it** while preserving the useful parts of its current architecture, especially its existing session parsing and handoff capabilities.

---

# 1. Product goal

I have several coding-agent CLIs installed locally, including:

* Codex
* Claude Code
* OpenCode
* Devin CLI
* AGY
* potentially more in the future

Today I need to open multiple terminals/apps to use them.

I want Baton to become a simple local desktop application where I can use all of these agents from **one consistent chat interface**.

The desired product is:

> **Local Agent Chat Hub + Session Manager + Cross-Agent Handoff**

The application should use my locally installed agent CLIs as backends.

It should **not** become another coding agent itself.

---

# 2. Very important: DO NOT build a terminal UI

This is the most important requirement.

I do **not** want:

* an embedded terminal;
* xterm-style output;
* ANSI terminal logs;
* the original CLI TUI embedded in the application;
* multiple terminal panes;
* a cmux-like terminal manager.

The user-facing interface must be a normal graphical chat UI similar to ChatGPT, Codex Desktop, Claude Desktop, etc.

For example:

```text
┌──────────────────────────────────────────────────────────────┐
│ Baton / Agent Hub                        + New Chat     ⚙    │
├───────────────────┬──────────────────────────────────────────┤
│                   │ Codex · ~/projects/sales-agent          │
│ Codex             │                                          │
│   ● sales-agent   │ You                                      │
│   ○ test          │ 帮我检查一下这个项目现在的问题             │
│                   │                                          │
│ Claude            │ Codex                                    │
│   ○ merck         │ 我检查了项目，目前有三个主要问题……          │
│                   │                                          │
│ OpenCode          │ ▸ Read src/app.tsx                      │
│   ○ experiment    │                                          │
│                   │ ✓ Ran npm test                           │
│ Devin             │   23 tests passed                       │
│                   │                                          │
│ AGY               │ ▸ Edited src/api.ts                     │
│                   │   +18 -4                                 │
│                   │                                          │
│                   │                                          │
│                   │ ──────────────────────────────────────── │
│                   │ Type a message...                       │
│                   │                                    Send │
├───────────────────┴──────────────────────────────────────────┤
│                                Handoff →                     │
└──────────────────────────────────────────────────────────────┘
```

The CLI should be invisible implementation detail.

---

# 3. Core architecture

The intended architecture is:

```text
                    Baton GUI
                       │
                Unified Chat UI
                       │
                Agent Runtime Layer
                       │
              Normalized Event Model
                       │
        ┌──────────────┼──────────────┐
        │              │              │
     Codex          Claude         OpenCode
     Adapter        Adapter         Adapter
        │              │              │
      codex          claude         opencode
        │              │              │
     local auth      local auth      local auth

              Devin / AGY adapters
                     later
```

Each Agent Adapter should translate between:

```text
Baton message
      ↓
agent-specific CLI invocation
      ↓
agent-specific structured output
      ↓
normalized Baton events
      ↓
Chat UI
```

Do not expose raw CLI output directly to the user unless it is only used internally for debugging.

---

# 4. Use the locally installed CLIs

A major reason for this application is that I already have multiple agent CLIs installed and authenticated.

Therefore, by default Baton should use the user's existing local CLI installation and authentication.

For example:

```text
codex
claude
opencode
devin
agy
```

The application should detect them from PATH or configured executable paths.

Do not unnecessarily replace them with direct model APIs.

In particular, I want to continue benefiting from whatever subscription / authentication / provider configuration the local CLI already uses.

Examples:

* Codex may already be logged into my ChatGPT/Codex account.
* Claude Code may already be authenticated.
* OpenCode may already contain several configured model providers.
* AGY / Devin may have their own authentication.

Baton should reuse that whenever possible.

---

# 5. First inspect Baton before modifying it

Before coding, inspect the current Baton repository carefully.

Please read at least:

* README
* AGENTS.md
* package.json
* Tauri configuration
* frontend source
* Rust backend
* existing Agent adapters
* session discovery/parsing code
* handoff implementation
* agent-launching code
* tests

Determine:

1. Which agents Baton currently supports.
2. How Baton detects installed agents.
3. How existing sessions are discovered.
4. How sessions are parsed.
5. What normalized session representation already exists.
6. How `HANDOFF.md` / `baton.json` are generated.
7. How a handoff currently launches the target agent.
8. Which pieces can be reused directly.
9. Whether any existing abstraction should be extended rather than replaced.

Do not start with a large rewrite.

---

# 6. Forking / repository workflow

If GitHub authentication is available, fork:

```text
zjl1985/baton
```

into my account and use the fork as the working repository.

If automatic GitHub forking is not available, clone Baton locally and create a dedicated development branch.

Do not modify the upstream remote.

Suggested development branch:

```text
feature/unified-agent-chat
```

Keep commits small and logically grouped.

---

# 7. Agent integration strategy

Do NOT assume every agent has to be controlled through an interactive PTY.

First investigate whether each CLI exposes a proper non-interactive or structured-output interface.

For each CLI:

1. inspect the installed version;
2. run its `--help`;
3. inspect its current documented programmatic interface if needed;
4. identify:

   * non-interactive prompt execution;
   * streaming output;
   * JSON / JSONL / structured output;
   * session creation;
   * session continuation / resume;
   * cancellation;
   * tool execution events;
   * file edit events;
   * usage events;
   * permission / approval mechanisms.

Do not blindly depend on commands in this specification without verifying that they match the installed versions.

Candidate mechanisms worth investigating include things such as:

```text
Codex
- structured/non-interactive execution
- JSON / JSONL event output
- session resume

Claude Code
- print/non-interactive mode
- stream-json output
- session resume / continue

OpenCode
- structured run mode
- JSON output
- headless/server/protocol interfaces if appropriate

AGY
- non-interactive print mode
- conversation continuation if supported

Devin
- investigate whether its local CLI exposes a programmatic mode
- otherwise investigate the safest supported integration mechanism
```

Prefer official structured interfaces over screen-scraping a TUI.

---

# 8. Normalized event model

Create or extend an abstraction so Baton's frontend does not care which agent generated the output.

A conceptual model could be:

```text
NormalizedEvent

- user_message
- assistant_message
- reasoning_status
- tool_call_started
- tool_call_completed
- command_started
- command_completed
- file_read
- file_changed
- search
- progress
- approval_required
- error
- usage
- session_created
- session_completed
```

Do not over-engineer the schema initially.

The important goal is:

```text
Codex event       ┐
Claude event      │
OpenCode event    ├──→ NormalizedEvent → Baton Chat UI
Devin event       │
AGY event         ┘
```

Agent-specific metadata may still be attached where useful.

---

# 9. Chat UI

The center of the application should be a normal conversation interface.

Messages should display as:

```text
You
Please inspect the authentication implementation.

Codex
I found two issues in the current implementation...
```

Tool activity should not flood the conversation.

Instead show compact cards such as:

```text
▸ Read src/auth.ts
```

```text
✓ Ran npm test
  23 tests passed
```

```text
▸ Edited src/api.ts
  +18 -4
```

```text
▸ Search codebase
  "authentication"
```

Tool cards should be expandable when more detail is available.

The default collapsed view should remain clean.

---

# 10. Message input

One of the reasons for building this GUI is that editing prompts inside terminal applications is inconvenient.

Therefore the input experience matters.

The composer should support at least:

* multiline editing;
* normal cursor movement;
* selecting/editing arbitrary text;
* long pasted prompts;
* code blocks;
* Enter / Cmd+Enter behavior that feels natural;
* cancel/stop generation;
* drag/drop or select local files if technically reasonable;
* displaying attached file names before sending.

Do not make this behave like a terminal command line.

---

# 11. Agent selection

When creating a conversation, the user should be able to choose an agent.

For example:

```text
New Chat

Agent
[ Codex ▼ ]

Working directory
[ ~/projects/sales-agent ]

[ Start ]
```

Possible agents:

```text
Codex
Claude
OpenCode
Devin
AGY
```

Show availability:

```text
Codex       Installed
Claude      Installed
OpenCode    Installed
Devin       Installed
AGY         Not Found
```

If a CLI cannot be found, allow the user to configure its executable path manually.

---

# 12. Working directory

Every coding-agent conversation should have an explicit working directory.

Example:

```text
~/projects/sales-agent
```

The backend agent must execute in that directory.

Do not make Baton itself the working directory.

Remember recently used directories if straightforward, but this is secondary.

---

# 13. Sessions

Session management is a core feature.

The left sidebar should show conversations grouped by Agent.

Example:

```text
Codex
  sales-agent
  agent-hub

Claude
  merck
  research

OpenCode
  experiment

Devin
  demo

AGY
  test
```

Each Baton session should track at least:

```text
id
agent
agent_native_session_id (if available)
title
working_directory
created_at
updated_at
status
```

Possible status values:

```text
idle
running
waiting_for_user
error
completed
```

The user should be able to:

* open a session;
* continue chatting;
* rename it;
* close/archive it;
* create another session.

Where an agent has a native session/resume mechanism, preserve and use it.

Do not re-send the entire history on every turn unless that specific agent requires it.

---

# 14. Existing Baton session discovery

Baton already has value because it can discover sessions created outside Baton.

Preserve that.

For agents Baton already understands, I want to continue seeing historical sessions created directly in:

* Codex CLI
* Claude Code
* OpenCode
* other currently supported Baton agents

Where possible, clicking an externally-created session should show its conversation in the same unified Baton Chat UI.

If the native CLI supports resume, Baton should preferably resume that original native session.

Clearly distinguish:

```text
Baton-created sessions
```

and:

```text
discovered external sessions
```

internally if necessary, but the UI should remain simple.

---

# 15. Handoff is a key feature

Do not remove or weaken Baton's current handoff capabilities.

Handoff should become a first-class action in the Chat UI.

For example:

```text
Handoff →
  Claude
  Codex
  OpenCode
  Devin
  AGY
```

Conceptually:

```text
Codex session
      ↓
Generate normalized handoff
      ↓
Select Claude
      ↓
Create Claude session
      ↓
Inject handoff context
      ↓
Continue in Baton Chat UI
```

The target should **not** open macOS Terminal.

It should appear as a normal new Baton conversation.

---

# 16. Handoff content

Reuse Baton's existing format where possible.

A useful handoff should contain concise information such as:

```text
Project / working directory

Original goal

What has been completed

Important decisions

Files changed

Tests / commands executed

Current state

Known problems / blockers

Suggested next step

Relevant git status / diff summary
```

Do not dump the entire conversation blindly.

The handoff should be optimized for another coding agent to continue the task.

If Baton already implements this well, preserve the existing implementation rather than reinventing it.

---

# 17. Handoff between unsupported agents

It is acceptable for capability support to be incremental.

For example:

```text
              Chat   Stream   History   Resume   Handoff

Codex          ✅      ✅        ✅       ✅       ✅
Claude         ✅      ✅        ✅       ✅       ✅
OpenCode       ✅      ✅        ✅       ✅       ✅
Devin          ✅      ?         ?        ?        later
AGY            ✅      ?         ?        ?        later
```

Do not block the entire MVP because Devin or AGY cannot initially expose every capability.

However, design the adapter abstraction so those features can be added later.

---

# 18. Agent Adapter abstraction

Reuse Baton's existing abstraction if suitable.

Otherwise introduce a minimal interface conceptually similar to:

```text
AgentAdapter

detect()
getCapabilities()

createSession()
sendMessage()
streamEvents()
cancel()

resumeSession()

listSessions()
readSession()

createHandoffContext()
```

Not every adapter needs to implement everything.

Capabilities should be explicit rather than inferred from failures.

For example:

```text
capabilities:
  structured_stream: true
  native_sessions: true
  resume: true
  tool_events: true
  usage: true
```

---

# 19. Permission and approval handling

Do NOT solve integration problems by silently launching agents in unrestricted / dangerous / skip-permission modes.

Do not automatically use flags equivalent to:

```text
dangerously skip permissions
full unrestricted access
never ask for approval
```

unless the user explicitly configures such behavior later.

Where structured APIs expose approval requests, surface them in the GUI:

```text
Codex wants to run:

npm install foo

[Allow once] [Deny]
```

If a specific CLI cannot safely support approvals through a GUI integration, document that limitation and use a conservative fallback.

---

# 20. Errors

Agent failure should never crash Baton.

Handle at least:

```text
CLI not installed
authentication expired
command failed
agent process crashed
structured output parse failure
session resume failed
working directory missing
permission required
network failure
```

Display errors as normal UI messages.

Also retain raw diagnostic information in local logs for debugging.

---

# 21. Local-first and privacy

This should remain a local-first application.

Do not introduce:

* telemetry without explicit reason;
* cloud database;
* uploading session histories to a Baton service;
* unnecessary proxy servers.

Baton may obviously invoke the selected agent, and that agent may itself communicate with its provider.

But Baton should not add another unnecessary cloud layer.

Existing external agent session files should preferably be read-only.

Do not mutate another application's private session database unless absolutely required and explicitly justified.

---

# 22. Storage

Use Baton-local storage for Baton-specific metadata.

Examples:

```text
Baton conversation metadata
titles
adapter configuration
working directories
handoff metadata
UI state
```

Where possible, continue treating the actual native agent session as authoritative if that agent provides a robust native session system.

Avoid duplicating huge histories unnecessarily.

---

# 23. UI design principles

Keep the application extremely simple.

I do not want:

* complex dashboards;
* Kanban boards;
* Git project-management UI;
* multi-agent orchestration graphs;
* terminal panes;
* huge configuration screens.

The core screen should essentially be:

```text
LEFT
sessions / agents

CENTER
chat

TOP
agent + working directory + basic session actions

BOTTOM
message composer
```

Handoff can be a simple button/menu.

---

# 24. Do NOT implement these yet

Do not implement in the first MVP:

* multi-agent swarm;
* automatic routing;
* automatic model selection;
* MCP manager;
* Skills manager;
* prompt library;
* git worktree management;
* project management;
* Kanban;
* cloud sync;
* team collaboration;
* benchmark dashboard;
* complex cost accounting;
* quota scraping;
* custom workflow builder.

Stay focused.

---

# 25. Usage / quota tracking is NOT MVP

Eventually I may want to see things such as:

```text
Codex quota
Claude usage
OpenCode API cost
Devin usage
```

But these providers expose very different information and some do not expose reliable quota APIs.

Do not block the MVP on this.

If structured output already includes token usage, preserve it in the normalized event/schema, but do not build a large usage dashboard yet.

---

# 26. Suggested implementation phases

Please work incrementally.

## Phase 0 — Architecture investigation

Before implementation:

* inspect Baton;
* inspect installed agent CLI capabilities;
* propose architecture;
* identify risks.

Do not modify major architecture yet.

---

## Phase 1 — Codex prototype

Implement ONE complete vertical slice using Codex:

```text
Baton
↓
New Chat
↓
choose working directory
↓
send text from GUI
↓
invoke local Codex programmatically
↓
consume structured events
↓
normalize events
↓
render assistant message + tool activity
↓
continue same session
↓
stop/cancel
```

No terminal UI.

This phase should prove the architecture.

---

## Phase 2 — Claude

Add Claude Code through the same normalized interface.

Verify:

* normal chat;
* streaming;
* continuation;
* tools;
* cancellation;
* errors.

Avoid adding Claude-specific logic into generic UI components.

---

## Phase 3 — OpenCode

Add OpenCode.

Evaluate the best current programmatic interface instead of assuming it must work exactly like Codex/Claude.

Reuse the same GUI.

---

## Phase 4 — Session integration

Connect existing Baton session discovery to the new Chat UI.

Existing sessions should become browseable in the unified interface where technically possible.

---

## Phase 5 — Handoff

Connect Baton's existing handoff system to the new conversation workflow.

Example acceptance test:

```text
Codex
↓
work on repo
↓
Handoff → Claude
↓
new Claude session opens in Baton
↓
Claude understands current state
↓
continue work
```

No system Terminal should open.

---

## Phase 6 — Devin + AGY

Investigate both CLIs individually.

Add the maximum safe functionality each currently supports.

Do not use brittle TUI scraping unless there is no viable official interface and we explicitly decide that the trade-off is acceptable.

---

# 27. Testing

Preserve existing Baton tests.

Add tests for:

* adapter detection;
* structured event parsing;
* normalized events;
* session mapping;
* handoff;
* cancellation;
* process failure;
* malformed output.

Where real provider calls would be expensive or non-deterministic, use recorded fixtures/mock streams.

Also perform manual smoke tests against my installed local CLIs.

---

# 28. Definition of MVP success

I consider the MVP successful when I can:

1. Open Baton.
2. Click `New Chat`.
3. Select Codex.
4. Select a local project directory.
5. Type/edit a normal multiline message.
6. Send it.
7. See Codex's response in a normal GUI conversation.
8. See tool activity as compact structured cards.
9. Continue the same Codex session.
10. Open a second Claude conversation.
11. Switch between sessions from the sidebar.
12. Open an existing Baton-discovered session where supported.
13. Click `Handoff → Claude` on a Codex session.
14. Have Baton generate the handoff.
15. Have a new Claude conversation appear directly inside Baton.
16. Continue working there without ever seeing a Terminal window.

Later, OpenCode, Devin and AGY should use the same UX.

---

# 29. What I want from you FIRST

Do not start implementing immediately.

First inspect Baton and the installed CLIs, then report back with a concise architecture assessment containing:

### A. Baton today

* current frontend/backend architecture;
* current adapters;
* current session model;
* current handoff flow;
* reusable components.

### B. CLI integration feasibility

For each:

```text
Codex
Claude Code
OpenCode
Devin
AGY
```

tell me:

* detected executable/version;
* best programmatic invocation method;
* structured streaming available?;
* native session IDs?;
* resume available?;
* tool events available?;
* approval support?;
* main integration risk.

### C. Proposed architecture

Show me the proposed:

```text
AgentAdapter
NormalizedEvent
Conversation/Session model
frontend ↔ backend communication
process lifecycle
```

### D. Files to change

List the main existing files/modules you expect to modify or add.

### E. MVP sequence

Confirm whether starting with a Codex-only vertical prototype is the safest approach.

### F. Risks

Especially call out anything that would force us to:

* scrape terminal output;
* bypass permission systems;
* abandon local CLI authentication;
* duplicate native session history;
* heavily rewrite Baton.

After presenting this assessment, stop and wait for my approval before starting the large implementation.

The overarching principle is:

> **Do not build another terminal manager. Build a clean local GUI client for the coding-agent CLIs I already use, while preserving Baton's useful session and handoff capabilities.**
