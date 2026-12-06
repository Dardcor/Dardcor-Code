# Rust extension host

The desktop **Extensions** menu dispatches commands on the active document. Built-in Rust implementations implement the **Extension** trait. Additional Rust extensions compile to standalone WebAssembly modules for the **wasm32-unknown-unknown** target. Use **Extensions → Load Rust extension…** to load a module for the current workspace session.

## Module interface (v1)

Export linear memory as `memory` and export these three functions with the C ABI.

| Export | Result |
| --- | --- |
| `dardcor_manifest() -> u64` | UTF-8 JSON containing `api: 1`, the extension name, and commands with unique `id` and `title` fields. |
| `dardcor_alloc(length: u32) -> u32` | Writable offset for exactly the requested number of bytes. |
| `dardcor_run(offset: u32, length: u32) -> u64` | Receives UTF-8 JSON containing `command`, `text`, and `cursor_byte`. Returns JSON containing one string field named `message`, `replace`, or `error`. |

Both 64-bit results pack the offset in the upper 32 bits and the byte length in the lower 32 bits. The host creates a fresh instance per invocation and discards its memory after reading the result. The extension receives a copy of the active buffer. Replacement text enters the editor as an unsaved change. Modules have no host imports. Each instance can allocate up to 32 MiB of linear memory and execute up to 20 million units of interpreter fuel.

The fixture in **tests/fixtures/editor_probe.rs** is a compilable Rust extension. From the repository root:

```sh
rustup target add wasm32-unknown-unknown
rustc --edition=2021 --target wasm32-unknown-unknown -O crates/dardcor-extensions/tests/fixtures/editor_probe.rs -o target/editor-probe.wasm
```
