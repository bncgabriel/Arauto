# S00: Trait Forge e tipos neutros

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F3 | 0 | Sonnet, esforço alto | nenhuma |

Branch: `etapa/trait-forge`. Regras e definição de pronto em [README](README.md).

## Objetivo

Separar a integração em uma trait `Forge` com tipos neutros, para que GitLab, GHES e GHE.com entrem como novos adaptadores sem mudar os comandos IPC nem a interface.

## Estado atual

- Não existe trait: `crates/arauto-forge/src/github.rs:383` (`GitHub::new`) é usado direto por `src-tauri/src/commands.rs:10-15`.
- Tipos em `crates/arauto-forge/src/types.rs` já são quase neutros (`PullRequest`, `Issue`, `PipelineRun`).
- `RemoteRef::is_github` em `crates/arauto-forge/src/remote.rs:12` decide o provedor só pelo host.

## Escopo

- `pub trait Forge: Send + Sync` (async via `async fn` em trait, edition 2024) com os métodos que `GitHub` expõe hoje: `user`, `repos`, `issues`, `assign_issue`, `create_issue`, `issue_options`, `my_work`, `pulls`, `pull`, `create_pull`, `compare`, `collaborators`, `comment`, `review`, `merge`, pipelines e checks.
- `enum Provider { GitHub, GitLab }` e `struct Capabilities` (campos booleanos por recurso: `draft`, `auto_merge`, `merge_after`, `reviewers_teams`, `device_flow`), com `GitHub` devolvendo as dele.
- `fn forge_for(remote: &RemoteRef, token: &str) -> Result<Box<dyn Forge>, AppError>` (ou `Arc`), usado pelos comandos no lugar de `GitHub::new`.
- `impl Forge for GitHub` delegando aos métodos existentes, sem mudar comportamento.

**Fora do escopo:**

- Nenhum adaptador novo (GitLab é S19 a S21).
- Nenhuma mudança visível na interface.

## Contrato

Comandos IPC e bindings **não mudam**. `Capabilities` ganha binding `ts-rs` e um comando `forge_capabilities(repo)` para a interface esconder o que não existe.

## Critérios de aceite

- Dado um repositório com remoto github.com, quando a interface lista PRs, então o resultado é idêntico ao de antes (os testes `wiremock` atuais passam sem alteração).
- Dado um remoto de host desconhecido, quando `forge_for` é chamado, então volta `AppError` com código de provedor não suportado, sem pânico.
- `commands.rs` não referencia mais o tipo `GitHub` fora de `forge_for`.

## Testes que vêm primeiro

- `forge_for` escolhe GitHub para `github.com` e erro para `gitlab.com` (por enquanto).
- Um `FakeForge` de teste implementa a trait e um comando usa a trait (prova que os comandos dependem só dela).
- `Capabilities` do GitHub: `draft = true`, `merge_after = false`.

## Arquivos

- crates/arauto-forge/src/{lib.rs,github.rs,types.rs,remote.rs}, novo crates/arauto-forge/src/forge.rs
- src-tauri/src/commands.rs (só troca de `GitHub` por `forge_for`)
- ui/src/app/core/ipc/ (bindings e ipc.service.ts, só acréscimo)

## Detalhamento do agente

### Estado atual conferido (2026-12-17)

- `GitHub` é uma struct concreta (`crates/arauto-forge/src/github.rs:15`), criada por `GitHub::new(host, token)` (`:383`; o host decide a URL da API) ou `GitHub::with_api` (`:393`, usada pelos testes `wiremock`). Os métodos públicos estão em `github.rs:411-840` (`user`, `repos`, `issues`, `assign_issue`, `create_issue`, `issue_options`, `my_work`, `pulls`, `pull`, `create_pull`, `compare`, `collaborators`, `comment`, `review`, `merge`) e em `actions.rs:122-195` (`runs`, `run_jobs`, `job_log`, `cancel_run`, `rerun_failed`, `rerun_job`). Todos recebem `owner` e `repo` como `&str`.
- `commands.rs` usa `GitHub` em 5 pontos: `forge_login` (`:944`), `forge_device_wait` (`:993`), `forge_my_work` (`:1022`), `forge_repos` (`:1035`) e `repo_github` (`:1039-1058`), que alimenta todos os outros comandos `forge_*` (`:1062-1341`). Três desses pontos só têm o `host` (sem repositório), então precisam de uma entrada por host além da por `RemoteRef`.
- `RemoteRef::is_github` (`remote.rs:12`) decide só pelo host `github.com`; `detect_forge` (`commands.rs:907`) filtra por ele. Fica como está: o filtro só muda quando o GitLab entrar (S19).
- `ErrorCode` (`arauto-core/src/error.rs:8`) não tem código de "provedor não suportado" e o binding `ErrorCode.ts` é gerado a partir dele. A interface não tem `switch` exaustivo sobre ele (só guarda o valor em `repo.store.ts:81`).
- `async fn` em trait (edition 2024) não é compatível com `dyn`. Como o contrato pede `Box<dyn Forge>`, a trait usa `#[async_trait]`. A crate `async-trait` já está no `Cargo.lock` (dependência transitiva do Tauri), então só entra como dependência direta de `arauto-forge`.

### Contrato final

