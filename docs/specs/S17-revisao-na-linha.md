# S17: Revisão de código com comentários na linha

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 2 | Sonnet | S00 |

Branch: `etapa/revisao-na-linha`. Regras e definição de pronto em [README](README.md).

## Objetivo

Comentar numa linha do diff do PR, sugerir alteração e responder conversas.

## Estado atual

- Revisão geral (aprovar, pedir mudanças) existe (`github.rs:767`); diff de PR em `features/pulls/`.

## Escopo

- Ler comentários de revisão (`/pulls/{n}/comments`) e ancorar por `path` + `line` + `side` no diff.
- Clicar no número da linha abre caixa de comentário; "Sugerir alteração" preenche um bloco ```suggestion.
- Comentários pendentes viram uma revisão só ao enviar (aprovar, comentar, pedir mudanças).
- Responder e marcar conversa como resolvida (GraphQL `resolveReviewThread`).

**Fora do escopo:**

- Aplicar sugestão localmente.

## Contrato

Tipos `ReviewComment`, `ReviewThread`; comandos `pull_review_threads`, `pull_review_submit(comments, event, body)`, `pull_reply`, `pull_resolve_thread`.

## Critérios de aceite

- Comentário enviado aparece ancorado na linha certa depois de recarregar.
- Comentário em linha que saiu do diff aparece como "desatualizado".

## Testes que vêm primeiro

- `wiremock`: criação de revisão com vários comentários num POST; resposta; resolver thread.
- vitest: mapeamento linha do diff → (path, line, side), incluindo linhas removidas e hunks múltiplos.

## Arquivos

- crates/arauto-forge/src/github.rs, types.rs
- src-tauri/src/commands.rs
- ui/src/app/features/pulls/
- ui/src/app/features/diff/diff-view.* (só a âncora clicável)

## Detalhamento do agente

> Escrito em 2026-12-17 com o `main` em `913ffc4`, **antes** do S00 chegar. Onde a spec dele manda e o código ainda não existe, está marcado **(S00)**. Ao receber "continue", conferir de novo cada ponto marcado contra o `main` real.

### Estado atual conferido

- **Revisão geral:** `GitHub::review` (`crates/arauto-forge/src/github.rs:767`) faz `POST /pulls/{n}/reviews` com `{event, body}` (struct `Review`, `github.rs:360`; corpo vazio é omitido). Não envia `commit_id` nem `comments`. O comando é `forge_pull_review` (`src-tauri/src/commands.rs:1278`) e o tipo é `ReviewEvent` (`types.rs:204`: `approve | request_changes | comment`). **Fica como está**: a revisão sem comentário na linha continua por ele.
- **Leitura de PR:** `GitHub::pull` (`github.rs:573`) lê `/pulls/{n}/reviews` e `/issues/{n}/comments` (conversa geral). Não lê comentários de linha. `PrDetails.head_sha` já existe e chega à interface em `PullView.head_sha` (`commands.rs:1114`).
- **Diff do PR:** `pr_file_diff` (`commands.rs:1138`) monta um `FileDiff` com `path` = nome novo do arquivo e `DiffLine { kind, text, old_no, new_no }`. Sem `patch` (binário ou grande), o arquivo vem `binary` e sem hunks: **não dá para comentar**.
- **HTTP:** `request`/`send` (`github.rs:837`, `845`) só montam `{api}{path}`. Não há GraphQL em lugar nenhum do código (`grep graphql` só acha o plano). `ApiError` (`github.rs:377`) só lê `message`, então um 422 do GitHub perde o detalhe (`errors[]`).
- **Interface:** `app-diff-view` (`diff-view.ts`, `diff-view.html`) mostra `old_no`/`new_no` em células sem ação. `pulls-page.html:222-240` renderiza `<app-diff-view [diff]="f" />` por arquivo na aba "Alterações"; `PullsStore` (`core/forge/pulls.store.ts:43`) tem `detail` (resource), `act()` e `review()`; `ipc.service.ts:158` tem `forge_pull_review`.
- **Convenção de nomes:** todos os comandos de forge têm prefixo `forge_` (`commands.rs:104-133`).

### Decisões

1. **Leitura por GraphQL, escrita por REST (desvio do texto do Escopo).** O REST `/pulls/{n}/comments` não diz se a conversa está resolvida nem dá o id (`node_id` da *thread*) que o `resolveReviewThread` exige. A query `reviewThreads` devolve os dois e já agrupa as respostas por conversa, em uma chamada só. Escrita: `POST /pulls/{n}/reviews` com `comments[]` (vários comentários num POST só) e `POST /pulls/{n}/comments/{id}/replies`; resolver: mutation GraphQL.
2. **Nomes dos comandos IPC com prefixo `forge_`**, pela convenção acima: `forge_pull_threads`, `forge_pull_review_submit`, `forge_pull_reply`, `forge_pull_resolve`. A spec original diz `pull_review_threads` etc.; os nomes só mudam de forma, o contrato é o mesmo.
3. **Comentários pendentes ficam na interface**, em memória, por PR (`PullsStore`), não como "revisão pendente" do GitHub. Só viram requisição no envio. Fechar o app descarta o rascunho (risco anotado).
4. **`commit_id = head_sha` do PR carregado.** O comentário nasce ancorado no commit que o revisor viu; se chegou commit novo, o GitHub recusa com 422 e a mensagem manda recarregar.
5. **Threads em chamada própria**, fora de `forge_pull`: se o token não tiver acesso ao GraphQL, o PR abre igual e só os comentários na linha ficam de fora, com aviso.
6. **Lado do diff:** `enum DiffSide { Left, Right }` (IPC `left|right`; REST/GraphQL `LEFT|RIGHT`). Linha adicionada ou de contexto → `Right` com `new_no`. Linha removida → `Left` com `old_no`. `no_newline` não é comentável. (Contexto vai em `Right`; o GitHub aceita os dois lados.)
7. **Reabrir conversa** (`unresolveReviewThread`) entra junto, pelo mesmo comando com `resolved: bool`. Sem isso, um clique errado em "Resolver" não tem desfazer no app.
8. **Vários trechos (`start_line`)**: só leitura. A criação na interface é de uma linha; a conversa de várias linhas aparece ancorada na última.

### Contrato final

**`types.rs`** (todos com `#[ts(export)]`; ids `u64` com `#[ts(type = "number")]`, como `PipelineRun`, `types.rs:319`):

