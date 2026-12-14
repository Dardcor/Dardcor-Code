import fs from 'node:fs';
import path from 'node:path';

const ROOT = process.cwd();
const report = JSON.parse(fs.readFileSync(path.join(ROOT, 'scripts/parity/v1_report.json'), 'utf8'));
const outDir = path.join(ROOT, 'docs/parity');
fs.mkdirSync(outDir, { recursive: true });

const P0_CONTRIBS = new Set([
  'chat', 'files', 'search', 'git', 'terminal', 'debug', 'extensions',
  'preferences', 'themes', 'quickaccess', 'markers', 'output', 'outline',
  'scm', 'inlineChat', 'inlineCompletions', 'codeActions', 'format', 'folding',
  'modernUI', 'limitIndicator', 'testing', 'workspace', 'workspaces', 'localHistory',
]);

const DEFERRED_PATTERNS = {
  mitm: 'DITUNDA',
  cookie: 'DITUNDA',
};

const WEB_COOKIE_PROVIDERS = new Set([
  'chatgpt-web', 'deepseek-web', 'gemini-web', 'grok-web', 'muse-web',
]);

function row(id, area, source, behavior, prio, status, evidence = '-') {
  return `| ${id} | ${area} | \`${source}\` | ${behavior.replace(/\|/g, '\\|')} | ${prio} | ${status} | ${evidence} |`;
}

const HDR = '| ID | area | file sumber v1.0.0 | perilaku | prioritas P0/P1/P2 | status | nama tes / bukti |\n|---|---|---|---|---|---|---|';

const wbRows = [];
report.workbench.partDirs.forEach((p, idx) => {
  const id = `WB-PART-${String(idx + 1).padStart(3, '0')}`;
  wbRows.push(row(id, 'workbench/parts', `src/dc/workbench/browser/parts/${p}`, `Render dan kelola part UI workbench \`${p}\``, 'P0', 'BELUM'));
});
report.workbench.contribDirs.forEach((c, idx) => {
  const id = `WB-CONTRIB-${String(idx + 1).padStart(3, '0')}`;
  const prio = P0_CONTRIBS.has(c) ? 'P0' : 'P1';
  wbRows.push(row(id, 'workbench/contrib', `src/dc/workbench/contrib/${c}/`, `Kontribusi fitur \`${c}\` (${c}) setara v1.0.0`, prio, 'BELUM'));
});
report.workbench.themeJsonFiles.forEach((t, idx) => {
  const id = `WB-THEME-${String(idx + 1).padStart(3, '0')}`;
  wbRows.push(row(id, 'themes', t, `Definisi token tema & warna UI dari \`${path.basename(t)}\``, 'P0', 'BELUM'));
});
report.workbench.builtinExtensions.forEach((e, idx) => {
  const id = `WB-BEXT-${String(idx + 1).padStart(3, '0')}`;
  const isRuntimeJs = ['git', 'github', 'markdown-language-features', 'typescript-language-features', 'json-language-features', 'css-language-features', 'html-language-features', 'php-language-features', 'emmet', 'merge-conflict', 'media-preview'].includes(e);
  const status = isRuntimeJs ? 'DITUNDA' : 'BELUM';
  const note = isRuntimeJs ? 'Menunggu ADR-005 (extension host JS vs port native Rust)' : '-';
  wbRows.push(row(id, 'builtin-ext', `extensions/${e}/`, `Extension bawaan \`${e}\` (grammars/themes/kontribusi)`, isRuntimeJs ? 'P1' : 'P2', status, note));
});

const failureRows = [
  row('FAIL-001', 'failures/network', 'extensions/dardcor/', 'Alur offline saat memanggil router / AI provider mengembalikan error terstruktur ke UI tanpa panic', 'P0', 'BELUM'),
  row('FAIL-002', 'failures/auth', '.dardcor-router/src/app/api/v1/', 'Kredensial/API key atau OAuth token salah menghasilkan HTTP 401 + pesan UI yang jelas', 'P0', 'BELUM'),
  row('FAIL-003', 'failures/ratelimit', '.dardcor-router/open-sse/executors/', 'HTTP 429 / quota exhausted memicu fallback combo atau cooldown terobservasi', 'P0', 'BELUM'),
  row('FAIL-004', 'failures/stream', '.dardcor-router/open-sse/translator/', 'SSE stream terputus di tengah respons menampilkan status error parsial dan tidak hang', 'P0', 'BELUM'),
  row('FAIL-005', 'failures/files', 'src/dc/workbench/services/textfile/', 'Pembukaan file besar melewati batas atau streaming buffer dengan peringatan UI responsif', 'P0', 'BELUM'),
  row('FAIL-006', 'failures/encoding', 'src/dc/workbench/services/textfile/', 'Deteksi dan preserve encoding non-UTF-8 (UTF-16 LE/BE, BOM, CRLF/LF)', 'P0', 'BELUM'),
  row('FAIL-007', 'failures/dirtyclose', 'src/dc/workbench/contrib/files/', 'Konfirmasi simpan/buang/batal saat menutup tab atau jendela dengan perubahan belum disimpan', 'P0', 'BELUM'),
];

