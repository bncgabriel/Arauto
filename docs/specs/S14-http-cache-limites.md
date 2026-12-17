# S14: Cache HTTP com ETag e limites de requisição

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F3 | 2 | Sonnet | S00 |

Branch: `etapa/http-cache-limites`. Regras e definição de pronto em [README](README.md).

## Objetivo

Reduzir chamadas à API com cache condicional e lidar com limite de requisições sem erro seco.

## Estado atual

- Lê `x-ratelimit-remaining` em `crates/arauto-forge/src/github.rs:867`; sem cache nem backoff.

## Escopo

- Cache em SQLite por (conta, URL): guarda `ETag`/`Last-Modified` e corpo; envia `If-None-Match`; 304 usa o corpo guardado.
- 403/429 com `Retry-After` ou `X-RateLimit-Reset`: espera com backoff exponencial até 3 tentativas para leituras; escritas não repetem.
- Evento `forge://rate-limit { reset_at }` e aviso discreto na interface.
- Nada de token no cache (chave usa id da conta).

**Fora do escopo:**

- Cache de GraphQL.

## Contrato

Evento novo; sem comando novo.

## Critérios de aceite

- Segunda listagem de PRs recebe 304 e devolve o mesmo resultado.
- Com limite estourado, a tela mostra "Limite da API atingido, volta às HH:MM".
- Um teste procura o token no arquivo SQLite e não acha.

## Testes que vêm primeiro

- `wiremock`: 200 com ETag e depois 304; 429 com `Retry-After: 1`; 403 com `x-ratelimit-remaining: 0`; escrita não repete.
- Teste do store: chave do cache não contém token.

## Arquivos

- crates/arauto-forge/src/ (novo http_cache.rs, github.rs)
- crates/arauto-store/src/
- ui/src/app/core/forge/

## Detalhamento do agente

Conferido em 2026-12-17 contra o `main` (913ffc4), **sem o S00**. Onde a spec diz "GitHub", vale para o `impl Forge for GitHub` que o S00 vai entregar; o S14 mexe só no miolo HTTP do `GitHub`, que o S00 não troca.

### Estado atual conferido

- Todo acesso HTTP do GitHub passa por três pontos de `crates/arauto-forge/src/github.rs` e `actions.rs`, e nenhum tem cache nem repetição:
  - `GitHub::send` (`github.rs:845-875`): monta a requisição com `bearer_auth` e `Accept`, lê só `x-ratelimit-remaining == "0"` (`:865-868`) e entrega a `api_error` (`:923-942`), que vira `AppError{Forge, "Limite de requisições do GitHub atingido"}` (`:929-932`). `request` (`:837`) é o `send` sem corpo e é usado pelas 15 leituras `Method::GET` (`user` `:412`, `repos` `:424`, `issues` `:465`, `pulls` `:567`, `pull` `:576`, `compare` `:725`, `collaborators` `:744`, `my_work` `:532`, runs/jobs `actions.rs:126,141` etc.).
  - `GitHub::delete` (`github.rs:821-835`) e `post_empty` (`actions.rs:~195-215`): escritas que fazem `self.http....send()` direto e chamam `api_error(status, false, …)`, ou seja, **nem enxergam** o limite hoje.
  - `job_log` (`actions.rs:148-170`): GET direto (texto grande, com redirecionamento), também fora do `send`.
- O cliente é `GitHub { http, api, host, token }` (`github.rs:15-20`), criado em `with_api` (`:393-408`) com `crate::net::http_client()` (`net.rs:15`). Não há `login` nem id de conta dentro do cliente; quem sabe o login é o chamador (`StoredAccount.login`, `src-tauri/src/secrets.rs:12`; `repo_github` devolve o login, `commands.rs:~1040-1058`).
- Não há GraphQL no código (nenhuma ocorrência); `my_work` usa três buscas REST (`github.rs:530-537`). A exclusão de "cache de GraphQL" é automática: só `GET` é cacheado.
- Teste do limite hoje: `rate_limit_is_reported` (`github.rs:1353-1368`, 403 + `x-ratelimit-remaining: 0`, espera `ErrorCode::Forge` e "Limite" na mensagem). **Tem de continuar passando sem edição**: ele não pode esperar nem repetir (o reset ausente cai no caso "sem dica", ver abaixo).
- `crates/arauto-store` só tem `RepoCache` (um arquivo por repositório, migrações por `PRAGMA user_version`, `lib.rs:26-117`) e **ninguém no workspace depende dele ainda** (`src-tauri/Cargo.toml` não o lista). Não existe pasta/arquivo de cache global; o único uso de `app_data_dir` é `network.rs:50-55`.
- Eventos: o núcleo emite por `app.emit` (`src-tauri/src/lib.rs:81`, `watcher.rs:136`); constantes `JOB_EVENT`/`REPO_CHANGED` em `src-tauri/src/lib.rs:18-20`. A interface escuta com `IpcService.on` e o mapa `Events` (`ui/src/app/core/ipc/ipc.service.ts:194-197`), como em `jobs.store.ts:34`. `arauto-forge` não conhece Tauri.
- Interface: avisos ficam na `<footer class="statusbar">` (`ui/src/app/app.html:542-588`); não há toast. `forge_logout` (`commands.rs:1343`) só apaga o token do cofre.

