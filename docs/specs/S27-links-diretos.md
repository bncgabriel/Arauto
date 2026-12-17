# S27: Links diretos

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F5 | 6 (opcional) | Sonnet | nenhuma |

Branch: `etapa/links-diretos`. Regras e definição de pronto em [README](README.md).

## Objetivo

Abrir repositório, branch ou commit pelo protocolo `arauto://` (`tauri-plugin-deep-link`).

## Estado atual

- Nada implementado (busca no código em 2026-12-17). O agente confirma e lista o que puder reaproveitar.

## Escopo

- `arauto://open?path=...`, `arauto://clone?url=...`, `arauto://commit?repo=...&sha=...`.
- Validação estrita dos parâmetros; nunca executa nada sem confirmação.

**Fora do escopo:**

- Qualquer coisa fora do objetivo acima.

## Contrato

Definido pelo agente no detalhamento e aprovado pelo advisor antes dos testes.

## Critérios de aceite

- O objetivo funciona no app de ponta a ponta.
- Erros aparecem em português com ação sugerida.

## Testes que vêm primeiro

- Parser de URL com casos maliciosos (caminho relativo, `..`, URL `file://`, parâmetros repetidos).

## Arquivos

- src-tauri/
- ui/src/app/core/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
