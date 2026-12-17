# S07: Aviso de conflito antes do merge

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 1 | Sonnet | nenhuma |

Branch: `etapa/aviso-conflito-remoto`. Regras e definição de pronto em [README](README.md).

## Objetivo

Antes de um merge ou ao arrastar uma branch sobre outra, avisar se vai dar conflito, sem tocar na árvore de trabalho.

## Estado atual

- Merge em `crates/arauto-git/src/ops.rs:292` e `:303`; arrastar em `ui/src/app/core/repo/branch-drag.ts`.

## Escopo

- `ops::merge_preview(repo, ours, theirs) -> MergePreview { clean: bool, conflicts: Vec<String> }` via `git merge-tree --write-tree --name-only --no-messages` (git 2.38+; abaixo disso devolve `unknown`).
- Diálogo de merge mostra "Sem conflitos" ou a lista de arquivos que vão conflitar.
- Na sidebar, branches locais com upstream mostram ícone de aviso se o merge com a remota conflita (calculado após fetch, em segundo plano).

**Fora do escopo:**

- Resolver conflitos (já existe).

## Contrato

Comando `merge_preview(repo, ours, theirs)`; `MergePreview` com binding.

## Critérios de aceite

- Fixture com conflito: preview lista o arquivo; nada muda em `git status`.
- Merge limpo: `clean = true`.
- git < 2.38: resposta `unknown` e o diálogo não mostra aviso.

## Testes que vêm primeiro

- Testes de integração em `ops/tests.rs` com os fixtures de conflito (SHA-1 e SHA-256), incluindo verificação de que o índice e a árvore não mudaram.

## Arquivos

- crates/arauto-git/src/ops.rs (+ tests)
- src-tauri/src/commands.rs
- ui/src/app/core/repo/branch-drag.ts
- ui/src/app/features/sidebar/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
