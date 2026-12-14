# Inventaris Paritas Extension Dardcor (v1.0.0 ref `af7bbc31`)

Sumber utama: `extensions/dardcor/package.json`.
- Commands: 106
- Language model tools: 56
- Chat providers: 11
- Chat participants: 9
- Chat skills: 11
- Prompt files: 7
- Configuration properties: 173 (lintas 4 bagian)
- Keybindings: 3

| ID | area | file sumber v1.0.0 | perilaku | prioritas P0/P1/P2 | status | nama tes / bukti |
|---|---|---|---|---|---|---|
| EXT-CMD-001 | dardcor/command | `extensions/dardcor/package.json` | Command `dardcor.claude.agents` (Manage Agents) | P0 | BELUM | - |
| EXT-CMD-002 | dardcor/command | `extensions/dardcor/package.json` | Command `dardcor.claude.hooks` (Configure Hooks) | P0 | BELUM | - |
| EXT-CMD-003 | dardcor/command | `extensions/dardcor/package.json` | Command `dardcor.claude.memory` (Open Memory Files) | P0 | BELUM | - |
| EXT-CMD-004 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.claude.sessions.rename` (%github.dardcor.command.claude.sessions.rename%) | P0 | BELUM | - |
| EXT-CMD-005 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.compact` (%github.dardcor.command.compactConversation%) | P0 | BELUM | - |
| EXT-CMD-006 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.explain` (%github.dardcor.command.explainThis%) | P0 | BELUM | - |
| EXT-CMD-007 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.explain.palette` (%github.dardcor.command.explainThis%) | P0 | BELUM | - |
| EXT-CMD-008 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review` (%github.dardcor.command.reviewAndComment%) | P0 | BELUM | - |
| EXT-CMD-009 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.apply` (%github.dardcor.command.applyReviewSuggestion%) | P0 | BELUM | - |
| EXT-CMD-010 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.applyAndNext` (%github.dardcor.command.applyReviewSuggestionAndNext%) | P0 | BELUM | - |
| EXT-CMD-011 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.discard` (%github.dardcor.command.discardReviewSuggestion%) | P0 | BELUM | - |
| EXT-CMD-012 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.discardAndNext` (%github.dardcor.command.discardReviewSuggestionAndNext%) | P0 | BELUM | - |
| EXT-CMD-013 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.discardAll` (%github.dardcor.command.discardAllReviewSuggestion%) | P0 | BELUM | - |
| EXT-CMD-014 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.stagedChanges` (%github.dardcor.command.reviewStagedChanges%) | P0 | BELUM | - |
| EXT-CMD-015 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.unstagedChanges` (%github.dardcor.command.reviewUnstagedChanges%) | P0 | BELUM | - |
| EXT-CMD-016 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.changes` (%github.dardcor.command.reviewChanges%) | P0 | BELUM | - |
| EXT-CMD-017 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.stagedFileChange` (%github.dardcor.command.reviewFileChange%) | P0 | BELUM | - |
| EXT-CMD-018 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.unstagedFileChange` (%github.dardcor.command.reviewFileChange%) | P0 | BELUM | - |
| EXT-CMD-019 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.codeReview.run` (%github.dardcor.command.codeReviewRun%) | P0 | BELUM | - |
| EXT-CMD-020 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.previous` (%github.dardcor.command.gotoPreviousReviewSuggestion%) | P0 | BELUM | - |
| EXT-CMD-021 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.next` (%github.dardcor.command.gotoNextReviewSuggestion%) | P0 | BELUM | - |
| EXT-CMD-022 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.continueInInlineChat` (%github.dardcor.command.continueReviewInInlineChat%) | P0 | BELUM | - |
| EXT-CMD-023 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.continueInChat` (%github.dardcor.command.continueReviewInChat%) | P0 | BELUM | - |
| EXT-CMD-024 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.markHelpful` (%github.dardcor.command.helpfulReviewSuggestion%) | P0 | BELUM | - |
| EXT-CMD-025 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.openUserPreferences` (%github.dardcor.command.openUserPreferences%) | P0 | BELUM | - |
| EXT-CMD-026 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.review.markUnhelpful` (%github.dardcor.command.unhelpfulReviewSuggestion%) | P1 | BELUM | - |
| EXT-CMD-027 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.generate` (%github.dardcor.command.generateThis%) | P1 | BELUM | - |
| EXT-CMD-028 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.fix` (%github.dardcor.command.fixThis%) | P1 | BELUM | - |
| EXT-CMD-029 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.interactiveSession.feedback` (%github.dardcor.command.sendChatFeedback%) | P1 | BELUM | - |
| EXT-CMD-030 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.workbenchState` (%github.dardcor.command.logWorkbenchState%) | P1 | BELUM | - |
| EXT-CMD-031 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.togglePowerSaveBlocker` (%github.dardcor.command.togglePowerSaveBlocker%) | P1 | BELUM | - |
| EXT-CMD-032 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.showChatLogView` (%github.dardcor.command.showChatLogView%) | P1 | BELUM | - |
| EXT-CMD-033 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.showOutputChannel` (%github.dardcor.command.showOutputChannel%) | P1 | BELUM | - |
| EXT-CMD-034 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.showContextInspectorView` (%github.dardcor.command.showContextInspectorView%) | P1 | BELUM | - |
| EXT-CMD-035 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.validateNesRename` (%github.dardcor.command.validateNesRename%) | P1 | BELUM | - |
| EXT-CMD-036 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.resetVirtualToolGroups` (%github.dardcor.command.resetVirtualToolGroups%) | P1 | BELUM | - |
| EXT-CMD-037 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.extensionState` (%github.dardcor.command.extensionState%) | P1 | BELUM | - |
| EXT-CMD-038 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.tools.memory.showMemories` (%github.dardcor.command.showMemories%) | P1 | BELUM | - |
| EXT-CMD-039 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.tools.memory.clearMemories` (%github.dardcor.command.clearMemories%) | P1 | BELUM | - |
| EXT-CMD-040 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.terminal.explainTerminalLastCommand` (%github.dardcor.command.explainTerminalLastCommand%) | P1 | BELUM | - |
| EXT-CMD-041 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.git.generateCommitMessage` (%github.dardcor.git.generateCommitMessage%) | P1 | BELUM | - |
| EXT-CMD-042 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.git.resolveMergeConflicts` (%github.dardcor.git.resolveMergeConflicts%) | P1 | BELUM | - |
| EXT-CMD-043 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.devcontainer.generateDevContainerConfig` (%github.dardcor.devcontainer.generateDevContainerConfig%) | P1 | BELUM | - |
| EXT-CMD-044 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.tests.fixTestFailure` (%github.dardcor.command.fixTestFailure%) | P1 | BELUM | - |
| EXT-CMD-045 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.tests.fixTestFailure.fromInline` (%github.dardcor.command.fixTestFailure%) | P1 | BELUM | - |
| EXT-CMD-046 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.attachFile` (%github.dardcor.chat.attachFile%) | P1 | BELUM | - |
| EXT-CMD-047 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.attachSelection` (%github.dardcor.chat.attachSelection%) | P1 | BELUM | - |
| EXT-CMD-048 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.collectDiagnostics` (%github.dardcor.command.collectDiagnostics%) | P1 | BELUM | - |
| EXT-CMD-049 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.inlineEdit.clearCache` (%github.dardcor.command.inlineEdit.clearCache%) | P1 | BELUM | - |
| EXT-CMD-050 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.inlineEdit.reportNotebookNESIssue` (%github.dardcor.command.inlineEdit.reportNotebookNESIssue%) | P1 | BELUM | - |
| EXT-CMD-051 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.generateSTest` (%github.dardcor.command.generateSTest%) | P1 | BELUM | - |
| EXT-CMD-052 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.open.walkthrough` (%github.dardcor.command.openWalkthrough%) | P1 | BELUM | - |
| EXT-CMD-053 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.generateInlineEditTests` (Generate Inline Edit Tests) | P1 | BELUM | - |
| EXT-CMD-054 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.buildRemoteWorkspaceIndex` (%github.dardcor.command.buildRemoteWorkspaceIndex%) | P1 | BELUM | - |
| EXT-CMD-055 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.deleteExternalIngestWorkspaceIndex` (%github.dardcor.command.deleteExternalIngestWorkspaceIndex%) | P1 | BELUM | - |
| EXT-CMD-056 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.report` (Report Issue) | P1 | BELUM | - |
| EXT-CMD-057 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.clearTemporalContext` (Clear Temporal Context) | P1 | BELUM | - |
| EXT-CMD-058 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.search.markHelpful` (Helpful) | P1 | BELUM | - |
| EXT-CMD-059 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.search.markUnhelpful` (Unhelpful) | P1 | BELUM | - |
| EXT-CMD-060 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.search.feedback` (Feedback) | P1 | BELUM | - |
| EXT-CMD-061 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.showElements` (Show Rendered Elements) | P1 | BELUM | - |
| EXT-CMD-062 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.hideElements` (Hide Rendered Elements) | P1 | BELUM | - |
| EXT-CMD-063 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.showTools` (Show Tools) | P1 | BELUM | - |
| EXT-CMD-064 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.hideTools` (Hide Tools) | P1 | BELUM | - |
| EXT-CMD-065 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.showNesRequests` (Show NES Requests) | P1 | BELUM | - |
| EXT-CMD-066 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.hideNesRequests` (Hide NES Requests) | P1 | BELUM | - |
| EXT-CMD-067 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.showGhostRequests` (Show Ghost Requests) | P1 | BELUM | - |
| EXT-CMD-068 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.hideGhostRequests` (Hide Ghost Requests) | P1 | BELUM | - |
| EXT-CMD-069 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.showRawRequestBody` (Show Raw Request Body) | P1 | BELUM | - |
| EXT-CMD-070 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.exportLogItem` (Export as...) | P1 | BELUM | - |
| EXT-CMD-071 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.exportPromptArchive` (Export All as Archive...) | P1 | BELUM | - |
| EXT-CMD-072 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.exportPromptLogsAsJson` (Export All as JSON...) | P1 | BELUM | - |
| EXT-CMD-073 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.debug.exportAllPromptLogsAsJson` (Export All Prompt Logs as JSON...) | P1 | BELUM | - |
| EXT-CMD-074 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.otel.exportAgentTracesDB` (Export Agent Traces DB) | P1 | BELUM | - |
| EXT-CMD-075 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.otel.statusActive` (OpenTelemetry) | P1 | BELUM | - |
| EXT-CMD-076 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chronicle.reindex` (%github.dardcor.command.chronicle.reindex%) | P1 | BELUM | - |
| EXT-CMD-077 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.nes.captureExpected.start` (Record Expected Edit (NES)) | P1 | BELUM | - |
| EXT-CMD-078 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.nes.captureExpected.confirm` (Confirm and Save Expected Edit Capture) | P1 | BELUM | - |
| EXT-CMD-079 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.nes.captureExpected.abort` (Cancel Expected Edit Capture) | P1 | BELUM | - |
| EXT-CMD-080 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.nes.captureExpected.submit` (Submit NES Captures) | P1 | BELUM | - |
| EXT-CMD-081 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.debug.collectWorkspaceIndexDiagnostics` (%github.dardcor.command.collectWorkspaceIndexDiagnostics%) | P1 | BELUM | - |
| EXT-CMD-082 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.mcp.setup.check` (MCP Check: is supported) | P1 | BELUM | - |
| EXT-CMD-083 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.mcp.setup.validatePackage` (MCP Check: validate package) | P1 | BELUM | - |
| EXT-CMD-084 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.mcp.setup.flow` (MCP Check: do prompts) | P1 | BELUM | - |
| EXT-CMD-085 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.generateAltText` (Generate/Refine Alt Text) | P1 | BELUM | - |
| EXT-CMD-086 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.notebook.enableFollowCellExecution` (Enable Follow Cell Execution from Chat) | P1 | BELUM | - |
| EXT-CMD-087 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.notebook.disableFollowCellExecution` (Disable Follow Cell Execution from Chat) | P1 | BELUM | - |
| EXT-CMD-088 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.openSuggestionsPanel` (Open Completions Panel) | P1 | BELUM | - |
| EXT-CMD-089 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.toggleStatusMenu` (Open Status Menu) | P1 | BELUM | - |
| EXT-CMD-090 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.completions.disable` (Disable Inline Suggestions) | P1 | BELUM | - |
| EXT-CMD-091 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.completions.enable` (Enable Inline Suggestions) | P1 | BELUM | - |
| EXT-CMD-092 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.completions.toggle` (Toggle (Enable/Disable) Inline Suggestions) | P1 | BELUM | - |
| EXT-CMD-093 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.openModelPicker` (Change Completions Model) | P1 | BELUM | - |
| EXT-CMD-094 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.sessions.commit` (%github.dardcor.command.sessions.commit%) | P1 | BELUM | - |
| EXT-CMD-095 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.sessions.commitAndSync` (%github.dardcor.command.sessions.commitAndSync%) | P1 | BELUM | - |
| EXT-CMD-096 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.sessions.sync` (%github.dardcor.command.sessions.sync%) | P1 | BELUM | - |
| EXT-CMD-097 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.sessions.discardChanges` (%github.dardcor.command.sessions.discardChanges%) | P1 | BELUM | - |
| EXT-CMD-098 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.checkoutPullRequestReroute` (%github.dardcor.command.checkoutPullRequestReroute.title%) | P1 | BELUM | - |
| EXT-CMD-099 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.sessions.refreshChanges` (%github.dardcor.command.sessions.refreshChanges%) | P1 | BELUM | - |
| EXT-CMD-100 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.sessions.initializeRepository` (%github.dardcor.command.sessions.initializeRepository%) | P1 | BELUM | - |
| EXT-CMD-101 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.claude.sessions.commit` (%github.dardcor.command.claude.sessions.commit%) | P1 | BELUM | - |
| EXT-CMD-102 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.claude.sessions.commitAndSync` (%github.dardcor.command.claude.sessions.commitAndSync%) | P1 | BELUM | - |
| EXT-CMD-103 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.claude.sessions.sync` (%github.dardcor.command.claude.sessions.sync%) | P1 | BELUM | - |
| EXT-CMD-104 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.claude.sessions.initializeRepository` (%github.dardcor.command.claude.sessions.initializeRepository%) | P1 | BELUM | - |
| EXT-CMD-105 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.rerunWithDardcorDebug` (%github.dardcor.command.rerunWithDardcorDebug%) | P1 | BELUM | - |
| EXT-CMD-106 | dardcor/command | `extensions/dardcor/package.json` | Command `github.dardcor.chat.startDardcorDebugCommand` (Start Dardcor Debug Command) | P1 | BELUM | - |
| EXT-TOOL-001 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_searchCodebase` | P0 | BELUM | - |
| EXT-TOOL-002 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `execution_subagent` | P0 | BELUM | - |
| EXT-TOOL-003 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `search_subagent` | P0 | BELUM | - |
| EXT-TOOL-004 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `explore_subagent` | P0 | BELUM | - |
| EXT-TOOL-005 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `skill` | P0 | BELUM | - |
| EXT-TOOL-006 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_searchWorkspaceSymbols` | P0 | BELUM | - |
| EXT-TOOL-007 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_getVSCodeAPI` | P0 | BELUM | - |
| EXT-TOOL-008 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_findFiles` | P0 | BELUM | - |
| EXT-TOOL-009 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_findTextInFiles` | P0 | BELUM | - |
| EXT-TOOL-010 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_applyPatch` | P0 | BELUM | - |
| EXT-TOOL-011 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_readFile` | P0 | BELUM | - |
| EXT-TOOL-012 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_viewImage` | P0 | BELUM | - |
| EXT-TOOL-013 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_listDirectory` | P0 | BELUM | - |
| EXT-TOOL-014 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_getErrors` | P0 | BELUM | - |
| EXT-TOOL-015 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_readProjectStructure` | P0 | BELUM | - |
| EXT-TOOL-016 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_getChangedFiles` | P0 | BELUM | - |
| EXT-TOOL-017 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_createNewWorkspace` | P0 | BELUM | - |
| EXT-TOOL-018 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_installExtension` | P0 | BELUM | - |
| EXT-TOOL-019 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_runVscodeCommand` | P0 | BELUM | - |
| EXT-TOOL-020 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_createNewJupyterNotebook` | P0 | BELUM | - |
| EXT-TOOL-021 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_insertEdit` | P0 | BELUM | - |
| EXT-TOOL-022 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_createFile` | P0 | BELUM | - |
| EXT-TOOL-023 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_createDirectory` | P0 | BELUM | - |
| EXT-TOOL-024 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_replaceString` | P0 | BELUM | - |
| EXT-TOOL-025 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_multiReplaceString` | P0 | BELUM | - |
| EXT-TOOL-026 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_editNotebook` | P0 | BELUM | - |
| EXT-TOOL-027 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_runNotebookCell` | P0 | BELUM | - |
| EXT-TOOL-028 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_getNotebookSummary` | P0 | BELUM | - |
| EXT-TOOL-029 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_readNotebookCellOutput` | P0 | BELUM | - |
| EXT-TOOL-030 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_fetchWebPage` | P0 | BELUM | - |
| EXT-TOOL-031 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_findTestFiles` | P0 | BELUM | - |
| EXT-TOOL-032 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_githubRepo` | P0 | BELUM | - |
| EXT-TOOL-033 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_githubTextSearch` | P0 | BELUM | - |
| EXT-TOOL-034 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_switchAgent` | P0 | BELUM | - |
| EXT-TOOL-035 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_memory` | P0 | BELUM | - |
| EXT-TOOL-036 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_resolveMemoryFileUri` | P0 | BELUM | - |
| EXT-TOOL-037 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_editFiles` | P0 | BELUM | - |
| EXT-TOOL-038 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_sessionStoreSql` | P0 | BELUM | - |
| EXT-TOOL-039 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_semanticAstMutator` | P0 | BELUM | - |
| EXT-TOOL-040 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_timeTravelDebugger` | P0 | BELUM | - |
| EXT-TOOL-041 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_shadowWorktree` | P0 | BELUM | - |
| EXT-TOOL-042 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_reverseDependencyXRay` | P0 | BELUM | - |
| EXT-TOOL-043 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_visualPerceptualAuditor` | P0 | BELUM | - |
| EXT-TOOL-044 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_swarmConsensusMesh` | P0 | BELUM | - |
| EXT-TOOL-045 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_securitySynthesizer` | P0 | BELUM | - |
| EXT-TOOL-046 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_omniscientRuntimeSentinel` | P0 | BELUM | - |
| EXT-TOOL-047 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_lsp` | P0 | BELUM | - |
| EXT-TOOL-048 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_contextMentions` | P0 | BELUM | - |
| EXT-TOOL-049 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_oscTerminal` | P0 | BELUM | - |
| EXT-TOOL-050 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_fileContextTracker` | P0 | BELUM | - |
| EXT-TOOL-051 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_askQuestion` | P0 | BELUM | - |
| EXT-TOOL-052 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_codeMode` | P0 | BELUM | - |
| EXT-TOOL-053 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_shadowSnapshot` | P0 | BELUM | - |
| EXT-TOOL-054 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_liveBrowser` | P0 | BELUM | - |
| EXT-TOOL-055 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_universalRules` | P0 | BELUM | - |
| EXT-TOOL-056 | dardcor/lm-tool | `extensions/dardcor/package.json` | Language model tool `dardcor_todowrite` | P0 | BELUM | - |
| EXT-PROV-001 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `dardcor` | P0 | BELUM | - |
| EXT-PROV-002 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `claude-code` | P0 | BELUM | - |
| EXT-PROV-003 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `anthropic` | P0 | BELUM | - |
| EXT-PROV-004 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `xai` | P0 | BELUM | - |
| EXT-PROV-005 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `gemini` | P0 | BELUM | - |
| EXT-PROV-006 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `openrouter` | P0 | BELUM | - |
| EXT-PROV-007 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `openai` | P0 | BELUM | - |
| EXT-PROV-008 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `ollama` | P0 | BELUM | - |
| EXT-PROV-009 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `customoai` | P0 | BELUM | - |
| EXT-PROV-010 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `customendpoint` | P0 | BELUM | - |
| EXT-PROV-011 | dardcor/provider | `extensions/dardcor/package.json` | LM Chat Provider `azure` | P0 | BELUM | - |
| EXT-PART-001 | dardcor/participant | `extensions/dardcor/package.json` | Chat participant `github.dardcor.default` (commands: explain, review, tests, fix, new, newNotebook, semanticSearch, setupTests) | P0 | BELUM | - |
| EXT-PART-002 | dardcor/participant | `extensions/dardcor/package.json` | Chat participant `github.dardcor.editingSession` (commands: none) | P0 | BELUM | - |
| EXT-PART-003 | dardcor/participant | `extensions/dardcor/package.json` | Chat participant `github.dardcor.editingSessionEditor` (commands: none) | P0 | BELUM | - |
| EXT-PART-004 | dardcor/participant | `extensions/dardcor/package.json` | Chat participant `github.dardcor.editsAgent` (commands: error, compact, explain, review, tests, fix, new, newNotebook, semanticSearch, setupTests) | P0 | BELUM | - |
| EXT-PART-005 | dardcor/participant | `extensions/dardcor/package.json` | Chat participant `github.dardcor.notebook` (commands: fix, explain) | P0 | BELUM | - |
| EXT-PART-006 | dardcor/participant | `extensions/dardcor/package.json` | Chat participant `github.dardcor.notebookEditorAgent` (commands: fix, explain) | P0 | BELUM | - |
| EXT-PART-007 | dardcor/participant | `extensions/dardcor/package.json` | Chat participant `github.dardcor.dardcor-code` (commands: search) | P0 | BELUM | - |
| EXT-PART-008 | dardcor/participant | `extensions/dardcor/package.json` | Chat participant `github.dardcor.terminal` (commands: explain) | P0 | BELUM | - |
| EXT-PART-009 | dardcor/participant | `extensions/dardcor/package.json` | Chat participant `github.dardcor.terminalPanel` (commands: explain) | P0 | BELUM | - |
| EXT-SKILL-001 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-SKILL-002 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-SKILL-003 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-SKILL-004 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-SKILL-005 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-SKILL-006 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-SKILL-007 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-SKILL-008 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-SKILL-009 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-SKILL-010 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-SKILL-011 | dardcor/skill | `extensions/dardcor/package.json` | Chat skill `undefined` | P1 | BELUM | - |
| EXT-PRMT-001 | dardcor/prompt-file | `extensions/dardcor/package.json` | Bundled prompt file `./assets/prompts/plan.prompt.md` | P1 | BELUM | - |
| EXT-PRMT-002 | dardcor/prompt-file | `extensions/dardcor/package.json` | Bundled prompt file `./assets/prompts/chronicle-standup.prompt.md` | P1 | BELUM | - |
| EXT-PRMT-003 | dardcor/prompt-file | `extensions/dardcor/package.json` | Bundled prompt file `./assets/prompts/chronicle-tips.prompt.md` | P1 | BELUM | - |
| EXT-PRMT-004 | dardcor/prompt-file | `extensions/dardcor/package.json` | Bundled prompt file `./assets/prompts/chronicle-cost-tips.prompt.md` | P1 | BELUM | - |
| EXT-PRMT-005 | dardcor/prompt-file | `extensions/dardcor/package.json` | Bundled prompt file `./assets/prompts/chronicle-improve.prompt.md` | P1 | BELUM | - |
| EXT-PRMT-006 | dardcor/prompt-file | `extensions/dardcor/package.json` | Bundled prompt file `./assets/prompts/chronicle-reindex.prompt.md` | P1 | BELUM | - |
| EXT-PRMT-007 | dardcor/prompt-file | `extensions/dardcor/package.json` | Bundled prompt file `./assets/prompts/chronicle-search.prompt.md` | P1 | BELUM | - |
