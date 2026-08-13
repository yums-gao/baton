# 接力棒

接力棒是一个小型、快速、local-first 的桌面工具，用来把编码 Agent 的会话上下文交给另一个 Agent 继续处理。

它不会伪造或写入任何 Agent 的私有会话数据库。接力时，接力棒只读解析源会话，在本机生成中立的 `baton.json` 与 `HANDOFF.md`，然后在系统终端中启动目标 Agent 的新会话。

## 当前支持

| Agent | 读取源会话 | 作为接棒目标 |
| --- | --- | --- |
| Codex | 是 | 是 |
| Claude Code | 是 | 是 |
| Pi | 是 | 是 |
| OpenCode | 是 | 是 |
| Kiro CLI | 是：v2 JSON/JSONL 会话 | 是 |
| Cursor Agent | 部分：安全读取用户提示 | 是 |

Kiro CLI 的 legacy `.history` 文件只是输入历史，没有可靠的助手消息和工作区边界，因此不作为源会话。Cursor 的完整会话格式没有公开。接力棒不会猜测或修改这些私有格式，因此来自 Cursor 的接力包会明确标注可能缺少助手回复。

## 特性

- 全程本机运行，无账号、云服务、遥测或远程字体
- 会话列表只读取索引或 JSONL 元数据，选择会话时不加载完整正文
- 真正交棒时才读取并规范化 transcript
- 默认排除 system prompt、隐藏 reasoning、工具调用细节和工具输出
- 对常见 API Key、token、Authorization 头、JWT、URL 凭据和私钥做尽力而为的本地遮罩
- `精简` 模式保留第一条任务和最近 20 条上下文；`完整` 模式保留可安全读取的全部用户/助手文本
- 接力包目录权限为 `0700`，文件权限为 `0600`（Unix）
- 目标 Agent 保持自身原有的权限确认策略，不自动加入危险权限参数

## 技术栈

- Tauri 2
- Rust
- Preact + TypeScript + Vite
- npm

## 开发

需要 Node.js、npm、Rust 和 Tauri 的系统依赖。

```sh
npm install
npm run tauri dev
```

检查与构建：

```sh
npm run check
npm run build
cd src-tauri && cargo test
npm run tauri build -- --bundles app
```

macOS 会生成 `src-tauri/target/release/bundle/macos/接力棒.app`；本地构建使用 ad-hoc 签名便于直接试用，对外发布时仍应使用 Apple Developer ID 签名并公证。

只运行前端时，页面会显示“无法连接本地服务”，这是预期行为；会话发现和交棒都由 Tauri 的本地 Rust 后端提供。

## 本机数据

接力包保存在应用数据目录的 `handoffs/<uuid>/` 下：

```text
handoffs/<uuid>/
├── baton.json
├── HANDOFF.md
└── launch.command
```

源 Agent 的文件始终只读。接力棒只会写入自己的应用数据目录；启动目标 Agent 后，目标 Agent 会按自己的正常行为创建新会话。

生成的接力包最多保留 40 份，并在超过 7 天后于下次接力时自动清理。

遮罩是一道防护，不是泛用秘密检测器。接力包仍可能包含项目上下文，请把它当作本机私密数据，不要上传到公开位置。

## Agent 协作说明

仓库规则位于 `AGENTS.md`。UI 修改必须遵循 `.agents/skills/emil-design-eng/` 中安装并锁定的设计约束。
