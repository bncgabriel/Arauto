# S15: Selo de PR e CI no grafo

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F3 | 2 | Sonnet | S00 |

Branch: `etapa/selo-pr-ci-grafo`. Regras e definição de pronto em [README](README.md).

## Objetivo

Mostrar no commit de topo de cada branch o número do PR aberto e o estado do CI.

## Estado atual

- Pipelines e checks existem em `ui/src/app/core/forge/pipelines.store.ts` e `pulls.store.ts`.
- Grafo desenhado em `ui/src/app/features/graph/graph-painter.ts`.

## Escopo

- Mapa `head_sha -> { pr_number, ci_state }` carregado em segundo plano para os PRs abertos do repositório, atualizado no fetch.
- Selo pequeno ao lado das pílulas de ref: `#123` e um ponto verde, vermelho, amarelo ou cinza.
- Clique abre o PR.

**Fora do escopo:**

- CI de commits que não são topo de branch.

## Contrato

Comando `pr_heads(repo) -> Vec<PrHead>`.

## Critérios de aceite

- Branch com PR aberto e CI passando mostra `#n` e ponto verde.
- Sem conta conectada: nenhum selo, nenhum erro.

## Testes que vêm primeiro

- `wiremock` para `pr_heads` (PRs + combined status).
- vitest: combinação de estados de checks num estado só (falha > pendente > sucesso).

## Arquivos

- crates/arauto-forge/src/
- src-tauri/src/commands.rs
- ui/src/app/features/graph/
- ui/src/app/core/forge/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
