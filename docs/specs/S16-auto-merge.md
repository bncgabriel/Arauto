# S16: Auto-merge de PR

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F3 | 2 | Sonnet | S00 |

Branch: `etapa/auto-merge`. Regras e definição de pronto em [README](README.md).

## Objetivo

Ligar e desligar o merge automático de um PR quando os checks passarem.

## Estado atual

- Merge manual em `crates/arauto-forge/src/github.rs:789`.

## Escopo

- GitHub: mutações GraphQL `enablePullRequestAutoMerge` e `disablePullRequestAutoMerge` (precisa do node id do PR) com o método escolhido.
- `Capabilities.auto_merge` controla a exibição; repositório sem auto-merge habilitado mostra o motivo.
- Detalhe do PR mostra "Merge automático ligado por X".

**Fora do escopo:**

- GitLab (vai junto com S20).

## Contrato

Comandos `pull_auto_merge(repo, number, method | null)`; `PullRequest` ganha `auto_merge: Option<AutoMerge>`.

## Critérios de aceite

- Ligar auto-merge mostra o estado ligado; desligar remove.
- Erro de repositório sem a opção vira mensagem em português.

## Testes que vêm primeiro

- `wiremock` para o endpoint GraphQL: corpo da mutação, sucesso e erro `UNPROCESSABLE`.

## Arquivos

- crates/arauto-forge/src/github.rs
- src-tauri/src/commands.rs
- ui/src/app/features/pulls/

## Detalhamento do agente

### Como ficou (diferenças para o plano abaixo)

- A interface também esconde "Ligar o merge automático" quando `mergeable_state === 'clean'` (o botão de merge é a ação certa; o GitHub recusaria).
- `RATE_LIMITED` no corpo do GraphQL vira a mensagem de limite de requisições (não chama o aviso da barra de status do S14, que só vê respostas HTTP).
- O bloco do merge automático fica depois do botão de merge, não acima.
- `raw` virou um invólucro de `raw_url(method, url, ...)`, extraído sem mudar o comportamento do S14.
- `PullsStore` ganhou `capabilities` (recurso sobre `forge_capabilities`) e `setAutoMerge`, que recarrega o detalhe também quando a chamada falha (decisão 2).
- Testes além da lista: `unknown_unprocessable_keeps_the_github_text` e `rate_limited_graphql_error_is_the_limit_message`.
- Os trechos em inglês do mapa de erros vêm de memória, não foram conferidos na API real; o texto original do GitHub fica no fim quando nada casa.

### Revisão contra o main com S00, S13 e S14 (depois do "continue")

- A trait `Forge` já existe em `crates/arauto-forge/src/forge.rs:15` com `#[async_trait]`; `impl Forge for GitHub` delega a `GitHub::<método>`. `set_auto_merge` entra no mesmo molde, com implementação padrão no corpo da trait. O `FakeForge` de `src-tauri/src/commands.rs:1141` não precisa mudar e serve para testar a implementação padrão.
- O helper dos comandos chama-se `repo_client` (`commands.rs:1679`), não `repo_github`. `forge_pull_merge` está em `commands.rs:1982`; o novo comando entra logo depois e no `generate_handler!` depois de `forge_pull_merge` (`commands.rs:154`).
- `forge_capabilities` existe (`commands.rs:1733`, `ipc.service.ts:202`) e `Capabilities.auto_merge` é `true` para GitHub, GHE.com e GHES; a interface ainda não o usa: `PullsStore` ganha um `resource` que o chama.
- S14 mudou o transporte: todas as chamadas passam por `GitHub::raw` (`github.rs:~960`), que trata limite de requisições (leituras repetem; `POST` nunca) e avisa a barra de status. A mutação GraphQL **passa por `raw`** (por isso `raw` ganha uma variante com URL completa, já que a URL do GraphQL difere da base REST) e fica fora do cache (só `GET` é guardado). Limite estourado dentro do corpo (`errors[].type = "RATE_LIMITED"`) vira o mesmo erro de limite do GitHub.
- Base da API vem de `api_base_for_host` (`detect.rs:78`): `https://api.github.com`, `https://api.SUB.ghe.com`, `https://HOST/api/v3`. URL do GraphQL: base terminada em `/api/v3` → `/api/graphql`; qualquer outra → base + `/graphql` (cobre github.com, GHE.com e os testes).
- O `GET` do `node_id` usa `request`, logo entra no cache por ETag quando há conta; o `node_id` de um PR não muda, então isso é seguro.
- O teste do item 12 fica em `commands.rs` (módulo `tests`), usando o `FakeForge` que já existe.


