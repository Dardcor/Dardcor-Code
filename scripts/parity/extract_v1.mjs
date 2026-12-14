import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const REF = process.argv[2] || 'af7bbc31';
const ROOT = process.cwd();

function git(args, maxBuffer = 64 * 1024 * 1024) {
  return execFileSync('git', args, { cwd: ROOT, encoding: 'utf8', maxBuffer });
}

function lsTree(subpath = '') {
  const args = ['ls-tree', '-r', '--name-only', REF];
  if (subpath) args.push(subpath);
  return git(args).split(/\r?\n/).filter(Boolean);
}

function lsTreeTop(subpath = '') {
  const args = ['ls-tree', '--name-only', REF];
  if (subpath) args.push(subpath);
  return git(args).split(/\r?\n/).filter(Boolean);
}

function showFile(repoPath) {
  return git(['show', `${REF}:${repoPath}`]);
}

function countGitGrep(pattern, scopePath) {
  try {
    const out = git(['grep', '-c', '-E', pattern, REF, '--', scopePath]);
    let files = 0;
    let total = 0;
    for (const line of out.split(/\r?\n/)) {
      if (!line) continue;
      const idx = line.lastIndexOf(':');
      if (idx > 0) {
        const n = Number(line.slice(idx + 1));
        if (!Number.isNaN(n)) {
          files += 1;
          total += n;
        }
      }
    }
    return { files, total };
  } catch {
    return { files: 0, total: 0 };
  }
}

function extractDardcorExt() {
  const pkg = JSON.parse(showFile('extensions/dardcor/package.json'));
  const c = pkg.contributes || {};
  let configProps = 0;
  const configSections = [];
  if (Array.isArray(c.configuration)) {
    for (const sec of c.configuration) {
      const n = Object.keys(sec.properties || {}).length;
      configProps += n;
      configSections.push({ title: sec.title || '', count: n });
    }
  } else if (c.configuration?.properties) {
    configProps = Object.keys(c.configuration.properties).length;
    configSections.push({ title: c.configuration.title || '', count: configProps });
  }
  const menuScopes = {};
  for (const [k, v] of Object.entries(c.menus || {})) {
    menuScopes[k] = Array.isArray(v) ? v.length : 0;
  }
  return {
    version: pkg.version,
    commands: (c.commands || []).map((x) => ({ id: x.command, title: x.title, category: x.category || '' })),
    languageModelTools: (c.languageModelTools || []).map((x) => ({
      name: x.name,
      displayName: x.displayName || x.name,
      tags: x.tags || [],
    })),
    languageModelChatProviders: c.languageModelChatProviders || [],
    chatParticipants: (c.chatParticipants || []).map((x) => ({
      id: x.id,
      name: x.name,
      commands: (x.commands || []).map((cmd) => cmd.name),
    })),
    chatSkills: c.chatSkills || [],
    chatPromptFiles: c.chatPromptFiles || [],
    chatAgents: c.chatAgents || [],
    keybindingsCount: (c.keybindings || []).length,
    menuScopes,
    configurationPropertiesCount: configProps,
    configurationSections: configSections,
    viewsCount: Object.values(c.views || {}).reduce((acc, arr) => acc + arr.length, 0),
    viewsContainersCount: Object.values(c.viewsContainers || {}).reduce((acc, arr) => acc + arr.length, 0),
  };
}

function extractWorkbench() {
  const srcFiles = lsTree('src/dc/');
  const contribs = lsTreeTop('src/dc/workbench/contrib/');
  const parts = lsTreeTop('src/dc/workbench/browser/parts/');
  const extDirs = lsTreeTop('extensions/');
  const themeFiles = lsTree('extensions/').filter((p) => /themes\/.*\.json$/i.test(p));
  const action2 = countGitGrep('registerAction2\\(', 'src/dc/');
  const menuReg = countGitGrep('MenuRegistry\\.appendMenuItem', 'src/dc/');
  const keyReg = countGitGrep('registerKeybindingRule', 'src/dc/');
  const cfgReg = countGitGrep('registerConfiguration\\(', 'src/dc/');
  const colorReg = countGitGrep('registerColor\\(', 'src/dc/');
  const menusFile = showFile('src/dc/workbench/browser/parts/titlebar/menubarControl.ts').slice(0, 5000);
  const stdMenus = showFile('src/dc/platform/actions/common/actions.ts');
  const menuIdMatches = [...stdMenus.matchAll(/static readonly (\w+)\s*=\s*new MenuId/g)].map((m) => m[1]);
  return {
    srcFilesCount: srcFiles.length,
    tsFilesCount: srcFiles.filter((f) => f.endsWith('.ts')).length,
    contribDirs: contribs.map((p) => p.replace('src/dc/workbench/contrib/', '')),
    partDirs: parts.map((p) => p.replace('src/dc/workbench/browser/parts/', '')),
    builtinExtensions: extDirs.filter((p) => !p.includes('.')).map((p) => p.replace('extensions/', '')),
    themeJsonFiles: themeFiles,
    registrations: {
      registerAction2: action2,
      appendMenuItem: menuReg,
      registerKeybindingRule: keyReg,
      registerConfiguration: cfgReg,
      registerColor: colorReg,
    },
    menuIdsCount: menuIdMatches.length,
    hasMenubarControl: menusFile.length > 0,
  };
}

