# S10: Diff de imagens

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 1 | Sonnet | nenhuma |

Branch: `etapa/diff-imagens`. Regras e definição de pronto em [README](README.md).

## Objetivo

Mostrar imagens alteradas lado a lado e em sobreposição com controle deslizante.

## Estado atual

- Diff em `crates/arauto-git/src/diff.rs` trata binário como "arquivo binário".
- Painel em `ui/src/app/features/diff/diff-panel.*`.

## Escopo

- Para png, jpg, gif, webp, bmp, ico e svg (svg como imagem, sem script): ler as duas versões do blob e enviar como bytes por `tauri::ipc::Response`.
- Modos: lado a lado, sobreposição com deslizante, diferença de tamanho e dimensões.
- Limite de 20 MB por lado; acima disso, aviso.

**Fora do escopo:**

- Diff pixel a pixel destacado.

## Contrato

Comando `file_blob(repo, rev, path) -> bytes` (rev vazio = árvore de trabalho; `:0` = índice).

## Critérios de aceite

- Imagem alterada num commit mostra antes e depois.
- Imagem nova mostra só depois.
- SVG não executa script (renderizado via `<img>` com blob URL).

## Testes que vêm primeiro

- Integração: `file_blob` lê de commit, índice e árvore em fixture com png binário (SHA-1 e SHA-256).
- vitest: detecção de tipo por extensão e por assinatura de bytes; limite de tamanho.

## Arquivos

- crates/arauto-git/src/diff.rs
- src-tauri/src/commands.rs
- ui/src/app/features/diff/ (novo image-diff.*)
- src-tauri/tauri.conf.json só se a CSP exigir `blob:` em img-src

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
