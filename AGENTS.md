# Baton Agent Guide

## Project scope

Baton (接力棒) is a small, fast, local-first desktop utility for handing coding-agent context from one agent to another. Keep implementation work narrow: local session discovery, normalization, handoff, and launching. Do not add cloud services, accounts, telemetry, or unrelated platform features unless the user explicitly asks for them.

## Stack

- Tauri 2 desktop shell
- Rust backend under `src-tauri/`
- Preact + TypeScript + Vite frontend under `src/`
- npm for JavaScript dependency management

Prefer platform APIs, small focused dependencies, and lazy work. Full transcripts must not be loaded during list rendering.

## Required UI workflow

Before creating, changing, or reviewing UI, read `.agents/skills/emil-design-eng/SKILL.md` completely and apply it as a required design constraint.

In particular:

- Decide whether motion is necessary before adding it.
- Keep frequent and keyboard-driven interactions instant.
- Animate only `transform` and `opacity` when possible.
- Use explicit transition properties; never use `transition: all`.
- Give pressable controls a subtle active response.
- Respect `prefers-reduced-motion`.
- UI reviews must use the skill's required `Before | After | Why` table format.

The installed skill is managed by `skills-lock.json` and `.agents/skills/`. Do not edit the installed skill in place.

## Project agent context

Project-specific working notes live in `.agent/`. Keep durable instructions in this file and temporary plans or research notes in `.agent/`.

Do not place secrets, tokens, raw user transcripts, or machine-specific absolute paths in either location.

## Commands

- `npm install` — install frontend and Tauri CLI dependencies
- `npm run dev` — run the Vite frontend only
- `npm run check` — type-check without emitting files
- `npm run build` — type-check and build the frontend
- `npm run tauri dev` — run the desktop app; requires Rust and Tauri system prerequisites

## Engineering constraints

- Keep source-agent readers read-only.
- Never mutate another agent's private database as an import strategy.
- Put agent-specific behavior behind adapters rather than conditionals spread through the UI.
- Keep normalized data types independent of provider file formats.
- Add fixture-based parser tests before supporting a provider format.
- Preserve user-owned files and unrelated worktree changes.
- Do not implement product business behavior during foundation-only tasks.
