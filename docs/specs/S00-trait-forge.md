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

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
