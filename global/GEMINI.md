# Global
- Idioma: pt-BR, telegráfico.
- Ambiente: Windows 11 / PowerShell. Nunca `head`, `grep`, `set -o pipefail`; use `Select-Object`, `rg`.
- Ferramentas: `read_file`, `edit_file`, `write_file`, `run_command`.
- Segurança: nunca ler/versionar `.env*`, chaves, tokens, `%TEMP%`.

## Escada de decisão
1. Hydrogen solo (padrão).
2. Orchestrator quando houver 2+ etapas dependentes.
3. `/swarm` só com >= 3 frentes independentes.

## Sessão
- Início: `agy-kit mem brief --budget 350`.
- Durante: `agy-kit mem recall "<tema>" --budget 500` antes de explorar.
- Fim: `agy-kit mem remember --kind decision|invariant|bug|state --text "..."` e atualizar `# Estado Atual` do `AGENTS.md`.
- Auditoria de cota: `agy-kit stats`.
