# S19: GitLab: contas e login

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F3 | 3 | Sonnet | S00, S13 |

Branch: `etapa/gitlab-login`. Regras e definição de pronto em [README](README.md).

## Objetivo

Entrar no GitLab.com e no Self-Managed/Dedicated com device grant, PKCE ou token pessoal.

## Estado atual

- Login só do GitHub em `crates/arauto-forge/src/device.rs` e `features/account/`.
- Tokens no cofre em `src-tauri/src/secrets.rs`.

## Escopo

- Adaptador `GitLab` implementando `user()` da trait.
- Device authorization grant (GitLab ≥ 17.1) com o client id configurável por instância (OAuth app registrado pelo admin); PKCE com loopback quando o device grant não existir; token pessoal sempre.
- Refresh de token (GitLab expira em 2 h): renovação transparente, refresh token no cofre.
- Escopos mínimos (`read_user`, `read_api`, `api` só se pedido), escopos concedidos visíveis na conta.
- Credencial para o git (`oauth2:<token>`) pelo helper existente.

**Fora do escopo:**

- MRs, pipelines e issues (S20, S21).

## Contrato

Comandos de conta passam a aceitar `instance`; `ForgeAccount` ganha `provider`.

## Critérios de aceite

- Login por token em instância self-hosted mostra a conta com o ícone do provedor.
- Token expirado é renovado sem pedir login de novo.
- Nenhum token em log nem em arquivo.

## Testes que vêm primeiro

- `wiremock`: device grant (pending, slow_down, sucesso, expirado), troca PKCE, refresh, `/api/v4/user`.
- Teste que grepa o diretório de dados e os logs por token após login.

## Arquivos

- crates/arauto-forge/src/ (novo gitlab/mod.rs, gitlab/auth.rs)
- src-tauri/src/{secrets.rs,credential.rs,commands.rs}
- ui/src/app/features/account/
- ui/src/app/core/ui/provider.ts

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