const deferredRows = [
  row('DEF-001', 'security/mitm', 'crates/dardcor-mitm/', 'Proxy MITM HTTPS dan instalasi root CA sistem (menunggu keputusan pemilik)', 'P2', DEFERRED_PATTERNS.mitm, 'AGENTS.md Bagian 7'),
  row('DEF-002', 'router/web-cookie', '.dardcor-router/open-sse/executors/chatgpt-web.js', 'Provider berbasis cookie web, pemecah anti-bot/CAPTCHA, penyamaran identitas klien (menunggu keputusan pemilik)', 'P2', DEFERRED_PATTERNS.cookie, 'AGENTS.md Bagian 7'),
  row('DEF-003', 'extensions/js-host', 'src/dc/workbench/services/extensions/', 'Eksekusi extension VS Code berbasis JavaScript (statis vs Node sidecar host) (menunggu keputusan pemilik / ADR-005)', 'P1', 'DITUNDA', 'AGENTS.md Bagian 7 + ADR-005'),
];

const extRows = [];
report.dardcorExtension.commands.forEach((cmd, idx) => {
  extRows.push(row(`EXT-CMD-${String(idx + 1).padStart(3, '0')}`, 'dardcor/command', 'extensions/dardcor/package.json', `Command \`${cmd.id}\` (${cmd.title})`, idx < 25 ? 'P0' : 'P1', 'BELUM'));
});
report.dardcorExtension.languageModelTools.forEach((t, idx) => {
  extRows.push(row(`EXT-TOOL-${String(idx + 1).padStart(3, '0')}`, 'dardcor/lm-tool', 'extensions/dardcor/package.json', `Language model tool \`${t.name}\``, 'P0', 'BELUM'));
});
report.dardcorExtension.languageModelChatProviders.forEach((p, idx) => {
  extRows.push(row(`EXT-PROV-${String(idx + 1).padStart(3, '0')}`, 'dardcor/provider', 'extensions/dardcor/package.json', `LM Chat Provider \`${p.vendor || p.id || p.name}\``, 'P0', 'BELUM'));
});
report.dardcorExtension.chatParticipants.forEach((p, idx) => {
  extRows.push(row(`EXT-PART-${String(idx + 1).padStart(3, '0')}`, 'dardcor/participant', 'extensions/dardcor/package.json', `Chat participant \`${p.id}\` (commands: ${p.commands.join(', ') || 'none'})`, 'P0', 'BELUM'));
});
report.dardcorExtension.chatSkills.forEach((s, idx) => {
  extRows.push(row(`EXT-SKILL-${String(idx + 1).padStart(3, '0')}`, 'dardcor/skill', 'extensions/dardcor/package.json', `Chat skill \`${s.name}\``, 'P1', 'BELUM'));
});
report.dardcorExtension.chatPromptFiles.forEach((pf, idx) => {
  extRows.push(row(`EXT-PRMT-${String(idx + 1).padStart(3, '0')}`, 'dardcor/prompt-file', 'extensions/dardcor/package.json', `Bundled prompt file \`${pf.path || pf.name}\``, 'P1', 'BELUM'));
});

const rtrRows = [];
report.router.apiRoutes.forEach((r, idx) => {
  const short = r.replace('.dardcor-router/', '');
  const isV1Core = short.startsWith('src/app/api/v1/');
  const isOauth = short.includes('/oauth/');
  rtrRows.push(row(`RTR-API-${String(idx + 1).padStart(3, '0')}`, 'router/api', r, `HTTP endpoint \`${short}\``, isV1Core || isOauth ? 'P0' : 'P1', 'BELUM'));
});
report.router.uiPages.forEach((p, idx) => {
  rtrRows.push(row(`RTR-UI-${String(idx + 1).padStart(3, '0')}`, 'router/dashboard', p, `Halaman dashboard router \`${p.replace('.dardcor-router/', '')}\``, 'P1', 'BELUM'));
});
report.router.providerKeys.forEach((pk, idx) => {
  const status = WEB_COOKIE_PROVIDERS.has(pk) ? 'DITUNDA' : 'BELUM';
  const ev = WEB_COOKIE_PROVIDERS.has(pk) ? 'AGENTS.md Bagian 7 (cookie/anti-bot)' : '-';
  rtrRows.push(row(`RTR-PROV-${String(idx + 1).padStart(3, '0')}`, 'router/provider', `.dardcor-router/open-sse/providers/registry/${pk}.js`, `Registrasi provider \`${pk}\``, ['openai', 'anthropic', 'gemini', 'antigravity', 'codex', 'claude', 'github', 'openrouter', 'deepseek', 'ollama-local'].includes(pk) ? 'P0' : 'P1', status, ev));
});
report.router.translators.forEach((tr, idx) => {
  rtrRows.push(row(`RTR-TR-${String(idx + 1).padStart(3, '0')}`, 'router/translator', tr, `Penerjemah request/SSE \`${path.basename(tr)}\``, 'P0', 'BELUM'));
});

