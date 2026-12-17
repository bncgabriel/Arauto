# S11: Editar arquivo dentro do app

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 1 | Sonnet | nenhuma |

Branch: `etapa/editar-arquivo`. Regras e definição de pronto em [README](README.md).

## Objetivo

Abrir um arquivo da árvore de trabalho num editor com realce de sintaxe e salvar.

## Estado atual

- Não há editor; diff e conflitos usam componentes próprios em `ui/src/app/features/diff/` e `features/conflicts/`.

## Escopo

- CodeMirror 6 (`@codemirror/state`, `view`, linguagens comuns), carregado sob demanda para não pesar no início.
- Botão "Editar" no painel de diff de arquivos da árvore de trabalho; Ctrl+S salva; aviso ao fechar com alterações.
- Rust: `read_worktree_file` e `write_worktree_file` restritos a caminhos dentro do repositório (sem `..`, sem seguir symlink para fora), arquivos até 5 MB, mantendo o fim de linha original.

**Fora do escopo:**

- Substituir o diff ou o editor de conflitos pelo CodeMirror.

## Contrato

Comandos `read_worktree_file(repo, path)`, `write_worktree_file(repo, path, contents)`.

## Critérios de aceite

- Salvar atualiza o status e o diff.
- Caminho `../fora` é recusado.
- Arquivo CRLF continua CRLF após salvar.

## Testes que vêm primeiro

- Rust: validação de caminho (`..`, absoluto, symlink para fora), preservação de CRLF, limite de tamanho.
- vitest: detecção de linguagem por extensão; estado "sujo" do editor.

## Arquivos

- src-tauri/src/commands.rs (ou crates/arauto-git novo worktree_file.rs)
- ui/src/app/features/ (novo editor/)
- ui/package.json

## Detalhamento do agente

### Estado atual conferido

- Não existe nenhum comando de leitura/escrita de arquivo da árvore de trabalho. O mais próximo é `ops::read_conflicted` / `ops::write_resolution` (`crates/arauto-git/src/ops.rs:639`, `:660`), restrito a arquivos em conflito, com limite próprio e sem validação de symlink.
- Comandos de leitura simples seguem o padrão `state.session(repo)?.path()` (`src-tauri/src/commands.rs:521`); o `generate_handler!` começa em `commands.rs:38`.
- `IpcService` tem o mapa `Commands` (`ui/src/app/core/ipc/ipc.service.ts:50` em diante); toda chamada passa por ele.
- O painel de diff é `ui/src/app/features/diff/diff-panel.{ts,html,css}`. O diff da árvore de trabalho vem do `resource` `working` (`diff-panel.ts:80`), que só recarrega quando `store.status()` muda. O status não carrega contagem de linhas, então salvar um arquivo que já era "modificado" não o recarregaria: o painel precisa de um contador próprio de revisão.
- O watcher (`src-tauri/src/watcher.rs`) já emite `repo://changed` com `files: true` quando um arquivo rastreado ou não ignorado muda; a interface recarrega o status ao receber (`repo.store.ts:143`). Mesmo assim a interface chama `store.reloadStatus()` ao salvar, para não depender do atraso do watcher.
- Há tema claro e escuro por variáveis CSS em `ui/src/styles.css`; o editor usa só essas variáveis.

### Contrato final

Módulo novo `crates/arauto-git/src/worktree_file.rs` (síncrono, só sistema de arquivos; os comandos o chamam em `spawn_blocking`):

- `read_worktree_file(repo: &Path, path: &str) -> Result<String, AppError>`: devolve o conteúdo como está no disco (CRLF incluso).
- `write_worktree_file(repo: &Path, path: &str, contents: &str) -> Result<(), AppError>`.
- Comandos IPC `read_worktree_file(repo, path) -> string` e `write_worktree_file(repo, path, contents) -> void`. Sem tipos novos, então sem bindings novos. A escrita entra na fila de escritas do repositório (`JobKind::Write`, não grava no meio de um checkout) mas não recalcula o grafo; a interface recarrega o status e o diff.

Regras de caminho (`path` relativo à raiz do repositório, com `/`):

