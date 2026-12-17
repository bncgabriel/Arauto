# S02: Repositórios favoritos

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F1 | 1 | Haiku | nenhuma |

Branch: `etapa/favoritos`. Regras e definição de pronto em [README](README.md).

## Objetivo

Marcar repositórios como favoritos e vê-los no topo da tela inicial e da palette.

## Estado atual

- Recentes em `ui/src/app/core/repo/repo.store.ts:13` (`RECENT_KEY`) e `:86`.
- Tela inicial em `ui/src/app/features/home/`.
- Palette lista recentes em `ui/src/app/features/palette/palette.ts`.

## Escopo

- Estrela ao lado de cada repositório na tela inicial; favoritos numa seção própria acima dos recentes.
- Favoritos não saem da lista quando o limite de recentes é atingido.
- Palette mostra favoritos primeiro.

**Fora do escopo:**

- Pastas ou grupos de favoritos.
- Sincronizar entre máquinas.

## Contrato

Só interface; persistência em localStorage com chave `arauto.favoriteRepos`, leitura tolerante a JSON inválido.

## Critérios de aceite

- Marcar um repositório o coloca na seção Favoritos e a estrela fica preenchida.
- Desmarcar devolve para Recentes.
- Repositório favorito que não existe mais no disco aparece esmaecido com a ação "Remover".

## Testes que vêm primeiro

- vitest para `favorites.ts`: alternar, ordem estável, JSON corrompido vira lista vazia, sem duplicatas por caminho.
- vitest da ordenação da palette com favoritos.

## Arquivos

- ui/src/app/core/repo/ (novo favorites.ts e .spec.ts)
- ui/src/app/features/home/
- ui/src/app/features/palette/palette.ts

## Detalhamento do agente

### Estado atual conferido (2026-12-17)

- `ui/src/app/core/repo/repo.store.ts:13` `RECENT_KEY = 'arauto.recentRepos'`; `:15` `MAX_RECENT = 10`; `:86` `recent` signal lido do localStorage; `:374` `remember` corta a lista em `MAX_RECENT`; `:379` `forget(path)` remove da lista de recentes. `remember` é privado.
- `ui/src/app/features/home/home.html:36-77`: `<section class="recent">` dentro de `.columns` (grid de 2 colunas, `home.css:74`). Cada linha é `.recent-row` com botão de abrir e botão `×` (`forget`).
- `ui/src/app/features/palette/palette.ts:103-131`: grupos "Abas abertas" e "Recentes" (recentes excluem abas abertas). Não há grupo de favoritos. `add()` aplica `LIMIT = 6` por grupo.
- `ui/src/app/core/ipc/ipc.service.ts:60` `interface Commands` (mapa tipado; `forge_logout` em `:143`); `:210` `call`.
- `src-tauri/src/commands.rs:40` `generate_handler![`, fecha em `:134`; `user_path` em `:157`; `vault` em `:924` usa `tauri::async_runtime::spawn_blocking` (padrão a seguir).
- Comando de existência de caminho: não existe (grep sem resultado). `package.json` não tem `@tauri-apps/plugin-fs`.
- `ui/node_modules` ligado por symlink (não commitado).

### Contrato final

**Exceção a "só interface" (decisão do advisor):** a única mudança fora do frontend é o comando IPC `paths_missing(paths: Vec<String>) -> Vec<String>` (assíncrono, `spawn_blocking`, `user_path` + `is_dir`), em `src-tauri/src/commands.rs` (fim do arquivo e fim do `generate_handler!`) e no mapa `Commands` de `ipc.service.ts`. Motivo: o critério "esmaecido quando não existe no disco" precisa saber, ao abrir a home, se a pasta existe. `@tauri-apps/plugin-fs` foi descartado (pacote npm novo, capability e Cargo).

Arquivo novo `ui/src/app/core/repo/favorites.ts`:

- `interface FavoriteRepo { path: string; name: string }`
- `readFavorites(raw: string | null): FavoriteRepo[]`: `null`, JSON inválido, valor que não é array → `[]`. Itens sem `path`/`name` string são descartados. Duplicatas por `path` ficam só na primeira ocorrência. Ordem preservada.
- `toggleFavorite(list, repo): FavoriteRepo[]`: se `repo.path` já está, remove; senão acrescenta no fim. Não muta a lista de entrada.
- `isFavorite(list, path): boolean`.
- `withoutFavorites<T extends { path: string }>(items: T[], favorites: FavoriteRepo[]): T[]`: filtra os itens cujo `path` é favorito (mantém ordem).
- `paletteRepos<T extends {path: string}, R extends {path: string}>(tabs: T[], recent: R[], favorites: FavoriteRepo[]): { favorites: FavoriteRepo[]; tabs: T[]; recent: R[] }`: favoritos na ordem guardada; abas como vieram; recentes sem os que são aba aberta **e** sem os favoritos. Função pura, usada pelo `palette.ts`.
- `@Injectable({ providedIn: 'root' }) class FavoritesStore`:
  - `favorites` signal, inicial `readFavorites(localStorage.getItem('arauto.favoriteRepos'))` dentro de try/catch;
  - `missing` signal de `Set<string>`;
  - `toggle(repo)`: alterna, grava em localStorage (try/catch), chama `refreshMissing()` e, quando o repositório sai dos favoritos, chama `RepoStore.rememberRecent(path, name)` (é aqui que "desmarcar devolve para Recentes", não na home);
  - `remove(path)`: tira da lista (usado pelo "Remover" de ausente);
  - `refreshMissing()`: se `ipc.available` é falso, não faz nada; senão chama `paths_missing` com todos os caminhos dos favoritos e guarda o resultado em `missing`. Chamado no construtor do store, no construtor de `FavoritesSection` (a seção é recriada cada vez que a home aparece), a cada `toggle` e a cada `remove`. Erro de IPC: `missing` fica vazio, sem mensagem.

