# Arauto for Git: plano de implementação

## Contexto

O documento "Arauto plano final…" define **o quê** (46 funcionalidades, 6 plataformas, metas de performance, stack Tauri 2 + Rust + Angular) e **quando** (F0 a F5, v1 na semana 34, 10 a 12 h/semana). Falta o **como**: estrutura do código, ordem de construção, módulos, contratos entre camadas, testes e critério de pronto de cada fase. Este plano preenche essa lacuna para que a execução comece pela F0 sem decisões em aberto.

Estado atual do repositório: vazio (só o documento, branch `master` sem commits). Máquina tem Node 22 e git 2.53; **Rust não está instalado** (primeiro passo da F0).

Durações por fase (o roadmap embutido no documento não é legível em markdown; distribuição assumida, soma 34): F0 = 2 sem, F1 = 7, F2 = 8, F3 = 10, F4 = 7, F5 = opcional pós-v1.

---

## 1. Estrutura do repositório

Cargo workspace + app Angular, um repositório só:

```
arauto/
├─ Cargo.toml                 # workspace
├─ crates/
│  ├─ arauto-core/            # tipos de domínio, erros, fila de operações, eventos
│  ├─ arauto-git/             # leitura (gix) + escrita (git CLI) + parsers porcelain
│  ├─ arauto-graph/           # motor de lanes: puro, sem IO, testável por snapshot
│  ├─ arauto-store/           # SQLite: migrações, índice de commits, lanes, FTS, perfis, cache HTTP
│  └─ arauto-forge/           # trait Forge, adaptadores github/ e gitlab/, auth, http, detecção
├─ src-tauri/                 # comandos IPC finos, estado do app, plugins (updater, deep-link)
├─ ui/                        # Angular (standalone, signals, zoneless)
│  └─ src/app/
│     ├─ core/                # cliente IPC tipado, stores com signals, atalhos, temas
│     └─ features/            # graph, diff, changes, branches, forge, settings, palette
├─ fixtures/                  # scripts que geram repositórios de teste determinísticos
├─ docs/                      # este plano, ADRs curtas
└─ .github/workflows/         # ci.yml (PR), nightly.yml (GitLab CE), release.yml (tag)
```

Regra de dependência: `core` ← `git`, `graph`, `store`, `forge` ← `src-tauri`. Os crates não conhecem Tauri; tudo é testável com `cargo test` sem janela.

## 2. Contratos transversais (definidos na F0, usados em todas as fases)

- **IPC tipado:** structs Rust com `#[derive(Serialize, TS)]` (crate `ts-rs`) geram `ui/src/app/core/ipc/bindings.ts` num passo do build; o CI falha se o arquivo gerado divergir do commitado. A UI só chama `invoke` através de um serviço `IpcService` com métodos tipados.
- **Dados volumosos (grafo, diff):** `tauri::ipc::Response` com buffer binário compacto (linhas da janela visível: sha curto, índice de lane, arestas, refs), decodificado em `Uint32Array`/`DataView` na UI. JSON só para estruturas pequenas.
- **Fila de operações (`arauto-core::jobs`):** tokio; por repositório, escrita é serial e leitura é paralela; cada job tem id, tipo, progresso, cancelamento; emite eventos `job://progress|done|failed`. A UI mostra a fila num painel único.
- **Runner do git (`arauto-git::cli`):** `tokio::process` com `LC_ALL=C`, `GIT_OPTIONAL_LOCKS=0` em leituras, `--porcelain=v2 -z` sempre que existir, `--progress` lido do stderr em streaming. Prompts de credencial/SSH via `GIT_ASKPASS`/`SSH_ASKPASS` apontando para o próprio binário em modo helper, que repassa a pergunta para um diálogo na UI. Checagem de versão mínima 2.34 na inicialização.
- **Erros:** `thiserror` nos crates, um `AppError` serializável com código + mensagem + ação sugerida; logs com `tracing` e filtro que remove tokens/URLs com credenciais.
- **SHA-1 e SHA-256:** o GitHub já cria repositórios SHA-256 (o próprio repositório do Arauto é um). Todo id de objeto tem tamanho variável (20 ou 32 bytes; 40 ou 64 caracteres) no SQLite, no IPC binário, na interface (colunas, busca por prefixo, links) e nos modelos das APIs. As fixtures são geradas nos dois formatos e os testes de leitura rodam em ambos.
- **Eventos do repo:** watcher (`notify` + debounce 150 ms, ignorando `.git/objects`) → serviço do repo invalida status/refs → evento `repo://changed` com o que mudou.

---

## F0 — Fundação (semanas 1–2)