fs.writeFileSync(
  path.join(outDir, 'WORKBENCH.md'),
  `# Inventaris Paritas Workbench & UI (v1.0.0 ref \`${report.ref}\`)\n\nDiekstrak terprogram oleh \`scripts/parity/extract_v1.mjs\`.\n- Parts: ${report.workbench.partDirs.length}\n- Contrib modules: ${report.workbench.contribDirs.length}\n- Tema JSON: ${report.workbench.themeJsonFiles.length}\n- Built-in extensions: ${report.workbench.builtinExtensions.length}\n- Registrasi kode sumber v1.0.0: \`registerAction2\` = ${report.workbench.registrations.registerAction2.total}, \`appendMenuItem\` = ${report.workbench.registrations.appendMenuItem.total}, \`registerConfiguration\` = ${report.workbench.registrations.registerConfiguration.total}, \`registerColor\` = ${report.workbench.registrations.registerColor.total}\n\n## Daftar Item\n\n${HDR}\n${wbRows.join('\n')}\n`,
);

fs.writeFileSync(
  path.join(outDir, 'EXTENSION_DARDCOR.md'),
  `# Inventaris Paritas Extension Dardcor (v1.0.0 ref \`${report.ref}\`)\n\nSumber utama: \`extensions/dardcor/package.json\`.\n- Commands: ${report.dardcorExtension.commands.length}\n- Language model tools: ${report.dardcorExtension.languageModelTools.length}\n- Chat providers: ${report.dardcorExtension.languageModelChatProviders.length}\n- Chat participants: ${report.dardcorExtension.chatParticipants.length}\n- Chat skills: ${report.dardcorExtension.chatSkills.length}\n- Prompt files: ${report.dardcorExtension.chatPromptFiles.length}\n- Configuration properties: ${report.dardcorExtension.configurationPropertiesCount} (lintas ${report.dardcorExtension.configurationSections.length} bagian)\n- Keybindings: ${report.dardcorExtension.keybindingsCount}\n\n${HDR}\n${extRows.join('\n')}\n`,
);

fs.writeFileSync(
  path.join(outDir, 'ROUTER.md'),
  `# Inventaris Paritas Router AI & Dashboard (v1.0.0 ref \`${report.ref}\`)\n\nSumber utama: \`.dardcor-router/\`.\n- API route files: ${report.router.apiRoutesCount}\n- Dashboard pages: ${report.router.uiPagesCount}\n- Provider registries: ${report.router.providerKeysCount} (5 berbasis web-cookie bertanda DITUNDA)\n- Executor modules: ${report.router.executorsCount}\n- Translator files: ${report.router.translatorsCount}\n\n${HDR}\n${rtrRows.join('\n')}\n`,
);

const totalItems = wbRows.length + failureRows.length + deferredRows.length + extRows.length + rtrRows.length;
const deferredCount = wbRows.concat(deferredRows, rtrRows).filter((r) => r.includes('| DITUNDA |')).length;

