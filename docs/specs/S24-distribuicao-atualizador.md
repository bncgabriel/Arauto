# S24: Distribuição e atualização automática

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 5 | Sonnet | S22 |

Branch: `etapa/distribuicao-atualizador`. Regras e definição de pronto em [README](README.md).

## Objetivo

Gerar instaladores assinados por tag e atualizar o app sozinho.

## Estado atual

- `bundle.targets` já lista deb, rpm, appimage, msi, nsis (`src-tauri/tauri.conf.json`).
- Só existe `ci.yml`; `scripts/check-bundle-size.sh` mede tamanho.

## Escopo

- `.github/workflows/release.yml` em tag `v*`: build Linux e Windows, assinatura do updater, release com os artefatos e `latest.json`.
- `tauri-plugin-updater` com chave pública no config; verificação ao abrir e em Configurações > Geral ("Procurar atualização").
- Tamanho máximo de 20 MB checado no release também.
- Assinatura de código no Windows deixada como passo opcional com segredo (o certificado é decisão do usuário).

**Fora do escopo:**

- Loja (Flathub, winget).

## Contrato

Sem IPC novo além do plugin.

## Critérios de aceite

- Instalar v0.1.0 e publicar v0.1.1 de teste: o app oferece e aplica a atualização.
- Release falha se o .deb ou o MSI passar de 20 MB.

## Testes que vêm primeiro

- `actionlint` no workflow.
- Teste do script de tamanho com arquivo falso acima e abaixo do limite.

## Arquivos

- .github/workflows/release.yml
- src-tauri/{Cargo.toml,tauri.conf.json,src/lib.rs}
- ui/src/app/features/settings/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
