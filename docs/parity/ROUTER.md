# Inventaris Paritas Router AI & Dashboard (v1.0.0 ref `af7bbc31`)

Sumber utama: `.dardcor-router/`.
- API route files: 177
- Dashboard pages: 30
- Provider registries: 148 (5 berbasis web-cookie bertanda DITUNDA)
- Executor modules: 63
- Translator files: 53

| ID | area | file sumber v1.0.0 | perilaku | prioritas P0/P1/P2 | status | nama tes / bukti |
|---|---|---|---|---|---|---|
| RTR-API-001 | router/api | `.dardcor-router/src/app/api/auth/login/route.js` | HTTP endpoint `src/app/api/auth/login/route.js` | P1 | BELUM | - |
| RTR-API-002 | router/api | `.dardcor-router/src/app/api/auth/logout/route.js` | HTTP endpoint `src/app/api/auth/logout/route.js` | P1 | BELUM | - |
| RTR-API-003 | router/api | `.dardcor-router/src/app/api/auth/oidc/callback/route.js` | HTTP endpoint `src/app/api/auth/oidc/callback/route.js` | P1 | BELUM | - |
| RTR-API-004 | router/api | `.dardcor-router/src/app/api/auth/oidc/start/route.js` | HTTP endpoint `src/app/api/auth/oidc/start/route.js` | P1 | BELUM | - |
| RTR-API-005 | router/api | `.dardcor-router/src/app/api/auth/oidc/test/route.js` | HTTP endpoint `src/app/api/auth/oidc/test/route.js` | P1 | BELUM | - |
| RTR-API-006 | router/api | `.dardcor-router/src/app/api/auth/reset-password/route.js` | HTTP endpoint `src/app/api/auth/reset-password/route.js` | P1 | BELUM | - |
| RTR-API-007 | router/api | `.dardcor-router/src/app/api/auth/saml/acs/route.js` | HTTP endpoint `src/app/api/auth/saml/acs/route.js` | P1 | BELUM | - |
| RTR-API-008 | router/api | `.dardcor-router/src/app/api/auth/saml/metadata/route.js` | HTTP endpoint `src/app/api/auth/saml/metadata/route.js` | P1 | BELUM | - |
| RTR-API-009 | router/api | `.dardcor-router/src/app/api/auth/saml/start/route.js` | HTTP endpoint `src/app/api/auth/saml/start/route.js` | P1 | BELUM | - |
| RTR-API-010 | router/api | `.dardcor-router/src/app/api/auth/saml/test/route.js` | HTTP endpoint `src/app/api/auth/saml/test/route.js` | P1 | BELUM | - |
| RTR-API-011 | router/api | `.dardcor-router/src/app/api/auth/status/route.js` | HTTP endpoint `src/app/api/auth/status/route.js` | P1 | BELUM | - |
| RTR-API-012 | router/api | `.dardcor-router/src/app/api/cli-tools/all-statuses/route.js` | HTTP endpoint `src/app/api/cli-tools/all-statuses/route.js` | P1 | BELUM | - |
| RTR-API-013 | router/api | `.dardcor-router/src/app/api/cli-tools/antigravity-mitm/alias/route.js` | HTTP endpoint `src/app/api/cli-tools/antigravity-mitm/alias/route.js` | P1 | BELUM | - |
| RTR-API-014 | router/api | `.dardcor-router/src/app/api/cli-tools/antigravity-mitm/route.js` | HTTP endpoint `src/app/api/cli-tools/antigravity-mitm/route.js` | P1 | BELUM | - |
| RTR-API-015 | router/api | `.dardcor-router/src/app/api/cli-tools/claude-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/claude-settings/route.js` | P1 | BELUM | - |
| RTR-API-016 | router/api | `.dardcor-router/src/app/api/cli-tools/cline-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/cline-settings/route.js` | P1 | BELUM | - |
| RTR-API-017 | router/api | `.dardcor-router/src/app/api/cli-tools/codewhale-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/codewhale-settings/route.js` | P1 | BELUM | - |
| RTR-API-018 | router/api | `.dardcor-router/src/app/api/cli-tools/codex-profiles/route.js` | HTTP endpoint `src/app/api/cli-tools/codex-profiles/route.js` | P1 | BELUM | - |
| RTR-API-019 | router/api | `.dardcor-router/src/app/api/cli-tools/codex-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/codex-settings/route.js` | P1 | BELUM | - |
| RTR-API-020 | router/api | `.dardcor-router/src/app/api/cli-tools/copilot-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/copilot-settings/route.js` | P1 | BELUM | - |
| RTR-API-021 | router/api | `.dardcor-router/src/app/api/cli-tools/cowork-mcp-registry/route.js` | HTTP endpoint `src/app/api/cli-tools/cowork-mcp-registry/route.js` | P1 | BELUM | - |
| RTR-API-022 | router/api | `.dardcor-router/src/app/api/cli-tools/cowork-mcp-tools/route.js` | HTTP endpoint `src/app/api/cli-tools/cowork-mcp-tools/route.js` | P1 | BELUM | - |
| RTR-API-023 | router/api | `.dardcor-router/src/app/api/cli-tools/cowork-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/cowork-settings/route.js` | P1 | BELUM | - |
| RTR-API-024 | router/api | `.dardcor-router/src/app/api/cli-tools/crush-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/crush-settings/route.js` | P1 | BELUM | - |
| RTR-API-025 | router/api | `.dardcor-router/src/app/api/cli-tools/deepseek-tui-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/deepseek-tui-settings/route.js` | P1 | BELUM | - |
| RTR-API-026 | router/api | `.dardcor-router/src/app/api/cli-tools/devin-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/devin-settings/route.js` | P1 | BELUM | - |
| RTR-API-027 | router/api | `.dardcor-router/src/app/api/cli-tools/droid-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/droid-settings/route.js` | P1 | BELUM | - |
| RTR-API-028 | router/api | `.dardcor-router/src/app/api/cli-tools/forge-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/forge-settings/route.js` | P1 | BELUM | - |
| RTR-API-029 | router/api | `.dardcor-router/src/app/api/cli-tools/grok-build-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/grok-build-settings/route.js` | P1 | BELUM | - |
| RTR-API-030 | router/api | `.dardcor-router/src/app/api/cli-tools/hermes-profiles/route.js` | HTTP endpoint `src/app/api/cli-tools/hermes-profiles/route.js` | P1 | BELUM | - |
| RTR-API-031 | router/api | `.dardcor-router/src/app/api/cli-tools/hermes-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/hermes-settings/route.js` | P1 | BELUM | - |
| RTR-API-032 | router/api | `.dardcor-router/src/app/api/cli-tools/jcode-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/jcode-settings/route.js` | P1 | BELUM | - |
| RTR-API-033 | router/api | `.dardcor-router/src/app/api/cli-tools/kilo-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/kilo-settings/route.js` | P1 | BELUM | - |
| RTR-API-034 | router/api | `.dardcor-router/src/app/api/cli-tools/omp-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/omp-settings/route.js` | P1 | BELUM | - |
| RTR-API-035 | router/api | `.dardcor-router/src/app/api/cli-tools/openclaw-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/openclaw-settings/route.js` | P1 | BELUM | - |
| RTR-API-036 | router/api | `.dardcor-router/src/app/api/cli-tools/opencode-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/opencode-settings/route.js` | P1 | BELUM | - |
| RTR-API-037 | router/api | `.dardcor-router/src/app/api/cli-tools/pi-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/pi-settings/route.js` | P1 | BELUM | - |
| RTR-API-038 | router/api | `.dardcor-router/src/app/api/cli-tools/smelt-settings/route.js` | HTTP endpoint `src/app/api/cli-tools/smelt-settings/route.js` | P1 | BELUM | - |
| RTR-API-039 | router/api | `.dardcor-router/src/app/api/combos/[id]/route.js` | HTTP endpoint `src/app/api/combos/[id]/route.js` | P1 | BELUM | - |
| RTR-API-040 | router/api | `.dardcor-router/src/app/api/combos/presets/route.js` | HTTP endpoint `src/app/api/combos/presets/route.js` | P1 | BELUM | - |
| RTR-API-041 | router/api | `.dardcor-router/src/app/api/combos/route.js` | HTTP endpoint `src/app/api/combos/route.js` | P1 | BELUM | - |
| RTR-API-042 | router/api | `.dardcor-router/src/app/api/headroom/extras/route.js` | HTTP endpoint `src/app/api/headroom/extras/route.js` | P1 | BELUM | - |
| RTR-API-043 | router/api | `.dardcor-router/src/app/api/headroom/proxy/[...path]/route.js` | HTTP endpoint `src/app/api/headroom/proxy/[...path]/route.js` | P1 | BELUM | - |
| RTR-API-044 | router/api | `.dardcor-router/src/app/api/headroom/restart/route.js` | HTTP endpoint `src/app/api/headroom/restart/route.js` | P1 | BELUM | - |
| RTR-API-045 | router/api | `.dardcor-router/src/app/api/headroom/start/route.js` | HTTP endpoint `src/app/api/headroom/start/route.js` | P1 | BELUM | - |
| RTR-API-046 | router/api | `.dardcor-router/src/app/api/headroom/status/route.js` | HTTP endpoint `src/app/api/headroom/status/route.js` | P1 | BELUM | - |
| RTR-API-047 | router/api | `.dardcor-router/src/app/api/headroom/stop/route.js` | HTTP endpoint `src/app/api/headroom/stop/route.js` | P1 | BELUM | - |
| RTR-API-048 | router/api | `.dardcor-router/src/app/api/health/route.js` | HTTP endpoint `src/app/api/health/route.js` | P1 | BELUM | - |
| RTR-API-049 | router/api | `.dardcor-router/src/app/api/init/route.js` | HTTP endpoint `src/app/api/init/route.js` | P1 | BELUM | - |
| RTR-API-050 | router/api | `.dardcor-router/src/app/api/locale/route.js` | HTTP endpoint `src/app/api/locale/route.js` | P1 | BELUM | - |
| RTR-API-051 | router/api | `.dardcor-router/src/app/api/mcp/[plugin]/message/route.js` | HTTP endpoint `src/app/api/mcp/[plugin]/message/route.js` | P1 | BELUM | - |
| RTR-API-052 | router/api | `.dardcor-router/src/app/api/mcp/[plugin]/sse/route.js` | HTTP endpoint `src/app/api/mcp/[plugin]/sse/route.js` | P1 | BELUM | - |
| RTR-API-053 | router/api | `.dardcor-router/src/app/api/media-providers/tts/deepgram/voices/route.js` | HTTP endpoint `src/app/api/media-providers/tts/deepgram/voices/route.js` | P1 | BELUM | - |
| RTR-API-054 | router/api | `.dardcor-router/src/app/api/media-providers/tts/elevenlabs/voices/route.js` | HTTP endpoint `src/app/api/media-providers/tts/elevenlabs/voices/route.js` | P1 | BELUM | - |
| RTR-API-055 | router/api | `.dardcor-router/src/app/api/media-providers/tts/inworld/voices/route.js` | HTTP endpoint `src/app/api/media-providers/tts/inworld/voices/route.js` | P1 | BELUM | - |
| RTR-API-056 | router/api | `.dardcor-router/src/app/api/media-providers/tts/minimax/voices/route.js` | HTTP endpoint `src/app/api/media-providers/tts/minimax/voices/route.js` | P1 | BELUM | - |
| RTR-API-057 | router/api | `.dardcor-router/src/app/api/media-providers/tts/voices/route.js` | HTTP endpoint `src/app/api/media-providers/tts/voices/route.js` | P1 | BELUM | - |
| RTR-API-058 | router/api | `.dardcor-router/src/app/api/models/alias/route.js` | HTTP endpoint `src/app/api/models/alias/route.js` | P1 | BELUM | - |
| RTR-API-059 | router/api | `.dardcor-router/src/app/api/models/availability/route.js` | HTTP endpoint `src/app/api/models/availability/route.js` | P1 | BELUM | - |
| RTR-API-060 | router/api | `.dardcor-router/src/app/api/models/catalog-sync/route.js` | HTTP endpoint `src/app/api/models/catalog-sync/route.js` | P1 | BELUM | - |
| RTR-API-061 | router/api | `.dardcor-router/src/app/api/models/custom/route.js` | HTTP endpoint `src/app/api/models/custom/route.js` | P1 | BELUM | - |
| RTR-API-062 | router/api | `.dardcor-router/src/app/api/models/disabled/route.js` | HTTP endpoint `src/app/api/models/disabled/route.js` | P1 | BELUM | - |
| RTR-API-063 | router/api | `.dardcor-router/src/app/api/models/route.js` | HTTP endpoint `src/app/api/models/route.js` | P1 | BELUM | - |
| RTR-API-064 | router/api | `.dardcor-router/src/app/api/models/test/route.js` | HTTP endpoint `src/app/api/models/test/route.js` | P1 | BELUM | - |
| RTR-API-065 | router/api | `.dardcor-router/src/app/api/oauth/[provider]/[action]/route.js` | HTTP endpoint `src/app/api/oauth/[provider]/[action]/route.js` | P0 | BELUM | - |
| RTR-API-066 | router/api | `.dardcor-router/src/app/api/oauth/antigravity/auto-import/route.js` | HTTP endpoint `src/app/api/oauth/antigravity/auto-import/route.js` | P0 | BELUM | - |
| RTR-API-067 | router/api | `.dardcor-router/src/app/api/oauth/callback-relay/route.js` | HTTP endpoint `src/app/api/oauth/callback-relay/route.js` | P0 | BELUM | - |
| RTR-API-068 | router/api | `.dardcor-router/src/app/api/oauth/codex/bulk-import/route.js` | HTTP endpoint `src/app/api/oauth/codex/bulk-import/route.js` | P0 | BELUM | - |
| RTR-API-069 | router/api | `.dardcor-router/src/app/api/oauth/codex/import-token/route.js` | HTTP endpoint `src/app/api/oauth/codex/import-token/route.js` | P0 | BELUM | - |
| RTR-API-070 | router/api | `.dardcor-router/src/app/api/oauth/cursor/auto-import/route.js` | HTTP endpoint `src/app/api/oauth/cursor/auto-import/route.js` | P0 | BELUM | - |
| RTR-API-071 | router/api | `.dardcor-router/src/app/api/oauth/cursor/import/route.js` | HTTP endpoint `src/app/api/oauth/cursor/import/route.js` | P0 | BELUM | - |
| RTR-API-072 | router/api | `.dardcor-router/src/app/api/oauth/gitlab/pat/route.js` | HTTP endpoint `src/app/api/oauth/gitlab/pat/route.js` | P0 | BELUM | - |
| RTR-API-073 | router/api | `.dardcor-router/src/app/api/oauth/grok-cli/bulk-import/route.js` | HTTP endpoint `src/app/api/oauth/grok-cli/bulk-import/route.js` | P0 | BELUM | - |
| RTR-API-074 | router/api | `.dardcor-router/src/app/api/oauth/iflow/cookie/route.js` | HTTP endpoint `src/app/api/oauth/iflow/cookie/route.js` | P0 | BELUM | - |
| RTR-API-075 | router/api | `.dardcor-router/src/app/api/oauth/kiro/api-key/route.js` | HTTP endpoint `src/app/api/oauth/kiro/api-key/route.js` | P0 | BELUM | - |
| RTR-API-076 | router/api | `.dardcor-router/src/app/api/oauth/kiro/auto-import/route.js` | HTTP endpoint `src/app/api/oauth/kiro/auto-import/route.js` | P0 | BELUM | - |
| RTR-API-077 | router/api | `.dardcor-router/src/app/api/oauth/kiro/import-cli-proxy/route.js` | HTTP endpoint `src/app/api/oauth/kiro/import-cli-proxy/route.js` | P0 | BELUM | - |
| RTR-API-078 | router/api | `.dardcor-router/src/app/api/oauth/kiro/import/route.js` | HTTP endpoint `src/app/api/oauth/kiro/import/route.js` | P0 | BELUM | - |
| RTR-API-079 | router/api | `.dardcor-router/src/app/api/oauth/kiro/social-authorize/route.js` | HTTP endpoint `src/app/api/oauth/kiro/social-authorize/route.js` | P0 | BELUM | - |
| RTR-API-080 | router/api | `.dardcor-router/src/app/api/oauth/kiro/social-exchange/route.js` | HTTP endpoint `src/app/api/oauth/kiro/social-exchange/route.js` | P0 | BELUM | - |
| RTR-API-081 | router/api | `.dardcor-router/src/app/api/oauth/xiaomi-mimo/api-key/route.js` | HTTP endpoint `src/app/api/oauth/xiaomi-mimo/api-key/route.js` | P0 | BELUM | - |
| RTR-API-082 | router/api | `.dardcor-router/src/app/api/oauth/xiaomi-mimo/auto-import/route.js` | HTTP endpoint `src/app/api/oauth/xiaomi-mimo/auto-import/route.js` | P0 | BELUM | - |
| RTR-API-083 | router/api | `.dardcor-router/src/app/api/oauth/xiaomi-mimo/login/start/route.js` | HTTP endpoint `src/app/api/oauth/xiaomi-mimo/login/start/route.js` | P0 | BELUM | - |
| RTR-API-084 | router/api | `.dardcor-router/src/app/api/oauth/xiaomi-mimo/login/status/route.js` | HTTP endpoint `src/app/api/oauth/xiaomi-mimo/login/status/route.js` | P0 | BELUM | - |
| RTR-API-085 | router/api | `.dardcor-router/src/app/api/oauth/zed/auto-import/route.js` | HTTP endpoint `src/app/api/oauth/zed/auto-import/route.js` | P0 | BELUM | - |
| RTR-API-086 | router/api | `.dardcor-router/src/app/api/oauth/zed/import/route.js` | HTTP endpoint `src/app/api/oauth/zed/import/route.js` | P0 | BELUM | - |
| RTR-API-087 | router/api | `.dardcor-router/src/app/api/pricing/route.js` | HTTP endpoint `src/app/api/pricing/route.js` | P1 | BELUM | - |
| RTR-API-088 | router/api | `.dardcor-router/src/app/api/provider-nodes/[id]/route.js` | HTTP endpoint `src/app/api/provider-nodes/[id]/route.js` | P1 | BELUM | - |
| RTR-API-089 | router/api | `.dardcor-router/src/app/api/provider-nodes/route.js` | HTTP endpoint `src/app/api/provider-nodes/route.js` | P1 | BELUM | - |
| RTR-API-090 | router/api | `.dardcor-router/src/app/api/provider-nodes/validate/route.js` | HTTP endpoint `src/app/api/provider-nodes/validate/route.js` | P1 | BELUM | - |
| RTR-API-091 | router/api | `.dardcor-router/src/app/api/providers/[id]/models/route.js` | HTTP endpoint `src/app/api/providers/[id]/models/route.js` | P1 | BELUM | - |
| RTR-API-092 | router/api | `.dardcor-router/src/app/api/providers/[id]/overrides/route.js` | HTTP endpoint `src/app/api/providers/[id]/overrides/route.js` | P1 | BELUM | - |
| RTR-API-093 | router/api | `.dardcor-router/src/app/api/providers/[id]/route.js` | HTTP endpoint `src/app/api/providers/[id]/route.js` | P1 | BELUM | - |
| RTR-API-094 | router/api | `.dardcor-router/src/app/api/providers/[id]/test-models/route.js` | HTTP endpoint `src/app/api/providers/[id]/test-models/route.js` | P1 | BELUM | - |
| RTR-API-095 | router/api | `.dardcor-router/src/app/api/providers/[id]/test/route.js` | HTTP endpoint `src/app/api/providers/[id]/test/route.js` | P1 | BELUM | - |
| RTR-API-096 | router/api | `.dardcor-router/src/app/api/providers/client/route.js` | HTTP endpoint `src/app/api/providers/client/route.js` | P1 | BELUM | - |
| RTR-API-097 | router/api | `.dardcor-router/src/app/api/providers/kilo/free-models/route.js` | HTTP endpoint `src/app/api/providers/kilo/free-models/route.js` | P1 | BELUM | - |
| RTR-API-098 | router/api | `.dardcor-router/src/app/api/providers/route.js` | HTTP endpoint `src/app/api/providers/route.js` | P1 | BELUM | - |
| RTR-API-099 | router/api | `.dardcor-router/src/app/api/providers/status/[providerId]/route.js` | HTTP endpoint `src/app/api/providers/status/[providerId]/route.js` | P1 | BELUM | - |
| RTR-API-100 | router/api | `.dardcor-router/src/app/api/providers/status/route.js` | HTTP endpoint `src/app/api/providers/status/route.js` | P1 | BELUM | - |
| RTR-API-101 | router/api | `.dardcor-router/src/app/api/providers/suggested-models/route.js` | HTTP endpoint `src/app/api/providers/suggested-models/route.js` | P1 | BELUM | - |
| RTR-API-102 | router/api | `.dardcor-router/src/app/api/providers/test-batch/route.js` | HTTP endpoint `src/app/api/providers/test-batch/route.js` | P1 | BELUM | - |
| RTR-API-103 | router/api | `.dardcor-router/src/app/api/providers/validate/route.js` | HTTP endpoint `src/app/api/providers/validate/route.js` | P1 | BELUM | - |
| RTR-API-104 | router/api | `.dardcor-router/src/app/api/providers/web-login/route.js` | HTTP endpoint `src/app/api/providers/web-login/route.js` | P1 | BELUM | - |
| RTR-API-105 | router/api | `.dardcor-router/src/app/api/proxy-pools/[id]/route.js` | HTTP endpoint `src/app/api/proxy-pools/[id]/route.js` | P1 | BELUM | - |
| RTR-API-106 | router/api | `.dardcor-router/src/app/api/proxy-pools/[id]/test/route.js` | HTTP endpoint `src/app/api/proxy-pools/[id]/test/route.js` | P1 | BELUM | - |
| RTR-API-107 | router/api | `.dardcor-router/src/app/api/proxy-pools/cloudflare-deploy/route.js` | HTTP endpoint `src/app/api/proxy-pools/cloudflare-deploy/route.js` | P1 | BELUM | - |
| RTR-API-108 | router/api | `.dardcor-router/src/app/api/proxy-pools/deno-deploy/route.js` | HTTP endpoint `src/app/api/proxy-pools/deno-deploy/route.js` | P1 | BELUM | - |
| RTR-API-109 | router/api | `.dardcor-router/src/app/api/proxy-pools/netlify-deploy/route.js` | HTTP endpoint `src/app/api/proxy-pools/netlify-deploy/route.js` | P1 | BELUM | - |
| RTR-API-110 | router/api | `.dardcor-router/src/app/api/proxy-pools/route.js` | HTTP endpoint `src/app/api/proxy-pools/route.js` | P1 | BELUM | - |
| RTR-API-111 | router/api | `.dardcor-router/src/app/api/proxy-pools/vercel-deploy/route.js` | HTTP endpoint `src/app/api/proxy-pools/vercel-deploy/route.js` | P1 | BELUM | - |
| RTR-API-112 | router/api | `.dardcor-router/src/app/api/pxpipe/health/route.js` | HTTP endpoint `src/app/api/pxpipe/health/route.js` | P1 | BELUM | - |
| RTR-API-113 | router/api | `.dardcor-router/src/app/api/pxpipe/install/route.js` | HTTP endpoint `src/app/api/pxpipe/install/route.js` | P1 | BELUM | - |
| RTR-API-114 | router/api | `.dardcor-router/src/app/api/pxpipe/logs/route.js` | HTTP endpoint `src/app/api/pxpipe/logs/route.js` | P1 | BELUM | - |
| RTR-API-115 | router/api | `.dardcor-router/src/app/api/pxpipe/restart/route.js` | HTTP endpoint `src/app/api/pxpipe/restart/route.js` | P1 | BELUM | - |
| RTR-API-116 | router/api | `.dardcor-router/src/app/api/pxpipe/start/route.js` | HTTP endpoint `src/app/api/pxpipe/start/route.js` | P1 | BELUM | - |
| RTR-API-117 | router/api | `.dardcor-router/src/app/api/pxpipe/stats/route.js` | HTTP endpoint `src/app/api/pxpipe/stats/route.js` | P1 | BELUM | - |
| RTR-API-118 | router/api | `.dardcor-router/src/app/api/pxpipe/status/route.js` | HTTP endpoint `src/app/api/pxpipe/status/route.js` | P1 | BELUM | - |
| RTR-API-119 | router/api | `.dardcor-router/src/app/api/pxpipe/stop/route.js` | HTTP endpoint `src/app/api/pxpipe/stop/route.js` | P1 | BELUM | - |
| RTR-API-120 | router/api | `.dardcor-router/src/app/api/settings/database/route.js` | HTTP endpoint `src/app/api/settings/database/route.js` | P1 | BELUM | - |
| RTR-API-121 | router/api | `.dardcor-router/src/app/api/settings/proxy-test/route.js` | HTTP endpoint `src/app/api/settings/proxy-test/route.js` | P1 | BELUM | - |
| RTR-API-122 | router/api | `.dardcor-router/src/app/api/settings/require-login/route.js` | HTTP endpoint `src/app/api/settings/require-login/route.js` | P1 | BELUM | - |
| RTR-API-123 | router/api | `.dardcor-router/src/app/api/settings/route.js` | HTTP endpoint `src/app/api/settings/route.js` | P1 | BELUM | - |
| RTR-API-124 | router/api | `.dardcor-router/src/app/api/shutdown/route.js` | HTTP endpoint `src/app/api/shutdown/route.js` | P1 | BELUM | - |
| RTR-API-125 | router/api | `.dardcor-router/src/app/api/tags/route.js` | HTTP endpoint `src/app/api/tags/route.js` | P1 | BELUM | - |
| RTR-API-126 | router/api | `.dardcor-router/src/app/api/test-env/route.js` | HTTP endpoint `src/app/api/test-env/route.js` | P1 | BELUM | - |
| RTR-API-127 | router/api | `.dardcor-router/src/app/api/translator/console-logs/route.js` | HTTP endpoint `src/app/api/translator/console-logs/route.js` | P1 | BELUM | - |
| RTR-API-128 | router/api | `.dardcor-router/src/app/api/translator/console-logs/stream/route.js` | HTTP endpoint `src/app/api/translator/console-logs/stream/route.js` | P1 | BELUM | - |
| RTR-API-129 | router/api | `.dardcor-router/src/app/api/translator/load/route.js` | HTTP endpoint `src/app/api/translator/load/route.js` | P1 | BELUM | - |
| RTR-API-130 | router/api | `.dardcor-router/src/app/api/translator/save/route.js` | HTTP endpoint `src/app/api/translator/save/route.js` | P1 | BELUM | - |
| RTR-API-131 | router/api | `.dardcor-router/src/app/api/translator/send/route.js` | HTTP endpoint `src/app/api/translator/send/route.js` | P1 | BELUM | - |
| RTR-API-132 | router/api | `.dardcor-router/src/app/api/translator/translate/route.js` | HTTP endpoint `src/app/api/translator/translate/route.js` | P1 | BELUM | - |
| RTR-API-133 | router/api | `.dardcor-router/src/app/api/tunnel/disable/route.js` | HTTP endpoint `src/app/api/tunnel/disable/route.js` | P1 | BELUM | - |
| RTR-API-134 | router/api | `.dardcor-router/src/app/api/tunnel/enable/route.js` | HTTP endpoint `src/app/api/tunnel/enable/route.js` | P1 | BELUM | - |
| RTR-API-135 | router/api | `.dardcor-router/src/app/api/tunnel/status/route.js` | HTTP endpoint `src/app/api/tunnel/status/route.js` | P1 | BELUM | - |
| RTR-API-136 | router/api | `.dardcor-router/src/app/api/tunnel/tailscale-check/route.js` | HTTP endpoint `src/app/api/tunnel/tailscale-check/route.js` | P1 | BELUM | - |
| RTR-API-137 | router/api | `.dardcor-router/src/app/api/tunnel/tailscale-disable/route.js` | HTTP endpoint `src/app/api/tunnel/tailscale-disable/route.js` | P1 | BELUM | - |
| RTR-API-138 | router/api | `.dardcor-router/src/app/api/tunnel/tailscale-enable/route.js` | HTTP endpoint `src/app/api/tunnel/tailscale-enable/route.js` | P1 | BELUM | - |
| RTR-API-139 | router/api | `.dardcor-router/src/app/api/tunnel/tailscale-install/route.js` | HTTP endpoint `src/app/api/tunnel/tailscale-install/route.js` | P1 | BELUM | - |
| RTR-API-140 | router/api | `.dardcor-router/src/app/api/usage/[connectionId]/claude-reset/route.js` | HTTP endpoint `src/app/api/usage/[connectionId]/claude-reset/route.js` | P1 | BELUM | - |
| RTR-API-141 | router/api | `.dardcor-router/src/app/api/usage/[connectionId]/codex-reset-credits/route.js` | HTTP endpoint `src/app/api/usage/[connectionId]/codex-reset-credits/route.js` | P1 | BELUM | - |
| RTR-API-142 | router/api | `.dardcor-router/src/app/api/usage/[connectionId]/route.js` | HTTP endpoint `src/app/api/usage/[connectionId]/route.js` | P1 | BELUM | - |
| RTR-API-143 | router/api | `.dardcor-router/src/app/api/usage/chart/route.js` | HTTP endpoint `src/app/api/usage/chart/route.js` | P1 | BELUM | - |
| RTR-API-144 | router/api | `.dardcor-router/src/app/api/usage/history/route.js` | HTTP endpoint `src/app/api/usage/history/route.js` | P1 | BELUM | - |
| RTR-API-145 | router/api | `.dardcor-router/src/app/api/usage/logs/route.js` | HTTP endpoint `src/app/api/usage/logs/route.js` | P1 | BELUM | - |
| RTR-API-146 | router/api | `.dardcor-router/src/app/api/usage/providers/route.js` | HTTP endpoint `src/app/api/usage/providers/route.js` | P1 | BELUM | - |
| RTR-API-147 | router/api | `.dardcor-router/src/app/api/usage/request-details/route.js` | HTTP endpoint `src/app/api/usage/request-details/route.js` | P1 | BELUM | - |
| RTR-API-148 | router/api | `.dardcor-router/src/app/api/usage/request-logs/route.js` | HTTP endpoint `src/app/api/usage/request-logs/route.js` | P1 | BELUM | - |
| RTR-API-149 | router/api | `.dardcor-router/src/app/api/usage/stats/route.js` | HTTP endpoint `src/app/api/usage/stats/route.js` | P1 | BELUM | - |
| RTR-API-150 | router/api | `.dardcor-router/src/app/api/usage/stream/route.js` | HTTP endpoint `src/app/api/usage/stream/route.js` | P1 | BELUM | - |
| RTR-API-151 | router/api | `.dardcor-router/src/app/api/v1/api/chat/route.js` | HTTP endpoint `src/app/api/v1/api/chat/route.js` | P0 | BELUM | - |
| RTR-API-152 | router/api | `.dardcor-router/src/app/api/v1/audio/speech/route.js` | HTTP endpoint `src/app/api/v1/audio/speech/route.js` | P0 | BELUM | - |
| RTR-API-153 | router/api | `.dardcor-router/src/app/api/v1/audio/transcriptions/route.js` | HTTP endpoint `src/app/api/v1/audio/transcriptions/route.js` | P0 | BELUM | - |
| RTR-API-154 | router/api | `.dardcor-router/src/app/api/v1/audio/voices/route.js` | HTTP endpoint `src/app/api/v1/audio/voices/route.js` | P0 | BELUM | - |
| RTR-API-155 | router/api | `.dardcor-router/src/app/api/v1/chat/completions/route.js` | HTTP endpoint `src/app/api/v1/chat/completions/route.js` | P0 | BELUM | - |
| RTR-API-156 | router/api | `.dardcor-router/src/app/api/v1/embeddings/route.js` | HTTP endpoint `src/app/api/v1/embeddings/route.js` | P0 | BELUM | - |
| RTR-API-157 | router/api | `.dardcor-router/src/app/api/v1/images/generations/route.js` | HTTP endpoint `src/app/api/v1/images/generations/route.js` | P0 | BELUM | - |
| RTR-API-158 | router/api | `.dardcor-router/src/app/api/v1/messages/count_tokens/route.js` | HTTP endpoint `src/app/api/v1/messages/count_tokens/route.js` | P0 | BELUM | - |
| RTR-API-159 | router/api | `.dardcor-router/src/app/api/v1/messages/route.js` | HTTP endpoint `src/app/api/v1/messages/route.js` | P0 | BELUM | - |
| RTR-API-160 | router/api | `.dardcor-router/src/app/api/v1/models/[...model]/route.js` | HTTP endpoint `src/app/api/v1/models/[...model]/route.js` | P0 | BELUM | - |
| RTR-API-161 | router/api | `.dardcor-router/src/app/api/v1/models/info/route.js` | HTTP endpoint `src/app/api/v1/models/info/route.js` | P0 | BELUM | - |
| RTR-API-162 | router/api | `.dardcor-router/src/app/api/v1/models/route.js` | HTTP endpoint `src/app/api/v1/models/route.js` | P0 | BELUM | - |
| RTR-API-163 | router/api | `.dardcor-router/src/app/api/v1/responses/compact/route.js` | HTTP endpoint `src/app/api/v1/responses/compact/route.js` | P0 | BELUM | - |
| RTR-API-164 | router/api | `.dardcor-router/src/app/api/v1/responses/route.js` | HTTP endpoint `src/app/api/v1/responses/route.js` | P0 | BELUM | - |
| RTR-API-165 | router/api | `.dardcor-router/src/app/api/v1/route.js` | HTTP endpoint `src/app/api/v1/route.js` | P0 | BELUM | - |
| RTR-API-166 | router/api | `.dardcor-router/src/app/api/v1/search/route.js` | HTTP endpoint `src/app/api/v1/search/route.js` | P0 | BELUM | - |
| RTR-API-167 | router/api | `.dardcor-router/src/app/api/v1/systemone/route.js` | HTTP endpoint `src/app/api/v1/systemone/route.js` | P0 | BELUM | - |
| RTR-API-168 | router/api | `.dardcor-router/src/app/api/v1/videos/[id]/route.js` | HTTP endpoint `src/app/api/v1/videos/[id]/route.js` | P0 | BELUM | - |
| RTR-API-169 | router/api | `.dardcor-router/src/app/api/v1/videos/edits/route.js` | HTTP endpoint `src/app/api/v1/videos/edits/route.js` | P0 | BELUM | - |
| RTR-API-170 | router/api | `.dardcor-router/src/app/api/v1/videos/extensions/route.js` | HTTP endpoint `src/app/api/v1/videos/extensions/route.js` | P0 | BELUM | - |
| RTR-API-171 | router/api | `.dardcor-router/src/app/api/v1/videos/generations/route.js` | HTTP endpoint `src/app/api/v1/videos/generations/route.js` | P0 | BELUM | - |
| RTR-API-172 | router/api | `.dardcor-router/src/app/api/v1/web/fetch/route.js` | HTTP endpoint `src/app/api/v1/web/fetch/route.js` | P0 | BELUM | - |
| RTR-API-173 | router/api | `.dardcor-router/src/app/api/v1beta/models/[...path]/route.js` | HTTP endpoint `src/app/api/v1beta/models/[...path]/route.js` | P1 | BELUM | - |
| RTR-API-174 | router/api | `.dardcor-router/src/app/api/v1beta/models/route.js` | HTTP endpoint `src/app/api/v1beta/models/route.js` | P1 | BELUM | - |
| RTR-API-175 | router/api | `.dardcor-router/src/app/api/version/route.js` | HTTP endpoint `src/app/api/version/route.js` | P1 | BELUM | - |
| RTR-API-176 | router/api | `.dardcor-router/src/app/api/version/shutdown/route.js` | HTTP endpoint `src/app/api/version/shutdown/route.js` | P1 | BELUM | - |
| RTR-API-177 | router/api | `.dardcor-router/src/app/api/version/update/route.js` | HTTP endpoint `src/app/api/version/update/route.js` | P1 | BELUM | - |
| RTR-UI-001 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/basic-chat/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/basic-chat/page.js` | P1 | BELUM | - |
| RTR-UI-002 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/cli-tools/[toolId]/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/cli-tools/[toolId]/page.js` | P1 | BELUM | - |
| RTR-UI-003 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/cli-tools/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/cli-tools/page.js` | P1 | BELUM | - |
| RTR-UI-004 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/combos/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/combos/page.js` | P1 | BELUM | - |
| RTR-UI-005 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/console-log/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/console-log/page.js` | P1 | BELUM | - |
| RTR-UI-006 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/endpoint/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/endpoint/page.js` | P1 | BELUM | - |
| RTR-UI-007 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/media-providers/[kind]/[id]/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/media-providers/[kind]/[id]/page.js` | P1 | BELUM | - |
| RTR-UI-008 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/media-providers/[kind]/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/media-providers/[kind]/page.js` | P1 | BELUM | - |
| RTR-UI-009 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/media-providers/combo/[id]/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/media-providers/combo/[id]/page.js` | P1 | BELUM | - |
| RTR-UI-010 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/media-providers/web/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/media-providers/web/page.js` | P1 | BELUM | - |
| RTR-UI-011 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/mitm/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/mitm/page.js` | P1 | BELUM | - |
| RTR-UI-012 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/page.js` | P1 | BELUM | - |
| RTR-UI-013 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/profile/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/profile/page.js` | P1 | BELUM | - |
| RTR-UI-014 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/providers/[id]/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/providers/[id]/page.js` | P1 | BELUM | - |
| RTR-UI-015 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/providers/new/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/providers/new/page.js` | P1 | BELUM | - |
| RTR-UI-016 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/providers/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/providers/page.js` | P1 | BELUM | - |
| RTR-UI-017 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/proxy-pools/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/proxy-pools/page.js` | P1 | BELUM | - |
| RTR-UI-018 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/pxpipe/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/pxpipe/page.js` | P1 | BELUM | - |
| RTR-UI-019 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/quota/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/quota/page.js` | P1 | BELUM | - |
| RTR-UI-020 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/skills/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/skills/page.js` | P1 | BELUM | - |
| RTR-UI-021 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/token-saver/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/token-saver/page.js` | P1 | BELUM | - |
| RTR-UI-022 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/translator/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/translator/page.js` | P1 | BELUM | - |
| RTR-UI-023 | router/dashboard | `.dardcor-router/src/app/(dashboard)/dashboard/usage/page.js` | Halaman dashboard router `src/app/(dashboard)/dashboard/usage/page.js` | P1 | BELUM | - |
| RTR-UI-024 | router/dashboard | `.dardcor-router/src/app/callback/page.js` | Halaman dashboard router `src/app/callback/page.js` | P1 | BELUM | - |
| RTR-UI-025 | router/dashboard | `.dardcor-router/src/app/dashboard/settings/pricing/page.js` | Halaman dashboard router `src/app/dashboard/settings/pricing/page.js` | P1 | BELUM | - |
| RTR-UI-026 | router/dashboard | `.dardcor-router/src/app/docs/[...slug]/page.jsx` | Halaman dashboard router `src/app/docs/[...slug]/page.jsx` | P1 | BELUM | - |
| RTR-UI-027 | router/dashboard | `.dardcor-router/src/app/docs/page.jsx` | Halaman dashboard router `src/app/docs/page.jsx` | P1 | BELUM | - |
| RTR-UI-028 | router/dashboard | `.dardcor-router/src/app/landing/page.js` | Halaman dashboard router `src/app/landing/page.js` | P1 | BELUM | - |
| RTR-UI-029 | router/dashboard | `.dardcor-router/src/app/login/page.js` | Halaman dashboard router `src/app/login/page.js` | P1 | BELUM | - |
| RTR-UI-030 | router/dashboard | `.dardcor-router/src/app/page.js` | Halaman dashboard router `src/app/page.js` | P1 | BELUM | - |
| RTR-PROV-001 | router/provider | `.dardcor-router/open-sse/providers/registry/agnes.js` | Registrasi provider `agnes` | P1 | BELUM | - |
| RTR-PROV-002 | router/provider | `.dardcor-router/open-sse/providers/registry/alicode-intl.js` | Registrasi provider `alicode-intl` | P1 | BELUM | - |
| RTR-PROV-003 | router/provider | `.dardcor-router/open-sse/providers/registry/alicode.js` | Registrasi provider `alicode` | P1 | BELUM | - |
| RTR-PROV-004 | router/provider | `.dardcor-router/open-sse/providers/registry/alims-intl.js` | Registrasi provider `alims-intl` | P1 | BELUM | - |
| RTR-PROV-005 | router/provider | `.dardcor-router/open-sse/providers/registry/alitp-intl.js` | Registrasi provider `alitp-intl` | P1 | BELUM | - |
| RTR-PROV-006 | router/provider | `.dardcor-router/open-sse/providers/registry/anthropic.js` | Registrasi provider `anthropic` | P0 | BELUM | - |
| RTR-PROV-007 | router/provider | `.dardcor-router/open-sse/providers/registry/antigravity.js` | Registrasi provider `antigravity` | P0 | BELUM | - |
| RTR-PROV-008 | router/provider | `.dardcor-router/open-sse/providers/registry/api-airforce.js` | Registrasi provider `api-airforce` | P1 | BELUM | - |
| RTR-PROV-009 | router/provider | `.dardcor-router/open-sse/providers/registry/assemblyai.js` | Registrasi provider `assemblyai` | P1 | BELUM | - |
| RTR-PROV-010 | router/provider | `.dardcor-router/open-sse/providers/registry/atria.js` | Registrasi provider `atria` | P1 | BELUM | - |
| RTR-PROV-011 | router/provider | `.dardcor-router/open-sse/providers/registry/aws-polly.js` | Registrasi provider `aws-polly` | P1 | BELUM | - |
| RTR-PROV-012 | router/provider | `.dardcor-router/open-sse/providers/registry/azure.js` | Registrasi provider `azure` | P1 | BELUM | - |
| RTR-PROV-013 | router/provider | `.dardcor-router/open-sse/providers/registry/bai.js` | Registrasi provider `bai` | P1 | BELUM | - |
| RTR-PROV-014 | router/provider | `.dardcor-router/open-sse/providers/registry/baidu.js` | Registrasi provider `baidu` | P1 | BELUM | - |
| RTR-PROV-015 | router/provider | `.dardcor-router/open-sse/providers/registry/bazaarlink.js` | Registrasi provider `bazaarlink` | P1 | BELUM | - |
| RTR-PROV-016 | router/provider | `.dardcor-router/open-sse/providers/registry/bedrock-xai.js` | Registrasi provider `bedrock-xai` | P1 | BELUM | - |
| RTR-PROV-017 | router/provider | `.dardcor-router/open-sse/providers/registry/bedrock.js` | Registrasi provider `bedrock` | P1 | BELUM | - |
| RTR-PROV-018 | router/provider | `.dardcor-router/open-sse/providers/registry/black-forest-labs.js` | Registrasi provider `black-forest-labs` | P1 | BELUM | - |
| RTR-PROV-019 | router/provider | `.dardcor-router/open-sse/providers/registry/blackbox.js` | Registrasi provider `blackbox` | P1 | BELUM | - |
| RTR-PROV-020 | router/provider | `.dardcor-router/open-sse/providers/registry/bluesminds.js` | Registrasi provider `bluesminds` | P1 | BELUM | - |
| RTR-PROV-021 | router/provider | `.dardcor-router/open-sse/providers/registry/brave-search.js` | Registrasi provider `brave-search` | P1 | BELUM | - |
| RTR-PROV-022 | router/provider | `.dardcor-router/open-sse/providers/registry/byteplus.js` | Registrasi provider `byteplus` | P1 | BELUM | - |
| RTR-PROV-023 | router/provider | `.dardcor-router/open-sse/providers/registry/cartesia.js` | Registrasi provider `cartesia` | P1 | BELUM | - |
| RTR-PROV-024 | router/provider | `.dardcor-router/open-sse/providers/registry/cerebras.js` | Registrasi provider `cerebras` | P1 | BELUM | - |
| RTR-PROV-025 | router/provider | `.dardcor-router/open-sse/providers/registry/chatgpt-web.js` | Registrasi provider `chatgpt-web` | P1 | DITUNDA | AGENTS.md Bagian 7 (cookie/anti-bot) |
| RTR-PROV-026 | router/provider | `.dardcor-router/open-sse/providers/registry/chutes.js` | Registrasi provider `chutes` | P1 | BELUM | - |
| RTR-PROV-027 | router/provider | `.dardcor-router/open-sse/providers/registry/claude.js` | Registrasi provider `claude` | P0 | BELUM | - |
| RTR-PROV-028 | router/provider | `.dardcor-router/open-sse/providers/registry/cline.js` | Registrasi provider `cline` | P1 | BELUM | - |
| RTR-PROV-029 | router/provider | `.dardcor-router/open-sse/providers/registry/clinepass.js` | Registrasi provider `clinepass` | P1 | BELUM | - |
| RTR-PROV-030 | router/provider | `.dardcor-router/open-sse/providers/registry/cloudflare-ai.js` | Registrasi provider `cloudflare-ai` | P1 | BELUM | - |
| RTR-PROV-031 | router/provider | `.dardcor-router/open-sse/providers/registry/codebuddy-cn.js` | Registrasi provider `codebuddy-cn` | P1 | BELUM | - |
| RTR-PROV-032 | router/provider | `.dardcor-router/open-sse/providers/registry/codebuddy-intl.js` | Registrasi provider `codebuddy-intl` | P1 | BELUM | - |
| RTR-PROV-033 | router/provider | `.dardcor-router/open-sse/providers/registry/codex.js` | Registrasi provider `codex` | P0 | BELUM | - |
| RTR-PROV-034 | router/provider | `.dardcor-router/open-sse/providers/registry/cohere.js` | Registrasi provider `cohere` | P1 | BELUM | - |
| RTR-PROV-035 | router/provider | `.dardcor-router/open-sse/providers/registry/comfyui.js` | Registrasi provider `comfyui` | P1 | BELUM | - |
| RTR-PROV-036 | router/provider | `.dardcor-router/open-sse/providers/registry/commandcode.js` | Registrasi provider `commandcode` | P1 | BELUM | - |
| RTR-PROV-037 | router/provider | `.dardcor-router/open-sse/providers/registry/coqui.js` | Registrasi provider `coqui` | P1 | BELUM | - |
| RTR-PROV-038 | router/provider | `.dardcor-router/open-sse/providers/registry/cursor.js` | Registrasi provider `cursor` | P1 | BELUM | - |
| RTR-PROV-039 | router/provider | `.dardcor-router/open-sse/providers/registry/dahl.js` | Registrasi provider `dahl` | P1 | BELUM | - |
| RTR-PROV-040 | router/provider | `.dardcor-router/open-sse/providers/registry/deepgram.js` | Registrasi provider `deepgram` | P1 | BELUM | - |
| RTR-PROV-041 | router/provider | `.dardcor-router/open-sse/providers/registry/deepseek-web.js` | Registrasi provider `deepseek-web` | P1 | DITUNDA | AGENTS.md Bagian 7 (cookie/anti-bot) |
| RTR-PROV-042 | router/provider | `.dardcor-router/open-sse/providers/registry/deepseek.js` | Registrasi provider `deepseek` | P0 | BELUM | - |
| RTR-PROV-043 | router/provider | `.dardcor-router/open-sse/providers/registry/devin-cli.js` | Registrasi provider `devin-cli` | P1 | BELUM | - |
| RTR-PROV-044 | router/provider | `.dardcor-router/open-sse/providers/registry/edge-tts.js` | Registrasi provider `edge-tts` | P1 | BELUM | - |
| RTR-PROV-045 | router/provider | `.dardcor-router/open-sse/providers/registry/elevenlabs.js` | Registrasi provider `elevenlabs` | P1 | BELUM | - |
| RTR-PROV-046 | router/provider | `.dardcor-router/open-sse/providers/registry/exa.js` | Registrasi provider `exa` | P1 | BELUM | - |
| RTR-PROV-047 | router/provider | `.dardcor-router/open-sse/providers/registry/fal-ai.js` | Registrasi provider `fal-ai` | P1 | BELUM | - |
| RTR-PROV-048 | router/provider | `.dardcor-router/open-sse/providers/registry/featherless.js` | Registrasi provider `featherless` | P1 | BELUM | - |
| RTR-PROV-049 | router/provider | `.dardcor-router/open-sse/providers/registry/firecrawl.js` | Registrasi provider `firecrawl` | P1 | BELUM | - |
| RTR-PROV-050 | router/provider | `.dardcor-router/open-sse/providers/registry/fireworks.js` | Registrasi provider `fireworks` | P1 | BELUM | - |
| RTR-PROV-051 | router/provider | `.dardcor-router/open-sse/providers/registry/fish-audio.js` | Registrasi provider `fish-audio` | P1 | BELUM | - |
| RTR-PROV-052 | router/provider | `.dardcor-router/open-sse/providers/registry/gemini-cli.js` | Registrasi provider `gemini-cli` | P1 | BELUM | - |
| RTR-PROV-053 | router/provider | `.dardcor-router/open-sse/providers/registry/gemini-web.js` | Registrasi provider `gemini-web` | P1 | DITUNDA | AGENTS.md Bagian 7 (cookie/anti-bot) |
| RTR-PROV-054 | router/provider | `.dardcor-router/open-sse/providers/registry/gemini.js` | Registrasi provider `gemini` | P0 | BELUM | - |
| RTR-PROV-055 | router/provider | `.dardcor-router/open-sse/providers/registry/github.js` | Registrasi provider `github` | P0 | BELUM | - |
| RTR-PROV-056 | router/provider | `.dardcor-router/open-sse/providers/registry/gitlab.js` | Registrasi provider `gitlab` | P1 | BELUM | - |
| RTR-PROV-057 | router/provider | `.dardcor-router/open-sse/providers/registry/glm-cn.js` | Registrasi provider `glm-cn` | P1 | BELUM | - |
| RTR-PROV-058 | router/provider | `.dardcor-router/open-sse/providers/registry/glm.js` | Registrasi provider `glm` | P1 | BELUM | - |
| RTR-PROV-059 | router/provider | `.dardcor-router/open-sse/providers/registry/google-pse.js` | Registrasi provider `google-pse` | P1 | BELUM | - |
| RTR-PROV-060 | router/provider | `.dardcor-router/open-sse/providers/registry/google-tts.js` | Registrasi provider `google-tts` | P1 | BELUM | - |
| RTR-PROV-061 | router/provider | `.dardcor-router/open-sse/providers/registry/grok-cli.js` | Registrasi provider `grok-cli` | P1 | BELUM | - |
| RTR-PROV-062 | router/provider | `.dardcor-router/open-sse/providers/registry/grok-web.js` | Registrasi provider `grok-web` | P1 | DITUNDA | AGENTS.md Bagian 7 (cookie/anti-bot) |
| RTR-PROV-063 | router/provider | `.dardcor-router/open-sse/providers/registry/groq.js` | Registrasi provider `groq` | P1 | BELUM | - |
| RTR-PROV-064 | router/provider | `.dardcor-router/open-sse/providers/registry/huggingface.js` | Registrasi provider `huggingface` | P1 | BELUM | - |
| RTR-PROV-065 | router/provider | `.dardcor-router/open-sse/providers/registry/hyperbolic.js` | Registrasi provider `hyperbolic` | P1 | BELUM | - |
| RTR-PROV-066 | router/provider | `.dardcor-router/open-sse/providers/registry/iflow.js` | Registrasi provider `iflow` | P1 | BELUM | - |
| RTR-PROV-067 | router/provider | `.dardcor-router/open-sse/providers/registry/inworld.js` | Registrasi provider `inworld` | P1 | BELUM | - |
| RTR-PROV-068 | router/provider | `.dardcor-router/open-sse/providers/registry/jina-ai.js` | Registrasi provider `jina-ai` | P1 | BELUM | - |
| RTR-PROV-069 | router/provider | `.dardcor-router/open-sse/providers/registry/jina-reader.js` | Registrasi provider `jina-reader` | P1 | BELUM | - |
| RTR-PROV-070 | router/provider | `.dardcor-router/open-sse/providers/registry/kilo-gateway.js` | Registrasi provider `kilo-gateway` | P1 | BELUM | - |
| RTR-PROV-071 | router/provider | `.dardcor-router/open-sse/providers/registry/kilocode.js` | Registrasi provider `kilocode` | P1 | BELUM | - |
| RTR-PROV-072 | router/provider | `.dardcor-router/open-sse/providers/registry/kimchi.js` | Registrasi provider `kimchi` | P1 | BELUM | - |
| RTR-PROV-073 | router/provider | `.dardcor-router/open-sse/providers/registry/kimi.js` | Registrasi provider `kimi` | P1 | BELUM | - |
| RTR-PROV-074 | router/provider | `.dardcor-router/open-sse/providers/registry/kiro.js` | Registrasi provider `kiro` | P1 | BELUM | - |
| RTR-PROV-075 | router/provider | `.dardcor-router/open-sse/providers/registry/linkup.js` | Registrasi provider `linkup` | P1 | BELUM | - |
| RTR-PROV-076 | router/provider | `.dardcor-router/open-sse/providers/registry/llm7.js` | Registrasi provider `llm7` | P1 | BELUM | - |
| RTR-PROV-077 | router/provider | `.dardcor-router/open-sse/providers/registry/local-device.js` | Registrasi provider `local-device` | P1 | BELUM | - |
| RTR-PROV-078 | router/provider | `.dardcor-router/open-sse/providers/registry/mimo-free.js` | Registrasi provider `mimo-free` | P1 | BELUM | - |
| RTR-PROV-079 | router/provider | `.dardcor-router/open-sse/providers/registry/minimax-cn.js` | Registrasi provider `minimax-cn` | P1 | BELUM | - |
| RTR-PROV-080 | router/provider | `.dardcor-router/open-sse/providers/registry/minimax-code-global.js` | Registrasi provider `minimax-code-global` | P1 | BELUM | - |
| RTR-PROV-081 | router/provider | `.dardcor-router/open-sse/providers/registry/minimax-code.js` | Registrasi provider `minimax-code` | P1 | BELUM | - |
| RTR-PROV-082 | router/provider | `.dardcor-router/open-sse/providers/registry/minimax.js` | Registrasi provider `minimax` | P1 | BELUM | - |
| RTR-PROV-083 | router/provider | `.dardcor-router/open-sse/providers/registry/mistral.js` | Registrasi provider `mistral` | P1 | BELUM | - |
| RTR-PROV-084 | router/provider | `.dardcor-router/open-sse/providers/registry/mmf.js` | Registrasi provider `mmf` | P1 | BELUM | - |
| RTR-PROV-085 | router/provider | `.dardcor-router/open-sse/providers/registry/morph.js` | Registrasi provider `morph` | P1 | BELUM | - |
| RTR-PROV-086 | router/provider | `.dardcor-router/open-sse/providers/registry/muse-web.js` | Registrasi provider `muse-web` | P1 | DITUNDA | AGENTS.md Bagian 7 (cookie/anti-bot) |
| RTR-PROV-087 | router/provider | `.dardcor-router/open-sse/providers/registry/muse.js` | Registrasi provider `muse` | P1 | BELUM | - |
| RTR-PROV-088 | router/provider | `.dardcor-router/open-sse/providers/registry/nace.js` | Registrasi provider `nace` | P1 | BELUM | - |
| RTR-PROV-089 | router/provider | `.dardcor-router/open-sse/providers/registry/nanobanana.js` | Registrasi provider `nanobanana` | P1 | BELUM | - |
| RTR-PROV-090 | router/provider | `.dardcor-router/open-sse/providers/registry/nebius.js` | Registrasi provider `nebius` | P1 | BELUM | - |
| RTR-PROV-091 | router/provider | `.dardcor-router/open-sse/providers/registry/nous.js` | Registrasi provider `nous` | P1 | BELUM | - |
| RTR-PROV-092 | router/provider | `.dardcor-router/open-sse/providers/registry/nvidia.js` | Registrasi provider `nvidia` | P1 | BELUM | - |
| RTR-PROV-093 | router/provider | `.dardcor-router/open-sse/providers/registry/ollama-local.js` | Registrasi provider `ollama-local` | P0 | BELUM | - |
| RTR-PROV-094 | router/provider | `.dardcor-router/open-sse/providers/registry/ollama-search.js` | Registrasi provider `ollama-search` | P1 | BELUM | - |
| RTR-PROV-095 | router/provider | `.dardcor-router/open-sse/providers/registry/ollama.js` | Registrasi provider `ollama` | P1 | BELUM | - |
| RTR-PROV-096 | router/provider | `.dardcor-router/open-sse/providers/registry/openai.js` | Registrasi provider `openai` | P0 | BELUM | - |
| RTR-PROV-097 | router/provider | `.dardcor-router/open-sse/providers/registry/opencode-go.js` | Registrasi provider `opencode-go` | P1 | BELUM | - |
| RTR-PROV-098 | router/provider | `.dardcor-router/open-sse/providers/registry/opencode-zen.js` | Registrasi provider `opencode-zen` | P1 | BELUM | - |
| RTR-PROV-099 | router/provider | `.dardcor-router/open-sse/providers/registry/opencode.js` | Registrasi provider `opencode` | P1 | BELUM | - |
| RTR-PROV-100 | router/provider | `.dardcor-router/open-sse/providers/registry/openrouter.js` | Registrasi provider `openrouter` | P0 | BELUM | - |
| RTR-PROV-101 | router/provider | `.dardcor-router/open-sse/providers/registry/perplexity-agent.js` | Registrasi provider `perplexity-agent` | P1 | BELUM | - |
| RTR-PROV-102 | router/provider | `.dardcor-router/open-sse/providers/registry/perplexity-web.js` | Registrasi provider `perplexity-web` | P1 | BELUM | - |
| RTR-PROV-103 | router/provider | `.dardcor-router/open-sse/providers/registry/perplexity.js` | Registrasi provider `perplexity` | P1 | BELUM | - |
| RTR-PROV-104 | router/provider | `.dardcor-router/open-sse/providers/registry/playht.js` | Registrasi provider `playht` | P1 | BELUM | - |
| RTR-PROV-105 | router/provider | `.dardcor-router/open-sse/providers/registry/poolside.js` | Registrasi provider `poolside` | P1 | BELUM | - |
| RTR-PROV-106 | router/provider | `.dardcor-router/open-sse/providers/registry/qoder-cn.js` | Registrasi provider `qoder-cn` | P1 | BELUM | - |
| RTR-PROV-107 | router/provider | `.dardcor-router/open-sse/providers/registry/qoder.js` | Registrasi provider `qoder` | P1 | BELUM | - |
| RTR-PROV-108 | router/provider | `.dardcor-router/open-sse/providers/registry/recraft.js` | Registrasi provider `recraft` | P1 | BELUM | - |
| RTR-PROV-109 | router/provider | `.dardcor-router/open-sse/providers/registry/runcrate.js` | Registrasi provider `runcrate` | P1 | BELUM | - |
| RTR-PROV-110 | router/provider | `.dardcor-router/open-sse/providers/registry/runwayml.js` | Registrasi provider `runwayml` | P1 | BELUM | - |
| RTR-PROV-111 | router/provider | `.dardcor-router/open-sse/providers/registry/sambanova.js` | Registrasi provider `sambanova` | P1 | BELUM | - |
| RTR-PROV-112 | router/provider | `.dardcor-router/open-sse/providers/registry/sdwebui.js` | Registrasi provider `sdwebui` | P1 | BELUM | - |
| RTR-PROV-113 | router/provider | `.dardcor-router/open-sse/providers/registry/searchapi.js` | Registrasi provider `searchapi` | P1 | BELUM | - |
| RTR-PROV-114 | router/provider | `.dardcor-router/open-sse/providers/registry/searxng.js` | Registrasi provider `searxng` | P1 | BELUM | - |
| RTR-PROV-115 | router/provider | `.dardcor-router/open-sse/providers/registry/selfhosted-embedding.js` | Registrasi provider `selfhosted-embedding` | P1 | BELUM | - |
| RTR-PROV-116 | router/provider | `.dardcor-router/open-sse/providers/registry/selfhosted-stt.js` | Registrasi provider `selfhosted-stt` | P1 | BELUM | - |
| RTR-PROV-117 | router/provider | `.dardcor-router/open-sse/providers/registry/selfhosted-tts.js` | Registrasi provider `selfhosted-tts` | P1 | BELUM | - |
| RTR-PROV-118 | router/provider | `.dardcor-router/open-sse/providers/registry/sensenova-intl.js` | Registrasi provider `sensenova-intl` | P1 | BELUM | - |
| RTR-PROV-119 | router/provider | `.dardcor-router/open-sse/providers/registry/sensenova.js` | Registrasi provider `sensenova` | P1 | BELUM | - |
| RTR-PROV-120 | router/provider | `.dardcor-router/open-sse/providers/registry/serper.js` | Registrasi provider `serper` | P1 | BELUM | - |
| RTR-PROV-121 | router/provider | `.dardcor-router/open-sse/providers/registry/siliconflow.js` | Registrasi provider `siliconflow` | P1 | BELUM | - |
| RTR-PROV-122 | router/provider | `.dardcor-router/open-sse/providers/registry/stability-ai.js` | Registrasi provider `stability-ai` | P1 | BELUM | - |
| RTR-PROV-123 | router/provider | `.dardcor-router/open-sse/providers/registry/synthetic.js` | Registrasi provider `synthetic` | P1 | BELUM | - |
| RTR-PROV-124 | router/provider | `.dardcor-router/open-sse/providers/registry/tavily.js` | Registrasi provider `tavily` | P1 | BELUM | - |
| RTR-PROV-125 | router/provider | `.dardcor-router/open-sse/providers/registry/tencent.js` | Registrasi provider `tencent` | P1 | BELUM | - |
| RTR-PROV-126 | router/provider | `.dardcor-router/open-sse/providers/registry/tinyfish.js` | Registrasi provider `tinyfish` | P1 | BELUM | - |
| RTR-PROV-127 | router/provider | `.dardcor-router/open-sse/providers/registry/together.js` | Registrasi provider `together` | P1 | BELUM | - |
| RTR-PROV-128 | router/provider | `.dardcor-router/open-sse/providers/registry/tokenharbor.js` | Registrasi provider `tokenharbor` | P1 | BELUM | - |
| RTR-PROV-129 | router/provider | `.dardcor-router/open-sse/providers/registry/tokenrouter.js` | Registrasi provider `tokenrouter` | P1 | BELUM | - |
| RTR-PROV-130 | router/provider | `.dardcor-router/open-sse/providers/registry/topaz.js` | Registrasi provider `topaz` | P1 | BELUM | - |
| RTR-PROV-131 | router/provider | `.dardcor-router/open-sse/providers/registry/tortoise.js` | Registrasi provider `tortoise` | P1 | BELUM | - |
| RTR-PROV-132 | router/provider | `.dardcor-router/open-sse/providers/registry/trae.js` | Registrasi provider `trae` | P1 | BELUM | - |
| RTR-PROV-133 | router/provider | `.dardcor-router/open-sse/providers/registry/uc-web.js` | Registrasi provider `uc-web` | P1 | BELUM | - |
| RTR-PROV-134 | router/provider | `.dardcor-router/open-sse/providers/registry/v1m.js` | Registrasi provider `v1m` | P1 | BELUM | - |
| RTR-PROV-135 | router/provider | `.dardcor-router/open-sse/providers/registry/venice.js` | Registrasi provider `venice` | P1 | BELUM | - |
| RTR-PROV-136 | router/provider | `.dardcor-router/open-sse/providers/registry/veoaifree-web.js` | Registrasi provider `veoaifree-web` | P1 | BELUM | - |
| RTR-PROV-137 | router/provider | `.dardcor-router/open-sse/providers/registry/vercel-ai-gateway.js` | Registrasi provider `vercel-ai-gateway` | P1 | BELUM | - |
| RTR-PROV-138 | router/provider | `.dardcor-router/open-sse/providers/registry/vertex-partner.js` | Registrasi provider `vertex-partner` | P1 | BELUM | - |
| RTR-PROV-139 | router/provider | `.dardcor-router/open-sse/providers/registry/vertex.js` | Registrasi provider `vertex` | P1 | BELUM | - |
| RTR-PROV-140 | router/provider | `.dardcor-router/open-sse/providers/registry/volcengine-ark.js` | Registrasi provider `volcengine-ark` | P1 | BELUM | - |
| RTR-PROV-141 | router/provider | `.dardcor-router/open-sse/providers/registry/voyage-ai.js` | Registrasi provider `voyage-ai` | P1 | BELUM | - |
| RTR-PROV-142 | router/provider | `.dardcor-router/open-sse/providers/registry/windsurf.js` | Registrasi provider `windsurf` | P1 | BELUM | - |
| RTR-PROV-143 | router/provider | `.dardcor-router/open-sse/providers/registry/xai.js` | Registrasi provider `xai` | P1 | BELUM | - |
| RTR-PROV-144 | router/provider | `.dardcor-router/open-sse/providers/registry/xiaomi-mimo.js` | Registrasi provider `xiaomi-mimo` | P1 | BELUM | - |
| RTR-PROV-145 | router/provider | `.dardcor-router/open-sse/providers/registry/xiaomi-tokenplan.js` | Registrasi provider `xiaomi-tokenplan` | P1 | BELUM | - |
| RTR-PROV-146 | router/provider | `.dardcor-router/open-sse/providers/registry/xquik.js` | Registrasi provider `xquik` | P1 | BELUM | - |
| RTR-PROV-147 | router/provider | `.dardcor-router/open-sse/providers/registry/youcom.js` | Registrasi provider `youcom` | P1 | BELUM | - |
| RTR-PROV-148 | router/provider | `.dardcor-router/open-sse/providers/registry/zed.js` | Registrasi provider `zed` | P1 | BELUM | - |
| RTR-TR-001 | router/translator | `.dardcor-router/open-sse/translator/concerns/chunk.js` | Penerjemah request/SSE `chunk.js` | P0 | BELUM | - |
| RTR-TR-002 | router/translator | `.dardcor-router/open-sse/translator/concerns/claudeMessage.js` | Penerjemah request/SSE `claudeMessage.js` | P0 | BELUM | - |
| RTR-TR-003 | router/translator | `.dardcor-router/open-sse/translator/concerns/finishReason.js` | Penerjemah request/SSE `finishReason.js` | P0 | BELUM | - |
| RTR-TR-004 | router/translator | `.dardcor-router/open-sse/translator/concerns/image.js` | Penerjemah request/SSE `image.js` | P0 | BELUM | - |
| RTR-TR-005 | router/translator | `.dardcor-router/open-sse/translator/concerns/json.js` | Penerjemah request/SSE `json.js` | P0 | BELUM | - |
| RTR-TR-006 | router/translator | `.dardcor-router/open-sse/translator/concerns/kiroConversation.js` | Penerjemah request/SSE `kiroConversation.js` | P0 | BELUM | - |
| RTR-TR-007 | router/translator | `.dardcor-router/open-sse/translator/concerns/message.js` | Penerjemah request/SSE `message.js` | P0 | BELUM | - |
| RTR-TR-008 | router/translator | `.dardcor-router/open-sse/translator/concerns/modality.js` | Penerjemah request/SSE `modality.js` | P0 | BELUM | - |
| RTR-TR-009 | router/translator | `.dardcor-router/open-sse/translator/concerns/paramSupport.js` | Penerjemah request/SSE `paramSupport.js` | P0 | BELUM | - |
| RTR-TR-010 | router/translator | `.dardcor-router/open-sse/translator/concerns/prefetch.js` | Penerjemah request/SSE `prefetch.js` | P0 | BELUM | - |
| RTR-TR-011 | router/translator | `.dardcor-router/open-sse/translator/concerns/reasoning.js` | Penerjemah request/SSE `reasoning.js` | P0 | BELUM | - |
| RTR-TR-012 | router/translator | `.dardcor-router/open-sse/translator/concerns/thinking.js` | Penerjemah request/SSE `thinking.js` | P0 | BELUM | - |
| RTR-TR-013 | router/translator | `.dardcor-router/open-sse/translator/concerns/thinkingUnified.js` | Penerjemah request/SSE `thinkingUnified.js` | P0 | BELUM | - |
| RTR-TR-014 | router/translator | `.dardcor-router/open-sse/translator/concerns/toolCall.js` | Penerjemah request/SSE `toolCall.js` | P0 | BELUM | - |
| RTR-TR-015 | router/translator | `.dardcor-router/open-sse/translator/concerns/usage.js` | Penerjemah request/SSE `usage.js` | P0 | BELUM | - |
| RTR-TR-016 | router/translator | `.dardcor-router/open-sse/translator/deepseekWebToolBinding.js` | Penerjemah request/SSE `deepseekWebToolBinding.js` | P0 | BELUM | - |
| RTR-TR-017 | router/translator | `.dardcor-router/open-sse/translator/deepseekWebTools.js` | Penerjemah request/SSE `deepseekWebTools.js` | P0 | BELUM | - |
| RTR-TR-018 | router/translator | `.dardcor-router/open-sse/translator/formats.js` | Penerjemah request/SSE `formats.js` | P0 | BELUM | - |
| RTR-TR-019 | router/translator | `.dardcor-router/open-sse/translator/formats/claude.js` | Penerjemah request/SSE `claude.js` | P0 | BELUM | - |
| RTR-TR-020 | router/translator | `.dardcor-router/open-sse/translator/formats/gemini.js` | Penerjemah request/SSE `gemini.js` | P0 | BELUM | - |
| RTR-TR-021 | router/translator | `.dardcor-router/open-sse/translator/formats/maxTokens.js` | Penerjemah request/SSE `maxTokens.js` | P0 | BELUM | - |
| RTR-TR-022 | router/translator | `.dardcor-router/open-sse/translator/formats/openai.js` | Penerjemah request/SSE `openai.js` | P0 | BELUM | - |
| RTR-TR-023 | router/translator | `.dardcor-router/open-sse/translator/formats/responsesApi.js` | Penerjemah request/SSE `responsesApi.js` | P0 | BELUM | - |
| RTR-TR-024 | router/translator | `.dardcor-router/open-sse/translator/index.js` | Penerjemah request/SSE `index.js` | P0 | BELUM | - |
| RTR-TR-025 | router/translator | `.dardcor-router/open-sse/translator/request/antigravity-to-openai.js` | Penerjemah request/SSE `antigravity-to-openai.js` | P0 | BELUM | - |
| RTR-TR-026 | router/translator | `.dardcor-router/open-sse/translator/request/claude-to-kiro.js` | Penerjemah request/SSE `claude-to-kiro.js` | P0 | BELUM | - |
| RTR-TR-027 | router/translator | `.dardcor-router/open-sse/translator/request/claude-to-openai.js` | Penerjemah request/SSE `claude-to-openai.js` | P0 | BELUM | - |
| RTR-TR-028 | router/translator | `.dardcor-router/open-sse/translator/request/gemini-to-openai.js` | Penerjemah request/SSE `gemini-to-openai.js` | P0 | BELUM | - |
| RTR-TR-029 | router/translator | `.dardcor-router/open-sse/translator/request/openai-responses.js` | Penerjemah request/SSE `openai-responses.js` | P0 | BELUM | - |
| RTR-TR-030 | router/translator | `.dardcor-router/open-sse/translator/request/openai-to-claude.js` | Penerjemah request/SSE `openai-to-claude.js` | P0 | BELUM | - |
| RTR-TR-031 | router/translator | `.dardcor-router/open-sse/translator/request/openai-to-commandcode.js` | Penerjemah request/SSE `openai-to-commandcode.js` | P0 | BELUM | - |
| RTR-TR-032 | router/translator | `.dardcor-router/open-sse/translator/request/openai-to-cursor.js` | Penerjemah request/SSE `openai-to-cursor.js` | P0 | BELUM | - |
| RTR-TR-033 | router/translator | `.dardcor-router/open-sse/translator/request/openai-to-gemini.js` | Penerjemah request/SSE `openai-to-gemini.js` | P0 | BELUM | - |
| RTR-TR-034 | router/translator | `.dardcor-router/open-sse/translator/request/openai-to-kiro.js` | Penerjemah request/SSE `openai-to-kiro.js` | P0 | BELUM | - |
| RTR-TR-035 | router/translator | `.dardcor-router/open-sse/translator/request/openai-to-ollama.js` | Penerjemah request/SSE `openai-to-ollama.js` | P0 | BELUM | - |
| RTR-TR-036 | router/translator | `.dardcor-router/open-sse/translator/request/openai-to-vertex.js` | Penerjemah request/SSE `openai-to-vertex.js` | P0 | BELUM | - |
| RTR-TR-037 | router/translator | `.dardcor-router/open-sse/translator/response/claude-to-openai.js` | Penerjemah request/SSE `claude-to-openai.js` | P0 | BELUM | - |
| RTR-TR-038 | router/translator | `.dardcor-router/open-sse/translator/response/commandcode-to-openai.js` | Penerjemah request/SSE `commandcode-to-openai.js` | P0 | BELUM | - |
| RTR-TR-039 | router/translator | `.dardcor-router/open-sse/translator/response/cursor-to-openai.js` | Penerjemah request/SSE `cursor-to-openai.js` | P0 | BELUM | - |
| RTR-TR-040 | router/translator | `.dardcor-router/open-sse/translator/response/gemini-to-openai.js` | Penerjemah request/SSE `gemini-to-openai.js` | P0 | BELUM | - |
| RTR-TR-041 | router/translator | `.dardcor-router/open-sse/translator/response/kiro-to-claude.js` | Penerjemah request/SSE `kiro-to-claude.js` | P0 | BELUM | - |
| RTR-TR-042 | router/translator | `.dardcor-router/open-sse/translator/response/kiro-to-openai.js` | Penerjemah request/SSE `kiro-to-openai.js` | P0 | BELUM | - |
| RTR-TR-043 | router/translator | `.dardcor-router/open-sse/translator/response/ollama-to-openai.js` | Penerjemah request/SSE `ollama-to-openai.js` | P0 | BELUM | - |
| RTR-TR-044 | router/translator | `.dardcor-router/open-sse/translator/response/openai-responses.js` | Penerjemah request/SSE `openai-responses.js` | P0 | BELUM | - |
| RTR-TR-045 | router/translator | `.dardcor-router/open-sse/translator/response/openai-to-antigravity.js` | Penerjemah request/SSE `openai-to-antigravity.js` | P0 | BELUM | - |
| RTR-TR-046 | router/translator | `.dardcor-router/open-sse/translator/response/openai-to-claude.js` | Penerjemah request/SSE `openai-to-claude.js` | P0 | BELUM | - |
| RTR-TR-047 | router/translator | `.dardcor-router/open-sse/translator/schema/blocks.js` | Penerjemah request/SSE `blocks.js` | P0 | BELUM | - |
| RTR-TR-048 | router/translator | `.dardcor-router/open-sse/translator/schema/defaults.js` | Penerjemah request/SSE `defaults.js` | P0 | BELUM | - |
| RTR-TR-049 | router/translator | `.dardcor-router/open-sse/translator/schema/finishReasons.js` | Penerjemah request/SSE `finishReasons.js` | P0 | BELUM | - |
| RTR-TR-050 | router/translator | `.dardcor-router/open-sse/translator/schema/index.js` | Penerjemah request/SSE `index.js` | P0 | BELUM | - |
| RTR-TR-051 | router/translator | `.dardcor-router/open-sse/translator/schema/roles.js` | Penerjemah request/SSE `roles.js` | P0 | BELUM | - |
| RTR-TR-052 | router/translator | `.dardcor-router/open-sse/translator/schema/streamEvents.js` | Penerjemah request/SSE `streamEvents.js` | P0 | BELUM | - |
| RTR-TR-053 | router/translator | `.dardcor-router/open-sse/translator/webTools.js` | Penerjemah request/SSE `webTools.js` | P0 | BELUM | - |
