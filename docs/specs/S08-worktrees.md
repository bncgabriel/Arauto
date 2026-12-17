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

Comandos `worktrees(repo)`, `worktree_add(repo, path, branch, new_branch)` (o `~` do caminho é expandido no backend com `user_path`), `worktree_remove(repo, path, force)`, `worktree_prune(repo)`.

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

### Estado atual conferido

- Nada de worktree no código: só a neutralização do escopo `config.worktree` em `crates/arauto-git/src/cli.rs:572` (teste `reads_do_not_run_worktree_scoped_filters`). `git worktree` não aparece em `ops.rs`, `refs.rs` nem em `commands.rs`.
- Leituras usam `GitCli::run` com `RunOpts { read_only: true }` (`refs.rs:list_refs`); escritas passam por `write(...)` em `src-tauri/src/commands.rs:542`, que enfileira o job, grava o par antes/depois para o desfazer e emite `repo://changed`.
- `ops::checkout` (`ops.rs:231`) é só `git switch <branch>`; a recusa do git para branch em uso em outra worktree existe, mas a mensagem é a do git, em inglês.
- A interface abre repositório com `RepoStore.open(path)` (`repo.store.ts:177`), que cria a aba. Uma worktree é um repositório comum nesse ponto: "abrir em nova aba" é `store.open(path)`.
- `MIN_GIT_VERSION` é 2.34 (`version.rs`), mas `worktree list -z` só existe a partir da 2.36.

### Decisões

- **Módulo novo** `crates/arauto-git/src/worktree.rs`, testes em `worktree_tests.rs` (mesmo padrão de `undo.rs`/`undo_tests.rs`).
- **Tipo** (`#[ts(export)]`):
  `Worktree { path, head?, branch?, bare, main, current, locked, lock_reason?, prunable, prune_reason? }`.
  `branch` é o nome curto (sem `refs/heads/`); `None` = detached ou bare. `main` = primeira entrada da lista. `current` = é a pasta do repositório aberto (comparada por `canonicalize`). Além dos campos pedidos na spec, `bare`, `main`, `current` e os motivos são necessários para a interface (não deixar remover a principal nem a aberta, mostrar o motivo do travamento).
- **Parser puro** `parse_porcelain(&[u8]) -> Vec<Worktree>`: campos separados por NUL (`-z`) ou por `\n` (sem `-z`); campo vazio fecha o registro. A mesma função serve aos dois formatos. Com git < 2.36 o código roda sem `-z` (caminho com quebra de linha ou aspas não é suportado nesse caso; limitação documentada).
- **Leitura** `list_worktrees(git, repo)`: `git worktree list --porcelain [-z]`, marca `current`.
- **Escrita** (todas por `git`, nunca editando `.git/worktrees`):
  - `add(git, repo, path, branch, new_branch)`: `new_branch` → `git worktree add -b <branch> <path>` (parte do HEAD); senão `git worktree add <path> <branch>`. Caminho precisa ser absoluto (a interface expande `~`); `branch` passa por `ops::arg`. Erros conhecidos viram mensagem clara em português (pasta já existe, branch já em uso em outra worktree com o caminho).
  - `remove(git, repo, path, force)`: confere que o caminho é uma worktree do repositório; recusa a principal e a que está aberta; `--force` só quando `force`. Sem `force`, alterações não commitadas dão mensagem clara com a ação "marque Forçar"; travada, mensagem com o motivo.
  - `prune(git, repo)`: `git worktree prune`.
  - `branch_in_use(&[Worktree], branch) -> Option<&Worktree>` (ignora a atual) e `ensure_branch_free(git, repo, branch)`: guarda do `git switch`, erro em português com o caminho da outra worktree. `ops::checkout` (`ops.rs:231`) chama a guarda antes do `git switch`, então vale para todo chamador; `commands.rs` não muda nessa linha. (`merge_into` e o arrastar de branch trocam por `git switch` direto e continuam com a mensagem do git.)
  - Mensagens em português vêm de **pré-checagens** contra `list_worktrees` e `git status --porcelain` na worktree, não de texto do stderr (que muda entre versões do git). `add` recusa branch em uso em *qualquer* worktree (inclusive a atual), branch inexistente (modo existente), branch que já existe (modo nova) e pasta existente não vazia. `remove` recusa worktree travada (com o motivo) mesmo com `force`, pois o git exige `-f -f` e o app não força a trava.
