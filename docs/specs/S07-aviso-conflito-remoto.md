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

### Estado atual conferido

- `ops::merge` (`crates/arauto-git/src/ops.rs:292`) e `ops::merge_into` (`:303`) fazem o merge de verdade; nenhum dos dois olha antes se vai conflitar.
- `GitCli::version()` (`crates/arauto-git/src/cli.rs:81`) já guarda a versão do git; o mínimo do app é 2.34 (`version.rs:5`), então 2.34 a 2.37 precisam do caminho `unknown`.
- `GitCli::run` com `RunOpts { ok_codes, read_only }` (`cli.rs:35`) aceita o código de saída 1 do `merge-tree` como resultado, não como erro.
- Arrastar: `BranchDrag.mergeInto` (`ui/src/app/core/repo/branch-drag.ts:68`) abre o diálogo com `DialogService.open`. O menu "Merge em …" da sidebar (`ui/src/app/features/sidebar/sidebar.ts:90`, `merge()`) usa `dialogs.confirm`. Os dois são "o diálogo de merge" do escopo.
- Sidebar: cada branch local já traz `upstream`, `ahead`, `behind` (`refs.rs:22`) e a remota correspondente está em `status.refs` com `kind === 'remote'` e o `target`. Depois de um fetch (manual ou `AutoFetch`) o watcher emite `repo://changed` com `refs: true` e o `RepoStore.reloadStatus` troca `status`.
- A fixture `conflict` (`fixtures/gen.sh:76`) tem `main` e `theirs` mexendo em `shared.txt`, com o merge interrompido (índice com conflito). A fixture `octopus` tem `x` e `y` com arquivos diferentes (merge limpo). Os testes existentes de `ops/tests.rs` usam repositórios temporários; a fixture de `read.rs` fica em módulo de teste privado, então `ops/tests.rs` ganha o próprio gerador (mesmo `gen.sh`, SHA-1 e SHA-256).

### Descobertas sobre o `git merge-tree`

- `git merge-tree --write-tree --name-only --no-messages -z A B`: saída `<oid da árvore>\0`, depois cada arquivo em conflito terminado em `\0`. Código 0 = limpo, 1 = conflitos. `-z` evita aspas em nomes com acentos ou espaços.
- **Armadilha:** uma referência inexistente também sai com código 1 (mensagem só no stderr, stdout vazio). Por isso a função confere as duas revisões com `rev-parse --verify --quiet <rev>^{commit}` antes; ref ruim vira erro, nunca "conflito" nem "limpo".
- Nada muda na árvore de trabalho nem no índice. Só podem nascer objetos soltos no banco (árvores do resultado), o que é inofensivo e o `gc` limpa.

### Contrato final

Rust (`arauto-git::ops`):

```rust
pub struct MergePreview {
    /// O merge entra sem conflito. Sempre `false` quando `unknown`.
    pub clean: bool,
    /// Arquivos que vão conflitar, sem repetição, na ordem do git. Vazio quando `clean` ou `unknown`.
    pub conflicts: Vec<String>,
    /// git anterior ao 2.38: não dá para prever. A interface não mostra aviso nenhum.
    pub unknown: bool,
}
pub async fn merge_preview(git: &GitCli, repo: &Path, ours: &str, theirs: &str) -> Result<MergePreview, AppError>
```

- `ours` e `theirs` passam por `arg()` (sem `-` na frente) e por `rev-parse`. Mesma revisão nos dois lados: `clean = true`.
- Históricos sem ancestral comum: o `merge-tree` recusa (erro do git); vira `AppError`, e a interface trata erro como "sem aviso".

Tauri: `merge_preview(repo: u32, ours: String, theirs: String) -> MergePreview` (leitura, fora da fila de escrita, não dispara `repo://changed`). Binding `MergePreview.ts` gerado pelo `ts-rs`; `ipc.service.ts` ganha a entrada `merge_preview`.

Interface:

- `core/repo/merge-preview.ts` (puro, com spec): `warningFiles(p)` devolve os arquivos só com conflito confirmado (nunca para `unknown`, limpo ou erro) e é o que a sidebar usa para o `⚠`; `previewMessage(p)` devolve `''` para `undefined`/`unknown`, `'Sem conflitos.'` para limpo e `'Vai conflitar em: a.txt, b.txt'` (com "e mais N" acima de 5 arquivos) para conflito; `remoteChecks(refs)` escolhe as branches locais a conferir.
- `BranchDrag.mergeInto` e o menu "Merge em …" da sidebar pedem o preview (ours = destino, theirs = origem; no menu, ours = branch atual) **antes** de abrir o diálogo e acrescentam `previewMessage` à mensagem. Se a chamada falha, o diálogo abre sem a linha.
- `features/sidebar/remote-conflicts.ts`: serviço que, para cada branch local com upstream que existe, `ahead > 0` e `behind > 0` (só branch divergida pode conflitar: sem `ahead` é fast-forward, sem `behind` não há nada a trazer), roda `merge_preview(local, upstream)` em segundo plano, uma por vez, e só de novo quando algum dos dois commits muda (chave = `target` local + `target` remoto). Trocar de repositório descarta o resultado antigo. Dispara a cada mudança de `status().refs`, o que cobre fetch manual e `AutoFetch`.
- A sidebar mostra `⚠` ao lado do contador da branch, com `title` listando os arquivos e `aria-label` próprio.

### Casos de borda

- git 2.34 a 2.37: `unknown`, sem erro e sem chamar o `merge-tree`.
- Branch sem upstream, upstream apagado (`upstream_gone`), `HEAD` solto, branch só à frente ou só atrás: nada é calculado.
- Várias branches e fetches seguidos: fila sequencial, resultado só vale se a chave ainda for a mesma.
- Repositório com merge em andamento (fixture `conflict`) e árvore suja: o preview não toca em nada.

### Testes (primeiro)

Rust, em `crates/arauto-git/src/ops/tests.rs`:

1. `merge_preview_lists_conflicting_file_without_touching_the_repo` (SHA-1 e SHA-256, fixture `conflict`): `main` × `theirs` → `conflicts == ["shared.txt"]`, `clean == false`; `git status --porcelain=v2`, bytes de `.git/index`, `HEAD` e conteúdo de `shared.txt` iguais antes e depois.
2. `merge_preview_clean_merge` (SHA-1 e SHA-256, fixture `octopus`): `x` × `y` → `clean`, sem conflitos.
3. `merge_preview_ignores_dirty_worktree`: repositório temporário com alterações não commitadas; resultado certo e árvore intacta.
4. `merge_preview_same_revision_is_clean`.
5. `merge_preview_rejects_unknown_and_option_like_refs`: ref inexistente e `--x` são erro.
6. `merge_preview_is_unknown_before_git_2_38` (só Unix): `git` falso que diz `2.37.0`, duas revisões diferentes → `unknown`, `clean == false`, sem conflitos.
7. `merge_preview_lists_each_file_once`: dois arquivos em conflito, nomes com espaço e acento.

Interface, `core/repo/merge-preview.spec.ts`: mensagens (limpo, conflito, truncamento, `unknown`/`undefined` vazios) e `remoteChecks` (diverge, só ahead, só behind, upstream apagado, upstream sem ref remota, chave muda com o commit).

