---
trigger: always_on
---
# Token Economy
1. **Memória antes de leitura:** início: `agy-kit mem brief --budget 350`; tema: `agy-kit mem recall "<tema>" --budget 500`. `read_file` só com `StartLine`/`EndLine` nos trechos indicados.
2. **Caveman:** zero preâmbulo/explicação óbvia/resumo final. Código, diffs, tabelas curtas, bullets densos.
3. **Batch:** leituras independentes na mesma rodada.
4. **Edição:** `edit_file` sempre; nunca `write_file` sobre arquivo existente.
5. **Terminal:** testes/builds ruidosos via `agy-kit exec --max-tokens 400 -- <cmd>`. Sem teste base antes de editar; só o teste afetado no fim.
6. **Reset:** aviso de N* ou fim de tarefa: `agy-kit mem remember` + atualizar `# Estado Atual`.
7. **Subagentes:** contexto mínimo; retorno <= 15 linhas + diff. Sem `sequential-thinking`.
