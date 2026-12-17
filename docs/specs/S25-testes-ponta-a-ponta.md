# S25: Testes ponta a ponta

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 5 | Sonnet | S22 |

Branch: `etapa/testes-ponta-a-ponta`. Regras e definição de pronto em [README](README.md).

## Objetivo

Cobrir os fluxos principais com o app real rodando.

## Estado atual

- Só testes de unidade e integração.

## Escopo

- `tauri-driver` + WebdriverIO no Linux (Xvfb) no CI.
- Fluxos: abrir repositório de fixture, rolar o grafo, stage e commit, criar branch, merge com conflito e resolução, desfazer.
- Perfil limpo por teste (XDG_* temporários, como `scripts/dev.sh --novo`).

**Fora do escopo:**

- Fluxos de GitHub e GitLab reais.

## Contrato

Sem contrato novo; atributos `data-testid` nas telas cobertas.

## Critérios de aceite

- Suite roda no CI em menos de 10 min e passa duas vezes seguidas.

## Testes que vêm primeiro

- Os próprios testes E2E.

## Arquivos

- novo e2e/
- .github/workflows/ci.yml (job novo)
- ui/src/ (só `data-testid`)

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
