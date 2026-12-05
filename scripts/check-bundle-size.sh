#!/usr/bin/env bash
# Falha se algum instalador gerado passar do limite (meta: menos de 20 MB).
# Uso: scripts/check-bundle-size.sh [limite_em_MB]
set -euo pipefail
LIMIT_MB="${1:-20}"
LIMIT=$((LIMIT_MB * 1024 * 1024))
shopt -s nullglob
files=(target/release/bundle/{deb/*.deb,rpm/*.rpm,appimage/*.AppImage,msi/*.msi,nsis/*.exe})
if [ ${#files[@]} -eq 0 ]; then
  echo "nenhum instalador encontrado em target/release/bundle" >&2
  exit 1
fi
fail=0
for f in "${files[@]}"; do
  size=$(wc -c < "$f")
  printf '%-70s %6.2f MB\n' "$f" "$(awk "BEGIN { print $size / 1048576 }")"
  if [ "$size" -ge "$LIMIT" ]; then
    echo "  acima do limite de ${LIMIT_MB} MB" >&2
    fail=1
  fi
done
exit $fail
