# Inventaris Paritas Dardcor Code v1.0.1 vs v1.0.0 (`af7bbc31`)

Dihasilkan secara terprogram dari komit referensi `af7bbc31` oleh `scripts/parity/extract_v1.mjs` + `scripts/parity/build_inventory.mjs`.

## Ringkasan Angka (TERVERIFIKASI / Total)

| Area | Sumber | Jumlah Item | TERVERIFIKASI | TERUJI | BELUM | DITUNDA | Detail File |
|---|---|---|---|---|---|---|---|
| Workbench Parts | `src/dc/workbench/browser/parts/` | 20 | 0 | 0 | 20 | 0 | [WORKBENCH.md](./WORKBENCH.md) |
| Workbench Contrib | `src/dc/workbench/contrib/` | 99 | 0 | 0 | 99 | 0 | [WORKBENCH.md](./WORKBENCH.md) |
| Tema UI | `extensions/**/themes/*.json` | 20 | 0 | 0 | 20 | 0 | [WORKBENCH.md](./WORKBENCH.md) |
| Built-in Extensions | `extensions/*/` | 93 | 0 | 0 | 82 | 11 | [WORKBENCH.md](./WORKBENCH.md) |
| Agent / Chat Commands | `extensions/dardcor/package.json` | 106 | 0 | 0 | 106 | 0 | [EXTENSION_DARDCOR.md](./EXTENSION_DARDCOR.md) |
| Agent LM Tools | `extensions/dardcor/package.json` | 56 | 0 | 0 | 56 | 0 | [EXTENSION_DARDCOR.md](./EXTENSION_DARDCOR.md) |
| Agent Providers/Participants/Skills/Prompts | `extensions/dardcor/package.json` | 38 | 0 | 0 | 38 | 0 | [EXTENSION_DARDCOR.md](./EXTENSION_DARDCOR.md) |
| Router API Endpoints | `.dardcor-router/src/app/api/**/route.js` | 177 | 0 | 0 | 177 | 0 | [ROUTER.md](./ROUTER.md) |
| Router Dashboard Pages | `.dardcor-router/src/app/**/page.js` | 30 | 0 | 0 | 30 | 0 | [ROUTER.md](./ROUTER.md) |
| Router Providers & Translators | `.dardcor-router/open-sse/` | 201 | 0 | 0 | 196 | 5 | [ROUTER.md](./ROUTER.md) |
| Alur Gagal & Recovery | `AGENTS.md §5` | 7 | 0 | 0 | 7 | 0 | Di bawah |
| Fitur Menunggu Keputusan Pemilik | `AGENTS.md §7` | 3 | 0 | 0 | 0 | 3 | Di bawah |

Total baris inventaris terlacak: **850** item (0 TERVERIFIKASI, 19 DITUNDA menunggu ADR/keputusan pemilik).

Metric registrasi statis di `src/dc/`: 1485 `registerAction2`, 534 `MenuRegistry.appendMenuItem`, 25 `registerKeybindingRule`, 217 `registerConfiguration`, 930 `registerColor`. Extension `dardcor` mendeklarasikan 173 properti konfigurasi.

## Alur Gagal P0 (Wajib Teruji)

| ID | area | file sumber v1.0.0 | perilaku | prioritas P0/P1/P2 | status | nama tes / bukti |
|---|---|---|---|---|---|---|
| FAIL-001 | failures/network | `extensions/dardcor/` | Alur offline saat memanggil router / AI provider mengembalikan error terstruktur ke UI tanpa panic | P0 | BELUM | - |
| FAIL-002 | failures/auth | `.dardcor-router/src/app/api/v1/` | Kredensial/API key atau OAuth token salah menghasilkan HTTP 401 + pesan UI yang jelas | P0 | BELUM | - |
| FAIL-003 | failures/ratelimit | `.dardcor-router/open-sse/executors/` | HTTP 429 / quota exhausted memicu fallback combo atau cooldown terobservasi | P0 | BELUM | - |
| FAIL-004 | failures/stream | `.dardcor-router/open-sse/translator/` | SSE stream terputus di tengah respons menampilkan status error parsial dan tidak hang | P0 | BELUM | - |
| FAIL-005 | failures/files | `src/dc/workbench/services/textfile/` | Pembukaan file besar melewati batas atau streaming buffer dengan peringatan UI responsif | P0 | BELUM | - |
| FAIL-006 | failures/encoding | `src/dc/workbench/services/textfile/` | Deteksi dan preserve encoding non-UTF-8 (UTF-16 LE/BE, BOM, CRLF/LF) | P0 | BELUM | - |
| FAIL-007 | failures/dirtyclose | `src/dc/workbench/contrib/files/` | Konfirmasi simpan/buang/batal saat menutup tab atau jendela dengan perubahan belum disimpan | P0 | BELUM | - |

## Item Menunggu Keputusan Pemilik (DITUNDA)

| ID | area | file sumber v1.0.0 | perilaku | prioritas P0/P1/P2 | status | nama tes / bukti |
|---|---|---|---|---|---|---|
| DEF-001 | security/mitm | `crates/dardcor-mitm/` | Proxy MITM HTTPS dan instalasi root CA sistem (menunggu keputusan pemilik) | P2 | DITUNDA | AGENTS.md Bagian 7 |
| DEF-002 | router/web-cookie | `.dardcor-router/open-sse/executors/chatgpt-web.js` | Provider berbasis cookie web, pemecah anti-bot/CAPTCHA, penyamaran identitas klien (menunggu keputusan pemilik) | P2 | DITUNDA | AGENTS.md Bagian 7 |
| DEF-003 | extensions/js-host | `src/dc/workbench/services/extensions/` | Eksekusi extension VS Code berbasis JavaScript (statis vs Node sidecar host) (menunggu keputusan pemilik / ADR-005) | P1 | DITUNDA | AGENTS.md Bagian 7 + ADR-005 |
