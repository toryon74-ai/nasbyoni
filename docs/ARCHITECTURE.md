# Architecture de nasbyoni

## Vue d'ensemble

```
 Navigateur ──HTTP/WebSocket──► nasbyoni-api (Rust, port 80)
                                   │  sert aussi l'interface Vue 3 (/usr/lib/nasbyoni/www)
                                   ├─ SQLite  /DATA/.nasbyoni/nasbyoni.db
                                   ├─ mdadm, sgdisk, mkfs, mergerfs, smartctl   → Stockage
                                   ├─ rclone (+ nasbyoni-cloud@.service)       → Cloud
                                   ├─ docker / docker compose                   → Apps & Docker
                                   ├─ virsh / qemu-img (libvirt, KVM)           → VM
                                   ├─ samba, nfs, vsftpd, sshd, rclone serve    → Partages
                                   ├─ nmcli (NetworkManager)                    → Réseau
                                   └─ PTY bash / proxy VNC                      → Terminal & console VM
```

## Démarrage depuis la clé USB

- GRUB de la clé : **Installer nasbyoni** / Redémarrer / Éteindre.
- Le noyau reçoit `nasbyoni.installer=1` : seul `nasbyoni-installer.service` démarre sur tty1
  (Docker, libvirt, Samba… ont `ConditionKernelCommandLine=!nasbyoni.installer=1`).
- L'installeur (whiptail) : Installer / Redémarrer → choix du disque (la clé est exclue,
  32 Go minimum) → « tout supprimer ? » Oui = installation, Non = redémarrage.

## Disque système

| # | Taille | Type | Étiquette | Rôle |
|---|---|---|---|---|
| 1 | 1 Mio | BIOS boot | — | GRUB en mode BIOS |
| 2 | 512 Mio | EFI (FAT32) | NBYONI-EFI | GRUB UEFI + `grub/grub.cfg` + `grub/grubenv` |
| 3 | 10 Gio | ext4 | NBYONI-A | Système A |
| 4 | 10 Gio | ext4 | NBYONI-B | Système B (mises à jour) |
| 5 | reste | ext4 | NBYONI-DATA | `/DATA` : apps, VM, ISO, fichiers, état |

`/DATA` reprend la convention de ZimaOS : `AppData/`, `Media/`, `Documents/`, `Downloads/`,
`ISOs/`, `VMs/`, `Backups/`, `.nasbyoni/` (base, rclone.conf), `.system/` (Docker, persistance).

Les volumes de données (RAID, fusion, disques simples) sont montés dans `/mnt/pools/<nom>`,
les clouds dans `/mnt/cloud/<nom>`.

## Mises à jour A/B

1. L'interface lit `latest.json` (`version`, `url`, `sha256`).
2. `nasbyoni-update apply` télécharge `rootfs.squashfs`, vérifie le SHA-256, reformate la
   partition **inactive**, y extrait le système, recopie comptes / nom / fstab / clés SSH…
3. `grub-editenv … next_entry=B` : **un seul** démarrage sur le nouveau système.
4. 60 s après un démarrage réussi (API en ligne), `nasbyoni-boot-ok.service` enregistre le
   nouveau système par défaut. S'il plante (`panic=10`) ou ne démarre pas, le redémarrage
   suivant revient automatiquement sur l'ancien.
5. « Revenir à la version précédente » = `saved_entry` vers l'autre système.

Ce qui doit survivre au changement de système est sur `/DATA/.system/persist`, monté en
`bind` par `nasbyoni-persist.service` : `/etc/libvirt`, `/var/lib/libvirt`, `/var/lib/samba`,
`/etc/NetworkManager/system-connections`. Docker utilise directement `/DATA/.system/docker`.
Les fichiers de configuration (smb.conf, exports, fstab des volumes, Avahi) sont régénérés
par l'API depuis la base à chaque démarrage.

## Stockage

- **RAID** : une partition par disque (type FD00), `mdadm --create /dev/md/<nom>`
  (métadonnées 1.2, bitmap interne), puis ext4/Btrfs/XFS. `mdadm.conf` + initramfs mis à jour.
- **Fusion** : chaque disque formaté et monté dans `/mnt/pools/.disks/<nom>-N`, réunis par mergerfs.
- **Montage** : bloc `# nasbyoni-pools-begin/end` dans `/etc/fstab` (`nofail`).
- **Migrations** (`storage.rs`, fonction `plan`) :

