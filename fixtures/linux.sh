#!/usr/bin/env bash
# Clone do kernel Linux usado nos benchmarks (meta: grafo de 100 mil+ commits
# visível em menos de 2 s). Clone sem árvores nem arquivos (--filter=tree:0,
# sem checkout): traz só os commits, que é o que o grafo lê. HTTP/1.1 evita
# quedas de stream HTTP/2 em downloads longos.
# Uso: fixtures/linux.sh [destino]   (padrão: ~/.cache/arauto/bench/linux)
set -euo pipefail

DEST="${1:-${ARAUTO_BENCH_DIR:-$HOME/.cache/arauto/bench}/linux}"
URL="https://github.com/torvalds/linux.git"

if [ -d "$DEST/.git" ]; then
  echo "atualizando $DEST"
  git -C "$DEST" -c http.version=HTTP/1.1 fetch --quiet origin
else
  echo "clonando $URL em $DEST (só commits, pode demorar)"
  mkdir -p "$(dirname "$DEST")"
  git -c http.version=HTTP/1.1 clone --filter=tree:0 --no-checkout "$URL" "$DEST"
fi
echo "commits: $(git -C "$DEST" rev-list --count HEAD)"
# O commit-graph é o que torna a leitura rápida; o git só o grava em gc.
git -C "$DEST" commit-graph write --reachable --no-progress
echo "commit-graph gravado"