- Recusa: vazio, byte NUL, absoluto (`/x`, `\x`, `C:\x`), qualquer componente `..`, qualquer componente `.git` (sem distinguir maiúsculas), diretório, arquivo inexistente (só edita arquivo existente; não cria).
- Resolve com `canonicalize` e exige que o resultado fique dentro da raiz canônica: symlink (do arquivo ou de uma pasta do caminho) que aponte para fora é recusado; symlink que aponta para dentro do repositório é aceito.
- Leitura: arquivo maior que 5 MiB (5 242 880 bytes) é recusado; conteúdo com byte NUL (binário) ou UTF-8 inválido é recusado. Escrita: o que iria ao disco (já com o fim de linha do arquivo, que pode crescer com CRLF) maior que 5 MiB é recusado.
- Escrita mantém o fim de linha do arquivo: `\r\n` do texto recebido vira `\n`; se o arquivo atual tem `\r\n` e a quantidade de `\r\n` é maior ou igual à de `\n` soltos (e maior que zero; arquivo sem quebras fica LF), o texto é gravado com `\r\n`; senão com `\n`. Arquivo misto fica uniforme no estilo dominante; `\r` solto não é tratado (vira o que o editor mandar).
- Todos os erros usam `ErrorCode::Io` com mensagem em português (não se cria código novo para não mexer em `arauto-core`).

Interface:

- `features/editor/editor-language.ts`: `languageFor(path)` puro, por extensão (sem distinguir maiúsculas) e alguns nomes exatos; devolve um id ou `undefined`.
- `features/editor/edit-buffer.ts`: funções puras `normalizeEol`, `openBuffer`, `withEdit`, `afterSave`, `isDirty`, e `canEditChange(file)` (esconde "Editar" para arquivo apagado ou em conflito).
- `features/editor/cm-languages.ts` e `cm-setup.ts`: carregam CodeMirror e as linguagens por `import()` dinâmico, só ao abrir o editor.
- `features/editor/file-editor.{ts,html,css}`: componente com cabeçalho (caminho, "Salvar", "Fechar editor"), Ctrl/Cmd+S, e, ao fechar a janela com alterações, pede confirmação por `getCurrentWindow().onCloseRequested` (exige `core:window:allow-destroy` em `src-tauri/capabilities/default.json`, porque sem `preventDefault` o JS chama `destroy()`).
- `DiffPanel`: botão "Editar" na linha do arquivo, só quando a seleção é da árvore de trabalho fora do stage (alterado ou não rastreado; apagado e em conflito ficam de fora), porque é isso que o editor altera e o diff exibido precisa mudar ao salvar; enquanto edita, abas e modo do diff ficam desativados; ×, troca do arquivo selecionado e seleção de um commit no grafo, com alterações, pedem confirmação (na troca recusada a seleção volta ao arquivo editado); depois de salvar, o `working` recarrega.

### Casos de borda

Arquivo vazio; arquivo sem quebra de linha final (preservado, o editor não acrescenta); BOM (preservado como caractere); symlink para dentro; pasta intermediária que é symlink para fora; `a/../b` (recusado mesmo ficando dentro); arquivo apagado entre abrir e salvar (erro de arquivo inexistente); arquivo trocado por outro processo durante a edição (a última gravação vence, risco registrado).

### Lista final de testes

Rust (`worktree_file.rs`): lê arquivo comum; recusa `..`, `a/../b`, absoluto, vazio, NUL, `.git/config`, diretório e inexistente; recusa symlink de arquivo para fora; recusa symlink de pasta para fora; aceita symlink para dentro; recusa leitura acima de 5 MiB e aceita exatamente 5 MiB; recusa escrita acima do limite; recusa binário e não UTF-8; escrita mantém CRLF, mantém LF, texto com CRLF num arquivo LF fica LF, arquivo vazio recebe LF, arquivo misto segue o dominante; permissões do arquivo mantidas; integração com git: salvar um arquivo rastreado aparece como modificado em `status::status`.

vitest: `languageFor` (extensões, maiúsculas, nomes exatos, desconhecido, sem extensão, arquivo oculto); `normalizeEol`; buffer sujo (recém-aberto limpo, editar suja, voltar ao texto original limpa, `afterSave` limpa, CRLF carregado não conta como sujo); `canEditChange`.

### Lacunas conhecidas

Trocar de aba de repositório descarta as alterações do editor sem perguntar (o efeito do painel fecha o editor); trocar a tela (`store.view`) destrói o painel. O aviso cobre ×, troca de arquivo, seleção de commit e fechar a janela.
