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

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
