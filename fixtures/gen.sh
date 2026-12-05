#!/usr/bin/env bash
# Gera os repositórios de teste em fixtures/out/. Determinístico: autor, datas
# e mensagens fixos, então os SHAs são iguais em toda máquina (Linux e Git Bash
# no Windows). Uso: fixtures/gen.sh [destino]
# Formato de hash: ARAUTO_OBJECT_FORMAT=sha1 (padrão) ou sha256.
set -euo pipefail

OUT="${1:-$(cd "$(dirname "$0")" && pwd)/out}"
FORMAT="${ARAUTO_OBJECT_FORMAT:-sha1}"
rm -rf "$OUT"
mkdir -p "$OUT"

export GIT_AUTHOR_NAME="Arauto Fixture" GIT_AUTHOR_EMAIL="fixture@arauto.invalid"
export GIT_COMMITTER_NAME="$GIT_AUTHOR_NAME" GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
TICK=1700000000

g() { git -c init.defaultBranch=main -c commit.gpgsign=false -c tag.gpgsign=false \
         -c core.autocrlf=false -c protocol.file.allow=always "$@"; }

# Commit com data crescente e conteúdo previsível.
c() {
  local msg="$1" file="${2:-file.txt}"
  TICK=$((TICK + 60))
  export GIT_AUTHOR_DATE="$TICK +0000" GIT_COMMITTER_DATE="$TICK +0000"
  echo "$msg" >> "$file"
  g add "$file"
  g commit -q -m "$msg"
}

merge() {
  TICK=$((TICK + 60))
  export GIT_AUTHOR_DATE="$TICK +0000" GIT_COMMITTER_DATE="$TICK +0000"
  g merge -q --no-ff --no-edit "$@"
}

new_repo() { mkdir -p "$OUT/$1"; cd "$OUT/$1"; g init -q --object-format="$FORMAT"; }

# 1. linear: 50 commits numa branch só.
( new_repo linear
  for i in $(seq 1 50); do c "commit $i"; done
  g tag v1.0 HEAD~25 )

# 2. merges: branches que se cruzam (feature mesclada em main e main mesclada de volta).
( new_repo merges
  c "base"
  g checkout -q -b feature-a; c "a1" a.txt; c "a2" a.txt
  g checkout -q main;        c "m1"
  g checkout -q -b feature-b; c "b1" b.txt
  g checkout -q main;        merge feature-a -m "merge feature-a"
  g checkout -q feature-b;   merge main -m "merge main em feature-b"; c "b2" b.txt
  g checkout -q feature-a;   c "a3" a.txt
  g checkout -q main;        merge feature-b -m "merge feature-b"; merge feature-a -m "merge feature-a de novo"
  c "m2" )

# 3. octopus: merge de três branches de uma vez.
( new_repo octopus
  c "base"
  for b in x y z; do g checkout -q -b "$b" main; c "$b" "$b.txt"; done
  g checkout -q main
  merge x y z -m "octopus x y z" >/dev/null )

# 4. detached: HEAD apontando para um commit sem branch.
( new_repo detached
  for i in 1 2 3 4; do c "commit $i"; done
  g checkout -q --detach HEAD~2 )

# 5. submodule: repositório com um submódulo apontando para outro fixture.
( new_repo submodule
  c "base"
  g submodule --quiet add ../linear libs/linear
  TICK=$((TICK + 60)); export GIT_AUTHOR_DATE="$TICK +0000" GIT_COMMITTER_DATE="$TICK +0000"
  g commit -q -m "adiciona submódulo" )

# 6. conflict: merge interrompido com conflito, para os testes de estado interrompido.
( new_repo conflict
  c "linha original" shared.txt
  g checkout -q -b theirs; printf 'versão deles\n' > shared.txt; g commit -q -am "deles"
  g checkout -q main;      printf 'versão nossa\n' > shared.txt; g commit -q -am "nossa"
  TICK=$((TICK + 60)); export GIT_AUTHOR_DATE="$TICK +0000" GIT_COMMITTER_DATE="$TICK +0000"
  g merge -q theirs >/dev/null 2>&1 || true
  test -f .git/MERGE_HEAD )

echo "fixtures ($FORMAT) geradas em $OUT:"
ls "$OUT"