```rust
pub enum DiffSide { Left, Right }                       // serde snake_case

pub struct ReviewComment {                              // Serialize
    pub id: u64,            // databaseId; é o que o endpoint de resposta usa
    pub author: String,     // "" se a conta foi apagada
    pub body: String,
    pub created_at: String,
    pub url: String,        // abre no GitHub
    pub diff_hunk: String,  // trecho de código do comentário (útil nos desatualizados)
}

pub struct ReviewThread {                               // Serialize
    pub id: String,         // id GraphQL da thread, para resolver
    pub path: String,
    pub side: DiffSide,
    pub line: Option<u32>,          // None quando o comentário saiu do diff
    pub original_line: Option<u32>, // linha de quando foi escrito
    pub start_line: Option<u32>,
    pub resolved: bool,
    pub outdated: bool,
    pub resolved_by: Option<String>,
    pub can_resolve: bool,          // viewerCanResolve / viewerCanUnresolve
    pub comments: Vec<ReviewComment>, // a primeira é a raiz; ordem cronológica
}

pub struct NewReviewComment {                           // Deserialize + TS
    pub path: String, pub line: u32, pub side: DiffSide, pub body: String,
}
```

**Forge (`github.rs`)**, métodos novos de `GitHub`, **(S00)** também na trait `Forge` com corpo padrão que devolve `AppError::new(ErrorCode::Forge, "Este provedor ainda não suporta comentários na linha")`, para o `FakeForge` do S00 e os adaptadores de GitLab não quebrarem:

