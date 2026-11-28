---
name: token-economy
description: Referência completa dos comandos agy-kit (mem, exec, guard, profile, stats) para economia de tokens. Use sob demanda.
---
# agy-kit

| Comando | Uso |
|---|---|
| `agy-kit mem index [--root .]` | Indexa símbolos (incremental, blake3) em `.agents/memory.db`. |
| `agy-kit mem remember --kind <decision\|invariant\|bug\|fact\|state> --tags "a,b" --text "..." [--files "f1,f2"] [--weight 1.0]` | Grava memória. |
| `agy-kit mem recall "<q>" [--budget 500]` | Busca BM25 híbrida; seleção gulosa por densidade até o orçamento. |
| `agy-kit mem brief [--budget 400]` | Briefing de início de sessão. |
| `agy-kit mem list [--limit 20]` / `forget <id>` | Gerencia memórias. |
| `agy-kit exec [--max-tokens 400] -- <cmd>` | Executa, preserva exit code, comprime saída; log integral em `.agents/last-cmd.log`. |
| `agy-kit profile switch <perfil> [--target .]` | Troca `.agents/mcp_config.json` (com backup). |
| `agy-kit stats [--csys 15000] [--alpha 0.80]` | Tokens economizados, Q_solo(N), N*. |
| `agy-kit guard` | Hook PreToolUse (stdin/stdout JSON). Falha segura = allow. |

## Fluxo
1. `mem brief` no início. 2. `mem recall` antes de ler. 3. `read_file` com faixa. 4. `exec` para builds. 5. `mem remember` no fim.

## Modelo
N* = sqrt((2·α·Csys + 2·Presume) / ((1−α)·(O+R))). Se turnos >= N*, resetar contexto.
