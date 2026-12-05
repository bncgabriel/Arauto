# Arauto: plano final do cliente Git desktop para GitHub e GitLab

Dec 5, 2026 · @Gabriel

## Resumo

O Arauto é um cliente Git desktop para Linux e Windows, com grafo de commits, todas as operações do Git e integração completa com GitHub e GitLab, tanto na nuvem quanto self-hosted. A v1 sai em 34 semanas (cerca de 8 meses), com dedicação de 10 a 12 h por semana.

Decisões que sustentam o plano:

- **Stack:** Tauri 2 com núcleo em Rust e interface em Angular. Leitura do repositório via gitoxide, escrita via `git` do sistema, grafo desenhado em canvas.
- **Paridade entre provedores:** tudo que o app faz com PR no GitHub faz com MR no GitLab, e vice-versa. Milestone, labels, revisores, responsáveis, draft, templates e auto-merge existem nos dois desde a primeira versão da integração.
- **Self-hosted como cidadão de primeira classe:** URL da instância configurável, certificados próprios, proxy corporativo e detecção de versão para desligar só o que a instância não suporta.
- **Tudo funciona com repositórios privados**, sem plano pago.
- **Comportamento idêntico ao terminal:** hooks, credenciais, LFS, SSH e assinatura de commit passam pelo `git` real.

**Nome:** Arauto, o mensageiro que anuncia. O app leva commits, PRs e MRs entre a máquina e o servidor. Em site, loja e repositório, o nome aparece como **Arauto for Git**, formato que a política de marca do Git permite sem pedir autorização. "Git" nunca entra colado ao nome ("GitArauto" é vetado pela mesma política).

## Escopo: plataformas cobertas

O escopo inicial cobre seis variantes de GitHub e GitLab. Todas falam com o mesmo código de integração: o que muda entre elas é a URL base, o fluxo de login e as funcionalidades disponíveis na versão da instância. Bitbucket, Azure DevOps e Gitea ficam para depois da v1.

| Plataforma | API | Login no app | Versões suportadas |
| --- | --- | --- | --- |
| GitHub.com | `https://api.github.com` (REST) e `/graphql` | OAuth device flow; token pessoal como alternativa | Sempre a atual |
| GitHub Enterprise Cloud com residência de dados (GHE.com) | `https://api.SUBDOMINIO.ghe.com` | OAuth device flow; token pessoal | Sempre a atual |
| GitHub Enterprise Server | `https://HOST/api/v3` (REST) e `https://HOST/api/graphql` | OAuth device flow com OAuth App registrado na instância; token pessoal | As versões que a GitHub ainda suporta (no mínimo as 4 mais recentes; hoje 3.19, 3.20 e 3.21) |
| GitLab.com | `https://gitlab.com/api/v4` e `/api/graphql` | OAuth device authorization grant; PKCE; token pessoal | Sempre a atual |
| GitLab Self-Managed | `https://HOST/api/v4` e `/api/graphql` | Device grant (GitLab 17.1 ou mais recente); PKCE; token pessoal | Oficial: as versões mantidas pela GitLab (hoje 18.8 a 18.10). Melhor esforço a partir da 17.1 |
| GitLab Dedicated | `https://HOST/api/v4` | Igual ao Self-Managed | Sempre a atual |

Regras que valem para todas:

- **Detecção automática:** ao colar a URL de um remoto ou de uma instância, o app identifica o provedor e a versão (`/api/v3/meta` no GitHub, `/api/v4/version` no GitLab) e liga só o que aquela versão suporta.
- **Login sem servidor local:** o device flow mostra um código e abre o navegador; funciona atrás de proxy e sem porta de callback. Token pessoal (PAT) é sempre aceito como alternativa.
- **Várias contas e instâncias ao mesmo tempo**, cada uma ligada aos remotos que lhe pertencem.
- **GitHub Enterprise Server pode não emitir tokens que expiram.** O app trata token com e sem refresh.
- **SSH no GHE.com usa o subdomínio como usuário** (`SUBDOMINIO@SUBDOMINIO.ghe.com`). O app reconhece esse formato de remoto.

