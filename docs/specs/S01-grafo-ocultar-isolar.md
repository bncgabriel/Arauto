# S01: Ocultar e isolar branches no grafo

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F1 | 1 | Sonnet | nenhuma |

Branch: `etapa/grafo-ocultar-isolar`. Regras e definição de pronto em [README](README.md).

## Objetivo

Permitir esconder branches do grafo ou mostrar só algumas (isolar), com o filtro aplicado no cálculo das lanes.

## Estado atual

- `crates/arauto-graph/src/lib.rs` recebe commits em ordem topológica; não há parâmetro de filtro.
- `crates/arauto-repo/src/lib.rs` monta o walk a partir de todas as refs.
- Sidebar de branches em `ui/src/app/features/sidebar/`.

## Escopo

- Filtro `GraphFilter { hidden: Vec<String>, isolated: Vec<String> }` aplicado nas pontas do rev-walk (commits só alcançáveis por refs ocultas somem; isolar = walk só das refs escolhidas).
- Ações "Ocultar" e "Mostrar só esta" no menu de contexto da branch na sidebar, ícone de olho, e "Mostrar todas".
- Filtro persistido por repositório (localStorage da interface, chave por caminho).

**Fora do escopo:**

- Filtrar por autor ou data.
- Esconder tags isoladamente.

## Contrato

Comando `set_graph_filter(repo, filter)` que recalcula o grafo e emite `repo://changed`; `GraphFilter` com binding.

## Critérios de aceite

- Dado o fixture de merges cruzados, quando a branch `feature` é ocultada, então nenhum commit exclusivo dela aparece e as lanes continuam contínuas.
- Quando `main` é isolada, então só aparecem commits alcançáveis por `main`.
- HEAD nunca é ocultado: tentar ocultar a branch atual mostra aviso e não aplica.
- Reabrir o repositório mantém o filtro.

## Testes que vêm primeiro

- Snapshot `insta` do grafo com `hidden=[feature]` e com `isolated=[main]`, nos fixtures SHA-1 e SHA-256.
- Teste do repo: filtro vazio produz exatamente o grafo atual (regressão).
- vitest: serialização e leitura do filtro por repositório; HEAD não entra em `hidden`.

## Arquivos

- crates/arauto-graph/src/
- crates/arauto-repo/src/lib.rs
- src-tauri/src/commands.rs (acréscimo)
- ui/src/app/features/sidebar/
- ui/src/app/core/repo/ (novo graph-filter.ts)

## Detalhamento do agente

### Estado atual conferido

- `crates/arauto-graph/src/lib.rs:82` (`LaneState::push`) recebe um commit por vez em ordem topológica e não conhece refs. Com o filtro aplicado antes do walk, o motor de lanes não muda: o conjunto de commits já chega filtrado e fechado para baixo (todo pai de um commit visível também é visível, porque o walk parte só das pontas escolhidas). Por isso as lanes continuam contínuas, sem código novo no motor.
- `crates/arauto-git/src/read.rs:28` (`ref_tips`) devolve HEAD, branches, remotas e tags; `read.rs:107` (`walk_history`) caminha a partir das pontas dadas. Nenhum dos dois muda.
- `crates/arauto-repo/src/lib.rs:79` (`RepoSession::open`) pega todas as pontas (`:85`) e as passa ao walk (`:102`). É aqui que o filtro entra. O mapa de rótulos (`refs_by_commit`, `:88-96`) também sai das pontas.
- `src-tauri/src/commands.rs:175` (`load_session`) abre a sessão; `repo_refresh` (`:237`) e `repo_refresh_inner` (`:685`) recarregam a sessão pelo caminho, o que perderia o filtro. Eles passam a reaproveitar o filtro da sessão atual.
- `ui/src/app/features/sidebar/sidebar.html:63-110` lista as branches locais com menu de contexto (`.menu`), `:116-160` as remotas. `RepoStore.reloadGraph` (`ui/src/app/core/repo/repo.store.ts:259`) recarrega o grafo e incrementa `graphVersion`.
- Fixtures (`fixtures/gen.sh`): não existe branch `feature` no fixture `merges`; as branches dele são `feature-a` e `feature-b`, e as duas estão inteiramente mescladas em `main`, então ocultar uma delas não remove commit nenhum. Para o caso "commits exclusivos somem" os testes usam o fixture `conflict` (a branch `theirs` tem um commit que `main` não alcança) e um repositório temporário com a branch `feature` (como o teste existente em `arauto-repo`). Para isolar, `merges` serve: isolar `feature-b` remove os commits que só `main` alcança.

### Contrato final

- `GraphFilter { hidden: Vec<String>, isolated: Vec<String> }` (`Serialize + Deserialize + TS`, `Default`, binding `GraphFilter.ts`), em `crates/arauto-repo/src/filter.rs`, reexportado por `arauto_repo`.
- Nomes são os curtos de branch: `main` (local) e `origin/main` (remota). **Tags nunca entram em `hidden` nem em `isolated`** (fora do escopo).
- Semântica, num único lugar (`Selection`):
  1. Nomes que não existem como branch local ou remota são ignorados (filtro velho, branch apagada).
  2. `isolated` (depois de ignorar os inexistentes) vazio: o walk parte de todas as pontas, **menos** as branches em `hidden`. Com `isolated` não vazio: parte só das branches isoladas, menos as de `hidden`.
  3. A branch atual nunca é ocultada: ela é removida de `hidden` na hora de montar a seleção (assim o filtro guardado continua válido se a pessoa trocar de branch, sem erro no refresh), e a ponta `HEAD` entra no walk (também com HEAD solto).
  4. Com `isolated` ativo, a ponta `HEAD` **não** entra no walk: "mostrar só `main`" mostra só o que `main` alcança.
  5. Com qualquer filtro ativo, tags não são raiz do walk (senão uma tag num commit da branch oculta o manteria). Tags e `HEAD` continuam como rótulo nos commits visíveis. Rótulos de branches ocultas ou não isoladas somem dos commits visíveis.
  6. Filtro vazio (ou que não casa com nenhuma branch) usa exatamente o caminho de hoje: todas as pontas, todos os rótulos.
