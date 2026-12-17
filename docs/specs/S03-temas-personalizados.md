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

### Estado atual conferido (2026-12-17)

- `ui/src/app/core/settings/settings.store.ts:50` campo `theme: Theme`; `:21` tipo `Theme`; `:36-74` interface `Settings`; `:76-106` `DEFAULT_SETTINGS`.
- `settings.store.ts:171-174` `appliedTheme` (resolve "system"); `:177` persistência em `localStorage` a cada mudança; `:185-195` efeito que escreve `data-theme` no `<html>` e `--accent` inline (`:190`).
- `ui/src/styles.css:7-72` tokens do `:root` (tema escuro). `:75-134` sobrescritas do `[data-theme='light']`. Tokens derivados em `color-mix` (`--accent-hover`, `--accent-border`, `--accent-text` no claro etc.) não têm hex. `--font-ui`, `--font-mono` e `--code-size` não são cores.
- `ui/src/app/features/settings/settings-page.ts:82-86` lista `themes`; `settings-page.html`, seção `@case ('aparencia')` (linha 273), radios de tema logo no início.
- Não há IPC nem plugin de escrita de arquivo (só `dialog`, `opener`, `notification`). Exportar e importar ficam na interface: download por `Blob` e `<input type="file">`. Nada de Rust.
- O exemplo `--bg` da spec não existe em `styles.css`: o fundo é `--surface`. Nos testes uso `--surface`.

### Contrato final

Arquivo novo `ui/src/app/core/settings/theme-json.ts`, lógica pura, sem Angular:

- `THEME_TOKENS: readonly string[]`: os 51 tokens de cor de `styles.css` com valor hex no `:root`. Um teste compara com uma lista copiada do arquivo. Isso não pega mudanças futuras em `styles.css` (ver riscos).
- `interface ThemeFile { name: string; base: 'light' | 'dark'; tokens: Record<string, string> }`.
- `interface ThemeReading { theme?: ThemeFile; warnings: string[]; error?: string }`.
- `isHexColor(value: unknown): value is string`: `#rgb`, `#rrggbb` ou `#rrggbbaa`, sem espaços, com regex ancorada.
- `readTheme(value: unknown): ThemeReading`: valida um objeto já lido do JSON.
- `parseTheme(text: string): ThemeReading`: `JSON.parse` + `readTheme`. JSON inválido vira `error`.
- `serializeTheme(theme: ThemeFile): string`: JSON com dois espaços e quebra de linha final.

Regras de `readTheme`:

- Raiz que não é objeto, ou `name` vazio ou sem texto após `trim`, ou `base` que não seja `"light"`/`"dark"`, ou `tokens` presente que não seja objeto: `error` com mensagem em português. Nada é importado.
- `name` é guardado com `trim()`.
- `tokens` ausente vale `{}`.
- Chave que não está em `THEME_TOKENS`: vai para `warnings` (`Token desconhecido ignorado: --x`) e não entra.
- Chave válida com valor que não é hex: `warnings` (`Cor inválida ignorada em --x`), trecho do valor com no máximo 40 caracteres. Não entra.
- O resto entra em `tokens`, na ordem do arquivo, sem normalizar hex.

`SettingsStore` (`settings.store.ts`):

- Novos campos em `Settings`: `importedThemes: ThemeFile[]` (padrão `[]`) e `activeTheme: string` (nome do tema em uso; `''` = nenhum).
- `load()`: `importedThemes` sanitizado com `readTheme` (entradas inválidas somem); `activeTheme` vira `''` se não existir na lista.
- `appliedTheme`: se há tema importado em uso, devolve a `base` dele. Senão, a lógica de antes. Assim as sobrescritas do claro/escuro batem com o fundo.
- Efeito de aparência: remove antes todos os `THEME_TOKENS` do `<html>` (`style.removeProperty`), depois aplica `--accent` e o resto como hoje, e por fim os `tokens` do tema em uso com `style.setProperty`. Consequência: enquanto um tema importado está em uso, ele manda na cor de destaque também (`--accent` é um token).
- Grafo (`features/graph/graph-view.ts`): a cor do canvas vem de `themeColors`, com cache. A chave do cache passa a ser base + tokens do tema em uso, e o efeito de redesenho lê `activeFile()`. Sem isso, importar um tema com a mesma base não repintava e o cache devolvia cores antigas.
- Novos métodos: `importTheme(theme)` (troca pelo mesmo nome ou acrescenta e já deixa em uso); `useTheme(name)` (`''` limpa); `deleteTheme(name)` (se era o em uso, limpa); `currentTheme(): ThemeFile` (o em uso, ou `{ name: 'Tema atual', base: appliedTheme(), tokens: {} }`).

Tela (`settings-page.*`):

