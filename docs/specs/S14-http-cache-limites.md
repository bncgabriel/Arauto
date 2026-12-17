# S14: Cache HTTP com ETag e limites de requisição

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F3 | 2 | Sonnet | S00 |

Branch: `etapa/http-cache-limites`. Regras e definição de pronto em [README](README.md).

## Objetivo

Reduzir chamadas à API com cache condicional e lidar com limite de requisições sem erro seco.

## Estado atual

- Lê `x-ratelimit-remaining` em `crates/arauto-forge/src/github.rs:867`; sem cache nem backoff.

## Escopo

- Cache em SQLite por (conta, URL): guarda `ETag`/`Last-Modified` e corpo; envia `If-None-Match`; 304 usa o corpo guardado.
- 403/429 com `Retry-After` ou `X-RateLimit-Reset`: espera com backoff exponencial até 3 tentativas para leituras; escritas não repetem.
- Evento `forge://rate-limit { reset_at }` e aviso discreto na interface.
- Nada de token no cache (chave usa id da conta).

**Fora do escopo:**

- Cache de GraphQL.

## Contrato

Evento novo; sem comando novo.

## Critérios de aceite

- Segunda listagem de PRs recebe 304 e devolve o mesmo resultado.
- Com limite estourado, a tela mostra "Limite da API atingido, volta às HH:MM".
- Um teste procura o token no arquivo SQLite e não acha.

## Testes que vêm primeiro

- `wiremock`: 200 com ETag e depois 304; 429 com `Retry-After: 1`; 403 com `x-ratelimit-remaining: 0`; escrita não repete.
- Teste do store: chave do cache não contém token.

## Arquivos

- crates/arauto-forge/src/ (novo http_cache.rs, github.rs)
- crates/arauto-store/src/
- ui/src/app/core/forge/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