- **Comandos IPC** (acréscimos em `commands.rs`): `worktrees(repo) -> Vec<Worktree>`, `worktree_add(repo, path, branch, new_branch)` (o `~` do caminho é expandido no backend com `user_path`), `worktree_remove(repo, path, force)`, `worktree_prune(repo)`. `checkout` passa a chamar `worktree::switch_branch`. As escritas de worktree **não entram no histórico de desfazer e o zeram** ao terminar: desfazer "Criar worktree" (ou uma operação anterior, como "Criar branch") poderia apagar uma branch que a worktree ainda tem em uso. Por isso usam um `write_plain` (mesma fila e mesmo evento).
- **Interface**: lógica pura em `ui/src/app/features/sidebar/worktrees.ts` (+ `.spec.ts`): `worktreeLabel`, `branchInUse(worktrees, branch)`, `inUseMessage`, `defaultWorktreePath(repoPath, branch)` (pasta irmã `<repo>-<branch com / trocado por ->`). Seção "Worktrees" na sidebar, com a lista, menu `⋯` (Abrir em nova aba; Remover… só para as ligadas, não abertas e não órfãs, que a limpeza cobre), botão "+ Nova worktree" (dois passos: diálogo com a branch e as caixas, depois a pasta sugerida e editável; caixas "Criar branch nova" e "Abrir em nova aba", as duas marcadas por padrão; criada, a worktree abre em aba com `store.open(path)`) e "Limpar órfãs" (só aparece se houver `prunable`). Na lista de branches locais, a que está em outra worktree ganha o selo "em <pasta>"; `switchTo` não chama o backend e mostra o caminho. A lista é recarregada ao mudar `status`/`graphVersion` e depois de cada ação. Ao remover uma worktree aberta em aba, a aba é fechada.

### Casos de borda

- `bare` sem `HEAD` nem `branch`; detached (`detached` no lugar de `branch`); `locked` com e sem motivo; `prunable` com motivo; caminho com espaço (e, com `-z`, com quebra de linha).
- Remover a worktree principal ou a aberta: erro antes de chamar o git.
- Criar em pasta existente e não vazia; criar `-b` com nome que já existe; criar de branch em uso em outra worktree.
- `prune` sem órfãs não falha.
- Repositório aberto é ele próprio uma worktree ligada: `current` marca a entrada dele e a principal aparece como outra.

### Lista final de testes

Rust (`worktree_tests.rs`):
- parser: principal com branch; detached; bare; locked sem e com motivo; prunable com motivo; caminho com espaço e quebra de linha (`-z`); saída sem `-z`; saída vazia; vários registros.
- `branch_in_use` ignora a worktree atual e acha a outra.
- integração (cópia da fixture `linear` em diretório temporário; worktrees só dentro dele): add com branch nova → aparece na lista com branch e `current` falso; add de branch existente; add de branch em uso falha com o caminho; list marca `main`/`current` (inclusive abrindo a worktree criada); remove limpa; remove com arquivo novo sem `force` falha com mensagem clara e com `force` passa; remove da principal e da aberta recusados; prune remove órfã (pasta apagada por fora); `ops::checkout` para branch em uso em outra worktree falha mostrando o caminho e funciona para branch livre.
- caminho relativo e branch começando com `-` recusados em `add`; `add` recusa a branch da worktree atual; `add` confere existência da branch; remove de travada falha com e sem `force`.

Interface (vitest): `branchInUse`, `inUseMessage`, `defaultWorktreePath`, `worktreeLabel`.
