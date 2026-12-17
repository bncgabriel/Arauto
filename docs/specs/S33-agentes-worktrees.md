# S33: Agentes em worktrees

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F5 | 6 (opcional) | Sonnet | S08, S29 |

Branch: `etapa/agentes-worktrees`. Regras e definição de pronto em [README](README.md).

## Objetivo

Uma worktree e um terminal por sessão de agente de código.

## Estado atual

- Nada implementado (busca no código em 2026-12-17). O agente confirma e lista o que puder reaproveitar.

## Escopo

- Depende de S08 e S29: criar worktree + terminal com um comando configurável; painel lista sessões e o diff de cada uma.

**Fora do escopo:**

- Qualquer coisa fora do objetivo acima.

## Contrato

Definido pelo agente no detalhamento e aprovado pelo advisor antes dos testes.

## Critérios de aceite

- O objetivo funciona no app de ponta a ponta.
- Erros aparecem em português com ação sugerida.

## Testes que vêm primeiro

- Integração: criar e remover sessão limpa worktree e PTY.

## Arquivos

- ui/src/app/features/
- src-tauri/src/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