- `RepoSession::open_filtered(path, &GraphFilter, on_progress)`; `open` chama com o filtro vazio. `RepoSession::filter()` devolve o filtro pedido (não o normalizado), para o refresh reaplicar. `RepoSession::check_filter(&GraphFilter) -> Result<(), AppError>` recusa `hidden` com a branch atual (`ErrorCode::Internal`, mensagem em português: "Não dá para ocultar a branch atual (main)"), sem abrir nada.
- Comando `set_graph_filter(repo, filter) -> RepoSummary`: confere `check_filter`, recalcula a sessão (no pool de leitura), troca a sessão do repositório e emite `repo://changed` com `refs: true, files: false`. `repo_refresh` e o refresh pós-escrita mantêm o filtro da sessão. `repo_open`, `repo_init` e `repo_clone` abrem sem filtro (a interface reaplica o guardado).
- Interface: `ui/src/app/core/repo/graph-filter.ts` (puro): `emptyGraphFilter`, `isFilterActive`, `parseGraphFilter`, `serializeGraphFilter`, `graphFilterKey(path)`, `loadGraphFilter`/`saveGraphFilter` (recebem o `Storage`), `isVisible`, `toggleVisible(filter, name, current)` (devolve `{ filter, blocked? }`; com isolamento ativo, alterna a presença em `isolated`; senão, em `hidden`; esconder a branch atual devolve o aviso e o filtro intacto), `isolateOnly`, `pruneFilter(filter, existentes)`. `RepoStore` guarda o `graphFilter`, reaplica o guardado ao abrir (`adopt`), grava no `localStorage` por caminho (`arauto.graphFilter:<caminho>`) e poda nomes que não existem mais quando o status chega. Sidebar: olho na linha da branch (local e remota), itens "Ocultar"/"Mostrar", "Mostrar só esta" e "Mostrar todas" no menu de contexto; aviso na barra de status (`store.error`) ao tentar ocultar a branch atual.

### Casos de borda

- Nome inexistente em `hidden`/`isolated`: ignorado; `isolated` só com inexistentes equivale a sem isolamento.
- Mesmo nome nas duas listas: sai da seleção (`hidden` subtrai); a interface nunca gera isso.
- Todas as pontas fora (ex.: `isolated=[x]`, `hidden=[x]`): grafo vazio, sem erro.
- Repositório sem commits: filtro não muda nada.
- HEAD solto: `HEAD` continua raiz fora do isolamento.
- Branch atual ocultada num filtro velho depois de um `switch`: ignorada em silêncio (regra 3).
- SHA-256: os testes rodam nos dois formatos; os snapshots usam mensagens, não ids, então valem para os dois.
- Filtro corrompido no `localStorage`: lido como vazio, sem erro.

### Lista final de testes

Rust, `crates/arauto-repo/src/filter.rs` (puros, sem repositório):
1. filtro vazio seleciona todas as pontas e todos os rótulos;
2. `hidden` remove só a ponta da branch oculta e o rótulo dela, mantém tags e HEAD;
3. `isolated` seleciona só as isoladas e tira a ponta HEAD e as tags do walk, mas mantém o rótulo de tag e HEAD;
4. branch atual nunca fica oculta; nomes inexistentes são ignorados; `isolated` só com inexistentes equivale a vazio;
5. `check_filter`-regra: ocultar a atual é recusado, isolar a atual não.

Rust, `crates/arauto-repo/src/lib.rs` (repositório temporário e fixtures, SHA-1 e SHA-256):
6. regressão: `open_filtered` com filtro vazio produz as mesmas linhas, na mesma ordem, de uma montagem manual com todas as pontas;
7. temporário: `hidden=[feature]` remove "na feature", mantém base e main; `isolated=[main]` idem; `isolated=[feature]` mostra só base e "na feature";
8. fixture `conflict`: `hidden=[theirs]` remove o commit "deles"; fixture `merges`: `isolated=[feature-b]` remove os commits que só `main` alcança; snapshots `insta` do desenho do grafo (fixtures SHA-1 e SHA-256 dão o mesmo snapshot);
9. invariante de continuidade das lanes em todos os casos acima: toda lane que sai de uma linha (`Out` ou `Pass`) chega na seguinte (`In` ou `Pass`);
10. `hidden=[feature-a]` no fixture `merges` (tudo mesclado) não muda as linhas;
11. `check_filter` recusa ocultar a branch atual e o refresh com o mesmo filtro, depois de trocar de branch, não falha;
12. rótulos: ocultar `feature` não deixa o rótulo `feature` num commit visível.

Interface (vitest, `graph-filter.spec.ts`):
13. serializar e ler por repositório (chave por caminho, dois repositórios não se misturam; vazio apaga a chave; lixo vira filtro vazio);
14. `toggleVisible`: oculta e volta a mostrar; a branch atual não entra em `hidden` e devolve aviso; com isolamento ativo alterna em `isolated` e, ao tirar a última, volta a mostrar tudo;
15. `isolateOnly` e "Mostrar todas"; `pruneFilter` remove nomes que não existem mais.
