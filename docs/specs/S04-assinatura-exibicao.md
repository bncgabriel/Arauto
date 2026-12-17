# S04: Mostrar a assinatura dos commits

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F2 | 1 | Sonnet | nenhuma |

Branch: `etapa/assinatura-exibicao`. Regras e definição de pronto em [README](README.md).

## Objetivo

Mostrar no painel do commit se ele é assinado (GPG ou SSH) e se a assinatura é válida.

## Estado atual

- Leituras desligam `log.showSignature` em `crates/arauto-git/src/cli.rs:243`.
- Detalhes do commit em `crates/arauto-git/src/refs.rs` (`CommitDetails`) e painel em `ui/src/app/features/commit/`.

## Escopo

- Campo `signature: Option<SignatureInfo>` em `CommitDetails`, com `status` (válida, inválida, chave desconhecida, expirada, revogada), `kind` (gpg, ssh, x509) e `signer`.
- Leitura via `git log -1 --format=%G?%x1f%GS%x1f%GK` só ao abrir o detalhe (não no grafo inteiro).
- Selo no painel: "Assinado por X" ou "Assinatura não verificada", com explicação no tooltip.

**Fora do escopo:**

- Verificar assinatura no grafo inteiro.
- Configurar chaves (já existe em Configurações > Git).

## Contrato

`SignatureInfo` com binding; sem comando novo (vem no detalhe do commit).

## Critérios de aceite

- Commit sem assinatura: sem selo.
- Commit assinado com chave SSH conhecida via `gpg.ssh.allowedSignersFile`: selo de válido.
- Com chave desconhecida: selo de não verificada, sem erro.

## Testes que vêm primeiro

- Fixture novo gerado no teste: chave SSH temporária (`ssh-keygen` em tempdir), commit assinado, `allowedSignersFile` apontando para ela; checa status válido e desconhecido.
- Parser de `%G?` cobre todos os códigos (`G B U X Y R E N`).

## Arquivos

- crates/arauto-git/src/{refs.rs,cli.rs}
- ui/src/app/features/commit/

## Detalhamento do agente

### Estado atual conferido

- `read_only_env` (`crates/arauto-git/src/cli.rs:233`) liga, em toda leitura, `log.showSignature=false` e troca `gpg.program`, `gpg.ssh.program` e `gpg.x509.program` por `false` (cli.rs:236-239). A leitura é automática e a configuração do repositório pode vir de origem não confiável, então isso é proteção de segurança. Efeito colateral: com esse ambiente o `%G?` não verifica nada (testado à mão: `gpg.ssh.program=false` devolve `B`). O módulo precisa de uma leitura que **verifica** sem reabrir a brecha.
- `commit_details` (`crates/arauto-git/src/refs.rs:240`) roda `git show -s` com `read_only: true`; `CommitDetails` está em `refs.rs:228` e é exportado pelo `ts-rs`. O comando Tauri `commit_details` está em `src-tauri/src/commands.rs:432` e só repassa o resultado: **não precisa mudar**.
- Interface: `commit_details` em `ui/src/app/core/ipc/ipc.service.ts:100`; carregado por `ui/src/app/core/repo/commit-data.ts:42`; painel em `ui/src/app/features/commit/commit-panel.{ts,html,css}` (lista `dl.facts` com Autor/Committer/Commit/Pai).

### Comportamento do git observado (git 2.53)

- Commit assinado por SSH sem `gpg.ssh.allowedSignersFile` configurado: `%G?` = `N` (e `error:` no stderr, saída 0), embora o commit **tenha** assinatura. Logo `N` sozinho não diz "sem assinatura".
- Com o arquivo apontando para a chave certa: `G`, `%GS` = principal (e-mail), `%GK` = `SHA256:…`.
- Com o arquivo apontando para outra chave: `U`, `%GS` vazio, `%GK` preenchido.
- O tipo (gpg/ssh/x509) não vem do `%G`. Sai do cabeçalho `gpgsig` (ou `gpgsig-sha256`) do objeto, via `git cat-file commit`: `-----BEGIN PGP SIGNATURE-----` (gpg), `-----BEGIN SSH SIGNATURE-----` (ssh), `-----BEGIN SIGNED MESSAGE-----` (x509). O mesmo cabeçalho diz se o commit é assinado: sem cabeçalho, sem selo, e o git de verificação nem chega a rodar.

### Contrato final

```rust
#[serde(rename_all = "snake_case")]
pub enum SignatureStatus { Valid, Invalid, UnknownKey, Expired, Revoked }
#[serde(rename_all = "snake_case")]
pub enum SignatureKind { Gpg, Ssh, X509 }
pub struct SignatureInfo {
    pub status: SignatureStatus,
    pub kind: SignatureKind,
    pub signer: Option<String>, // %GS; vazio vira None
    pub key: Option<String>,    // %GK; só para o tooltip
}
// CommitDetails ganha: pub signature: Option<SignatureInfo>
```

