# nasbyoni

**Votre propre système de NAS, basé sur Debian 13 « trixie », fortement inspiré de ZimaOS** — mais avec un nombre de disques illimité, des RAID que l'on peut faire évoluer, un vrai gestionnaire de machines virtuelles façon VirtualBox, et tout en gratuit.

- **À l'écran du NAS, il n'y a que l'installation** : *Installer* ou *Redémarrer* → choix du disque → « Voulez-vous vraiment tout supprimer ? » **Oui** (installation) / **Non** (redémarrage).
- **Tout le reste se fait dans le navigateur** : `http://nasbyoni.local` ou l'IP affichée sur l'écran du NAS.

---


## Télécharger

- **ISO d'installation** : [Releases](https://github.com/toryon74-ai/nasbyoni/releases) → `nasbyoni-x.y.z-amd64.iso`, à mettre sur une clé USB avec Rufus ou balenaEtcher.
- **Application Android** : [nasbyoni.apk](https://github.com/toryon74-ai/nasbyoni/releases/latest/download/nasbyoni.apk)
- **Publication automatique** : chaque modification envoyée sur `main` construit une nouvelle version (numéro suivant), avec l'ISO, la mise à jour complète, la mise à jour rapide et l'APK.
- **Mises à jour** : un NAS installé depuis cette ISO surveille ce dépôt tout seul (Paramètres › Mises à jour). Mise à jour rapide sans redémarrage, ou complète (A/B) avec un redémarrage et retour automatique en cas de problème.

## Fonctionnalités

| Domaine | Ce que vous pouvez faire |
|---|---|
| **Bureau web** | Bureau façon ZimaOS : fond d'écran, widgets (heure, CPU/RAM/température, stockage, débit réseau), icônes d'apps, fenêtres déplaçables/redimensionnables, barre des fenêtres, recherche, centre des tâches, thème clair/sombre, couleur d'accent, français / anglais. |
| **Stockage** | Disques illimités. Création de volumes **RAID 0 / 1 / 5 / 6 / 10** (mdadm), **fusion mergerfs** (disques de tailles différentes) ou **disques séparés**, en ext4 / Btrfs / XFS. **Conseiller RAID** qui calcule la place utile, la place perdue et la tolérance aux pannes selon *vos* disques et recommande le meilleur choix. |
| **Migration RAID sans perte** | RAID 1 → 5, RAID 5 → 6, RAID 6 → 5, RAID 0 → 5 / 6, RAID 1 → 6, agrandissement de n'importe quel RAID en ajoutant des disques, disque de secours, remplacement à chaud d'un disque, vérification (scrub), santé SMART avec tests. Le plan de migration est affiché étape par étape avant de lancer. |
| **Disques au quotidien** | Pour chaque disque : **vitesse de lecture / écriture en direct**, **température**, état de santé résumé (bon / à surveiller / secteurs instables / échec), **test rapide ou approfondi** avec progression et historique, test de vitesse (lecture du disque, écriture + lecture d'un volume, sans rien abîmer). Capacité **brute (avant RAID) et utile (après RAID)**, avant / après pour chaque migration. |
| **Cache SSD et RAM** | **SSD tampon devant un volume** (lvmcache) : lecture seule (sans risque) ou lecture + écriture, avec 1 SSD ou 2 SSD mis en miroir, statistiques de succès. **Cache RAM** réglable : profils prudent / équilibré / performance, lecture anticipée, cache de bandes RAID 5/6. |
| **Veille et planning** | **Mise en veille des disques durs** après X minutes (par disque ou pour tous), « endormir maintenant », **plage de veille forcée** (la nuit), **extinction / rallumage automatique du NAS** à heure fixe (réveil par l'horloge de la carte mère). Le NAS ne réveille pas un disque endormi pour lire sa température. |
| **Quotas** | Espace maximum **par utilisateur** (sur chaque volume) et **par dossier partagé**, avec barre d'occupation (ext4 / XFS). |
| **Cloud** | Google Drive, OneDrive, **iCloud Drive**, Dropbox, pCloud, Box, MEGA, Proton Drive, WebDAV, S3, SFTP, FTP, SMB… montés comme des disques (`/mnt/cloud`) via rclone, configuration guidée dans l'interface (y compris la 2FA iCloud). |
| **Boutique d'applications** | Compatible avec les catalogues **CasaOS / ZimaOS** *et* avec un catalogue nasbyoni (Tailscale, ZeroTier, WireGuard, Jellyfin, Plex, Nextcloud, Home Assistant, Vaultwarden, AdGuard Home, Syncthing, qBittorrent, Uptime Kuma, Portainer…). Plusieurs sources, modification du docker-compose avant installation. |
| **Docker** | Applications installées (démarrer, arrêter, mettre à jour, modifier le compose, désinstaller), conteneurs (journaux, stats, détails), images, volumes, réseaux (bridge / macvlan / ipvlan), installation personnalisée par formulaire ou docker-compose. |
| **Machines virtuelles** | KVM/QEMU via libvirt, pensé comme VirtualBox : modèles (Windows 11, Windows 10, Linux, serveur, pfSense/OPNsense), RAM, sockets/cœurs/threads, mode CPU, Q35/i440FX, **UEFI / BIOS, Secure Boot, TPM 2.0**, plusieurs disques (qcow2/raw, VirtIO/SCSI/SATA/IDE/USB, cache, TRIM, disque physique), plusieurs lecteurs CD, **4 modes réseau (NAT, pont, privé hôte, interne)**, MAC, modèle de carte, ordre de démarrage, carte graphique / son, **passthrough USB et PCI/GPU**, virtualisation imbriquée, hugepages, **instantanés**, **clonage** (complet ou lié), **import VirtualBox / VMware / Hyper-V** (.ova .vdi .vmdk .vhd .vhdx), export, XML libvirt en mode expert, **console dans le navigateur** (noVNC : Ctrl+Alt+Suppr, coller du texte, plein écran). |
| **IP des VM** | **Changer l'IP d'une VM depuis l'interface du NAS** : réservation DHCP sur les réseaux NAT/privés du NAS, ou IP fixe écrite directement dans la VM (Linux : NetworkManager / netplan / ifupdown ; Windows : PowerShell) grâce à l'agent invité QEMU. Création de réseaux virtuels avec DHCP et liste des IP réservées. |
| **ISO et images disque** | Envoi depuis le PC, téléchargement depuis une URL. **Monter une ISO ou une image** (.img, .qcow2, .vmdk, .vdi, .vhd(x)) pour parcourir / modifier ses fichiers dans Fichiers, **créer une image** (copie d'un disque ou d'une carte SD, ISO d'un dossier, image vide), **convertir** entre formats, **écrire une image sur une clé USB / un disque** (comme Etcher). |
| **Partages** | SMB (Windows/Mac, **Time Machine**), NFS, WebDAV, FTP, SFTP, accès invité, droits lecture / écriture par utilisateur, adresses de connexion prêtes à copier. |
| **Comptes** | Multi-utilisateurs, rôles *administrateur / utilisateur / lecture seule*, **double authentification TOTP** (QR code), mêmes identifiants pour l'interface et les partages. |
| **Sauvegardes** | Tâches planifiées (heure / jour / semaine) vers un autre disque, un autre volume, **un autre NAS** ou **un cloud** (copie ou miroir). |
| **Sauvegarde complète du NAS** | Vers Google Drive (ou tout autre cloud) : **toute la configuration** (comptes, partages, apps, VM, réglages, comptes SMB) + les dossiers choisis, en **incrémental**, avec **anciennes versions gardées N jours**, **chiffrement côté NAS** facultatif, limite de débit, planning, et **restauration** (dossiers à leur place ou ailleurs, configuration complète). |
| **Autres NAS (SMB / NFS)** | Comme sur ZimaOS : **connecter un dossier d'un autre NAS ou PC** (Synology, QNAP, Windows, Freebox…), recherche des machines du réseau et de leurs partages, lecture et écriture depuis Fichiers, reconnexion au démarrage, destination de sauvegarde. |
| **Réseau multi-cartes** | Toutes les cartes réseau sont gérées : chacune reçoit son IP (DHCP ou fixe), **agrégat de liens** (LACP, équilibrage adaptatif, secours…), **ponts dédiés aux VM**, **VLAN**, jumbo frames, débit en direct par carte, activer / désactiver / supprimer une connexion. |
| **Aperçu des fichiers** | **Images** (miniatures dans la grille, zoom, rotation), **vidéos** (lecture avec avance rapide), **audio**, **PDF**, **texte / .ini / .conf / .json / .yml / .log / code** (numéros de ligne, couleurs), **CSV en tableau**, navigation ← → entre les fichiers. Les fichiers HTML/SVG piégés sont affichés en texte brut : aucun script ne peut s'exécuter. |
| **VM en 1 clic** | **Debian 13**, **Ubuntu 24.04**, **Linux Mint**, **Windows 10** et **Windows 11** installés **sans aucune intervention** : vous choisissez un nom, un identifiant et un mot de passe, le NAS fait tout. Source au choix : **téléchargement officiel**, **votre ISO**, **votre image .img / .qcow2** ou **une adresse URL**. « Autre système » accepte n'importe quelle ISO ou image disque. **Redémarrage automatique** des VM (au démarrage du NAS avec ordre et délai, si l'invité plante, chien de garde, « toujours allumée »), **agrandissement des disques** à chaud. |
| **Docker comme Portainer** | Tableau de bord (espace utilisé, nettoyage), conteneurs (démarrer, arrêter, pause, kill, supprimer, **console dans le conteneur**, journaux en direct avec recherche, processus, inspect), **créer / modifier / dupliquer / mettre à jour** un conteneur (image et version, variables, dossiers, ports, périphériques comme /dev/dri, réseau, limites CPU / mémoire, GPU NVIDIA, mode privilégié, commande, labels), images, volumes, réseaux (connecter / déconnecter des conteneurs). Sur le bureau, les **3 petits points** de chaque app ouvrent ses réglages comme sur ZimaOS ; le docker-compose reste modifiable à la main. En cas d'échec, l'ancienne configuration est remise. |
| **Test de débit** | Moniteur › Réseau : **vers Internet** (depuis le NAS, serveurs Cloudflare : latence, gigue, réception et envoi en Mbit/s et Mo/s, historique) et **en local** entre votre appareil et le NAS, comme OpenSpeedTest. OpenSpeedTest existe aussi dans la boutique. |
| **Notifications** | E-mail (SMTP), Discord, ntfy et l'appli Android : disque qui lâche, SMART dégradé, disque bien plus chaud que les autres, mise à jour disponible, sauvegarde ratée. |
| **Appli Android** | Association du téléphone, sauvegarde automatique des photos/vidéos (Wi-Fi, en charge), « Partager › Envoyer sur le NAS ». |
| **Liens publics** | Désactivés par défaut ; mot de passe, expiration, nombre de téléchargements, coupure immédiate. |
| **Corbeille** | Ce qui est supprimé dans un partage (SMB ou web) reste récupérable 30 jours ; l'admin peut la vider. |
| **Analyseur d'espace** | Taille de chaque dossier, en carte et en barres, avec navigation. |
| **Assistant** | Au premier passage : compte utilisateur, volume conseillé, partages, alertes — « Passer » saute tout. |
| **Applis : versions** | Sauvegarde en un clic (avec données), une version à chaque modification gardée 30 jours, mise à jour automatique avec retour arrière. |
| **Bureau personnalisable** | Par compte : fond (y compris image envoyée), thème, couleur, widgets, taille des icônes, ordre et icônes masquées. |
| **Mes NAS** | Plusieurs NAS dans une interface : association par code, groupes, totaux, VM à distance, transfert de VM d'un NAS à l'autre. |
| **Application Android** | APK construit par GitHub Actions à chaque version : trouve le NAS tout seul sur le Wi-Fi, envoi de photos / fichiers, téléchargements, vidéos plein écran, bouton retour intelligent. QR code d'installation dans Paramètres › Application mobile. |
| **Apps sans port** | Chaque app ou conteneur Docker s'ouvre **dans une fenêtre du NAS** via la passerelle intégrée (`http://<nas>:8090/app/<nom>/`) : rien à ouvrir sur la box, pas de Nginx Proxy Manager, même pas besoin de publier un port Docker (la passerelle joint l'IP interne du conteneur). Sans session nasbyoni, la passerelle répond **401**. WebSockets, redirections et cookies sont gérés. |
| **Navigateur intégré** | Onglets, barre d'adresse, favoris, page d'accueil avec toutes les apps du NAS, recherche web. Pour les sites qui refusent l'affichage intégré (Google, banques…), **Firefox complet tournant sur le NAS** s'installe en un clic et s'affiche dans le navigateur, lui aussi protégé par la session. |
| **Matériel** | Moniteur détaillé : processeur (modèle, cœurs/threads, fréquences par cœur, caches, instructions, gouverneur, microcode), **toutes les températures** (CPU, carte mère, NVMe, disques SMART, GPU) avec seuils, ventilateurs, tensions, **consommation** (RAPL), mémoire et **barrettes** (type, vitesse, fabricant, référence, ECC), **cartes graphiques** (Intel / AMD / NVIDIA : charge, VRAM, température, fréquence, consommation), disques (santé, usure, heures, débit), réseau par interface, processus, carte mère et BIOS. |
| **Mises à jour GitHub** | Le NAS surveille les releases de **votre dépôt GitHub** (public ou privé avec jeton). *Mise à jour rapide* : API + interface en quelques secondes, sans redémarrage. *Mise à jour complète* : tout le système sur l'autre partition (A/B), retour automatique si ça plante. Jamais de réinstallation. |
| **Système** | Gestionnaire de fichiers web (envoi, téléchargement, copier/couper/coller, renommer, éditeur de texte), moniteur temps réel, terminal web root, réseau (IP fixe / DHCP, DNS, ping), nom du NAS, fuseau horaire, journaux, services, **mises à jour A/B avec retour arrière automatique**. |

---

## Sécurité : rien n'est joignable sans connexion

| Point d'entrée | Protection |
|---|---|
| Interface web (port 80) | page de connexion ; **toutes** les routes de l'API renvoient **401** sans session (vérifié automatiquement, voir `tests/`) |
| Apps Docker, navigateur Firefox, toute app web | uniquement via la passerelle (port 8090) → **401** sans session, **403** si l'app est réservée aux admins |
| Ports des conteneurs (`http://nas:8096`…), apps en mode « host », IP internes Docker | **fermés par le pare-feu** (nftables). Taper l'adresse directement ne mène nulle part |
| Console des VM | VNC écoute seulement en local, servi via l'API (admin) ; SPICE avec mot de passe et port fermé |
| SMB, NFS, WebDAV, FTP, SFTP, SSH | ouverts seulement s'ils sont activés, avec les mots de passe du NAS |
| Exceptions « accès direct » | uniquement celles que vous ouvrez (Réseau › Pare-feu) ou qu'une app non web demande (DNS, VPN…), toujours visibles et supprimables |

En plus : réseau local / Tailscale uniquement par défaut, verrouillage après 8 mots de passe faux (15 min),
double authentification, cookie de session `HttpOnly` utilisé seulement par la passerelle (l'API ne l'accepte pas → pas de CSRF),
jeton dans l'URL refusé sauf téléchargement / WebSocket, comptes non-admin limités à leurs dossiers partagés,
`/DATA/.nasbyoni` et `/DATA/.system` inaccessibles depuis le gestionnaire de fichiers, en-têtes anti-clickjacking.
En cas de blocage, l'écran du NAS propose de couper le pare-feu jusqu'au redémarrage.

Les tests sont dans `tests/` : `security_audit.py` (139 combinaisons route/méthode + passerelle + rôles + force brute),
`files_permissions_audit.py`, et `firewall_netns_test.py` (vrai test réseau dans des espaces de noms Linux).

## 1. Construire l'ISO

La construction demande Linux (live-build). Le plus simple sous **Windows** : **Docker Desktop**.

### Windows (Docker Desktop)
1. Installez [Docker Desktop](https://www.docker.com/products/docker-desktop/) et lancez-le.
2. Ouvrez PowerShell dans ce dossier, puis :
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\build\build-with-docker.ps1
   ```
3. Après 20 à 60 minutes, l'ISO est dans `dist\nasbyoni-1.0.0-amd64.iso`.

### Linux / WSL / macOS (avec Docker)
```bash
./build/build-with-docker.sh
```

### Directement sur une machine Debian 13 (sans Docker)
```bash
sudo apt install live-build debootstrap squashfs-tools xorriso grub-pc-bin grub-efi-amd64-bin mtools dosfstools nodejs npm
curl https://sh.rustup.rs -sSf | sh     # Rust
sudo ./build/build-iso.sh
```

Variables utiles : `NASBYONI_VERSION`, `NASBYONI_UPDATE_BASE_URL` (où vous publierez les mises à jour), `NASBYONI_MIRROR` (miroir Debian).

Le dossier `dist/` contient aussi `nasbyoni-<version>-rootfs.squashfs` et `latest.json` : déposez-les sur un serveur web (HTTPS) à l'adresse `NASBYONI_UPDATE_BASE_URL` pour proposer les mises à jour depuis l'interface.

## 2. Installer sur le NAS

1. Gravez l'ISO sur une clé USB avec **Rufus** (choisissez le mode **DD** si demandé) ou **balenaEtcher**.
2. Dans le BIOS du NAS : activez la virtualisation (**VT-x/AMD-V**, et **VT-d/AMD-Vi** pour le passthrough) et **désactivez Secure Boot** (le Secure Boot des *VM* reste disponible).
3. Démarrez sur la clé → **Installer nasbyoni** (ou Redémarrer).
4. Choisissez le disque système (un petit SSD dédié est idéal, 32 Go minimum).
5. « Voulez-vous vraiment TOUT supprimer ? » → **Oui** installe, **Non** redémarre.
6. Retirez la clé. L'écran du NAS affiche ensuite l'adresse à ouvrir : `http://<ip>` ou `http://nasbyoni.local`.
7. Un assistant vous fait choisir la langue, créer le compte administrateur et nommer le NAS.

Les autres disques se configurent ensuite dans **Stockage**.

### Écran du NAS après installation
L'écran affiche l'adresse web et un menu de secours : `[1]` réseau en DHCP, `[2]` nouveau mot de passe admin (désactive aussi la 2FA), `[3]` console, `[4]` redémarrer, `[5]` éteindre.

## 3. Publier des mises à jour depuis GitHub (sans réinstaller)

1. Créez un dépôt GitHub (public ou privé) et poussez-y ce dossier.
2. Construisez l'ISO une première fois **avec le nom du dépôt**, pour que vos NAS le connaissent déjà :
   ```bash
   NASBYONI_GITHUB_REPO=moncompte/nasbyoni ./build/build-with-docker.sh
   ```
   (ou créez la première release via GitHub Actions ci-dessous et téléchargez l'ISO depuis la release).
3. Pour chaque nouvelle version, modifiez le code puis :
   ```bash
   git commit -am "ma nouvelle version" && git tag v1.0.1 && git push && git push --tags
   ```
   Le workflow **« Publier une version »** (`.github/workflows/release.yml`) construit l'ISO, l'image système et le paquet rapide, puis publie la release.
   Pour une petite modif d'interface : *Actions › Publier une version › Run workflow*, version `1.0.2`, case **rapide** cochée (≈ 5 min).
4. Sur le NAS : *Paramètres › Mises à jour* (ou le badge vert en haut de l'écran). Choisissez **Mise à jour rapide** ou **Mise à jour complète**.
   Dépôt privé : collez un jeton GitHub *fine-grained* avec l'accès en lecture au contenu.

> Les releases GitHub limitent chaque fichier à 2 Go : l'ISO et l'image système de nasbyoni restent en dessous.

## 4. Développer sans NAS

```bash
# API (Linux) en mode développement : aucune commande système destructrice n'est appliquée
cd backend
NASBYONI_DEV=1 NASBYONI_DATA=/tmp/nbdata NASBYONI_POOLS=/tmp/nbpools NASBYONI_CLOUD=/tmp/nbcloud \
NASBYONI_LISTEN=127.0.0.1:8080 NASBYONI_STORE=../appstore cargo run

# Interface (rechargement à chaud, http://localhost:5173)
cd frontend && npm install && npm run dev
```

## Structure du projet

```
android/     Application Android (WebView Kotlin), construite par GitHub Actions
backend/     API Rust (axum) : auth/2FA, stockage & RAID, cloud, Docker, boutique, VM, ISO, partages, réseau, sauvegardes, terminal, console VNC
frontend/    Interface Vue 3 (bureau façon ZimaOS + toutes les applications)
installer/   Installeur texte de la clé USB (Installer / Redémarrer → disque → Oui / Non)
rootfs/      Fichiers ajoutés au système : services systemd, console du NAS, mises à jour A/B, GRUB A/B, configs
appstore/    Catalogue d'applications intégré (format CasaOS / ZimaOS)
build/       Construction de l'ISO (live-build), Dockerfile, scripts Windows / Linux
docs/        Architecture détaillée
```

Voir [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) pour le partitionnement, les mises à jour A/B, la persistance et la liste des API.

## À savoir

- **Passerelle des apps** : elle écoute sur le port **8090** du NAS (réseau local / Tailscale uniquement, rien à ouvrir sur la box). Elle utilise une origine séparée de l'interface : une app ne peut pas lire votre session nasbyoni. Les apps qui exigent d'être à la racine d'un domaine fonctionnent dans la grande majorité des cas grâce au routage par Referer ; sinon « Ouvrir dans un nouvel onglet » ou le port direct restent disponibles.
- **Cloud et RAID** : un disque Google Drive / iCloud ne peut pas faire partie d'un RAID (latence Internet, quotas, coupures : le RAID tomberait en panne en permanence). nasbyoni monte vos clouds comme des disques et propose à la place une **sauvegarde miroir automatique vers le cloud**, qui protège réellement vos données.
- **Migrations RAID** : elles reposent sur `mdadm --grow`, se font à chaud et peuvent durer des heures sur de gros disques ; une sauvegarde préalable reste conseillée. Les passages qui obligeraient à tout effacer (ex. RAID 10 → RAID 5) sont refusés avec une explication.
- **Cache SSD** : possible sur les volumes RAID / disque simple créés par cette version (ils sont posés sur LVM). Un volume créé avant reste utilisable mais sans cache.
- **Windows 10 / 11 en 1 clic** : Microsoft ne permet pas de télécharger l'ISO automatiquement ; téléchargez-la une fois sur microsoft.com puis ajoutez-la dans le gestionnaire d'ISO. La clé générique d'installation de Microsoft est utilisée si vous n'en donnez pas (Windows s'active ensuite avec votre licence).
- **ZimaOS** : nasbyoni s'en inspire (bureau, boutique compatible CasaOS, `/DATA`, Docker), mais tout le code est original.
- **État du projet** : le backend et l'interface sont compilés et testés en mode développement ; la construction de l'ISO et l'installation doivent être validées sur votre matériel (premier test conseillé dans une VM VirtualBox/Proxmox avec 2 à 4 disques virtuels).

Licence : MIT.
