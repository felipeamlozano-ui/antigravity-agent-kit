# antigravity-agent-kit

Kit mestre de economia de tokens, perfis estritos e binário nativo Rust (`agy-kit.exe`) para Antigravity no Windows 11.

## 5 Motores (`agy-kit.exe`)
| Motor | Função |
|---|---|
| `guard` | Hook `PreToolUse` (<3 ms): bloqueia segredos, arquivos >200 linhas sem faixa e re-leituras (cache BLAKE3). |
| `mem` | SQLite FTS5 + indexador incremental (`index`, `remember`, `recall`, `brief`, `list`, `forget`). |
| `exec` | Comprime stdout/stderr preservando exit code; log integral em `.agents/last-cmd.log`. |
| `profile` / `stats` | Troca `.agents/mcp_config.json` e audita $Q_{\text{solo}}(N)$ e $N^*$. |
| `watch` / `hud` | Daemon Win32 + painel web `127.0.0.1:7432` (`--app`), alerta em $N^*-1$ e fecha com a IDE. |

## Modelo Matemático
$$Q_{\text{solo}}(N) = C_{\text{sys}}[1 + (1-\alpha)(N-1)] + \frac{N(N-1)}{2}(1-\alpha)(\bar{O}+\bar{R}) + N(\bar{R} + 4\bar{O})$$
$$N^* = \text{clamp}\left(\text{round}\left(\sqrt{\frac{2\alpha C_{\text{sys}} + 2 P_{\text{resume}}}{(1-\alpha)(\bar{O}+\bar{R})}}\right),\ 5,\ 22\right)$$

## Instalação (máquina nova)
```powershell
git clone https://github.com/felipeamlozano-ui/antigravity-agent-kit.git
cd antigravity-agent-kit
.\install.ps1 -Global -BuildRust -InstallWatch
.\install.ps1 -Profile fullstack-mobile-web -Target C:\caminho\do\projeto
```

## Perfis
| Perfil | Stacks | MCPs |
|---|---|---|
| `fullstack-mobile-web` | Flutter, Django, Supabase, Web | `serena`, `context7` |
| `gamedev-systems` | Python/Pygame, C, Rust | `serena` |
| `multiagent-orchestrator` | Obsidian, Graphify, Serena, CLI | `graphify`, `serena` |
| `minimal-study` | Java, estudos, utilitários | `{}` |