- Nova subseção "Temas personalizados" depois de "Tema", na seção Aparência. Botões "Importar tema…" (abre `<input type="file" accept=".json,application/json">` oculto), "Exportar tema atual".
- Lista de temas importados: nome, base em português ("base clara"/"base escura"), "Em uso" para o ativo, botões "Usar" (desabilitado no ativo) e "Excluir". Lista vazia: "Nenhum tema importado."
- Aviso após importar ou falhar: sucesso ("Tema “x” aplicado.") mais os `warnings` em lista; erro com `error`. Em `role="status"`.
- Os radios de tema (Escuro, Claro, Seguir o sistema) passam a limpar o tema importado (`activeTheme: ''`), para o usuário voltar ao controle.
- Exportar: `Blob` JSON com `serializeTheme(currentTheme())` e nome de arquivo `slug(name).json` (fallback `tema.json`), via `<a download>`.

### Casos de borda

- JSON quebrado, arquivo vazio, raiz em lista ou `null`.
- `name` só com espaços; `base` em maiúsculas ("Dark") é inválido.
- Cor `red; background:url(x)`, `#12`, `#12345`, `rgb(0,0,0)`, `var(--x)`, número ou `null`: todos recusados.
- Chave `__proto__` ou `constructor`: é "desconhecida" e sai com aviso.
- Importar com nome já existente troca o tema antigo, sem duplicar.
- Excluir o tema em uso volta ao tema do sistema/escuro/claro escolhido, sem resíduo de cor no `<html>`.
- Tema em uso com `base: 'light'` e preferência "Escuro": `data-theme` sai `light`.

### Testes que vêm primeiro

`ui/src/app/core/settings/theme-json.spec.ts`:

1. `isHexColor` aceita `#abc`, `#aabbcc`, `#aabbccdd` (maiúsculas também) e recusa `red`, `#abcd`, `#12345`, `#ggg`, `red; background:url(x)`, `rgb(0,0,0)`, `var(--x)`, `''`, `null`, `123`.
2. `THEME_TOKENS` bate exatamente com a lista de tokens hex do `:root` de `styles.css` (copiada do arquivo); sem `--font-*`, `--code-size` nem `color-mix`.
3. `readTheme`: tema válido vira `ThemeFile` sem warnings.
4. Token fora da lista (`--bg`, `__proto__`) vira warning e não entra em `tokens`.
5. Cor inválida (`red; background:url(x)`) vira warning e não entra em `tokens`; a cor válida do mesmo arquivo entra.
6. `name` vazio, `base` inválido, raiz não-objeto e `tokens` não-objeto dão `error` e nenhum `theme`.
7. `parseTheme`: JSON quebrado dá `error` com a mensagem de JSON, sem lançar exceção.
8. Ida e volta: `parseTheme(serializeTheme(t)).theme` é igual a `t` (`toEqual`); o texto termina com `\n`.

`ui/src/app/core/settings/settings.store.spec.ts`, acréscimo:

9. `importTheme` deixa o tema em uso e, após `TestBed.tick()`, `--surface` do `<html>` vale a cor importada; `data-theme` segue a `base` do tema.
10. `deleteTheme` do tema em uso limpa `activeTheme` e tira `--surface` do `<html>`.
11. `load()` descarta, de `localStorage`, tema inválido e `activeTheme` que não existe.
12. `currentTheme()` sem tema importado devolve `base` atual e `tokens: {}`.

### Arquivos efetivos

- `ui/src/app/core/settings/theme-json.ts` (novo) e `theme-json.spec.ts` (novo)
- `ui/src/app/core/settings/settings.store.ts` e `settings.store.spec.ts` (acréscimo)
- `ui/src/app/features/settings/settings-page.ts`, `.html`, `.css`
- Fora da lista, justificado: `ui/src/app/features/graph/graph-view.ts` (chave do cache de cores do grafo, ver acima).

Nenhum pacote novo. Nenhum arquivo além do listado acima.

### Riscos e pendências

- **Lista de tokens sem conferência automática.** O runner do Angular não entrega `styles.css` como texto aos testes (`?raw` e `import.meta.glob` voltam vazios), e `@types/node` não está instalado. Se `styles.css` mudar, a lista em `theme-json.ts` e a do teste precisam ser atualizadas à mão.
- **Exportação por download.** `Blob` + `<a download>` não foi testado no WebKitGTK do Tauri nesta sessão. Confirmar no app.
- **Cor de destaque.** `--accent` é um token: enquanto um tema importado está em uso, ele manda na cor de destaque, e os botões de cor não têm efeito até o tema ser liberado.
- **Tema importado troca a base.** Com um tema em uso, `appliedTheme` vem da `base` dele, e o radio Escuro/Claro fica marcado mas não manda. Escolher um radio limpa o tema importado.
- **Exemplo da spec.** `--bg` não existe em `styles.css`; o fundo é `--surface`.
- **Redesenho do grafo** só verificado por leitura e build, sem execução no app.
