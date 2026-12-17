# S31: Repositórios no WSL 2

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F5 | 6 (opcional) | Sonnet | nenhuma |

Branch: `etapa/wsl`. Regras e definição de pronto em [README](README.md).

## Objetivo

Detectar caminho `\\wsl$` ou `\\wsl.localhost` e usar o git de dentro do WSL.

## Estado atual

- Nada implementado (busca no código em 2026-12-17). O agente confirma e lista o que puder reaproveitar.

## Escopo

- Runner do git com `wsl.exe -d <distro> git ...` para esses caminhos; tradução de caminhos nos dois sentidos.

**Fora do escopo:**

- Qualquer coisa fora do objetivo acima.

## Contrato

Definido pelo agente no detalhamento e aprovado pelo advisor antes dos testes.

## Critérios de aceite

- O objetivo funciona no app de ponta a ponta.
- Erros aparecem em português com ação sugerida.

## Testes que vêm primeiro

- Tradução de caminhos (função pura) com vários formatos; integração só no Windows.

## Arquivos

- crates/arauto-git/src/cli.rs

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
