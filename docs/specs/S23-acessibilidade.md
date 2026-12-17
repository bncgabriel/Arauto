# S23: Navegação por teclado e contraste AA

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 4 | Sonnet | S22 |

Branch: `etapa/acessibilidade`. Regras e definição de pronto em [README](README.md).

## Objetivo

Tudo acessível por teclado, com foco visível e contraste AA nos temas claro e escuro.

## Estado atual

- Atalhos centrais existem; não há auditoria automática.

## Escopo

- Ordem de foco lógica em todas as telas; grafo navegável com setas (linha selecionada anunciada por `aria-live`).
- Diálogos com foco preso e Esc para fechar.
- `axe-core` nos testes de componente das telas principais; contraste dos tokens checado por script.

**Fora do escopo:**

- Leitor de tela no canvas além da linha selecionada.

## Contrato

Sem contrato novo.

## Critérios de aceite

- axe sem violações sérias nas telas principais.
- Todos os pares de token texto/fundo com contraste ≥ 4,5:1 nos dois temas.

## Testes que vêm primeiro

- vitest + axe-core em jsdom para cada tela principal.
- Teste de contraste lendo os tokens de `styles.css`.

## Arquivos

- ui/src/ (templates e estilos)
- ui/package.json

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