### Decisões de projeto

1. **Onde mora o quê.**
   - `crates/arauto-store/src/http_cache.rs` (novo): `HttpCacheDb`, SQLite próprio (`http-cache.sqlite` em `app_data_dir`), migrações por `user_version` como o `RepoCache`. Só dados e SQL, sem HTTP.
   - `crates/arauto-forge/src/http_cache.rs` (novo): a lógica (requisição condicional, 304, espera e repetição, evento). `arauto-forge` passa a depender de `arauto-store` (sem ciclo: o store só depende de `arauto-core`).
   - `github.rs`/`actions.rs`: `send`, `delete`, `post_empty` e `job_log` passam a usar **um** caminho comum (`GitHub::execute`), para o limite ser tratado em um lugar só.
2. **Tabela.** `http_cache(account TEXT, url TEXT, etag TEXT NULL, last_modified TEXT NULL, body BLOB NOT NULL, stored_at INTEGER NOT NULL, PRIMARY KEY(account, url)) WITHOUT ROWID`.
   - `account` = `"{host}/{login}"` em minúsculas (login do GitHub não diferencia caixa). **Nunca** o token nem derivado dele (nada de hash do token).
   - `url` = URL completa da API (`https://api.github.com/repos/o/r/pulls?...`), que não leva segredo.
   - Só entra resposta `200` com `ETag` ou `Last-Modified`. Corpo maior que 8 MiB não entra. Teto de 500 entradas por conta: ao gravar, apaga as mais antigas por `stored_at`.
3. **De onde vem o id da conta.** O cliente ganha `GitHub::with_account(self, login)` (inerente, fora da trait). **Sem id de conta não há cache** (continua só o tratamento de limite). `user()` na hora de conectar nunca usa cache. Isso exige que o chamador passe o login; ver dúvida 1.
4. **Como o cliente acha o cache.** Um registro global `arauto_forge::http_cache::install(HttpCache, RateLimitSink)` feito uma vez no `setup` do Tauri, no mesmo estilo da configuração de rede global (`arauto_core::net::net()`, usada em `net.rs:17`). Assim `forge_for`/`GitHub::new` não mudam de assinatura e o S00 não precisa saber de cache. Os testes injetam explicitamente com `GitHub::with_http_cache(cache, sink, policy)` e não tocam no global.
5. **Falha do cache nunca derruba a chamada.** Erro de SQLite, corpo guardado que não decodifica (versão nova do app mudou o tipo) ou 304 sem entrada: apaga a entrada, loga em `tracing::warn!` (sem URL com query sensível; sem token) e refaz a requisição **sem** cabeçalhos condicionais, uma vez.
6. **Evento.** `RateLimit { reset_at: i64 }` (segundos Unix, `#[ts(type = "number")]`, `#[ts(export)]` em `types.rs`) → binding `RateLimit.ts`. O núcleo recebe um `RateLimitSink = Arc<dyn Fn(RateLimit) + Send + Sync>`; `src-tauri/src/lib.rs` registra um sink que faz `app.emit("forge://rate-limit", ev)`. Constante `FORGE_RATE_LIMIT` ao lado de `REPO_CHANGED`.

### Contrato final

- **Comando IPC: nenhum.** **Evento novo:** `forge://rate-limit` com `{ reset_at: number }`. Em `ipc.service.ts` só se acrescenta `'forge://rate-limit': RateLimit` ao `Events`.
- **Leitura (`GET` por `request`):**
  1. Se há id de conta e entrada: envia `If-None-Match: <etag>` (ou `If-Modified-Since: <last_modified>` se não houver ETag).
  2. `200`: grava (se tiver validador) e devolve. `304`: devolve o corpo guardado e atualiza `stored_at`; se vier `ETag` novo, atualiza também.
