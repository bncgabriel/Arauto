# S28: Workspaces

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F5 | 6 (opcional) | Sonnet | nenhuma |

Branch: `etapa/workspaces`. Regras e definição de pronto em [README](README.md).

## Objetivo

Agrupar repositórios e rodar fetch e pull em lote.

## Estado atual

- Nada implementado (busca no código em 2026-12-17). O agente confirma e lista o que puder reaproveitar.

## Escopo

- Workspace = nome + lista de caminhos.
- Fetch e pull em paralelo pela fila de jobs (no máximo 4 ao mesmo tempo), com resumo do resultado.

**Fora do escopo:**

- Qualquer coisa fora do objetivo acima.

## Contrato

Definido pelo agente no detalhamento e aprovado pelo advisor antes dos testes.

## Critérios de aceite

- O objetivo funciona no app de ponta a ponta.
- Erros aparecem em português com ação sugerida.

## Testes que vêm primeiro

- Fila: limite de concorrência e falha de um não para os outros (teste em `arauto-core::jobs`).

## Arquivos

- crates/arauto-core/src/jobs.rs
- src-tauri/src/commands.rs
- ui/src/app/features/ (novo workspaces/)

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
