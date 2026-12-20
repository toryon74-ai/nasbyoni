# Construit l'ISO de nasbyoni depuis Windows avec Docker Desktop.
# Utilisation (PowerShell, dans le dossier du projet) :
#   powershell -ExecutionPolicy Bypass -File .\build\build-with-docker.ps1
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")

docker version | Out-Null
docker build -t nasbyoni-builder -f build/Dockerfile build

# Le dossier du projet est monté en lecture/écriture ; le travail de live-build se fait
# dans un volume Docker (le système de fichiers Windows ne gère pas les droits Linux).
docker run --rm --privileged `
  -e NASBYONI_WORK=/work `
  -v "${PWD}:/src" `
  -v nasbyoni-work:/work `
  -v nasbyoni-cargo:/opt/cargo/registry `
  nasbyoni-builder

Write-Host ""
Write-Host "ISO disponible dans .\dist — gravez-la avec Rufus (mode DD) ou balenaEtcher." -ForegroundColor Magenta