| Depuis | Vers | Disques à ajouter | Étapes |
|---|---|---|---|
| RAID 1 (2 disques) | RAID 5 | 0+ | `--grow --level=5`, puis agrandissement |
| RAID 1 (2 disques) | RAID 6 | 2+ | 1→5, agrandir à 3, 5→6 |
| RAID 0 | RAID 5 | 1+ | `--grow --level=5` + ajout de la parité |
| RAID 0 | RAID 6 | 2+ | 0→5, 5→6 |
| RAID 5 | RAID 6 | 1+ | ajout + `--grow --level=6 --raid-devices=n+1` |
| RAID 6 | RAID 5 | 0 | `--grow --level=5 --raid-devices=n-1` (un disque libéré) |
| RAID x | RAID x | 1+ | ajout + `--grow --raid-devices` (RAID 10 : par paires) |

  Chaque étape attend la fin du remodelage (`/sys/block/mdX/md/sync_action`), la progression
  est affichée dans les tâches, puis le système de fichiers est agrandi.

- **LVM au-dessus du RAID** : les volumes RAID et « disque simple » sont créés en
  `md → PV → VG nb_<nom> → LV data → ext4/XFS/Btrfs`. Ça ne coûte rien en performance et
  permet le **cache SSD** : un SSD (ou un RAID 1 de 2 SSD, `/dev/md/<nom>-cache`) est ajouté au VG,
  un LV `cache` y est créé puis attaché par `lvconvert --type cache --cachevol cache
  --cachemode writethrough|writeback`. Avant une migration RAID, le cache est détaché
  (`lvconvert --splitcache`), puis `pvresize` + `lvextend` + agrandissement du FS, puis rattaché.
- **Cache RAM** : `vm.dirty_ratio / dirty_background_ratio / dirty_expire_centisecs` selon le
  profil, `blockdev --setra` (lecture anticipée) et `md/stripe_cache_size` des RAID 5/6.
- **Quotas** : ext4 créé avec `-O quota,project`, monté `usrquota,prjquota` (XFS : `uquota,pquota`).
  Un partage = un projet (identifiant stable dérivé de son nom, `chattr -p` + `+P` hérité).
  `setquota` / `xfs_quota` ; lecture par `repquota` / `xfs_quota report`.
- **Veille** (`power.rs`) : `hdparm -S` par disque (clé = numéro de série), boucle de 5 min pour la
  veille forcée (disque sans E/S depuis 5 min → `hdparm -y`), extinction programmée avec
  `rtcwake -m no -t <réveil>` puis `poweroff` (repoussée si une tâche tourne). La santé des disques
  est lue avec `smartctl -n standby` : afficher l'interface ne réveille pas un disque endormi.
- **Tests de vitesse** : disque brut en **lecture seule** (`dd iflag=direct`, 1 Gio) ; volume en
  écriture puis lecture d'un fichier temporaire de 1 Gio (`oflag=direct`, cache vidé entre les deux).

## Machines virtuelles

La configuration complète de chaque VM (`vm_xml.rs`, `VmConfig`) est stockée en JSON et
traduite en XML libvirt. Modes réseau VirtualBox → libvirt :

| VirtualBox | nasbyoni / libvirt |
|---|---|
| NAT | réseau libvirt `default` (`<forward mode='nat'/>`, DHCP) |
| Accès par pont | `<interface type='bridge'>` sur `br0` (créé au premier démarrage) ou un autre pont créé dans Réseau |
| Réseau privé hôte | réseau libvirt sans `forward`, avec IP hôte + DHCP |
| Réseau interne | réseau libvirt sans IP (VM ↔ VM uniquement) |

Changement d'IP : `virsh net-update … ip-dhcp-host` (NAT / privé hôte) ou commande
exécutée dans l'invité via `qemu-agent-command guest-exec`.

La console web passe par `/api/vms/<nom>/vnc` (WebSocket ⇄ VNC local 127.0.0.1:59xx).

