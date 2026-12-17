# S15: Selo de PR e CI no grafo

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F3 | 2 | Sonnet | S00 |

Branch: `etapa/selo-pr-ci-grafo`. Regras e definição de pronto em [README](README.md).

## Objetivo

Mostrar no commit de topo de cada branch o número do PR aberto e o estado do CI.

## Estado atual

- Pipelines e checks existem em `ui/src/app/core/forge/pipelines.store.ts` e `pulls.store.ts`.
- Grafo desenhado em `ui/src/app/features/graph/graph-painter.ts`.

## Escopo

- Mapa `head_sha -> { pr_number, ci_state }` carregado em segundo plano para os PRs abertos do repositório, atualizado no fetch.
- Selo pequeno ao lado das pílulas de ref: `#123` e um ponto verde, vermelho, amarelo ou cinza.
- Clique abre o PR.

**Fora do escopo:**

- CI de commits que não são topo de branch.

## Contrato

Comando `pr_heads(repo) -> Vec<PrHead>`.

## Critérios de aceite

- Branch com PR aberto e CI passando mostra `#n` e ponto verde.
- Sem conta conectada: nenhum selo, nenhum erro.

## Testes que vêm primeiro

- `wiremock` para `pr_heads` (PRs + combined status).
- vitest: combinação de estados de checks num estado só (falha > pendente > sucesso).

## Arquivos

- crates/arauto-forge/src/
- src-tauri/src/commands.rs
- ui/src/app/features/graph/
- ui/src/app/core/forge/

## Detalhamento do agente

Passo 1 feito contra `913ffc4` e **revisado** depois de trazer o `main` em `4a34a77` (S00 trait, S13 detecção de instância, S14 cache HTTP/limite da API). Os números de linha abaixo são os de `4a34a77`. O que mudou com a revisão: a trait já existe e usa `#[async_trait]` (é `dyn`-compatível, a dúvida 4 caiu); `GitHub::send` agora lê/grava o cache por ETag, então as consultas de status e check runs repetidas saem como `If-None-Match` (304 não gasta limite).

### Estado atual conferido

Backend (hoje, sem trait):

- `GitHub` é o cliente único: `crates/arauto-forge/src/github.rs` (struct no topo, `new` em `:390`, `with_api` em `:395`, usada pelos testes com `wiremock`, `with_account` em `:420`). Requisição genérica em `:859` (`request`) e `:869` (`send`, com cache por ETag e espera/nova tentativa no limite); erros em `api_error` (`:1058`).
- A lista de PRs já existe: `GitHub::pulls` em `github.rs:582`, `GET /repos/{o}/{r}/pulls?state=open&per_page=100&sort=updated&direction=desc`. `ApiPull` (`:143`) já traz `head.sha` (`ApiBranch.sha`, `:130`), `number`, `draft`, `html_url`, `state`, `merged_at`. Hoje `ApiPull::summary` (`:172`) **descarta** o `sha`; `PullRequest` (`types.rs:58`) não tem `head_sha`.
- Checks de um commit: `GET /repos/{o}/{r}/commits/{sha}/check-runs?per_page=100`, em `GitHub::pull`, tipos `ApiCheckRuns`/`ApiCheck` (`:272`/`:277`). O token sem escopo de checks não derruba nada: o erro vira lista vazia (`:622`). O tipo público é `Check` (`types.rs:119`, `status` queued/in_progress/completed, `conclusion` opcional).
- **Não existe nenhuma chamada a status combinado** (`/commits/{sha}/status`). GitHub Actions publica *check runs*, não *statuses*; só integrações antigas (CI externo) publicam statuses. Por isso `pr_heads` consulta as duas fontes.
- `repo_path` (`github.rs:577`) e `segment` (`:1015`) validam dono/repositório; o `sha` vem da API, mas é validado como hex antes de entrar no caminho (ver "Casos de borda").
- Comandos: `repo_client` (`src-tauri/src/commands.rs:1679`) devolve `(Box<dyn Forge>, ForgeRepo, login)` via `forge_for_account` e falha com `ErrorCode::Auth` sem conta e com `ErrorCode::Forge` sem remoto GitHub. `detect_forge` só aceita github.com (`parse_remote(..).filter(is_github)`; `remote.rs:12`). Padrão de comando: `forge_pulls` (`:1786`) e `forge_runs` (`:1996`); registro no `generate_handler!` (abre em `commands.rs:50`; `forge_pulls` em `:147`).
- `forge_pulls`/`forge_pull` não expõem o `head_sha` do PR da lista; só `PullView.head_sha` (detalhe).

