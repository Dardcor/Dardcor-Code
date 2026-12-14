# Dardcor Code v1.0.1 | Native Rust Desktop Workbench

**Dardcor Code** is a cross-platform desktop code editor with a local AI router. The default desktop workbench and router are implemented in Rust. An optional browser workbench is available through the `--web` command and includes an HTML, CSS, and JavaScript frontend served by the Rust application.

To run the desktop application from source:
```sh
cargo run --release -p dardcor-code -- .
```

`npm start` is also available as a convenience script and invokes the same Cargo command. Rust and Cargo are still required.

## Application Overview

<div align="center">

<img src="https://capsule-render.vercel.app/api?type=waving&color=0:0d0017,40:1a0033,80:2d0055,100:3d006e&height=240&section=header&text=DARDCOR%20CODE&fontSize=72&fontColor=d4b8ff&animation=fadeIn&fontAlignY=42&desc=Desktop%20Code%20Editor%20with%20Local%20AI%20Routing%20Engine&descAlignY=64&descSize=22&fontStyle=bold" width="100%"/>

<br/>

**Native Rust Desktop Code Editor with Local AI Routing**

[![License: MIT](public/badges/license.svg)](LICENSE.txt)
[![Latest Release](public/badges/release.svg)](https://github.com/Dardcor/Dardcor-Code/releases/latest)

**Rust Editor Workbench · Local AI Router · Native PTY Terminal · Git Integration · Windows, Linux, and macOS**

<br/>

<img src="public/showcase.png" alt="Dardcor Code Workbench & AI Assistant" width="100%" />

</div>

---

## Overview

**Dardcor Code** (`v1.0.1`) provides a native desktop workbench and local AI router implemented in Rust with `eframe`/`egui`, `syntect`, `portable-pty`, `axum`, and `tokio`. The desktop executable combines the editor, terminal, Git tools, extension support, and router. The separate `--web` entry point serves a browser workbench whose frontend is embedded HTML, CSS, and JavaScript.

The native desktop interface is the default application. The v1.0.1 workbench implements the v1.0.0 menus, panels, themes, icons, commands, and keyboard shortcuts natively in Rust; see [CHANGELOG.md](CHANGELOG.md) for release history.

---

## AI Architecture & Local Router

Dardcor Code embeds its Rust AI router in the `dardcor-code` process and binds it to loopback (`127.0.0.1:25128`). The embedded provider registry contains 148 providers. Provider settings and routing views are available in the native IDE (`Ctrl+Shift+R`).

<div align="center">
  <img src="public/router.png" alt="Dardcor Code AI Infrastructure Management" width="100%" />
</div>

### AI Capabilities
- **Multi-Provider Connectivity**: Connect to OpenAI, Anthropic Claude, Google Gemini, DeepSeek, Grok, Ollama, or a custom OpenAI-compatible API endpoint via API key, OAuth PKCE, or web cookies.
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
- Stable **Rust toolchain** with Cargo
- Platform build tools:
  - Windows: Visual Studio C++ Build Tools
  - Linux: `build-essential`, `pkg-config`, and the Wayland/X11 development libraries required by `eframe`
  - macOS: Xcode Command Line Tools
- **Node.js and npm** are optional. They are only needed to use the convenience scripts in `package.json`.

### Setup Instructions

1. **Clone the repository:**
   ```bash
   git clone https://github.com/Dardcor/Dardcor-Code.git
   cd Dardcor-Code
   ```

2. **Build and launch the native desktop workbench:**
   ```bash
   cargo run --release -p dardcor-code -- .
   ```

   To use the optional browser workbench instead:
   ```bash
   cargo run --release -p dardcor-code -- --web .
   ```

   If Node.js and npm are installed, `npm start` launches the same native desktop command.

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
| **Desktop Runtime** | Rust, `eframe`, and `egui` | Native cross-platform application window and workbench |
| **Desktop Workbench** | Rust and `egui` | Editor layout, panels, commands, and native interactions |
| **Text Buffer and Highlighting** | `dardcor-buffer`, `syntect`, and `egui_extras` | Text editing, syntax highlighting, and document state |
| **Terminal** | `portable-pty` and `vt100` | Native pseudo-terminal processes and terminal screen parsing |
| **AI Router** | Rust, Axum, and Tokio | Local loopback API and provider request handling |
| **Optional Browser Workbench** | Axum-served HTML, CSS, and JavaScript | Browser UI available through the `--web` command |
| **Build and Packaging** | Cargo and GitHub Actions | Rust workspace builds and Windows, Linux, and macOS packages |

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
