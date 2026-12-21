#!/bin/bash
# =============================================================================
#  Construit l'ISO de nasbyoni (Debian 13 « trixie », amd64).
#
#  À lancer en root sur Debian 13 / Ubuntu 24.04+, ou via Docker :
#     ./build/build-with-docker.sh        (Linux / macOS / WSL)
#     .\build\build-with-docker.ps1       (Windows + Docker Desktop)
#
#  Résultat dans dist/ :
#     nasbyoni-<version>-amd64.iso            → à graver sur une clé USB (Rufus, balenaEtcher…)
#     nasbyoni-<version>-rootfs.squashfs      → image de mise à jour A/B
#     latest.json                             → manifeste pour le serveur de mises à jour
# =============================================================================
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
VERSION=${NASBYONI_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/backend/Cargo.toml" | head -n1)}
UPDATE_BASE_URL=${NASBYONI_UPDATE_BASE_URL:-https://updates.nasbyoni.local/stable}
# dépôt GitHub qui publie les mises à jour (ex. moncompte/nasbyoni) — renseigné automatiquement par GitHub Actions
GITHUB_REPO=${NASBYONI_GITHUB_REPO:-${GITHUB_REPOSITORY:-toryon74-ai/nasbyoni}}
MIRROR=${NASBYONI_MIRROR:-http://deb.debian.org/debian/}
WORK=${NASBYONI_WORK:-$ROOT/build/work}
DIST=$ROOT/dist

say() { printf '\n\033[1;35m==> %s\033[0m\n' "$*"; }

[ "$(id -u)" = 0 ] || [ "${NASBYONI_APP_ONLY:-0}" = 1 ] || { echo "Lancez ce script en root (sudo)."; exit 1; }

say "nasbyoni $VERSION — vérification des outils"
need=(lb debootstrap mksquashfs xorriso)
missing=()
for b in "${need[@]}"; do command -v "$b" >/dev/null || missing+=("$b"); done
if [ ${#missing[@]} -gt 0 ] && [ "${NASBYONI_APP_ONLY:-0}" != 1 ]; then
  say "installation des outils de construction"
  apt-get update
  DEBIAN_FRONTEND=noninteractive apt-get install -y live-build debootstrap squashfs-tools xorriso \
    grub-pc-bin grub-efi-amd64-bin mtools dosfstools curl ca-certificates
fi
command -v cargo >/dev/null || { echo "Rust (cargo) est requis : https://rustup.rs"; exit 1; }
command -v npm >/dev/null || { echo "Node.js (npm) est requis"; exit 1; }

# ------------------------------------------------------------------ 1. backend
say "compilation du backend Rust"
(cd "$ROOT/backend" && cargo build --release --locked 2>/dev/null || cargo build --release)

# ------------------------------------------------------------------ 2. interface web
say "compilation de l'interface web (Vue 3)"
(cd "$ROOT/frontend" && { [ -f package-lock.json ] && npm ci || npm install; } && npm run build)

# ------------------------------------------------------------------ 3. configuration live-build
say "préparation de live-build dans $WORK"
if [ -d "$WORK" ] && command -v lb >/dev/null; then (cd "$WORK" && lb clean --purge >/dev/null 2>&1 || true); fi
# vide le dossier sans le supprimer (il peut être un point de montage, ex. volume Docker)
mkdir -p "$WORK"; find "$WORK" -mindepth 1 -maxdepth 1 -exec rm -rf {} +; cd "$WORK"

if [ "${NASBYONI_APP_ONLY:-0}" != 1 ]; then
lb config \
  --mode debian \
  --distribution trixie \
  --architectures amd64 \
  --archive-areas "main contrib non-free non-free-firmware" \
  --mirror-bootstrap "$MIRROR" \
  --mirror-chroot "$MIRROR" \
  --mirror-binary "$MIRROR" \
  --security true \
  --updates true \
  --binary-images iso-hybrid \
  --bootloaders "grub-pc,grub-efi" \
  --debian-installer none \
  --apt-recommends false \
  --apt-indices false \
  --firmware-binary true \
  --firmware-chroot true \
  --linux-packages linux-image \
  --memtest none \
  --iso-application "nasbyoni" \
  --iso-publisher "nasbyoni" \
  --iso-volume "NASBYONI" \
  --bootappend-live "boot=live components quiet nasbyoni.installer=1 locales=fr_FR.UTF-8 keyboard-layouts=fr" \
  --chroot-squashfs-compression-type zstd

# vérifie chaque paquet dans Debian 13 : un nom absent ferait échouer toute la construction
mkdir -p config/package-lists
for L in "$ROOT/build/live/package-lists/"*.list.chroot; do
  DEST="config/package-lists/$(basename "$L")"
  if command -v apt-cache >/dev/null && grep -q trixie /etc/os-release 2>/dev/null; then
    if [ ! -f /etc/apt/sources.list.d/nasbyoni-check.list ]; then
      echo "deb $MIRROR trixie main contrib non-free non-free-firmware" > /etc/apt/sources.list.d/nasbyoni-check.list
      echo "deb $MIRROR trixie-updates main contrib non-free non-free-firmware" >> /etc/apt/sources.list.d/nasbyoni-check.list
      apt-get update -qq >/dev/null 2>&1 || true
    fi
    : > "$DEST"
    while read -r P; do
      P="${P%%#*}"; P="$(echo "$P" | xargs)"; [ -n "$P" ] || continue
      C=$(apt-cache policy "$P" 2>/dev/null | awk '/Candidate:/{print $2}')
      if [ -n "$C" ] && [ "$C" != "(none)" ]; then echo "$P" >> "$DEST"; else echo "  ⚠ paquet absent de Debian 13, ignoré : $P"; fi
    done < "$L"
  else
    cp "$L" "$DEST"
  fi
done
mkdir -p config/hooks/live
cp "$ROOT/build/live/hooks/"*.hook.chroot config/hooks/live/
chmod +x config/hooks/live/*
mkdir -p config/hooks/normal
cp "$ROOT/build/live/hooks/"*.hook.binary config/hooks/normal/
chmod +x config/hooks/normal/*.hook.binary
mkdir -p config/bootloaders
cp -r "$ROOT/build/live/bootloaders/grub-pc" config/bootloaders/
fi

# fichiers du système
INC=config/includes.chroot
mkdir -p "$INC"
cp -a "$ROOT/rootfs/." "$INC/"
install -Dm0755 "$ROOT/backend/target/release/nasbyoni-api" "$INC/usr/lib/nasbyoni/nasbyoni-api"
install -Dm0755 "$ROOT/installer/nasbyoni-installer" "$INC/usr/lib/nasbyoni/nasbyoni-installer"
mkdir -p "$INC/usr/lib/nasbyoni/www" "$INC/usr/share/nasbyoni/appstore"
cp -a "$ROOT/frontend/dist/." "$INC/usr/lib/nasbyoni/www/"
cp -a "$ROOT/appstore/." "$INC/usr/share/nasbyoni/appstore/"
cat > "$INC/etc/nasbyoni-release" <<EOF
NAME="nasbyoni"
VERSION="$VERSION"
BASE="Debian 13 (trixie)"
BUILD_DATE="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
UPDATE_URL="$UPDATE_BASE_URL/latest.json"
GITHUB_REPO="$GITHUB_REPO"
EOF
mkdir -p "$INC/etc/systemd/system/nasbyoni-api.service.d"
cat > "$INC/etc/systemd/system/nasbyoni-api.service.d/update-url.conf" <<EOF
[Service]
Environment=NASBYONI_UPDATE_URL=$UPDATE_BASE_URL/latest.json
EOF
find "$INC/usr/lib/nasbyoni" -maxdepth 1 -type f -name 'nasbyoni-*' -exec chmod 0755 {} +

# ------------------------------------------------------------------ 3b. paquet de mise à jour rapide (sans l'ISO)
mkdir -p "$DIST"
OUT_APP="$DIST/nasbyoni-$VERSION-app.tar.gz"
tar --owner=0 --group=0 -czf "$OUT_APP" -C "$INC" usr/lib/nasbyoni usr/share/nasbyoni etc/nasbyoni-release etc/systemd/system
if [ "${NASBYONI_APP_ONLY:-0}" = 1 ]; then
  (cd "$DIST" && sha256sum "$(basename "$OUT_APP")" > SHA256SUMS)
  say "paquet de mise à jour rapide prêt : $OUT_APP"; exit 0
fi

# ------------------------------------------------------------------ 4. construction
say "construction de l'image (20 à 60 minutes selon la connexion)"
lb build 2>&1 | tee "$WORK/build.log"

ISO=$(ls -1 "$WORK"/*.iso 2>/dev/null | head -n1)
[ -n "$ISO" ] || { echo "échec : aucune ISO produite (voir $WORK/build.log)"; exit 1; }
# l'ISO doit contenir ce que le menu GRUB charge, sinon elle ne démarre pas
for f in /live/vmlinuz /live/initrd.img /live/filesystem.squashfs /boot/grub/grub.cfg; do
  xorriso -indev "$ISO" -find "$f" 2>/dev/null | grep -q "$f" || { echo "échec : $f absent de l'ISO"; xorriso -indev "$ISO" -find /live 2>/dev/null; exit 1; }
done
xorriso -osirrox on -indev "$ISO" -extract /boot/grub/grub.cfg "$WORK/grub-check.cfg" 2>/dev/null
grep -q "nasbyoni.installer=1" "$WORK/grub-check.cfg" || { echo "échec : le menu GRUB nasbyoni n'est pas dans l'ISO"; cat "$WORK/grub-check.cfg"; exit 1; }
# programmes indispensables dans le système
unsquashfs -l "$WORK/binary/live/filesystem.squashfs" > "$WORK/sq-list.txt"
for b in usr/bin/docker usr/libexec/docker/cli-plugins/docker-compose usr/bin/virsh usr/sbin/sshd usr/bin/whiptail usr/sbin/smbd usr/bin/rclone; do
  grep -q "squashfs-root/$b\$" "$WORK/sq-list.txt" || { echo "échec : /$b absent du système"; exit 1; }
done
say "ISO vérifiée : noyau, initrd, système, menu et programmes présents"

OUT_ISO="$DIST/nasbyoni-$VERSION-amd64.iso"
OUT_SQ="$DIST/nasbyoni-$VERSION-rootfs.squashfs"
mv "$ISO" "$OUT_ISO"
cp "$WORK/binary/live/filesystem.squashfs" "$OUT_SQ"
(cd "$DIST" && sha256sum "$(basename "$OUT_ISO")" "$(basename "$OUT_SQ")" "$(basename "$OUT_APP")" > SHA256SUMS)
SQ_SUM=$(sha256sum "$OUT_SQ" | cut -d' ' -f1)
cat > "$DIST/latest.json" <<EOF
{
  "version": "$VERSION",
  "url": "$UPDATE_BASE_URL/$(basename "$OUT_SQ")",
  "sha256": "$SQ_SUM",
  "notes": "nasbyoni $VERSION"
}
EOF

say "terminé !"
ls -lh "$DIST"
echo
echo "Gravez $(basename "$OUT_ISO") sur une clé USB (Rufus en mode « DD » ou balenaEtcher), démarrez le NAS dessus,"
echo "choisissez « Installer nasbyoni », le disque, puis confirmez. Tout le reste se fait dans le navigateur."
