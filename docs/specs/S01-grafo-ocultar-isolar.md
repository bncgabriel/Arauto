# S01: Ocultar e isolar branches no grafo

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F1 | 1 | Sonnet | nenhuma |

Branch: `etapa/grafo-ocultar-isolar`. Regras e definição de pronto em [README](README.md).

## Objetivo

Permitir esconder branches do grafo ou mostrar só algumas (isolar), com o filtro aplicado no cálculo das lanes.

## Estado atual

- `crates/arauto-graph/src/lib.rs` recebe commits em ordem topológica; não há parâmetro de filtro.
- `crates/arauto-repo/src/lib.rs` monta o walk a partir de todas as refs.
- Sidebar de branches em `ui/src/app/features/sidebar/`.

## Escopo

- Filtro `GraphFilter { hidden: Vec<String>, isolated: Vec<String> }` aplicado nas pontas do rev-walk (commits só alcançáveis por refs ocultas somem; isolar = walk só das refs escolhidas).
- Ações "Ocultar" e "Mostrar só esta" no menu de contexto da branch na sidebar, ícone de olho, e "Mostrar todas".
- Filtro persistido por repositório (localStorage da interface, chave por caminho).

**Fora do escopo:**

- Filtrar por autor ou data.
- Esconder tags isoladamente.

## Contrato

Comando `set_graph_filter(repo, filter)` que recalcula o grafo e emite `repo://changed`; `GraphFilter` com binding.

## Critérios de aceite

- Dado o fixture de merges cruzados, quando a branch `feature` é ocultada, então nenhum commit exclusivo dela aparece e as lanes continuam contínuas.
- Quando `main` é isolada, então só aparecem commits alcançáveis por `main`.
- HEAD nunca é ocultado: tentar ocultar a branch atual mostra aviso e não aplica.
- Reabrir o repositório mantém o filtro.

## Testes que vêm primeiro

- Snapshot `insta` do grafo com `hidden=[feature]` e com `isolated=[main]`, nos fixtures SHA-1 e SHA-256.
- Teste do repo: filtro vazio produz exatamente o grafo atual (regressão).
- vitest: serialização e leitura do filtro por repositório; HEAD não entra em `hidden`.

## Arquivos

- crates/arauto-graph/src/
- crates/arauto-repo/src/lib.rs
- src-tauri/src/commands.rs (acréscimo)
- ui/src/app/features/sidebar/
- ui/src/app/core/repo/ (novo graph-filter.ts)

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
