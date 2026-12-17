# S13: Detectar GHES, GHE.com e GitLab

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F3 | 2 | Sonnet | S00 |

Branch: `etapa/deteccao-instancia`. Regras e definição de pronto em [README](README.md).

## Objetivo

Reconhecer pelo remoto ou por uma URL colada qual é o provedor e a versão, e ligar só o que a instância suporta.

## Estado atual

- `parse_remote` recusa caminhos com mais de dois segmentos (`crates/arauto-forge/src/remote.rs:20`), o que exclui subgrupos do GitLab.
- `is_github` só aceita github.com (`remote.rs:12`).
- `GitHub::with_api` já aceita `https://{host}/api/v3` (`github.rs:387-393`).

## Escopo

- `RemoteRef` com `path: Vec<String>` (subgrupos) além de owner/name.
- Formato SSH do GHE.com (`SUB@SUB.ghe.com:org/repo`).
- Sondagem: `api.github.com` direto; `https://api.SUB.ghe.com/meta`; `https://HOST/api/v3/meta` (GHES, lê `installed_version`); `https://HOST/api/v4/version` (GitLab). Resultado com cache por host (SQLite).
- `Capabilities` preenchidas pela versão (ex.: `merge_after` só GitLab ≥ 17.8, device flow só ≥ 17.1).
- "Adicionar conta" aceita URL de instância.

**Fora do escopo:**

- Login e telas do GitLab (S19 a S21).

## Contrato

Comando `detect_instance(url) -> Instance { provider, host, api_base, version, capabilities }`.

## Critérios de aceite

- `git@gitlab.com:grupo/sub/projeto.git` vira provider GitLab com path de 3 segmentos.
- Host com `/api/v3/meta` respondendo 3.19 vira GHES 3.19.
- Host que não responde nada vira "desconhecido" com mensagem, sem travar.

## Testes que vêm primeiro