## Funcionalidades

São 46 funcionalidades em 9 áreas. A v1 (fim da F4) entrega 37 delas; as 9 da F5 são extras opcionais. A coluna Fase liga cada item ao roadmap.

| Área | Funcionalidade | Fase | Como será feita |
| --- | --- | --- | --- |
| Repositórios | Abrir, clonar e iniciar repositório; favoritos; várias abas | F1 | Abas com estado em cache; abrir mostra o último estado conhecido e atualiza em segundo plano |
| Repositórios | Push, pull e fetch; fetch automático | F2 | `git` com progresso em streaming; fetch automático com backoff |
| Repositórios | Tags (criar, apagar, enviar) | F2 | `git tag` |
| Repositórios | Submódulos | F4 | Listar via gix, atualizar via `git` |
| Repositórios | Worktrees | F4 | `git worktree`, painel próprio |
| Repositórios | Git LFS | F4 | Delegado ao `git lfs`, sem bloquear a interface |
| Repositórios | Repositórios dentro do WSL 2 | F5 | Detectar caminho `\\wsl$` e usar o `git` do WSL |
| Grafo | Grafo de commits ao vivo com branches, tags e remotos | F1 | Lanes calculadas em Rust, desenho em canvas, lista virtualizada |
| Grafo | Ocultar e isolar branches no grafo | F1 | Filtro aplicado no cálculo das lanes |
| Grafo | Busca de commits por mensagem, autor e SHA | F1 | Índice em SQLite atualizado de forma incremental |
| Grafo | Detached HEAD | F1 | Aviso e ação de criar branch a partir dali |
| Grafo | PRs/MRs e status de CI marcados no grafo | F3 | Selo no commit de topo de cada branch com PR/MR aberto |
| Arquivos | Diff por arquivo e por commit, com hunks | F1 | gix + imara-diff; exibição no CodeMirror 6 |
| Arquivos | Histórico de arquivo e blame | F2 | `gix blame`, com `git blame --porcelain` como reserva |
| Arquivos | Editar arquivo dentro do app | F4 | CodeMirror 6 |
| Arquivos | Diff de imagens | F4 | Lado a lado e sobreposição |
| Commits | Stage e unstage por arquivo, hunk e linha | F2 | `git apply --cached` com patch gerado |
| Commits | Commit, amend e ignorar arquivos | F2 | `git`, respeitando hooks |
| Commits | Stash (salvar, aplicar, pop, apagar) | F2 | `git stash` |
| Commits | Desfazer e refazer operações | F2 | Registro próprio baseado no reflog |
| Commits | Assinatura de commit (GPG e SSH) e exibição da assinatura | F2 | Herdada da configuração do `git` |
| Branches | Criar, renomear, apagar, checkout; arrastar para fazer merge ou rebase | F2 | Arrastar no grafo dispara a operação |
| Branches | Merge, rebase, cherry-pick, revert, squash | F2 | `git` |
| Branches | Rebase interativo visual | F4 | Editor próprio gera a lista do `git rebase -i` |
| Branches | Cherry-pick interativo de vários commits | F4 | Mesmo editor do rebase |
| Branches | Gitflow | F5 | Ações sobre branches com prefixos configuráveis |
| Conflitos | Resolução de conflitos em 3 painéis com editor do resultado | F4 | Merge view do CodeMirror (nossa versão, a deles, resultado) |
| Conflitos | Aviso de conflito com branches remotas antes do merge | F4 | `git merge-tree` contra as branches remotas |
| Produtividade | Command palette e atalhos de teclado | F1 | Paleta com busca aproximada |
| Produtividade | Temas claro, escuro e personalizados | F1 | Tokens CSS |
| Produtividade | Perfis (configurações, contas e preferências separadas) | F3 | Perfis em SQLite; contas no keyring do sistema |
| Produtividade | Terminal integrado com autocompletar de Git | F5 | xterm.js + portable-pty |
| Produtividade | Links diretos para repositório, branch e commit | F5 | Protocolo próprio registrado pelo Tauri |
| Produtividade | Workspaces: fetch e pull em vários repositórios | F5 | Execução paralela com fila |
| GitHub e GitLab | Login e várias contas em nuvem e self-hosted | F3 | Device flow, PKCE ou token pessoal |
| GitHub e GitLab | Criar PR/MR com todos os campos (milestone, labels, revisores, responsáveis, draft, template) | F3 | Formulário único, campos carregados da API de cada provedor |
| GitHub e GitLab | Ver, editar, comentar, aprovar e fazer merge de PR/MR | F3 | Painel de PR/MR com diff, conversas e checks |
| GitHub e GitLab | Revisão de código com comentários na linha e sugestões | F4 | Comentários ancorados no diff do app |
| GitHub e GitLab | Status de CI (Actions e Pipelines) | F3 | Checks no PR/MR e no commit |
| GitHub e GitLab | Issues: listar, filtrar e criar branch a partir de issue | F3 | Painel de issues por repositório |
| GitHub e GitLab | Fork e checkout de PR/MR de forks | F4 | Remoto do fork adicionado sob demanda |
| GitHub e GitLab | Painel "Meu trabalho" (PRs, MRs, issues e revisões pendentes) | F4 | Agregação de todas as contas conectadas |
| Outras integrações | Jira e Trello | F5 | Adaptadores de issue tracker |
| Outras integrações | Bitbucket, Azure DevOps, Gitea | F5 | Novos adaptadores da camada Forge |
| IA | Mensagem de commit, descrição de PR/MR, explicar commit, sugerir resolução de conflito | F5 | Opcional, com a chave do próprio usuário |
| Agentes | Sessões de agentes de código isoladas em worktrees | F5 | Uma worktree e um terminal por agente |