fs.writeFileSync(
  path.join(outDir, 'INVENTORY.md'),
  `# Inventaris Paritas Dardcor Code v1.0.1 vs v1.0.0 (\`${report.ref}\`)\n\nDihasilkan secara terprogram dari komit referensi \`${report.ref}\` oleh \`scripts/parity/extract_v1.mjs\` + \`scripts/parity/build_inventory.mjs\`.\n\n## Ringkasan Angka (TERVERIFIKASI / Total)\n\n| Area | Sumber | Jumlah Item | TERVERIFIKASI | TERUJI | BELUM | DITUNDA | Detail File |\n|---|---|---|---|---|---|---|---|\n| Workbench Parts | \`src/dc/workbench/browser/parts/\` | ${report.workbench.partDirs.length} | 0 | 0 | ${report.workbench.partDirs.length} | 0 | [WORKBENCH.md](./WORKBENCH.md) |\n| Workbench Contrib | \`src/dc/workbench/contrib/\` | ${report.workbench.contribDirs.length} | 0 | 0 | ${report.workbench.contribDirs.length} | 0 | [WORKBENCH.md](./WORKBENCH.md) |\n| Tema UI | \`extensions/**/themes/*.json\` | ${report.workbench.themeJsonFiles.length} | 0 | 0 | ${report.workbench.themeJsonFiles.length} | 0 | [WORKBENCH.md](./WORKBENCH.md) |\n| Built-in Extensions | \`extensions/*/\` | ${report.workbench.builtinExtensions.length} | 0 | 0 | ${report.workbench.builtinExtensions.length - wbRows.filter((r) => r.includes('builtin-ext') && r.includes('| DITUNDA |')).length} | ${wbRows.filter((r) => r.includes('builtin-ext') && r.includes('| DITUNDA |')).length} | [WORKBENCH.md](./WORKBENCH.md) |\n| Agent / Chat Commands | \`extensions/dardcor/package.json\` | ${report.dardcorExtension.commands.length} | 0 | 0 | ${report.dardcorExtension.commands.length} | 0 | [EXTENSION_DARDCOR.md](./EXTENSION_DARDCOR.md) |\n| Agent LM Tools | \`extensions/dardcor/package.json\` | ${report.dardcorExtension.languageModelTools.length} | 0 | 0 | ${report.dardcorExtension.languageModelTools.length} | 0 | [EXTENSION_DARDCOR.md](./EXTENSION_DARDCOR.md) |\n| Agent Providers/Participants/Skills/Prompts | \`extensions/dardcor/package.json\` | ${report.dardcorExtension.languageModelChatProviders.length + report.dardcorExtension.chatParticipants.length + report.dardcorExtension.chatSkills.length + report.dardcorExtension.chatPromptFiles.length} | 0 | 0 | ${report.dardcorExtension.languageModelChatProviders.length + report.dardcorExtension.chatParticipants.length + report.dardcorExtension.chatSkills.length + report.dardcorExtension.chatPromptFiles.length} | 0 | [EXTENSION_DARDCOR.md](./EXTENSION_DARDCOR.md) |\n| Router API Endpoints | \`.dardcor-router/src/app/api/**/route.js\` | ${report.router.apiRoutesCount} | 0 | 0 | ${report.router.apiRoutesCount} | 0 | [ROUTER.md](./ROUTER.md) |\n| Router Dashboard Pages | \`.dardcor-router/src/app/**/page.js\` | ${report.router.uiPagesCount} | 0 | 0 | ${report.router.uiPagesCount} | 0 | [ROUTER.md](./ROUTER.md) |\n| Router Providers & Translators | \`.dardcor-router/open-sse/\` | ${report.router.providerKeysCount + report.router.translatorsCount} | 0 | 0 | ${report.router.providerKeysCount + report.router.translatorsCount - rtrRows.filter((r) => r.includes('| DITUNDA |')).length} | ${rtrRows.filter((r) => r.includes('| DITUNDA |')).length} | [ROUTER.md](./ROUTER.md) |\n| Alur Gagal & Recovery | \`AGENTS.md §5\` | ${failureRows.length} | 0 | 0 | ${failureRows.length} | 0 | Di bawah |\n| Fitur Menunggu Keputusan Pemilik | \`AGENTS.md §7\` | ${deferredRows.length} | 0 | 0 | 0 | ${deferredRows.length} | Di bawah |\n\nTotal baris inventaris terlacak: **${totalItems}** item (0 TERVERIFIKASI, ${deferredCount} DITUNDA menunggu ADR/keputusan pemilik).\n\nMetric registrasi statis di \`src/dc/\`: ${report.workbench.registrations.registerAction2.total} \`registerAction2\`, ${report.workbench.registrations.appendMenuItem.total} \`MenuRegistry.appendMenuItem\`, ${report.workbench.registrations.registerKeybindingRule.total} \`registerKeybindingRule\`, ${report.workbench.registrations.registerConfiguration.total} \`registerConfiguration\`, ${report.workbench.registrations.registerColor.total} \`registerColor\`. Extension \`dardcor\` mendeklarasikan ${report.dardcorExtension.configurationPropertiesCount} properti konfigurasi.\n\n## Alur Gagal P0 (Wajib Teruji)\n\n${HDR}\n${failureRows.join('\n')}\n\n## Item Menunggu Keputusan Pemilik (DITUNDA)\n\n${HDR}\n${deferredRows.join('\n')}\n`,
);

console.log(`Generated INVENTORY.md (${totalItems} items, ${deferredCount} DITUNDA)`);