1. Instalar toolchain (rustup estável, `tauri-cli` 2, deps WebKitGTK 4.1 do Ubuntu); `ng new ui` standalone, zoneless, sem SSR.
2. Workspace Cargo com os 5 crates vazios + `src-tauri`; um comando `app_info` ida e volta pelo IPC tipado.
3. CI (`ci.yml`): matriz `ubuntu-22.04` + `windows-latest`: `cargo fmt/clippy/test`, `ng lint/test`, build Tauri, verificação dos bindings, **medição do tamanho do instalador (falha se .deb ou MSI > 20 MB)**.
4. Gerador de fixtures (`fixtures/gen.sh` + versão PowerShell ou script Rust): repo linear, repo com merges cruzados, octopus, detached HEAD, submódulo, conflito; e script que baixa/atualiza um clone do kernel Linux para benchmark (cache no CI).
5. Esqueleto da fila de jobs e do runner do git com testes.
6. Telemetria: nenhuma. Relatório de erro só desenhado (opt-in), não implementado.

**Pronto quando:** CI verde nos dois SOs, instalador < 20 MB, app abre janela vazia em Ubuntu (X11 e Wayland) e Windows 10/11, `git` < 2.34 gera aviso claro.

## F1 — Leitura e grafo (semanas 3–9) · 8 funcionalidades

Ordem de construção (do risco maior para o menor):

1. **Protótipo de performance primeiro (semana 3):** gix rev-walk em ordem topológica no kernel Linux, lanes calculadas, janela enviada à UI. Medir contra 2 s. Se falhar, decidir aqui (ex.: walk paralelo, primeira tela antes de terminar o walk).
2. **`arauto-graph`:** algoritmo de lanes estudado a partir do SourceGit (MIT). Entrada: lista de (commit, pais) em ordem topo; saída: por linha, lane do nó + segmentos. **Incremental:** guardar no SQLite um *checkpoint* do estado das lanes ativas a cada 1.000 linhas; com commits novos no topo, recalcular do topo até o estado coincidir com um checkpoint. Filtro de branches (ocultar/isolar) é parâmetro do cálculo. Testes de snapshot (`insta`) sobre as fixtures.
3. **`arauto-store`:** `rusqlite` com migrações (`rusqlite_migration`); tabelas `repo`, `commit` (sha, pais, autor, data, assunto), `lane_row`, `lane_checkpoint`, FTS5 para busca por mensagem/autor; busca por prefixo de SHA via índice. Um arquivo SQLite por repo em diretório de cache do app.
4. **Serviço de repo:** abrir mostra o grafo do cache em < 300 ms e dispara atualização em segundo plano; clonar (via `git clone --progress`) e `git init`; favoritos e abas com estado persistido.
5. **UI do grafo:** canvas 2D desenhando só as linhas visíveis, `devicePixelRatio`, rolagem virtual própria (o canvas não usa CDK; a lista de texto ao lado usa `cdk-virtual-scroll`); refs como selos; detached HEAD com aviso e ação "criar branch aqui" (a ação de escrita fica habilitada na F2).
6. **Diff:** gix + `imara-diff` no Rust gerando hunks; CodeMirror 6 na UI; arquivos binários e grandes com corte e aviso.
7. **Produtividade:** command palette (busca aproximada, ex. `fuzzysort`), registro central de atalhos, temas por tokens CSS (claro, escuro, personalizado via JSON).

**Pronto quando:** cache < 300 ms; kernel Linux (≥ 100 mil commits) < 2 s na primeira abertura; rolagem a 60 fps (medido com Performance panel e um teste automatizado de frame time); snapshots do grafo estáveis; tudo verificado em repositórios SHA-1 e SHA-256.

## F2 — Escrita (semanas 10–17) · 10 funcionalidades

1. **Status rápido:** gix status com `notify`; meta de 10 mil arquivos alterados < 300 ms (fixture dedicada).
2. **Stage por arquivo/hunk/linha:** gerar patch mínimo no Rust e aplicar com `git apply --cached --unidiff-zero` quando necessário; testes de ida e volta (stage → unstage → working tree idêntica), incluindo CRLF e arquivos sem newline final.
3. **Commit/amend/ignorar**, respeitando hooks (o `git commit` real roda; saída do hook aparece no painel de job). Assinatura GPG/SSH herdada do config; exibição via `git log --format=%G?` ou verificação gix.
4. **Push/pull/fetch** com progresso em streaming; fetch automático com intervalo configurável e backoff exponencial em erro.
5. **Branches e tags:** CRUD, checkout, arrastar no grafo → menu merge/rebase; merge, rebase, cherry-pick, revert, squash.
6. **Stash** completo.
7. **Desfazer/refazer:** antes de cada operação, gravar no SQLite os valores de HEAD e refs afetadas (lido do reflog); desfazer = `git update-ref`/`reset` para o estado gravado, com confirmação quando houver mudanças não commitadas.
8. **Operação interrompida:** na abertura, detectar `rebase-merge/`, `rebase-apply/`, `MERGE_HEAD`, `CHERRY_PICK_HEAD`, `REVERT_HEAD`, `BISECT_LOG` e oferecer continuar/abortar.
10. **Confiança no repositório:** ao abrir pela primeira vez um repositório que o usuário não clonou pelo app (pasta copiada ou baixada pronta), perguntar se ele confia na origem, como o VS Code faz. Até confiar, comandos que podem executar programas definidos no `.git/config` ou no `.gitattributes` (hooks, filtros clean/smudge, fsmonitor) ficam desligados ou pedem confirmação. Leituras automáticas já rodam sempre com `core.fsmonitor=false`, e diffs com `--no-ext-diff --no-textconv`.
9. **Histórico de arquivo e blame:** `gix blame` com fallback `git blame --porcelain`.