## Requisitos de integração com GitHub e GitLab

O usuário vê um único formulário e um único painel de PR/MR; a camada Forge traduz para a API de cada provedor. A diferença principal: o GitLab aceita tudo na criação do MR, enquanto o GitHub cria o PR e depois aplica milestone, labels e responsáveis pela API de issues e os revisores por um endpoint próprio.

| Capacidade | GitHub (REST, GraphQL onde necessário) | GitLab (REST v4) |
| --- | --- | --- |
| Criar PR/MR | `POST /repos/{owner}/{repo}/pulls` com `title`, `head`, `base`, `body`, `draft`, `maintainer_can_modify` | `POST /projects/:id/merge_requests` com `source_branch`, `target_branch`, `title`, `description`, `allow_collaboration` |
| Milestone, labels, responsáveis | Segunda chamada: `PATCH /repos/{owner}/{repo}/issues/{n}` | No mesmo POST: `milestone_id`, `labels`, `assignee_ids` |
| Revisores | Terceira chamada: `POST /repos/{owner}/{repo}/pulls/{n}/requested_reviewers` (pessoas e times) | No mesmo POST: `reviewer_ids` |
| Rascunho | Campo `draft` | Prefixo `Draft:` no título |
| Templates | Arquivos de template de PR do repositório | Templates de MR do projeto |
| Squash e remover branch | Escolhidos na hora do merge | `squash` e `remove_source_branch` na criação |
| Merge agendado | Não existe | `merge_after` (GitLab 17.8 ou mais recente) |
| Auto-merge | Mutação GraphQL `enablePullRequestAutoMerge` | Merge automático quando o pipeline passa |
| Editar | `PATCH` no PR e na issue correspondente | `PUT /projects/:id/merge_requests/:iid` |
| Merge e rebase | `PUT .../pulls/{n}/merge`; atualizar branch | `PUT .../merge_requests/:iid/merge` e `.../rebase` |
| Revisão e comentários | Reviews (aprovar, pedir mudanças, comentar) e comentários na linha | Aprovações e discussões na linha |
| CI | Checks e statuses do commit (Actions e externos) | Pipelines do MR e jobs |
| Issues | API de issues | API de issues |

