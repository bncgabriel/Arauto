# S17: Revisão de código com comentários na linha

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 2 | Sonnet | S00 |

Branch: `etapa/revisao-na-linha`. Regras e definição de pronto em [README](README.md).

## Objetivo

Comentar numa linha do diff do PR, sugerir alteração e responder conversas.

## Estado atual

- Revisão geral (aprovar, pedir mudanças) existe (`github.rs:767`); diff de PR em `features/pulls/`.

## Escopo

- Ler comentários de revisão (`/pulls/{n}/comments`) e ancorar por `path` + `line` + `side` no diff.
- Clicar no número da linha abre caixa de comentário; "Sugerir alteração" preenche um bloco ```suggestion.
- Comentários pendentes viram uma revisão só ao enviar (aprovar, comentar, pedir mudanças).
- Responder e marcar conversa como resolvida (GraphQL `resolveReviewThread`).

**Fora do escopo:**

- Aplicar sugestão localmente.

## Contrato

Tipos `ReviewComment`, `ReviewThread`; comandos `pull_review_threads`, `pull_review_submit(comments, event, body)`, `pull_reply`, `pull_resolve_thread`.

## Critérios de aceite

- Comentário enviado aparece ancorado na linha certa depois de recarregar.
- Comentário em linha que saiu do diff aparece como "desatualizado".

## Testes que vêm primeiro

- `wiremock`: criação de revisão com vários comentários num POST; resposta; resolver thread.
- vitest: mapeamento linha do diff → (path, line, side), incluindo linhas removidas e hunks múltiplos.

## Arquivos

- crates/arauto-forge/src/github.rs, types.rs
- src-tauri/src/commands.rs
- ui/src/app/features/pulls/
- ui/src/app/features/diff/diff-view.* (só a âncora clicável)

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
