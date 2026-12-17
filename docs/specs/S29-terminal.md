# S29: Terminal integrado

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F5 | 6 (opcional) | Sonnet | nenhuma |

Branch: `etapa/terminal`. Regras e definição de pronto em [README](README.md).

## Objetivo

Terminal na pasta do repositório (xterm.js + `portable-pty`), com autocompletar de comandos git.

## Estado atual

- Nada implementado (busca no código em 2026-12-17). O agente confirma e lista o que puder reaproveitar.

## Escopo

- Painel inferior abre e fecha com atalho.
- PTY por aba; fecha junto com a aba.
- Autocompletar de subcomandos e nomes de branch.

**Fora do escopo:**

- Qualquer coisa fora do objetivo acima.

## Contrato

Definido pelo agente no detalhamento e aprovado pelo advisor antes dos testes.

## Critérios de aceite

- O objetivo funciona no app de ponta a ponta.
- Erros aparecem em português com ação sugerida.

## Testes que vêm primeiro

- Rust: criar PTY, escrever e ler eco.
- vitest: sugestões de autocompletar.

## Arquivos

- src-tauri/src/ (novo pty.rs)
- ui/src/app/features/ (novo terminal/)
- ui/package.json

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
