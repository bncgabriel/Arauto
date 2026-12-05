#!/usr/bin/env bash
# Clone do kernel Linux usado nos benchmarks (meta: grafo de 100 mil+ commits
# visível em menos de 2 s). Clone sem blobs antigos (--filter=blob:none): traz
# todo o histórico de commits e só os arquivos do checkout atual.
# Uso: fixtures/linux.sh [destino]   (padrão: ~/.cache/arauto/bench/linux)
set -euo pipefail

DEST="${1:-${ARAUTO_BENCH_DIR:-$HOME/.cache/arauto/bench}/linux}"
URL="https://github.com/torvalds/linux.git"

if [ -d "$DEST/.git" ]; then
  echo "atualizando $DEST"
  git -C "$DEST" fetch --quiet origin
  git -C "$DEST" reset --quiet --hard origin/HEAD
else
  echo "clonando $URL em $DEST (alguns GB, pode demorar)"
  mkdir -p "$(dirname "$DEST")"
  git clone --filter=blob:none "$URL" "$DEST"
fi
echo "commits: $(git -C "$DEST" rev-list --count HEAD)"