Conferido contra o `main` em `913ffc4` (sem S00). Onde a spec depende do S00, ela conta com o que `S00-trait-forge.md` promete e será revisada contra o código real depois do merge dele.

### Estado atual conferido

- Merge manual: `GitHub::merge` em `crates/arauto-forge/src/github.rs:789` (REST `PUT /pulls/{n}/merge`, depois apaga a branch). Comando `forge_pull_merge` em `src-tauri/src/commands.rs:1290`, registrado em `commands.rs:125`. Ponte da interface em `ui/src/app/core/ipc/ipc.service.ts:168`, ação em `ui/src/app/core/forge/pulls.store.ts:117`, botão em `ui/src/app/features/pulls/pulls-page.html:325-352`.
- **Não existe GraphQL no cliente.** `GitHub::send` (`github.rs:845`) só fala REST: monta `{api}{path}` e trata erro por status HTTP em `api_error` (`github.rs:923`). Uma mutação GraphQL responde **200 com `errors` no corpo**, então precisa de um método próprio (`graphql`) que olhe o corpo.
- URL da API: `GitHub::new` (`github.rs:383`) usa `https://api.github.com` ou `https://{host}/api/v3` (GHES). O GraphQL fica em `https://api.github.com/graphql` e `https://{host}/api/graphql`. Nos testes, `with_api(host, server.uri(), tok)` não tem `/api/v3`, então a URL sai de `api`: se termina em `/api/v3`, troca por `/api/graphql`; senão acrescenta `/graphql`.
- A resposta REST do PR **já traz** `node_id` e `auto_merge` (`{enabled_by:{login}, merge_method, ...}` ou `null`), tanto em `GET /pulls` quanto em `GET /pulls/{n}`. `ApiPull` (`github.rs:136`) hoje ignora os dois. Portanto: o estado (ligado/desligado, por quem, método) vem do REST, sem consulta GraphQL; o GraphQL só serve para as duas mutações. O `node_id` vem de um `GET /pulls/{n}` antes da mutação (uma ida a mais, mas sem depender de outra consulta GraphQL).
- `PullRequest` (`types.rs:58`) é montado só em `ApiPull::summary` (`github.rs:177`). `PullView.pr` (`commands.rs:1109`) reaproveita o `PullRequest`, então o campo novo chega ao detalhe sem mexer em `PullView`.
- `MergeMethod` (`types.rs:213`) já tem `Deserialize` e `TS`, serve de argumento do comando e do campo `AutoMerge.method`.
- Nomes de comando: o prefixo do módulo é `forge_pull_*` (`commands.rs:118-125`); `pull` sozinho já é o `git pull` (`commands.rs:104` e `:768`). **O comando da spec, `pull_auto_merge`, vira `forge_pull_auto_merge`** para não colidir nem fugir do padrão.
- `Capabilities.auto_merge` e `forge_capabilities(repo)` **não existem ainda**: chegam com o S00 (`S00-trait-forge.md`, "Escopo" e "Contrato").
- A interface mostra erro pelo `RepoStore.run` (`ui/src/app/core/repo/repo.store.ts:155`), que junta `message` e `action` do `AppError` num banner. Por isso o motivo "repositório sem auto-merge" pode ser só a mensagem em português do erro.

### Contrato final

Rust, `crates/arauto-forge/src/types.rs` (acréscimo; arquivo fora da lista da spec, justificado: é onde mora `PullRequest`):

```rust
/// Merge automático ligado num PR: acontece sozinho quando os checks passarem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct AutoMerge {
    /// Login de quem ligou (vazio se a conta foi apagada).
    pub enabled_by: String,
    pub method: MergeMethod,
}
// em PullRequest:
#[ts(optional)]
#[serde(skip_serializing_if = "Option::is_none")]
pub auto_merge: Option<AutoMerge>,
```