- `review_threads(owner, repo, number) -> Vec<ReviewThread>`: GraphQL, páginas de 100 conversas (até 10 páginas) e até 100 comentários por conversa.
- `review_submit(owner, repo, number, head_sha, comments: &[NewReviewComment], event, body) -> ()`: um POST `/pulls/{n}/reviews` com `{commit_id, event, body?, comments:[{path,line,side,body}]}`.
- `review_reply(owner, repo, number, comment_id: u64, body) -> ()`: `POST /pulls/{n}/comments/{id}/replies`.
- `review_resolve(thread_id, resolved: bool) -> ()`: mutation `resolveReviewThread`/`unresolveReviewThread`.
- Internos: `graphql_url()` (`{api}/graphql`; se `api` termina em `/api/v3`, vira `.../api/graphql`), `graphql::<T>(query, variables)` e `send` refatorado para um `send_to(url, ...)` sem mudar a assinatura pública; `ApiError` passa a ler `errors[]` e junta os detalhes à mensagem.

**`commands.rs`** (acréscimos; **(S00)** os comandos usam `forge_for`/a trait, não `GitHub`):

| Comando | Argumentos | Resultado |
| --- | --- | --- |
| `forge_pull_threads` | `repo, number` | `ReviewThread[]` |
| `forge_pull_review_submit` | `repo, number, head_sha, comments, event, body` | `()` |
| `forge_pull_reply` | `repo, number, comment_id, body` | `()` |
| `forge_pull_resolve` | `repo, thread_id, resolved` | `()` |

**Interface:**

- `features/pulls/review-anchor.ts` (lógica pura, com `review-anchor.spec.ts`): `anchorOf(path, line)`, `lineKey(hunk, line)`, `annexByLine(file, threads, drafts)` (agrupa o que vai embaixo de cada linha e separa os desatualizados), `suggestionBlock(text)`, `draftKey`.
- `diff-view`: `anchors = input(false)` (só no modo unificado), `anchor = output<{ hunk, line }>()` ao clicar no número da linha (botão acessível, só em `add`/`del`/`context`), e `annex = input<TemplateRef<LineRef> | undefined>()` renderizado numa `<tr>` logo abaixo da linha. É um pouco mais que "só a âncora clicável": sem esse slot os comentários não teriam onde aparecer sem duplicar o diff. Nada muda quando `anchors` é falso (stage/unstage seguem iguais).
- `PullsStore`: `threads` (resource), `drafts` (mapa por número de PR, em memória), `addDraft/editDraft/removeDraft`, `reply`, `resolve`, `submitReview(number, headSha, event, body)`.
- `pulls-page`: caixa de comentário abaixo da linha clicada, botão "Sugerir alteração", lista de rascunhos com contador, e os botões Aprovar/Pedir alterações/Comentar passam a enviar os rascunhos junto. Sem rascunho, comportamento de hoje.
- `ipc.service.ts`: quatro entradas novas, só acréscimo.

### Casos de borda

