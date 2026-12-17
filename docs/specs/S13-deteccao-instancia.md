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

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