Requisitos do formulário:

- **Opções carregadas da API:** milestones abertas (no GitLab, do projeto e dos grupos acima dele), labels, membros e times. O app guarda a última escolha por repositório.
- **Criação em várias chamadas no GitHub:** se a 2ª ou a 3ª falhar, o PR continua criado e o app mostra qual campo não foi aplicado, com botão para tentar de novo.
- **Campos que a versão não suporta ficam ocultos**, nunca aparecem desabilitados sem explicação.
- **Permissões respeitadas:** se o usuário não pode definir milestone ou revisores naquele projeto, o campo aparece com o motivo.

## Requisitos não funcionais

Cada meta abaixo é medida no CI ou em teste manual antes de fechar a fase indicada. A referência de repositório grande é um clone do kernel Linux.

| Categoria | Requisito | Meta | Fase |
| --- | --- | --- | --- |
| Performance | Abrir repositório já em cache | Grafo visível em menos de 300 ms | F1 |
| Performance | Primeira abertura de repositório com 100 mil commits | Grafo visível em menos de 2 s | F1 |
| Performance | Rolagem do grafo | 60 fps, sem travamentos | F1 |
| Performance | Status com 10 mil arquivos alterados | Menos de 300 ms | F2 |
| Performance | Interface durante push, fetch ou rebase | Nunca bloqueia; operações vão para uma fila com progresso | F2 |
| Recursos | Memória ociosa com 3 abas | Menos de 200 MB | F2 |
| Recursos | Tamanho do instalador | Menos de 20 MB (.deb e MSI) | F0 |
| Compatibilidade | Sistemas | Ubuntu 22.04+ (X11 e Wayland), Fedora atual, Windows 10 1803+ e Windows 11 | F0 |
| Compatibilidade | Git do sistema | Versão 2.34 ou mais recente; Git for Windows oficial | F0 |
| Segurança | Tokens e segredos | Só no keyring do sistema; nunca em arquivo ou log | F3 |
| Segurança | Escopo de permissões | Pedir o mínimo de escopos OAuth; mostrar quais foram concedidos | F3 |
| Segurança | Telemetria | Nenhuma por padrão; relatório de erro só com consentimento | F0 |
| Rede corporativa | Certificados próprios de instâncias self-hosted | Usa o repositório de certificados do sistema e aceita CA adicional | F3 |
| Rede corporativa | Proxy HTTP(S) | Respeita `HTTPS_PROXY`, `NO_PROXY` e o `http.proxy` do git | F3 |
| Rede corporativa | Limite de requisições da API | Cache com ETag, backoff ao atingir limite, aviso ao usuário | F3 |
| Confiabilidade | Operação interrompida (app fechado no meio de um rebase) | Repositório nunca fica inconsistente; app detecta o estado e oferece continuar ou abortar | F2 |
| Usabilidade | Idiomas | Português e inglês desde a v1 | F4 |
| Usabilidade | Acessibilidade | Navegação completa por teclado e contraste WCAG AA | F4 |
| Distribuição | Formatos e atualização | .deb, .rpm, AppImage, MSI e NSIS; atualização automática assinada | F4 |

## Stack

Tauri 2 com núcleo em Rust e interface em Angular. O Rust faz o trabalho pesado (Git, grafo, cache, APIs); a interface só desenha o que está na tela. O Tauri usa a webview do sistema (WebView2 no Windows, WebKitGTK 4.1 no Linux), o que mantém o instalador pequeno.

