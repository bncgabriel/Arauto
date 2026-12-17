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

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