Mapeamento de `%G?`: `G`→Valid, `B`→Invalid, `U`→UnknownKey (assinatura boa, mas a chave não é de confiança), `E`→UnknownKey (não deu para checar: falta a chave), `X` e `Y`→Expired, `R`→Revoked, `N`→UnknownKey **quando há cabeçalho de assinatura** (o git não conseguiu verificar, por exemplo sem `allowedSignersFile`). Sem cabeçalho: `signature = None`. Falha ao rodar a verificação (git erra, programa ausente): também UnknownKey, sem erro para o usuário. Código desconhecido: UnknownKey.

Leitura que verifica (`RunOpts.verify_signatures`, vale só com `read_only`): igual à leitura protegida, mas sem as três trocas fixas de programa. No lugar, a configuração é listada em todos os escopos; as chaves `gpg.program`, `gpg.openpgp.program`, `gpg.ssh.program` e `gpg.x509.program` definidas em escopo do repositório (local, worktree, command) são trocadas pelo valor do sistema/global ou pelo padrão do git (`gpg`, `gpg`, `ssh-keygen`, `gpgsm`). Assim o programa que o usuário configurou na máquina é usado e um programa vindo do repositório nunca roda.

Rodam, só se o commit tiver assinatura: `git cat-file commit <id>` (leitura protegida) e `git log -1 --format=%G?%x1f%GS%x1f%GK <id>` (leitura que verifica). O id já é validado como hexadecimal.

Interface: lógica pura em `ui/src/app/features/commit/signature-badge.ts` (`signatureBadge(sig)` devolve `{ label, tone, tooltip }`), testada em `signature-badge.spec.ts`. Selo no `dl.facts`, linha "Assinatura". Válida: "Assinado por X" (X = signer, ou "chave SHA256:…" sem signer), tom ok. Qualquer outra: "Assinatura não verificada", tom aviso (inválida: tom perigo), com a explicação do caso no tooltip. Sem assinatura: nada.

### Casos de borda

- `signer` vazio ou só espaços → `None`; `key` idem.
- Cabeçalho `gpgsig` só vale na área de cabeçalhos do objeto (antes da linha em branco); texto "gpgsig" na mensagem não conta.
- Repositório sha256 (`gpgsig-sha256`) também conta (teste de integração com `--object-format sha256`).
- `mergetag` (merge de tag assinada) carrega `BEGIN PGP SIGNATURE` em linhas de continuação: só cabeçalhos `gpgsig`/`gpgsig-sha256` de nível superior contam.
- `log.showSignature=true` no repositório não pode quebrar o parse: a verificação mantém essa chave desligada (coberto no teste do SSH válido).
- Risco aceito: `gpg.ssh.allowedSignersFile` vindo da configuração do repositório pode fazer um commit aparecer como "Assinado por X" (engano, não execução de código).
- Testes SSH rodam também no CI do Windows (não verificado localmente).
- Configuração do repositório com `gpg.ssh.program` apontando para um script: o script **não** pode rodar.

### Lista final de testes

Rust (`refs.rs`, módulo `tests`):
1. `parses_every_g_code`: todos os códigos `G B U X Y R E N` e um desconhecido.
2. `detects_signature_kind_from_header`: pgp, ssh, x509, `gpgsig-sha256`, multilinha, "gpgsig" só na mensagem, sem cabeçalho.
3. `parses_signature_output`: signer/key vazios viram `None`; saída malformada vira UnknownKey.
4. `commit_without_signature_has_none`: commit comum, `signature == None`.
5. `ssh_signed_commit_is_valid_with_allowed_signers`: `ssh-keygen` num tempdir, commit assinado, `allowedSignersFile` certo → Valid, kind Ssh, signer = principal.
6. `ssh_signed_commit_with_unknown_key`: arquivo com outra chave → UnknownKey, sem erro.
7. `ssh_signed_commit_without_allowed_signers_is_unverified`: sem arquivo → UnknownKey, sem erro.
8. `repo_configured_signing_program_never_runs`: `gpg.ssh.program` local aponta para script que grava um arquivo; depois de `commit_details` o arquivo não existe.

Rust (`cli.rs`, módulo `tests`): `gpg_program_overrides_replace_only_repo_scopes` (escopos system/global preservados, local/worktree/command trocados, padrões).

Interface: `signature-badge.spec.ts` cobre cada status, signer ausente, tooltip e `undefined`.
