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

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