`github.rs`:

- `ApiPull` ganha `node_id: Option<String>` e `auto_merge: Option<ApiAutoMerge { enabled_by: Option<Login>, merge_method: String }>` (ambos `#[serde(default)]`). `summary()` preenche `PullRequest.auto_merge`; método desconhecido cai em `MergeMethod::Merge`.
- `pub async fn set_auto_merge(&self, owner, repo, number, method: Option<MergeMethod>) -> Result<(), AppError>`: `Some(m)` liga com `m`, `None` desliga. Passos: `GET {repo}/pulls/{number}` para o `node_id` (ausente é `ErrorCode::Forge`, "o GitHub não devolveu o identificador do PR"), depois `POST` no endpoint GraphQL com a mutação.
  - Ligar: `mutation($id: ID!, $method: PullRequestMergeMethod!) { enablePullRequestAutoMerge(input: {pullRequestId: $id, mergeMethod: $method}) { pullRequest { number autoMergeRequest { enabledBy { login } mergeMethod } } } }`, variáveis `{"id": "<node_id>", "method": "MERGE"|"SQUASH"|"REBASE"}`.
  - Desligar: `mutation($id: ID!) { disablePullRequestAutoMerge(input: {pullRequestId: $id}) { pullRequest { number } } }`, variável `{"id": "<node_id>"}`.
- Método privado `graphql<T>(query, variables)`: mesmos cabeçalhos de `send` (bearer, sem logar o token), status HTTP de erro passa por `api_error` como hoje (401 vira `Auth`, limite de requisições, etc.); status 2xx com `errors` não vazio vira erro pelo mapa abaixo; 2xx sem `errors` mas com `data` nulo vira `Forge` genérico.
- Mapa de erro GraphQL (função pura `auto_merge_error(kind, message) -> AppError`, testável sem rede). Casa pelo `type` e, dentro de `UNPROCESSABLE`, por trechos da `message` em inglês; o que não casar mantém a mensagem original do GitHub no fim:
  - `UNPROCESSABLE` com "auto merge is not allowed" → `Forge`: "Este repositório não permite merge automático", ação "Peça a quem administra para ligar \"Allow auto-merge\" em Configurações do repositório".
  - `UNPROCESSABLE` com "clean status" → `Forge`: "O PR já está pronto para merge, então não há o que esperar", ação "Faça o merge agora".
  - `UNPROCESSABLE` com "draft" → `Forge`: "Rascunho não aceita merge automático", ação "Marque o PR como pronto para revisão".
  - `UNPROCESSABLE` com "protected branch" (regras de proteção ausentes) → `Forge`: "A branch de destino não exige checks nem revisões, então o merge automático não se aplica", ação "Configure uma regra de proteção na branch de destino".
  - `UNPROCESSABLE` qualquer outro → `Forge`: "O GitHub não aceitou o merge automático: {message}".
  - `FORBIDDEN` / "Resource not accessible" → `Auth`: "O token não tem permissão para mudar este PR", ação "Gere um token com escrita em pull requests e conecte de novo".
  - `NOT_FOUND` → `Auth` como o REST (`api_error` 404).
  - Qualquer outro tipo → `Forge`: "O GitHub respondeu: {message}".
- `PullRequest.auto_merge` aparece na lista e no detalhe sem mudar nenhum teste existente (`pull_json` fica como está; os testes novos montam o próprio JSON).

`forge.rs` (S00): o método entra na trait com a assinatura `set_auto_merge(&self, owner, repo, number, method: Option<MergeMethod>) -> Result<(), AppError>`, na forma assíncrona que o S00 adotar (`async fn` nativo não é compatível com `dyn`; ele provavelmente usará `async_trait` ou futuros em `Box`), e com **implementação padrão** que devolve `Forge`/"Este provedor ainda não tem merge automático" (assim o `FakeForge` do S00 e o futuro GitLab, até o S20, continuam compilando). `impl Forge for GitHub` delega a `GitHub::set_auto_merge`.

