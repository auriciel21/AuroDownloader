# AuroDownloader

**Gestionnaire de téléchargement libre et gratuit pour Windows, Linux et Android.**

[English version](README.md)

Un moteur de téléchargement unique et fiable, dans son propre processus, piloté par une API
JSON-RPC, avec par-dessus une application de bureau, une application Android, une interface
web, une ligne de commande et une extension de navigateur. Aucune ne contient de logique de
téléchargement : toutes parlent au même moteur.

> **Télécharger** : la dernière version est sur la page des
> [publications](https://github.com/auriciel21/AuroDownloader/releases/latest), avec ses
> nouveautés. La version 1 est en préparation.

![La fenêtre d'AuroDownloader : barre d'outils, catégories à gauche, tableau des téléchargements](docs/guide/images/fr/01-fenetre.png)

<details>
<summary>Autres captures d'écran</summary>

Les Propriétés d'un téléchargement en cours : connexions, empreinte et carte des segments.

![Les Propriétés d'un téléchargement en cours, avec la carte des segments](docs/guide/images/fr/03-proprietes.png)

La bibliothèque : tout ce que vous avez téléchargé, avec recherche, filtres et statistiques.

![La bibliothèque : recherche, filtres et téléchargements finis](docs/guide/images/fr/12-bibliotheque.png)

L'analyse de liens : les fichiers d'une page web, filtrés et cochés.

![Les liens d'une page, filtrés et cochés](docs/guide/images/fr/06-liens.png)

</details>

## Fonctions

- **Téléchargements rapides et sûrs** : HTTP et HTTPS découpés en segments sur plusieurs
  connexions, repris après un plantage ou une coupure de courant sans perdre ni abîmer un
  octet ; FTP, FTPS et SFTP (clé du serveur confirmée).
- **Intégrité** : empreinte attendue (SHA-256, SHA-1, MD5), fichiers d'empreintes trouvés à
  côté du téléchargement, morceaux faux d'un Metalink téléchargés de nouveau.
- **Miroirs et Metalink** : le même fichier depuis plusieurs serveurs, réparti selon leur
  débit, avec bascule automatique.
- **BitTorrent** : liens magnet et fichiers `.torrent`, choix des fichiers, partage jusqu'à
  un ratio, liaison facultative à une interface réseau (VPN).
- **Vidéo** (Windows et Linux) : pages de sites de vidéos par yt-dlp et ffmpeg, installés à
  la demande et vérifiés ; qualité, format et sous-titres.
- **Organisation** : files et priorités, limites de débit (globale, par file, par
  téléchargement), plages horaires avec veille ou extinction à la fin, règles qui rangent
  les téléchargements dans des dossiers et les renomment, commande lancée à la fin d'un
  téléchargement.
- **Analyse de liens** : tous les liens de fichiers d'une page web, d'un site entier ou d'une
  liste, filtrés par type et par taille ; copie d'un site hors ligne ; pages et flux surveillés
  pour leurs nouveaux fichiers.
- **Bibliothèque** : chaque téléchargement fini, avec recherche, tags, notes, statistiques et
  doublons.
- **Archives** : contenu montré avant le téléchargement, extraction à la demande ou par une
  règle.
- **Extension de navigateur** pour Firefox, Chrome et Edge : téléchargements, liens magnet et
  vidéo de la page, confiés à AuroDownloader.
- **Interface web distante** : la même fenêtre depuis un téléphone ou un autre ordinateur,
  avec jetons d'accès et TLS.
- **Plugins d'hébergeurs** : des plugins WebAssembly, isolés et limités à leurs sites
  déclarés, transforment la page d'un hébergeur de fichiers en liens directs.
- **Proxy** : celui du système ou un proxy choisi, HTTP, HTTPS ou SOCKS5.
- **Accessibilité** : clavier et lecteurs d'écran, essayés avec NVDA, Orca et TalkBack
  (revue WCAG 2.2 AA dans [`docs/ACCESSIBILITE.md`](docs/ACCESSIBILITE.md)).
- **Vie privée** : aucune télémétrie. L'application de bureau cherche ses mises à jour à
  chaque lancement, puis une fois par jour, sur GitHub (qui voit l'adresse IP et la version), n'installe rien
  sans votre accord, et cette recherche se coupe.
- **Langues** : français et anglais.

## Installation

Depuis la page des
[publications](https://github.com/auriciel21/AuroDownloader/releases/latest) :

| Système | Paquet |
| --- | --- |
| Windows 10 et 11 (x64, ARM64) | `AuroDownloader_<version>_x64-setup.exe` ou `_arm64-setup.exe`, installé pour l'utilisateur courant |
| Linux (x86_64, aarch64) | paquet `.deb` ou `.AppImage` (WebKitGTK 4.1 : Ubuntu 22.04, Debian 12 ou plus récents) |
| Android 8 et plus (arm64) | `AuroDownloader_<version>_arm64.apk` |
| Serveur Linux ou NAS (x86_64, aarch64) | `AuroDownloader-server_<version>_linux_<arch>.tar.gz` : moteur et ligne de commande sans dépendance, service `systemd` ; ou l'image Docker `ghcr.io/auriciel21/aurodownloader` (aussi `auriciel21/aurodownloader` sur Docker Hub ; `compose.yaml`). Voir le [guide](docs/guide/fr/12-ligne-de-commande.md#le-moteur-seul) |

L'extension de navigateur n'est pas encore dans les boutiques des navigateurs. Les
installateurs du bureau la mettent dans le dossier `extensions` de l'installation (Options,
Général, « Ouvrir le dossier des extensions »), à charger dans le navigateur ; elle est aussi
publiée seule (`_extension.zip`). Voir le [guide](docs/guide/fr/09-extension.md).

`SHA256SUMS` donne l'empreinte de chaque fichier d'une publication. L'installateur Windows
n'est pas signé : SmartScreen avertit d'un « éditeur inconnu » ; choisissez « Informations
complémentaires », puis « Exécuter quand même », si vous l'avez bien pris sur la page des
publications.

## Documentation

- Guide de l'utilisateur : [`docs/guide/fr`](docs/guide/fr) (français),
  [`docs/guide/en`](docs/guide/en) (anglais) ; l'application de bureau en contient une
  copie.
- Pages de manuel de la ligne de commande : [`docs/man`](docs/man), installées par le paquet
  `.deb` (`man auro`, `man auro-add`, `man aurod`).
- Spécification, protocole du moteur et décisions de conception :
  [`docs/SPEC.md`](docs/SPEC.md), [`docs/protocol`](docs/protocol).

## Compiler depuis les sources

Il faut la chaîne Rust stable (1.95 ou plus récente). Sous Windows, les outils de
compilation C++ de Visual Studio (Build Tools) : SQLite est compilé avec le projet. Sous
Linux, pour l'application de bureau, WebKitGTK 4.1 et ses fichiers de développement
(`libwebkit2gtk-4.1-dev` et les paquets listés dans
[`.github/workflows/ci.yml`](.github/workflows/ci.yml)).

```
cargo test --workspace
cargo run -p auro-cli -- probe https://deb.debian.org/debian/README
```

Un programme compilé ainsi est une construction d'essai : il refuse d'ouvrir vos vraies
données (la base par défaut), qu'un essai ne peut donc jamais abîmer. Donnez-lui sa base et
son point d'accès (`auro --endpoint <point> engine start --db <fichier>`) ou, pour vous
servir vraiment de votre construction, posez `AURO_RELEASE_BUILD=1` à la compilation :

```
AURO_RELEASE_BUILD=1 cargo build --release -p auro-daemon -p auro-cli
```

(Sous PowerShell : `$env:AURO_RELEASE_BUILD = '1'` d'abord.) Les scripts des paquets la
posent eux-mêmes.

L'application de bureau est un espace de travail Cargo à part :

```
cd apps/desktop
cargo test
```

Les installateurs, l'application Android, les bancs d'essai et toutes les autres commandes
sont décrits dans [`CLAUDE.md`](CLAUDE.md), et la procédure de publication dans
[`docs/PUBLICATION.md`](docs/PUBLICATION.md).

## Organisation du dépôt

| Dossier | Contenu |
| --- | --- |
| `crates/engine` | Le moteur (`auro-engine`) : stockage, segmentation, réseau, files, API |
| `crates/daemon` | Le moteur en processus autonome, `aurod` |
| `crates/cli` | La ligne de commande `auro` et le relais de l'extension `auro-relay` |
| `crates/android` | Le moteur dans l'application Android |
| `apps/desktop` | L'application de bureau (Tauri 2) |
| `apps/android` | L'application Android (Kotlin, Jetpack Compose) |
| `ui` | La page de l'application de bureau, servie aussi comme interface web distante |
| `extension` | L'extension de navigateur |
| `plugins` | Plugin d'hébergeur d'exemple et guide de l'auteur de plugins |
| `docs` | Spécification, protocole, guide, pages de manuel, revues et mesures |

## Sécurité

Merci de signaler les failles en privé, par les
[avis de sécurité](https://github.com/auriciel21/AuroDownloader/security/advisories/new)
de GitHub, et non dans les tickets publics. La revue de sécurité de l'interface distante, des
plugins et du canal local est dans [`docs/SECURITE.md`](docs/SECURITE.md).

## Licence

AuroDownloader est un logiciel libre, sous la licence publique générale GNU, version 3 ou (à
votre choix) toute version ultérieure : voir [`LICENSE`](LICENSE).
