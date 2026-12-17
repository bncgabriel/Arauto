# Specs do que falta na v1 e na F5

Cada arquivo `Sxx-nome.md` descreve um módulo que ainda não foi iniciado (levantamento de 2026-12-17 contra o [plano](../plano-implementacao.md)). Cada módulo vira uma tarefa para **um agente**. O agente trabalha por SDD e TDD:

1. **Spec (SDD).** Lê o código citado em "Estado atual" e confere com `arquivo:linha`. Completa a spec no próprio arquivo, na seção "Detalhamento do agente", com contrato final, casos de borda e a lista de testes. Consulta o advisor (Opus) antes de seguir.
2. **Testes primeiro (TDD).** Escreve os testes da seção "Testes que vêm primeiro" e roda para ver **falharem** pelo motivo certo.
3. **Implementação.** Faz o mínimo para os testes passarem, depois refatora com tudo verde.
4. **Pronto.** Todos os itens de "Definição de pronto" abaixo passam. O agente consulta o advisor de novo antes de entregar.

## Regras para todo agente

- **Branch própria** `etapa/<nome-do-módulo>`, saída do `main` local, em worktree própria. Nada empilhado em outra etapa.
- Comandos git na interface e no código usam `git switch`, nunca `git checkout`.
- **Não commitar, não dar push, não abrir PR.** Deixar o trabalho na worktree e devolver, no fim, a mensagem de commit proposta (em português, no estilo do `git log`: "Área: o que mudou, em linguagem de usuário"). O usuário aprova o texto antes do commit.
- Nenhuma atribuição de IA em nada: nem `Co-Authored-By`, nem "Generated with".
- Nada de marcas, nomes ou ícones copiados de outros produtos (o projeto vai ser open source).
- Textos da interface em português do Brasil, no tom das telas existentes.
- Mexer só nos arquivos listados em "Arquivos". Se precisar de outro, explicar no relatório final.
- Pontos de encontro entre módulos, só com acréscimos (sem reordenar nem reformatar o que já existe):
  - `src-tauri/src/commands.rs` e o `generate_handler!`;
  - `ui/src/app/core/ipc/ipc.service.ts`;
  - `ui/src/app/core/ipc/bindings/` (gerado pelo `ts-rs` no `cargo test`);
  - `crates/arauto-forge/src/lib.rs`;
  - `Cargo.toml`, `Cargo.lock`, `ui/package.json`.

## Definição de pronto (vale para todos)

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`, com as fixtures geradas por `fixtures/gen.sh` e por `ARAUTO_OBJECT_FORMAT=sha256 fixtures/gen.sh` quando o módulo lê repositório
- Bindings do `ts-rs` atualizados (o CI compara)
- `cd ui && npm run lint && npx ng test --watch=false && npm run format:check`
- Critérios de aceite da spec conferidos um a um no relatório final

## Ferramentas de teste do projeto

- **Rust:** testes de integração contra `fixtures/out/*` (ver `crates/arauto-git/src/ops/tests.rs`), snapshots com `insta` (`crates/arauto-graph/src/tests.rs`).
- **HTTP:** `wiremock` (ver `crates/arauto-forge/src/device.rs:181` e os testes no fim de `github.rs`).
- **Interface:** vitest com `*.spec.ts` ao lado do arquivo (ver `core/repo/branch-drag.spec.ts`). Lógica pura sai do componente para um `.ts` próprio e é testada ali.

## Ondas

Módulos sem dependência pendente rodam em paralelo, cada um na sua worktree e na sua branch. Um módulo que depende de outro pode começar só pelo passo 1 (spec) e para ali. Quando a dependência é revisada, commitada com a mensagem aprovada e mesclada no `main`, o chat principal avisa o agente dependente. O agente então traz o `main` para a branch dele com `git merge main` e segue para os passos 2 a 4.

Se o limite de uso de 5 horas acabar no meio, o chat principal agenda a continuação para logo depois da renovação.

| Onda | Módulos | Modelo |
| --- | --- | --- |
| 0 | S00 trait Forge | Sonnet (esforço alto) |
| 1 | S01 a S12 (local, sem rede) | Haiku: S02, S03. Sonnet: os demais. S12 com esforço alto |
| 2 | S13 a S18 (forge, depende de S00) | Sonnet |
| 3 | S19, depois S20, depois S21 (GitLab, em sequência) | Sonnet (S20 com esforço alto) |
| 4 | S22 i18n (sozinho), depois S23 acessibilidade | Sonnet |
| 5 | S24 distribuição, S25 E2E, S26 noturno e metas | Sonnet |
| 6 (F5, opcional) | S27 a S35 | Sonnet; S30 Haiku |

**Advisor:** cada agente consulta o advisor (Opus) em dois momentos, antes de implementar (spec e testes prontos) e antes de entregar. A revisão final do diff é feita pelo chat principal, antes do commit.
