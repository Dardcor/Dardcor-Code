# Contributing to Dardcor Code

Thank you for your interest in contributing to **Dardcor Code**! We welcome bug fixes, documentation improvements, performance optimizations, and feature enhancements.

This document provides setup instructions, architectural context, and coding standards to help you get started.

---

## Code of Conduct

We are committed to providing a welcoming, inclusive, and collaborative environment for all contributors. Please communicate respectfully, focus on constructive feedback, and treat fellow community members with professionalism.

---

## Development Prerequisites

Before building Dardcor Code locally, ensure you have the following installed:

| Requirement | Recommended Version | Notes |
|-------------|---------------------|-------|
| **Rust** | stable, with Cargo | Builds the native desktop application |
| **Node.js / npm** | v20.x or later / v10.x or later | Only to run the `npm` wrapper scripts, which invoke Cargo |
| **Git** | 2.30+ | Source code version control |

### Native Build Tools by OS
- **Windows**: Install the Visual Studio C++ Build Tools (MSVC toolchain used by Rust), via the Visual Studio Installer with the "Desktop development with C++" workload.
- **Linux (Ubuntu/Debian)**: `sudo apt-get install build-essential` plus the graphics/X11 development libraries required by the native GUI crates.
- **macOS**: `xcode-select --install`

---

## Setting Up Your Local Environment

1. **Fork and clone the repository:**
   ```bash
   git clone https://github.com/Dardcor/Dardcor-Code.git
   cd Dardcor-Code
   ```

2. **Build the project:**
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

## Development Workflow & Scripts

The `npm` scripts are thin wrappers around Cargo (see `package.json`):

### Build & Run
- `npm start` — Launches the GUI: `cargo run --release -p dardcor-code -- .`
- `npm run build` — Builds the release binary: `cargo build --release -p dardcor-code`

### Testing
- `npm test` — Runs the workspace test suite: `cargo test --workspace`

---

## Project Structure Overview

Dardcor Code is a Rust workspace; the main crates under `crates/` are:

```
Dardcor-Code/
├── crates/
│   ├── dardcor-editor/         # GUI workbench and ACP client
│   ├── dardcor-agent-engine/
│   ├── dardcor-tools/
│   ├── dardcor-buffer/
│   ├── dardcor-storage/
│   ├── dardcor-extensions/
│   └── dardcor-code/           # The dardcor-code binary
├── public/                     # Static assets, application icons, and preview screenshots
├── package.json                # npm wrappers around the Cargo commands above
└── README.md                   # Project documentation and showcase
```

---

## Coding Standards

### TypeScript Best Practices
- **Strict Typing**: Provide explicit types for function arguments, return values, and exported interfaces. Avoid `any` where a concrete type, generic, or `unknown` is applicable.
- **Resource Disposal**: Implement `IDisposable` and register event listeners or timer handles in `DisposableStore` to prevent memory leaks in the workbench renderer.
- **Async Hygiene**: Use `async`/`await` consistently. Propagate `CancellationToken` instances for long-running or cancelable background operations.

### Comment Hygiene (Anti-Slop)
- Do not write comments that merely restate what the code clearly does (e.g., avoid `// set name to string` or `// loop through items`).
- Write comments to document:
  - *Why* a non-standard pattern or workaround was used.
  - Concurrency invariants or lifecycle order requirements.
  - OS-specific quirks (e.g., Windows path handling, macOS keybindings).

---

## Submitting a Pull Request

1. **Create a Topic Branch:**
   Branch off from the latest `main`:
   ```bash
   git checkout -b feature/your-feature-name
   # or
   git checkout -b fix/issue-description
   ```

2. **Commit Your Changes:**
   Use clear, conventional commit messages:
   - `feat: add model token counter in AI chat status bar`
   - `fix: resolve terminal scroll glitch on Windows resize`
   - `docs: update keyboard shortcuts in README`
   - `perf: optimize Monaco editor tokenization caching`

3. **Verify Locally Before Opening a PR:**
   - [ ] Application builds successfully (`npm run build`).
   - [ ] Relevant tests pass without regression (`npm test`).
   - [ ] No temporary debug statements or secrets committed.

4. **Open the Pull Request:**
   - Provide a concise description of the motivation and changes made.
   - Reference any related issue numbers (e.g., `Closes #42`).
   - For UI changes, attach screenshots or a brief recording demonstrating the before and after state.
