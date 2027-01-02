# Ligne de commande

`auro` pilote le même moteur que l'application : un téléchargement ajouté par `auro` apparaît
dans la fenêtre, et inversement. Il est installé avec l'application (à côté d'elle sous
Windows, dans le chemin sous Linux avec le paquet `.deb`). Si le moteur ne tourne pas, `auro`
le démarre.

Chaque commande a son aide (`auro add --help`) et, sous Linux, sa page de manuel
(`man auro`, `man auro-add`, `man aurod`).

## Commandes courantes

```
auro get https://deb.debian.org/debian/README -o .   # télécharge et suit l'avancement
auro add <adresse>… --paused                         # ajoute sans attendre (en pause)
auro list                                            # liste
auro watch                                           # suit ce qui tourne
auro pause <id>… ; auro resume <id>…
auro remove <id>… ; auro restart <id>… --delete-files
auro move <id> -o <dossier> -n <nom>
auro refresh <id> <nouvelle-adresse>
```

Sans `-o`, `auro add` télécharge dans le dossier courant ; `--auto` laisse les
[règles de rangement](07-organisation.md#règles-de-rangement) choisir.

`auro add` et `auro get` refusent une adresse déjà téléchargée (elle est dans la
[bibliothèque](07-organisation.md#bibliothèque)) et disent où se trouve le fichier ; un
fichier de même nom et de même taille venu d'une autre adresse reste en pause avant de
télécharger (`auro resume <id>` pour le télécharger quand même). `--force` télécharge sans
vérifier. Les commandes qui ajoutent plusieurs fichiers (vidéos d'une liste de lecture,
`auro links --add`, fichiers d'un Metalink ou d'un plugin) sautent ceux déjà téléchargés,
avec une ligne qui dit quand et où, et ajoutent les autres ; `--force` les ajoute tous.

## Plus loin

```
auro add <adresse> --checksum sha256:<hex>          # empreinte attendue
auro get <adresse> --mirror <adresse>…              # miroirs
auro metalink <fichier.meta4> ; auro get <fichier.meta4> --select 0,2
auro add fichier.torrent ; auro files <id> --select 0,2-4
auro links <page> -e iso,zip --min-size 10M --add -o .
auro site <page> -o . --depth 2 ; auro site <page> -e pdf   # copie hors ligne
auro project add <page> --name Docs -e pdf --at 03:30 --days 1-5   # projet programmé
auro project list ; auro project run Docs --wait ; auro project remove Docs
auro project pause Docs ; auro project resume Docs   # lancements programmés suspendus
auro project add <page> --name Veille -e pdf --every 2h --new-only   # surveiller une page
auro project add <flux|page> --name Podcast --feed --first 3 -e mp3 --every 1h   # flux
auro project add <chaîne> --name Chaîne --feed --video --quality 720 --subs fr   # vidéos
auro video info <page> ; auro video get <page> --subs fr,en
auro video info <liste> ; auro video get <liste> --all   # liste de lecture, ou --select 1,3-5
auro limit 2M ; auro limit --upload 500K ; auro limit 1M --queue Nuit
auro schedule set --days 1-5 --from 23:00 --to 07:00 --then sleep
auro login set <site> -u <nom> ; auro hostkey list
auro proxy manual socks5://hôte:1080 -u moi ; auro proxy system
auro notify add ntfy https://ntfy.sh/<sujet> --name Téléphone ; auro notify test Téléphone
auro history [texte] [--tag linux] [--csv]   # adresse, tags et note de chaque entrée
auro history site:debian.org ext:iso ">1G" depuis:30j   # syntaxe de la recherche (chapitre 7)
auro history fichier:notice.pdf   # dans les fichiers des torrents et des copies de sites
auro history "rapport -brouillon"   # une exclusion ou une phrase : entre guillemets
auro history edit 4f2a9c1e --tags linux,iso --note "Notice d'origine"
auro history --type documents --site exemple.org --min-size 1M --since 2026-01-01
auro history locate 4f2a9c1e D:\Rangement\notice.pdf   # fichier déplacé, vérifié
auro history remove 4f2a9c1e   # entrée retirée de la bibliothèque, fichier gardé
auro history --duplicates   # fichiers de même empreinte téléchargés plusieurs fois
auro stats ; auro stats site:debian.org depuis:1a   # par mois, type et site ; --json
auro archive https://exemple.org/lot.zip   # contenu d'un ZIP ou d'un 7z avant le téléchargement
auro archive lot.rar ; auro archive 4f2a9c1e --all   # fichier, ou tâche terminée ; --json
auro extract lot.zip   # extrait dans un dossier neuf à côté (ZIP, 7z, TAR ; --yes : bombe signalée)
auro extract 4f2a9c1e ; auro extract 4f2a9c1e --history   # tâche terminée ou entrée, par le moteur
auro extract protege.7z   # archive chiffrée : mot de passe demandé sans écho (vide : chiffrés sautés)
auro extract protege.7z --password-stdin < mdp.txt ; auro extract lot.zip --no-password   # scripts
auro extract --list ; auro extract --cancel <extraction>   # en attente et en cours ; annuler
auro extract lot.zip --trash   # puis l'archive à la corbeille (jamais un fichier d'un torrent)
auro rules add --type compressed --extract --trash-archive   # chaque archive téléchargée extraite par une règle
auro config history.keepDays 365 ; auro config history.enabled false   # sans historique
auro scan use clamav ; auro scan test ; auro scan on   # antivirus (chapitre 8)
auro scan run 4f2a9c1e ; auro scan key ; auro scan virustotal 4f2a9c1e   # clé sans écho
auro config ; auro config torrent.ratioLimit 1.5
auro config torrent.seedLimitS 6h   # durée de partage : 90m, 6h, 3j, none
auro diagnostic --save diag.zip
auro settings export -o reglages.json ; auro settings import reglages.json   # aperçu
auro settings import reglages.json --yes   # importé (chapitre 8)
auro engine stop
```

## Codes de sortie

`auro` rend 0 quand tout est fait, 1 après une erreur ou quand une partie a été refusée
(par exemple un fichier d'un Metalink, les autres étant ajoutés), 2 pour une commande
mal écrite, 130 quand Ctrl-C arrête un suivi (`get` met alors ses tâches en pause), et
141, sans message, quand sa sortie est fermée avant la fin (`auro history | head`).
Une adresse affichée ne montre jamais son mot de passe.

## Le moteur seul

`aurod` est le moteur, sans fenêtre. Pour un serveur ou un NAS, il se lance seul, et l'on
s'en sert par `auro` ou par l'[accès à distance](11-acces-distant.md).

### Serveur Linux

Chaque publication joint une archive par architecture,
`AuroDownloader-server_<version>_linux_x86_64.tar.gz` ou `_aarch64` : `aurod` et `auro` sans
aucune dépendance (pour toute distribution et la plupart des NAS), un service `systemd` et
un script d'installation. Sans `sudo`, par l'utilisateur qui fera tourner le moteur :

```
tar xzf AuroDownloader-server_*_linux_x86_64.tar.gz
cd AuroDownloader-server_*/
./install.sh
loginctl enable-linger
```

Le moteur tourne alors en service de l'utilisateur (`systemctl --user status aurod`),
même sans session ouverte grâce à `enable-linger`. Ensuite : un dossier des téléchargements
(`auro dir /srv/telechargements`), l'accès à distance (`auro remote enable --listen
0.0.0.0:7380`, puis `auro remote hosts nas.maison`) et un jeton par appareil
(`auro token create telephone`). `./install.sh --uninstall` retire le programme et garde la
base et les téléchargements. Le fichier `LISEZMOI.txt` de l'archive donne le détail.

Sans trousseau sur le serveur, les cookies et mots de passe des sites restent en mémoire et
se perdent à l'arrêt. Pour les garder, chiffrés dans un fichier à côté de la base, créez une
clé (`openssl rand -base64 32`, lisible par vous seul) et décommentez la ligne
`AURO_VAULT_KEY_FILE` du service. Perdre la clé, c'est perdre ces secrets.

### Docker

L'image du moteur est publiée à chaque version, pour x86_64 et aarch64, sur GHCR
(`ghcr.io/auriciel21/aurodownloader`) et sur Docker Hub (`auriciel21/aurodownloader`), avec
les étiquettes `latest` (la dernière version),
`X.Y` (la dernière X.Y.z) et `X.Y.Z` (une version précise). Avec l'exemple `compose.yaml` du
dépôt :

```
docker compose up -d
docker exec aurodownloader auro token create telephone
```

Mise à jour : `docker compose pull`, puis `docker compose up -d` ; la base et les
téléchargements restent dans les volumes. Pour construire l'image depuis le dépôt (son
`Dockerfile`) à la place, suivez les lignes en commentaire de `compose.yaml`, puis
`docker compose up -d --build`.

Réglages par variables : `PUID` et `PGID` (propriétaire des fichiers téléchargés, 1000 par
défaut), `AURO_HOSTS` (noms du serveur acceptés), `AURO_LISTEN` (`0.0.0.0:7380` par défaut,
`off` pour couper l'accès à distance), `AURO_VAULT_KEY_FILE` (clé du coffre, en secret de
Docker : voir `compose.yaml`). Volumes : `/data` (base, journaux, certificat) et
`/downloads`. Publiez le même port des deux côtés (`7380:7380`) : l'accès à distance
vérifie le port demandé.