Mudanças nos arquivos existentes (só acréscimo, sem reordenar):

- `repo.store.ts`: método público `rememberRecent(path, name)`: se já está em recentes, não faz nada; senão acrescenta no fim com `openedAt: 0` e corta em `MAX_RECENT` descartando o último. Usa o `persist` já existente.
- `home/favorites-section.ts/.html/.css` (componente novo, `app-favorites`): lista os favoritos com botão para abrir, estrela e "Remover" quando ausente (linha esmaecida, texto "Não encontrado no disco"). Injeta `FavoritesStore` e `RepoStore` sozinho. A tag `<app-favorites />` fica em `home.html` **antes** de `.columns`, como faixa própria acima das duas colunas, e não dentro de `<section class="recent">`; o host usa `:host { display: contents }`, então não aparece espaço extra quando não há favoritos e o grid de `.columns` não muda.
- `home.html`/`home.ts`: recentes ganham botão de estrela (`aria-pressed="false"`, rótulo "Favoritar X") e passam a excluir favoritos (`withoutFavorites`).
- `palette.ts`: a lista de repositórios sai de `paletteRepos(...)`. Grupo "Favoritos" vem **antes** de "Abas abertas" (só no modo sem prefixo). "Recentes" usa a lista já filtrada.

### Casos de borda

- JSON corrompido, `null`, objeto no lugar de array, itens com tipo errado → lista vazia ou filtrada, sem lançar.
- Mesmo caminho duas vezes em `readFavorites` → uma entrada.
- `toggleFavorite` com caminho já favorito e nome diferente → remove (identidade é o `path`).
- localStorage indisponível (`setItem` lança) → toggle funciona em memória.
- Favorito fora dos 10 recentes continua aparecendo (lista própria, não limitada por `MAX_RECENT`).
- Na palette, o mesmo repositório pode aparecer em "Favoritos" e em "Abas abertas"; é intencional (favoritos vêm primeiro).
- `paths_missing` com lista vazia devolve vazia sem tocar no disco.
- Caminho com `~` ou espaços nas pontas passa por `user_path`, como em `repo_open`.

### Lista final de testes (vêm antes da implementação)

`ui/src/app/core/repo/favorites.spec.ts`:
1. `toggleFavorite` acrescenta no fim e remove quando o caminho já está (alternar).
2. Alternar um item do meio mantém a ordem dos demais; ligar de novo o põe no fim (ordem estável).
3. `readFavorites`: `null`, `'{"x":1}'`, `'não é json'` → `[]`.
4. `readFavorites` descarta itens inválidos e deduplica por `path` mantendo a primeira ocorrência.
5. `withoutFavorites` remove favoritos de uma lista de recentes e mantém a ordem.
6. `paletteRepos` põe favoritos primeiro, tira de recentes favoritos e abas abertas, e não altera as abas.
7. `FavoritesStore` (TestBed): `toggle` persiste em `arauto.favoriteRepos` e uma nova leitura devolve a mesma lista.
8. `FavoritesStore` (TestBed): `toggle` duas vezes no mesmo repositório o devolve para `RepoStore.recent()` (critério "desmarcar devolve para Recentes").
9. `FavoritesStore`: localStorage que lança em `setItem` não derruba o `toggle`.

Rust (`src-tauri/src/commands.rs`, módulo `tests` existente): `paths_missing_lists_only_what_is_not_a_folder` (caminho que é pasta fica de fora; o que não existe volta; lista vazia devolve vazia).

### Como os testes devem falhar

Antes de criar `favorites.ts`, os specs falham com "não foi possível resolver o módulo" (confirmado). Depois dos stubs, falham por asserção.

### Registro de execução

- Branch renomeada de `t3/favoritos-s02` para `etapa/favoritos` (criada a partir de `main`).
- Advisor (checkpoint 1): aprovou o comando IPC assíncrono; pediu `paletteRepos` no lugar de `favoritesFirst`, componente próprio para a seção e `ipc.available` antes de chamar o comando.
- `missingPaths` foi removida (sem uso em produção; a checagem é do comando Rust), junto com o teste de mesmo efeito.
- Checagem: `src-tauri/src/commands.rs` ganhou `paths_missing_lists_only_what_is_not_a_folder` (teste do comando, no módulo `tests` existente).
- `ui/src/app/core/ipc/bindings/ErrorCode.ts` é regenerado pelo `cargo test` com a variante `unsupported_provider`, que não existe nesta árvore (sobra de build compartilhado no `CARGO_TARGET_DIR`). Restaurado com `git restore` e não faz parte do módulo.