**Redémarrage automatique** : `on_crash` (restart par défaut), chien de garde `i6300esb`
(action reset), « toujours allumée » (le NAS relance la VM si elle s'arrête sans action de
l'utilisateur, 5 essais max), démarrage avec **ordre et délai** géré par le NAS (sinon
`virsh autostart`). **Agrandissement de disque** : `virsh blockresize` à chaud, sinon `qemu-img resize`.

**Modèles en 1 clic** (`vm_templates.rs`) :

| Modèle | Méthode |
|---|---|
| Debian 13 / Ubuntu 24.04 | image cloud officielle (empreinte SHA512/SHA256 vérifiée, gardée dans `/DATA/VMs/.images`), disque copié et agrandi, ISO NoCloud `cidata` (xorriso) : utilisateur, mot de passe haché `openssl passwd -6`, clavier, fuseau, `qemu-guest-agent`. ISO éjectée et supprimée dès que l'agent répond. |
| Windows 11 | ISO de l'utilisateur + `virtio-win.iso` + ISO `autounattend.xml` : partitionnement UEFI, image choisie par nom d'édition, compte local, OOBE masqué, `BypassNRO`, agent et pilotes VirtIO à la 1re ouverture de session, Bureau à distance. Disque SATA + carte e1000e (aucun pilote nécessaire pendant l'installation). « Appuyez sur une touche » validé par `virsh send-key`. Fichier de réponses supprimé à la fin. |
| Debian / Ubuntu depuis une ISO | ISO recopiée par `xorriso` avec une entrée GRUB en tête (`timeout=1`) : Debian `preseed/file=/cdrom/nasbyoni.seed`, Ubuntu Server `autoinstall ds=nocloud;s=/cdrom/nocloud/`. |
| Linux Mint | dernière version trouvée sur le miroir officiel (empreinte `sha256sum.txt` vérifiée) ou votre ISO ; ubiquity `automatic-ubiquity` + preseed. |
| Windows 10 | comme Windows 11, sans TPM ni Secure Boot ; clés génériques de Windows 10. |
| Autre système | ISO → la VM démarre dessus (installation dans la console) ; image disque → convertie en qcow2 et démarrée. |

Sources possibles pour chaque modèle : **téléchargement officiel**, **ISO / image du NAS** ou **URL** (le fichier est gardé,
décompressé si besoin : .xz .gz .bz2 .zst .zip). Le disque de la VM est en premier dans l'ordre de démarrage : vide, l'UEFI
passe sur le DVD ; une fois installé, la VM démarre sur le disque (pas de réinstallation en boucle).

## Images disque (`images.rs`)

Montage dans `/mnt/images/<nom>` (lecture seule par défaut, refusé en écriture si une VM allumée utilise le fichier) :
ISO en boucle, `.img/.raw` par `losetup -P`, `qcow2/vmdk/vdi/vhd(x)` par `qemu-nbd`, une partition par sous-dossier.
Création : copie d'un disque (`qemu-img convert` vers raw/qcow2/vmdk/vdi/vhd(x)), ISO d'un dossier (`xorriso`), image vide.
Conversion entre formats. Écriture d'une image sur un disque / une clé USB (refusée sur les disques du NAS, confirmation par le nom du disque).

## Réseau multi-cartes

Au premier démarrage, `br0` est créé sur la carte branchée ; chaque autre carte filaire reçoit sa
propre connexion DHCP (`lan-<carte>`, métrique 200). Dans l'interface : IP par connexion, agrégats
(`bond`, modes balance-alb / 802.3ad / active-backup / balance-rr), ponts pour VM, VLAN, MTU 9000.
Les commandes `nmcli` sont lancées après la réponse HTTP pour ne pas couper la page.

## Fichiers : aperçus et dossiers distants

- `GET /files/download?inline=true` : type MIME sûr uniquement (images, vidéo, audio, PDF) ;
  HTML / SVG / XML / scripts servis en `text/plain` avec `nosniff` et `CSP: sandbox`.
  Prise en charge de `Range` (avance rapide dans les vidéos).
- `GET /files/thumb` : miniature JPEG 320 px (ffmpeg pour images et vidéos, pdftoppm pour les PDF),
  en cache dans `.nasbyoni/thumbs` (clé = chemin + date de modification).
- **Dossiers distants** (`remote.rs`) : `mount -t cifs //hôte/partage /mnt/remote/<nom>
  -o credentials=<fichier 0600>` ou `mount -t nfs hôte:/export`, `nofail,_netdev`, montés en
  arrière-plan au démarrage. Découverte : `avahi-browse _smb._tcp / _nfs._tcp`, `smbclient -L`
  (identifiants par fichier, jamais en ligne de commande), `showmount -e`.

## Sauvegarde complète du NAS (`nasbackup.rs`)

```
<cloud>:<dossier>/config/nasbyoni-config-AAAA-MM-JJ_HHMM.tar.gz   (N dernières gardées)
<cloud>:<dossier>/data/DATA/Documents/…                            (rclone sync incrémental)
<cloud>:<dossier>/versions/<date>/…                                (fichiers remplacés ou supprimés, N jours)
```

L'archive contient la base (`VACUUM INTO`, copie cohérente à chaud), `.nasbyoni` (apps,
rclone.conf, dossiers distants), `/etc/nasbyoni`, la base des comptes Samba. Chiffrement :
remote `:crypt,remote=…,password=<obscurci>:` créé à la volée (phrase secrète dans un fichier
0600, transmise à `rclone obscure` par l'entrée standard). Restauration de configuration :
la base est déposée en `nasbyoni.db.restore` puis échangée au redémarrage du service, avant
l'ouverture de la base (l'ancienne est gardée en `nasbyoni.db.before-restore`).

