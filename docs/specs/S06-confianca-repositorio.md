# S06: Confiar no repositório antes de rodar programas dele

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F2 | 1 | Sonnet | nenhuma |

Branch: `etapa/confianca-repositorio`. Regras e definição de pronto em [README](README.md).

## Objetivo

Ao abrir pela primeira vez um repositório que não foi clonado pelo app, perguntar se a pessoa confia na origem. Até confiar, nada que execute programas definidos no repositório roda sem confirmação.

## Estado atual

- Leituras já neutralizam fsmonitor, filtros e textconv (`crates/arauto-git/src/cli.rs:237-300`).
- Escritas (commit com hooks, checkout com filtros) rodam sem perguntar.

## Escopo

- Lista de confiança no app (SQLite do `arauto-store` ou config do app), por caminho canônico.
- Clonar pelo app e `git init` pelo app marcam como confiável.
- Não confiável: escritas rodam com `core.hooksPath` vazio e filtros neutralizados; o app mostra a barra "Modo restrito: hooks e filtros desligados. Confiar neste repositório".
- Configurações: lista de repositórios confiáveis com remover.

**Fora do escopo:**

- Sandbox de processo.

## Contrato

Comandos `trust_repo(path)`, `untrust_repo(path)`, `is_trusted(path)`; `RepoSummary` ganha `trusted: bool`.

## Critérios de aceite

- Repositório com hook `pre-commit` que cria um arquivo: não confiável, o commit não cria o arquivo; confiável, cria.
- Clonar pelo app já abre confiável.
- Filtro `clean` definido no `.git/config` não roda em modo restrito.

## Testes que vêm primeiro

- Teste de integração em `ops/tests.rs` com hook que escreve um marcador, nos dois modos.
- Teste do store: confiança por caminho canônico (symlink e caminho relativo resolvem igual).

## Arquivos

- crates/arauto-git/src/{cli.rs,ops.rs}
- crates/arauto-store/src/
- src-tauri/src/{commands.rs,state.rs}
- ui/src/app/ (barra no shell, seção em settings)

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