`commands.rs`: acréscimo de `forge_pull_auto_merge(state, repo, number, method: Option<MergeMethod>) -> Result<()>`, no mesmo formato de `forge_pull_merge`, usando o auxiliar que o S00 deixar no lugar de `repo_github` (o comando não cita `GitHub`). Registrar depois de `forge_pull_merge` no `generate_handler!`.

Interface:

- `ipc.service.ts` (só acréscimo): `forge_pull_auto_merge: { args: R & { number: number; method: MergeMethod | null }; result: void }`.
- `PullsStore.setAutoMerge(pr, method | null)`: usa `act` (`pulls.store.ts:98`), que incrementa `version`; `detail` (`pulls.store.ts:82`) e `list` (`pulls.store.ts:54`) dependem de `version` e recarregam. Mesmo assim, `autoMergeView` lê sempre `pulls.detail.value().pr`, nunca `pulls.current()`, para não mostrar estado velho enquanto a lista recarrega.
- Lógica pura em novo `ui/src/app/features/pulls/auto-merge.ts`: `autoMergeView(pr, canAuto) -> { show, on, text, action }`. Regras: PR aberto e não rascunho e `canAuto` → mostra "Ligar merge automático" (com o método já escolhido no seletor); `pr.auto_merge` presente → mostra "Merge automático ligado por {login} ({método})" e o botão "Desligar", mesmo que `canAuto` seja falso ou o PR tenha virado rascunho; PR fechado ou já mesclado → nada.
- `pulls-page.html`: bloco novo dentro de `.merge` (`pulls-page.html:325`), logo acima do botão de merge. Rótulos do método reaproveitam `MERGE_LABEL`/o seletor existente. Textos em português.
- `canAuto` vem de `Capabilities.auto_merge` (S00, `forge_capabilities`). Se o S00 não entregar um recurso pronto na interface, `PullsStore` ganha um `resource` próprio que chama `forge_capabilities`.

### Decisões e casos de borda

1. **Motivo do repositório sem auto-merge:** reativo. `Capabilities.auto_merge` diz se o provedor tem o recurso; a configuração do repositório ("Allow auto-merge") só aparece em `GET /repos/{o}/{r}` (precisa de permissão de escrita) e custaria uma chamada a mais por detalhe. Ficamos com a mensagem em português do erro `UNPROCESSABLE`, mostrada no banner. Se o usuário quiser o aviso antes do clique, vira melhoria à parte.
2. Desligar quando já está desligado (ou ligar quando já está ligado): é corrida rara, porque o botão só aparece conforme `auto_merge` do detalhe. Se o GitHub responder `UNPROCESSABLE`, vale o mapa de erros como qualquer outro (aparece no banner) e o detalhe recarrega, mostrando o estado real. Sem tratamento especial e sem teste próprio. Não verificado: o que o GitHub faz ao ligar de novo com outro método.
3. `node_id` ausente em GHES antigo → erro `Forge` claro, sem pânico e sem chamada GraphQL.
4. `owner`/`repo` passam por `segment` (`github.rs:880`) como nos demais métodos; número inválido não existe (`u32`).
5. O token nunca vai em log nem em mensagem de erro (reaproveita `network`, `github.rs:914`).
6. Rede cai no meio (REST ok, GraphQL falha): erro `Network` padrão, nada ficou pela metade (o `GET` não muda nada).
7. GraphQL em resposta 200 com `errors` **e** `data` parcial: erro vence.
8. PR de fork e PR do próprio autor não mudam a regra; quem decide é o GitHub.
9. Merge manual e auto-merge coexistem: ligar o auto-merge não desabilita o botão de merge.
10. `PullRequest.auto_merge` com `enabled_by` nulo → `enabled_by = ""` e o texto da interface vira "Merge automático ligado" (sem "por").

### Lista final de testes (todos antes do código, rodando para falhar)

Rust, em `github.rs` (`wiremock`, mesmo estilo de `merge_then_delete_branch`):