## Passerelle des applications (port 8090)

```
Navigateur ──► :8090/app/<id>/chemin ──► conteneur <id>
                 │  1. cookie nb_token (HttpOnly, posé à la connexion) → sinon 401
                 │  2. cible : port publié 127.0.0.1:<port>  ou  IP interne Docker:<port exposé>
                 │  3. retire X-Frame-Options / frame-ancestors, réécrit Location et Set-Cookie,
                 │     Origin/Referer réécrits vers l'app (protections CSRF), WebSocket relayé
                 └─ chemins absolus de l'app (/static/…) : routés via Referer /app/<id>/ ou cookie nb_app
```

- Origine différente de l'interface (port 80) : le `localStorage` de nasbyoni (jeton) est inaccessible aux apps.
- L'API (port 80) n'accepte **pas** le cookie : seulement l'en-tête `Authorization` ou `?token=`
  (WebSocket / téléchargements). Une app malveillante ne peut donc pas piloter le NAS.

## Pare-feu (firewall.rs, nftables `table inet nasbyoni`)

- `input` (politique *drop*) : `lo`, connexions établies, interfaces internes (`docker0`, `br-*`, `virbr*`), ICMP, DHCP client,
  puis — si « réseau local uniquement » — refus de toute source hors 10/8, 172.16/12, 192.168/16, 100.64/10 (Tailscale), fc00::/7, fe80::/10,
  puis les ports des services activés + les exceptions.
- `forward` → `to_apps` : toute **nouvelle** connexion vers un conteneur venant de l'extérieur est jetée,
  sauf si le port d'origine (avant le DNAT de Docker, `ct original proto-dst`) fait partie des exceptions.
- Chargé au démarrage par `nasbyoni-firewall.service` (avant Docker et le réseau), régénéré par l'API à chaque changement
  de partage, de service ou d'app ; vérifié avec `nft -c` avant application. `nasbyoni-api --print-firewall` affiche les règles.

## Mises à jour GitHub

| Fichier de la release | Contenu | Installation |
|---|---|---|
| `nasbyoni-<v>-app.tar.gz` | `/usr/lib/nasbyoni` (API, interface, scripts), boutique, unités systemd | `nasbyoni-update apply-app` : vérification SHA-256, sauvegarde, copie, redémarrage du service |
| `nasbyoni-<v>-rootfs.squashfs` | système complet | `nasbyoni-update apply` : partition A/B (voir plus haut) |
| `SHA256SUMS` | sommes de contrôle | utilisée si GitHub ne fournit pas le champ `digest` |

Le NAS lit `GET /repos/<dépôt>/releases/latest` (ou la liste, pour les pré-versions), toutes les 6 h et
à la demande. L'URL de téléchargement est toujours relue côté serveur (jamais fournie par le navigateur).

## Boutique