- **Revisão vazia** (evento `comment`, sem corpo e sem comentários): erro "Revisão vazia" sem chamar a API. `approve` sem corpo é válido (como hoje).
- **Comentário inválido** (corpo em branco, `path` vazio, `line == 0`): erro antes de qualquer requisição, nomeando qual falhou.
- **`head_sha` vazio:** erro de validação.
- **422** (linha fora do diff, PR com commit novo): mensagem do GitHub com o detalhe de `errors[]`, ação "Recarregue o PR: ele pode ter recebido commits novos". Rascunhos **não** são apagados na falha.
- **Revisão pendente no GitHub** (422 "one pending review"): mensagem própria mandando enviar ou descartar a pendente no GitHub.
- **GraphQL com 200 e `errors`:** `NOT_FOUND`/`FORBIDDEN`/`INSUFFICIENT_SCOPES` → `Auth`; `RATE_LIMITED` → o texto de limite que o REST já usa; o resto → `Forge` com a mensagem.
- **Autor apagado** (`author: null`): `""`, a interface mostra "conta removida".
- **Conversa desatualizada** (`isOutdated`, `line == null`): vai para o bloco "Comentários desatualizados" do arquivo, com `original_line` e o `diff_hunk`; nunca some e não aceita novo comentário na linha, mas aceita resposta e resolver.
- **Âncora não achada num PR não desatualizado** (arquivo sem `patch`, renomeado, linha fora dos hunks carregados): cai no mesmo bloco do arquivo; se o arquivo nem está na lista, num bloco "Outros comentários" no fim da aba.
- **Conversa resolvida:** recolhida por padrão, com "Reabrir" se `can_resolve`.
- **Mesma linha** com rascunho e conversa existente: os dois aparecem, conversa primeiro.
- **Linhas do lado `Left`** (removidas): comentário vale; **sugestão não** (o botão some, já que sugerir mexe no lado novo).
- **Sugestão:** bloco ```suggestion com o texto atual da linha; se o texto tiver ```, a cerca ganha mais um acento grave que a maior sequência dele.
- **Modo dividido (`split`)**: sem âncoras. O PR usa o modo unificado.
- **Troca de PR:** cada PR tem seus rascunhos; trocar de aba ou de PR não perde. Recarregar o PR depois do envio zera só os rascunhos do PR enviado.
- **Caminhos e ids:** `owner`/`repo` passam por `segment` (`github.rs:880`); `thread_id` precisa ser não vazio e só com `[A-Za-z0-9_=-]` (vai como variável GraphQL, nunca concatenado à query); `comment_id > 0`.
- **Token no log:** nada novo registra a requisição; os testes de vazamento existentes (`maps_errors_without_leaking_token`) continuam valendo e ganham um caso para o GraphQL.

### Lista final de testes (escritos antes, vistos falhar)

**Rust, `wiremock`, no `mod tests` de `github.rs`:**

1. `review_submit_sends_all_comments_in_one_post`: dois comentários (um `Right`, um `Left`) saem num único `POST /repos/octo/app/pulls/9/reviews` (`.expect(1)`), corpo igual a `{commit_id, event:"COMMENT", body, comments:[…LEFT/RIGHT em maiúsculas…]}`.
2. `review_submit_omits_empty_body_and_approves`: `APPROVE` sem corpo nem comentários não manda `body` nem `comments`.
3. `review_submit_validates_before_calling`: revisão vazia, comentário em branco, `line = 0`, `head_sha` vazio → erro e `.expect(0)` no servidor.
4. `review_submit_surfaces_422_detail`: 422 com `errors[]` → mensagem com o detalhe e a ação de recarregar; 422 de revisão pendente → mensagem própria.
5. `review_reply_posts_to_replies_endpoint`: `POST …/pulls/9/comments/55/replies` com `{body}`; corpo em branco e `comment_id = 0` recusados sem requisição.
6. `review_resolve_sends_mutation_variables`: `POST /graphql` com `resolveReviewThread` e `variables.threadId`; com `resolved=false`, `unresolveReviewThread`; `thread_id` inválido recusado.
7. `review_threads_maps_fields_and_pages`: duas páginas (`hasNextPage` → segunda chamada com `after`), campos mapeados (`resolved`, `outdated`, `line = null` → `original_line`, `LEFT/RIGHT`, autor nulo → `""`, ordem das respostas).
8. `graphql_errors_with_200_are_mapped`: `NOT_FOUND`/`FORBIDDEN` → `Auth`, `RATE_LIMITED` → texto de limite, outro → `Forge`; token não aparece na mensagem.
9. `graphql_url_for_github_com_and_ghes`: `https://api.github.com` → `/graphql`, `https://ghe.corp/api/v3` → `https://ghe.corp/api/graphql`, URL do servidor falso → `/graphql`.
10. `error_details_are_appended`: um 4xx REST com `errors[]` junta o detalhe; sem `errors`, a mensagem é a de hoje (testes atuais intactos).

**Rust, `commands.rs`:** se sobrar lógica pura no comando (nenhuma prevista), ganha teste; o comando é só a ponte.

**Rust, S00:** um teste na trait: o `FakeForge` sem implementar os métodos novos devolve o erro "ainda não suporta" (prova o corpo padrão).

**vitest, `review-anchor.spec.ts`:**

