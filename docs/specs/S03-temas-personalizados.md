# S03: Temas personalizados por JSON

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F1 | 1 | Haiku | nenhuma |

Branch: `etapa/temas-personalizados`. Regras e definição de pronto em [README](README.md).

## Objetivo

Importar e exportar um tema como JSON que sobrescreve os tokens CSS de cor.

## Estado atual

- Tema claro, escuro e do sistema, e cor de destaque em `ui/src/app/core/settings/settings.store.ts:50` e `:172-190`.
- Tokens em `ui/src/styles.css`.

## Escopo

- Formato `{ "name": string, "base": "light"|"dark", "tokens": { "--bg": "#rrggbb", ... } }`, só tokens que já existem em `styles.css`.
- Configurações > Aparência: "Importar tema", "Exportar tema atual", lista de temas importados e excluir.
- Validação: chave desconhecida ou cor inválida é ignorada com aviso; nunca injeta CSS arbitrário.

**Fora do escopo:**

- Editor visual de cores.
- Fontes no tema.

## Contrato

Só interface; temas salvos nas configurações existentes.

## Critérios de aceite

- Importar um JSON válido aplica as cores na hora.
- Um valor como `red; background:url(x)` é recusado.
- Exportar e importar de volta produz o mesmo tema.

## Testes que vêm primeiro

- vitest para `theme-json.ts`: valida cores (`#rgb`, `#rrggbb`, `#rrggbbaa`), rejeita tokens fora da lista, ida e volta export/import.

## Arquivos

- ui/src/app/core/settings/ (novo theme-json.ts e .spec.ts, settings.store.ts)
- ui/src/app/features/settings/settings-page.*

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
