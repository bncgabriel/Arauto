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

### Estado atual conferido

- `FileDiff` (`crates/arauto-git/src/diff.rs:36`) não diz se o arquivo é novo ou removido, e num diff binário o git nem emite `---`/`+++` (`diff.rs:107-125` só marca `binary = true`). Por isso a interface não consegue saber, pelo `FileDiff`, qual lado existe: a ausência vem do próprio `file_blob`.
- O painel mostra "Arquivo binário: o conteúdo não é exibido." em `ui/src/app/features/diff/diff-view.html:2`; o painel que escolhe o que mostrar é `diff-panel.html:84-86`, e o `view` (commit, stage, árvore) está em `diff-panel.ts:88-105`.
- O padrão para devolver bytes já existe: `graph_window` (`src-tauri/src/commands.rs:296-319`) devolve `tauri::ipc::Response`; no lado TS é `ArrayBuffer` (`ipc.service.ts:93`).
- Leitura de blob: o runner `GitCli::run` com `RunOpts` (`cli.rs:132`) devolve `stdout` em bytes; é o mesmo que `diff.rs:785` usa em `git show :f.txt`.
- CSP atual (`src-tauri/tauri.conf.json:26`): `img-src 'self' data: asset: https://avatars…`; **não** tem `blob:`, então precisa ser acrescentado.
- Não existe fixture com imagem em `fixtures/gen.sh`, e o helper `fixture()` é privado de `read.rs`. Os testes de integração criam o repositório num `tempdir` com `git init --object-format=sha1|sha256`, no mesmo estilo dos testes de `diff.rs` (`repo_with_two_hunks`), sem tocar em `gen.sh`.

### Contrato final

`file_blob(repo: u32, rev: String, path: String) -> bytes` (`tauri::ipc::Response`; `ArrayBuffer` no TS). Em Rust: `diff::file_blob(git, repo, rev, path) -> Result<Vec<u8>, AppError>`.

- `rev`: `""` = árvore de trabalho; `":0"` = índice; `HEAD` ou id hexadecimal (4 a 64 dígitos), com `^` opcional no fim (primeiro pai, o mesmo que o `commit_diff` usa). Qualquer outra coisa é erro `Internal` ("revisão inválida"), para nada virar opção do git.
- `path`: relativo ao repositório, só componentes normais (sem `..`, sem `.`, sem raiz, sem NUL nem quebra de linha); senão erro `Internal`.
- Arquivo que não existe nessa revisão (ou não é blob: pasta, submódulo, commit raiz sem pai) devolve **0 bytes**. É assim que a interface sabe que o lado não existe ("imagem nova mostra só depois"). Um arquivo realmente vazio também dá 0 bytes e é tratado como ausente (uma imagem de 0 bytes não é imagem válida).
- Acima de `MAX_BLOB_BYTES` = 20 MiB: erro `Io` "arquivo maior que 20 MB: não é exibido como imagem". O tamanho é conferido antes de ler o conteúdo (`cat-file --batch-check` / metadata), então nada grande atravessa o IPC.
- Árvore de trabalho: lê o arquivo com `tokio::fs`; link simbólico ou caminho que, resolvido, sai do repositório, é recusado; arquivo inexistente = 0 bytes.
- Revisões: `git cat-file --batch-check` (spec pela entrada padrão, sem interpretar o `rev:path` como opção) e depois `git cat-file blob <spec>`. Sem filtros de smudge/textconv: são os bytes gravados.

Interface (`ui/src/app/features/diff/`):

