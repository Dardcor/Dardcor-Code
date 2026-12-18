# Dardcor Code v1.0.1 · High-Performance Native Rust Core

**Dardcor Code** is an open-source desktop code editor (rebranded VS Code OSS) with a local **ACP agent client** (`dardcor-code`). The editor spawns detected local ACP agents as child processes — including OpenCode, Antigravity (`agy`), Codex via the `codex-acp` adapter, Claude Code via `claude-agent-acp`, and Gemini CLI — and supports custom agents configured in `~/.dardcor/agents.json`.

To run the application:
```sh
npm start
```
`npm start` runs `cargo run --release -p dardcor-code -- .` and launches the native desktop GUI.

You can also run the unified native binary directly:
```sh
cargo run --release -p dardcor-code -- .
```

## Application Overview

<div align="center">

<img src="https://capsule-render.vercel.app/api?type=waving&color=0:0d0017,40:1a0033,80:2d0055,100:3d006e&height=240&section=header&text=DARDCOR%20CODE&fontSize=72&fontColor=d4b8ff&animation=fadeIn&fontAlignY=42&desc=Desktop%20Code%20Editor%20with%20Local%20ACP%20Agents&descAlignY=64&descSize=22&fontStyle=bold" width="100%"/>

<br/>

**Desktop Code Editor Powered by Electron, Monaco Editor & Local ACP Agents**

