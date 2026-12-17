# S09: Submódulos e LFS

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 1 | Sonnet | nenhuma |

Branch: `etapa/submodulos-lfs`. Regras e definição de pronto em [README](README.md).

## Objetivo

Ver e atualizar submódulos e acompanhar o LFS sem bloquear a interface.

## Estado atual

- Clone já aceita `--recurse-submodules` (`crates/arauto-git/src/ops.rs:838-862`).
- Status ignora sujeira de submódulos (`crates/arauto-git/src/diff.rs:280`).
- Versão do LFS detectada em `crates/arauto-git/src/config.rs:24-36`.

## Escopo

- Submódulos: listar (`git submodule status`), estado (não inicializado, commit diferente, sujo), "Inicializar e atualizar", "Atualizar", "Abrir" em aba. Em job, com progresso.
- LFS: no detalhe do arquivo, selo "LFS" quando o caminho casa com `filter=lfs` no `.gitattributes`; ação "Baixar arquivos LFS" (`git lfs pull`) e "Rastrear com LFS" (`git lfs track`) no menu do arquivo.
- Push e pull continuam pelo git (o LFS roda pelos hooks dele).

**Fora do escopo:**

- Configurar servidor LFS.

## Contrato

Comandos `submodules(repo)`, `submodule_update(repo, paths, init)`, `lfs_pull(repo)`, `lfs_track(repo, pattern)`; tipos com binding.

## Critérios de aceite

- Fixture com submódulo: lista mostra o caminho e o estado; atualizar sincroniza o commit.
- Sem `git lfs` instalado, as ações de LFS ficam ocultas e o selo continua.

## Testes que vêm primeiro

- Fixture existente de submódulo (`fixtures/gen.sh`): parser e integração de update.
- Parser de `git submodule status` (prefixos `-`, `+`, `U`).
- Detecção de LFS pelo `.gitattributes` (função pura, vários padrões).

## Arquivos

- crates/arauto-git/src/ (novo submodule.rs, lfs.rs)
- src-tauri/src/commands.rs
- ui/src/app/features/sidebar/ e features/diff/

## Detalhamento do agente

### Estado atual conferido

- `ops::clone` aceita `--recurse-submodules` (`crates/arauto-git/src/ops.rs:838-862`; a opção está em `CloneOptions.submodules`, `ops.rs:838`).
- `DIFF_FLAGS` usa `--ignore-submodules=dirty` (`crates/arauto-git/src/diff.rs:280-290`), e a leitura neutraliza `status.submoduleSummary` (`cli.rs`, `read_only_env`). Mudança de commit do submódulo continua aparecendo como arquivo alterado; a sujeira interna dele não.
- `config::setup` detecta o LFS com `git lfs version` e devolve `GitSetup.lfs_version` (`config.rs:24-36`); a interface já recebe isso por `git_setup` (`ipc.service.ts:67`, `git-settings.html:26`). **Não há** nenhuma noção de LFS por arquivo nem de submódulo fora do clone.
- O fixture `submodule` existe (`fixtures/gen.sh:68-74`): `libs/linear` aponta para o fixture `linear` por URL relativa (`../linear`). O helper de testes é `read::tests::fixture(format, nome)` (`read.rs:137`), que gera sha1 e sha256.
- Comandos de escrita passam por `write()` (`commands.rs:~533`) e a macro `net_cmd!`/`write_cmd!` (`commands.rs:~700`): viram job com progresso, entram na fila por repositório e recalculam o grafo. Operações sem mudança de refs não entram no desfazer (`undo.rs: record`, `before == after`).
- Sem `git lfs` nesta máquina (`git lfs version` falha). Os testes de LFS que rodam o programa usam um `git-lfs` falso num PATH controlado (só Unix), para não depender do ambiente nem do CI (onde o LFS costuma estar instalado).

### Decisões