Interface:

- O grafo é canvas (`ui/src/app/features/graph/graph-painter.ts:42` `drawGraph`) só para nós e linhas. **As pílulas de ref são HTML**, em `graph-view.html` (`@for (ref of refs; ...)` dentro de `.col-desc`) e estilizadas em `graph-view.css:164` (`.ref`) e `:208` (`.head-tag`); no `graph-view.html` o laço das pílulas começa em `:71`, o `<span class="ref">` em `:74` e o `head-tag` em `:92`. O selo é portanto um elemento HTML ao lado das pílulas (não pinta no canvas); `graph-painter.ts` **não precisa mudar**.
- `GraphView` (`graph-view.ts:52`) injeta `RepoStore`; cada linha tem `row.id` (SHA completo, `graph-view.html` usa `row.id.slice(0, 7)`) e `row.refs`.
- `PullsStore` (`core/forge/pulls.store.ts:41`) e `PipelinesStore` (`pipelines.store.ts:84`) são `providedIn: 'root'`, usam `resource` com `params` condicionado a `store.forge()` e `store.account()` (`ready`, `pulls.store.ts:52`; `pipelines.store.ts:100`) e à `store.view()`.
- `checksSummary` (`pulls.store.ts:16`) dá **pendente > falha** (qualquer check ainda rodando vence). A regra desta spec é o contrário (**falha > pendente > sucesso**), então é uma função nova, não reaproveitada.
- Atualização: o `fetch` (`auto-fetch.ts:39`, `app.ts:427`) termina com `repo_refresh_inner` + `repo://changed {refs:true}` (`commands.rs:589`) e o `RepoStore` responde com `reloadGraph()` → `graphVersion` (`repo.store.ts:164`, `:293`; `graphVersion` em `:87`). Esse sinal também sobe a cada commit/checkout local, então o selo precisa de limite de frequência.
- Abrir URL externa: `openUrl` de `@tauri-apps/plugin-opener`, só `https://` (`issues-page.ts:90`).
- IPC tipado: `ipc.service.ts:181` (`forge_pulls`) e `:191` (`forge_runs`) são o ponto de acréscimo. `R` é a `interface R` de `ipc.service.ts:67`, `{ repo: number }`.
- Tokens de cor existentes: `--success`, `--warning`, `--danger` (`ui/src/styles.css:35-44`, variantes de tema claro `:100+`).

Com o S00 no `main`: `impl Forge for GitHub` está em `forge.rs`, os comandos usam `repo_client` (`forge_for_account`) e a trait usa `#[async_trait]` (`dyn`-compatível); `pr_heads` entra como método da trait com corpo padrão.

### Contrato final

Tipos novos em `crates/arauto-forge/src/types.rs` (com `#[ts(export)]`, bindings em `ui/src/app/core/ipc/bindings/`):

```rust
/// Estado do CI de um commit, já combinado: falha > pendente > sucesso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CiState { Success, Failure, Pending, None }

/// PR aberto e o CI do commit de topo da branch dele.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct PrHead {
    pub number: u32,
    pub head_sha: String,   // SHA completo, minúsculo
    pub url: String,        // html_url do PR
    pub draft: bool,
    pub ci_state: CiState,
}
```

Método no cliente: `GitHub::pr_heads(&self, owner, repo) -> Result<Vec<PrHead>, AppError>`, em arquivo novo `crates/arauto-forge/src/pr_heads.rs` (mantém `github.rs` sem crescer; só ele e `lib.rs` recebem acréscimos).

1. `GET /repos/{o}/{r}/pulls?state=open&per_page=100&sort=updated&direction=desc` (reaproveita `ApiPull`; o `head.sha` fica acessível por dentro do crate, sem mudar `PullRequest` nem os bindings atuais).
2. Fica com os **30 PRs mais recentes** (constante `MAX_PR_HEADS`). Os demais saem sem selo (o CI de 100 PRs custaria 200 chamadas).
3. Para cada PR, em paralelo limitado a 6 (`futures_util::future::join_all` em blocos): `GET /commits/{sha}/status` **e** `GET /commits/{sha}/check-runs?per_page=100`.
4. Combina tudo num `CiState` com a função pura `combine_ci`:
   - status combinado (`state`: `success|failure|error|pending`, com `total_count`): `failure`/`error` → falha; `pending` → pendente; `success` → sucesso; **`total_count == 0` não conta** (a API devolve `pending` para commit sem nenhum status, e isso não pode virar ponto amarelo);
   - check runs: `status != completed` → pendente; `conclusion` em `failure|timed_out|cancelled|action_required|startup_failure|stale` → falha; `success|neutral|skipped` → sucesso. Tratar `cancelled` como falha é de propósito (o ponto só tem 3 cores); difere de `stateOf` (`pipelines.store.ts:20`), que guarda `cancelled` à parte na tela de pipelines;
   - resultado: qualquer falha → `Failure`; senão qualquer pendente → `Pending`; senão qualquer sucesso → `Success`; nada → `None`.
