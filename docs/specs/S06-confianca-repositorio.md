# S06: Confiar no repositório antes de rodar programas dele

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F2 | 1 | Sonnet | nenhuma |

Branch: `etapa/confianca-repositorio`. Regras e definição de pronto em [README](README.md).

## Objetivo

Ao abrir pela primeira vez um repositório que não foi clonado pelo app, perguntar se a pessoa confia na origem. Até confiar, nada que execute programas definidos no repositório roda sem confirmação.

## Estado atual

- Leituras já neutralizam fsmonitor, filtros e textconv (`crates/arauto-git/src/cli.rs:237-300`).
- Escritas (commit com hooks, checkout com filtros) rodam sem perguntar.

## Escopo

- Lista de confiança no app (SQLite do `arauto-store` ou config do app), por caminho canônico.
- Clonar pelo app e `git init` pelo app marcam como confiável.
- Não confiável: escritas rodam com `core.hooksPath` vazio e filtros neutralizados; o app mostra a barra "Modo restrito: hooks e filtros desligados. Confiar neste repositório".
- Configurações: lista de repositórios confiáveis com remover.

**Fora do escopo:**

- Sandbox de processo.

## Contrato

Comandos `trust_repo(path)`, `untrust_repo(path)`, `is_trusted(path)`; `RepoSummary` ganha `trusted: bool`.

## Critérios de aceite

- Repositório com hook `pre-commit` que cria um arquivo: não confiável, o commit não cria o arquivo; confiável, cria.
- Clonar pelo app já abre confiável.
- Filtro `clean` definido no `.git/config` não roda em modo restrito.

## Testes que vêm primeiro

- Teste de integração em `ops/tests.rs` com hook que escreve um marcador, nos dois modos.
- Teste do store: confiança por caminho canônico (symlink e caminho relativo resolvem igual).

## Arquivos

- crates/arauto-git/src/{cli.rs,ops.rs}
- crates/arauto-store/src/
- src-tauri/src/{commands.rs,state.rs}
- ui/src/app/ (barra no shell, seção em settings)

## Detalhamento do agente

### Estado atual conferido

- `crates/arauto-git/src/cli.rs:119-123` (`read`) chama `read_only_env` (`cli.rs:240-285`), que injeta `GIT_CONFIG_*` neutralizando fsmonitor, assinatura, resumo de submódulo e filtros de escopo local/worktree (`repo_filter_overrides`, `cli.rs:289-303`). Nada disso se aplica a `write`, `run` e `run_job` (`cli.rs:126-219`), por onde passam todas as escritas (`ops.rs`), então hooks (`commit`, `merge`, `rebase`, `checkout`, `push`) e filtros `clean`/`smudge` (`add`, `switch`) rodam como o repositório mandar.
- `ops::commit` só tem o `--no-verify` opcional (`ops.rs:119-190`); não há noção de repositório confiável.
- Todas as escritas da interface passam por `write()` (`src-tauri/src/commands.rs:542-582`) ou por `undo_step` (`commands.rs:629`), que pegam o `GitCli` de `state.git()`.
- `arauto-store` só guarda o cache por repositório (`RepoCache`, `crates/arauto-store/src/lib.rs:85`); não tem lugar para dado global do app. A pasta de dados do app já é usada pelos certificados (`src-tauri/src/network.rs:51-58`, `app_data_dir()`).
- `repo_clone` e `repo_init` (`commands.rs:248-289`) registram o repositório via `register`; `RepoSummary::of` (`state.rs:65`) é chamado em `register` e `repo_refresh`.
- `arauto-store` não está em `[workspace.dependencies]` nem no `src-tauri/Cargo.toml`.

### Decisões

1. **Onde mora a lista.** `TrustStore` novo em `arauto-store` (`src/trust.rs`), SQLite próprio `trust.sqlite` na pasta de dados do app (global, não por repositório). Tabela `trusted(path TEXT PRIMARY KEY)`, com `PRAGMA user_version` e migração como o `RepoCache`. Se o arquivo não abrir, o app segue com um store em memória (tudo não confiável: o padrão seguro) e registra um aviso.
2. **Caminho canônico.** `canonical(path)`: `std::fs::canonicalize`; se a pasta não existe mais, `std::path::absolute` (para dar para remover da lista um repositório apagado). Symlink, `..` e caminho relativo resolvem para a mesma chave.
3. **Modo restrito no `GitCli`.** `GitCli::restricted()` devolve uma cópia com `restricted = true`. Em `write`, `run` e `run_job`, o `GIT_CONFIG_COUNT/KEY/VALUE` passa a levar: `core.hooksPath` = `/dev/null` (`NUL` no Windows; nenhum `hooks/<nome>` pode existir ali), `core.fsmonitor=false` `submodule.recurse=false` (entrar em submódulos traria filtros que a listagem não vê) e os filtros `clean`/`smudge`/`process`/`required` de escopo local, worktree ou include do repositório (mesma listagem do `read_only_env`, que passa a ser compartilhada). Como `GIT_CONFIG_*` vence a configuração do repositório, um `core.hooksPath` apontando para uma pasta do repositório também perde. Falha ao listar a configuração faz a escrita falhar, como nas leituras.
4. **Quem decide.** `AppState::git_for(path)` devolve `git.restricted()` quando `path` não está na lista. `write()` e `undo_step` usam `git_for`. Leituras seguem como estão (já são restritas sempre). `repo_clone` e `repo_init` chamam `trust` depois de dar certo, antes de registrar, então `RepoSummary.trusted` já nasce `true`.
5. **Contrato IPC.** `trust_repo(path)`, `untrust_repo(path)` e `is_trusted(path)` como na spec, mais `trusted_repos()` (lista de caminhos canônicos, ordenada) para a seção das configurações. `RepoSummary.trusted: bool`. Confiar ou deixar de confiar um repositório aberto: a interface pergunta `is_trusted(path do resumo)` e atualiza só o `trusted` do resumo (sem `repo_refresh`, que recalcularia o grafo; e sem comparar textos, já que o caminho do resumo pode não ser o canônico).
6. **Interface.** Barra `banner warn` no shell, logo abaixo da barra de ferramentas: "Modo restrito: hooks e filtros desligados." + botão "Confiar neste repositório". Seção "Repositórios confiáveis" nas configurações, com a lista e "Remover". Lógica pura em `core/repo/trust.ts` (`isRestricted`, `trustedEntry`), testada ali; estado em `core/repo/trust.store.ts`.

