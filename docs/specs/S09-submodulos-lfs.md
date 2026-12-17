# S09: Submódulos e LFS

| Fase | Onda | Modelo | Depende de |
| --- | --- | --- | --- |
| F4 | 1 | Sonnet | nenhuma |

Branch: `etapa/submodulos-lfs`. Regras e definição de pronto em [README](README.md).

## Objetivo

Ver e atualizar submódulos e acompanhar o LFS sem bloquear a interface.

## Estado atual

- Clone já aceita `--recurse-submodules` (`crates/arauto-git/src/ops.rs:838-862`).
- Status ignora sujeira de submódulos (`crates/arauto-git/src/diff.rs:280`).
- Versão do LFS detectada em `crates/arauto-git/src/config.rs:24-36`.

## Escopo

- Submódulos: listar (`git submodule status`), estado (não inicializado, commit diferente, sujo), "Inicializar e atualizar", "Atualizar", "Abrir" em aba. Em job, com progresso.
- LFS: no detalhe do arquivo, selo "LFS" quando o caminho casa com `filter=lfs` no `.gitattributes`; ação "Baixar arquivos LFS" (`git lfs pull`) e "Rastrear com LFS" (`git lfs track`) no menu do arquivo.
- Push e pull continuam pelo git (o LFS roda pelos hooks dele).

**Fora do escopo:**

- Configurar servidor LFS.

## Contrato

Comandos `submodules(repo)`, `submodule_update(repo, paths, init)`, `lfs_pull(repo)`, `lfs_track(repo, pattern)`; tipos com binding.

## Critérios de aceite

- Fixture com submódulo: lista mostra o caminho e o estado; atualizar sincroniza o commit.
- Sem `git lfs` instalado, as ações de LFS ficam ocultas e o selo continua.

## Testes que vêm primeiro

- Fixture existente de submódulo (`fixtures/gen.sh`): parser e integração de update.
- Parser de `git submodule status` (prefixos `-`, `+`, `U`).
- Detecção de LFS pelo `.gitattributes` (função pura, vários padrões).

## Arquivos

- crates/arauto-git/src/ (novo submodule.rs, lfs.rs)
- src-tauri/src/commands.rs
- ui/src/app/features/sidebar/ e features/diff/

## Detalhamento do agente

_A preencher pelo agente no passo 1: estado atual conferido com `arquivo:linha`, contrato final, casos de borda e lista final de testes._