11. `anchorOf`: `add` → `Right/new_no`; `del` → `Left/old_no`; `context` → `Right/new_no`; `no_newline` → `undefined`.
12. Hunks múltiplos: a mesma numeração em hunks diferentes não se confunde (chave inclui o hunk); linha de contexto com `old_no ≠ new_no` ancora pelo `new_no`.
13. `annexByLine`: conversa `Right` cai na linha `add`/`context` certa; `Left` na linha `del`; sem `Left`↔`Right` trocados quando `old_no == new_no`.
14. Desatualizada (`line = null`) e âncora não achada → bloco do arquivo; arquivo ausente → "outros".
15. Conversa e rascunho na mesma linha: ordem conversa → rascunho.
16. `suggestionBlock`: texto simples; texto com ``` → cerca de 4; linha vazia.
17. Rascunhos: adicionar, editar, remover, chave única por `(path, line, side)`, isolamento por PR.

**vitest, `pulls.store.spec.ts`:** `submitReview` chama `forge_pull_review_submit` com todos os rascunhos do PR e os limpa só em sucesso; em falha mantém.

**Interface, vitest com `TestBed`** para o `diff-view`: `anchors=false` não renderiza botões na numeração (stage/unstage intactos); `anchors=true` emite `anchor` com `{hunk, line}` e não oferece âncora em `no_newline`.

### Arquivos (além da lista da spec)

Dentro da lista: `github.rs`, `types.rs`, `commands.rs`, `features/pulls/` (novos `review-anchor.ts` e `.spec.ts`, mudanças em `pulls-page.*`), `diff-view.*`.
Fora da lista, com motivo: `crates/arauto-forge/src/forge.rs` e `lib.rs` **(S00)** (trait ganha 4 métodos com corpo padrão; `lib.rs` reexporta os tipos novos, que vêm por `pub use types::*`), `ui/src/app/core/forge/pulls.store.ts` e `pulls.store.spec.ts` (estado dos rascunhos e chamadas), `ui/src/app/core/ipc/ipc.service.ts` e `bindings/` (acréscimos previstos no README).

### Pontos a rever com o S00 no `main` ("continue")

- Como a trait foi feita: `async fn` em trait não é compatível com `Box<dyn Forge>`; ver se o S00 usou `async_trait`, enum ou outra saída, e escrever os métodos novos no mesmo estilo.
- Se `Capabilities` é construída por literal em algum teste: decidir se entra `inline_review: bool` (hoje não entra; o painel de PRs só existe para GitHub). O S20 (GitLab) pode precisar.
- Nome real do helper que resolve conta e repositório (`repo_github` hoje, `commands.rs:1039`).

### Ajustes feitos na implementação (revisão contra o `main` com S00 a S16)

- A trait usa `#[async_trait]` (`forge.rs`); os quatro métodos novos têm corpo padrão "este provedor ainda não suporta comentários na linha", no mesmo padrão do `set_auto_merge` do S16. `Capabilities` não ganhou campo.
- `review_submit` recebe um `NewReview { head_sha, event, body, comments }` (tipo novo, com binding) em vez de quatro argumentos soltos; o comando IPC é `forge_pull_review_submit(repo, number, review)`.
- O GraphQL do S16 (`graphql_url`, `raw_url`) foi reaproveitado: `graphql` virou um invólucro de `graphql_data`, que devolve `data` e aceita o tradutor de erro de cada uso. Escritas e leituras GraphQL nunca repetem em limite de requisições (são POST).
- `ApiError` agora junta `errors[]` à mensagem (só quando existem).
- O teste de componente do `diff-view` com `TestBed` não foi escrito: a regra do README manda tirar a lógica do componente para `.ts` puro, e o mapeamento linha → âncora está em `review-anchor.ts` (coberto em `review-anchor.spec.ts`). O `PullsStore` ganhou testes com `IpcService` e `RepoStore` falsos.
- Os auxiliares de rascunho (`ReviewDraft`, `draftKey`, `upsertDraft`, `removeDraft`) ficam em `core/forge/pulls.store.ts`, para `core` não depender de `features`; `review-anchor.ts` só importa o tipo.
- As conversas só são lidas com a aba "Alterações" aberta, para não gastar GraphQL à toa (S14).
