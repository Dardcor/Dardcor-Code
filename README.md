# Dardcor Code v1.0.1 · High-Performance Native Rust Core

**Dardcor Code** is an open-source desktop code editor (rebranded VS Code OSS) equipped with a high-performance **Native Rust AI Engine & Router** (`dardcor-code`).

To run the application:
```sh
npm start
```
`npm start` launches **Dardcor Code** with the native Rust AI Router running automatically in the background on port `25128` (ultra-lightweight ~15 MB RAM, supporting 143 AI providers, web cookies, and the full Next.js Dashboard UI).

You can also run the unified native binary directly:
```sh
cargo run --release -p dardcor-code -- .
```

## Application Overview

<div align="center">

<img src="https://capsule-render.vercel.app/api?type=waving&color=0:0d0017,40:1a0033,80:2d0055,100:3d006e&height=240&section=header&text=DARDCOR%20CODE&fontSize=72&fontColor=d4b8ff&animation=fadeIn&fontAlignY=42&desc=Desktop%20Code%20Editor%20with%20Local%20AI%20Routing%20Engine&descAlignY=64&descSize=22&fontStyle=bold" width="100%"/>

<br/>

**Desktop Code Editor Powered by Electron, Monaco Editor & Local AI Routing**

[![License: MIT](public/badges/license.svg)](LICENSE.txt)
[![Latest Release](public/badges/release.svg)](https://github.com/Dardcor/Dardcor-Code/releases/latest)
[![Node.js](public/badges/nodejs.svg)](https://nodejs.org)
[![TypeScript](public/badges/typescript.svg)](https://typescriptlang.org)
[![Electron](public/badges/electron.svg)](https://electronjs.org)

**Monaco Code Engine · Local AI Router · Native PTY Terminal · Git Integration · Multi-OS**

<br/>

<img src="public/showcase.png" alt="Dardcor Code Workbench & AI Assistant" width="100%" />

</div>

---

## Overview

**Dardcor Code** (`v1.0.1`) is an ultra-lightweight, open-source desktop code editor and development environment built **100% in Rust** (`eframe`/`egui`, `syntect`, `portable-pty`, `axum`, `tokio`). It integrates GPU-accelerated code editing, a native ConPTY terminal host, Git source control, sandboxed WASM extensions, and a unified local AI routing engine (`127.0.0.1:25128`) into a single native executable (`dardcor-code.exe`) consuming ~25–45 MB RAM.

The editor is designed for developers who want a fast, customizable editor with direct control over their AI providers, local models, and developer tooling without Electron memory bloat or remote lock-in.

---

## AI Architecture & Local Router

Dardcor Code embeds the complete **AI Router (143 Providers)** natively inside the application in Rust. Instead of routing completions through external relays or separate Node.js servers, the built-in router runs directly inside `dardcor-code` on loopback (`127.0.0.1:25128`) and renders its live Usage Topology, API Key manager, Combo failover, and Provider catalog natively inside the IDE (`Ctrl+Shift+R`).

<div align="center">
  <img src="public/router.png" alt="Dardcor Code AI Infrastructure Management" width="100%" />
</div>

### AI Capabilities
- **Multi-Provider Connectivity (143 Providers)**: Connect to OpenAI, Anthropic Claude, Google Gemini, DeepSeek, Grok, Ollama, or any custom OpenAI-compatible API endpoint via API Key, OAuth PKCE, or Web Cookies.
- **Local Model Routing**: Point completions and agent tasks directly to local inference runtimes like Ollama or vLLM running on your local network.
- **Visual Topology & Analytics**: Monitor token consumption, cost estimates, active connections, and routing graph live inside Dardcor Code.
- **Privacy-First Credentials**: API tokens and model configurations are stored strictly on your local disk (`~/.dardcor/provider/`). No telemetry relays or third-party credential proxies.
- **Context-Aware AI Chat Sidebar**: Integrated right-hand `CHAT` sidebar (`Ctrl+Alt+I`) with active file context (`{/}`), file attachments, code block extraction/insertion, and multi-mode (`Agent`, `Ask`, `Edit`) support.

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
- **Node.js**: v20.x or later (v24.x supported)
- **npm**: v10.x or later
- **Python**: 3.9+ (required for native node-gyp bindings like `node-pty`)
- **C/C++ Build Tools**:
  - Windows: Visual Studio C++ Build Tools
  - Linux: `build-essential` and `libsecret-1-dev`
  - macOS: Xcode Command Line Tools

### Setup Instructions

1. **Clone the repository:**
   ```bash
   git clone https://github.com/Dardcor/Dardcor-Code.git
   cd Dardcor-Code
   ```

2. **Install dependencies:**
   ```bash
   npm install
   ```

3. **Compile the full application (client, Dardcor chat extension & local router):**
   ```bash
   npm run compile
   ```
   *To compile individual components:*
   ```bash
   npm run compile-client   # Compiles workbench and Monaco editor
   npm run compile-dardcor-chat  # Compiles the Dardcor chat extension
   npm run compile-router   # Builds local AI Router standalone bundle
   ```

4. **Launch Dardcor Code:**
   ```bash
   npm start
   ```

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
| **Application Runtime** | Electron & Node.js | Cross-platform desktop shell, IPC communication, and OS lifecycle management |
| **Workbench & UI** | TypeScript & HTML5 | Main window layout, dockable views, activity bar, and editor orchestration |
| **Code Editor** | Monaco Editor | High-performance text buffer, tokenization, language services, and minimap |
| **Terminal Host** | xterm.js + PtyHost (`node-pty`) | Native pseudo-terminal process spawning and ANSI stream rendering |
| **AI Routing Service** | Next.js Standalone (`.dardcor-router`) | Local port 25128 proxy for multi-provider API calls and model parameter dispatching |
| **Build Pipeline** | Gulp, esbuild, TypeScript | Incremental build orchestration, bundling, and distribution packaging |

---

## Security

Dardcor Code enforces local credential isolation:
- AI provider tokens and custom endpoints remain exclusively on your local machine.
- Loopback-only communication prevents external network tampering with the AI router.
- Full security disclosures and reporting instructions are detailed in [SECURITY.md](SECURITY.md).

---

## Contributing

Contributions, bug reports, and pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) for local development workflows, code standards, and verification guidelines.

---

## License

This project is licensed under the [MIT License](LICENSE.txt).

Copyright (c) 2026 - present **Dardcor Corporation**.