- **Estado do submódulo** (`SubmoduleState`, `snake_case`): `up_to_date` (prefixo espaço), `not_initialized` (`-`), `commit_differs` (`+`), `conflict` (`U`). **Sujo** é um campo à parte (`dirty: bool`), porque um submódulo pode estar com commit diferente e sujo ao mesmo tempo. `git submodule status` não informa sujeira: ela vem de `git status --porcelain` rodado **dentro** do submódulo pelo caminho de leitura (`GitCli::read`), que neutraliza filtros da configuração dele. Não inicializado e em conflito não são checados (não há árvore de trabalho confiável).
- `submodules(repo)` devolve lista vazia, sem rodar processo, quando não existe `.gitmodules` na raiz. Só a raiz: submódulos aninhados aparecem ao atualizar com `--recursive`, não na lista.
- `submodule_update(repo, paths, init)`: `git submodule update [--init] --recursive --progress -- <paths>`, como job (progresso do stderr). Cada caminho precisa ser um dos submódulos listados (recusa qualquer outro, inclusive pathspec e opção). Lista vazia = erro. `--recursive` fica porque "Inicializar e atualizar" que deixa o aninhado pela metade é pior que o git puro.
- **LFS por arquivo** (`lfs_file(repo, path) -> bool`, comando acrescentado ao contrato da spec, porque o selo precisa de uma leitura): função pura `lfs_attr(texto, caminho) -> Option<bool>` (última linha que decide `filter` vence: `filter=lfs` liga; `filter=outro`, `-filter`, `!filter` e `filter` sem valor desligam; linhas `[attr]` e comentários são ignorados) e `is_lfs_path(camadas, caminho)`, em que as camadas são o `.gitattributes` da raiz e os de cada pasta no caminho do arquivo, do mais raso ao mais fundo (o mais fundo vence). Casamento de padrão pelo `gix::glob` (`Pattern::from_bytes_without_negation`, `NO_MATCH_SLASH_LITERAL`), já presente no `Cargo.lock` via `gix`: sem `/` casa o nome do arquivo em qualquer pasta; com `/` é ancorado na pasta do `.gitattributes`; `*`, `?`, `[…]` (inclui `[[:space:]]`), `**` e `\` de escape; barra final nunca casa. Linhas, aspas e precedência são nossas. Lê os arquivos da árvore de trabalho; `.git/info/attributes` e atributos globais ficam fora (anotado nos riscos). O selo aparece mesmo sem LFS instalado.
- `lfs_pull(repo)`: `git lfs pull` como job. `lfs_track(repo, pattern)`: `git lfs track <pattern>`; o padrão não pode ser vazio, nem começar com `-`, nem ter quebra de linha ou NUL. Os dois verificam antes `git lfs version` e, sem LFS, devolvem erro em português ("Git LFS não está instalado…"). `lfs_track` só edita `.gitattributes` (o usuário dá stage e commit como em qualquer arquivo).
- **Interface:** seção "Submódulos" na barra lateral (lista com estado, menu com "Abrir", "Atualizar" e, se não inicializado, "Inicializar e atualizar"); no cabeçalho do arquivo do painel de diff, selo "LFS" quando casa, e menu "⋯" com "Baixar arquivos LFS" e, se não casa, "Rastrear com LFS" (pede o padrão, sugerindo `*.ext`). As ações somem quando `git_setup.lfs_version` é nulo; o selo não. O `git_setup` é consultado uma vez por sessão (`diff/lfs-support.ts`); só `lfs_file` depende do arquivo selecionado. A lista de submódulos usa `reload()` (não troca os parâmetros) ao mudar o status e depois de atualizar, para não piscar nem perder o estado da seção. O rótulo mostra o caminho completo. Lógica pura em `sidebar/submodules.ts` e `diff/lfs.ts`, com `*.spec.ts`.
- "Abrir" em aba: `store.open(<raiz>/<caminho>)`; o gix abre o submódulo pelo arquivo `.git` dele.

### Casos de borda

- `git submodule status` sem descrição (`-sha caminho`, `Usha caminho`); caminho com espaço; caminho que termina com `)`; sha de 64 caracteres (sha256); linhas vazias.
- Submódulo apagado do disco mas registrado: a checagem de sujeira falha e vira `dirty: false`, sem derrubar a lista.
- `.gitmodules` presente mas gitlink sem mapeamento: o git falha; o comando devolve o erro e a barra lateral mostra aviso curto em vez de lista.
- `paths` com `-x`, `*`, caminho inexistente, vazio.
- Padrão `.gitattributes` com `**`, ancorado com `/`, com subpasta, negado por linha posterior, `filter=lfs` seguido de `-text`, `filter=lfs` seguido de `!filter` na mesma linha.

### Lista final de testes

Rust, `crates/arauto-git/src/submodule.rs`:
1. `parse_status` com os quatro prefixos, sem descrição, com caminho com espaço e com parênteses, sha de 64 caracteres.
2. `parse_status` ignora linhas vazias.
3. `list` no fixture `submodule` (sha1 e sha256): um item `libs/linear`, `up_to_date`, não sujo.
4. `list` sem `.gitmodules` (fixture `linear`): vazio.
5. `list` marca `dirty` ao alterar um arquivo dentro do submódulo e `commit_differs` ao mudar o commit dele.
6. `update` leva um submódulo com commit diferente de volta ao registrado; `update` com `init` inicializa depois de `deinit`.
7. `update` recusa caminho que não é submódulo, opção, vazio.
8. `open_repo` abre o submódulo (para "Abrir em aba").

Rust, `crates/arauto-git/src/lfs.rs`:
9. `lfs_attr` e `is_lfs_path`: padrões por extensão, nome exato, pasta ancorada, `**`, negação posterior, `filter=outro`, `[attr]`, comentário, aspas, `[[:space:]]`, camadas aninhadas.
10. `is_tracked` lê `.gitattributes` da árvore de trabalho (raiz e subpasta).
11. `pull` e `track` chamam `git lfs pull` / `git lfs track <padrão>` (git-lfs falso, Unix); `track` recusa padrão inválido; sem LFS os dois devolvem o erro em português e `installed` é falso.

Interface (vitest):
12. `submodules.spec.ts`: rótulo e ações por estado, junção do caminho para abrir.
13. `lfs.spec.ts`: sugestão de padrão (`*.psd`, sem extensão, arquivo oculto, caminho com pasta) e quais ações aparecem com e sem LFS instalado.
