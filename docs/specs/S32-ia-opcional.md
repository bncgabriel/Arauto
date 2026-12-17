# S32: IA opcional

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F5 | 6 (opcional) | Sonnet | nenhuma |

Branch: `etapa/ia-opcional`. Regras e definição de pronto em [README](README.md).

## Objetivo

Sugerir mensagem de commit, descrição de PR, explicar commit e sugerir resolução de conflito, com a chave do próprio usuário. Desligado por padrão.

## Estado atual

- Nada implementado (busca no código em 2026-12-17). O agente confirma e lista o que puder reaproveitar.

## Escopo

- Provedor configurável (endpoint compatível), chave no cofre.
- Mostra o que será enviado antes de enviar; nunca envia sem clique.
- Sem nome de provedor na interface além do que a pessoa configurar.

**Fora do escopo:**

- Qualquer coisa fora do objetivo acima.

## Contrato

Definido pelo agente no detalhamento e aprovado pelo advisor antes dos testes.

## Critérios de aceite

- O objetivo funciona no app de ponta a ponta.
- Erros aparecem em português com ação sugerida.

## Testes que vêm primeiro

- `wiremock` para o endpoint; montagem do prompt sem segredos (teste que procura `.env` e tokens no corpo).

## Arquivos

- crates/ (novo arauto-ai ou módulo em forge)
- ui/src/app/features/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
