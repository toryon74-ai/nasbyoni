#!/bin/bash
# Construit l'ISO dans un conteneur Docker (aucune installation sur votre machine).
set -euo pipefail
cd "$(dirname "$0")/.."
docker build -t nasbyoni-builder -f build/Dockerfile build
# --privileged : live-build doit monter /proc, /dev… dans l'image en construction
docker run --rm --privileged \
  -e NASBYONI_VERSION="${NASBYONI_VERSION:-}" \
  -e NASBYONI_UPDATE_BASE_URL="${NASBYONI_UPDATE_BASE_URL:-}" \
  -e NASBYONI_WORK=/work \
  -v "$PWD":/src \
  -v nasbyoni-work:/work \
  -v nasbyoni-cargo:/opt/cargo/registry \
  nasbyoni-builder
echo "ISO disponible dans ./dist"
