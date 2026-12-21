#!/usr/bin/env bash
# Сборка dist/ и публикация его содержимого в ветку gh-pages (GitHub Pages).
# Pages в настройках репозитория должны быть включены: Source = Deploy from a branch,
# Branch = gh-pages, папка = / (root).
set -euo pipefail
cd "$(dirname "$0")"

./build_web.sh

REMOTE_URL="$(git remote get-url origin 2>/dev/null || true)"
if [[ -z "$REMOTE_URL" ]]; then
  echo "Нет remote origin — сначала свяжите репозиторий с GitHub." >&2
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
cp -R dist/. "$TMP/"
cd "$TMP"

git init -q -b gh-pages
git add -A
git -c user.name="${GIT_AUTHOR_NAME:-boyarstvo}" \
    -c user.email="${GIT_AUTHOR_EMAIL:-boyarstvo@localhost}" \
    commit -q -m "deploy: $(date -u +%Y-%m-%dT%H:%M:%SZ)"

if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
  git -c credential.helper= -c credential.helper='!gh auth git-credential' \
      push -f "$REMOTE_URL" gh-pages
else
  git push -f "$REMOTE_URL" gh-pages
fi
echo "Опубликовано в ветку gh-pages."
