# S30: Gitflow

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F5 | 6 (opcional) | Haiku | nenhuma |

Branch: `etapa/gitflow`. Regras e definição de pronto em [README](README.md).

## Objetivo

Ações de feature, release e hotfix sobre branches com prefixos configuráveis.

## Estado atual

- Nada implementado (busca no código em 2026-12-17). O agente confirma e lista o que puder reaproveitar.

## Escopo

- Iniciar e terminar feature, release e hotfix com merges e tags como o fluxo prevê, usando as operações existentes.

**Fora do escopo:**

- Qualquer coisa fora do objetivo acima.

## Contrato

Definido pelo agente no detalhamento e aprovado pelo advisor antes dos testes.

## Critérios de aceite

- O objetivo funciona no app de ponta a ponta.
- Erros aparecem em português com ação sugerida.

## Testes que vêm primeiro

- Integração: cada fluxo no fixture linear produz as branches e tags esperadas.

## Arquivos

- crates/arauto-git/src/ (novo gitflow.rs)
- ui/src/app/features/sidebar/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