1. `enable_auto_merge_sends_mutation_with_node_id_and_method`: `GET /repos/octo/app/pulls/9` devolve `node_id`; a resposta da mutação traz `autoMergeRequest` e o teste confere que ela é lida sem erro; `POST /graphql` com cabeçalho `authorization: Bearer tok`, corpo contendo `enablePullRequestAutoMerge` e variáveis `{id:"PR_node9", method:"SQUASH"}`; cada mock com `expect(1)`.
2. `enable_auto_merge_maps_each_method` (Merge/Squash/Rebase viram `MERGE`/`SQUASH`/`REBASE`).
3. `disable_auto_merge_sends_disable_mutation`: corpo com `disablePullRequestAutoMerge`, variáveis só com `id`.
4. `unprocessable_errors_become_portuguese_messages`: 200 com `errors[0].type = "UNPROCESSABLE"` e cada mensagem do mapa (não permitido, status clean, rascunho, branch sem proteção, outra); confere `ErrorCode::Forge` e que a mensagem em português aparece.
5. `forbidden_graphql_error_is_auth`: `type = "FORBIDDEN"` → `ErrorCode::Auth`.
6. `graphql_http_401_is_auth`: status 401 no `/graphql` passa por `api_error`.
7. `auto_merge_without_node_id_fails_without_graphql_call`: `GET` sem `node_id`; o mock de `/graphql` tem `expect(0)`.
8. `graphql_data_null_without_errors_is_forge_error`.
9. `pulls_and_pull_map_auto_merge`: lista e detalhe com `auto_merge` preenchido (método e login), com `null`, e com método desconhecido (cai em `Merge`).
10. `graphql_url_follows_api_base`: `github.com` → `https://api.github.com/graphql`; GHES → `https://ghe.exemplo/api/graphql`; `with_api` de teste → `{uri}/graphql`.
11. `auto_merge_rejects_odd_path_segments`: `owner`/`repo` inválidos recusados antes de qualquer requisição.

Rust, em `forge.rs`/`commands.rs` (depende do S00):

12. A implementação padrão de `set_auto_merge` na trait devolve `ErrorCode::Forge` ("ainda não tem merge automático") e o `FakeForge` do S00 usa isso.
13. Teste dos bindings: `cargo test` regenera `AutoMerge.ts` e `PullRequest.ts` (o CI compara).

Interface, vitest:

14. `auto-merge.spec.ts`: `autoMergeView` cobre aberto+`canAuto` (ligar), ligado (texto com login e método; sem login), rascunho sem auto-merge (esconde), rascunho com auto-merge ligado (mostra desligar), `canAuto` falso (esconde), fechado e mesclado (esconde).
15. Sem teste de `PullsStore.setAutoMerge`: `pulls.store.spec.ts` só testa funções puras (não há `IpcService` falso) e o método é uma linha sobre `act`, igual a `merge`. A montagem dos argumentos fica coberta pelo teste 14 (a função pura devolve a ação e o método) e a chamada IPC pelo tipo em `ipc.service.ts`.

### Arquivos fora da lista da spec (justificativa)

- `crates/arauto-forge/src/types.rs`: o tipo `AutoMerge` e o campo em `PullRequest`.
- `crates/arauto-forge/src/forge.rs` (S00): o método `set_auto_merge` na trait, com implementação padrão.
- `ui/src/app/core/ipc/ipc.service.ts` e `ui/src/app/core/ipc/bindings/` (pontos de encontro do README, só acréscimo); `ui/src/app/core/forge/pulls.store.ts` (a ação `setAutoMerge`).

### Dúvidas para o chat principal

- Aviso antecipado ("este repositório não permite auto-merge") exige uma chamada extra a `GET /repos/{o}/{r}` por detalhe. Fico com o aviso reativo (decisão 1), salvo orientação contrária.
- O nome do comando muda de `pull_auto_merge` para `forge_pull_auto_merge`.
- Vários módulos da onda 2 podem acrescentar métodos no mesmo ponto de `forge.rs`: espere conflito de merge ali (só de acréscimo, fácil de resolver).
- `Capabilities`/`forge_capabilities` só existem depois do S00; a parte de interface que depende disso será ajustada ao que ele de fato entregar.
