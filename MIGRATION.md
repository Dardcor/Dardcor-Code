# Dardcor Code 1.0.1 migration inventory

The reference is the tracked application at af7bbc31e. The counts include tests, fixtures, and type declarations. Runtime coverage below refers to the native desktop entry point.

| Source area | Tracked TypeScript and TSX files |
| --- | ---: |
| src | 7950 |
| extensions | 3561 |
| .dardcor-router | 0 |
| build | 211 |
| test | 85 |
| scripts | 15 |
| remote | 0 |
| .github | 4 |

Note on the `.dardcor-router` row above: historical; the TS tree and the interim Rust router are both removed.

## Workbench parity

| Area | Native implementation | Outstanding |
| --- | --- | --- |
| Window and editor | egui/eframe, native dialogs, multiple document tabs, keyboard shortcuts, syntax highlighting, literal find and replace, conflict detection before save | Split editor groups, multi-cursor editing, code folding, minimap, recovery after a crash, large-file editing and encoding support beyond UTF-8 |
| Explorer and search | Directory navigation and workspace regex search with ignore rules | Workspace file operations, multi-root workspaces, indexing and remote providers |
| Terminal | On-demand OS pseudo-terminal, input, resize and a VT100 screen | Full keyboard forwarding, scrollback navigation, tabs and split terminals |
| Source control | Git status and diffs, staging and unstaging the active file, committing staged changes, active-file merge conflict commands | Hunk staging, branch management and remote operations from the GUI |
| Language tooling and debug | Native language associations, syntax highlighting and an on-demand stdio LSP client for hover, definitions, completion lists and server diagnostics | As-you-type completion insertion, automatic diagnostics refresh, code actions, DAP sessions and test discovery |
| AI | Rust chat UI talks to ACP agents spawned by the editor over stdio; agents are detected on PATH, plus custom agents configured in `~/.dardcor/agents.json` | Authenticated end-to-end parity with the legacy extension |
| Extensions | Built-in Rust commands and on-demand WASM command modules. Existing language and theme manifests contribute data | Remaining TypeScript behaviors, extension installation, activation events, richer editor APIs, snippets, notebook renderers and language grammars |
| Distribution | Native package definitions for Windows, Linux and macOS | Platform installer verification and end-to-end updater verification |
| Remote and web | Native desktop is the only UI surface; the web workbench has been removed | — |

## Bundled extension inventory

92 tracked top-level extension manifests. 31 declare a main or browser runtime entry point. A listed contribution is a source declaration. The native column records the implemented portion.