function extractRouter() {
  const allRouterFiles = lsTree('.dardcor-router/');
  const apiRoutes = allRouterFiles.filter((p) => /^\.dardcor-router\/src\/app\/api\/.*\/route\.[jt]s$/i.test(p));
  const uiPages = allRouterFiles.filter((p) => /^\.dardcor-router\/src\/app\/.*\/page\.[jt]sx?$/i.test(p) || p === '.dardcor-router/src/app/page.js' || p === '.dardcor-router/src/app/page.tsx');
  const executors = allRouterFiles.filter((p) => p.startsWith('.dardcor-router/open-sse/executors/'));
  const translators = allRouterFiles.filter((p) => p.startsWith('.dardcor-router/open-sse/translator/'));
  const providerRegistries = allRouterFiles.filter(
    (p) => /^\.dardcor-router\/open-sse\/providers\/registry\/.*\.js$/i.test(p) && !p.endsWith('/index.js'),
  );
  return {
    totalRouterFiles: allRouterFiles.length,
    apiRoutesCount: apiRoutes.length,
    apiRoutes,
    uiPagesCount: uiPages.length,
    uiPages,
    executorsCount: executors.length,
    executors,
    translatorsCount: translators.length,
    translators,
    providerKeysCount: providerRegistries.length,
    providerKeys: providerRegistries.map((p) => path.basename(p, '.js')),
  };
}

function walkRs(dir, out = []) {
  for (const ent of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, ent.name);
    if (ent.isDirectory() && ent.name !== 'target') walkRs(p, out);
    else if (ent.isFile() && ent.name.endsWith('.rs')) out.push(p);
  }
  return out;
}

function auditCrates() {
  const cratesDir = path.join(ROOT, 'crates');
  const results = [];
  for (const ent of fs.readdirSync(cratesDir, { withFileTypes: true })) {
    if (!ent.isDirectory()) continue;
    const cdir = path.join(cratesDir, ent.name);
    const cargo = fs.readFileSync(path.join(cdir, 'Cargo.toml'), 'utf8');
    const deps =
      cargo.includes('eframe') || cargo.includes('egui') || cargo.includes('dardcor-editor') || cargo.includes('dardcor-desktop')
        ? 'egui-coupled'
        : 'headless-rust';
    const rsFiles = walkRs(path.join(cdir, 'src'));
    let totalLines = 0;
    let maxFile = { name: '', lines: 0 };
    let unwrapProd = 0;
    let unwrapTest = 0;
    let stubs = 0;
    let over800 = [];
    for (const f of rsFiles) {
      const txt = fs.readFileSync(f, 'utf8');
      const lines = txt.split(/\r?\n/);
      totalLines += lines.length;
      const rel = path.relative(ROOT, f).replace(/\\/g, '/');
      if (lines.length > maxFile.lines) maxFile = { name: rel, lines: lines.length };
      if (lines.length > 800) over800.push({ file: rel, lines: lines.length });
      const testIdx = lines.findIndex((l) => l.includes('#[cfg(test)]'));
      lines.forEach((l, i) => {
        const inTest = testIdx !== -1 && i >= testIdx;
        if (/\.(unwrap|expect)\(/.test(l)) {
          if (inTest) unwrapTest += 1;
          else unwrapProd += 1;
        }
        if (/todo!\(|unimplemented!\(/.test(l) && !inTest) stubs += 1;
      });
    }
    results.push({
      crate: ent.name,
      kind: deps,
      rsFilesCount: rsFiles.length,
      totalLines,
      maxFile,
      over800Count: over800.length,
      over800,
      unwrapProd,
      unwrapTest,
      stubs,
    });
  }
  return results.sort((a, b) => b.totalLines - a.totalLines);
}

const cliFiles = lsTree('cli/');
const report = {
  ref: REF,
  generatedAt: new Date().toISOString(),
  cliFilesCount: cliFiles.length,
  productJson: JSON.parse(showFile('product.json')),
  dardcorExtension: extractDardcorExt(),
  workbench: extractWorkbench(),
  router: extractRouter(),
  existingCrates: auditCrates(),
};

const outPath = path.join(ROOT, 'scripts/parity/v1_report.json');
fs.mkdirSync(path.dirname(outPath), { recursive: true });
fs.writeFileSync(outPath, JSON.stringify(report, null, 2));

console.log(JSON.stringify({
  ref: report.ref,
  srcFiles: report.workbench.srcFilesCount,
  tsFiles: report.workbench.tsFilesCount,
  contribs: report.workbench.contribDirs.length,
  parts: report.workbench.partDirs.length,
  builtinExtensions: report.workbench.builtinExtensions.length,
  themeFiles: report.workbench.themeJsonFiles.length,
  registrations: report.workbench.registrations,
  dardcorExt: {
    commands: report.dardcorExtension.commands.length,
    tools: report.dardcorExtension.languageModelTools.length,
    providers: report.dardcorExtension.languageModelChatProviders.length,
    participants: report.dardcorExtension.chatParticipants.length,
    skills: report.dardcorExtension.chatSkills.length,
    prompts: report.dardcorExtension.chatPromptFiles.length,
    keybindings: report.dardcorExtension.keybindingsCount,
    configProps: report.dardcorExtension.configurationPropertiesCount,
  },
  router: {
    totalFiles: report.router.totalRouterFiles,
    apiRoutes: report.router.apiRoutesCount,
    uiPages: report.router.uiPagesCount,
    executors: report.router.executorsCount,
    translators: report.router.translatorsCount,
    providerKeys: report.router.providerKeysCount,
  },
  cliFiles: report.cliFilesCount,
  crates: report.existingCrates.map((c) => `${c.crate} (${c.kind}): ${c.totalLines}L, ${c.rsFilesCount} files, >800L=${c.over800Count}, prod_unwrap=${c.unwrapProd}, stubs=${c.stubs}`),
}, null, 2));