- **Limite** (`429`, ou `403` com `x-ratelimit-remaining: 0`, ou `403`/`429` com `Retry-After`). Um `403` sem nenhum desses sinais continua sendo "Sem acesso" (`Auth`), como hoje (`github.rs:933`).
  - Instante do reset: `Retry-After` (inteiro de segundos, a partir de agora); senão `X-RateLimit-Reset` (época Unix); senão agora + 60 s. Se nada for legível, evento com agora + 60 s.
  - **Leitura:** até **3 tentativas no total** (1 original + 2 repetições). Antes de cada repetição espera `max(dica, backoff)` com backoff 1 s, 2 s (base 1 s, fator 2). Se a espera pedida passar de **30 s** (`max_wait`), não espera: emite o evento e devolve o erro na hora (limite primário que só volta em minutos não pode travar a tela). Esgotadas as tentativas: emite o evento e devolve o erro.
  - **Escrita** (`POST/PUT/PATCH/DELETE`, `delete`, `post_empty`): **nunca repete**. Emite o evento e devolve o erro.
  - O erro continua `ErrorCode::Forge`, mensagem "Limite de requisições do GitHub atingido" (o teste atual exige "Limite"), com `action` "Espere até o limite voltar e tente de novo". A hora legível (HH:MM) é feita pela interface com `reset_at`, não pelo Rust.
- **`job_log`:** passa pelo `execute` como leitura **sem cache** (texto grande, redirecionamento); mantém `404/410` → "sem log ainda".
- **Cliente:** `GitHub::with_account(login)`, `GitHub::with_http_cache(cache, sink, policy)` (testes) e `RetryPolicy { attempts: 3, base: 1 s, max_wait: 30 s }` com valores trocáveis nos testes (base de milissegundos). Sem mudar `with_api`/`new`.
- **Store:** `HttpCacheDb::{open, open_in_memory, get(account,url) -> Option<CachedResponse>, put(account,url,&CachedResponse), touch(account,url,etag?), remove(account,url), clear_account(account), len}`; `CachedResponse { etag, last_modified, body: Vec<u8> }`.
- **Interface (`ui/src/app/core/forge/`):** `rate-limit.ts` (lógica pura: `rateLimitMessage(resetAt, now)` → `"Limite da API atingido, volta às 15:05"` com a hora local em `HH:MM`, ou `undefined` se já passou) e `rate-limit.store.ts` (assina `forge://rate-limit`, guarda `resetAt`, limpa quando o instante passa). O aviso entra na `statusbar` como `<span class="state warn">`, discreto, sem substituir o erro (acréscimo em `app.html`/`app.ts`).
- **Logout:** `forge_logout` também chama `clear_account` do login guardado (o cache da conta não deve sobreviver à desconexão). Acréscimo em `commands.rs`.

### Casos de borda

- Mesma URL em duas contas: entradas separadas; o ETag de uma nunca vai na requisição da outra.
- `304` sem entrada local (apagada/evictada entre o envio e a resposta): refaz sem condicional.
- Corpo guardado inválido para o tipo pedido: descarta e refaz.
- `ETag` fraco (`W/"…"`) é reenviado como veio.
- `200` sem `ETag` nem `Last-Modified`: não grava.
- `Retry-After` em formato de data HTTP: ignorado (GitHub manda segundos); cai em `X-RateLimit-Reset` ou +60 s.
- `Retry-After: 0` ou reset no passado: espera mínima de 1 s (evita laço quente).
- `x-ratelimit-remaining: 0` num `200`: não é erro; ignora.
- Limite primário (reset em minutos): sem repetição; só evento e erro.
- Três buscas paralelas de `my_work` batendo no limite: três eventos iguais; a interface só guarda o maior `reset_at`.
- `PRAGMA user_version` maior que o suportado: erro `Cache` como no `RepoCache` e o cache é ignorado (a chamada segue sem cache).
- Pasta de dados sem escrita: `install` falha em silêncio (log) e o app funciona sem cache.

### Lista final de testes (escrever antes, ver falhar pelo motivo certo)

`crates/arauto-store` (`http_cache` em `tests.rs`):
1. `put`/`get` de ida e volta; reabrir o arquivo mantém a entrada e não repete migração.
2. Chave por conta: mesma URL em `a/ana` e `a/bia` não se cruzam.
3. `clear_account` apaga só aquela conta; `touch` troca `stored_at` e ETag.
4. Teto de entradas por conta apaga as mais antigas.
5. Versão de `user_version` maior que a suportada é recusada com `ErrorCode::Cache`.

