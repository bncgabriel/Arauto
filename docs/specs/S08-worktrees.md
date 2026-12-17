# S08: Worktrees

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 1 | Sonnet | nenhuma |

Branch: `etapa/worktrees`. Regras e definição de pronto em [README](README.md).

## Objetivo

Listar, criar, abrir e remover worktrees num painel próprio.

## Estado atual

- Nenhum suporte a worktree; só neutralização de config do escopo worktree em `crates/arauto-git/src/cli.rs:572`.

## Escopo

- `git worktree list --porcelain -z` parseado em `Worktree { path, head, branch, locked, prunable }`.
- Seção "Worktrees" na sidebar: abrir em nova aba, criar (branch nova ou existente, pasta escolhida), remover (com confirmação; `--force` só se a pessoa marcar), "Limpar órfãs" (`prune`).
- Branch em uso em outra worktree aparece marcada e não deixa `git switch` para ela.

**Fora do escopo:**

- Agentes em worktrees (S33).

## Contrato

Comandos `worktrees(repo)`, `worktree_add(repo, path, branch, new_branch)`, `worktree_remove(repo, path, force)`, `worktree_prune(repo)`.

## Critérios de aceite

- Criar worktree a partir de branch nova aparece na lista e abre em aba.
- Remover worktree com alterações sem `force` falha com mensagem clara.
- Tentar trocar para branch em uso em outra worktree mostra o caminho dela.

## Testes que vêm primeiro

- Parser de `--porcelain -z` com casos: detached, locked com motivo, prunable, bare.
- Integração: add, list, remove, prune contra fixture linear.

## Arquivos

- crates/arauto-git/src/ (novo worktree.rs)
- src-tauri/src/commands.rs
- ui/src/app/features/sidebar/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