**Pronto quando:** status < 300 ms; UI nunca bloqueia (teste: rolar o grafo durante um rebase longo); 3 abas abertas < 200 MB ociosas; teste de "matar o processo no meio do rebase" passa; cada operação com teste de integração contra fixtures nos dois SOs.

## F3 — GitHub e GitLab (semanas 18–27) · 7 funcionalidades

1. **HTTP base (`arauto-forge::http`):** `reqwest` + rustls com `rustls-platform-verifier` (certificados do sistema) + CA adicional configurável; proxy de `HTTPS_PROXY`/`NO_PROXY` e de `git config http.proxy`; cache ETag/`If-None-Match` no SQLite; backoff em 403/429 lendo `X-RateLimit-*`/`Retry-After`, aviso na UI.
2. **Detecção:** parser de URL de remoto (HTTPS, SSH `git@`, `ssh://`, formato `SUB@SUB.ghe.com`) → provedor + host; sondagem `/api/v3/meta` (GHES), `api.SUB.ghe.com`, `/api/v4/version` (GitLab) → `Capabilities` (ex.: `merge_after` só se GitLab ≥ 17.8, device grant só se ≥ 17.1).
3. **Contas e login:** crate `oauth2` com device flow (GitHub, GitLab) e PKCE (GitLab); PAT sempre aceito; token com e sem refresh; segredos só no `keyring`; escopos concedidos exibidos; várias contas, cada uma ligada aos remotos do seu host. Perfis no SQLite. Helper de credencial do git que reaproveita o token (ou detecta GCM).
4. **Trait `Forge`** com métodos de alto nível (`list_prs`, `create_pr`, `update_pr`, `merge`, `list_checks`, `list_issues`, `form_options`…) e tipos neutros (`ChangeRequest`, `Review`, `Check`, `Issue`). Adaptador GitHub (REST + `graphql_client` para auto-merge e consultas agregadas) e GitLab (REST v4).
5. **Criar PR/MR:** formulário único com opções carregadas da API (milestones incluindo grupos ancestrais no GitLab, labels, membros, times), templates, draft, última escolha por repo. No GitHub, criação em 3 chamadas retornando `CreateOutcome { pr, failed_fields }`; UI mostra campo não aplicado + "tentar de novo". Campos sem suporte na versão ficam ocultos; sem permissão aparecem com o motivo.
6. **Painel de PR/MR:** ver, editar, comentar, aprovar, merge (squash/rebase/remover branch), auto-merge; CI (checks/statuses no GitHub, pipelines/jobs no GitLab); issues com filtro e "criar branch a partir da issue"; selo de PR/CI no commit de topo de cada branch no grafo.
7. **Testes:** `wiremock` com respostas JSON gravadas para GitHub.com, GHE.com e GHES (sem instância real disponível); GitLab CE em Docker em duas versões (17.1 e atual) no `nightly.yml`; matriz de testes de detecção de URL; verificar o suporte do GitLab a projetos SHA-256 e, onde faltar, mostrar o motivo em vez de falhar.

**Pronto quando:** o mesmo roteiro manual (login → criar PR/MR com todos os campos → revisar → merge) passa em GitHub.com, GitLab.com e GitLab CE self-hosted; nenhum token aparece em arquivo ou log (teste que grepa logs/cache); funciona atrás de proxy com CA própria (teste com mitmproxy).

## F4 — Completar a v1 (semanas 28–34) · 12 funcionalidades