### Casos de borda

- Pasta apagada: `is_trusted` dá `false`; `untrust` ainda remove a entrada.
- Mesmo repositório aberto por symlink e pelo caminho real: uma entrada só.
- Confiar duas vezes não duplica; remover o que não está na lista não dá erro.
- Repositório confiável por clone fica confiável ao reabrir pelo caminho digitado de outro jeito.
- Reabrir repositórios que o app não clonou (antes desta etapa) abre restrito até a pessoa confiar: é o comportamento pedido.
- Fora do escopo (ficam como risco no relatório): `core.sshCommand`, `gpg.program`, drivers `merge.*.driver`, `diff.external` e ajudantes de credencial configurados no repositório. Neutralizar com valor vazio quebraria o comando (ex.: `core.sshCommand` vazio vira um comando vazio), então exige tratamento caso a caso.

### Testes (todos escritos antes, vendo falhar)

Rust, `crates/arauto-store/src/trust.rs`/`tests.rs`:
- `trust_is_by_canonical_path`: caminho com `..`, symlink e caminho relativo dão a mesma entrada; `is_trusted` vale para os três.
- `trust_roundtrip_and_persistence`: confia, reabre o arquivo, continua confiável; `untrust` remove; confiar duas vezes e remover ausente não dão erro.
- `untrust_works_for_deleted_folder`.
- `list_is_sorted`.

Rust, `crates/arauto-git/src/ops/tests.rs`:
- `restricted_commit_does_not_run_pre_commit_hook` (e o controle: sem restrição o hook cria o marcador).
- `restricted_ignores_repo_hooks_path_config` (`core.hooksPath` do repositório apontando para pasta com hook).
- `restricted_stage_does_not_run_clean_filter` (e o controle).
- `restricted_checkout_does_not_run_smudge_filter` (filtro `smudge` ao trocar de branch).
- `restricted_leaves_normal_commit_working` (o commit sai, com mensagem e conteúdo certos).

Rust, `crates/arauto-git/src/cli.rs`:
- `restricted_config_lists_hooks_fsmonitor_and_repo_filters` (função pura que monta as chaves).

Rust, `src-tauri/src/state.rs`:
- `summary_carries_trusted_flag` e `git_for_restricts_untrusted_paths`.

Interface (vitest):
- `core/repo/trust.spec.ts`: `isRestricted`, `trustedEntry` (nome e pasta, caminho do Windows e do Linux).
- `core/repo/trust.store.spec.ts`: confiar chama `trust_repo`, `is_trusted` e `trusted_repos`; remover idem; o estado do repositório aberto vem de `is_trusted`.

### Ajustes durante a implementação

- Uma única lista `GIT_CONFIG_COUNT/KEY/VALUE` por processo (`set_config_env`): rede, credencial, leitura e modo restrito são juntados antes de gravar o ambiente, senão uma lista apagaria a outra em `run_job`.
- `canonical_key` tira o prefixo `\\?\` do Windows e resolve o ancestral existente para pastas apagadas; `untrust` apaga também o texto exato recebido (o "Remover" passa o que a lista mostrou).
- `trusted_repos` e a seção "Repositórios confiáveis" (`confianca`) nas configurações.
- `repo_init` só confia se a pasta não era repositório (reinicializar um existente não o torna confiável).
- Testes extras: `restricted_push_does_not_run_pre_push_hook`, `verbatim_prefix_is_removed`, `untrust_accepts_the_exact_text_the_list_showed`, `rejects_list_from_newer_version`.
- Programas nomeados pela configuração do repositório também ficam desligados em modo restrito (escritas e `run_job`): `core.sshCommand`, `core.gitProxy`, `core.editor`, `sequence.editor`, `core.pager`, `core.askPass`, `diff.external`, `diff.*.textconv|command`, `merge.*.driver`, `remote.*.uploadpack|receivepack`, `credential.helper` (e `credential.*.helper`) e `gpg.*.program`. Só os valores vindos de escopos fora do sistema/global são trocados, pelo valor do usuário ou pelo padrão do git (`ssh`, `true`, `cat`, `gpg`…). Onde vazio quebra o comando, o padrão é neutro: `diff.external`/`diff.*.command` = `true`, `textconv` = `cat`, `merge.*.driver` = `false` (o merge vira conflito).
- `remote.*.uploadpack|receivepack` e `core.gitProxy` valem o primeiro valor, e a lista `GIT_CONFIG_*` vem por último; por isso `fetch`/`pull`/`ls-remote` recebem `--upload-pack=git-upload-pack`, `push` recebe `--receive-pack=git-receive-pack` e o proxy vai por `GIT_PROXY_COMMAND`. Ajudantes de credencial: lista zerada (valor vazio) e refeita só com os do usuário; o ajudante e o askpass do app seguem valendo (`GIT_ASKPASS` vence `core.askPass`).
- Sem como provar por marcador: `core.editor` (o app fixa `GIT_EDITOR=true`, que já vence) e `core.pager` (sem terminal o git não abre pager); ficam cobertos por teste da função pura e, no pager, por "não rodou".