5. Falha de **uma** das duas consultas de um PR (403 sem escopo, 404, rede) conta como "sem informação daquela fonte", como já é feito em `pull` (`github.rs`, comentário "Sem permissão para checks" em `pull`): não derruba a lista. Só a chamada de PRs (passo 1) propaga erro.
6. Ordem do resultado: a do GitHub (mais recente primeiro). Mais de um PR pode ter o mesmo `head_sha`; todos entram.

Trait (`forge.rs`): `Forge::pr_heads(&self, owner: &str, repo: &str) -> Result<Vec<PrHead>, AppError>` com **corpo padrão `Ok(Vec::new())`**, para os adaptadores de GitLab continuarem compilando sem selo. `impl Forge for GitHub` sobrescreve delegando a `GitHub::pr_heads`.

Comando IPC: `forge_pr_heads(repo: u32) -> Vec<PrHead>` em `src-tauri/src/commands.rs`, ao lado de `forge_pulls`, registrado no `generate_handler!`. O nome tem o prefixo `forge_` como todos os outros (a spec original diz `pr_heads(repo)`; é o mesmo contrato). Sem conta ou sem remoto GitHub o comando devolve o erro normal de `repo_github`/`forge_for`; **a interface não chama o comando nesses casos** e engole qualquer erro dele (selo é enfeite, nunca mostra erro).

IPC tipado: acrescentar `forge_pr_heads: { args: R; result: PrHead[] }` em `ipc.service.ts`, depois de `forge_pulls`.

Interface (arquivos novos, tudo em português nos textos):

- `ui/src/app/core/forge/pr-heads.ts`: lógica pura, testada com vitest.
  - `mergeCi(states: readonly CiState[]): CiState` com falha > pendente > sucesso > nenhum (usada quando vários PRs apontam para o mesmo commit e para o texto do selo).
  - `headsBySha(heads: readonly PrHead[]): ReadonlyMap<string, PrHead[]>` (agrupa por `head_sha`).
  - `badgeOf(head: PrHead): { label: string; ci: CiState; title: string; aria: string }`: `label = '#123'`; `title`/`aria` em português ("PR #123 aberto, CI passou" / "…CI falhou" / "…CI em andamento" / "…sem CI"; rascunho: "PR #123 (rascunho)…").
  - `shouldRefresh(...)`: decide o limite de frequência (ver abaixo), pura e com relógio injetado.
- `ui/src/app/core/forge/pr-heads.store.ts`: `PrHeadsStore` (`providedIn: 'root'`, mesmo molde de `PullsStore`). Expõe `bySha: Signal<ReadonlyMap<string, PrHead[]>>`. Só carrega com `store.forge()` e `store.account()` definidos e com o grafo na tela. O grafo (`<app-graph-view>`, `app.html:515`) está no `@default` do `@switch (store.view())` (`app.html:481`), ou seja, aparece em qualquer view sem página própria; por isso o portão **não** usa `store.view()`: a `GraphView` chama `heads.attach()` no construtor e a função devolvida no `DestroyRef`, e o store mantém um contador `active` (carrega só com `active() > 0`). Mantém o mapa anterior enquanto recarrega (sem piscar). Erro → mantém o mapa anterior, nunca `store.error`. Trocar de repositório limpa o mapa.
- `graph-view.html/.ts/.css`: depois das pílulas de ref de cada linha, `@for (head of heads.bySha().get(row.id) ?? [])` desenha `<button class="pr-badge">#123 <span class="ci-dot" ...></span></button>`. Clique chama `openUrl(head.url)` (só `https://`) com `stopPropagation()` para não selecionar a linha. Cores: `--success` / `--danger` / `--warning` e cinza (`--text-dim`) para `none`; o ponto tem também forma/texto acessível (`aria-label`), não depende só de cor.

