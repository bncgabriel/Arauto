# S02: Repositórios favoritos

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F1 | 1 | Haiku | nenhuma |

Branch: `etapa/favoritos`. Regras e definição de pronto em [README](README.md).

## Objetivo

Marcar repositórios como favoritos e vê-los no topo da tela inicial e da palette.

## Estado atual

- Recentes em `ui/src/app/core/repo/repo.store.ts:13` (`RECENT_KEY`) e `:86`.
- Tela inicial em `ui/src/app/features/home/`.
- Palette lista recentes em `ui/src/app/features/palette/palette.ts`.

## Escopo

- Estrela ao lado de cada repositório na tela inicial; favoritos numa seção própria acima dos recentes.
- Favoritos não saem da lista quando o limite de recentes é atingido.
- Palette mostra favoritos primeiro.

**Fora do escopo:**

- Pastas ou grupos de favoritos.
- Sincronizar entre máquinas.

## Contrato

Só interface; persistência em localStorage com chave `arauto.favoriteRepos`, leitura tolerante a JSON inválido.

## Critérios de aceite

- Marcar um repositório o coloca na seção Favoritos e a estrela fica preenchida.
- Desmarcar devolve para Recentes.
- Repositório favorito que não existe mais no disco aparece esmaecido com a ação "Remover".

## Testes que vêm primeiro

- vitest para `favorites.ts`: alternar, ordem estável, JSON corrompido vira lista vazia, sem duplicatas por caminho.
- vitest da ordenação da palette com favoritos.

## Arquivos

- ui/src/app/core/repo/ (novo favorites.ts e .spec.ts)
- ui/src/app/features/home/
- ui/src/app/features/palette/palette.ts

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