`crates/arauto-forge` (`wiremock`, no fim de `http_cache.rs`/`github.rs`):
6. `200` com `ETag`, depois `304`: a segunda chamada manda `If-None-Match` e devolve **o mesmo resultado** (critério "segunda listagem de PRs").
7. `Last-Modified` sem `ETag`: manda `If-Modified-Since` e usa o corpo guardado no `304`.
8. Contas diferentes não compartilham entrada (a segunda conta não manda `If-None-Match`).
9. `429` com `Retry-After: 1` e depois `200`: leitura devolve o `200` e levou ≥ 1 s; leitura que se recupera **não** emite o evento (ele só sai quando a chamada acaba em erro de limite).
10. `403` com `x-ratelimit-remaining: 0` e `X-RateLimit-Reset` curto: repete e dá certo; com reset longo (> `max_wait`): erro `Forge` na hora, sem repetição, evento emitido.
11. Leitura que continua limitada: para depois de 3 tentativas e devolve `ErrorCode::Forge` (conta as chamadas com `expect(3)`).
12. **Escrita não repete:** `POST` com `429` chama o servidor **uma** vez, devolve erro e emite evento; idem `delete` e `post_empty`.
13. `403` sem sinais de limite continua `Auth`/"Sem acesso" e não repete.
14. `304` sem entrada local, e corpo guardado inválido: refaz sem condicional e devolve o resultado.
15. `rate_limit_is_reported` (existente) passa sem edição.
16. **Sem token no arquivo:** faz requisições autenticadas com o token `segredo-xyz-123`, fecha o cache e procura os bytes do token em **todos** os arquivos do diretório (`.sqlite`, `-wal`, `-shm`); não acha. Outro teste: a coluna `account`/`url` das linhas não contém o token.
17. Sem id de conta (`user()` do conectar): nada é gravado.

`src-tauri`: 18. `forge_logout` limpa o cache da conta (teste no nível do cache, sem Tauri).

Interface (vitest, `*.spec.ts` ao lado):
19. `rate-limit.spec.ts`: `rateLimitMessage` devolve "Limite da API atingido, volta às HH:MM" para um instante futuro (montado com `new Date(…)` local) e `undefined` para passado; zero à esquerda em hora/minuto.
20. Store: um evento define o aviso; um evento menor não encurta o maior; passado o instante, o aviso some.

Bindings `RateLimit.ts` gerado pelo `ts-rs` e commitado.

### Arquivos (além dos listados na spec)

`Cargo.toml`/`Cargo.lock` e `crates/arauto-forge/Cargo.toml` (dependência de `arauto-store`, `arauto-store` no `src-tauri`), `src-tauri/src/lib.rs` (abrir o banco no `setup`, registrar o sink, constante do evento), `src-tauri/src/commands.rs` (só `forge_logout`), `crates/arauto-forge/src/{lib.rs,types.rs,actions.rs}`, `ui/src/app/core/ipc/{ipc.service.ts,bindings/RateLimit.ts}`, `ui/src/app/app.{html,ts}` (aviso na barra de status).

### Revisão após o S00/S12/S13 no `main` (3f30200)

- `Forge` e `forge_for`/`forge_for_host` existem em `crates/arauto-forge/src/forge.rs:17,106,116`; `impl Forge for GitHub` (`:132`) delega aos métodos de `github.rs`, então o miolo HTTP (`send` em `github.rs:840`, `delete` `:818`, `post_empty`/`job_log` em `actions.rs:198/151`) segue como descrito acima. `GitHub::new` agora usa `api_base_for_host` (`github.rs:384`). `detect.rs:245` tem outro `.http`, da sondagem de instância: **fica fora** (não é API autenticada).
- Id da conta (dúvida 1, resolvida): como o `forge_for*` devolve `Box<dyn Forge>`, entram `forge_for_account(remote, token, login)` e `forge_for_host_account(host, token, login)` ao lado dos existentes (que continuam sem cache). Os três pontos de `commands.rs` que já têm `stored.login` passam a usá-los: `forge_my_work`, `forge_repos` e `repo_client` (`commands.rs:1657,1670,1691`). `forge_login` (que valida o token) segue sem conta e sem cache.
- Cache de arquivo: segue o padrão do `HostCache` (`crates/arauto-store/src/hosts.rs`): arquivo `http-cache.sqlite` na pasta de dados, definido em `src-tauri/src/lib.rs:~145` ao lado de `hosts.sqlite`. Como o forge mantém uma conexão aberta, a conexão fica num `Mutex` e as chamadas rodam em `spawn_blocking`.
- `forge_logout` (`commands.rs:2027`) já limpa o `HostCache`; ganha a limpeza do cache HTTP da conta (`host/login` guardado no cofre, lido antes de apagar).
- Decisões mantidas: 3 tentativas no total, `max_wait` de 30 s.

### Como ficou

- `http_cache` no forge é um módulo-pasta (`mod.rs` + `tests.rs`), não um `http_cache.rs` só; `RateLimit` mora em `http_cache/mod.rs`, não em `types.rs` (o binding `RateLimit.ts` sai igual).
- `Retry-After` em data HTTP, num 403, não conta como limite: o 403 segue como "Sem acesso" (o GitHub manda segundos).
- Fora da lista de arquivos: `ui/src/app/app.css` (regra `.state.warn`) e `crates/arauto-forge/src/forge.rs` (`forge_for_account`, `forge_for_host_account`).

### Dependências e pendências

- Dúvida restante: se o ETag de `pull` muda quando o `mergeable` é calculado (risco registrado, sem como validar offline).
