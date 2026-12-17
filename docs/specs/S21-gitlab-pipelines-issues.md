# S21: GitLab: pipelines, issues e Meu trabalho

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F3 | 3 | Sonnet | S20 |

Branch: `etapa/gitlab-pipelines-issues`. Regras e definição de pronto em [README](README.md).

## Objetivo

Completar a paridade: pipelines e jobs com log, issues com criar branch, e o painel Meu trabalho agregando contas GitLab.

## Estado atual

- Telas `features/pipelines/`, `features/issues/`, `features/work/` falam só com GitHub.

## Escopo

- Pipelines do projeto e do MR, jobs por estágio, log (`/jobs/:id/trace`), cancelar e repetir.
- Issues com filtros, criar, atribuir, labels e milestone; criar branch a partir da issue.
- Meu trabalho: MRs abertos por mim, com revisão pedida e issues atribuídas, juntando todas as contas.

**Fora do escopo:**

- Notificações do GitLab.

## Contrato

Mesmos comandos da trait.

## Critérios de aceite

- Pipeline em andamento atualiza o estado e notifica ao terminar.
- Meu trabalho com uma conta GitHub e uma GitLab mostra os dois, com ícone do provedor.

## Testes que vêm primeiro

- `wiremock` para pipelines, jobs, trace, issues e as buscas do Meu trabalho.
- vitest: mistura e ordenação de itens de vários provedores.

## Arquivos

- crates/arauto-forge/src/gitlab/
- ui/src/app/features/{pipelines,issues,work}/
- ui/src/app/core/forge/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