Un catalogue = un dossier `Apps/<app>/docker-compose.yml` avec un bloc `x-casaos`
(titre, icône, description, catégorie, `port_map`, `scheme`, `index`). Les variables
`$AppID`, `$PUID`, `$PGID`, `$TZ` sont fournies dans `.env`. Les apps installées vivent dans
`/DATA/.nasbyoni/apps/<id>/` et leurs données dans `/DATA/AppData/<id>/`.

## API (préfixe `/api`)

| Domaine | Routes principales |
|---|---|
| Auth | `GET /setup/status`, `POST /setup`, `POST /auth/login`, `POST /auth/logout`, `POST /auth/cookie`, `GET /auth/me`, `POST /auth/password`, `PUT /auth/prefs`, `POST /auth/2fa/{setup,enable,disable}`, `GET/POST /users`, `PUT/DELETE /users/:id` |
| Système | `GET /system/{info,stats,hardware,timezones,logs,services,settings}`, `POST /system/power`, `PUT /system/{hostname,timezone,settings}` |
| Mises à jour | `GET /system/update/{check,status}`, `GET/PUT /system/update/config`, `POST /system/update/{apply,rollback}` |
| Stockage | `GET /storage/disks`, `GET/POST /storage/disks/:n/smart`, `POST /storage/disks/:n/bench`, `POST /storage/{wipe,advisor}`, `GET/POST /storage/pools`, `GET/DELETE /storage/pools/:n`, `POST /storage/pools/:n/{plan,migrate,add,replace,maintenance,bench}`, `POST/DELETE /storage/pools/:n/cache`, `GET/PUT /storage/ramcache` |
| Veille | `GET/PUT /power`, `POST /power/disks/:n/sleep` |
| Quotas | `GET /quotas`, `PUT /quotas/{user,share}`, `POST /quotas/enable` |
| Dossiers distants | `GET/POST /remotes`, `POST /remotes/discover`, `POST/DELETE /remotes/:n` |
| Sauvegarde du NAS | `GET/PUT /nasbackup`, `POST /nasbackup/{run,restore}`, `GET /nasbackup/snapshots` |
| Cloud | `GET /cloud/providers`, `GET/POST /cloud`, `DELETE /cloud/:n`, `POST /cloud/:n/{continue,mount,unmount}`, `GET /cloud/:n/about` |
| Images | `GET /images`, `POST /images/{mount,unmount,create,convert,write}` |
| Fichiers | `GET /files/{roots,list,download,thumb,read}`, `POST /files/{upload,mkdir,rename,delete,copy,write}` |
| Docker | `/docker/containers[/:id[/action\|/logs]]`, `/docker/stats`, `/docker/images[/:id]`, `/docker/prune`, `/docker/volumes[/:id]`, `/docker/networks[/:id]`, `/apps`, `/apps/custom`, `/apps/:id/{action,compose}` |
| Boutique | `GET /store/apps[/:id]`, `POST /store/{install,refresh}`, `GET/POST /store/sources`, `DELETE /store/sources/:id` |
| VM | `GET/POST /vms`, `GET/PUT/DELETE /vms/:n`, `POST /vms/:n/{action,media,snapshots,clone,export,ip}`, `POST /vms/:n/disks/:i/resize`, `GET /vms/templates`, `POST /vms/templates/deploy`, `PUT /vms/:n/xml`, `/vms/:n/snapshots/:s[/revert]`, `/vms/host/{usb,pci,caps}`, `/vms/import`, `/vms/networks[/:n[/leases\|/reservations/:mac]]`, WS `/vms/:n/vnc` |
| ISO | `GET /isos`, `POST /isos/{upload,download}`, `GET /isos/suggestions`, `DELETE /isos/:n` |
| Partages | `GET /shares`, `PUT/DELETE /shares/:n` |
| Réseau | `GET /network`, `POST /network/connections`, `PUT/DELETE /network/connections/:uuid`, `POST /network/connections/:uuid/state`, `POST /network/ping` |
| Sauvegardes | `GET/POST /backups`, `PUT/DELETE /backups/:id`, `POST /backups/:id/run` |
| Divers | `GET /jobs`, WS `/terminal`, `GET /health` |

Toutes les routes (sauf setup/login) exigent un jeton (`Authorization: Bearer`, cookie
`nb_token` ou `?token=` pour les WebSockets/téléchargements). Les actions qui modifient le
système exigent le rôle administrateur.