Atualização: ao subir `store.graphVersion()` (fetch, commit, checkout), mais um temporizador de 60 s **só enquanto algum selo estiver pendente**, com o limite: no máximo uma carga a cada 20 s por repositório (a mais recente dentro da janela é adiada, não perdida) e nenhuma carga com a janela escondida (`document.hidden`). Trocar de repositório ignora o limite.

### Casos de borda

- Sem conta / sem remoto GitHub / host não GitHub: a interface não chama o comando; mapa vazio; nenhum erro na tela.
- Token revogado (401) ou sem acesso (403/404 na lista de PRs): comando devolve erro; o store engole e mantém o mapa anterior (ou vazio).
- Rate limit: mesmo tratamento; a próxima tentativa respeita o limite de 20 s.
- Repositório sem PR aberto: lista vazia, sem selo.
- Commit sem status e sem check runs: `CiState::None` (ponto cinza, "sem CI"). Status combinado com `total_count == 0` não vira pendente.
- Check run em fila (`queued`) ou rodando (`in_progress`): pendente. Concluído com `cancelled`/`timed_out`: falha.
- Vários PRs com o mesmo `head_sha` (PR para duas bases, branches empilhadas no mesmo commit): um selo por PR, na ordem da API.
- PR de fork: o `head.sha` pode não existir no repositório local; nenhum nó casa, nenhum selo. Sem erro.
- `head_sha` vindo da API é validado como 40 ou 64 caracteres hexadecimais antes de entrar no caminho da requisição (SHA-256 também); fora disso o PR é ignorado.
- Mais de 30 PRs abertos: só os 30 mais recentes recebem CI; os outros são omitidos do resultado (não aparecem com ponto cinza falso).
- Rascunho (`draft`): selo igual, com "(rascunho)" no `title`/`aria`.
- Commit selecionado, HEAD e linha WIP: o selo não muda nada neles; a linha WIP não tem selo.
- Rolagem virtual: o selo existe só nas linhas desenhadas (DOM só do que está visível); o mapa é por SHA, então não depende de página carregada.
- Dois cliques/duplos cliques no selo não trocam de branch: `stopPropagation` e o `dblclick` fica só nas pílulas.
- Resposta com `url` que não comece com `https://`: o clique não faz nada.
- Fora do escopo, confirmado: CI de commits que não são topo de PR; GitLab; branches sem PR.

### Lista final de testes

Rust (`crates/arauto-forge/src/pr_heads.rs`, módulo `tests`, `wiremock`):

1. `pr_heads_combines_checks_and_status_per_pr`: dois PRs abertos; PR 1 com check run `success` e status `success` → `Success`; PR 2 com check run `failure` e status `success` → `Failure`; confere `number`, `head_sha`, `url`, `draft`.
2. `pr_heads_pending_when_check_running_and_none_failed`.
3. `pr_heads_failure_beats_pending` (um check falhou, outro ainda roda → `Failure`).
4. `pr_heads_status_without_contexts_is_none` (`total_count: 0`, `state: pending`, sem check runs → `None`).
5. `pr_heads_tolerates_missing_checks_scope` (check-runs 403 → o resultado vem com o status; os dois 403 → `None`; a lista não falha).
6. `pr_heads_keeps_only_most_recent_30` (35 PRs → 30 resultados, e só 30×2 chamadas feitas; `expect(..)` do wiremock confere).
7. `pr_heads_ignores_invalid_sha` (sha com `../` não gera requisição).
8. `pr_heads_lists_open_only_and_propagates_list_error` (`state=open` na query; 401 na lista → `ErrorCode::Auth`).
9. `pr_heads_two_prs_same_sha_both_returned`.
10. Unitários puros de `combine_ci` (tabela: vazio, só sucesso, neutral/skipped, falha+pendente, cancelled, timed_out, queued).
11. `src-tauri/src/commands.rs` (módulo `tests`, reaproveitando o `FakeForge` do S00): `pr_heads` sem sobrescrita devolve lista vazia (corpo padrão); o teste `the_trait_reaches_the_github_implementation` (em `pr_heads.rs`) prova que o `GitHub` sobrescreve.
12. Cada novo tipo exportado pelo `ts-rs` gera `CiState.ts` e `PrHead.ts` (o `cargo test` regrava os bindings).

Interface (vitest, `*.spec.ts` ao lado):

