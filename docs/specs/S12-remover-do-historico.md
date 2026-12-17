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

### Estado atual conferido

- Nada de purge no código. `crates/arauto-git/src/lib.rs:5-14` lista os módulos; entram `purge` e `purge_filter`.
- `GitCli` (`cli.rs:40`) só tem `read`/`write`/`run`/`run_job`, todos com `wait_with_output`. A reescrita encadeia dois processos (`fast-export | filtro | fast-import`) em fluxo, então `purge.rs` monta os próprios processos a partir de `GitCli::program_path()` (`cli.rs:91`), com o mesmo ambiente fixo de `base_command` (`cli.rs:325`).
- Pré-condições reaproveitam `refs::git_dir`/`refs::pending_op` (`refs.rs:157,172`) e `status::status` (`status.rs:195`: `files[].staged/unstaged/conflicted`, `branch` ausente = HEAD destacado).
- Fila: `commands.rs:538` (`write`) serializa escritas por repositório; um push enfileirado antes roda antes da reescrita e um depois só começa depois. Não há API para espiar a fila, então "nenhum push na fila" é garantido por a reescrita rodar como job de escrita e conferir tudo **dentro** do job.
- `undo.rs` guarda só refs em memória; a reescrita não entra nessa pilha (as refs mudam por fora do `snapshot`), então o histórico de desfazer do repositório é limpo depois dela.
- `ErrorCode` (`arauto-core/src/error.rs:6`) não tem código para "bloqueado por pré-condição". Entra `Blocked` (acréscimo de uma variante).
- `ops::push` (`ops.rs:786`) envia a branch atual; a reescrita precisa enviar **uma branch qualquer** com lease explícito, então há `purge::push_branch`.
- Verificado a mão com git 2.53: `fast-export --no-data --show-original-ids --use-done-feature --branches --tags` emite só `commit/mark/original-oid/from/merge/M/D/tag/reset`, com caminhos entre aspas em C quando têm aspas, `\` ou não-ASCII (`"caf\303\251"`); `fast-import --force --done` recria SHAs idênticos quando nada é filtrado (SHA-1 e SHA-256), então só o que muda de fato muda.

### Decisões de projeto

1. **`--no-data`.** Os blobs não passam pelo pipe: as linhas `M` citam o SHA do blob original e o `fast-import` (mesmo repositório) o reaproveita. O filtro nunca vê conteúdo; "blobs órfãos" nem são recriados e os objetos antigos só saem na limpeza. Estável com SHA-1 e SHA-256.
2. **Refs reescritas: só `refs/heads` e `refs/tags`** (`--branches --tags`). `refs/remotes` fica intacto de propósito: é o valor esperado do `--force-with-lease` e a prova de "já enviado". Stashes não são reescritos (aviso na prévia).
3. **Commits que ficam vazios são mantidos** (mensagem e autoria intactas). Podar exigiria reescrever `from`/`merge` e as pontas de branch; fica como pendência documentada.
4. **Renomeações:** o conjunto de caminhos removidos é o fecho de renomeações exatas (`git log -M90% --diff-filter=R`), em ambos os sentidos, e a prévia lista todos os nomes. O texto digitado para confirmar é o caminho pedido.
5. **Assinaturas:** commits assinados são recriados sem a assinatura (`--signed-commits=strip` com git >= 2.41; antes disso o git já a descarta), o que muda o SHA deles e dos descendentes. A detecção é por `git log --format=raw` (cabeçalho `gpgsig`), e esses commits entram na contagem de "mudam". Tags assinadas perdem a assinatura (`--signed-tags=strip`).
6. **HEAD destacado e clone raso bloqueiam** (`fast-export --branches` não alcança o HEAD solto; clone raso reescreve um recorte).
7. **Backup:** `refs/arauto/backup/<id>/heads|tags/...` guarda as refs originais, `.../after/heads|tags/...` guarda as refs novas (trava do desfazer: só desfaz se nada andou desde a reescrita) e `.../meta` é um blob com os caminhos (NUL-separados). `<id>` = `AAAAMMDD-HHMMSS` em UTC (com `-2`, `-3` se colidir).
8. **Índice depois da reescrita:** `git reset -q` (misto). O arquivo continua na pasta, agora não rastreado, para o usuário não perder o `.env` local.
9. **Verificação pós-reescrita:** `git rev-list -n1 --branches --tags -- <caminhos>` precisa voltar vazio; se não, o backup é restaurado e a operação falha.
10. **Segredo primeiro:** `secret_hint` (nome: `.env*`, `*.pem`, `id_rsa*`…; conteúdo da versão mais recente: `PRIVATE KEY`, `AKIA…`, `ghp_…`, `password=`…) faz a primeira tela mandar revogar o segredo antes de qualquer botão.

### Contrato final (Rust, `arauto-git::purge`)

- `PurgeBlocker` (snake_case): `invalid_path`, `path_not_in_history`, `dirty_tree`, `operation_in_progress`, `detached_head`, `shallow_clone`, `confirmation_mismatch`, `backup_diverged`, `backup_not_found`. Cada um tem `message()`; erro de IPC = `AppError { code: Blocked, message: blocker.message() }`.
- `history_purge_preview(repo, path) -> PurgePreview { path, paths, secret_hint?, tracked, total_commits, affected_commits, signed_commits, pushed_commits, already_pushed, refs: [PurgeRef{name, kind: branch|tag, pushed, remote?}], stashes, blockers }`. Leitura; não muda nada.
- `history_purge(repo, path, confirm) -> PurgeOutcome { backup, paths, affected_commits, refs }`. Job de escrita. Confere tudo de novo, cria o backup, roda o pipeline, verifica e limpa o índice. **Não envia nada.**
- `history_purge_backups(repo) -> [PurgeBackup { id, path, refs }]` (acréscimo ao contrato: sem ele a interface não acha o backup depois de reabrir o app).
- `history_purge_undo(repo, backup)`: confere pré-condições e a trava `after/`, devolve as refs originais, `reset -q`, apaga o backup.
- `history_purge_cleanup(repo, backup) -> PurgeCleanup { remaining }`: apaga o backup, expira o reflog de cada ref (menos `refs/stash`, que guarda a pilha de stashes) e roda `gc --prune=now`; `remaining` = refs de qualquer tipo que ainda alcançam o arquivo (normalmente `refs/remotes/*` até o push, e stashes).
- `history_purge_push(repo, branch, remote)` (acréscimo; job de escrita com `JobContext` obrigatório, recusa branch sem ref remota para conferir): `git push --force-with-lease=refs/heads/<b>:<valor atual de refs/remotes/<remote>/<b>> <remote> refs/heads/<b>:refs/heads/<b>`, **uma branch por chamada**, só por ação explícita.
- `history_purge_untrack(repo, path)` (acréscimo, atalho do caso simples): `git rm --cached` + `/<path>` no `.gitignore`; nada é reescrito.

### Casos de borda tratados

Caminho vazio, absoluto, com `..`, terminado em `/`, começando com `-` ou com NUL; caminho com espaço, aspas e acento (aspas em C no stream); arquivo que só existe no índice (atalho, sem reescrita); arquivo renomeado (fecho de nomes); merge, octopus e tag anotada preservados (a tag nova aponta ao commit reescrito); tag leve; `deleteall`; linha `R`/`C` defensiva; mensagem de commit com bytes quaisquer (o filtro pula `data <n>` por contagem de bytes, nunca por linhas); stream truncado (`--use-done-feature` faz o `fast-import` recusar e as refs ficam como estavam); cancelamento do job (mata os dois processos antes do `done`); desfazer depois que alguém andou uma branch (bloqueia); dois repositórios de objetos (SHA-1 e SHA-256).

### Lista final de testes (escritos antes do código)

Unitários do filtro (`purge_filter.rs`): remove M/D do caminho e mantém os outros; caminho com espaço e com aspas/acento citado em C; `data` com bytes que parecem comandos não é interpretado; commit, merge e `from` ficam intactos; marca `changed` propaga a filhos e a merges; ref alterada (branch, tag leve, tag anotada); caminho ausente = nada removido; commit assinado entra como alterado; `R`/`C` defensivos; stream sem `done`/truncado dá erro; `PathSet` e desescape C.
Unitários do resto (`purge.rs`): `validate_path`, `secret_reason`, `backup_id` (formato e colisão), `parse_raw_signed`.
Integração (`purge_tests.rs`, fixtures `merges`/`octopus`/`linear` em SHA-1 e SHA-256, cópias temporárias): arquivo some de todos os commits e `git log --all -- caminho` vazio; tags anotadas e merges seguem lá (mesmos pais em número, tag ainda `tag`); renomeação some; commits que não tocam o arquivo e não descendem de quem toca mantêm o SHA; backup restaura os SHAs originais; trava do desfazer; cada pré-condição bloqueia (árvore suja, rebase em andamento, HEAD destacado, caminho fora do histórico, confirmação errada, caminho inválido); prévia conta commits/refs e marca já enviadas contra um remoto local; arquivo local permanece após a reescrita; `cleanup` apaga o backup e o objeto sai; `push_branch` envia com lease e recusa se o remoto andou; `untrack`.
Interface (`purge-model.spec.ts`): passos e bloqueios, confirmação digitada (exata), ordem "segredo primeiro", resumo de refs a enviar, atalho do caso não enviado.

### Entrega e desvios

- Comandos extras (acréscimos ao contrato): `history_purge_backups`, `history_purge_push`, `history_purge_untrack`. `history_purge`, `_undo`, `_cleanup` e `_push` rodam por um helper próprio (`rewrite_job`) que descarta a pilha de desfazer do repositório; `_untrack` usa o `write_cmd!` normal (continua desfazível).
- Interface: `ui/src/app/features/purge/` (`purge-model.ts` + spec, `purge-page.*`); entrada pelo menu Repositório → "Remover arquivo do histórico…" (`RepoStore.startPurge`, visão `'purge'`).
- Arquivos fora da lista da spec (justificativas): `crates/arauto-core/src/error.rs` (variante `ErrorCode::Blocked`), `crates/arauto-git/src/lib.rs` (módulos), `ui/src/app/core/ipc/ipc.service.ts`, `ui/src/app/core/ipc/bindings/*` (gerados), `ui/src/app/core/repo/repo.store.ts`, `ui/src/app/app.ts`, `ui/src/app/app.html` (ligação da tela).
- Interface: a primeira tela lista os backups existentes (id, arquivo, refs) com "Desfazer" e "Apagar backup e objetos antigos", então dá para desfazer ou limpar depois de reabrir o app. O envio guiado por branch só aparece logo depois da reescrita.
- Riscos e pendências: commits que ficam vazios são mantidos; stashes não são reescritos e seguem alcançando o arquivo; reflog de `refs/stash` é preservado de propósito; assinaturas de commits somem (SHAs mudam); `refs/remotes` só muda no próximo fetch/push; a tela não tem teste de componente (a lógica está em `purge-model.spec.ts`).
- Worktrees ligadas: `fast-import --force` reescreve também branches em uso em outras worktrees; o índice delas fica velho (o arquivo aparece como adição em stage). Nada na interface avisa.
- Desfazer depois de um push: a trava compara só refs locais, então o desfazer ainda funciona e deixa o local divergente do remoto.
- Prévia longa: roda um `fast-export` completo sem cancelamento, o que pode demorar em repositórios grandes.
- `secret_reason` marca qualquer nome com "secret" (ex.: `secretary.txt`): falso positivo, só um aviso.
- `git log --all -- <arquivo>` só fica vazio depois de apagar o backup e enviar (ou sem remoto): o backup, `refs/remotes` e os stashes guardam os commits antigos de propósito.