| Extension | Runtime entry | Native coverage | Contributions in the reference manifest |
| --- | --- | --- | --- |
| bat | No | File name and suffix associations | grammars, languages, snippets |
| clojure | No | File name and suffix associations | configurationDefaults, grammars, languages |
| coffeescript | No | File name and suffix associations | breakpoints, configurationDefaults, grammars, languages, snippets |
| configuration-editing | Yes | File name and suffix associations | jsonValidation, languages |
| cpp | No | File name and suffix associations | grammars, languages, problemMatchers, problemPatterns, snippets |
| csharp | No | File name and suffix associations | configurationDefaults, grammars, languages, snippets |
| css-language-features | Yes | Pending | configuration, configurationDefaults, jsonValidation |
| css | No | File name and suffix associations | grammars, languages |
| dardcor-api-tests | Yes | Pending | breakpoints, chatParticipants, configuration, configurationDefaults, debuggers, interactiveSession, languageModelChatProviders, languageModelTools, notebooks, statusBarItems, taskDefinitions, views |
| dardcor-test-resolver | Yes | Pending | commands, configuration, menus, resourceLabelFormatters |
| dardcor | Yes | File name and suffix associations | chatAgents, chatParticipants, chatPromptFiles, chatSessions, chatSkills, chatViewsWelcome, commands, configuration, configurationDefaults, iconFonts, icons, interactiveSession, jsonValidation, keybindings, languageModelChatProviders, languageModelToolSets, languageModelTools, languages, mcpServerDefinitionProviders, menus, submenus, terminal, terminalQuickFixes, typescriptServerPlugins, views, viewsContainers, viewsWelcome, walkthroughs |
| dart | No | File name and suffix associations | grammars, languages |
| debug-auto-launch | Yes | Pending | commands |
| debug-server-ready | Yes | Pending | debuggers |
| diff | No | File name and suffix associations | grammars, languages |
| docker | No | File name and suffix associations | configurationDefaults, grammars, languages |
| dotenv | No | File name and suffix associations | grammars, languages |
| emmet | Yes | Pending | commands, configuration, menus |
| extension-editing | Yes | File name and suffix associations | jsonValidation, languages |
| fsharp | No | File name and suffix associations | configurationDefaults, grammars, languages, snippets |
| git-base | Yes | File name and suffix associations | commands, grammars, languages, menus |
| git | Yes | Status, diffs, active-file staging and staged commits via the Git CLI | colors, commands, configuration, configurationDefaults, continueEditSession, keybindings, menus, submenus, viewsWelcome |
| github | Yes | Pending | commands, configuration, continueEditSession, markdown.previewStyles, menus, viewsWelcome |
| go | No | File name and suffix associations | configurationDefaults, grammars, languages |
| groovy | No | File name and suffix associations | grammars, languages, snippets |
| grunt | Yes | Pending | configuration, taskDefinitions |
| gulp | Yes | Pending | configuration, taskDefinitions |
| handlebars | No | File name and suffix associations | grammars, htmlLanguageParticipants, languages |
| hlsl | No | File name and suffix associations | grammars, languages |
| html-language-features | Yes | Pending | configuration, configurationDefaults, jsonValidation |
| html | No | File name and suffix associations | grammars, languages, snippets |
| ini | No | File name and suffix associations | grammars, languages |
| ipynb | Yes | Pending | commands, configuration, menus, notebookRenderer, notebooks |
| jake | Yes | Pending | configuration, taskDefinitions |
| java | No | File name and suffix associations | grammars, languages, snippets |
| javascript | No | File name and suffix associations | configurationDefaults, grammars, languages, semanticTokenScopes, snippets |
| json-language-features | Yes | JSON syntax validation | commands, configuration, configurationDefaults, jsonValidation, jsonValidationRegistry |
| json | No | File name and suffix associations | grammars, languages |
| julia | No | File name and suffix associations | configurationDefaults, grammars, languages |
| latex | No | File name and suffix associations | grammars, languages |
| less | No | File name and suffix associations | grammars, languages, problemMatchers |
| log | No | File name and suffix associations | grammars, languages |
| lua | No | File name and suffix associations | grammars, languages |
| make | No | File name and suffix associations | configurationDefaults, grammars, languages |
| markdown-basics | No | File name and suffix associations | configurationDefaults, grammars, languages, snippets |
| markdown-language-features | Yes | Pending | commands, configuration, configurationDefaults, customEditors, jsonValidation, keybindings, markdown.previewScripts, markdown.previewStyles, menus, notebookRenderer |
| markdown-math | Yes | Pending | configuration, grammars, languages, markdown.markdownItPlugins, markdown.previewStyles, notebookRenderer |
| media-preview | Yes | Pending | commands, configuration, customEditors, menus |
| merge-conflict | Yes | Conflict navigation, comparison and accept commands on the active buffer | commands, configuration, menus |
| mermaid-markdown-features | Yes | Pending | chatOutputRenderers, commands, configuration, languageModelTools, markdown.markdownItPlugins, markdown.previewScripts, menus, notebookRenderer |
| notebook-renderers | No | Pending | notebookRenderer |
| npm | Yes | File name and suffix associations | commands, configuration, jsonValidation, languages, menus, taskDefinitions, terminalQuickFixes, views |
| objective-c | No | File name and suffix associations | grammars, languages |
| perl | No | File name and suffix associations | grammars, languages |
| php-language-features | Yes | Pending | configuration, jsonValidation |
| php | No | File name and suffix associations | grammars, languages, snippets |
| powershell | No | File name and suffix associations | grammars, languages |
| prompt-basics | No | File name and suffix associations | configurationDefaults, grammars, languages |
| pug | No | File name and suffix associations | configurationDefaults, grammars, languages |
| python | No | File name and suffix associations | configurationDefaults, grammars, languages |
| r | No | File name and suffix associations | grammars, languages |
| razor | No | File name and suffix associations | grammars, languages |
| references-view | Yes | Pending | commands, configuration, keybindings, menus, views, viewsContainers |
| restructuredtext | No | File name and suffix associations | grammars, languages |
| ruby | No | File name and suffix associations | configurationDefaults, grammars, languages |
| rust | No | File name and suffix associations | grammars, languages |
| scss | No | File name and suffix associations | grammars, languages, problemMatchers |
| search-result | Yes | File name and suffix associations | configurationDefaults, grammars, languages |
| shaderlab | No | File name and suffix associations | grammars, languages |
| shellscript | No | File name and suffix associations | configurationDefaults, grammars, languages |
| simple-browser | Yes | Pending | commands, configuration, menus |
| sql | No | File name and suffix associations | grammars, languages |
| swift | No | File name and suffix associations | grammars, languages, snippets |
| terminal-suggest | Yes | Pending | commands, terminal |
| theme-abyss | No | Workbench palette | themes |
| theme-defaults | No | Workbench palette | iconThemes, themes |
| theme-kimbie-dark | No | Workbench palette | themes |
| theme-modern-icons | No | Pending | iconThemes |
| theme-monokai-dimmed | No | Workbench palette | themes |
| theme-monokai | No | Workbench palette | themes |
| theme-quietlight | No | Workbench palette | themes |
| theme-red | No | Workbench palette | themes |
| theme-seti | No | Pending | iconThemes |
| theme-solarized-dark | No | Workbench palette | themes |
| theme-solarized-light | No | Workbench palette | themes |
| theme-tomorrow-night-blue | No | Workbench palette | themes |
| tunnel-forwarding | Yes | Pending | commands |
| typescript-basics | No | File name and suffix associations | grammars, languages, semanticTokenScopes, snippets |
| typescript-language-features | Yes | Pending | breakpoints, commands, configuration, jsonValidation, menus, problemMatchers, problemPatterns, taskDefinitions |
| vb | No | File name and suffix associations | grammars, languages, snippets |
| xml | No | File name and suffix associations | grammars, languages |
| yaml | No | File name and suffix associations | configurationDefaults, grammars, languages |