13. `pr-heads.spec.ts`: `mergeCi` (falha > pendente > sucesso > nenhum, em todas as combinações relevantes; lista vazia → `none`).
14. `pr-heads.spec.ts`: `headsBySha` agrupa dois PRs do mesmo commit e ignora nada além de agrupar.
15. `pr-heads.spec.ts`: `badgeOf` → texto `#123`, `title`/`aria` em português para cada estado e para rascunho.
16. `pr-heads.spec.ts`: `shouldRefresh` (primeira carga passa; dentro de 20 s adia; após 20 s passa; troca de repositório passa; janela escondida não passa).
17. `pr-heads.store.spec.ts`: sem conta ou sem forge → o IPC não é chamado e o mapa fica vazio, sem erro (critério "sem conta, nenhum selo"); com conta e forge, o mapa é preenchido; erro do IPC mantém o mapa anterior e não escreve em `store.error`.

Critérios de aceite → testes: "branch com PR aberto e CI passando mostra `#n` e ponto verde" → 1, 15, 17; "sem conta: nenhum selo, nenhum erro" → 17.

### Arquivos (lista final)

- Novo `crates/arauto-forge/src/pr_heads.rs`; acréscimos em `crates/arauto-forge/src/types.rs` (`CiState`, `PrHead`) e `lib.rs` (`mod pr_heads;`). acréscimo em `forge.rs` (método com corpo padrão e a delegação no `impl Forge for GitHub`).
- `crates/arauto-forge/Cargo.toml` (+ `Cargo.lock`): `futures-util` como dependência direta. Já está no `Cargo.lock` por transitiva, então não entra crate novo. (`tokio::sync::Semaphore` não dispensa: juntar uma lista de futuros que emprestam `&self` pede `join_all`.)
- `src-tauri/src/commands.rs`: `forge_pr_heads` (via `repo_client`, sem citar `GitHub`) + linha no `generate_handler!` + o teste 11.
- `ui/src/app/core/ipc/ipc.service.ts` (uma linha) e bindings novos `CiState.ts`, `PrHead.ts`.
- Novos `ui/src/app/core/forge/pr-heads.ts`, `pr-heads.spec.ts`, `pr-heads.store.ts`, `pr-heads.store.spec.ts`.
- `ui/src/app/features/graph/graph-view.{ts,html,css}`. `graph-painter.ts` não muda.

### Dúvidas para o chat principal

1. **Desvio do teste escrito na spec original (decidir).** O original pede um vitest que **combine estados de checks** num só (falha > pendente > sucesso). Aqui a combinação de status + check runs é feita no **Rust** (testes 1–5 e 10), porque só lá existem os dados brutos e o `Escopo` pede um único `ci_state` por cabeça. O vitest de `mergeCi` (teste 13) cobre outra coisa: vários PRs no mesmo commit. Se preferirem a combinação na interface, `PrHead` passa a carregar `checks: Vec<Check>` + `status_state`.
2. **Status combinado + check runs.** O contrato original cita só "combined status", mas Actions não aparece nele. Incluí as duas fontes (2 chamadas por PR, no máximo 30 PRs; o cache por ETag do S14 reaproveita o que não mudou).
3. **Nome do comando**: `forge_pr_heads` no lugar de `pr_heads`, por coerência com o prefixo dos outros.

### Resultado da implementação

- Os testes 1–11 e 13–17 existem e passam (nomes em `pr_heads.rs`, `pr-heads.spec.ts`, `pr-heads.store.spec.ts`). O `refreshDelay` do teste 16 substitui o `shouldRefresh` previsto, devolvendo os ms de espera.
- `pr_heads.rs` declara as próprias structs de leitura (`ListedPull`, `CombinedStatus`, `CheckRuns`), sem tocar em `github.rs`.
- Limite da API (S14): as consultas passam pelo mesmo `send`, então 304 não gasta limite; em limite, cada consulta espera/repete conforme a `RetryPolicy` do cliente e o aviso da barra de status sai como nas outras telas. Sub-consulta que falha vira "sem informação daquela fonte"; a interface é só enfeite e nunca trava nada à espera.
- Teste 12 (bindings): `CiState.ts` e `PrHead.ts` gerados pelo `cargo test`.
- Os testes de lógica pura e Rust falharam pelo motivo certo antes da implementação. Os três primeiros do `PrHeadsStore` passaram de primeira (o esqueleto já tinha o comportamento); depois da revisão entraram dois testes que falharam antes da correção: janela escondida (recarrega quando volta a ficar visível) e cargas sobrepostas (uma só em andamento; o que chega durante ela roda uma vez depois).