| Camada | Tecnologia | Motivo |
| --- | --- | --- |
| Shell desktop | Tauri 2 | Instalador pequeno, pouca memória, IPC tipado, updater e empacotamento para .deb, .rpm, AppImage, MSI e NSIS |
| Interface | Angular com signals, componentes standalone e sem zone.js; Angular CDK para listas virtuais | Você já usa Angular; signals evitam re-renderizações em massa |
| Grafo | Canvas 2D desenhando só a janela visível; PixiJS (WebGL) se precisar | Não cria um elemento de DOM por commit |
| Leitura Git | gitoxide (`gix`): log, rev-walk, status, diff, blame | Rust puro, paralelo, rápido em repositórios grandes |
| Escrita Git | `git` do sistema com saída `--porcelain` | Hooks, credenciais, LFS, SSH e assinatura iguais ao terminal |
| Diff e merge | imara-diff no Rust; CodeMirror 6 com `@codemirror/merge` na interface | Diff rápido; visão de merge em 3 painéis pronta |
| Realce de sintaxe | tree-sitter no Rust ou Shiki na interface | Realce correto em arquivos grandes |
| Cache local | SQLite (`rusqlite`): índice de commits, lanes, busca, perfis, cache de API | Reabrir é instantâneo |
| Observação de arquivos | crate `notify` com debounce | Status atualizado sem polling |
| HTTP | `reqwest` com rustls e certificados do sistema | Funciona com CA corporativa e proxy |
| GitHub | REST com modelos próprios + `graphql_client` para GraphQL (auto-merge, consultas agregadas) | Mesmo código para GitHub.com, GHE.com e Enterprise Server |
| GitLab | REST v4 com modelos próprios; GraphQL só onde reduzir chamadas | Mesmo código para GitLab.com, Self-Managed e Dedicated |
| Login | crate `oauth2` (device flow e PKCE) | Um fluxo para os dois provedores |
| Segredos | crate `keyring` (Secret Service no Linux, Credential Manager no Windows) | Tokens nunca em texto puro |
| Credenciais do git | Git Credential Manager, ou helper próprio que reaproveita o token OAuth | HTTPS sem pedir senha |
| Terminal | xterm.js + `portable-pty` | Funciona igual no Linux e no Windows (ConPTY) |
| IA (opcional) | Cliente HTTP para APIs compatíveis com OpenAI e Anthropic | Chave do próprio usuário; desligada por padrão |
| Testes | `cargo test` com repositórios de exemplo; WebDriver do Tauri para ponta a ponta; GitLab CE e GitHub em ambiente de teste | Cada operação testada contra cenários reais |
| CI e distribuição | GitHub Actions com matriz Ubuntu e Windows; `tauri-plugin-updater` | Build e release dos dois sistemas a cada tag |

**Alternativas descartadas**

- **Electron:** instalador de centenas de MB e memória várias vezes maior.
- **Kotlin + Compose + JGit:** o JGit reimplementa o Git e fica lento em repositórios grandes.
- **C# + Avalonia:** renderização própria e idêntica nos dois sistemas. Fica como plano B se o WebKitGTK no Linux der problema.
- **libgit2 (`git2`):** maduro, mas é C via FFI e mais lento que o gix na leitura. Entra só se faltar algo no gix.

## Arquitetura

A interface nunca fala com o Git nem com as APIs direto: pede comandos ao núcleo Rust pelo IPC do Tauri e recebe eventos de volta. Toda operação passa por uma fila, então a tela não trava durante um push ou rebase.

&#91;embedded content: arquitetura · interface, núcleo Rust e serviços externos\]

- **Watcher:** observa a pasta do repositório e avisa o serviço quando algo muda, sem polling.
- **Serviço de repo:** lê com gix e escreve com `git`. Mostra o último estado em cache na hora e atualiza em segundo plano.
- **Motor do grafo:** calcula as lanes de forma incremental (só os commits novos) e guarda no SQLite. A interface recebe apenas a janela visível.
- **Forge:** um trait Rust com dois adaptadores (GitHub e GitLab). Cada conta guarda a URL base da instância, a versão detectada e o token no keyring. O formulário de PR/MR conversa com o trait, nunca com o provedor.

## Fases e cronograma

A v1 sai na semana 34, ao fim da F4. Cada fase só termina quando atinge o critério de pronto, e a fase de cada funcionalidade está na tabela de funcionalidades.

&#91;embedded content: roadmap · 6 fases, v1 na semana 34\]

