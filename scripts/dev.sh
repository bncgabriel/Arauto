#!/usr/bin/env bash
# Abre o Arauto em modo de desenvolvimento, com hot reload:
# a interface (Angular) recarrega sozinha e o Rust recompila ao salvar.
#
# Uso:
#   scripts/dev.sh          abre com o seu perfil normal
#   scripts/dev.sh --novo   abre como usuário novo (perfil limpo e temporário)
set -euo pipefail

RAIZ="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI="$RAIZ/ui/node_modules/.bin/tauri"

if [[ ! -x "$TAURI" ]]; then
  echo "Instalando dependências da interface..."
  (cd "$RAIZ/ui" && npm install)
fi

if [[ "${1:-}" == "--novo" ]]; then
  PERFIL="$(mktemp -d -t arauto-perfil-XXXXXX)"
  mkdir -p "$PERFIL/data" "$PERFIL/config" "$PERFIL/cache"
  export XDG_DATA_HOME="$PERFIL/data"
  export XDG_CONFIG_HOME="$PERFIL/config"
  export XDG_CACHE_HOME="$PERFIL/cache"
  trap 'rm -rf "$PERFIL"' EXIT
  echo "Perfil limpo em $PERFIL (apagado ao fechar)"
fi

export TAURI_APP_PATH="$RAIZ/src-tauri"
export TAURI_FRONTEND_PATH="$RAIZ/ui"

cd "$RAIZ"
"$TAURI" dev