[![License: MIT](public/badges/license.svg)](LICENSE.txt)
[![Latest Release](public/badges/release.svg)](https://github.com/Dardcor/Dardcor-Code/releases/latest)
[![Node.js](public/badges/nodejs.svg)](https://nodejs.org)
[![TypeScript](public/badges/typescript.svg)](https://typescriptlang.org)
[![Electron](public/badges/electron.svg)](https://electronjs.org)

**Monaco Code Engine · Local ACP Agents · Native PTY Terminal · Git Integration · Multi-OS**

<br/>

<img src="public/showcase.png" alt="Dardcor Code Workbench & AI Assistant" width="100%" />

</div>

---

## Overview

**Dardcor Code** (`v1.0.1`) is an ultra-lightweight, open-source desktop code editor and development environment built **100% in Rust** (`eframe`/`egui`, `syntect`, `portable-pty`). It integrates GPU-accelerated code editing, a native ConPTY terminal host, Git source control, sandboxed WASM extensions, and local ACP agents spawned by the editor into a single native executable (`dardcor-code.exe`) consuming ~25–45 MB RAM.

The editor is designed for developers who want a fast, customizable editor with direct control over the local ACP agents they launch and their developer tooling without Electron memory bloat or remote lock-in.

---

## AI Architecture & Local ACP Agents

Dardcor Code does not embed its own AI provider service. Instead, the editor spawns a detected local ACP agent as a child process and talks to it over stdio JSON-RPC. Each agent runs as its own process with its own session; the editor serves the agent's filesystem and terminal requests, and permission requests for edits and commands are presented for approval in the editor.

### AI Capabilities
- **Local ACP agents spawned by the editor**: Detected agents include OpenCode (`opencode acp`), Antigravity (`agy acp`), Codex via the `codex-acp` adapter, Claude Code via `claude-agent-acp`, and Gemini CLI. Custom agents can be configured in `~/.dardcor/agents.json`.
- **Pick an agent in chat**: Use the agent picker popup in the chat to choose which spawned agent processes the conversation. The View menu's **Agents (ACP)** item opens the Agents page.
- **Permission approval in the editor**: Edits and commands requested by an agent require approval in the editor, and filesystem/terminal requests from the agent are served by the editor.
- **No built-in fallback agent**: The previous built-in fallback has been removed; chat runs against a spawned external ACP agent process.
- **Credentials belong to each agent**: Dardcor Code does not store provider API keys. Each external agent manages its own sign-in and credentials in its own storage.
- **Context-Aware AI Chat Sidebar**: Integrated right-hand `CHAT` sidebar with active file context, file attachments, and code block extraction/insertion.

---

## Key Features

### 🖥️ Native Rust Desktop Workbench
- **Authentic Dark Obsidian + Neon Violet UI**: Built natively in Rust with `#000000` canvas, `#262335` borders, `#7C4DFF` glowing accents, Activity Bar, recursive Explorer Tree + Outline + Timeline, Bottom Panel, Status Bar, and Command Palette (`Ctrl+Shift+P`).
- **Quick Open & Go to Line**: Instant fuzzy file switching (`Ctrl+P`) and line jumping (`Ctrl+G`).

### 📝 Syntax-Highlighted Code Editor
- **74 Languages & 20 Themes Compiled Statically**: Native highlighting for Rust, TypeScript, JavaScript, Python, Go, C/C++, HTML, CSS, JSON, Markdown, YAML, TOML, SQL, Shell scripts, and more with line-number gutter and Find/Replace (`Ctrl+F`).
- **LSP Support**: Language Server Protocol integration (`rust-analyzer`) for hover, go-to-definition, and completions.

### ⌨️ Native PTY Terminal
- **Hardware-Accelerated Rendering**: Full ANSI-colored `vt100` terminal screen inside the integrated bottom panel (`Ctrl+``).
- **Native Process Host**: Direct `portable-pty` / Windows ConPTY spawning PowerShell, CMD, Bash, or Zsh with zero Node.js overhead.

### 🌿 Git & Source Control
- **Staging, Commits & Side-by-Side Diffs**: View workspace changes, stage/unstage files, inspect diffs inline, and generate AI commit messages or automated code reviews.

---

## Downloads & Platform Compatibility

Dardcor Code releases pre-compiled binaries for Windows, Linux, and macOS. Downloads, release notes, and SHA-256 checksums are available on the [Releases page](https://github.com/Dardcor/Dardcor-Code/releases/latest).

| Operating System | Architecture | Available Package Formats |
|------------------|--------------|---------------------------|
| **Windows** | x64, ARM64, IA32 | User Setup (`.exe`), System Setup (`.exe`), MSI Installer (`.msi`), Portable (`.zip`) |
| **Linux** | x64, ARM64, ARMhf | Debian/Ubuntu (`.deb`), RedHat/Fedora (`.rpm`), AppImage (`.AppImage`), Archive (`.tar.gz`) |
| **macOS** | Apple Silicon (ARM64), Intel (x64) | DMG Disk Image (`.dmg`), Application Archive (`.zip`, `.tar.gz`) |

Automatic updates are managed via `updater.json` with SHA-256 hash verification for all release packages.

---

## Quick Start (Build From Source)

### Prerequisites
- **Rust**: stable toolchain with Cargo
- **Node.js / npm**: only to run the `npm` wrapper scripts below (`npm start` and `npm run build` invoke Cargo)
- **Git**: source code version control

### Setup Instructions

1. **Clone the repository:**
   ```bash
   git clone https://github.com/Dardcor/Dardcor-Code.git
   cd Dardcor-Code
   ```

2. **Build the application:**
   ```bash
   npm run build
   ```
   (`npm run build` runs `cargo build --release -p dardcor-code`.)

3. **Launch Dardcor Code:**
   ```bash
   npm start
   ```
   (`npm start` runs `cargo run --release -p dardcor-code -- .`.)

---

## Keyboard Shortcuts

| Shortcut | Command |
|----------|---------|
| `Ctrl+Shift+P` / `Cmd+Shift+P` | Show Command Palette |
| `Ctrl+P` / `Cmd+P` | Quick Open File |
| `Ctrl+,` / `Cmd+,` | Open Settings |
| `Ctrl+B` / `Cmd+B` | Toggle Primary Sidebar |
| `` Ctrl+` `` / `` Cmd+` `` | Toggle Integrated Terminal |
| `Ctrl+Shift+E` / `Cmd+Shift+E` | Focus File Explorer |
| `Ctrl+Shift+F` / `Cmd+Shift+F` | Search Across Files |
| `Ctrl+Shift+G` / `Cmd+Shift+G` | Focus Source Control |
| `Ctrl+Shift+X` / `Cmd+Shift+X` | Open Extensions |
| `Ctrl+\` / `Cmd+\` | Split Editor Group |
| `Ctrl+F` / `Cmd+F` | Find in Active File |
| `Ctrl+H` / `Cmd+H` | Replace in Active File |
| `Ctrl+S` / `Cmd+S` | Save File |
| `Ctrl+W` / `Cmd+W` | Close Active Editor Tab |

---

## Architecture & Technology Stack

| Layer | Component | Function |
|-------|-----------|----------|
| **GUI / Workbench** | `eframe`/`egui` (Rust) | Native desktop window, layout, chat, and Agents page |
| **Code Editor** | Own text buffer + `syntect` highlighting | Editing and syntax highlighting |
| **Terminal** | `portable-pty` + `vt100` (as library crates) | Integrated terminal process host and screen rendering |
| **Agents** | ACP over stdio JSON-RPC to external processes | The editor spawns detected local agents, serves their filesystem/terminal requests, and asks for permission approval |
| **Build Pipeline** | Cargo workspace | `npm start` / `npm run build` / `npm test` wrap the Cargo commands for `dardcor-code` |

---

## Security

Dardcor Code enforces a local-only agent posture:
- Provider credentials are managed by each spawned ACP agent in its own storage; Dardcor Code does not store provider API keys.
- No server listens for agents: the editor spawns local agent processes, serves their filesystem/terminal requests, and asks for approval before edits and commands.
- Full security disclosures and reporting instructions are detailed in [SECURITY.md](SECURITY.md).

---

## Contributing

Contributions, bug reports, and pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) for local development workflows, code standards, and verification guidelines.

---

## License

This project is licensed under the [MIT License](LICENSE.txt).

Copyright (c) 2026 - present **Dardcor Corporation**.