A F3 tem 10 semanas porque cobre os dois provedores, na nuvem e self-hosted. Se a integração for a necessidade mais urgente, ela pode vir logo depois da F1: depende só de ler branches e remotos, não das operações de escrita da F2.

## Riscos e próximos passos

O maior risco técnico é o WebKitGTK no Linux; o maior risco de projeto é o escopo. Os dois têm mitigação definida.

| Risco | Impacto | Mitigação |
| --- | --- | --- |
| WebKitGTK varia entre distros, GPUs e Wayland/X11 | Janela em branco ou renderização lenta no Linux | Grafo em canvas; CI com Ubuntu X11 e Wayland; variável `WEBKIT_DISABLE_COMPOSITING_MODE=1` documentada; plano B em Avalonia |
| Diferenças entre versões de GitHub Enterprise Server e GitLab Self-Managed | Campo ou endpoint inexistente numa instância antiga | Detecção de versão na conexão; testes contra GitLab CE em Docker em duas versões; recursos novos atrás de verificação |
| Criação de PR no GitHub em várias chamadas | PR criado sem milestone ou revisores se uma chamada falhar | Aviso por campo e botão de tentar de novo |
| Limites de requisições das APIs | Painéis desatualizados ou bloqueados | Cache com ETag, GraphQL para consultas agregadas, atualização sob demanda |
| Lacunas no gix | Funcionalidade atrasada | Escrita já vai pelo `git`; leitura recorre ao `git` quando o gix não cobrir |
| Algoritmo de lanes do grafo | Grafo confuso em históricos com muitos merges | Estudar implementações abertas (SourceGit, MIT) antes de escrever; testes de snapshot do layout |
| Escopo de 46 funcionalidades com 10 a 12 h por semana | Prazo escorrega | Critério de pronto por fase; F5 inteira é opcional |
| Diferenças no Windows (caminhos, CRLF, Git for Windows) | Bugs só no Windows | Matriz de CI com Windows desde a F0 |

**Próximos passos**

- [ ] Criar o repositório com Tauri 2 + Angular e CI para Ubuntu e Windows
- [ ] Protótipo: gix lendo 100 mil commits e enviando as lanes para a interface, medido contra a meta de 2 s
- [ ] Registrar um OAuth App no GitHub e uma aplicação OAuth no GitLab, ambos com device flow habilitado
- [ ] Subir GitLab CE em Docker para testes de integração self-hosted
- [ ] Pedir acesso de teste a uma instância GitHub Enterprise Server (trial da GitHub ou instância de algum cliente)

**Referências**

- [GitHub: autorização de OAuth Apps e device flow](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps)
- [GitHub: API REST de pull requests](https://docs.github.com/en/rest/pulls/pulls)
- [GitHub: GraphQL de pull requests (auto-merge)](https://docs.github.com/en/graphql/reference/pulls)
- [GitHub Enterprise Server: versões e datas de encerramento](https://docs.github.com/en/enterprise-server@3.20/admin/all-releases)
- [GitHub Enterprise Server: API em /api/v3](https://docs.github.com/en/enterprise-server@3.6/rest/overview/resources-in-the-rest-api)
- [GHE.com: API na URL dedicada da empresa](https://docs.github.com/en/enterprise-cloud@latest/admin/data-residency/feature-overview-for-github-enterprise-cloud-with-data-residency)
- [GHE.com: SSH e nomes de host](https://docs.github.com/en/enterprise-cloud@latest/admin/data-residency/network-details-for-ghecom)
- [GitLab: API OAuth 2.0 (PKCE e device grant)](https://docs.gitlab.com/api/oauth2)
- [GitLab: API de merge requests](https://docs.gitlab.com/api/merge_requests/)
- [GitLab: política de manutenção de versões](https://docs.gitlab.com/policy/maintenance)
- [Tauri 2: pré-requisitos (WebKitGTK 4.1 e WebView2)](https://v2.tauri.app/start/prerequisites)
- [Git: política de uso da marca](https://git-scm.com/about/trademark)
