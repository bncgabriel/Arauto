# S35: Jira e Trello

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F5 | 6 (opcional) | Sonnet | S00 |

Branch: `etapa/jira-trello`. Regras e definição de pronto em [README](README.md).

## Objetivo

Ver issues/cartões ligados à branch e criar branch a partir deles.

## Estado atual

- Nada implementado (busca no código em 2026-12-17). O agente confirma e lista o que puder reaproveitar.

## Escopo

- Adaptador de issue tracker separado da trait `Forge`; contas no cofre.

**Fora do escopo:**

- Qualquer coisa fora do objetivo acima.

## Contrato

Definido pelo agente no detalhamento e aprovado pelo advisor antes dos testes.

## Critérios de aceite

- O objetivo funciona no app de ponta a ponta.
- Erros aparecem em português com ação sugerida.

## Testes que vêm primeiro

- `wiremock` para busca e detalhe.

## Arquivos

- crates/ (novo módulo de trackers)
- ui/src/app/features/issues/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
