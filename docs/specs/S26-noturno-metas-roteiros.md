# S26: CI noturno, metas medidas e roteiros

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 5 | Sonnet | S20, S21 |

Branch: `etapa/noturno-metas-roteiros`. Regras e definição de pronto em [README](README.md).

## Objetivo

Fechar a verificação do plano: GitLab CE real, benchmark do kernel Linux e metas registradas.

## Estado atual

- `fixtures/linux.sh` baixa o kernel; `crates/arauto-git/examples/graph_bench.rs` mede o grafo.

## Escopo

- `.github/workflows/nightly.yml`: GitLab CE em Docker (17.1 e atual) rodando os testes de integração do adaptador com `#[ignore]` liberado por variável; benchmark no kernel com abertura, status e memória como artefato.
- `docs/metas.md` com cada meta do plano, como medir e o último valor.
- `docs/roteiros/F1.md` a `F4.md` com o roteiro manual de cada fase.

**Fora do escopo:**

- Windows no noturno (fica para depois).

## Contrato

Sem contrato novo.

## Critérios de aceite

- Noturno roda e publica o artefato de benchmark.
- Cada linha da tabela de metas do plano aparece em `docs/metas.md`.

## Testes que vêm primeiro

- Testes de integração GitLab marcados `#[ignore]` que rodam contra o contêiner.

## Arquivos

- .github/workflows/nightly.yml
- docs/
- crates/arauto-forge/tests/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