- `forge.rs` (novo): `#[async_trait] pub trait Forge: Send + Sync` com `provider() -> Provider`, `capabilities() -> Capabilities` e os 21 métodos do `GitHub` acima, com as mesmas assinaturas (`owner`/`repo` como `&str`). `impl Forge for GitHub` só delega ao método próprio de mesmo nome, sem mudar comportamento.
- `types.rs`: `enum Provider { GitHub, GitLab }` (serde `lowercase`, `ts-rs`, com `Provider::from_host(&str) -> Option<Provider>`: hoje só `github.com`) e `struct Capabilities { draft, auto_merge, merge_after, reviewers_teams, device_flow }` (`ts-rs`). GitHub: `draft`, `auto_merge`, `reviewers_teams` e `device_flow` verdadeiros, `merge_after` falso. `Provider::capabilities()` devolve isso sem precisar de cliente (o GitLab fica todo falso até a S19); `forge_capabilities` usa essa função.
- Hosts: a caixa de login deixa digitar o endereço de uma instância própria do GitHub (`ui/src/app/features/account/account-dialog.ts:33,51`) e envia esse host a `forge_login`; `forge_repos` e `forge_my_work` recebem `GITHUB_HOST` (`clone-dialog.ts:186`, `my-work.ts:47`). Por isso `forge_for_host` mantém o comportamento de hoje (GitHub em qualquer host, com a API `/api/v3` nos que não são github.com) e recusa só `gitlab.com`. `forge_for(remote)` é estrito: só `github.com` (`Provider::from_host`), como o critério de aceite pede.
- `remote.rs`: `RemoteRef::provider() -> Option<Provider>`.
- `forge.rs`: `forge_for(&RemoteRef, &str) -> Result<Box<dyn Forge>, AppError>` e `forge_for_host(&str, &str)` (para login, "meu trabalho" e repositórios, que só têm o host; ver "Casos de borda"). Em `forge_for`, host sem provedor volta `AppError` com o novo `ErrorCode::UnsupportedProvider` (`"unsupported_provider"`) e mensagem em português, sem pânico. Um token inválido continua voltando o erro `Auth` de `GitHub::with_api`.
- `arauto-core`: acréscimo `ErrorCode::UnsupportedProvider` (arquivo fora da lista da spec, justificado: o critério de aceite exige "código de provedor não suportado"). Binding `ErrorCode.ts` regenerado.
- `commands.rs`: `repo_github` vira `repo_client` devolvendo `Box<dyn Forge>`; `forge_login`, `forge_device_wait`, `forge_my_work` e `forge_repos` usam `forge_for_host`. O tipo `GitHub` some do arquivo. Novo comando `forge_capabilities(repo) -> Capabilities` (não precisa de conta: o provedor sai do host do remoto), registrado no fim do `generate_handler!`. A lógica de `forge_pull_options` sai para `pull_options_from(&dyn Forge, ...)` para poder ser testada com um `FakeForge`.
- Interface: `forge_capabilities: { args: R; result: Capabilities }` e o `import` do binding em `ipc.service.ts` (só acréscimo); bindings `Capabilities.ts` e `Provider.ts` gerados pelo `ts-rs`.

### Casos de borda

- Host com maiúsculas: `parse_remote` já normaliza para minúsculas; `Provider::from_host` compara exato (o host já chega normalizado).
- `gitlab.com`, host desconhecido e host vazio: `UnsupportedProvider`, não `Forge` nem `Auth`.
- Token vazio com host válido: `Auth` (comportamento de hoje, preservado).
- `forge_capabilities` num repositório sem remoto reconhecido: erro `Forge` com a mesma mensagem dos outros comandos `forge_*`.
- `Debug` de `Box<dyn Forge>` não é exigido; o token continua fora de logs e erros.

### Lista final de testes (escritos antes da implementação)

`crates/arauto-forge/src/forge.rs`:

1. `forge_for_picks_github_for_github_com`: `forge_for` com `github.com` devolve um cliente com `provider() == GitHub`.
2. `forge_for_rejects_gitlab_com_for_now`: `gitlab.com` devolve `ErrorCode::UnsupportedProvider`.
3. `forge_for_rejects_unknown_hosts_without_panic`: host desconhecido e host vazio devolvem `UnsupportedProvider`.
4. `forge_for_host_keeps_self_hosted_github_and_rejects_gitlab`: `github.com` e um host próprio dão GitHub; `gitlab.com` dá `UnsupportedProvider`. `provider_serializes_in_lowercase`: `"github"` e `"gitlab"` no JSON e no binding.
5. `forge_for_keeps_token_validation`: token vazio num host válido continua `Auth`.
6. `github_capabilities`: `draft = true`, `merge_after = false` e os demais campos acordados.
7. `github_through_dyn_forge_behaves_like_before`: `GitHub::with_api` guardado como `Box<dyn Forge>` lista PRs contra um `wiremock` e devolve o mesmo resultado que a chamada direta.

`crates/arauto-forge/src/remote.rs`: `provider_of_remote` (`github.com` → `Some(GitHub)`, `gitlab.com` → `None`).

`src-tauri/src/commands.rs`:

8. `pull_options_use_only_the_forge_trait`: `FakeForge` implementa `Forge`; `pull_options_from` junta labels, milestones e pessoas, e segue com lista vazia de pessoas se `collaborators` falhar.
9. `forge_capabilities_follow_the_provider`: a função que devolve as capacidades do repositório aplicada a um host GitHub e a um host sem provedor.

Os testes `wiremock` existentes em `github.rs` e `actions.rs` não são tocados.

