# S12: Remover arquivo do histórico

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 1 | Sonnet, esforço alto | nenhuma |

Branch: `etapa/remover-do-historico`. Regras e definição de pronto em [README](README.md).

## Objetivo

Reescrever o histórico sem um arquivo (ex.: `.env` commitado), com as restrições do plano (seção F4, item 9).

## Estado atual

- Nada implementado. Desfazer em `crates/arauto-git/src/undo.rs` grava refs antes de operações.

## Escopo

- Todos os passos do plano: segredo primeiro, prévia, pré-condições, confirmação digitada, backup em `refs/arauto/backup/<data>`, limpeza separada, push nunca automático (`--force-with-lease`, uma branch por vez), atalho `git rm --cached` + `.gitignore` quando não foi enviado.
- Implementação: `git fast-export --all --signed-tags=strip --reencode=no` → filtro Rust que remove o caminho dos `M`/`D` e blobs órfãos → `git fast-import --force`; sem depender de `git filter-repo`.
- Assistente na interface com os passos acima.

**Fora do escopo:**

- Reescrever conteúdo dentro de arquivos (substituir texto).

## Contrato

Comandos `history_purge_preview(repo, path)`, `history_purge(repo, path, confirm)`, `history_purge_undo(repo, backup)`, `history_purge_cleanup(repo, backup)`.

## Critérios de aceite

- Prévia conta commits e branches afetadas e marca as já enviadas.
- Depois da reescrita, `git log --all -- <caminho>` não acha nada e `refs/arauto/backup/...` restaura tudo.
- Árvore suja ou rebase em andamento bloqueiam com motivo.
- Tags anotadas e merges continuam presentes; renomeações do arquivo também somem.
- Push só por ação explícita, com `--force-with-lease`.

## Testes que vêm primeiro

- Filtro do fast-export: testes unitários com streams pequenos (commit, merge, tag anotada, renomeação, caminho com espaço e com aspas).
- Integração ponta a ponta nos fixtures de merges e octopus, SHA-1 e SHA-256: arquivo some de todos os commits; backup restaura os SHAs originais.
- Pré-condições: cada uma bloqueia com o código de erro certo.

## Arquivos

- crates/arauto-git/src/ (novo purge.rs + tests)
- src-tauri/src/commands.rs
- ui/src/app/features/ (novo purge/)

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