- `image-type.ts` (lógica pura, com `image-type.spec.ts`): `imageMimeByPath(path)`, `sniffImageMime(bytes)`, `resolveImageMime(path, bytes)` (assinatura vence a extensão; SVG só por extensão + conferência de que o texto contém `<svg`), `exceedsImageLimit(bytes)`, `imageSides(...)` (quais `rev`/`path` pedir para cada situação: commit, stage, árvore, não rastreado), `sizeChange(before, after)`.
- `image-diff.ts/html/css`: componente `app-image-diff`. Carrega os dois lados por `file_blob`, cria `blob:` URL só com o mime resolvido, mostra `<img>` (SVG também via `<img>`, nunca inline nem `<object>`), revoga as URLs ao trocar e ao destruir. Modos "Lado a lado" e "Sobreposição" (controle deslizante com `<input type="range">` e rótulo); com um lado só mostra só esse, com a etiqueta "Novo" ou "Removido". Linha de informação: dimensões (`naturalWidth × naturalHeight`) e tamanhos antes → depois, com a diferença.
- `diff-panel`: para `binary` com extensão de imagem mostra `app-image-diff` no lugar da frase de binário; para SVG (que o git trata como texto) mostra a imagem acima do diff de texto.
- CSP: `img-src` ganha `blob:`.

### Casos de borda

- Commit raiz: `<commit>^` não existe, lado "antes" ausente (imagem nova).
- Imagem removida: lado "depois" ausente (só o antes aparece).
- Renomeada: lado "antes" pede `old_path`.
- Merge: primeiro pai (igual ao `commit_diff`).
- Arquivo de LFS (ponteiro de texto) ou imagem corrompida: assinatura não bate, a interface mostra "Não foi possível ler este lado como imagem" em vez de imagem quebrada.
- Imagem com mais de 20 MB: aviso no lado afetado, o outro lado continua.
- Nomes com espaço, acento e `#`/`%`: o caminho vai como argumento/entrada padrão, não como URL.

### Lista final de testes

Rust (`diff.rs`, SHA-1 e SHA-256, repositório temporário com PNG binário de verdade):

1. `file_blob` lê o PNG de um commit, do pai (`^`) e do `HEAD`.
2. Lê do índice (`:0`) com o arquivo da árvore diferente do índice, e da árvore de trabalho; os três devolvem bytes distintos, byte a byte iguais ao esperado.
3. Arquivo ausente na revisão, commit raiz `^` e árvore de trabalho sem o arquivo: 0 bytes.
4. Recusas: `rev` inválido (`HEAD; rm -rf /`, `--help`, `main`), caminho com `..`, absoluto, `.`/vazio, quebra de linha; link simbólico na árvore.
5. Limite: blob acima do limite dá erro (limite injetado por parâmetro interno para o teste não gravar 20 MB; um teste usa o limite real com 20 MiB + 1 na árvore de trabalho).
6. Nome com espaço e acento.

vitest (`image-type.spec.ts`): mime por extensão (todas as 7, maiúsculas, caminho com pontos, sem extensão); assinatura de cada formato (png, jpg, gif87/89a, webp, bmp, ico) e rejeição de texto/ponteiro LFS; assinatura vence extensão; SVG com BOM e declaração xml; `exceedsImageLimit` nos extremos (20 MiB passa, +1 não); `imageSides` para commit/stage/árvore/não rastreado/renomeado/raiz; `sizeChange`.

### Acréscimos depois da implementação

- Testes Rust a mais: `commit_diff_path_of_a_binary_image_is_the_real_path` (o `FileDiff.path` de um binário com acento e espaço é o caminho real, então o que a interface envia a `file_blob` funciona) e `file_blob_with_unborn_head` (imagem no stage num repositório sem commits: `HEAD` devolve 0 bytes, `:0` devolve os bytes).
- Os testes de integração criam o repositório em `tempdir` com `--object-format=sha1|sha256` em vez de usar `fixtures/gen.sh`: não existe fixture com imagem, o `fixture()` de `read.rs` é privado e `gen.sh` não está na lista de arquivos.
- `ipc.service.ts` recebe uma única linha (`file_blob`), como ponto de encontro.
- A leitura da árvore de trabalho usa `std::fs` dentro de `spawn_blocking` (o `tokio` do projeto não tem a feature `fs`).
- O painel só recarrega a imagem quando `rev`/`path` dos lados mudam (`sameSides`), não a cada atualização de status.
