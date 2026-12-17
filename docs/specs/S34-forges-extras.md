# S34: Gitea, Bitbucket e Azure DevOps

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F5 | 6 (opcional) | Sonnet | S00, S13 |

Branch: `etapa/forges-extras`. Regras e definição de pronto em [README](README.md).

## Objetivo

Novos adaptadores da trait `Forge`, nessa ordem.

## Estado atual

- Nada implementado (busca no código em 2026-12-17). O agente confirma e lista o que puder reaproveitar.

## Escopo

- Gitea primeiro (API próxima do GitHub); cada adaptador num módulo próprio com detecção em S13.

**Fora do escopo:**

- Qualquer coisa fora do objetivo acima.

## Contrato

Definido pelo agente no detalhamento e aprovado pelo advisor antes dos testes.

## Critérios de aceite

- O objetivo funciona no app de ponta a ponta.
- Erros aparecem em português com ação sugerida.

## Testes que vêm primeiro

- `wiremock` por adaptador, mesmo conjunto de testes da trait.

## Arquivos

- crates/arauto-forge/src/ (novos módulos)

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