- Tabela de URLs (HTTPS, scp, ssh://, porta, credencial na URL, GHE.com, subgrupos, `.git` opcional).
- `wiremock` para cada sondagem, incluindo timeout e 404.
- Capabilities por versão (GitLab 17.0, 17.1, 17.8; GHES 3.19).

## Arquivos

- crates/arauto-forge/src/{remote.rs,forge.rs,net.rs}, novo detect.rs
- crates/arauto-store/src/ (cache por host)
- src-tauri/src/commands.rs
- ui/src/app/features/account/

## Detalhamento do agente

Passo 1 feito em 2026-12-17; revisado contra o S00 já no `main` (`d687db1`) no "continue".

### Estado atual conferido

- `RemoteRef { host, owner, name }` e `is_github()` (`host == "github.com"`): `crates/arauto-forge/src/remote.rs:5-16`. `parse_remote` descarta a porta (`remote.rs:36`, `split(':').next()`), o que está certo para SSH e errado para `https://host:8443/...`, e recusa mais de dois segmentos (`remote.rs:38-42`).
- Já funciona hoje, sem teste: `SUB@SUB.ghe.com:org/repo` (forma scp, `rsplit('@')` em `remote.rs:35`). O S13 só precisa travar isso com teste e dar o provedor.
- Testes atuais que **mudam**: `rejects_unsupported` espera `None` para `https://gitlab.com/grupo/sub/projeto.git` e `is_github()` falso para `git@gitlab.com:a/b.git` (`remote.rs:93-110`). O primeiro passa a ser aceito (3 segmentos).
- Um caminho de Windows como `C:/Users/x/repo` hoje cai em `None` só porque tem mais de dois segmentos. Ao aceitar subgrupos, vira host `c` com 3 segmentos. Precisa de guarda (host da forma scp com pelo menos 2 caracteres).
- `GitHub::new(host, token)` monta `https://{host}/api/v3` para qualquer host que não seja github.com (`github.rs:383-390`). Para GHE.com está **errado**: a API fica em `https://api.SUB.ghe.com`. `with_api` já aceita URL explícita (`github.rs:393`).
- `segment()` em `github.rs:880-894` recusa `/` no dono, então um `owner` com subgrupos nunca chega à API do GitHub por engano.
- Único consumidor de `parse_remote`/`is_github` fora do crate: `detect_forge` em `src-tauri/src/commands.rs:904-920`, que ignora qualquer remoto que não seja github.com. Hoje um remoto de GHES não é reconhecido, embora o diálogo de conta já aceite host de servidor.
- `forge_login` usa `GitHub::new(&host, &token)` direto (`commands.rs:943-944`) e os tokens ficam no cofre por host, chave `github:{host}` (`src-tauri/src/secrets.rs:25-27`).
- Cliente HTTP com proxy, tempo limite e certificados extras: `net::http_client()` (`crates/arauto-forge/src/net.rs:16`), tempo limite padrão de 30 s (`crates/arauto-core/src/net.rs:36-43`). Validação de host: `net::valid_host` (`net.rs:54`). A mensagem de erro de rede legível já existe em `net::describe` (`net.rs:93`, hoje privada).
- `arauto-store` guarda **um arquivo por repositório** (`RepoCache`, `crates/arauto-store/src/lib.rs:85-120`, migrações por `user_version`). Nenhum crate usa o `arauto-store` ainda (nem `src-tauri/Cargo.toml:14-18` nem o `[workspace.dependencies]` de `Cargo.toml:12-16`). O cache por host precisa de arquivo e tipo próprios.
- Diálogo de conta: o host sai de `new URL(...)` no navegador (`ui/src/app/features/account/account-dialog.ts:56-63`), o "Qual você usa" é fixo em GitHub Self-Hosted e o GitLab está desabilitado com "em breve" (`account-dialog.html:31-44`). Colar `git@host:grupo/repo.git` hoje dá host vazio.
- Comandos do IPC: um acréscimo em `src-tauri/src/commands.rs:42-135` (`generate_handler!`) e em `Commands` de `ui/src/app/core/ipc/ipc.service.ts`.
- (segundo a spec dele, não conferido): trait `Forge`, `enum Provider { GitHub, GitLab }`, `Capabilities { draft, auto_merge, merge_after, reviewers_teams, device_flow }` com `ts-rs`, `forge_for(&RemoteRef, &str)` em `forge.rs`, comando `forge_capabilities(repo)`.

### Contrato final

**`RemoteRef`** (`remote.rs`)

```rust
pub struct RemoteRef {
    pub host: String,            // minúsculo; com ":porta" só em http(s) e porta não padrão
    pub path: Vec<String>,       // todos os segmentos: ["grupo","sub","projeto"]
    pub owner: String,           // path[..n-1].join("/"): "grupo/sub" (GitHub: só o dono)
    pub name: String,            // último segmento, sem ".git"
    pub provider: Option<Provider>, // palpite offline; None = precisa de sondagem
}
impl RemoteRef {
    pub fn full_path(&self) -> String;     // path.join("/")
    pub fn is_github(&self) -> bool;       // provider == Some(GitHub)
}
```

- `owner` e `name` continuam públicos para não mexer em nenhum comando nem no binding `ForgeRepo`. `owner` ganha barras só no GitLab com subgrupos; `${owner}/${name}` continua sendo o caminho completo (a tela "Meu trabalho" depende disso, `ui/src/app/features/work/my-work.ts:63`).
- Palpite offline (`provider`): github.com e `*.ghe.com` → GitHub; gitlab.com → GitLab; host qualquer com 3 ou mais segmentos → GitLab (só o GitLab tem subgrupos); host qualquer com 2 segmentos → `None`.
- GitHub (github.com e `*.ghe.com`) exige exatamente 2 segmentos. Demais hosts aceitam de 2 a 21 segmentos (GitLab permite 20 níveis de subgrupo).
- `ssh.github.com` vira `github.com` e `altssh.gitlab.com` vira `gitlab.com` (SSH pela porta 443).
- Segmento válido: ASCII alfanumérico, `-`, `_`, `.`; recusa `.`, `..` e `-` (o `/-/` do GitLab marca página da web, não é remoto git). Só o último segmento perde o `.git`.
- Forma scp com host de 1 caractere é recusada (letra de unidade do Windows).

**Entrada de instância** (`remote.rs`): `pub fn parse_instance_input(input: &str) -> Option<InstanceHost>` com `InstanceHost { host }`. Aceita host puro (`gitlab.empresa.com`, `host:8443`), URL `https://host[:porta][/qualquer/coisa][?x][#y]`, scp `git@host:grupo/repo.git` e `ssh://...`. Credenciais são descartadas. Porta só vale quando o esquema é http(s) ou a entrada é `host:número`; em SSH/scp a porta é da conexão SSH e some. `http://` é aceito na entrada, mas a sondagem usa sempre `https`.

**`detect.rs`** (novo)

```rust
pub enum InstanceKind { GithubCom, GheCom, Ghes, GitlabCom, GitlabSelfManaged, Unknown }

pub struct Instance {
    pub kind: InstanceKind,
    pub provider: Option<Provider>,   // None só quando Unknown
    pub host: String,
    pub api_base: Option<String>,     // None só quando Unknown
    pub version: Option<String>,      // "3.19.1", "17.8.1"; None se não se sabe
    pub capabilities: Capabilities,   // tudo falso quando Unknown
    pub message: Option<String>,      // pt-BR, só quando Unknown
}
```

`ts-rs` exporta `Instance` e `InstanceKind` (`#[ts(export)]`, `snake_case`, campos opcionais com `#[ts(optional)]`).

Funções públicas:

- `api_base_for_host(host) -> String`: github.com → `https://api.github.com`; `SUB.ghe.com` → `https://api.SUB.ghe.com`; resto → `https://{host}/api/v3` (com a porta, se houver). `GitHub::new` passa a usá-la (corrige o GHE.com).
- `guess_kind(host) -> Option<InstanceKind>`: sem rede, só github.com, `*.ghe.com` e gitlab.com.
- `capabilities_for(kind, version: Option<&Version>) -> Capabilities`: pura.
- `Version { major, minor }` com `Version::parse(&str)`: aceita `17.8.1-ee`, `17.1.0-pre`, `3.19`, `v3.19.1`; recusa texto sem `N.N`. Comparação numérica (17.10 > 17.8).
- `Detector { http, timeout }` com `detect(input: &str) -> Instance` (nunca devolve erro: tudo que falha vira `Unknown` com mensagem). Padrão: `Detector::new()?` com `net::http_client()` e 8 s por sondagem (`RequestBuilder::timeout`, menor que os 30 s globais). Para teste, `Detector::for_tests(base_url)` reescreve o esquema e o host de todas as sondas para o servidor falso e mantém o caminho, de modo que o `wiremock` distingue `/meta`, `/api/v3/meta` e `/api/v4/version`.

Regras de sondagem (a entrada vira host por `parse_instance_input`; inválida → `Unknown` "Endereço inválido", sem rede):

1. `github.com`: sem rede, `GithubCom`, `https://api.github.com`.
2. `gitlab.com`: sem rede, `GitlabCom`, `https://gitlab.com/api/v4`, versão `None` tratada como a mais recente.
3. `SUB.ghe.com` (um rótulo): `GET https://api.SUB.ghe.com/meta`; 200 com JSON objeto → `GheCom`. Qualquer outra coisa → `Unknown` com o motivo (não adivinha por nome).
4. Qualquer outro host: `GET https://HOST/api/v3/meta` e `GET https://HOST/api/v4/version` **em paralelo**.
   - GHES: 200 com JSON objeto contendo `installed_version` (ou `verifiable_password_authentication`) → `Ghes`, versão de `installed_version`. 401 com JSON contendo `documentation_url` (GHES em modo privado) → `Ghes`, versão `None`.
   - GitLab: 200 com JSON `{"version": ...}` → `GitlabSelfManaged` com a versão. 401 com JSON `{"message": "401 Unauthorized"}` → `GitlabSelfManaged`, versão `None` (o `/api/v4/version` exige login: sem token só se reconhece o GitLab, não a versão).
   - GitHub vence se os dois casarem. 200 com HTML (página de SSO), 404, 3xx, JSON sem os campos esperados: não casam.
   - Nenhuma casou → `Unknown`, mensagem pelo primeiro erro útil: "tempo esgotado", "Não foi possível falar com HOST: motivo", "certificado não confiável" (via `describe`) ou "O endereço respondeu, mas não parece GitHub nem GitLab".
5. Nenhum token é enviado nas sondagens e a URL com credencial nunca vai à rede nem à mensagem.

Capabilities (base do GitHub vem da própria `Capabilities` do GitHub do S00; aqui só os ajustes):

| Instância | draft | auto_merge | merge_after | reviewers_teams | device_flow |
| --- | --- | --- | --- | --- | --- |
| github.com | S00 | S00 | falso | S00 | S00 |
| GHE.com | igual ao github.com, menos `device_flow` falso | | | | |
| GHES, qualquer versão | base do GitHub, menos `device_flow` falso | | | | |
| GitLab.com | sim | sim | sim | falso | sim |
| GitLab auto-hospedado, versão ≥ 17.8 | sim | sim | sim | falso | sim |
| GitLab auto-hospedado, 17.1 a 17.7 | sim | sim | falso | falso | sim |
| GitLab auto-hospedado, < 17.1 | sim | sim | falso | falso | falso |
| GitLab auto-hospedado, versão desconhecida | sim | sim | falso | falso | falso |
| Desconhecido | tudo falso | | | | |

`device_flow` em GHES/GHE.com é falso porque o Arauto não tem OAuth app registrado nessas instâncias (hoje o navegador só vale no github.com, `account-dialog.ts:67-70`). Não há limite por versão no GHES (nenhuma fonte para um); só os do GitLab (17.1 e 17.8), que vêm do plano.

**Cache por host** (`crates/arauto-store/src/hosts.rs`, novo; `lib.rs` só ganha `mod hosts; pub use hosts::HostCache;`):

```rust
pub struct HostCache { conn: Connection }
impl HostCache {
    pub fn open(path: &Path) -> Result<Self>;
    pub fn open_in_memory() -> Result<Self>;
    pub fn get(&self, host: &str, now: i64, max_age_secs: i64) -> Result<Option<String>>;
    pub fn put(&self, host: &str, payload: &str, now: i64) -> Result<()>;
    pub fn forget(&self, host: &str) -> Result<()>;
}
```

Tabela `host_instance(host TEXT PRIMARY KEY, payload TEXT NOT NULL, fetched_at INTEGER NOT NULL) WITHOUT ROWID`, migrações por `user_version` como no `RepoCache`. O `payload` é o JSON de `Instance` (o store não conhece o tipo, para o `arauto-store` não depender do `arauto-forge`). Arquivo `hosts.sqlite` em `app_data_dir()` (mesma pasta de `certs`, `src-tauri/src/network.rs:51-58`). Validade de 24 h. `Unknown` **não** é gravado (falha de rede não pode virar verdade por um dia). Cada comando abre o arquivo dentro de `spawn_blocking`; nada vai para o `AppState`.

**Comandos** (`src-tauri/src/commands.rs`, só acréscimos e a troca de `detect_forge`):

- `detect_instance(url: String) -> Instance`: lê o cache (host normalizado), senão sonda e grava. Só devolve erro se o cliente HTTP não montar (`ErrorCode::Network`). `refresh` não existe nesta etapa: o cache vence por tempo (24 h) e é apagado ao desconectar a conta do host.
- `detect_forge` passa a usar uma função pura `pick_forge(remotes, lookup)`: `origin` primeiro; usa `RemoteRef.provider` e, quando for `None`, o provedor do cache do host. Por enquanto só devolve repositórios com provedor GitHub (GitLab chega com S19 a S21), mas agora inclui GHES e GHE.com. **Só lê o cache, nunca sonda a rede** ao abrir o repositório.
- `forge_for` passa a aceitar `RemoteRef.provider == Some(GitHub)` em qualquer host (GHES, GHE.com), com `GitHub::with_api(host, &api_base_for_host(host), token)`; GitLab continua devolvendo o erro de provedor não suportado até o S19. `forge_capabilities(repo)` passa a devolver `Instance.capabilities` do cache quando houver e, sem cache, `capabilities_for(guess_kind(host), None)`.

**Interface** (`ui/src/app/features/account/`)

- Novo `instance.ts` (lógica pura) + `instance.spec.ts`: `looksLikeInstanceInput(text)`, `instanceLabel(i)` ("GitHub Enterprise Server 3.19", "GitHub Enterprise Cloud (acme.ghe.com)", "GitLab 17.8", "GitLab.com", "GitLab Self-Managed"), `providerKindOf(i)` (`github`, `github-server`, `gitlab`, `gitlab-server`; GHE.com usa `github-server`), `canConnect(i)` (barra só o GitLab até o S19; host não reconhecido ainda aceita token, porque há GHES atrás de gateway que esconde o `/meta`).
- `account-dialog.ts/.html/.css`: o campo "Endereço da instância" aceita URL de instância ou de repositório; depois de 600 ms sem digitar (ou Enter, ou perder o foco) chama `detect_instance`. Mostra uma linha `role="status"`: "Verificando…", o rótulo do que foi reconhecido, ou a mensagem de "desconhecido" em tom de erro. Respostas atrasadas são descartadas por um contador de pedidos. O host usado em "Conectar" e na página do token vem de `Instance.host`. Reconheceu GitLab: mostra "GitLab 17.8 reconhecido. O login no GitLab chega em breve." e mantém "Conectar" desligado. Se o diálogo abre com `request().host` de servidor, detecta na hora.
- `ipc.service.ts`: uma linha em `Commands` e os imports `Instance`. Bindings novos `Instance.ts` e `InstanceKind.ts` (gerados).

### Casos de borda decididos

- Credencial na URL (`https://user:token@host/...`): descartada antes de tudo; não entra em `host`, `Instance`, mensagem, log nem cache. Teste confere que a sondagem não manda `Authorization`.
- Porta: `https://host:8443/g/p` → host `host:8443` (a API está na mesma porta); `ssh://git@host:2222/g/p` e `ssh://git@host:22/g/p` → `host`; `https://host:443/...` → `host`; `host:abc`, `host:99999` → recusado.
- `a//b`, `a/b?x=1`, `a/b#y`, `%2F`, `..`, segmento `-`, IPv6 literal (`[::1]`), host vazio ou com rótulo vazio (`a..b`, `.a`), caminho de arquivo, `file://`, `C:/x/y`, `C:\x\y`: `None`.
- Host em maiúsculas vira minúsculo; o caminho mantém a caixa.
- `.git` só no último segmento; nome `.git` sozinho é recusado.
- GitLab em subcaminho (`https://exemplo.com/gitlab/`): fora do escopo; vira `Unknown` com a mensagem genérica.
- Instância atrás de SSO que devolve 200 HTML ou 302 para login: não casa, vira `Unknown`, sem travar.
- Redirecionamentos: segue a política padrão do cliente; o que importa é que só JSON conta.
- Tempo limite: as duas sondagens correm juntas; o total fica perto de 1 timeout, não de 2.
- Cache com payload corrompido ou de versão futura: tratado como falta de cache (re-sonda), nunca erro.
- Host sem rede/offline: `detect_instance` devolve `Unknown` ("Não foi possível falar com HOST: motivo") e não grava; github.com, `*.ghe.com` e gitlab.com não dependem da rede.

### Lista final de testes (escrever primeiro e ver falhar)

`crates/arauto-forge/src/remote.rs`
1. `parses_common_forms`: HTTPS com e sem `.git`, barra final, credencial, host maiúsculo, scp, `ssh://` com e sem porta, `git+ssh://` → mesmo `RemoteRef` de github.com (host, path, owner, name, provider).
2. `gitlab_subgroups`: `git@gitlab.com:grupo/sub/projeto.git` → path de 3 segmentos, owner `grupo/sub`, name `projeto`, provider GitLab; 21 segmentos aceito, 22 recusado; host qualquer com 3 segmentos → GitLab, com 2 → `None`.
3. `github_hosts_need_exactly_two_segments`: `github.com/a/b/c` e `acme.ghe.com/a/b/c` → `None`.
4. `ghe_com_forms`: `https://acme.ghe.com/org/repo.git`, `acme@acme.ghe.com:org/repo.git`, `ssh://acme@acme.ghe.com/org/repo` → host `acme.ghe.com`, provider GitHub.
5. `ports`: tabela https 8443 / 443 / http 80 / ssh 2222 / ssh 22 / porta inválida.
6. `alternate_ssh_hosts`: `ssh://git@ssh.github.com:443/a/b` → `github.com`; `altssh.gitlab.com` → `gitlab.com`.
7. `rejects_unsupported`: lista de recusas acima (substitui a atual, sem o caso do GitLab).
8. `parse_instance_input`: host puro, host:porta, `https://host/qualquer?x#y`, scp, `ssh://`, credencial, colagem de URL de repositório, vazio, espaços, `C:\x`, texto com espaço, IPv6.
9. `owner_name_path_invariants`: `format!("{owner}/{name}") == full_path()` para todos os casos aceitos.

`crates/arauto-forge/src/detect.rs`
10. `version_parse_and_order`: `17.8.1-ee`, `17.1.0-pre`, `3.19`, `v3.19.1`, `17`, lixo; `17.10 > 17.8`.
11. `capabilities_by_version`: tabela da seção acima (GitLab 17.0, 17.1, 17.7, 17.8, 18.0, `None`, GitLab.com; GHES 3.0 e 3.19; GHE.com; Unknown; github.com igual ao do GitHub do S00).
12. `api_base_for_host`: github.com, `acme.ghe.com`, `ghes.empresa.com`, `ghes.empresa.com:8443`.
13. `known_hosts_need_no_network`: github.com e gitlab.com com servidor `.expect(0)`.
14. `ghes_meta`: `/api/v3/meta` 200 com `installed_version: "3.19.1"` → `Ghes` 3.19.1, `api_base` `https://HOST/api/v3`.
15. `ghes_private_mode`: 401 com `documentation_url` → `Ghes`, versão `None`.
16. `ghe_com_meta`: `/meta` 200 → `GheCom`, `api_base` `https://api.SUB.ghe.com`; 404 → `Unknown`.
17. `gitlab_version`: 200 `{"version":"17.8.1-ee"}` → `GitlabSelfManaged` 17.8.1-ee; 401 `{"message":"401 Unauthorized"}` → versão `None`.
18. `unknown_host_messages`: 404 nos dois; 200 HTML; 200 JSON sem campos; 302 para login; cada um → `Unknown` com `message`.
19. `timeout_does_not_hang`: resposta com atraso maior que o limite → `Unknown`, "tempo esgotado", tempo total menor que 2 limites.
20. `connection_refused`: servidor desligado → `Unknown`, "Não foi possível falar com HOST: motivo".
21. `probes_run_once_each_and_without_credentials`: cada rota recebe 1 pedido, nenhum com `Authorization`, e `Instance` serializado não contém a credencial da URL.
22. `invalid_input`: `"não válido"`, URL com credencial e `[::1]`, `host:abc` → `Unknown` "Endereço inválido", `host` vazio, sem pedido de rede.

`crates/arauto-forge/src/github.rs` (acréscimo)
23. `new_uses_api_base_for_host`: `GitHub::new("acme.ghe.com", ..)` aponta para `https://api.acme.ghe.com`.

`crates/arauto-store/src/tests.rs` (acréscimo)
24. `host_cache_roundtrip_and_ttl`: grava, lê, expira com `now` injetado, sobrescreve, `forget`.
25. `host_cache_migrates_and_rejects_newer`: `user_version` maior → `ErrorCode::Cache`.
26. `host_cache_holds_only_payload`: o arquivo SQLite não contém a credencial usada na entrada.

`src-tauri/src/commands.rs` (módulo `tests`)
27. `pick_forge`: `origin` primeiro; github.com e `*.ghe.com` sem cache; host desconhecido com GitHub no cache → reconhecido; sem cache → `None`; gitlab.com → `None` por enquanto; `web_url` correta.

`ui/src/app/features/account/instance.spec.ts`
28. `looksLikeInstanceInput`, `instanceLabel` (cada tipo e versão), `providerKindOf`, `canConnect`.

Bindings `Instance.ts` e `InstanceKind.ts` entram no `cargo test` (o CI compara).

### Arquivos fora da lista da spec (a justificar no relatório final)

- `crates/arauto-forge/src/{lib.rs,github.rs}`: `lib.rs` só ganha `mod detect;` e `pub use`; `github.rs` só a troca das linhas 384-389 por `api_base_for_host` (corrige o GHE.com). O próprio S00 já lista `github.rs`.
- `Cargo.toml` (raiz): `arauto-store = { path = "crates/arauto-store" }` em `[workspace.dependencies]`; `src-tauri/Cargo.toml`: `arauto-store.workspace = true`; `Cargo.lock`. Hoje ninguém depende do `arauto-store`.
- `ui/src/app/core/ipc/ipc.service.ts` e `ui/src/app/core/ipc/bindings/` (pontos de encontro do README).

### Ajustes depois do S00 (conferido no `main` em `d687db1`)

- `Provider` e `Capabilities` ficam em `crates/arauto-forge/src/types.rs:10-58`. `Provider::from_host` só reconhece github.com (`types.rs:18`); `Provider::GitHub.capabilities()` é a base do GitHub (`draft`, `auto_merge`, `reviewers_teams`, `device_flow` verdadeiros, `merge_after` falso). `Provider::GitLab.capabilities()` hoje é tudo falso.
- `RemoteRef::provider()` hoje deriva do host (`remote.rs:19-22`); `forge_for` recusa host sem provedor (`forge.rs:106-111`) e `forge_for_host` aceita qualquer host que não seja gitlab.com (`forge.rs:116-121`). `repo_client` reconstrói um `RemoteRef` literal a partir de `ForgeRepo` (`commands.rs:1456`), e `forge.rs:273` também. Adicionar campos quebra esses dois pontos: serão trocados por `RemoteRef::new(host, path)` e `.with_provider(..)`.
- Decisão: `RemoteRef` ganha o campo `provider: Option<Provider>` (palpite offline); `provider()` passa a devolvê-lo. `Provider::from_host` passa a reconhecer também `*.ghe.com` (GitHub) e gitlab.com (GitLab). Host de GHES só vira GitHub quando o cache de hosts diz isso: `detect_forge` preenche `provider` pelo cache e `repo_client` constrói o `RemoteRef` com `with_provider(GitHub)` (já que `detect_forge` só devolve GitHub).
- `GitHub::new` passa a usar `api_base_for_host` (corrige GHE.com); `forge_for_host` herda a correção.
- `forge_capabilities` (`commands.rs:1474`) e `provider_capabilities` (`commands.rs:1463`): passam a usar `Instance.capabilities` do cache quando houver e `capabilities_for(guess_kind(host), None)` sem cache; o teste `forge_capabilities_follow_the_provider` (`commands.rs:1233`) continua valendo para github.com e gitlab.com. gitlab.com continua devolvendo `UnsupportedProvider` até o S19.
- `Capabilities` da tabela: base do GitHub vem de `Provider::GitHub.capabilities()`. O "[S00]" da seção anterior está resolvido com esses nomes.

### Dúvidas para o chat principal

1. **GitLab sem login não revela a versão** (`/api/v4/version` exige token). Sem conta, o GitLab auto-hospedado fica com `merge_after` e `device_flow` falsos até o S19 repetir a detecção com o token. Aceitável? A alternativa é `detect_instance(url, token?)`, mas muda o contrato da spec.
2. `owner` com subgrupos vale `grupo/sub` (tudo menos o último segmento). O S20 pode preferir o `path` inteiro; os dois estão disponíveis.
3. `repo_forge` só **lê o cache** (não sonda). Um remoto de GHES que nunca passou pelo "Adicionar conta" continua sem forge, como hoje. Prefere sondar com limite de 3 s ao abrir o repositório?

### Ajustes do advisor
- `*.ghe.com` exige exatamente um rótulo antes (`evil.ghe.com.attacker.io` e `a.b.ghe.com` recusados).
- `provider_capabilities`/`forge_capabilities` continuam recusando GitLab (`UnsupportedProvider`) até o S19, mesmo que `from_host("gitlab.com")` passe a devolver `GitLab`.
- `Detector` tem tempo limite injetável; o teste de "sem travar" usa ~250 ms e `set_delay`.
- Interface: detecta por Enter ou ao perder o foco (sem debounce); respostas atrasadas descartadas por contador.