1. **Rebase interativo visual** (lista arrastável → arquivo de todo via `GIT_SEQUENCE_EDITOR` apontando ao helper do app) e **cherry-pick múltiplo** reaproveitando o editor.
2. **Conflitos:** merge view 3 painéis com `@codemirror/merge`; aviso prévio com `git merge-tree --write-tree` contra branches remotas.
3. Submódulos (gix lista, `git` atualiza), worktrees (painel), LFS (delegado ao `git lfs`, em job).
4. Editar arquivo no app (CodeMirror), diff de imagens (lado a lado e sobreposição).
5. Revisão de código com comentários na linha e sugestões, ancorados no diff do app; fork e checkout de PR/MR de forks (remoto adicionado sob demanda); painel "Meu trabalho" agregando todas as contas.
6. **i18n** pt-BR e en (Angular i18n em runtime, ex. `@jsverse/transloco`, para trocar idioma sem rebuild); **acessibilidade**: navegação total por teclado e auditoria de contraste AA (axe no teste de UI).
7. **Distribuição:** `release.yml` gera .deb, .rpm, AppImage, MSI, NSIS; `tauri-plugin-updater` com assinatura; assinatura de código no Windows (decidir certificado até a semana 30).
8. Testes ponta a ponta com WebDriver do Tauri cobrindo os fluxos principais.
9. **Remover arquivo do histórico** (ex.: `.env` commitado sem querer). Reescreve os commits sem o arquivo, como o `git filter-repo`, mas guiado e com restrições:
   - **Segredo primeiro:** se o arquivo parece conter credenciais (`.env`, chaves, tokens), a primeira tela manda revogar e trocar o segredo. Reescrever o histórico não apaga cópias em clones, forks, caches do GitHub/GitLab e logs de CI; quem já baixou continua com o segredo.
   - **Prévia antes de agir:** quantos commits e quais branches e tags mudam, e quais já foram enviados ao remoto (aparecem em `refs/remotes`). Já enviados exigem push forçado e afetam quem colaborou.
   - **Pré-condições:** árvore de trabalho limpa, nenhuma operação em andamento e nenhum push na fila. Commits assinados perdem a assinatura e isso é avisado.
   - **Confirmação digitada:** o usuário digita o caminho do arquivo para confirmar.
   - **Reversível no local:** antes de reescrever, as refs originais são guardadas em `refs/arauto/backup/<data>`, e o app oferece "Desfazer reescrita" enquanto o backup existir.
   - **Limpeza separada:** apagar de vez os objetos antigos (`reflog expire` + `gc --prune=now`) é um passo à parte e explícito, porque elimina o backup.
   - **Push nunca automático:** depois de reescrever, o app mostra quais branches precisam de push e usa `--force-with-lease`, uma por vez, com o aviso de que branches protegidas no servidor recusam e de que colaboradores precisam refazer o clone ou rebase.
   - **Atalho para o caso simples:** se o arquivo ainda não foi enviado, sugerir parar de rastrear (`git rm --cached`) e adicionar ao `.gitignore`, sem reescrever nada.
   - **Implementação:** `git fast-export` → filtro no Rust que remove o caminho → `git fast-import`, sem depender do `git filter-repo` instalado. Testado com SHA-1 e SHA-256, renomeações, merges e tags anotadas.

**Pronto quando:** todas as metas não funcionais da tabela do documento verificadas e registradas em `docs/metas.md`; atualização automática testada de uma versão para a seguinte nos dois SOs → **v1 na semana 34**.

## F5 — Extras pós-v1 (opcional) · 9 funcionalidades

Em ordem sugerida de valor/esforço: links diretos (deep-link), workspaces (fetch/pull em lote), terminal (xterm.js + `portable-pty`), Gitflow, WSL 2, IA opcional (chave do usuário, desligada por padrão), agentes em worktrees, novos adaptadores Forge (Gitea → Bitbucket → Azure DevOps), Jira/Trello.

---

## Riscos tratados no plano

- **Meta de 2 s** atacada na semana 3 com protótipo, antes de qualquer UI de verdade.
- **WebKitGTK:** CI com X11 e Wayland desde a F0; canvas em vez de DOM; plano B (Avalonia) só reavaliado se a F1 falhar no Linux.
- **Escopo:** cada fase fecha pelo critério de pronto; se a F3 escorregar, revisão de código na linha e "Meu trabalho" (F4) são os primeiros a sair da v1.
- **Integração antes da escrita:** se a integração virar prioridade, a F3 pode vir logo após a F1 (depende só de leitura de refs/remotos); a estrutura de crates já permite essa troca.

## Verificação

- Por PR: `cargo test` (unidade + integração com fixtures), `insta` (snapshots do grafo), `ng test`, verificação de bindings, tamanho do instalador, nos dois SOs.
- Noturno: GitLab CE em Docker (2 versões), benchmark no kernel Linux registrando abertura, status e memória como artefato do CI para ver regressões.
- Fim de fase: roteiro manual escrito em `docs/roteiros/Fx.md` executado em Ubuntu e Windows, e metas da fase marcadas.

## Primeiro passo após aprovação

Salvar este plano em `docs/plano-implementacao.md`, criar a branch `main` e iniciar a F0 (instalação do Rust, scaffold Tauri + Angular, CI).
