# S18: Criar fork e trabalhar com ele

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 2 | Sonnet | S00 |

Branch: `etapa/fork`. Regras e definição de pronto em [README](README.md).

## Objetivo

Criar o fork de um repositório sem permissão de escrita, adicionar o remoto e abrir PR do fork para o original.

## Estado atual

- Checkout de PR de fork já existe (`crates/arauto-git/src/ops.rs:764`, `pulls.store.ts:130`).

## Escopo

- Push recusado por falta de permissão sugere "Criar fork".
- Criar fork (`POST /repos/{o}/{r}/forks`), esperar ficar pronto, adicionar remoto com o login da conta e configurar o upstream da branch atual para ele.
- Novo PR com base no original e head `login:branch`.

**Fora do escopo:**

- Sincronizar fork com o original.

## Contrato

Comando `fork_repo(repo) -> ForgeRepo`.

## Critérios de aceite

- Depois de criar o fork, `git remote -v` mostra o remoto novo e o push vai para ele.
- Fork já existente é reaproveitado.

## Testes que vêm primeiro

- `wiremock`: criação com 202, espera até o repositório responder 200, fork já existente.
- Integração git: adicionar remoto e upstream no fixture.

## Arquivos

- crates/arauto-forge/src/github.rs
- crates/arauto-git/src/ops.rs
- src-tauri/src/commands.rs
- ui/src/app/features/pulls/ e o fluxo de push

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
