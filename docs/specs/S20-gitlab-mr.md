# S20: GitLab: merge requests

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F3 | 3 | Sonnet, esforço alto | S19 |

Branch: `etapa/gitlab-mr`. Regras e definição de pronto em [README](README.md).

## Objetivo

Paridade total com as telas de PR para MRs: listar, ver, criar com todos os campos, editar, comentar, aprovar, merge e auto-merge.

## Estado atual

- Telas de PR em `ui/src/app/features/pulls/`, store em `core/forge/pulls.store.ts`.

## Escopo

- `impl Forge for GitLab` para pulls, pull, create_pull (num POST só: milestone, labels, assignee_ids, reviewer_ids, `Draft:`, squash, remove_source_branch, `merge_after` se ≥ 17.8), compare, collaborators (membros), comment (notes), review (approve/unapprove), merge e rebase, auto-merge (`merge_when_pipeline_succeeds`).
- Templates de MR do projeto (`.gitlab/merge_request_templates/`).
- Milestones de grupos ancestrais incluídos.
- Projeto por id codificado (`grupo%2Fsub%2Fprojeto`).
- Textos dizem "merge request" no GitLab e "pull request" no GitHub.

**Fora do escopo:**

- Comentários na linha do GitLab (seguem depois de S17).

## Contrato

Mesmos comandos da trait; nenhum comando novo.

## Critérios de aceite

- O mesmo roteiro (criar MR com todos os campos → aprovar → merge) passa num GitLab simulado.
- Campo sem suporte na versão fica oculto; sem permissão aparece com motivo.

## Testes que vêm primeiro

- `wiremock` com respostas reais gravadas do GitLab 17.1 e atual para cada endpoint.
- Conversão para os tipos neutros (estado, draft, aprovações).

## Arquivos

- crates/arauto-forge/src/gitlab/
- ui/src/app/features/pulls/ (rótulos por provedor)

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
