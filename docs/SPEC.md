# Spécification — Gestionnaire de téléchargement libre (Windows, Linux, Android)

Oct 15, 2026 · @Maxime Frimon

## 1. Vision et périmètre

Le projet est un gestionnaire de téléchargement gratuit et open source pour Windows, Linux et Android, construit autour d'un moteur unique piloté par une API locale. Il vise la vitesse d'IDM, l'ouverture d'aria2 et une simplicité que JDownloader n'offre pas.

### Objectifs mesurables (cibles à valider par benchmark)

| Objectif | Cible |
| --- | --- |
| Vitesse | Écart ≤ 5 % face à IDM et aria2 sur le même fichier, serveur et réseau |
| Fiabilité | 0 fichier corrompu sur 1 000 cycles de coupure et reprise automatisés |
| Simplicité | Un téléchargement ajouté en 2 actions au plus (copier un lien, valider) |
| Légèreté | Moteur au repos sous 50 Mo de RAM sur ordinateur |
| Reprise | Reprise après redémarrage de la machine, sans perte de segment terminé |

### Profils visés

- **Grand public** : colle un lien, obtient le fichier, ne touche à aucun réglage.
- **Utilisateur avancé** : files, planification, limites de débit, règles de rangement, vidéo.
- **Administrateur** : moteur sur un NAS ou un serveur, piloté à distance depuis un navigateur, le téléphone ou un script.

### Périmètre de la version 1

**Inclus** : HTTP(S), FTP(S), torrent et magnet, flux HLS et DASH, vidéo via yt-dlp, multi-miroirs, analyse de liens, extension navigateur (Firefox, Chrome, Edge), application de bureau (Windows, Linux), application Android, interface web distante, plugins.

**Exclu** : macOS et iOS, contournement de DRM, résolution de captchas, comptes premium d'hébergeurs, synchronisation cloud, extracteurs maison pour hébergeurs de fichiers.

### Principes directeurs

1. **Un moteur, plusieurs clients.** Toute la logique de téléchargement vit dans le moteur ; les interfaces ne font qu'afficher et commander.
2. **La fiabilité passe avant les fonctionnalités.** Un fichier de 20 Go corrompu détruit la confiance ; les tests de reprise et d'intégrité bloquent toute livraison.
3. **Local par défaut.** Aucune télémétrie, aucun compte, aucun serveur central : les données restent sur la machine de l'utilisateur.
4. **Tout est scriptable.** Ce que fait l'interface passe par l'API publique, documentée et stable.
5. **Dégradation propre.** Un serveur sans `Range`, un disque plein ou un réseau instable ne perdent jamais de données : la tâche passe en pause avec une cause lisible.

### Vocabulaire

| Terme | Sens |
| --- | --- |
| Tâche | Un téléchargement complet, de l'ajout au fichier final |
| Segment | Plage d'octets d'un fichier, téléchargée par une connexion |
| Source | Une URL ou un pair capable de fournir le contenu ; plusieurs sources = miroirs |
| File | Ensemble ordonné de tâches avec ses propres limites |
| Moteur | Processus qui exécute les tâches et expose l'API |

## 2. Cahier des charges : exigences fonctionnelles

Le produit compte 41 exigences fonctionnelles, regroupées en neuf domaines. Priorités : **M** = indispensable à la v1, **S** = visé pour la v1 si le calendrier le permet, **C** = après la v1.

### 2.1 Téléchargement HTTP(S) et FTP

| ID | Exigence | Priorité |
| --- | --- | --- |
| F-01 | Téléchargement multi-connexions : de 1 à 32 connexions par tâche, valeur par défaut choisie automatiquement | M |
| F-02 | Segmentation dynamique : quand une connexion se libère, le plus gros segment restant est coupé en deux pour la réutiliser | M |
| F-03 | Reprise après coupure, redémarrage ou changement de réseau, via `Range` et validation par `ETag` ou `Last-Modified` | M |
| F-04 | Serveur sans `Range` : téléchargement en un seul flux, avec un avertissement clair que la reprise est impossible | M |
| F-05 | HTTP/2 et HTTP/3 lorsque le serveur les propose. Écartée le 2026-12-11 (décision de l'utilisateur après mesures) : le moteur parle HTTP/1.1 seulement, à plusieurs connexions (section 7.1) | S |
| F-06 | Redirections, cookies, en-têtes personnalisés, `User-Agent`, `Referer`, authentification Basic, Digest et Bearer | M |
| F-07 | Proxy HTTP et SOCKS5, avec détection des réglages du système | S. Fait le 2026-11-12 (phase 7, étape 3, décisions de l'utilisateur) : modes système (par défaut ; réglages Internet sous Windows, variables d'environnement ailleurs), aucun ou manuel (`http`, `https`, `socks5`, `socks5h`, exceptions, identifiant, mot de passe au coffre) ; méthodes `proxy.get` et `proxy.set` ; tout le HTTP le suit (yt-dlp par son environnement), jamais les torrents ; les connexions limitées au réseau public ne suivent qu'un SOCKS5, interrogé avec une adresse résolue et vérifiée par le moteur, et sortent sinon en direct |
| F-08 | FTP, FTPS et SFTP | S |
| F-09 | Nom du fichier tiré de `Content-Disposition` ou de l'URL, caractères interdits remplacés selon le système | M |
| F-10 | Écriture dans un fichier `.part`, renommé de façon atomique à la fin ; préallocation d'espace en option | M |

### 2.2 Intégrité

| ID | Exigence | Priorité |
| --- | --- | --- |
| F-11 | Vérification SHA-256, SHA-1 ou MD5, empreinte fournie par l'utilisateur ou lue dans un fichier voisin | M |
| F-12 | Re-téléchargement du seul segment fautif quand des empreintes par segment existent (torrent, Metalink) | S |
| F-13 | Si le fichier distant change pendant une reprise, la tâche se met en pause et demande : repartir de zéro ou conserver | M |

### 2.3 File d'attente et planification

| ID | Exigence | Priorité |
| --- | --- | --- |
| F-14 | Plusieurs files, priorités par tâche, nombre maximal de tâches simultanées par file | M |
| F-15 | Limite de débit globale, par file et par tâche, modifiable à chaud | M |
| F-16 | Planificateur par plages horaires et jours de la semaine, avec action de fin (veille, extinction, commande) | S |
| F-17 | Nouvelle tentative automatique avec délai exponentiel croissant et plafond configurable | M |
| F-18 | Contrôle de l'espace disque avant le départ et pendant le téléchargement ; pause avec cause explicite si le disque se remplit | M |

### 2.4 Torrent

| ID | Exigence | Priorité |
| --- | --- | --- |
| F-19 | Liens magnet et fichiers `.torrent`, DHT, PEX, trackers, sélection des fichiers à récupérer | S |
| F-20 | Limites de partage (ratio, durée) et arrêt automatique du partage | S |
| F-21 | Ouverture de port automatique (UPnP, NAT-PMP) et chiffrement du protocole | C |

### 2.5 Vidéo et flux

| ID | Exigence | Priorité |
| --- | --- | --- |
| F-22 | Détection des flux HLS et DASH, extraction via yt-dlp, choix de la qualité et du format | M |
| F-23 | Fusion audio et vidéo avec ffmpeg | S |
| F-24 | Téléchargement des sous-titres | C |
| F-25 | Mise à jour de yt-dlp indépendante de celle de l'application | M |

### 2.6 Multi-miroirs

| ID | Exigence | Priorité |
| --- | --- | --- |
| F-26 | Plusieurs URL pour un même fichier, segments répartis selon le débit mesuré de chaque source | S |
| F-27 | Lecture des fichiers Metalink (`.meta4`) | C |
| F-28 | Bascule automatique vers une autre source quand l'une échoue ou ralentit trop | S |

### 2.7 Analyse de liens

| ID | Exigence | Priorité |
| --- | --- | --- |
| F-29 | Coller un texte ou l'adresse d'une page et en extraire les fichiers, avec filtres par extension, taille et expression régulière | S |
| F-30 | Détection d'un lien dans le presse-papiers, désactivée par défaut | S |
| F-31 | Import d'une liste d'adresses (texte, CSV) | S |
| F-42 | Explorer un site de lien en lien (même hôte, profondeur, limites, robots.txt) et en extraire les fichiers, avec les filtres de F-29 ; demandée le 2026-11-26 (section 7.18 bis) | S |
| F-43 | Copier un site pour la navigation hors ligne : pages explorées, images, styles, scripts et polices, fichiers choisis, liens réécrits ; demandée le 2026-11-26 (section 7.18 ter) | S |
| F-44 | Projets d'exploration enregistrés et programmés : réglages et filtres gardés, relance à la main ou à heure fixe, copie mise à jour sur place ; demandée le 2026-11-26 (section 7.18 quater) | S |

### 2.8 Post-traitement et historique

| ID | Exigence | Priorité |
| --- | --- | --- |
| F-32 | Règles de rangement et de renommage par type de fichier, domaine ou expression régulière | S |
| F-33 | Extraction d'archives (zip intégré ; 7z et rar via un outil externe) | C |
| F-34 | Commande ou script externe à la fin d'une tâche, avec variables (chemin, taille, empreinte) | S |
| F-35 | Historique consultable, avec recherche et export CSV | M |
| F-45 | Bibliothèque des téléchargements : adresse et page d'origine, tags, notes, empreinte, emplacement actuel ; recherche dans la bibliothèque et les tâches en cours, avec filtres ; rouvrir la page source, retélécharger, retrouver un fichier déplacé ; demandée le 2026-12-03 (section 7.23) | S |
| F-46 | Fichier déjà téléchargé signalé à l'ajout ; doublons groupés par empreinte, jamais traités sans l'utilisateur ; demandée le 2026-12-03 (section 7.23) | S |
| F-47 | Surveillance d'une page à intervalle régulier, et flux RSS, Atom et podcasts : nouveaux fichiers téléchargés seuls ; demandée le 2026-12-03 (section 7.23) | S |

### 2.9 Clients et intégration

| ID | Exigence | Priorité |
| --- | --- | --- |
| F-36 | Application de bureau : fenêtre principale, icône de zone de notification, thème clair et sombre, interface traduisible | M |
| F-37 | Extension navigateur : capture automatique, menu contextuel, détection de vidéos, liste de sites exclus, taille minimale de capture | M |
| F-38 | Android : service au premier plan avec notification, partage depuis les autres applications, écriture via le sélecteur de stockage du système, option Wi-Fi seulement | M |
| F-39 | Interface web distante, protégée par jeton, accessible depuis un navigateur ou un téléphone | S |
| F-40 | Ligne de commande complète, mêmes capacités que l'interface graphique | M |
| F-41 | Plugins pour ajouter des hébergeurs ou des actions, exécutés dans un bac à sable | S |

## 3. Exigences non fonctionnelles

Quinze exigences encadrent la qualité du produit. Les chiffres sont des cibles de départ, à confirmer par des mesures sur du matériel réel dès le premier prototype.

| ID | Domaine | Exigence | Cible |
| --- | --- | --- | --- |
| N-01 | Performance | Coût processeur du transfert | Porte (bloquante) : temps processeur par octet transféré, celui du processus plus celui du vidage sur disque de ce qu'il a laissé en mémoire, au plus égal à celui d'aria2 (seuil 1,0), à nombre de connexions égal, sur la même machine, avec le même fichier et le même serveur ; passages alternés entre les outils, médiane retenue. Le vidage compte pour tous les outils parce qu'`auro` paie le sien dans son processus (règle 1 de la section 5.6) et qu'aria2 le laisse au système. Le temps processeur du seul processus et celui de toute la machine sont relevés à titre indicatif, non bloquant : il varie de ±30 % d'un passage à l'autre sur une machine virtuelle de poste de travail (`docs/MESURES.md`, 2026-11-06). Une validation périodique sur une machine Linux native ou en intégration continue dédiée est prévue. Objectif indicatif (non bloquant) : saturer 1 Gbit/s avec moins de 15 % d'un cœur sur la machine de référence nommée dans le relevé de performance |
| N-02 | Performance | Démarrage du moteur | Prêt à recevoir des commandes en moins d'une seconde sur ordinateur |
| N-03 | Mémoire | Consommation du moteur | Moins de 50 Mo au repos ; moins de 150 Mo avec 100 tâches actives |
| N-04 | Fiabilité | Reprise après arrêt brutal (coupure de courant, arrêt forcé) | Perte limitée aux octets d'un segment en cours ; aucun segment terminé perdu |
| N-05 | Fiabilité | Cohérence de l'état | Mode WAL de SQLite, point de contrôle au plus toutes les 2 secondes |
| N-06 | Sécurité | Exposition de l'API | Écoute sur l'interface locale uniquement par défaut ; jeton obligatoire pour tout accès distant |
| N-07 | Sécurité | Connexions chiffrées | Validation stricte des certificats ; pas d'option « ignorer » sans confirmation explicite par tâche |
| N-08 | Portabilité | Plateformes | Windows 10 et 11 (x86\_64, ARM64) ; Linux (x86\_64, aarch64) ; Android 8.0 et plus |
| N-09 | Accessibilité | Utilisation sans souris et avec lecteur d'écran | Conformité visée WCAG 2.2 niveau AA pour l'interface graphique |
| N-10 | Langues | Interface traduisible | Textes externalisés, UTF-8 partout ; français et anglais livrés en v1 |
| N-11 | Licence | Logiciel libre | GPL-3.0 ou ultérieure pour le moteur et les clients (décision de l'utilisateur du 2026-11-09 ; texte dans `LICENSE`, champ `license` des paquets Cargo) |
| N-12 | Observabilité | Journaux | Journaux structurés avec niveaux et rotation ; export de diagnostic sans adresses ni identifiants. Fait le 2026-11-12 (phase 7, étape 2, décisions de l'utilisateur) : événements en lignes JSON (`tracing`), dans `logs/` à côté de la base, 5 fichiers de 5 Mio au plus (une rotation impossible n'empêche pas d'écrire : l'événement va au fichier courant, la rotation se retente une minute plus tard, audit R16) ; niveau `info`, réglage `logs.level` sans redémarrer, variable `AURO_LOG` qui l'impose ; seuls les modules du projet y écrivent (les bibliothèques, librqbit compris, peuvent nommer des pairs) ; jamais une adresse complète ni un en-tête, un hôte au plus (le diagnostic réduit aussi `socks5://`, `ws://`, `file://`… à leur protocole, et masque les chemins réseau `\\serveur\partage` et `\\?\`, depuis le 2026-11-23, audit R10 ; l'erreur des outils de la vidéo y est nettoyée, audit R9) ; `engine.diagnostic`, `auro diagnostic --save`, « Exporter un diagnostic… » du bureau, contenu montré avant l'enregistrement |
| N-13 | Maintenabilité | Qualité du code | Intégration continue sur les trois plateformes ; tests de reprise et d'intégrité bloquants |
| N-14 | Mises à jour | Distribution | Mise à jour signée ; sur Android, mise à jour par les boutiques et F-Droid, pas de mise à jour silencieuse |
| N-15 | Vie privée | Données personnelles | Aucune télémétrie ; historique stocké localement et effaçable |

## 4. Architecture

Le moteur est un processus autonome qui exécute les téléchargements et expose une API JSON-RPC ; les interfaces ne contiennent aucune logique de téléchargement. Les choix de cette section sont des propositions à valider par de petits prototypes, surtout pour l'interface et pour Android.

### 4.1 Vue d'ensemble

Le schéma montre les trois couches : les clients, l'API, puis le moteur et ce qu'il utilise.

&#91;embedded content: architecture · 5 clients, 1 API, 8 modules du moteur\]

Les clients envoient des commandes à l'API et affichent les notifications ; le moteur continue de travailler même si aucune interface n'est ouverte.

### 4.2 Modules du moteur

| Module | Rôle |
| --- | --- |
| `rpc` | Serveur JSON-RPC, transports, authentification, abonnements aux événements |
| `scheduler` | Files, priorités, limites de débit, planificateur horaire, nouvelles tentatives |
| `segmenter` | Découpage et redécoupage des segments, répartition sur les sources, nombre de connexions |
| `net` | Clients HTTP(S) (HTTP/1.1, F-05) et FTP, TLS, proxies |
| `io` | Écriture positionnée, préallocation, empreintes ; abstraction du stockage (fichier local ou sélecteur Android) |
| `store` | Base SQLite, migrations, points de contrôle |
| `transfer` | Exécution d'une tâche : préparation, connexions, points de contrôle, reprise et fin ; relie `net`, `io` et `store` |
| `torrent` | Interface interne et bibliothèque de torrent derrière elle |
| `media` | Pilotage de yt-dlp et ffmpeg comme processus externes |
| `postproc` | Règles de rangement, archives, commandes de fin de tâche |
| `plugins` | Exécution des plugins dans un bac à sable |

### 4.3 Choix techniques proposés

| Domaine | Choix | Raison |
| --- | --- | --- |
| Langage du moteur | Rust avec `tokio` | Un binaire sans environnement d'exécution, sûreté mémoire, compilation pour Windows, Linux et Android |
| HTTP et TLS | `reqwest` avec `rustls`, certificats racines du système (`rustls-platform-verifier`) | Même comportement TLS sur les trois plateformes, sans dépendre des bibliothèques TLS du système ; HTTP/3 ensuite (priorité S) |
| Base de données | SQLite via `rusqlite` | Embarquée, transactionnelle, adaptée à la reprise |
| Torrent | Bibliothèque Rust ou `libtorrent`, derrière une interface interne | À trancher par un prototype ; l'interface permet d'en changer. Prototype du 2026-11-09 (`experiments/torrent/README.md`) : librqbit 9.1.0 face à libtorrent 2.1.1 ; ni l'une ni l'autre ne garantit la règle 1 (5.6) après une coupure, que le module `torrent` devra assurer lui-même. Décision de l'utilisateur du 2026-11-09 : librqbit ; acceptés pour la v1 : pas de chiffrement du protocole, ni sources web, ni torrents v2 ; la liaison à une interface sous Windows sera ajoutée par le projet |
| Vidéo | yt-dlp et ffmpeg en processus externes | Extracteurs maintenus par d'autres, licences séparées, mises à jour indépendantes (F-25) |
| Interface de bureau | Tauri 2 (choisi le 2026-11-06, après deux prototypes comparés sous Windows et Linux : `experiments/desktop/README.md`) | Une seule page web pour le bureau et l'interface distante (F-39), servie par l'hôte de chacune ; client du moteur en Rust, repris du moteur. Qt Quick était plus léger (mémoire, processeur fenêtre ouverte, démarrage), mais aurait demandé une seconde interface |
| Interface Android | Kotlin avec Jetpack Compose, moteur chargé comme bibliothèque native | Partage, services et stockage sont des API Android natives |
| Extension | WebExtension (Chrome, Edge, Firefox) et programme relais natif | Seule voie propre vers le moteur local |
| Plugins | WebAssembly, moteur wasmi (interpréteur) | Bac à sable, plusieurs langages possibles. Prototype du 2026-11-12 (`experiments/plugins/README.md`) : wasmi 2.0 face à wasmtime 50 sur le même plugin d'essai ; les deux tiennent le bac à sable (calcul, mémoire, pile, domaines), wasmtime est 6 fois plus rapide mais ajoute 11 Mo, 96 crates, environ 250 ms de compilation par plugin et produit du code machine. Décision de l'utilisateur du 2026-11-12 : wasmi ; interface en WebAssembly de base et messages JSON, qui laisserait changer de moteur |

### 4.4 Android

- Le moteur est compilé comme bibliothèque native et appelé directement, avec les mêmes messages JSON-RPC que partout ailleurs.
- Un service au premier plan héberge le moteur et affiche une notification avec la progression, la pause et la reprise.
- Le menu « Partager » d'Android et les liens ouverts depuis d'autres applications appellent `task.add`.
- Le dossier de destination est choisi par l'utilisateur dans le sélecteur de stockage, avec une permission conservée entre les sessions. Révisé le 2026-11-08 (décision de l'utilisateur) : par défaut, `Download/AuroDownloader` dans le dossier public des téléchargements, écrit par des chemins ordinaires (voir la mise en œuvre ci-dessous) ; le sélecteur viendra ensuite pour les autres emplacements (carte SD, Google Drive), avec le repli de la section 7.5. Révisé le 2026-12-02 (décision de l'utilisateur) : le sélecteur de dossiers du système choisit, mais le moteur écrit toujours par chemins ordinaires, sans permission spéciale (détail ci-dessous) ; Google Drive et les autres fournisseurs, avec ce repli : section 7.5 bis (conception et mise en œuvre du 2026-12-13).
- Options : Wi-Fi seulement, respect de l'économiseur de batterie, reprise au redémarrage de l'appareil si l'utilisateur l'autorise.
- L'application peut aussi servir de simple télécommande d'un moteur distant (un NAS, par exemple), sans moteur local.
- Les contraintes d'Android sur les tâches longues sont le principal risque de cette plateforme (section 9.2).
- Mise en œuvre (phase 4, depuis le 2026-11-08) :
  - Bibliothèque native `auro-android` (`crates/android`, `libauro_android.so`, arm64, API 26) : le moteur tourne dans le processus de l'application, avec son propre runtime ; l'application lui parle par la classe Kotlin `org.aurodownloader.engine.NativeEngine` : `start(context, base)`, `send(message)`, `stop()`, et `onMessage(message)` en retour, un message JSON-RPC par appel, comme sur le canal local (même session, portée complète).
  - `start` initialise d'abord la vérification des certificats d'Android (`rustls-platform-verifier`, dont la partie Kotlin vient du dépôt Maven du projet rustls, à la version de `Cargo.lock`) : HTTPS est permis dès lors (section 7.5).
  - Application : `apps/android` (Gradle, Kotlin) ; la construction compile la bibliothèque par Cargo et le NDK. Base dans le stockage privé de l'application ; téléchargements, en attendant le sélecteur de stockage, dans le dossier de l'application (`Android/data/org.aurodownloader/files/Download`).
  - Essai du 2026-11-08 sur une tablette Teclast T70 (Android 15) : HTTPS, empreinte voisine, 82 Mo en 4 s ; ISO Debian de 756 Mio, application tuée au bout de 8 s, reprise seule au démarrage suivant et empreinte publiée.
  - Dossier des téléchargements (étape 2, 2026-11-08) : `Download/AuroDownloader` dans le dossier public, créé et réglé (`downloads.dir`) au premier démarrage, ou s'il a disparu ; un dossier choisi ensuite n'est pas remplacé. Depuis Android 11, une application y crée, écrit et renomme ses fichiers par leur chemin, sans permission : le moteur y travaille comme sur un disque ordinaire (écritures positionnées en parallèle, réservation de la place, renommage final), essai du même jour sur la tablette.
  - Choix du dossier (décision de l'utilisateur du 2026-12-02) : Réglages, « Changer de dossier… » (dossier des nouveaux téléchargements, `downloads.dir`) et « Revenir au dossier par défaut » ; boîte « Ajouter », « Enregistrer dans » et « Changer de dossier… » pour ce téléchargement seul (`destDir` de `task.add`). Le sélecteur de dossiers du système (`ACTION_OPEN_DOCUMENT_TREE`, ouvert sur le dossier actuel) choisit ; l'application traduit le dossier en chemin (fournisseur du stockage de l'appareil : volume `primary` ou carte SD, `StorageManager` ; fournisseur des téléchargements : identifiant `raw:`), sans garder de permission. Un autre fournisseur (Google Drive…) est refusé. Le dossier est créé au besoin, puis un fichier `.part` d'essai y est écrit et effacé : Android ne laisse écrire une application, sans permission spéciale, que sous `Download` et `Documents` (ailleurs, et dans les dossiers de médias pour un `.part`, il refuse), et le refus est expliqué. Les téléchargements déjà ajoutés gardent leur dossier. Essai réel du 2026-12-02 sur le téléphone (Android 17), validé par l'utilisateur : dossier créé sous `Download` accepté, `Music` refusé avec sa raison, dossier de `Documents` choisi pour un seul téléchargement (fichier écrit là, et seulement là), retour au dossier par défaut. La carte SD n'est pas encore essayée sur un appareil. Les tests instrumentés passent sur l'émulateur de la CI, et sur le téléphone depuis la mise à jour d'Espresso (section 8.3). Android 8 à 10 : permissions de lecture et d'écriture (`maxSdkVersion` 29), demandées ensemble, et `requestLegacyExternalStorage` ; essayés sur les émulateurs de la CI (restes d'Android, étape A, 2026-12-12 et 13), pas sur un appareil. Les tests instrumentés tournent à chaque envoi sous Android 8.0, 10, 13 et 14 (API 26, 29, 33, 34), dont `StorageTest` : un vrai téléchargement en plusieurs segments, ajouté par l'application, dans `Download/AuroDownloader`, comparé octet pour octet. Ils ont trouvé deux défauts, corrigés : au premier démarrage sous Android 8 à 10, le dossier par défaut se créait avant la permission, le moteur refusait donc de le régler (il veut un dossier existant) et chaque ajout était refusé jusqu'au démarrage suivant (le dossier par défaut est désormais créé et réglé, s'il manque et qu'aucun autre n'est choisi, avant chaque ajout et au retour à la fenêtre) ; sous Android 10, l'écriture seule ne donnait pas accès au stockage partagé (la lecture est demandée avec elle). À la fin de chaque téléchargement, l'application demande l'indexation du fichier (`MediaScannerConnection`), sans laquelle il manque aux recherches de l'application Fichiers.
  - Fichiers d'autres applications : un fichier déposé par adb dans le dossier est vu, et le moteur en évite le nom (`README (1)`). Pour un fichier ordinaire (non multimédia) d'une autre application, que la vue limitée d'Android peut cacher, ce n'est pas vérifié : le renommage final pourrait ne pas le voir. Le sous-dossier propre à l'application rend le cas rare ; à vérifier.
  - Interface (étape 3, 2026-11-08) : Kotlin et Jetpack Compose (Material 3, couleurs du système à partir d'Android 12, thème clair ou sombre), en français et en anglais, mêmes libellés que l'application de bureau. Liste des téléchargements (les plus récents en tête ; avancement, état, débit et temps restant ; pause ou reprise d'un geste), détails (fichier, dossier, tailles, débit, empreinte avec son origine ; pause, reprise ou relance, ouverture du fichier terminé, annulation, retéléchargement, retrait), ajout par adresse, réglages (dossier, limite de débit globale, empreintes voisines, réservation de la place). Un lien partagé depuis une autre application (« Partager », première adresse http(s) du texte) ou ouvert avec elle (types de fichiers seulement, pour ne pas se proposer comme navigateur) est ajouté. Un fichier terminé s'ouvre avec l'application choisie par Android (`FileProvider`), jamais un programme ni un paquet d'installation (`.apk`…, section 8.1). L'état suit le protocole comme la page du bureau : instantané, notifications plus récentes, rechargement si une révision manque (section 6.10). Lecteur d'écran : chaque ligne se lit d'un seul tenant, chaque bouton nomme son téléchargement ; essai réel avec TalkBack à faire.
  - Arrière-plan (étape 4, 2026-11-09) : section 7.15.
  - Torrents (phase 5, étape 5e, 2026-11-10 ; décisions de l'utilisateur : le périmètre du bureau, ajout direct de ce qu'une autre application confie, partage seulement application à l'écran ou téléchargement protégé, pas de liaison à une interface) :
    - Ajout : la boîte « Ajouter » prend aussi un lien magnet, et « Choisir un fichier .torrent… » ouvre le sélecteur du système (tous types : les fournisseurs ne connaissent pas tous `application/x-bittorrent`). `ShareActivity` reçoit les liens magnet (schéma `magnet:` ouvert, ou texte partagé), les fichiers `.torrent` ouverts (`content:` ou `file:` de type `application/x-bittorrent`, depuis Fichiers ou les téléchargements du navigateur) ou partagés (`EXTRA_STREAM`), et une adresse `http(s)` d'un `.torrent` (type annoncé ou chemin en `.torrent`) ; ils s'ajoutent d'office, comme un lien partagé, et Android demande quelle application les prend. L'application lit le `.torrent` (16 Mio au plus, premier octet `d`, sinon refus nommé) et l'envoie en base64 ; une adresse `http(s)` est lue par le moteur (`torrent.fetch`, depuis le 2026-11-24, audit C16, décision de l'utilisateur) : elle suit son proxy, et rien n'est lu quand « Wi-Fi seulement » l'interdit (avant : lue par l'application elle-même, hors de l'un et de l'autre).
    - Liste et détails : état « Partage (ratio x) », débit d'envoi, « Envoyé aux autres pairs » avec le ratio, « Arrêter le partage » ; fichiers du torrent cochés, modifiables tant que le torrent n'est ni reçu ni annulé (`task.setFiles`, au moins un) ; « Ouvrir » seulement pour un torrent à un fichier. Les fichiers d'un torrent sont indexés (MediaStore) dès le partage, ou à la fin.
    - Réglages, rubrique BitTorrent : partage jusqu'à un ratio (0, 0,5, 1, 2, 3, sans limite) et limite d'envoi (100 Kio/s à 5 Mio/s). Pas d'interface réseau : le VPN d'Android s'applique à toute l'application (« VPN permanent », « Bloquer les connexions sans VPN »).
    - Corrections trouvées par l'essai (valent aussi pour HTTP) : « Annuler le téléchargement » efface le `.part` (`deleteFiles`), et « Retirer de la liste » aussi pour une tâche en échec ou annulée (un fichier terminé reste), comme sur le bureau ; les refus s'affichent aussi dans les détails et les réglages.
    - Essai du 2026-11-10 sur le téléphone (Android 17, Wi-Fi sans frais) : `.torrent` Debian lu depuis son adresse, netinst 13.7 de 756 Mio reçu à 33 Mio/s, empreinte juste, indexé ; lien magnet ouvert comme par un navigateur, métadonnées reçues, pause, choix des fichiers (refus d'un choix vide affiché), annulation (`.part` effacé), retrait ; ratio 0 et envoi à 100 Kio/s réglés depuis l'application. Le partage sur Android (état « Partage ») et l'ouverture d'un `.torrent` depuis l'application Fichiers ne sont pas encore essayés sur un appareil.

### 4.5 Extension navigateur

1. L'utilisateur lance un téléchargement ; l'extension le détecte, l'annule dans le navigateur et relève l'adresse, les en-têtes utiles et les cookies nécessaires.
2. Elle transmet le tout au programme relais, installé avec l'application et déclaré au navigateur.
3. Le relais appelle `task.add` sur le point d'accès local, après s'être limité à la portée `add` à l'ouverture de session (section 6.9 ; décision du 2026-11-07 : pas de jeton sur le canal local, que le système réserve déjà à l'utilisateur).
4. Le moteur répond ; l'extension affiche la confirmation. Si le moteur n'est pas lancé, le relais le démarre.

Les cookies sont rangés dans le coffre du système, jamais dans la base (section 5.1).

Mise en œuvre (phase 3, décisions du 2026-11-07 : Firefox, Chrome et Edge ensemble ; capture de tout ce qui dépasse une taille) :
- **Relais** : `auro-relay` (paquet `auro-cli`), hôte de messagerie native `org.aurodownloader.relay`, installé à côté d'`aurod`. Messages JSON préfixés de leur longueur sur 4 octets (ordre de la machine), au plus 1 Mio. Il se connecte au point d'accès local par défaut avec la portée `add` (section 6.9), et démarre `aurod` si personne n'écoute sur ce point d'accès, comme la CLI et l'application de bureau : jamais pour un canal d'un autre utilisateur ou occupé, ni pour un point d'accès d'essai (`AURO_ENDPOINT`) sans base d'essai (audit R3, C8, C30). Sous Windows, ce moteur est lancé hors du groupe de processus (job) dans lequel le navigateur range son hôte, pour lui survivre ; si le job l'interdit, il part dedans.
  - `{"type": "ping"}` : `{"ok": true, "version"}`, sans le moteur.
  - `{"type": "add", "url", "requestId", "paused", "headers"}` : `task.add` sans `destDir` (dossier des téléchargements du moteur), `requestId` en `idempotencyKey`, `headers` (objet, facultatif) transmis tels quels. Réponse `{"ok": true, "taskId"}`.
  - Depuis l'étape 5d (2026-11-10) : `add` prend un lien magnet dans `url`, ou un fichier `.torrent` en base64 dans `torrent` à la place de `url` (les deux ensemble : `BAD_MESSAGE`) ; `{"type": "probe", "pageUrl"}` appelle `media.probe` et rend `{"ok": true, "title", "durationS", "formats", "subtitles"}`, chaque format réduit à `formatId`, `ext`, `vcodec`, `acodec`, `height`, `filesize`, `filesizeApprox` et `drm` ; `{"type": "video", "pageUrl", "format", "subtitles", "title", "requestId"}` appelle `task.add` avec `media`. Depuis la 0.2.2 (détection des vidéos, section 7.17), `probe` et `video` portent aussi `headers` (`Referer`, `User-Agent`, `Cookie` de la page), recopiés dans `media.probe` et `task.add`. Un message reçu fait au plus 24 Mio (un `.torrent` de 16 Mio en base64) ; une réponse de plus de 1 Mio, que le navigateur refuserait, devient le refus `REPLY_TOO_LARGE`.
  - Un champ `id` est renvoyé tel quel. Refus : `{"ok": false, "code", "message"}`, `code` étant celui du moteur, ou `ENGINE_UNAVAILABLE`, `BAD_MESSAGE`, `UNKNOWN_TYPE`.
- **Déclaration aux navigateurs** :
  - Windows (installateur) : clés `HKCU\Software\Google\Chrome\NativeMessagingHosts\org.aurodownloader.relay`, `…\Microsoft\Edge\…` et `…\Mozilla\…`, vers `relay-chromium.json` et `relay-firefox.json` du dossier du programme ; retirées à la désinstallation si elles désignent ce dossier.
  - Linux (`.deb`) : `/etc/opt/chrome/`, `/etc/chromium/`, `/etc/opt/edge/native-messaging-hosts/` et `/usr/lib/mozilla/native-messaging-hosts/`. L'AppImage ne déclare rien : son chemin change à chaque lancement.
  - Identifiants admis : `chrome-extension://blpdooihcodaljmhaldncnkgchpaaheo/` (clé publique inscrite dans le manifeste de l'extension ; un identifiant de boutique s'y ajoutera) et `extension@aurodownloader.org` (Firefox).
- **Distribution de l'extension** (décisions de l'utilisateur du 2026-12-02 ; l'extension n'est pas dans les boutiques des navigateurs) :
  - **Installée avec l'application de bureau** : `bundle.ps1` et `bundle.sh` copient `extension/` sans ses tests dans `apps/desktop/target/extensions/AuroDownloader`, avec `extensions-readme.txt` en `README.txt` (mode d'emploi en français et en anglais) ; `tauri.bundle.json` en fait le dossier `extensions` des ressources de l'installation (Windows : dossier du programme, par défaut `%LOCALAPPDATA%\AuroDownloader\extensions` ; `.deb` : `/usr/lib/AuroDownloader/extensions`). Chrome et Edge la chargent non empaquetée depuis ce dossier (mode développeur) : l'identifiant reste celui de la clé du manifeste, quel que soit le dossier, et l'extension suit les mises à jour de l'application. Un navigateur n'accepte pas qu'un installateur y ajoute lui-même une extension hors de sa boutique : le chargement reste à l'utilisateur. La désinstallation efface le dossier ; le navigateur montre alors l'extension en erreur.
  - **Options › Général, « Ouvrir le dossier des extensions »** : commande `open_extensions` du bureau, rubrique montrée quand le dossier existe (`files::extensions_dir`, champ `extensions` d'`app_info`) ; jamais sous une AppImage, montée dans un dossier temporaire qui change à chaque lancement (le navigateur perdrait l'extension), ni pour une construction sans paquet.
  - **Publication** : chaque publication joint `AuroDownloader_<version>_extension.zip` (l'extension sans ses tests) et, quand les secrets d'addons.mozilla.org existent (`AMO_JWT_ISSUER`, `AMO_JWT_SECRET`, créés par l'utilisateur), `AuroDownloader_<version>_firefox.xpi`, signée par Mozilla en distribution hors catalogue (`web-ext sign --channel unlisted`, travail `extension` de `release.yml`, avant les installateurs) ; les installateurs la gardent alors sous `extensions/AuroDownloader-firefox.xpi`, que Firefox installe durablement (« Installer un module depuis un fichier… »). Sans signature, Firefox ne la charge que temporairement. Une signature refusée ou trop longue (30 min) n'arrête pas la publication : avertie, sans `.xpi`. Pas encore d'adresse de mise à jour (`update_url`) : un `.xpi` installé ne suit pas les mises à jour de l'application.
  - **Contrôle par Mozilla** : `web-ext lint` (addons-linter) dans la CI, qui échoue sur une erreur. Le manifeste déclare `data_collection_permissions` à `none`, exigé par addons.mozilla.org depuis novembre 2025 : l'extension ne transmet rien hors de la machine, seulement au relais local ; Firefox 128 à 139 ignore la clé (avertissement du contrôle, sans effet). Outil : `scripts/web-ext` (section 8.3).
- **Extension** (`extension/`, Manifest V3, un seul manifeste pour les trois navigateurs) :
  - Elle observe les téléchargements créés par le navigateur. Elle capture par défaut tout ce qui dépasse 1 Mio ; une taille inconnue est capturée. Restent au navigateur : les adresses non HTTP (`blob:`, `data:`), la navigation privée (sauf réglage), les sites exclus et leurs sous-domaines, les sites protégés par les navigateurs (domaines restreints de Firefox : `addons.mozilla.org`, `accounts.firefox.com`, `support.mozilla.org`… ; boutiques de Chrome et d'Edge), dont la session ne se transmet pas, reconnus à l'adresse, avant ou après redirection, et à la page d'origine (`decide.js`, `PROTECTED_SITES`, décision du 2026-12-11), un téléchargement qui suit de moins de 3 s un clic avec la touche Alt, et ce que le filtre par type écarte.
  - Filtre par type (décision de l'utilisateur du 2026-12-02) : « Tous les types » (par défaut), « Seulement les types choisis » ou « Tous sauf les types choisis » ; types choisis parmi les catégories de l'application de bureau (Archives, Documents, Images, Musique, Programmes, Vidéos : extensions recopiées de `ui/src/model.js`, comparées par les tests) et des extensions écrites (`tar.gz` compris). Le type se lit sur le nom que le navigateur a choisi ; Chrome et Edge ne le fixent qu'après la création du téléchargement : l'extension l'attend 3 s au plus (`downloads.onChanged`, `downloads.search`), le téléchargement du navigateur continuant pendant ce temps. Sans nom, le dernier élément du chemin de l'adresse, puis le type annoncé par le serveur (`video/*`, `application/zip`…) s'il n'est pas reconnu. Un type inconnu reste au navigateur avec « Seulement », et part avec « Tous sauf ». Le filtre s'applique après la taille minimale ; il ne touche ni aux fichiers `.torrent`, ni aux liens magnet, ni au menu contextuel.
  - Le téléchargement du navigateur n'est annulé et effacé qu'une fois l'ajout accepté par le moteur ; si le relais manque ou refuse, le navigateur le garde. Un badge sur l'icône le dit (« ✓ » ou « ! »), et les options montrent le dernier envoi.
  - Menu contextuel « Télécharger avec AuroDownloader » sur les liens, images, vidéos et sons, quels que soient les réglages.
  - Cookies et en-têtes de la page (étape 5, depuis le 2026-11-07) : avec l'adresse, l'extension transmet `Referer`, `User-Agent` et `Cookie`.
    - `Referer` : la page d'origine, comme le navigateur l'enverrait lui-même (politique `strict-origin-when-cross-origin`) : l'adresse entière vers la même origine, l'origine seule vers une autre, rien de HTTPS vers HTTP.
    - `Cookie` : les cookies du navigateur pour l'adresse (`cookies.getAll`, chemins les plus longs d'abord), pris dans le magasin du téléchargement (conteneur Firefox, navigation privée).
    - Permissions `cookies` et accès à tous les sites ; Firefox peut laisser ce dernier à accorder, depuis les options.
    - Une option coupe cet envoi (« Transmettre les cookies et la page d'origine », active par défaut).
    - Le moteur range `Cookie` dans le coffre du système (section 5.1) et l'efface quand la tâche est finie.
  - Options : capture oui ou non, taille minimale, types de fichiers, sites exclus, navigation privée, cookies ; vérification de la liaison avec le relais. « Aussi en navigation privée » vaut aussi pour les liens magnet cliqués dans une fenêtre privée : sans elle, ils suivent leur chemin habituel (audit W9, décision de l'utilisateur du 2026-11-23). Un téléchargement confié n'est effacé de la liste du navigateur que si son annulation a pris : un fichier que le navigateur a déjà fini y reste (audit W8).
  - **Torrents et vidéo** (phase 5, étape 5d, 2026-11-10 ; décisions de l'utilisateur : une fenêtre avec le choix de la qualité, le clic sur un lien magnet capté par une option active par défaut, le `.torrent` lu par l'extension) :
    - Lien magnet : un clic (bouton principal, sans touche de modification) sur un lien `magnet:?` d'une page est confié au moteur (`content.js`, puis l'arrière-plan), sans cookies ni page (le moteur les refuse pour un torrent). Avec Alt, l'option coupée, ou si AuroDownloader est injoignable (`RELAY_MISSING`, `ENGINE_UNAVAILABLE`), le lien suit son chemin habituel (programme associé du système) ; un refus du moteur (torrent déjà dans la liste, lien invalide) n'est que signalé (« ! » sur l'icône, « Dernier envoi » des options), décision de l'utilisateur après l'essai du 2026-11-10. Option « Confier les liens magnet à AuroDownloader », active par défaut. Le menu contextuel « Télécharger avec AuroDownloader » prend aussi les liens magnet.
    - Fichier `.torrent` : reconnu par son type (`application/x-bittorrent`), son nom ou le chemin de son adresse, quelle que soit la taille minimale, après les autres règles (sites exclus, Alt, navigation privée). Le téléchargement du navigateur est mis en pause ; l'extension lit le fichier elle-même (`fetch` avec les cookies du navigateur pour ce site), vérifie qu'il commence comme un dictionnaire bencode et fait au plus 16 Mio, puis l'envoie en base64 : le moteur en fait un torrent. Accepté, le téléchargement du navigateur est annulé et effacé (un `.torrent` déjà fini reste où le navigateur l'a mis) ; sinon il reprend.
    - Vidéo de la page : l'icône de l'extension ouvre une fenêtre (`popup.html`) qui décrit la page ouverte (`probe`) : titre, durée, qualités (les règles de l'application de bureau : « Meilleure qualité », chaque hauteur, « Son seul », avec une taille estimée), sous-titres par langue, non cochés. « Télécharger » l'ajoute dans le dossier du moteur. Messages nommés : outils absents (à installer depuis l'application), vidéo protégée (DRM ; flux chiffré aussi depuis la 0.2.2), aucune vidéo, AuroDownloader injoignable. Le menu contextuel « Télécharger la vidéo de cette page avec AuroDownloader » (page ou vidéo) l'ajoute en meilleure qualité, sans sous-titres. Les réglages s'ouvrent depuis la fenêtre. Permission `activeTab` ajoutée, pour lire l'adresse de l'onglet sous Firefox.
    - Les menus contextuels sont recréés à chaque démarrage de l'arrière-plan, pas seulement à l'installation (l'essai sous Edge a montré une extension mise à jour sans son entrée vidéo).
    - Essai réel fait par l'utilisateur le 2026-11-10 sous Edge (essais 10 à 17 de `docs/ESSAI-EXTENSION.md`, application installée mise à jour) : validé. Firefox et Chrome repasseront à la porte de la phase 5 (décision de l'utilisateur).
  - **Détection des vidéos** (version 0.2.2, décisions de l'utilisateur du 2026-12-08 ; détail en section 7.17) : permission `webRequest` (lecture seule, sans blocage) ; les flux vidéo lus dans un onglet (listes HLS et DASH, fichiers vidéo ou son d'au moins 1 Mio) sont comptés sur l'icône et proposés en tête de sa fenêtre, chacun décrit à la demande, avec le choix de la qualité ; « Analyser la page » garde la description de la page entière. Toute vidéo (flux repéré, page, menu contextuel) part avec les en-têtes de sa page (`Referer`, `User-Agent`, `Cookie`) si l'option des cookies est cochée. Option « Repérer les vidéos lues dans les onglets », active par défaut. Une vidéo protégée (DRM ou flux chiffré) est refusée par le moteur.
- **Pas encore** : cookies partitionnés (CHIPS) et posés pendant une redirection, bouton posé sur la vidéo dans la page (refusé le 2026-12-08 : rien n'est injecté dans les pages), cookies d'un hôte de diffusion autre que celui de la vidéo (section 7.17), magasin de cookies d'un conteneur Firefox ou de la navigation privée pour la lecture d'un `.torrent` (l'extension lit avec ceux du magasin par défaut), liens magnet ouverts par un script de la page plutôt que par un clic, publication dans les boutiques (Firefox n'installe une extension non signée que temporairement), Brave, Vivaldi et Opera (CCleaner Browser, autre navigateur Chromium, a passé les essais de la phase 3 le 2026-11-08 avec la même extension et le même relais). Un autre gestionnaire intégré au navigateur (IDM) peut intercepter un téléchargement avant l'extension.

### 4.6 Exécution et distribution

- **Bureau** : l'application démarre le moteur s'il n'est pas lancé et le laisse tourner dans la zone de notification ; démarrage avec la session en option. Un téléchargement ajouté par un autre client (extension, ligne de commande) fait apparaître la fenêtre au premier plan, même repliée dans la zone de notification (préférence de l'interface, activée par défaut, depuis le 2026-11-08) : l'utilisateur voit tout de suite que le téléchargement a été pris. De même, depuis le 2026-11-26 (décisions de l'utilisateur), un téléchargement qui attendait dans sa file et démarre (`task.stateChanged` de `queued` à `active` : place libérée, plage horaire ouverte, reprise demandée) fait apparaître la fenêtre, par une préférence à part (`showOnStart`, « Afficher la fenêtre au premier plan quand un téléchargement en file démarre », activée par défaut) ; pas une nouvelle tentative (`retry_wait` à `active`), ni pendant les 10 s qui suivent une connexion au moteur (`bridge::RESUME_GRACE` : au démarrage du moteur, à l'ouverture de la session, les téléchargements interrompus par son dernier arrêt repartent de la file) ; essai de l'interface validé par l'utilisateur le 2026-11-26 sur la variante d'essai : démarrage en file, case décochée, moteur arrêté puis relancé pendant un téléchargement).
- **Moteur** : binaire `aurod` (crate `crates/daemon`), sans interface. L'application de bureau le lance s'il ne tourne pas ; `auro` est le client en ligne de commande, et le lance de même, détaché de la console, avec son journal (`aurod.log`) à côté de sa base. `auro direct` exécute une tâche avec la bibliothèque du moteur, sans `aurod`, pour les bancs et le dépannage.
- **Application de bureau, torrents** (phase 5, étape 5b, 2026-11-09 ; décisions de l'utilisateur : association en option désactivée par défaut, choix des fichiers dans les Propriétés) ; essai de l'interface fait par l'utilisateur le même jour sur la variante d'essai (netinst Debian glissé sur la fenêtre, Propriétés, rubrique BitTorrent, suppression), validé :
  - **Ajout** : la boîte « Ajouter » prend des liens magnet et des fichiers `.torrent` choisis ou glissés sur la fenêtre (lus par l'application, 16 Mio au plus, envoyés en base64). Un lien magnet ou un `.torrent` donné à l'application (« Ouvrir avec… », association, relance) préremplit la boîte, que l'utilisateur confirme : rien n'est ajouté d'office. Pas d'empreinte pour un torrent.
  - **Liste** : l'état « Partage » donne le ratio, la colonne Débit l'envoi ; un torrent en file sans son interface réseau est « En attente de l'interface réseau ».
  - **Propriétés** : pairs, octets envoyés et ratio ; fichiers du torrent avec des cases à cocher (`task.setFiles`) dès que les métadonnées sont connues ; « Arrêter le partage » termine la tâche. Ni « Déplacer/Renommer », ni « Actualiser l'adresse », ni empreinte pour un torrent.
  - **Partage et suppression** : un torrent qui partage a ses fichiers complets ; « Annuler le téléchargement » n'est pas proposé pendant le partage, et « Supprimer » ne retire ses fichiers que si la case « Supprimer aussi les fichiers terminés » est cochée, comme pour un téléchargement terminé (sinon ils auraient été effacés).
  - **Options, rubrique BitTorrent** : partage jusqu'à un ratio (0 : ne pas partager ; 0,5, 1, 2, 3, ou sans limite), limite d'envoi, interface réseau choisie dans la liste de `torrent.interfaces`, avec son état, UPnP, et l'association.
  - **Association** (désactivée par défaut) : AuroDownloader devient le programme de l'utilisateur pour les liens magnet et les `.torrent`, en gardant le précédent, rétabli quand l'option est décochée. Windows : clés de `HKCU\Software\Classes`, précédent sous `HKCU\Software\AuroDownloader\Associations` ; un choix fait dans les paramètres de Windows passe avant. Linux : `mimeapps.list` de l'utilisateur et une entrée de bureau cachée (`aurodownloader-liens.desktop`). La désinstallation Windows la retire (`aurodownloader --unregister-links`), pas une mise à jour ; sous Linux, la désinstallation du paquet ne la retire pas.
  - La page suit aussi les notifications numérotées `engine.torrentInterface`, `media.tools` et `engine.warning` (hors `EVENTS_LOST`) : avant, elle y voyait un trou de révision et rechargeait tout l'instantané.
- **Application de bureau, vidéo** (phase 5, étape 5c, 2026-11-09 ; décisions de l'utilisateur : une boîte « Vidéo » à part, une liste de qualités simple avec le détail de tous les formats) ; essai de l'interface fait par l'utilisateur le même jour sur la variante d'essai (outils installés depuis la boîte, vidéo Framatube avec son sous-titre anglais), validé :
  - **Boîte « Ajouter une vidéo »** (bouton « Vidéo », présent si le moteur annonce la capacité `media`) : adresse de la page, « Analyser » (`media.probe`), puis titre, durée et site ; qualité : « Meilleure qualité » (sélecteur du moteur), chaque hauteur d'image (`bv*[height<=H]+ba/b[height<=H]`) et « Son seul » (`ba`), avec une taille estimée (image et meilleur son) ; « Tous les formats » montre le tableau des formats, dont un se choisit précisément (une image seule reçoit le meilleur son, `<id>+ba`) ; conteneur ; sous-titres cochés par langue (noms des langues dans celle de l'interface). Les formats protégés (DRM) sont montrés grisés, jamais choisis ; une vidéo entièrement protégée n'est pas proposée. Une adresse changée après l'analyse est analysée de nouveau avant l'ajout.
  - **Outils** : sans yt-dlp ni ffmpeg, la boîte dit pourquoi et propose de les installer (sources, vérification, près de 400 Mo installés) ; l'installation ne part que sur ce clic, qui vaut accord (section 7.17), puis la page est analysée. Les Options ont une rubrique « Vidéo » : versions et origine des outils, installation ou réinstallation, et la mise à jour automatique de yt-dlp (`media.autoUpdate`).
  - **Suivi** : l'état « Finition » pendant l'assemblage ; un avertissement `SUBTITLES_MISSING` ou `YTDLP_UPDATE_FAILED` s'affiche dans la barre d'erreur, `YTDLP_UPDATED` est seulement annoncé aux lecteurs d'écran. Codes `TOOLS_MISSING` et `MERGE_FAILED` nommés.
  - **Propriétés** : l'adresse est celle de la page ; ni « Déplacer/Renommer », ni « Actualiser l'adresse », ni empreinte pour une vidéo, ce que le moteur refuse aussi désormais (section 6.5).
- **Application de bureau, miroirs** (phase 6, étape 1c, 2026-11-11 ; décisions de l'utilisateur : pas de retrait d'un miroir pour l'instant, source de chaque segment montrée) ; essai de l'interface fait par l'utilisateur le même jour sur la variante d'essai (image d'installation Debian 13.7 sur trois miroirs officiels et un faux, l'image ARM, écarté ; miroir ajouté depuis les Propriétés, refus dans « Ajouter »), validé :
  - **Ajout** : la boîte « Ajouter » a un champ « Miroirs (facultatif) », un par ligne, pour une seule adresse HTTP (refusé avec plusieurs adresses, un lien magnet ou un `.torrent`, une adresse qui n'est pas `http(s)://`, une adresse donnée deux fois, plus de 16 sources). Les miroirs partent avec la référence dans `sources[]` de `task.add`.
  - **Propriétés** : section « Sources » quand la tâche en a plusieurs : « Principale » ou « Miroir N » (rang), adresse, état (« À vérifier », « Bonne », « Lente », « Écartée », avec la raison d'un refus ou du dernier échec, texte du moteur) et débit moyen. Champ « Ajouter un miroir » (`task.addSource`) pour un fichier HTTP pas encore fini ni annulé ; un refus du moteur s'affiche dans la barre d'erreur. Le tableau « Segments et connexions » gagne une colonne « Source » (`sourceId` des segments reçus), montrée seulement s'il y a plusieurs sources. Aucun retrait de miroir : le moteur écarte d'office les mauvais et ne donne plus de segments aux lents.
- **Application de bureau, analyse de liens** (phase 6, étape 2b, 2026-11-11 ; section 7.18) : bouton « Liens » (si le moteur annonce `linkscan`) et boîte « Analyser des liens ». Une seule adresse qui n'a pas l'air d'un fichier est une page lue par le moteur ; tout autre contenu est un texte dont on relève les adresses ; « Importer une liste (texte, CSV)… » lit un fichier choisi (4 Mio au plus, toute extension) et l'analyse comme un texte. Filtres (extensions, taille minimale et maximale, expression régulière sur l'adresse, « Montrer aussi les pages et les liens sans extension ») appliqués à chaque frappe ; tailles lues par lots de 50, 500 au plus par analyse ; cases à cocher, « Tout cocher » et « Tout décocher » sur les liens montrés ; 1 000 lignes affichées au plus, tous les liens cochés ajoutés (`task.addBatch`, 1 000 par appel) dans le dossier des téléchargements. Les liens refusés restent dans la boîte, seuls cochés, avec la raison du premier refus.
- **Application de bureau, Metalink** (phase 6, étape 1d, 2026-11-11 ; essai de l'interface fait par l'utilisateur le même jour sur la variante d'essai, validé : Metalink local de plusieurs fichiers avec choix et fichiers écartés, refus d'une empreinte ou d'un miroir à côté, Metalink openSUSE par son adresse, formats 4 et 3) : la boîte « Ajouter » prend des fichiers `.meta4` et `.metalink` choisis, glissés sur la fenêtre ou ouverts avec l'application (« Ouvrir avec… », pas d'association), et des adresses de Metalink collées parmi les adresses. Chaque Metalink montre ses fichiers à cocher (tous cochés) et ceux que le moteur écarte, avec la raison ; une adresse de Metalink est lue d'abord, et revient dans la boîte pour le choix si elle décrit plusieurs fichiers ou en écarte. Ni empreinte ni miroir à donner à côté d'un Metalink. Un fichier refusé laisse son Metalink dans la boîte, ce fichier seul coché.
- **Ligne de commande, torrents et vidéo** (phase 5, étape 5a, 2026-11-09 ; décisions de l'utilisateur : groupe `auro video`, commande générique `auro config`) :
  - `auro add` et `auro get` prennent aussi un lien magnet ou un fichier `.torrent` local (envoyé en base64, 16 Mio au plus) ; `auro files <tâche> [--select 0,2-4]` montre les fichiers d'un torrent et choisit ceux à télécharger ; `auro limit --upload` règle la limite d'envoi.
  - `auro video tools [--install [--force]]` montre ou installe yt-dlp et ffmpeg (la commande vaut accord de l'utilisateur) ; `auro video info <page>` décrit la page (formats, sous-titres) ; `auro video add` et `auro video get <page> [-f format] [--container] [--subs fr,en]` ajoutent une vidéo, `get` la suivant jusqu'au bout.
  - `auro config [clé] [valeur]` lit et change tous les réglages du protocole ; la valeur est tapée (`true`, `oui`, un nombre, `none` pour retirer la valeur, sinon un texte), le moteur vérifie le type attendu.
  - Le suivi (`get`, `watch`) compte la fusion d'une vidéo dans le téléchargement, s'arrête au partage d'un torrent (reçu en entier), montre les pairs et l'envoi d'un torrent, et dit les sous-titres manquants. `auro list` marque les torrents et les vidéos.
  - **Codes de sortie** (audit C12, 2026-11-24) : 0 tout fait ; 1 erreur, ou une partie refusée (fichier d'un Metalink refusé à l'ajout, les autres ajoutés et suivis) ; 2 usage (clap) ; 130 suivi arrêté par Ctrl-C (`get` met ses tâches en pause, `watch` arrête seulement de suivre). Une adresse affichée perd son nom et son mot de passe (C11). `watch` refuse un identifiant inconnu et cesse de suivre une tâche retirée (C9) ; `engine start` sur un point d'accès d'essai sans `--db` est refusé sans attendre `aurod` (C7).
  - **Pages de manuel** (phase 7, étape 9a, décision de l'utilisateur du 2026-11-18) : `docs/man`, une par commande et sous-commande (`auro.1`, `auro-add.1`, `auro-engine-start.1`…, `aurod.1`), faites depuis les définitions de clap par `clap_mangen`, en français comme l'aide (`-h`, `--help` et `-V` en français aussi), sans numéro de version ; un test d'`auro` et d'`aurod` échoue si elles ne correspondent plus aux commandes (`AURO_UPDATE_MAN=1` les refait). Le paquet `.deb` les installe sous `/usr/share/man/man1` (`tauri.bundle.json`, liste vérifiée par le même test).
- **Guide de l'utilisateur** (phase 7, étapes 9c et 9d, décisions de l'utilisateur du 2026-11-18) : `docs/guide/fr` et `docs/guide/en`, en Markdown, un fichier par sujet, numérotés et de même structure dans les deux langues ; copie dans l'application (hors ligne) : `ui/src/guide/<langue>.html`, fragment sans script fait par `scripts/guide.mjs` (texte échappé ; un lien vers un autre fichier du guide devient une ancre interne, un lien hors du guide devient du texte suivi de son adresse : la page ne quitte jamais l'application), ouvert par la boîte « Guide » (F1, Options › À propos ; depuis le 2026-11-26, décision de l'utilisateur, bouton « Aide » de la barre d'outils, après « Options » : menu Guide de l'utilisateur, Raccourcis clavier (section du chapitre 13, qui prend le focus), À propos (rubrique des Options) ; dans la boîte, « Rechercher dans le guide… » (sans casse ni accents, résultats surlignés, ▲ ▼, Entrée, Maj+Entrée, F3, Ctrl+F, nombre de résultats annoncé) et « Imprimer… » (tout le guide, seule partie de la page imprimée ; par la fenêtre de l'application, `print_page`, WebKitGTK n'imprimant pas par `window.print`)) dans la langue de la page, servi aussi par le moteur à la page distante. Depuis le 2026-11-26 (décisions de l'utilisateur), toutes les boîtes de la page se déplacent en glissant leur titre (`aria-labelledby`), ou par Alt+flèches (pas de 24 px ; Alt+Début : au centre) ; le décalage reste sur la boîte (`data-offset`, propriété `translate`) jusqu'à la fermeture de l'application, borné pour que 80 px restent à l'écran ; écart au critère 2.5.7 noté dans `docs/ACCESSIBILITE.md`. Essais de l'interface validés par l'utilisateur le 2026-11-26 sur la variante d'essai : menu « Aide », recherche et impression du guide (aperçu limité au guide), boîtes déplaçables (glisser, bords, position gardée, Alt+flèches, Alt+Début). Les tests de `scripts/tests` vérifient liens, ancres, structure des deux langues et copies à jour. Captures d'écran faites par l'utilisateur sur la variante d'essai (étape 9e). README en anglais, `README.fr.md` en français.
- **Sans interface** : `aurod`, le moteur seul, sert un NAS ou un serveur, avec une image Docker et une unité `systemd` utilisateur (phase 8, étape 6) ; l'interface web est servie par le moteur lui-même quand l'accès à distance est activé (section 7.19). L'option `--headless` prévue d'abord n'existe pas : `aurod` n'a jamais de fenêtre (décision de l'utilisateur du 2026-12-04). Archive pour serveur (étape 6b, décisions de l'utilisateur du 2026-12-05) : `AuroDownloader-server_<version>_linux_<x86_64|aarch64>.tar.gz`, jointe à chaque publication et à `SHA256SUMS`, faite par `packaging/linux/archive.sh` : `aurod` et `auro` **statiques** (cibles `*-unknown-linux-musl`, ni bibliothèque requise ni interpréteur, vérifié par `readelf` ; allocateur `mimalloc` à la place de celui de musl, trop coûteux en processeur avec beaucoup de connexions chiffrées : `docs/MESURES.md`, 2026-12-05), pour toute distribution et tout NAS quelle que soit leur glibc ; le service `systemd` de l'utilisateur `aurod.service` (même base et même point d'accès que l'application et la CLI ; relances bornées à 5 en 5 minutes, une clé du coffre fausse empêchant le démarrage ; clé du coffre par une ligne `Environment=AURO_VAULT_KEY_FILE=…` commentée, section 5.1) ; `install.sh` (sans root : binaires dans `~/.local/bin` ou `--prefix`, pages de manuel, service installé, activé et démarré, `--no-service`, `--uninstall` qui garde base, téléchargements et clé ; binaires remplacés par renommage, service redémarré ; un moteur lancé hors du service est signalé au lieu d'en démarrer un second ; `loginctl enable-linger` conseillé) ; pages de manuel, `LICENSE`, `README.txt` et `LISEZMOI.txt`. Le paquet `.deb` installe aussi `aurod.service`, désactivé, sous `/usr/lib/systemd/user` (`ExecStart=/usr/bin/aurod`) ; celui de `install.sh`, sous `~/.config/systemd/user`, a la priorité. La CI construit l'archive des deux architectures à chaque envoi et l'essaie (installation sans service, moteur démarré puis arrêté, désinstallation). Image Docker (étape 6c, décisions de l'utilisateur du 2026-12-05) : `Dockerfile` à la racine du dépôt, en deux étapes : les mêmes binaires statiques que l'archive, faits par `archive.sh` pour l'architecture de la machine, puis `debian:stable-slim` avec `ca-certificates` (racines de HTTPS) et `tini` (signaux), Debian plutôt qu'Alpine pour que le yt-dlp téléchargé (binaire glibc) y tourne. Volumes `/data` (base, journaux, certificat, coffre, outils de la vidéo, sous `/data/aurodownloader`) et `/downloads` ; port 7380, publié du même numéro des deux côtés (l'accès à distance vérifie le port de l'en-tête `Host`). Démarrage (`packaging/docker/entrypoint.sh`) : en root le temps de régler l'utilisateur `PUID`:`PGID` (1000 par défaut, jamais 0 ni l'un ni l'autre ; sans pouvoir reprendre de droits, `setpriv --no-new-privs`, audit S3 de la porte de la phase 8), propriétaire de `/data` (refait si l'un change ; `/downloads` jamais changé, sauf un volume neuf vide), puis moteur démarré le temps d'appliquer par la CLI le dossier `/downloads`, `AURO_HOSTS` et `AURO_LISTEN` (`off` coupe l'accès à distance), à chaque démarrage, et enfin `aurod` au premier plan sous cet utilisateur ; sans `AURO_VAULT_KEY_FILE` (secret de Docker dans l'exemple), il prévient que les secrets restent en mémoire. `docker exec … auro …` passe à l'utilisateur du moteur (`packaging/docker/auro`), dans le dossier courant `/downloads` (où `auro add` télécharge sans `-o`) ; `/data` et `/downloads` restent à root dans l'image, pour qu'un volume neuf soit rendu à `PUID`. État de santé : `auro remote status`. `compose.yaml` d'exemple ; la CI construit l'image sur les deux architectures et l'essaie (santé, jeton, page en TLS, nom refusé, arrêt propre), sans la publier.
- **Windows** : installateur signé et version portable.
- **Linux** : AppImage et paquet `.deb` ; Flatpak à étudier, car son bac à sable complique la messagerie native avec le navigateur.
- **Premiers paquets** (décisions du 2026-11-07, phase 2), construits par `apps/desktop/bundle.ps1` et `bundle.sh` ; non signés, la signature vient avec la version 1 (phase 7) :
  - Windows : installateur NSIS seul (le MSI, qui s'installe pour toute la machine, viendra avec la version 1), pour l'utilisateur courant, sans élévation. Dossier par défaut : `%LOCALAPPDATA%\AuroDownloader`, choix du modèle de Tauri ; c'est aussi le dossier des données du moteur, et chacun n'y touche qu'à ses propres fichiers.
  - Linux : `.deb` et AppImage.
  - Contenu : l'application, `aurod` et `auro`, côte à côte ; l'application lance le `aurod` voisin. Depuis le 2026-12-02, aussi le dossier `extensions` (extension de navigateur, section 4.5).
  - Avant d'installer, de mettre à jour ou de désinstaller : l'application est fermée (sinon elle relancerait le moteur), puis le moteur arrêté proprement (`auro engine stop`) ; il n'est forcé que s'il tourne encore depuis le dossier du programme.
  - Désinstallation : la base, son journal et les préférences sont conservés ; une case « supprimer les données », décochée par défaut, les efface avec le cache de la page. Les fichiers téléchargés ne sont jamais touchés. Le démarrage avec la session est retiré.
- **Android** : F-Droid et APK signé.
- **Intégration continue, publication et mise à jour** (phase 7, étape 8 ; décisions de
  l'utilisateur du 2026-11-18). Dépôt GitHub public dès le départ, créé et poussé par
  l'utilisateur seul :
  - **CI**, à chaque envoi sur `main` et à chaque pull request, tout compris : Rust sous
    Windows et Linux (fmt, clippy, tests), application de bureau, tests de la page et de
    l'extension (Node), licences (`cargo deny`, deux espaces de travail), Android construit
    et tests instrumentés sur l'émulateur, ARM64 (Windows ARM64 et Linux aarch64) construit
    et testé sur les machines ARM natives de GitHub (`windows-11-arm`, `ubuntu-24.04-arm`),
    sans essai sur du matériel réel.
  - **Publication** : l'utilisateur pousse une étiquette `v0.x.y` ; la CI construit tous les
    paquets (NSIS Windows x64 et ARM64, `.deb` et AppImage x64 et aarch64, APK Android),
    fait signer les exécutables Windows par SignPath Foundation quand elle est configurée,
    signe les mises à jour et prépare un **brouillon** de publication GitHub, que
    l'utilisateur relit et publie.
  - **Signature Windows (Authenticode) facultative** (décision de l'utilisateur du
    2026-11-18, qui revient sur celle du 2026-11-12) : sans les secrets de SignPath, la
    publication se fait sans elle (avertissement de SmartScreen, « éditeur inconnu ») ; elle
    s'active d'elle-même quand SignPath Foundation a accepté le projet et que ses secrets
    existent. La signature des mises à jour (clé de Tauri) et celle de l'APK restent
    obligatoires. **Décision de l'utilisateur du 2026-11-26 : SignPath n'est pas retenue** ;
    les installateurs Windows sont publiés non signés, et l'utilisateur en est averti avant
    l'installation : notes de chaque publication (ajoutées par `release.yml` sans les secrets
    de SignPath, après `latest.json`), README et guide (chapitre « Installation »). Les
    étapes de SignPath restent dans le workflow, inactives sans ses secrets.
  - **Extension de navigateur** : `.zip`, et `.xpi` signé par Mozilla quand ses secrets
    existent, joints à chaque publication et gardés par les installateurs (section 4.5,
    2026-12-02).
  - **APK Android** : signé par la clé de l'utilisateur (créée par lui, gardée en secret
    GitHub), joint à chaque publication ; F-Droid et Play Store plus tard ; pas de mise à
    jour silencieuse (N-14).
  - **Mise à jour du bureau** : `latest.json` signé, joint à la dernière publication GitHub
    (`releases/latest/download/latest.json`), aucun autre serveur ; GitHub ne voit que
    l'adresse IP et la version demandée, aucune télémétrie. Vérifiée à chaque lancement,
    puis une fois par jour (décision de l'utilisateur du 2026-12-12 ; avant : au plus une
    fois par jour), proposée, installée seulement sur accord. Clé de signature créée par
    l'utilisateur sur sa machine (`cargo tauri signer generate`), jamais vue par Claude,
    gardée en secret GitHub ; la clé publique est dans `tauri.conf.json`. Windows et
    AppImage se mettent à jour sur accord ; le paquet `.deb` dit seulement qu'une version
    nouvelle existe, avec le lien de la publication.
  - **Mise en œuvre de la mise à jour (étape 8b, 2026-11-18)** : module `update` de
    l'application de bureau, greffon `tauri-plugin-updater` (2.14, Rust 1.90 depuis le 2026-11-26), seulement
    par les commandes `update_status`, `update_check`, `update_install`,
    `update_open_page` (aucune permission du greffon donnée à la page). Préférences
    `checkUpdates` (vraie par défaut), `lastUpdateCheck` (tenue par l'application seule,
    jamais par la page) et `updateNoticeShown`. Recherche de fond à chaque lancement,
    20 s après le démarrage, sans attendre un jour (une version repoussée par « Plus tard »
    est ainsi proposée de nouveau ; 2026-12-12), un échec retenté une fois 5 minutes plus
    tard ; puis toutes les trois heures, faite seulement si un jour a passé (horloge qui
    recule : refaite) ; aucune avant que l'avis du premier lancement ait été lu ; l'heure
    est notée même en cas d'échec. Une version trouvée avant que la page l'écoute lui est
    donnée par `update_status` à son chargement. Une version trouvée est
    proposée par la boîte « Nouvelle version » (notes de la publication montrées en texte,
    jamais en HTML), par-dessus les Options (« Rechercher maintenant ») ou à la fermeture de
    la boîte ouverte ; « Installer et redémarrer » (NSIS en mode passif, AppImage : le
    moteur lancé depuis l'ancienne image est arrêté après la vérification du paquet, et
    l'application ne le relance pas avant son redémarrage, audit C6 ; un échec garde la
    version proposée, audit C22) ou
    « Ouvrir la page de la version » (`.deb`). Avis du premier lancement, une fois, avec
    « Ne pas rechercher ». Type d'installation lu dans le binaire (`bundle_type` de Tauri) :
    une construction sans paquet (`cargo run`, variante d'essai) ne cherche jamais ; clé
    publique vide (avant que l'utilisateur la crée) : « non configurée », rien n'est cherché.
    Proxy : celui du système seulement (le proxy manuel du moteur, avec son mot de passe au
    coffre, ne sert pas à l'application). Essais : `AURO_UPDATE_KIND` (`install`,
    `notify`, `none`) et `AURO_UPDATE_ENDPOINT` ; la signature reste vérifiée avec la clé de
    la construction. La variante d'essai a une clé publique vide (`tauri.essai.json`) : même
    installée, elle ne se met jamais à jour.
  - **Mise en œuvre de la publication (étape 8c, 2026-11-18)** : `release.yml`
    (vérifications, puis Windows x64 et ARM64 par `bundle.ps1`, Linux amd64 et arm64 par
    `bundle.sh` sur Ubuntu 22.04 pour la glibc la plus ancienne, APK arm64 ; brouillon).
    Ordre des signatures d'un installateur Windows : Authenticode par SignPath d'abord (s'il
    est configuré, vérifiée ensuite), puis signature de la mise à jour (`tauri signer sign`)
    sur le fichier publié. `latest.json` fait par `scripts/latest-json.mjs` : une entrée
    par plateforme (`windows-x86_64`, `windows-aarch64`, `linux-x86_64`, `linux-aarch64`),
    publication refusée si un paquet ou sa signature manque ; un `.deb` trouve l'entrée de
    son architecture, pour l'avertissement seulement. Notes : message de l'étiquette
    annotée. Versions des cinq fichiers par `scripts/version.sh` (`versionCode` Android =
    majeur × 10000 + mineur × 100 + correctif). Procédure du mainteneur :
    `docs/PUBLICATION.md`. Jamais encore lancée sur GitHub.

## 5. Modèle de données

Tout l'état durable tient dans une base SQLite unique, dont le moteur est le seul écrivain. Elle contient 19 tables (14 à l'origine, plus `file_moves` et `site_logins` depuis le 2026-11-08, `remote_tokens`, `remote_sessions` et `name_claims` depuis le 2026-11-11) ; c'est elle qui rend possible la reprise après un arrêt brutal (N-04, N-05).

### 5.1 Conventions

- Mode WAL, clés étrangères activées, `synchronous = NORMAL`.
- Identifiants : UUID v7 en texte (triables par date de création), générés par le moteur.
- Dates : millisecondes Unix en UTC, entier.
- Tailles et débits : octets et octets par seconde, entiers de 64 bits.
- Les chemins sont stockés tels que le système les fournit ; sur Android, `dest_dir` peut être une URI du sélecteur de stockage.
- Aucun secret en base : mots de passe, jetons et cookies sensibles sont rangés dans le coffre du système (Gestionnaire d'identification sous Windows, Secret Service sous Linux, Keystore sous Android) ; la base ne garde qu'une référence.
  - Mise en œuvre (module `secrets`, depuis le 2026-11-07) : les en-têtes `Cookie`, `Authorization` et `Proxy-Authorization` d'une tâche vont au coffre ; `task_headers.secret_ref` en garde la référence. Depuis le 2026-11-08, les mots de passe des identifiants de sites aussi (`site_logins.secret_ref`, section 7.14).
  - Windows : identifiants génériques de l'utilisateur, gardés sur la machine (`CRED_PERSIST_LOCAL_MACHINE`), nommés `AuroDownloader:<espace>:<référence>:<n>` ; un secret de plus de 2 560 octets est réparti sur plusieurs.
  - Linux : élément de la collection par défaut, reconnu par ses attributs (`application`, `namespace`, `id`). Le moteur ne déverrouille jamais un trousseau : verrouillé, c'est une erreur temporaire. Sans Secret Service à la première utilisation (serveur sans session graphique, WSL), le moteur garde les secrets en mémoire, perdus à son arrêt, et le dit dans son journal. Décision du 2026-11-07, à confirmer.
  - Android : la mémoire, jusqu'au Keystore (phase 4).
  - Coffre en fichier (phase 8, étape 6a ; décisions de l'utilisateur du 2026-12-04), pour un serveur, un NAS ou un conteneur sans Secret Service : seulement si l'administrateur donne un fichier de clé (`aurod --vault-key FICHIER`, ou la variable `AURO_VAULT_KEY_FILE` : secret Docker, `LoadCredential` de `systemd`, fichier rangé hors des données), à la place du coffre du système. La clé (32 octets en base64) est créée par l'administrateur. Les secrets de la base vont, chiffrés par AES-256-GCM (aws-lc), dans un fichier à côté d'elle, de même nom avec l'extension `.vault`, réécrit en entier à chaque changement (fichier temporaire vidé sur disque, puis renommé) avec un nonce neuf ; l'ordre secret puis référence reste celui des autres coffres. Une clé illisible, ou qui n'ouvre pas le coffre existant : `aurod` refuse de démarrer, sans rien toucher. Sans clé : comme avant.
  - Chaque base a son espace de noms (`vault.namespace`) : un moteur d'essai ne touche pas aux secrets du moteur réel.
  - Ordre : le secret est écrit avant sa référence, et la référence effacée avant le secret ; au démarrage, le moteur efface les secrets de son espace sans référence en base (arrêt brutal entre les deux).
  - Fin de vie : les secrets d'une tâche sont effacés quand elle se termine (`completed`) ou quand elle est retirée. Une tâche annulée garde les siens jusqu'à son retrait.
  - Mot de passe écrit dans une adresse (audit B2 de la 0.2.0 ; décisions de l'utilisateur du 2026-12-07, version 0.2.1) : seule l'adresse d'un téléchargement direct en accepte un. En `https://`, `ftp(s)://` ou `sftp://`, l'ajout le sort de l'adresse et le range au coffre comme en-tête `Authorization` de la tâche (un en-tête déjà donné passe avant). En `http://`, il partirait en clair : l'adresse est refusée. Partout ailleurs (miroirs, « Actualiser l'adresse », page d'une vidéo, copie de site, projets, flux, Metalink, liens analysés, plugins), une adresse au mot de passe est refusée par le contrôle commun (`net::parse_url`) : les identifiants de sites (section 7.14) le remplacent. Les bases d'avant la 0.2.1 sont nettoyées au démarrage du moteur (`store::url_passwords`) : le mot de passe de l'adresse de référence d'une tâche non finie passe au coffre, comme à l'ajout ; tous les autres sont retirés (sources, bibliothèque, vidéos, copies de sites, projets, page d'un plugin). La bibliothèque n'en garde jamais (`history::origin`).
  - Un secret absent du coffre au départ d'une tâche (coffre en mémoire après un redémarrage) : l'en-tête n'est pas envoyé, et le serveur dira s'il en avait besoin. Un coffre qui ne répond pas : échec temporaire `SECRET_UNAVAILABLE` (section 6.8).

### 5.2 Configuration, files et planification

```sql
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
PRAGMA synchronous = NORMAL;

CREATE TABLE schema_migrations (
  version    INTEGER PRIMARY KEY,
  applied_at INTEGER NOT NULL
);

CREATE TABLE settings (
  key        TEXT PRIMARY KEY,
  value_json TEXT NOT NULL,
  updated_at INTEGER NOT NULL
);
-- Clés en usage : "limits.downloadBps" (F-15) ; "downloads.dir" (depuis le 2026-11-07) :
-- dossier des ajouts sans destDir, chemin absolu ou null (dossier « Téléchargements »
-- du système) ; "vault.namespace" (depuis le 2026-11-07, interne, absent de
-- settings.get) : espace de noms des secrets de cette base dans le coffre (section 5.1) ;
-- "downloads.preallocate" (depuis le 2026-11-08) : réserver la place des fichiers au
-- départ, booléen, vrai s'il est absent (section 7.6 bis) ;
-- "downloads.neighborChecksum" (depuis le 2026-11-08) : chercher l'empreinte d'un fichier
-- dans ses fichiers voisins, booléen, vrai s'il est absent (section 7.9).

CREATE TABLE schedules (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  rules_json TEXT NOT NULL,   -- plages horaires, jours, action de fin
  enabled    INTEGER NOT NULL DEFAULT 1
);
-- rules_json (depuis le 2026-11-07, format du protocole, section 7.11) :
--   {"windows": [{"days": [1,2,3,4,5], "start": "23:00", "end": "07:00"}],
--    "onDone": "none" | "sleep" | "shutdown"}

CREATE TABLE queues (
  id              TEXT PRIMARY KEY,
  name            TEXT NOT NULL UNIQUE,
  position        INTEGER NOT NULL,
  max_active      INTEGER NOT NULL DEFAULT 3 CHECK (max_active >= 1),
  speed_limit_bps INTEGER CHECK (speed_limit_bps IS NULL OR speed_limit_bps > 0),
  schedule_id     TEXT REFERENCES schedules(id) ON DELETE SET NULL,
  created_at      INTEGER NOT NULL
);

CREATE TABLE rules (            -- rangement et renommage
  id           TEXT PRIMARY KEY,
  position     INTEGER NOT NULL,
  enabled      INTEGER NOT NULL DEFAULT 1,
  match_json   TEXT NOT NULL,   -- type, domaine, expression régulière
  actions_json TEXT NOT NULL    -- dossier cible, modèle de nom, commande
);
```

### 5.3 Tâches, sources et segments

```sql
CREATE TABLE tasks (
  id              TEXT PRIMARY KEY,
  queue_id        TEXT NOT NULL REFERENCES queues(id),
  kind            TEXT NOT NULL CHECK (kind IN ('http','ftp','torrent','media')),
  state           TEXT NOT NULL CHECK (state IN ('queued','active','paused','retry_wait',
                    'verifying','post_processing','seeding','completed','failed','cancelled')),
  priority        INTEGER NOT NULL DEFAULT 0,
  position        INTEGER NOT NULL,
  display_name    TEXT NOT NULL,
  dest_dir        TEXT NOT NULL,
  file_name       TEXT,
  total_bytes     INTEGER,            -- NULL tant que la taille est inconnue
  done_bytes      INTEGER NOT NULL DEFAULT 0,
  max_connections INTEGER CHECK (max_connections BETWEEN 1 AND 32),  -- NULL = automatique
  speed_limit_bps INTEGER,
  checksum_algo   TEXT CHECK (checksum_algo IN ('sha256','sha1','md5')),
  checksum_value  TEXT,
  checksum_source TEXT,          -- fichier voisin où le moteur a lu l'empreinte ; NULL : celle de
                                 -- l'utilisateur (section 7.9, migration 5, depuis le 2026-11-08)
  public_only     INTEGER NOT NULL DEFAULT 0 CHECK (public_only IN (0,1)),  -- ajoutée par jeton :
                                 -- réseau public seulement (section 7.19, migration 8)
  pause_reason    TEXT CHECK (pause_reason IN ('user','schedule','disk_full','network','file_changed')),
  error_code      TEXT,
  error_detail    TEXT,
  retry_count     INTEGER NOT NULL DEFAULT 0,
  next_retry_at   INTEGER,
  options_json    TEXT NOT NULL DEFAULT '{}',
  created_at      INTEGER NOT NULL,
  started_at      INTEGER,
  finished_at     INTEGER,
  updated_at      INTEGER NOT NULL
);
-- Migration 0002 (2026-11-07) : clé d'idempotence de task.add (section 6.1), unique
-- parmi les tâches présentes ; retirer la tâche la libère.
ALTER TABLE tasks ADD COLUMN idempotency_key TEXT;
CREATE UNIQUE INDEX tasks_idempotency_key ON tasks (idempotency_key)
    WHERE idempotency_key IS NOT NULL;
-- Migration 0003 (2026-11-08) : « Déplacer/Renommer » (section 7.12). Nom choisi par
-- l'utilisateur, que la préparation prend au lieu de celui du serveur ; NULL : celui du
-- serveur. Il survit au retéléchargement.
ALTER TABLE tasks ADD COLUMN requested_name TEXT;

CREATE TABLE sources (
  id             TEXT PRIMARY KEY,
  task_id        TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  url            TEXT NOT NULL,
  rank           INTEGER NOT NULL DEFAULT 0,   -- ordre de préférence
  state          TEXT NOT NULL DEFAULT 'unknown' CHECK (state IN ('unknown','ok','slow','failed')),
  accepts_ranges INTEGER CHECK (accepts_ranges IN (0,1)),
  etag           TEXT,
  last_modified  TEXT,
  content_length INTEGER,
  avg_bps        INTEGER,
  fail_count     INTEGER NOT NULL DEFAULT 0,
  last_error     TEXT,
  UNIQUE (task_id, url)
);

CREATE TABLE segments (
  task_id       TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  idx           INTEGER NOT NULL,             -- croît à chaque redécoupage, jamais réutilisé
  start_offset  INTEGER NOT NULL,
  end_offset    INTEGER NOT NULL,             -- inclus
  written_bytes INTEGER NOT NULL DEFAULT 0,
  state         TEXT NOT NULL CHECK (state IN ('pending','active','done','failed')),
  source_id     TEXT REFERENCES sources(id) ON DELETE SET NULL,
  attempts      INTEGER NOT NULL DEFAULT 0,
  hash          BLOB,                         -- empreinte du segment si elle est connue
  PRIMARY KEY (task_id, idx),
  CHECK (end_offset >= start_offset),
  CHECK (written_bytes <= end_offset - start_offset + 1)
);

-- Migration 0003 (2026-11-08) : journal d'un déplacement de fichier en cours (section
-- 7.12), écrit avant de toucher au disque ; repris au démarrage après un arrêt.
CREATE TABLE file_moves (
  task_id    TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
  from_path  TEXT NOT NULL,
  to_path    TEXT NOT NULL,
  temp_path  TEXT,              -- copie vers un autre volume, avant son renommage
  dest_dir   TEXT NOT NULL,     -- emplacement de la tâche une fois le fichier déplacé
  file_name  TEXT NOT NULL,
  phase      TEXT NOT NULL CHECK (phase IN ('moving', 'moved')),
  started_at INTEGER NOT NULL
);

-- Migration 0004 (2026-11-08) : identifiants de sites (section 7.14).
CREATE TABLE site_logins (
  id         TEXT PRIMARY KEY,
  site       TEXT NOT NULL UNIQUE,  -- [protocole://]hôte[:port][chemin], normalisé
  username   TEXT NOT NULL,
  secret_ref TEXT NOT NULL,         -- mot de passe, au coffre
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE task_headers (
  task_id    TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  name       TEXT NOT NULL,
  value      TEXT,
  secret_ref TEXT,                            -- référence au coffre du système
  PRIMARY KEY (task_id, name),
  CHECK ((value IS NULL) <> (secret_ref IS NULL))
);
```

### 5.4 Torrent, vidéo, historique et journal

```sql
CREATE TABLE task_files (          -- tâches à plusieurs fichiers (torrent, lot)
  task_id    TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  file_index INTEGER NOT NULL,
  path       TEXT NOT NULL,
  length     INTEGER NOT NULL,
  selected   INTEGER NOT NULL DEFAULT 1,
  done_bytes INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (task_id, file_index)
);

CREATE TABLE torrents (
  task_id           TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
  info_hash         TEXT NOT NULL,
  magnet            TEXT,
  metainfo          BLOB,
  uploaded_bytes    INTEGER NOT NULL DEFAULT 0,
  ratio_limit       REAL,
  seed_time_limit_s INTEGER
);

CREATE TABLE media_jobs (
  task_id         TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
  page_url        TEXT NOT NULL,
  extractor       TEXT,
  format_selector TEXT NOT NULL,
  merge_container TEXT,
  subtitles_json  TEXT
);

-- Migration 0006 (2026-11-09, section 7.17, étape 4c) : un flux direct d'une vidéo se
-- télécharge comme une tâche HTTP interne, rattachée à sa vidéo ; le planificateur ne la
-- lance jamais, les listes, les comptes et l'historique ne la montrent pas.
ALTER TABLE tasks ADD COLUMN parent_id TEXT REFERENCES tasks(id) ON DELETE CASCADE;
CREATE INDEX tasks_parent ON tasks(parent_id) WHERE parent_id IS NOT NULL;
-- Flux retenus d'une vidéo, dans l'ordre de la fusion. `child_id` : sa tâche HTTP interne
-- (flux direct) ; NULL pour un flux fragmenté (yt-dlp). `done` : fichier du flux complet
-- et vidé sur disque. `merge_container` de media_jobs devient le conteneur retenu.
CREATE TABLE media_streams (
  task_id   TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  position  INTEGER NOT NULL,
  format_id TEXT NOT NULL,
  protocol  TEXT NOT NULL,
  ext       TEXT NOT NULL,
  has_video INTEGER NOT NULL CHECK (has_video IN (0, 1)),
  has_audio INTEGER NOT NULL CHECK (has_audio IN (0, 1)),
  file_name TEXT NOT NULL,
  size      INTEGER,
  child_id  TEXT REFERENCES tasks(id) ON DELETE SET NULL,
  done      INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
  PRIMARY KEY (task_id, position)
);
-- Migration 0007 (2026-11-09, section 7.17, étape 4e, F-24) : un sous-titre est une ligne
-- de media_streams après les flux, avec sa langue ; téléchargé par une tâche HTTP interne
-- comme un flux direct, gardé à côté de la vidéo, jamais fusionné. NULL : flux à fusionner.
ALTER TABLE media_streams ADD COLUMN language TEXT;

CREATE TABLE history (              -- survit à la suppression de la tâche
  id          TEXT PRIMARY KEY,
  task_id     TEXT,
  display_name TEXT NOT NULL,
  final_path  TEXT,
  total_bytes INTEGER,
  source_host TEXT,
  final_state TEXT NOT NULL CHECK (final_state IN ('completed','failed','cancelled')),
  sha256      TEXT,
  finished_at INTEGER NOT NULL
);

CREATE TABLE event_log (
  id      INTEGER PRIMARY KEY AUTOINCREMENT,
  task_id TEXT,
  ts      INTEGER NOT NULL,
  level   TEXT NOT NULL CHECK (level IN ('debug','info','warn','error')),
  code    TEXT NOT NULL,
  message TEXT NOT NULL
);

-- Migration 0008 (2026-11-11, section 7.19, F-39) : jetons et sessions de l'interface
-- distante. Empreinte SHA-256 seulement, jamais le jeton ni la valeur du cookie.
CREATE TABLE remote_tokens (
  id           TEXT PRIMARY KEY,
  name         TEXT NOT NULL,
  scope        TEXT NOT NULL CHECK (scope IN ('read','add','control')),  -- jamais admin
  digest       BLOB NOT NULL UNIQUE,
  created_at   INTEGER NOT NULL,
  last_used_at INTEGER
);
CREATE TABLE remote_sessions (
  digest     BLOB PRIMARY KEY,
  token_id   TEXT NOT NULL REFERENCES remote_tokens (id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL,
  expires_at INTEGER NOT NULL
);
CREATE INDEX remote_sessions_by_token ON remote_sessions (token_id);

-- Migration 0009 (2026-11-11, section 5.6, règle 7) : noms réservés sur le disque, pas
-- encore enregistrés dans leur tâche ; effacés avec l'enregistrement, repris au démarrage.
CREATE TABLE name_claims (
  dir        TEXT NOT NULL,
  name       TEXT NOT NULL,
  kind       TEXT NOT NULL CHECK (kind IN ('part','dir','file')),
  task_id    TEXT NOT NULL,          -- sans clé étrangère : survit au retrait de la tâche
  created_at INTEGER NOT NULL,
  PRIMARY KEY (dir, name)
);
CREATE INDEX name_claims_by_task ON name_claims (task_id);

-- Migration 0010 (2026-11-12, section 7.20, F-41) : plugins d'hébergeurs installés ;
-- manifeste, empreinte SHA-256 du fichier (gardé sous plugins/<empreinte>.wasm à côté de
-- la base, revérifié à chaque chargement) et permissions acceptées (listes JSON).
CREATE TABLE plugins (
  id           TEXT PRIMARY KEY,
  name         TEXT NOT NULL,
  version      TEXT NOT NULL,
  author       TEXT,
  description  TEXT,
  digest       TEXT NOT NULL,
  sites        TEXT NOT NULL,
  fetch        TEXT NOT NULL,
  enabled      INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0, 1)),
  installed_at INTEGER NOT NULL
);
-- Tâche dont le lien vient d'un plugin : page d'origine et plugin, pour un lien neuf.
ALTER TABLE tasks ADD COLUMN plugin_page TEXT;
ALTER TABLE tasks ADD COLUMN plugin_id TEXT;

-- Migration 0011 (2026-11-16, section 7.21, F-32 et F-34) : règles de rangement. Nom
-- d'une règle ; tâche ajoutée sans dossier choisi : le dossier des téléchargements
-- d'alors, base des dossiers relatifs des règles (NULL : dossier choisi ou déplacé) ;
-- règle retenue à la préparation (sa commande de fin s'exécute à la fin).
ALTER TABLE rules ADD COLUMN name TEXT NOT NULL DEFAULT '';
ALTER TABLE tasks ADD COLUMN rule_base TEXT;
ALTER TABLE tasks ADD COLUMN rule_id TEXT;

-- Migration 0012 (2026-11-17, section 7.9, F-12) : empreintes de morceaux d'un Metalink,
-- mises bout à bout en hexadécimal ; tours de reprise depuis la dernière relance (3 au
-- plus) et morceaux retéléchargés en tout ; morceaux faux envoyés par une source (à 2,
-- elle est écartée pour sa tâche).
CREATE TABLE task_pieces (
  task_id TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
  algo    TEXT NOT NULL CHECK (algo IN ('sha256', 'sha1', 'md5')),
  length  INTEGER NOT NULL CHECK (length > 0),
  hashes  TEXT NOT NULL,
  rounds  INTEGER NOT NULL DEFAULT 0,
  redone  INTEGER NOT NULL DEFAULT 0
);
ALTER TABLE sources ADD COLUMN bad_pieces INTEGER NOT NULL DEFAULT 0;

-- Migration 0013 (2026-11-17, section 7.22, F-08) : FTP sans chiffrement permis pour un
-- site (« autoriser sans chiffrement ») ; faux par défaut : avec un mot de passe, TLS est
-- exigé.
ALTER TABLE site_logins ADD COLUMN allow_plain INTEGER NOT NULL DEFAULT 0
  CHECK (allow_plain IN (0, 1));

-- Migration 0014 (2026-11-17, section 7.22, F-08) : clés des serveurs SSH acceptées par
-- l'utilisateur, une par hôte et port (empreinte SHA-256 « SHA256:… ») ; identifiants de
-- site par fichier de clé privée (secret_ref : sa phrase de passe, vide permise).
CREATE TABLE ssh_host_keys (
  host        TEXT NOT NULL,
  port        INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
  algorithm   TEXT NOT NULL,
  fingerprint TEXT NOT NULL,
  accepted_at INTEGER NOT NULL,
  PRIMARY KEY (host, port)
);
ALTER TABLE site_logins ADD COLUMN key_path TEXT;

-- Migration 0015 (2026-11-23, section 8.1, audit T11) : la préparation a suivi une
-- redirection de HTTPS vers HTTP (le fichier arrive sans chiffrement) ; notée à chaque
-- préparation, remise à 0 par un retéléchargement.
ALTER TABLE tasks ADD COLUMN insecure_redirect INTEGER NOT NULL DEFAULT 0;

-- Migration 0016 (2026-11-24, section 7.17, audit V14 et V15) : durée d'une vidéo annoncée
-- par la page à chaque résolution (secondes) ; contrôle d'une fusion relancée.
ALTER TABLE media_jobs ADD COLUMN duration_s REAL;

-- Migration 0017 (2026-11-24, audit S9) : idx_segments_state retiré, aucune requête ne
-- choisissant les segments par leur état (la clé primaire couvre la tâche).
DROP INDEX IF EXISTS idx_segments_state;

-- Migration 0018 (2026-11-26, section 7.18 ter, F-43) : copie d'un site pour la navigation
-- hors ligne. La contrainte de tasks.kind reçoit 'site' : SQLite ne change pas une
-- contrainte CHECK, la table tasks est refaite selon la procédure en 12 étapes de SQLite
-- (clés étrangères coupées hors de la transaction, nouvelle table, copie, ancienne
-- effacée, nouvelle renommée, index refaits, PRAGMA foreign_key_check vide exigé avant la
-- validation, clés rétablies ; base copiée avant, comme pour toute migration). Seule
-- migration de ce genre : le lanceur des migrations en connaît la marque.
-- CHECK (kind IN ('http','ftp','torrent','media','site'))
-- Réglages et avancement d'une copie. phase : copy (exploration, pages et ressources),
-- files (fichiers cochés), links (réécriture, en post_processing), done. stop : raison de
-- la fin de l'exploration (finished, maxPages, maxBytes, maxItems). start_url : page de
-- départ après redirections, start_path son chemin copié (relatif au dossier de la tâche).
CREATE TABLE site_jobs (
  task_id       TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
  page_url      TEXT NOT NULL,
  start_url     TEXT,
  start_path    TEXT,
  depth         INTEGER NOT NULL CHECK (depth BETWEEN 1 AND 5),
  max_pages     INTEGER NOT NULL CHECK (max_pages BETWEEN 1 AND 2000),
  max_bytes     INTEGER NOT NULL CHECK (max_bytes > 0),
  exclude       TEXT,
  same_folder   INTEGER NOT NULL DEFAULT 0 CHECK (same_folder IN (0, 1)),
  ignore_robots INTEGER NOT NULL DEFAULT 0 CHECK (ignore_robots IN (0, 1)),
  phase         TEXT NOT NULL DEFAULT 'copy' CHECK (phase IN ('copy','files','links','done')),
  stop          TEXT
);
-- Éléments d'une copie, dans l'ordre de leur découverte. state : queued (à lire), fetched
-- (page ou style lu, brut dans son .part vidé sur disque, ses liens relevés : attend la
-- réécriture), done (nom final pris et vidé sur disque), failed (lien laissé en ligne ;
-- error : code de la section 6.8, ou TOO_BIG), skipped (limite atteinte avant sa lecture).
-- path : chemin pris, relatif au dossier de la tâche, parties séparées par '/' ; noté
-- dans la transaction qui libère sa réservation. final_url : adresse après redirections.
-- charset : encodage annoncé par l'en-tête Content-Type d'une page, écrit en
-- <meta charset> à la réécriture. child_id : tâche HTTP interne d'un fichier coché.
CREATE TABLE site_items (
  task_id   TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
  seq       INTEGER NOT NULL,
  url       TEXT NOT NULL,
  final_url TEXT,
  kind      TEXT NOT NULL CHECK (kind IN ('page','style','resource','file')),
  depth     INTEGER,
  state     TEXT NOT NULL DEFAULT 'queued'
              CHECK (state IN ('queued','fetched','done','failed','skipped')),
  path      TEXT,
  size      INTEGER,
  charset   TEXT,
  child_id  TEXT REFERENCES tasks(id) ON DELETE SET NULL,
  error     TEXT,
  PRIMARY KEY (task_id, seq),
  UNIQUE (task_id, url)
);
CREATE INDEX site_items_state ON site_items (task_id, state, seq);

-- Migration 0019 (2026-11-27, section 7.18 ter, décision de l'utilisateur après l'essai de
-- l'interface) : liens d'une copie laissés en ligne par choix, à part des échecs techniques.
-- state reçoit 'ignored' (error : sa raison, ROBOTS, EXCLUDED, OFFSITE, DEPTH, FOLDER,
-- NOT_TICKED, LIMIT, NOT_HTML, REDIRECTED ou TOO_BIG) ; les éléments failed NOT_HTML,
-- REDIRECTED et TOO_BIG d'avant y passent. site_items est refaite par le script lui-même
-- (aucune table ne la référence) :
--   CHECK (state IN ('queued','fetched','done','failed','skipped','ignored'))
-- 10 000 liens ignorés enregistrés au plus par copie (hors de la limite des 20 000
-- éléments) ; au-delà, seulement comptés :
ALTER TABLE site_jobs ADD COLUMN ignored_over INTEGER NOT NULL DEFAULT 0;

-- Migration 0020 (2026-11-27, section 7.18 quater, F-44) : projets enregistrés et
-- programmés, mise à jour d'une copie sur place.
-- Une copie : mode (copy, ou files : fichiers seuls, pages lues sans être gardées),
-- arborescence des fichiers en mode files, filtres d'un projet (filter_ext non NULL : les
-- fichiers sont pris pendant l'exploration ; extensions en minuscules séparées par des
-- virgules, vide : toutes), numéro du lancement.
ALTER TABLE site_jobs ADD COLUMN mode TEXT NOT NULL DEFAULT 'copy' CHECK (mode IN ('copy', 'files'));
ALTER TABLE site_jobs ADD COLUMN keep_tree INTEGER NOT NULL DEFAULT 1 CHECK (keep_tree IN (0, 1));
ALTER TABLE site_jobs ADD COLUMN filter_ext TEXT;
ALTER TABLE site_jobs ADD COLUMN filter_regex TEXT;
ALTER TABLE site_jobs ADD COLUMN filter_min INTEGER CHECK (filter_min >= 0);
ALTER TABLE site_jobs ADD COLUMN filter_max INTEGER CHECK (filter_max >= 0);
ALTER TABLE site_jobs ADD COLUMN run INTEGER NOT NULL DEFAULT 1 CHECK (run >= 1);
-- Un élément : validateurs de sa dernière copie (requêtes conditionnelles), dernier
-- lancement qui l'a vu (run) et dernier qui a écrit ses octets (fetched_run ; NULL :
-- jamais copié). Un élément du lancement en cours, fait sans avoir été réécrit, est
-- « inchangé » ; ceux d'un lancement précédent ne comptent pas, leurs fichiers restent.
ALTER TABLE site_items ADD COLUMN etag TEXT;
ALTER TABLE site_items ADD COLUMN last_modified TEXT;
ALTER TABLE site_items ADD COLUMN run INTEGER NOT NULL DEFAULT 1;
ALTER TABLE site_items ADD COLUMN fetched_run INTEGER;
-- Un projet : réglages de l'exploration, filtres, copie ou fichiers seuls, dossier (NULL :
-- celui des téléchargements du moteur), file, programme (schedule_time HH:MM, heure locale ;
-- schedule_days : bits 1, lundi, à 7, dimanche ; 0 : une seule fois ; schedule_time NULL :
-- à la main), prochain lancement, tâche (une par projet), dernier lancement et dernière
-- occurrence sautée. public_only : créé par une connexion à jeton.
CREATE TABLE projects (
  id              TEXT PRIMARY KEY,
  name            TEXT NOT NULL UNIQUE,
  page_url        TEXT NOT NULL,
  depth           INTEGER NOT NULL CHECK (depth BETWEEN 1 AND 5),
  max_pages       INTEGER NOT NULL CHECK (max_pages BETWEEN 1 AND 2000),
  exclude         TEXT,
  same_folder     INTEGER NOT NULL DEFAULT 0 CHECK (same_folder IN (0, 1)),
  ignore_robots   INTEGER NOT NULL DEFAULT 0 CHECK (ignore_robots IN (0, 1)),
  filter_ext      TEXT NOT NULL DEFAULT '',
  filter_regex    TEXT,
  filter_min      INTEGER CHECK (filter_min >= 0),
  filter_max      INTEGER CHECK (filter_max >= 0),
  copy_site       INTEGER NOT NULL DEFAULT 1 CHECK (copy_site IN (0, 1)),
  max_bytes       INTEGER NOT NULL CHECK (max_bytes > 0),
  keep_tree       INTEGER NOT NULL DEFAULT 1 CHECK (keep_tree IN (0, 1)),
  dest_dir        TEXT,
  queue_id        TEXT REFERENCES queues(id) ON DELETE SET NULL,
  schedule_time   TEXT,
  schedule_days   INTEGER NOT NULL DEFAULT 0 CHECK (schedule_days BETWEEN 0 AND 127),
  next_run_at     INTEGER,
  task_id         TEXT REFERENCES tasks(id) ON DELETE SET NULL,
  last_run_at     INTEGER,
  last_skipped_at INTEGER,
  public_only     INTEGER NOT NULL DEFAULT 0 CHECK (public_only IN (0, 1)),
  created_at      INTEGER NOT NULL,
  updated_at      INTEGER NOT NULL
);
CREATE INDEX projects_next_run ON projects (next_run_at) WHERE next_run_at IS NOT NULL;

-- Migration 0021 (2026-12-01, section 7.18 ter, audit du Grabber G2) : identifiants des
-- sites d'une copie. logins : 1, permis (copie du canal local) ; 0, jamais (copie ajoutée
-- par une connexion à jeton, même avec remote.allowPrivate ; ses fichiers cochés aussi).
-- Les copies d'avant limitées au réseau public passent à 0.
ALTER TABLE site_jobs ADD COLUMN logins INTEGER NOT NULL DEFAULT 1 CHECK (logins IN (0, 1));

-- Migration 0022 (2026-12-03, section 7.23, F-45) : l'historique devient la bibliothèque.
-- Adresse d'origine entière (source de rang le plus faible) et page source (page d'un
-- plugin, sinon Referer en clair), jamais dans les journaux ; note et tags de l'utilisateur.
-- Les entrées d'avant reprennent l'adresse et la page de leur tâche si elle est encore là.
ALTER TABLE history ADD COLUMN url TEXT;
ALTER TABLE history ADD COLUMN page_url TEXT;
ALTER TABLE history ADD COLUMN note TEXT;
CREATE TABLE history_tags (
  history_id TEXT NOT NULL REFERENCES history(id) ON DELETE CASCADE,
  tag        TEXT NOT NULL,
  PRIMARY KEY (history_id, tag)
);
CREATE INDEX idx_history_tags_tag ON history_tags (tag);

-- Migration 0023 (2026-12-03, section 7.23, F-45) : SHA-256 du fichier fini, calculée à la
-- fin (verifying) avant son nom final, recopiée dans history.sha256 à la fin de la tâche ;
-- effacée par un retéléchargement et avant toute fusion d'une vidéo.
ALTER TABLE tasks ADD COLUMN sha256 TEXT;

-- Migration 0024 (2026-12-03, section 7.23, étape 8.3b) : sorte de la tâche d'une entrée,
-- pour la retélécharger comme elle l'a été (une vidéo par sa page) ; reprise de la tâche
-- encore là, sinon NULL.
ALTER TABLE history ADD COLUMN kind TEXT;

-- Migration 0025 (2026-12-03, section 7.23, étape 8.4a) : déjà téléchargé et doublons (F-46).
-- La table tasks est refaite d'abord (même procédure que la migration 0018) pour que la
-- contrainte de pause_reason accepte 'duplicate'.
ALTER TABLE tasks ADD COLUMN check_duplicate INTEGER NOT NULL DEFAULT 0
  CHECK (check_duplicate IN (0, 1));   -- vérification demandée, remise à 0 à la pause
ALTER TABLE tasks ADD COLUMN duplicate_of TEXT REFERENCES history(id) ON DELETE SET NULL;
CREATE INDEX idx_history_url ON history (url) WHERE url IS NOT NULL;
CREATE INDEX idx_history_name_size ON history (display_name, total_bytes);
CREATE INDEX idx_history_sha256 ON history (sha256) WHERE sha256 IS NOT NULL;

-- Migration 0026 (2026-12-04, section 7.23, étape 8.5a) : surveillance (F-47). Programme à
-- intervalle (minutes, 15 à 7 jours, à la place de l'heure fixe : schedule_time est alors
-- NULL) ; nouveaux fichiers seulement, recopié dans la copie que le projet lance.
ALTER TABLE projects ADD COLUMN schedule_every INTEGER
  CHECK (schedule_every IS NULL OR schedule_every BETWEEN 15 AND 10080);
ALTER TABLE projects ADD COLUMN new_only INTEGER NOT NULL DEFAULT 0 CHECK (new_only IN (0, 1));
ALTER TABLE site_jobs ADD COLUMN new_only INTEGER NOT NULL DEFAULT 0 CHECK (new_only IN (0, 1));

-- Migration 0027 (2026-12-04, section 7.23, étape 8.5b) : flux RSS, Atom et podcasts (F-47).
-- Sorte de projet ; un flux n'a pas de tâche à lui (task_id NULL) : chaque fichier de ses
-- éléments nouveaux devient une tâche ordinaire. Premiers éléments pris (0 à 100), validateurs
-- de la dernière lecture, dernier passage fini ; éléments vus, jamais repris.
ALTER TABLE projects ADD COLUMN kind TEXT NOT NULL DEFAULT 'site' CHECK (kind IN ('site', 'feed'));
ALTER TABLE projects ADD COLUMN feed_first INTEGER CHECK (feed_first IS NULL OR feed_first BETWEEN 0 AND 100);
ALTER TABLE projects ADD COLUMN feed_etag TEXT;
ALTER TABLE projects ADD COLUMN feed_modified TEXT;
ALTER TABLE projects ADD COLUMN feed_found INTEGER CHECK (feed_found IS NULL OR feed_found >= 0);
ALTER TABLE projects ADD COLUMN feed_error TEXT;
ALTER TABLE projects ADD COLUMN feed_checked_at INTEGER;
CREATE TABLE feed_items (
  project_id TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  item_key   TEXT NOT NULL,        -- guid ou id, sinon lien, sinon pièce jointe ; empreinte au-delà de 512 octets
  seen_at    INTEGER NOT NULL,
  taken      INTEGER NOT NULL CHECK (taken IN (0, 1)),  -- faux : écarté au premier passage ou par les filtres
  PRIMARY KEY (project_id, item_key)
) WITHOUT ROWID;

-- Migration 0028 (2026-12-08, section 7.17, détection des vidéos, 0.2.2) : titre donné à
-- l'ajout d'une vidéo, qui nomme le fichier à la place de celui de yt-dlp (un flux repéré
-- n'a pour yt-dlp que le nom de sa liste). NULL : le titre de yt-dlp.
ALTER TABLE media_jobs ADD COLUMN title TEXT;
-- Migration 0029 (2026-12-11, section 7.17, HLS par le moteur) : avancement d'un flux HLS
-- dont le moteur télécharge les morceaux, écrits dans l'ordre à la suite de son `.part`.
-- `pieces_done` : morceaux écrits et vidés sur disque (en-tête compris) ; `pieces_bytes` :
-- longueur du `.part` après eux ; `pieces_key` : empreinte de la liste (noms et plages des
-- morceaux). NULL : flux direct, sous-titre, ou flux téléchargé par yt-dlp.
ALTER TABLE media_streams ADD COLUMN pieces_done INTEGER;
ALTER TABLE media_streams ADD COLUMN pieces_bytes INTEGER;
ALTER TABLE media_streams ADD COLUMN pieces_key TEXT;
-- Migration 0030 (2026-12-13, section 7.5 bis, Android) : destination document d'une
-- tâche, et journal de sa copie. `state` : waiting (téléchargement, ou copie à refaire),
-- copying (`document_uri`, s'il est là : document partiel à effacer avant de recommencer),
-- done (copie faite, enregistrée avec la fin de la tâche). `document_uri` est écrit avant
-- la première écriture dans le document. Aucun secret.
CREATE TABLE task_exports (
  task_id      TEXT PRIMARY KEY REFERENCES tasks(id) ON DELETE CASCADE,
  tree_uri     TEXT NOT NULL,                  -- arbre content:// choisi
  label        TEXT NOT NULL,                  -- son nom lisible, 200 caractères au plus
  state        TEXT NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting','copying','done')),
  document_uri TEXT,
  display_name TEXT,                           -- nom réel du document (« (1) » ajouté)
  done_bytes   INTEGER NOT NULL DEFAULT 0 CHECK (done_bytes >= 0),
  CHECK (state = 'copying' OR state = 'done' OR document_uri IS NULL),
  CHECK (state <> 'done' OR document_uri IS NOT NULL)
);
-- Migration 0031 (2026-12-14, section 7.23, « Statistiques ») : temps passé à l'état
-- `active`. `tasks.active_ms` : somme des périodes closes (0 pour une tâche nouvelle, NULL :
-- inconnue, tâche d'avant ou arrêt brutal pendant une période) ; `tasks.active_since` :
-- début de la période en cours ; `history.active_ms` : durée à l'écriture de l'entrée.
ALTER TABLE tasks ADD COLUMN active_ms INTEGER DEFAULT 0;
UPDATE tasks SET active_ms = NULL;
ALTER TABLE tasks ADD COLUMN active_since INTEGER;
ALTER TABLE history ADD COLUMN active_ms INTEGER;

-- Migration 0032 (2026-12-15, section 7.23, « Abonnements vidéo ») : un flux prend ses
-- fichiers joints (`files`, ceux d'avant) ou une vidéo par élément (`videos`, lien confié à
-- yt-dlp) ; plafond de qualité (NULL : la meilleure), langues des sous-titres, filtre du
-- titre ; titre du flux lu à la dernière lecture réussie.
ALTER TABLE projects ADD COLUMN feed_mode TEXT NOT NULL DEFAULT 'files' CHECK (feed_mode IN ('files', 'videos'));
ALTER TABLE projects ADD COLUMN video_quality TEXT CHECK (video_quality IS NULL OR video_quality IN ('1080', '720', '480', 'audio'));
ALTER TABLE projects ADD COLUMN video_subtitles TEXT;
ALTER TABLE projects ADD COLUMN title_filter TEXT;
ALTER TABLE projects ADD COLUMN feed_title TEXT;

-- Migration 0033 (2026-12-15, section 7.24, « Notifications du moteur ») : destinations
-- (ntfy, Gotify, webhook), référence au coffre du jeton (jamais le jeton), événements choisis
-- (liste JSON), mode discret, langue des messages, réseau public seulement (destination
-- écrite par une poignée restreinte), résultat du dernier envoi.
CREATE TABLE notify_targets (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL UNIQUE,
    kind        TEXT NOT NULL CHECK (kind IN ('ntfy', 'gotify', 'webhook')),
    url         TEXT NOT NULL,
    secret_ref  TEXT,
    events      TEXT NOT NULL,
    discreet    INTEGER NOT NULL DEFAULT 0,
    enabled     INTEGER NOT NULL DEFAULT 1,
    language    TEXT NOT NULL DEFAULT 'fr' CHECK (language IN ('fr', 'en')),
    public_only INTEGER NOT NULL DEFAULT 0,
    last_ok_at  INTEGER,
    last_error  TEXT,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

-- Migration 0034 (2026-12-16, section 7.26, « Analyse antivirus ») : verdict de l'analyse
-- du fichier d'une tâche, recopié dans la bibliothèque à la fin et à chaque analyse à la
-- demande. scan_state : NULL (aucune analyse demandée), 'pending' (tâche seulement : analyse
-- à faire ou en cours, en `post_processing`, refaite au démarrage), 'clean', 'suspect',
-- 'error' ; scan_detail : nom de la menace ou raison de l'erreur (`SCAN_UNAVAILABLE`,
-- `SCAN_FAILED`, `SCAN_TIMEOUT`), jamais un chemin ; scan_at : heure du verdict ;
-- scan_antivirus : `defender`, `clamav` ou `custom`. Un retéléchargement les efface.
ALTER TABLE tasks ADD COLUMN scan_state TEXT
  CHECK (scan_state IN ('pending', 'clean', 'suspect', 'error'));
ALTER TABLE tasks ADD COLUMN scan_detail TEXT;
ALTER TABLE tasks ADD COLUMN scan_at INTEGER;
ALTER TABLE tasks ADD COLUMN scan_antivirus TEXT;
ALTER TABLE history ADD COLUMN scan_state TEXT
  CHECK (scan_state IN ('clean', 'suspect', 'error'));
ALTER TABLE history ADD COLUMN scan_detail TEXT;
ALTER TABLE history ADD COLUMN scan_at INTEGER;
ALTER TABLE history ADD COLUMN scan_antivirus TEXT;

CREATE INDEX idx_tasks_queue_state ON tasks (queue_id, state, priority DESC, position);
CREATE INDEX idx_segments_state    ON segments (task_id, state);   -- retiré par la migration 0017
CREATE INDEX idx_sources_task      ON sources (task_id, rank);
CREATE INDEX idx_history_finished  ON history (finished_at DESC);
CREATE INDEX idx_event_log_task    ON event_log (task_id, ts);
```

Réservés (audit S9, 2026-11-24) : créés par la migration 1, jamais écrits par le moteur, et
gardés puisqu'une migration publiée ne change pas : l'état `failed` d'un segment (une
connexion perdue remet son segment en `pending`), `segments.attempts`, `segments.hash`,
`tasks.options_json` et la table `event_log` (les journaux sont des fichiers, N-12).
`tasks.started_at` est écrit mais jamais relu.

### 5.5 États d'une tâche

| État | Sens | Passe à |
| --- | --- | --- |
| `queued` | Ajoutée, attend une place dans sa file | `active`, `paused`, `cancelled` |
| `active` | Des connexions transfèrent des données | `paused`, `retry_wait`, `verifying`, `seeding`, `post_processing` (fusion des flux d'une vidéo, depuis le 2026-11-09, section 7.17), `failed`, `cancelled` |
| `paused` | Arrêtée, avec une cause dans `pause_reason` | `queued`, `cancelled` |
| `retry_wait` | Échec temporaire, nouvelle tentative à `next_retry_at` | `active`, `paused`, `failed`, `cancelled` |
| `verifying` | Vérification de l'empreinte du fichier complet | `active` (morceaux faux à télécharger de nouveau, section 7.9, depuis le 2026-11-17), `paused`, `post_processing`, `completed`, `failed` |
| `post_processing` | Rangement, renommage, extraction, commande externe | `completed`, `failed`, `seeding` (torrent dont la commande de fin a réussi, section 7.21, depuis le 2026-11-16) |

Une tâche `post_processing` interrompue par un arrêt du moteur reprend au démarrage : sa fusion recommence (section 7.17), sa commande de fin (section 7.21), ou la réécriture des liens d'une copie de site (section 7.18 ter, depuis le brut de chaque page). Pause et annulation n'y font rien : le fichier est fait, la fusion ou la commande va jusqu'au bout (ou jusqu'à son délai).
| `seeding` | Torrent terminé, partage en cours | `completed`, `cancelled` |
| `completed` | Fichier final en place | état terminal |
| `failed` | Échec définitif, cause dans `error_code` | `queued` (relance manuelle) |
| `cancelled` | Annulée par l'utilisateur | état terminal |

`verifying` → `paused` (depuis le 2026-11-08) : un arrêt demandé pendant le calcul de l'empreinte, ou l'arrêt du moteur, interrompt le calcul ; la tâche en pause le refait depuis le début à sa reprise (section 7.9). Une annulation passe par cette pause, comme pour `active`.

Retéléchargement (`task.restart`, depuis le 2026-11-07) : hors de cette table, qui décrit le cours d'un téléchargement, une tâche `completed`, `failed`, `cancelled`, `paused` (quelle qu'en soit la cause, `file_changed` compris : c'est le « repartir de zéro » de F-13) ou `retry_wait` repart à zéro en `queued`. Sa préparation est oubliée (nom, taille, segments, validateurs des sources), comme ses erreurs et ses tentatives, et la vérification « déjà téléchargé » (F-46, section 7.23) : un retéléchargement ne s'arrête jamais devant le fichier qu'il remplace ni devant sa propre entrée de la bibliothèque (audit B1 de la 0.2.0, `docs/AUDIT-BIBLIOTHEQUE.md`) ; son adresse, sa file, ses réglages et ses en-têtes restent. Une tâche `queued` ou `active` est refusée (`INVALID_STATE`).

Mise à jour d'une copie de site (section 7.18 quater, depuis le 2026-11-27) : hors de cette table aussi, une copie `completed` ou `failed` repart en `queued` pour un nouveau lancement dans son dossier (`store::site::begin_update`) ; ses erreurs et ses tentatives sont oubliées, ses éléments, ses fichiers et sa préparation (dossier) restent.

Précisions du 2026-11-23 (audit) : une tâche ajoutée avec `paused` est créée en pause (cause `user`) dans la transaction qui la crée, avec sa base de règles (`rule_base`) ; le passage `queued` → `paused` reste annoncé après `task.added` (P14). Une annulation demandée pendant qu'une exécution échoue s'applique quand même, par `failed` → `queued` → `cancelled` dans le même tour de la boucle (P13) ; une pause demandée après une annulation en cours ne la remplace pas (P8). Une exécution arrêtée par une erreur du moteur pendant un partage termine la tâche (`completed`) au lieu de viser `failed` ; une tâche qui ne peut plus changer d'état reste de côté jusqu'au prochain démarrage, annoncée par `engine.warning` `TASK_SET_ASIDE` (P12). Les commandes des clients ne voient pas les tâches internes d'une vidéo : `TASK_NOT_FOUND` (P20). L'empreinte d'une tâche dont le fichier est déjà à son nom final (`post_processing`, ou `failed` `POSTPROCESS_FAILED`) ne change plus (P9).

### 5.6 Règles de cohérence

1. **Ordre d'écriture.** Les octets sont d'abord écrits et vidés sur disque (`fdatasync`), puis seulement le compteur `written_bytes` est enregistré. Après un arrêt brutal, la base n'annonce jamais plus que ce qui est réellement sur le disque.
2. **Couverture exacte.** Les segments d'une tâche couvrent `[0, total_bytes − 1]` sans trou ni chevauchement. Le moteur le vérifie au démarrage et après chaque redécoupage, dans la même transaction que la modification. Au démarrage, avant toute reprise (`find_coverage_errors`, depuis le 2026-11-23, audit S8) : une tâche dont les segments violent la règle passe en `failed` `INTERNAL` si son état le permet (un retéléchargement la relance) ; en file ou en pause, le même contrôle l'arrête à sa reprise, avant toute écriture. Une tâche de taille nulle n'a aucun segment ; une tâche de taille inconnue (`total_bytes` NULL) est téléchargée en un seul flux, sans segments, et la règle ne s'applique pas. La taille d'une tâche et ses segments initiaux sont enregistrés dans la même transaction : une taille connue implique des segments, et un flux unique de taille connue en a un seul.
3. **Compteur dérivé.** `tasks.done_bytes` est la somme des `written_bytes` ; il est recalculé au chargement, la somme faisant foi.
4. **Fin de vie.** À la fin d'une tâche, la ligne `history` est écrite avant la purge des segments, dans une seule transaction. Les sources (l'adresse) restent jusqu'au retrait de la tâche, pour la retélécharger (depuis le 2026-11-07 ; elles étaient purgées avec les segments auparavant, et une tâche terminée avant cette date ne peut pas être retéléchargée).
5. **Migrations.** Numérotées, appliquées dans l'ordre et dans une transaction, après copie du fichier de base ; une base plus récente que le moteur empêche le démarrage au lieu d'être modifiée.
6. **Conservation** (depuis le 2026-12-03, section 7.23). La bibliothèque (`history`) garde ses entrées sans limite par défaut ; le réglage `history.keepDays` (1 à 36 500 jours) efface celles finies depuis plus longtemps, au démarrage du moteur, puis toutes les heures et à chaque changement du réglage. Le mode « sans historique » (`history.enabled` à faux, section 8.2) n'y écrit plus rien. Le numéro de cette règle, cité par la section 6.5 dès le 2026-11-08, manquait à la liste.
7. **Noms réservés** (depuis le 2026-11-11). Un nom de fichier se prend en créant sur le disque ce qu'il désignera (`.part` vide, dossier vide d'un torrent à plusieurs fichiers, `.part` d'un sous-titre écrit par le moteur), avant de l'enregistrer dans la tâche, pour que deux tâches ne finissent jamais au même endroit. La réservation est d'abord notée dans `name_claims`, puis créée sur le disque, et effacée dans la transaction qui enregistre le nom (préparation d'une tâche HTTP ou d'un torrent, résolution d'une vidéo, sous-titre). Au démarrage (moteur, ou mode `direct` de la CLI), avant toute exécution, chaque réservation restante désigne ce qu'un arrêt brutal a laissé sans l'enregistrer : effacé (un `.part` seulement s'il est vide, un dossier seulement s'il est vide), puis la réservation. Après la création, le nom est vérifié de nouveau (fichier final apparu, nom enregistré par une autre tâche entre-temps) : pris, il est défait et le nom suivant essayé. Trouvé par le banc des vidéos le 2026-11-11 (un `.part` orphelin, la vidéo sous le nom suivant) ; la fenêtre existait aussi pour les tâches HTTP et les torrents. Module `claims`, `store::claims` ; les bancs `crash_resume` et `crash_daemon` vérifient aussi qu'aucun fichier sans tâche ne reste (`Checker::assert_no_strays`).

## 6. Protocole du moteur

Le moteur parle JSON-RPC 2.0, quel que soit le client ou le transport : application de bureau, ligne de commande, extension, interface web ou application Android. Un client qui sait appeler `task.add` fonctionne donc partout, et l'API publique est la même que celle utilisée par l'interface officielle (principe 4).

### 6.1 Principes

- **JSON-RPC 2.0** : requêtes avec `id`, notifications sans `id`, envois groupés (batch) acceptés.
- **Paramètres nommés** : `params` est toujours un objet, jamais un tableau.
- **Noms de méthodes** : `espace.verbe`, en minuscules et casse mixte (`task.add`, `queue.update`).
- **Dates et tailles** : millisecondes Unix en UTC, octets, octets par seconde, tous en entiers.
- **Évolution** : ajouter un champ optionnel ou une méthode ne casse rien ; supprimer ou renommer exige une nouvelle version majeure du protocole. Les schémas JSON de chaque méthode et notification sont dans `docs/protocol` (depuis le 2026-11-12, phase 7) ; ceux de la version 1 y sont figés (`docs/protocol/v1`), et un test refuse tout changement qui casserait un client de cette version. Un client ignore un champ qu'il ne connaît pas et traite une valeur inconnue (nouvel état, nouveau code d'erreur) comme une valeur générique : une réponse peut gagner des valeurs.
- **Idempotence** : `task.add` accepte une `idempotencyKey` ; rejouer le même appel ne crée pas de doublon (utile pour l'extension qui réessaie). Mise en œuvre (2026-11-07) : une clé de 1 à 256 octets ; un ajout dont la clé est déjà celle d'une tâche présente rend cette tâche, sans rien changer ni annoncer, même si ses autres paramètres diffèrent ; la clé est libérée quand la tâche est retirée.

### 6.2 Transports et authentification

| Transport | Usage | Authentification |
| --- | --- | --- |
| Socket Unix (Linux) ou canal nommé (Windows) | Application de bureau et CLI sur la même machine | Droits du système de fichiers : seul l'utilisateur propriétaire y accède. Le client vérifie aussi, avant d'écrire, que le canal (Windows) ou le dossier du socket (Linux) appartient à l'utilisateur et lui est réservé : un autre compte qui aurait pris le nom le premier ne reçoit rien (revue de sécurité, 2026-11-12) |
| Appel direct dans le processus (FFI) | Android, où le moteur vit dans l'application | Aucune : même processus |
| WebSocket sur `127.0.0.1` | Interface web, outils de développement | Jeton porteur dans l'en-tête `Authorization` ou dans le premier message |
| WebSocket sur le réseau, en TLS | Moteur distant (NAS, serveur) | Jeton porteur, TLS obligatoire dès que l'écoute n'est pas locale |
| HTTP `POST /rpc` | Scripts simples sans notifications | Jeton porteur |
| Messagerie native du navigateur | Extension, via un petit programme relais | Le relais passe par le canal local et s'y limite à la portée `add` (voir 6.9) |

Deux protections s'ajoutent pour toute écoute TCP : le moteur vérifie les en-têtes `Host` et `Origin` et refuse ceux qu'il ne reconnaît pas, ce qui bloque les attaques depuis une page web quelconque visant le port local ; et il n'accepte jamais de connexion sans jeton, même depuis `127.0.0.1`.

Transport local, tel que mis en œuvre (phase 2) :
- **Découpage des messages** : un message JSON par ligne, dans les deux sens, terminé par `\n`. Un message reçu de plus de 24 Mio ferme la connexion (1 Mio jusqu'au 2026-11-10 : un `.torrent` de plus de 768 Kio environ, envoyé en base64 par `task.add`, ne passait pas, alors que le bureau et la CLI en acceptent de 16 Mio ; décision de l'utilisateur pendant l'étape 5d). Le WebSocket portera les mêmes messages, un par trame.
- **Windows** : canal nommé `\\.\pipe\aurodownloader-<utilisateur>`. Son descripteur de sécurité n'autorise que l'identifiant (SID) de l'utilisateur qui a lancé le moteur, sans droit hérité. Le canal refuse les clients distants. Un second moteur ne peut pas prendre le nom tant que le premier tourne.
- **Linux** : socket `$XDG_RUNTIME_DIR/aurodownloader/aurod.sock`, ou `/tmp/aurodownloader-<utilisateur>/aurod.sock` sans `XDG_RUNTIME_DIR`. Le dossier est en `0700` et le socket en `0600`. Un socket laissé par un moteur arrêté brutalement est remplacé ; un socket qui répond empêche un second moteur de démarrer.
- **Processus** : le binaire `aurod` sert ce point d'accès. Il s'arrête proprement sur Ctrl-C, sur SIGTERM ou par `engine.shutdown`.

### 6.3 Ouverture de session

Le premier appel d'un client est `engine.hello`. Il annonce la plage de versions du protocole qu'il comprend ; le moteur répond avec la version retenue, ses capacités et le numéro de révision courant.

```json
--> {"jsonrpc":"2.0","id":1,"method":"engine.hello","params":{
      "client":{"name":"desktop","version":"1.0.0"},
      "protocol":{"min":"1.0","max":"1.2"}}}
<-- {"jsonrpc":"2.0","id":1,"result":{
      "engine":{"version":"1.0.3","platform":"linux"},
      "protocol":"1.1",
      "capabilities":["http3","torrent","media","linkscan"],
      "rev":1042}}
```

Capacités annoncées par ce moteur : `torrent` depuis le 2026-11-09 (section 7.16) ; `media` sous Windows et Linux (section 7.17) ; `linkscan` et `metalink` depuis le 2026-11-11 (sections 7.18 et 7.7) ; `crawl` depuis le 2026-11-26 (section 7.18 bis) ; `site` depuis le 2026-11-26 (étape B2, section 7.18 ter) ; `projects` depuis le 2026-11-27 (section 7.18 quater) ; `documents` selon l'hôte, depuis le 2026-12-13 (section 7.5 bis) ; `archive` depuis le 2026-12-15 (section 7.25) ; avant, aucune.

Aucune plage commune : le moteur répond par l'erreur `PROTOCOL_UNSUPPORTED` et ferme la connexion.

Paramètre facultatif `scope` (depuis le 2026-11-07) : la portée que le client garde pour cette connexion (section 6.9). Elle ne peut que se restreindre ; une portée plus large, ou de côté, est refusée par `UNAUTHORIZED`. La réponse donne la portée de la connexion dans `scope`.

### 6.4 Méthodes

| Méthode | Paramètres principaux | Résultat |
| --- | --- | --- |
| `engine.hello` | `client`, `protocol`, `scope` | Version retenue, capacités, `rev`, `scope` |
| `engine.shutdown` | `graceful` | Arrêt après sauvegarde de l'état |
| `task.add` | `sources[]`, `queueId`, `destDir`, `subDir`, `fileName`, `maxConnections`, `speedLimitBps`, `checksum`, `headers`, `startPaused`, `idempotencyKey`, `plugin` (faux : l'adresse telle quelle même pour un site d'un plugin, section 7.20), `site` (copie d'un site à la place de `sources`, section 7.18 ter, depuis le 2026-11-26), `checkDuplicate` (vérifier la bibliothèque, section 7.23, depuis le 2026-12-03), `destTree` et `destLabel` (destination document à la place de `destDir`, capacité `documents`, section 7.5 bis, depuis le 2026-12-13) | `taskId` |
| `task.addBatch` | `items[]` de paramètres `task.add` (1 000 au plus) | `tasks[]` (`index`, `taskId`), `errors[]` (`index`, `code`, `message`) |
| `task.get` | `taskId`, `include` (`segments`, `sources`, `files`, `items`) | Tâche complète ; pour une copie de site, `site` et, avec `items`, ses éléments (section 7.18 ter, depuis le 2026-11-26 ; chaque élément a `scan`, verdict de l'antivirus d'un fichier coché, section 7.26, depuis le 2026-12-16) ; pour une tâche venue d'un plugin, `plugin` : `page`, `pluginId`, `name` (null si le plugin a été retiré) (section 7.20, depuis le 2026-11-12) ; pour une tâche aux empreintes de morceaux, `pieces` : `count`, `length`, `algo`, `redone` (morceaux retéléchargés), `rounds` (tours depuis la dernière relance) ; chaque source a `badPieces` (section 7.9, depuis le 2026-11-17) |
| `task.list` | `queueId`, `states[]`, `limit` (au moins 1), `cursor` | `items[]`, `nextCursor`, `rev` |
| `task.pause` / `task.resume` | `taskIds[]` | Liste des tâches modifiées |
| `task.cancel` | `taskIds[]`, `deleteFiles` | Liste des tâches modifiées |
| `task.remove` | `taskIds[]`, `deleteFiles` | Nombre de tâches retirées |
| `task.restart` | `taskIds[]`, `deleteFiles` | Tâches reparties de zéro, et refus (`errors`) |
| `task.update` | `taskId`, `maxConnections`, `speedLimitBps`, `destDir`, `fileName`, `url`, `checksum`, `ratioLimit` (torrent seulement : nombre positif ou nul, ou `null` pour celui du réglage ; depuis le 2026-11-24, section 7.16) | Tâche modifiée |
| `task.addSource` | `taskId`, `url`, `rank` | `sourceId` |
| `task.setFiles` | `taskId`, `selected[]` (torrent) | Tâche modifiée |
| `metalink.read` | `data` (base64) ou `url` | Fichiers décrits, fichiers écartés (section 7.7) |
| `torrent.fetch` | `url` (HTTP ou HTTPS) | `data` : le fichier `.torrent` en base64, pour `sources[0].torrent` de `task.add` (section 7.16, depuis le 2026-11-24) |
| `metalink.add` | `data` ou `url`, `select[]`, `destDir`, `subDir`, `queueId`, `maxConnections`, `speedLimitBps`, `startPaused`, `idempotencyKey` | `tasks[]`, `errors[]` |
| `queue.list` / `queue.create` / `queue.update` | `name`, `maxActive`, `speedLimitBps`, `scheduleId` | File ou liste de files (une file ne se supprime pas en v1 ; `engine.stats` et `task.move`, prévues à l'origine, ne sont pas servies non plus : retirées le 2026-11-23, audit R18, décision 13) |
| `limits.get` / `limits.set` | `downloadBps`, `uploadBps` | Limites globales |
| `schedule.list` / `schedule.set` / `schedule.delete` | `scheduleId`, `name`, `enabled`, `rules` | Planification, avec son ouverture (section 7.11) |
| `project.list` / `project.set` / `project.delete` | `projectId`, `name`, `pageUrl`, réglages de l'exploration, `filters` (`extensions`, `regex`, `minSize`, `maxSize`), `copySite` (vrai par défaut), `keepTree`, `destDir`, `queueId`, `schedule` (`{time, days}`, `{every}` en minutes de 15 à 10 080 depuis le 2026-12-04, ou `null`), `newOnly` (nouveaux fichiers seulement, faux par défaut, depuis le 2026-12-04 ; `newOnly` aussi dans `site` de `task.get`) ; `kind` (`site` par défaut, ou `feed` : flux RSS, Atom ou podcast, section 7.18 quater) et `firstItems` (flux : éléments pris au premier passage, 0 à 100, 5 par défaut), depuis le 2026-12-04 ; `feedMode` (`files` par défaut, ou `videos` : abonnement vidéo, `firstItems` de 0 à 10), `video` (`{quality: best|1080|720|480|audio, subtitles[]}`) et `titleFilter`, depuis le 2026-12-15 (section 7.23, « Abonnements vidéo ») ; `project.run` d'un flux ne rend pas de `taskId` (lecture en arrière-plan, fin annoncée par `project.updated`) ; `subDir` de `project.set` (depuis le 2026-11-28) : sous-dossier créé sous `destDir` ou le dossier des téléchargements, vérifié comme celui de `task.add`, dont le chemin devient le `destDir` du projet | Projets enregistrés, avec `nextRunAt`, `taskId`, `lastRunAt`, `lastSkippedAt`, `publicOnly`, `kind`, `firstItems` et `feed` (flux : `found`, `error`, `checkedAt` du dernier passage, et `title` du flux lu depuis le 2026-12-15 ; `null` pour une copie), `feedMode`, `video`, `titleFilter` ; `project.set` rend `projectId` (section 7.18 quater, depuis le 2026-11-27) |
| `project.run` | `projectId` | Lance le projet : sa copie mise à jour sur place, reprise ou créée ; rend `taskId` ; copie qui tourne : `INVALID_STATE` (section 7.18 quater) |
| `login.list` / `login.set` / `login.delete` | `loginId`, `site`, `username`, `password`, `allowPlain`, `keyPath` | Identifiants de sites, sans mot de passe (section 7.14, depuis le 2026-11-08) ; `allowPlain` : FTP sans chiffrement permis (section 7.22, depuis le 2026-11-17) ; `keyPath` : fichier de clé privée SFTP (même jour) |
| `hostkey.list` / `hostkey.accept` / `hostkey.remove` | `host`, `port`, `fingerprint` | Clés des serveurs SSH : acceptées (`items`) et vues en attente (`pending`, avec `changed`) ; accepter relance les tâches bloquées (`resumed`) ; section 7.22, depuis le 2026-11-17 |
| `notify.list` / `notify.set` / `notify.remove` / `notify.test` | aucun ; `targetId` (absent : création), `name`, `kind` (`ntfy`, `gotify`, `webhook`), `url`, `token` (absent : gardé ; `null` : retiré ; texte : rangé au coffre), `events[]` (`completed`, `failed`, `newItems`, `queueDone`, `diskFull`, `suspect` depuis le 2026-12-16), `discreet`, `enabled`, `language` (`fr`, `en`) ; `targetId` | Destinations des notifications du moteur (section 7.24, phase 9, depuis le 2026-12-15) : `items[]` (`targetId`, `name`, `kind`, `url`, `hasToken`, `events`, `discreet`, `enabled`, `language`, `publicOnly`, `lastOkAt`, `lastError`, `createdAt`, `updatedAt`) ; la destination enregistrée ; `{}` ; résultat d'un envoi d'essai (`ok`, ou `ok: false` avec `code`, `status`, `error`). Jamais le jeton. Portée `admin`, donc canal local seulement |
| `token.create` / `token.list` / `token.revoke` | `name`, `scope` (`read`, `add` ou `control`, défaut `control`) ; `tokenId` | Jetons de l'interface distante : `id`, `name`, `scope`, `createdAt`, `lastUsedAt` ; `token` (le jeton lui-même) seulement dans la réponse de `token.create` ; `revoked`. Portée `admin`, donc canal local seulement (section 7.19, depuis le 2026-11-11) |
| `remote.status` | aucun | État de l'interface distante : `enabled`, `listen`, `listening`, `error` (pourquoi elle est fermée alors qu'activée) ; depuis l'étape 3b : `tls`, `certificate` (`fingerprint` SHA-256 en hexadécimal par paires, `expiresAt`, `generated`, `names`, ou null), `urls` (adresses où ouvrir la page), `hosts` et `tlsCert` (réglages de l'écoute en place) ; depuis l'étape 3d : `addresses` (`interface`, `address` : adresses des interfaces où ouvrir l'écoute, hors boucle locale et adresses locales au lien). Portée `admin` (section 7.19, depuis le 2026-11-11) |
| `plugin.inspect` | `data` (fichier `.wasm` en base64, 8 Mio au plus) | Lit et vérifie un plugin sans l'installer : `pluginId`, `name`, `version`, `author`, `description`, `sites`, `fetch`, `digest` (SHA-256), `size`. Portée `admin` (section 7.20, depuis le 2026-11-12) |
| `plugin.install` | `data`, `digest` (l'empreinte que l'utilisateur a acceptée) | Installe le plugin, ou remplace la version installée sous le même identifiant ; refusé si `digest` n'est pas celle du fichier. Rend le plugin : champs de `plugin.inspect` sans `size`, plus `enabled`, `installedAt`. Portée `admin` |
| `plugin.list`, `plugin.remove`, `plugin.enable` | aucun ; `pluginId` ; `pluginId`, `enabled` | Plugins installés (`plugins`) ; retrait, avec son fichier ; activation. Portée `admin` |
| `plugin.match` | `url` | `plugin` : `{pluginId, name}` du plugin activé qui prend en charge cette page, ou null. Portée `add` |
| `plugin.resolve` | `url` | Lance le plugin sur la page : `resolutionId` (gardée 10 minutes), `pluginId`, `pluginName`, `page`, `links` (`url`, `name`, `size`), `logs` ; jamais les cookies du site. Portée `add` |
| `plugin.add` | `resolutionId`, `links` (rangs), `destDir`, `subDir`, `queueId`, `speedLimitBps`, `startPaused` | Une tâche par lien choisi (réseau public seulement, `Referer` et cookies du site, page retenue pour un lien neuf), chacun ajouté ou refusé pour lui-même : `tasks` (`index`, `taskId`), `errors` (`index`, `code`, `message`). Portée `add` |
| `engine.cancelEndAction` | aucun | `cancelled` : une action de fin annoncée a été annulée |
| `proxy.get`, `proxy.set` | aucun ; `mode` (`system`, `none`, `manual`), `url`, `exceptions`, `username`, `password` (absent : gardé ; `null` : retiré ; texte : rangé au coffre) | Proxy des connexions HTTP(S) (F-07, phase 7, depuis le 2026-11-12) : `mode`, `url`, `exceptions`, `username`, `hasPassword` ; jamais le mot de passe. Des réglages refusés ne changent rien ; appliqués aux connexions suivantes, celles en cours finissent par l'ancien chemin. Les torrents n'y passent jamais ; une connexion limitée au réseau public (jeton, plugin) ne suit qu'un proxy SOCKS5, que le moteur interroge avec l'adresse qu'il a résolue et vérifiée, et sort sinon en direct. Portée `admin` |
| `rules.list`, `rules.set` | aucun ; `rules[]` (`ruleId`, `name`, `enabled`, `match` : `categories`, `extensions`, `domains`, `urlRegex`, `nameRegex` ; `actions` : `folder`, `rename`, `command` : `program`, `args`, `timeoutS`) | Règles de rangement et commandes de fin, dans leur ordre (F-32, F-34, section 7.21, depuis le 2026-11-16) : `rules`. `rules.set` remplace toute la liste, vérifiée en entier avant d'en rien enregistrer (`INVALID_PARAMS`). `rules.list` : portée `read`, sans les commandes pour une connexion à jeton (`hasCommand` seulement) ; `rules.set` : portée `admin`, donc canal local seulement |
| `engine.diagnostic` | `maxLogBytes` (2 Mio au plus, et par défaut) | Diagnostic sans adresses ni identifiants (N-12, phase 7, depuis le 2026-11-12) : `report` (version, système, réglages sans chemins ni noms, tâches comptées par état, sorte, code d'erreur et cause de pause, files, planifications, plugins, interface distante et outils sans adresse) et `logs`, les dernières lignes des journaux, nettoyées : adresses réduites à leur protocole, hôtes, chemins (coupés après un dossier connu : `<données>…`), nom de l'utilisateur et jetons retirés. Le client le montre avant de l'enregistrer en archive (`rapport.json`, `journaux.jsonl`). Portée `admin` |
| `engine.setNetwork` | `usable` (booléen) | `usable` : le réseau convient, ou non, aux téléchargements (section 7.15, depuis le 2026-11-09) |
| `linkscan.run` | `text` ou `pageUrl` | `links[]` (`url`, `name`, `ext`, `kind`), `pageUrl` après redirections |
| `linkscan.probe` | `urls[]` (50 au plus) | `items[]` (`url`, `size`, `name`, `kind`, ou `error`) |
| `linkscan.crawl` | `pageUrl`, `depth`, `maxPages`, `exclude`, `sameFolder`, `ignoreRobots` | `crawlId` aussitôt ; l'avancement par `linkscan.progress` (section 7.18 bis, conçue le 2026-11-26) |
| `linkscan.crawlResult` / `linkscan.cancel` | `crawlId` | État, nombres et `links[]` (`depth`, `foundOn`, `sitePath`, `visit` en plus) ; arrêt de l'exploration (section 7.18 bis) |
| `archive.list` | une source parmi `url` (et `headers` : `Referer`, `User-Agent`, `Cookie` de la page ; `destination` : dossier de l'alerte de place libre, ignoré pour une connexion à jeton), `taskId` (et `fileIndex` d'un torrent) et `historyId` ; `limit` (entrées rendues, 10 000 au plus) | `format`, `archiveSize`, `entryCount`, `totalSize`, `entries[]` (`path`, `dir`, `size`, `packedSize`, `modified`, `encrypted`, `link`, `executable`, `unsafePath`), `truncated`, `listEncrypted`, `multiVolume`, `alerts` (`executables`, `unsafePaths`, `encrypted`, `bomb`). Portée `add` avec `url`, `read` sinon (section 7.25, depuis le 2026-12-15) |
| `scan.get` / `scan.set` | aucun ; `enabled`, `antivirus` (`defender`, `clamav`, `custom` ou `null`), `program` et `args` (`custom` : chemin absolu, variables `{chemin}`, `{dossier}`, `{nom}` ou `{path}`, `{dir}`, `{name}`), `timeoutSeconds` (60 à 7 200), `virustotalKey` (clé de l'utilisateur, 256 caractères au plus, rangée au coffre ; depuis le 2026-12-16) ; un champ absent garde sa valeur, `null` la retire | Réglages de l'analyse antivirus : `enabled`, `antivirus`, `program`, `args`, `timeoutSeconds` (enregistrés, rendus par les deux), `hasVirustotalKey` (jamais la clé). Refusés (`INVALID_PARAMS`) : clé inconnue, `defender` hors de Windows, tout antivirus sous Android, programme invalide (mêmes règles qu'une commande de fin, section 7.21), variable inconnue, `enabled` sans antivirus. Portée `admin` (section 7.26, depuis le 2026-12-16) |
| `scan.run` | `taskId` (tâche terminée ou en partage) ou `historyId` (fichier présent) | Analyse à la demande ; rend le verdict (`state`, `detail`, `at`, `antivirus`, comme le champ `scan`), qui remplace le précédent dans la tâche et la bibliothèque et s'annonce par `task.updated` avec `scan`. Possible même avec `enabled` faux ; sans antivirus réglé : `INVALID_PARAMS`. `INVALID_STATE` pour une tâche non terminée, `FILE_MISSING` pour un fichier absent ; une tâche copiée vers un document : `INVALID_PARAMS`. Portée `control` (section 7.26) |
| `scan.test` | les champs de `scan.set` sauf `virustotalKey` (`enabled` ignoré) ; absents : valeurs enregistrées | « Essayer » : analyse un petit fichier sain écrit dans `scan-test/` à côté de la base, puis effacé, avec ces réglages, sans les enregistrer ; rend `state` (`clean` attendu, `suspect`, `error`), `detail`, `antivirus`. Réglages invalides ou aucun antivirus : `INVALID_PARAMS`. Portée `admin` (section 7.26, depuis le 2026-12-16) |
| `scan.verdict` | `dir`, `name` | `suspect` : le fichier, ou le dossier d'un torrent qui le contient, est jugé suspect (tâches et bibliothèque, verdict le plus récent ; sans tenir compte de la casse sous Windows). Demandé par la commande d'ouverture du bureau. Portée `admin` (section 7.26, depuis le 2026-12-16) |
| `scan.virustotal` | `taskId` (tâche terminée) ou `historyId` | « Chercher sur VirusTotal » : rapport de l'empreinte SHA-256 du fichier, seule envoyée : `sha256`, `found`, `malicious`, `suspicious`, `harmless`, `undetected` (moteurs de la dernière analyse), `lastAnalysis` (millisecondes Unix ou `null`), `link` (page du fichier, `null` s'il est inconnu). Rien n'est gardé. Sans clé : `SCAN_NO_KEY` ; clé refusée : `SCAN_KEY_REFUSED` ; limite atteinte : `SCAN_RATE_LIMITED` ; service injoignable ou réponse illisible : `SOURCE_UNREACHABLE` ; fichier sans empreinte (dossier d'un torrent, fin d'avant la 0.2.0) ou entrée inconnue : `INVALID_PARAMS`. Portée `control` (section 7.26, depuis le 2026-12-16) |
| (champ) `scan` | des tâches (`task.get`, `task.list`, `sync.snapshot`), de la bibliothèque (`history.list`) et de `task.updated`, depuis le 2026-12-16 ; `null` (aucune analyse) ou `{state, detail, at, antivirus}` : `state` `pending` (tâche seulement), `clean`, `suspect` ou `error` ; `detail` : nom de la menace ou raison de l'erreur (section 7.26) | |
| `media.probe` | `pageUrl` (`http` ou `https`) ; `headers` (`Referer`, `User-Agent`, `Cookie` de la page, depuis la 0.2.2 : gardés en mémoire le temps de la description, autre en-tête refusé) | `title`, `durationS`, `extractor`, `thumbnail`, `subtitles[]` (langues que le moteur sait télécharger, depuis l'étape 4e), `formats[]` : `formatId`, `ext`, `vcodec` et `acodec` (`null` : absent), `width`, `height`, `fps`, `tbr` (kbit/s), `filesize`, `filesizeApprox`, `protocol`, `drm`, `note` (section 7.17, depuis le 2026-11-09) |
| `media.tools` | aucun | État des outils de la vidéo : `ytdlp` et `ffmpeg` (`version`, `origin` : `download` ou `system`, ou `null`), `ready`, `installing`, `error` (section 7.17, depuis le 2026-11-09) |
| `media.installTools` | `force` (booléen, faux par défaut : seulement ce qui manque) | Lance l'installation en arrière-plan et rend l'état aussitôt ; la fin s'annonce par `media.tools`. `CAPABILITY_MISSING` hors de Windows et Linux (section 7.17) |
| `history.list` / `history.clear` | `query`, `search`, `tag`, `after`, `before`, `minSize`, `maxSize`, `host`, `types[]`, `states[]`, `duplicates`, `sha256`, `limit`, `cursor` | Entrées d'historique ; nombre d'entrées effacées (section 6.5, depuis le 2026-11-08 ; filtres et champs de la bibliothèque depuis le 2026-12-03) |
| `history.stats` | les filtres de `history.list`, sans `limit` ni `cursor` | `total`, `months[]`, `types[]`, `sites[]` : entrées terminées (section 7.23, « Statistiques », depuis le 2026-12-14) |
| `history.update` | `historyId`, `tags[]`, `note` | Tags ou note d'une entrée de la bibliothèque ; l'entrée (section 6.5, depuis le 2026-12-03) |
| `history.locate` | `historyId`, `path` | Fichier d'une entrée retrouvé ailleurs, vérifié ; l'entrée (section 6.5, depuis le 2026-12-03 ; canal local seulement) |
| `settings.get` / `settings.set` | `keys[]` ou `values` | Réglages (`values`, par clé) ; une connexion à jeton ne voit pas les réglages `remote.*` (étape 3c) ; `logs.level` (`error`, `warn`, `info` par défaut, `debug`) : niveau des journaux, appliqué sans redémarrer (N-12, depuis le 2026-11-12) |
| (paramètre) `subDir` | de `task.add` (donc de `task.addBatch`) et `metalink.add`, depuis l'étape 3c : sous-dossier créé sous la destination, parties séparées par `/` (8 au plus, sans `.` ni `..`, chacune un nom de fichier valide tel quel) ; pour tout téléchargement (HTTP, torrent, vidéo) ; une connexion à jeton reste sous le dossier des téléchargements (`DEST_FORBIDDEN`, liens compris) | |
| `events.subscribe` / `events.unsubscribe` | `topics[]` (`tasks`, `queues`, `progress`), `progressIntervalMs` | Abonnement actif et `rev` au moment de l'abonnement |
| `sync.snapshot` | aucun | État complet (`tasks`, `queues`, `limits`, `settings`, `schedules`, `endAction`) et `rev` |

### 6.5 Notifications du moteur

Un client abonné reçoit ces notifications, sans y répondre. Chacune porte la révision `rev` du moteur au moment de l'événement.

| Notification | Contenu |
| --- | --- |
| `task.added` | Tâche complète |
| `task.updated` | `taskId` et seulement les champs modifiés |
| `task.stateChanged` | `taskId`, ancien et nouvel état, `pauseReason` ou `errorCode` |
| `task.progress` | Lot de `{taskId, doneBytes, totalBytes, bps, connections, etaS}`, regroupé selon `progressIntervalMs` (500 ms par défaut) ; pendant `verifying`, `verifiedBytes` en plus : octets du fichier déjà lus par le calcul de l'empreinte (depuis le 2026-11-08) ; pour une copie de site, `site` : nombres d'éléments (section 7.18 ter, depuis le 2026-11-26) ; pendant la copie vers une destination document, `exportBytes` : octets copiés (section 7.5 bis, depuis le 2026-12-13) |
| `task.removed` | `taskId` |
| `queue.updated` | File modifiée |
| `limits.updated` | Limites globales, comme `limits.get` (depuis le 2026-11-07) |
| `settings.updated` | `values` : les réglages changés, comme `settings.get` (depuis le 2026-11-07) |
| `engine.network` | `usable` : le réseau convient, ou non, aux téléchargements (section 7.15, depuis le 2026-11-09 ; sujet `queues`). `sync.snapshot` porte aussi `networkUsable` |
| `engine.torrentInterface` | `up` : l'interface réseau des torrents (`torrent.interface`) est là, ou non (section 7.16, depuis le 2026-11-09 ; sujet `queues`). `sync.snapshot` porte aussi `torrentInterfaceUp` |
| `schedule.updated` | Planification créée, modifiée, ou dont l'ouverture vient de changer, comme `schedule.list` la décrit (depuis le 2026-11-07) |
| `schedule.removed` | `scheduleId` (depuis le 2026-11-07) |
| `project.updated` | `projectId`, `project` comme `project.list` le décrit, ou `null` pour un projet supprimé (depuis le 2026-11-27, section 7.18 quater) |
| `linkscan.progress` | `crawlId`, `state`, `pagesRead`, `pagesQueued`, `links`, `bytesRead`, `stop` ou `error` à la fin : seulement à la connexion qui a lancé l'exploration, sans abonnement (section 7.18 bis, conçue le 2026-11-26) |
| `engine.endAction` | `pending` : action de fin annoncée (`queueId`, `action`, `at`), ou `null` quand elle est exécutée ou annulée ; `error` : refus du système (depuis le 2026-11-07) |
| `engine.warning` | `code`, `message`, `taskId` facultatif (la tâche concernée) (disque presque plein, nouvelle version de yt-dlp disponible ; `SUBTITLES_MISSING` : vidéo terminée sans certains sous-titres ; `INSECURE_REDIRECT` : préparation qui a suivi une redirection de HTTPS vers HTTP, depuis le 2026-11-23, section 8.1 ; `TASK_SET_ASIDE` : tâche qui ne peut plus changer d'état, laissée de côté jusqu'au prochain démarrage, depuis le 2026-11-23, section 5.5 ; `EVENTS_LOST` : client trop lent, des notifications ont été perdues, appeler `sync.snapshot`) |

Sujets d'abonnement : `tasks` (`task.added`, `task.stateChanged`, `task.updated`, `task.removed`), `queues` (`queue.updated`, `limits.updated`, `settings.updated`, `schedule.updated`, `schedule.removed`, `project.updated`, `engine.endAction`), `progress` (`task.progress`). Dans `task.progress`, `doneBytes` compte les octets reçus, pas forcément vidés sur disque ; `bps` est mesuré sur les 6 dernières secondes, entre les instants où les octets ont augmenté, et décroît jusqu'à zéro quand rien n'arrive plus ; `etaS` en découle (depuis le 2026-11-07 ; d'un envoi à l'autre auparavant, ce qui donnait, avec des octets arrivés par blocs, tantôt zéro, tantôt le double du vrai débit). Le moteur mesure l'avancement toutes les 500 ms : un intervalle plus court n'apporte rien de plus.

État de la mise en œuvre (phase 2) :
- **Méthodes servies** : `engine.hello`, `engine.shutdown`, `engine.cancelEndAction`, `engine.setNetwork`, `task.add`, `task.addSource` (depuis le 2026-11-10), `metalink.read` et `metalink.add` (depuis le 2026-11-11), `torrent.fetch` (depuis le 2026-11-24, section 7.16), `task.addBatch`, `linkscan.run` et `linkscan.probe` (depuis le 2026-11-11, section 7.18), `linkscan.crawl`, `linkscan.crawlResult` et `linkscan.cancel` (depuis le 2026-11-26, section 7.18 bis), `task.get`, `task.list`, `task.pause`, `task.resume`, `task.cancel`, `task.remove`, `task.restart`, `task.update`, `queue.list`, `queue.create`, `queue.update`, `limits.get`, `limits.set`, `settings.get`, `settings.set`, `schedule.list`, `schedule.set`, `schedule.delete`, `project.list`, `project.set`, `project.delete` et `project.run` (depuis le 2026-11-27, section 7.18 quater), `login.list`, `login.set`, `login.delete`, `token.create`, `token.list` et `token.revoke` (depuis le 2026-11-11, section 7.19), `remote.status`, `plugin.inspect`, `plugin.install`, `plugin.list`, `plugin.remove`, `plugin.enable`, `plugin.match`, `plugin.resolve` et `plugin.add` (depuis le 2026-11-12, section 7.20), `engine.diagnostic`, `proxy.get` et `proxy.set` (phase 7, depuis le 2026-11-12), `rules.list` et `rules.set` (depuis le 2026-11-16, section 7.21), `hostkey.list`, `hostkey.accept` et `hostkey.remove` (depuis le 2026-11-17, section 7.22), `history.list`, `history.clear`, `events.subscribe`, `events.unsubscribe` et `sync.snapshot`. Les autres répondent « méthode inconnue » jusqu'à leur arrivée.
- **Dossier des téléchargements** (décision du 2026-11-07) : c'est un réglage du moteur, `downloads.dir`, et non plus une préférence de l'application, pour que l'extension, la CLI et l'interface distante ajoutent au même endroit.
  - `task.add` sans `destDir` va dans ce dossier ; s'il n'est pas réglé, dans le dossier « Téléchargements » du système ; s'il n'y en a aucun (serveur sans session), le refus est `DEST_NOT_WRITABLE`.
  - `settings.get` rend tous les réglages pris en charge, avec la valeur retenue (le dossier du système si aucun n'est enregistré) ; `keys` est ignoré pour l'instant. `settings.set` prend `values` : les clés acceptées sont `downloads.dir`, un dossier existant en chemin absolu, ou `null` pour revenir à celui du système, `downloads.preallocate`, un booléen (section 7.6 bis, depuis le 2026-11-08), `downloads.neighborChecksum`, un booléen (section 7.9, depuis le 2026-11-08), `history.enabled`, un booléen, et `history.keepDays`, un nombre de jours de 1 à 36 500 ou `null` pour sans limite (section 7.23, depuis le 2026-12-03 ; annoncés par `settings.updated`) ; les valeurs sont vérifiées toutes avant d'en changer une ; une autre clé est refusée par `INVALID_PARAMS`, un dossier invalide par `DEST_NOT_WRITABLE`. La réponse est celle de `settings.get`.
  - Un `destDir` donné à `task.add` doit aussi être un dossier existant, en chemin absolu (`DEST_NOT_WRITABLE`).
  - La CLI garde le dossier courant par défaut (`-o .`), comme les outils en ligne de commande.
- **En-têtes d'une tâche** (`headers` de `task.add`, depuis le 2026-11-07) : un objet `{nom: valeur}` de textes, envoyé avec chaque requête de la tâche (préparation et segments).
  - Au plus 32 en-têtes, chacun d'au plus 32 Kio ; noms et valeurs valides en HTTP, sans doublon (casse ignorée).
  - Refusés, car fixés par le moteur ou propres à une connexion : `Host`, `Range`, `If-Range`, `If-Match`, `If-None-Match`, `If-Modified-Since`, `If-Unmodified-Since`, `Accept-Encoding`, `Content-Length`, `Transfer-Encoding`, `Connection`, `Keep-Alive`, `Proxy-Connection`, `TE`, `Trailer`, `Upgrade` et `Expect`.
  - Un refus répond `INVALID_PARAMS`, sans citer de valeur.
  - `Cookie`, `Authorization` et `Proxy-Authorization` vont au coffre du système (section 5.1) ; s'il refuse, `SECRET_UNAVAILABLE`.
  - Une redirection vers un autre hôte n'emporte pas ces trois en-têtes. Le moteur n'ajoute jamais de `Referer` de lui-même : avant le 2026-11-07, après une redirection, la bibliothèque HTTP y mettait l'adresse qui redirige, signature comprise, à l'intention de l'hôte suivant.
  - La portée `add` suffit (relais de l'extension, section 4.5). `task.get` ne rend pas les en-têtes.
- **Torrent** (depuis le 2026-11-09, section 7.16) :
  - `sources[0]` porte soit `url`, soit `torrent`, le contenu d'un fichier `.torrent` en base64, jamais les deux (`INVALID_PARAMS`). Un `url` en `magnet:` fait aussi une tâche torrent. La tâche a pour source son lien magnet, déduit du fichier s'il le faut.
  - Un fichier invalide, un lien magnet sans empreinte BitTorrent v1, ou le même torrent qu'une tâche non terminée : `INVALID_PARAMS`. `headers`, `checksum` et `maxConnections` ne s'appliquent pas à un torrent : `INVALID_PARAMS`.
  - Une tâche, telle que la décrivent `task.get`, `task.list`, `task.added` et `sync.snapshot`, porte `kind` : `http` ou `torrent`.
  - FTP (section 7.22, depuis le 2026-11-17) : `url` peut être en `ftp://` ou `ftps://`. Une tâche FTP est de sorte `http` (téléchargement direct par segments, comme HTTP) ; son adresse dit le protocole. Elle n'a qu'une source (des miroirs ou des `pieces` : `INVALID_PARAMS`). Des identifiants écrits dans l'adresse (`ftp://nom:mot@hôte/…`) en sont retirés à l'ajout : l'adresse enregistrée n'en a plus, et ils deviennent l'en-tête `Authorization` (Basic) de la tâche, au coffre comme tout secret (section 5.1) ; un en-tête `Authorization` déjà donné passe avant. Une adresse FTP sans nom de fichier (dossier) : `URL_INVALID`. `task.update` avec `url`, les miroirs et `linkscan.probe` restent en HTTP(S).
  - `task.update` refuse `checksum`, `destDir`, `fileName` et `url` pour un torrent (`INVALID_PARAMS`). Son `speedLimitBps` vaut à la prochaine reprise de la tâche : librqbit ne change pas la limite d'un torrent en cours.
  - `task.setFiles` (`taskId`, `selected[]`, les rangs des fichiers choisis ; portée `control`) : seulement pour un torrent préparé (fichiers connus), en file, en cours, en pause, en attente ou en échec ; au moins un fichier, rangs connus (`INVALID_PARAMS` sinon). Rend la tâche, avec sa nouvelle taille (celle des fichiers choisis) ; annoncé comme une préparation (`task.updated`). Une exécution en cours suit le nouveau choix.
  - `task.get` avec `include: ["files"]` ajoute `files[]` : `index`, `path` (chemin dans le torrent, composants nettoyés et séparés par `/`), `length`, `selected`, `doneBytes` (indication ; la taille du fichier pour un fichier choisi, une fois le torrent reçu en entier, depuis l'étape 5a). Vide pour une tâche HTTP.
  - `task.progress` porte, pour un torrent, `uploadedBytes` (cumulés) et `uploadBps`.
  - `limits.set` et `limits.get` : `uploadBps`, limite d'envoi globale ; annoncée par `limits.updated`, avec `downloadBps`. La limite globale de réception vaut aussi pour les torrents, par le limiteur de librqbit, à part de celle du HTTP.
  - Réglages (`settings.get`, `settings.set`) : `torrent.ratioLimit` (nombre positif ou nul, `null` pour sans limite ; 1 par défaut ; `settings.updated`) et `torrent.upnp` (booléen, faux par défaut ; vaut à la prochaine ouverture de la session).
  - `engine.setNetwork` accepte `metered` (booléen, faux par défaut) ; `engine.network` et `sync.snapshot` (`networkMetered`) le rendent (section 7.16).
  - Réglage `torrent.interface` (étape 3d, 2026-11-09) : nom de l'interface réseau des torrents (VPN), 1 à 256 caractères sans caractère de contrôle, ou `null` (aucune, par défaut) ; `settings.updated`. `sync.snapshot` porte `torrentInterfaceUp` (l'interface est là, ou aucune n'est demandée), et la notification `engine.torrentInterface` (`up`, sujet `queues`) en annonce chaque changement (section 7.16).
  - `torrent.interfaces` (portée `admin`, étape 5b, 2026-11-09) : `items`, les noms des interfaces réseau de la machine qui ont une adresse utilisable, hors boucle locale, triés ; pour choisir `torrent.interface`.
- **Vidéo, étape 4a** (2026-11-09, section 7.17) :
  - `media.tools` (portée `read`) et `media.installTools` (portée `admin` : elle télécharge et installe des programmes) ; notification `media.tools` (sujet `queues`), avec les mêmes champs que `media.tools` et `rev`, à chaque début, fin ou échec d'une installation.
  - Réglage `media.autoUpdate` (booléen, vrai par défaut ; `settings.updated`) : mise à jour automatique de yt-dlp.
  - Réglage `media.engineHls` (booléen, vrai par défaut ; `settings.updated`, depuis le 2026-12-11, section 7.17) : HLS par le moteur ; faux, yt-dlp télécharge tous les flux fragmentés. Réglage caché : aucune interface ne le montre, `auro config` le change.
  - Réglages `remote.enabled` et `remote.allowPrivate` (booléens, faux par défaut, depuis le 2026-11-11, section 7.19) : écoute de l'interface distante ; réseau interne permis aux connexions à jeton.
  - Réglage `remote.listen` (texte `adresse:port`, `127.0.0.1:7380` par défaut, null pour y revenir ; `settings.updated`, depuis le 2026-11-11) : écoute de l'interface distante, qui s'y déplace aussitôt.
  - Réglage `remote.hosts` (liste de noms DNS ou d'adresses IP, 32 au plus, null ou liste vide pour aucun ; `settings.updated`, étape 3b) : noms ajoutés de l'interface distante, acceptés dans `Host` et portés par le certificat fabriqué.
  - Réglages `remote.tlsCert` et `remote.tlsKey` (chemins absolus de fichiers PEM, donnés ensemble, ou tous deux null pour le certificat fabriqué par le moteur ; `settings.updated`, étape 3b) : certificat fourni de l'interface distante, lu à chaque ouverture de l'écoute ; la clé n'est jamais copiée en base.
  - Hors de Windows et Linux, les méthodes de la vidéo rendent `CAPABILITY_MISSING`.
- **Vidéo, étape 4b** (2026-11-09, section 7.17) : `media.probe` (portée `add`) ; erreurs `TOOLS_MISSING` (-32031) et `EXTRACTOR_FAILED` (-32032) ; `engine.warning` porte aussi `YTDLP_UPDATED` et `YTDLP_UPDATE_FAILED`, sujet `queues`.
- **Vidéo, étape 4c** (2026-11-09, section 7.17) : `task.add` accepte `media` à la place de `sources` : `pageUrl`, et facultatifs `format` (sélecteur de yt-dlp, 1 à 200 caractères ; `bv*+ba/b` par défaut), `container` (`mp4`, `mkv`, `webm`), `subtitles` (au plus 20 codes de langue), `title` (nom affiché en attendant la résolution). `media` et `sources` ensemble sont refusés ; sans outils, `TOOLS_MISSING`. La tâche porte `kind: media`. Capacité `media` dans `engine.hello` sous Windows et Linux.
- **Vidéo, étape 4e** (2026-11-09, section 7.17) : `engine.warning` porte `SUBTITLES_MISSING` quand une vidéo se termine sans certains des sous-titres demandés, avec le champ facultatif `taskId` (la tâche concernée ; absent pour un avertissement du moteur entier).
- **Analyse de liens, phase 6, étape 2a** (2026-11-11, section 7.18 ; portée `add`) : `linkscan.run` reçoit `text` (4 Mio au plus : texte collé, liste importée) ou `pageUrl` (page lue par le moteur) et rend `links[]` : `url` (absolue, sans ancre), `name` (nettoyé), `ext` (minuscules, ou `null`), `kind` (`file`, `page` ou `magnet`) ; pour une page, aussi `pageUrl`, son adresse après les redirections. Le paramètre `filters` de l'esquisse d'origine n'existe pas : les clients filtrent eux-mêmes (décision du 2026-11-11, section 7.18). `linkscan.probe` reçoit `urls[]` (1 à 50) et rend pour chacune `size` et `name` (ceux du serveur, `null` si inconnus) et `kind` (`page` si le serveur annonce `text/html` ou XHTML sans nom de fichier, `file` s'il annonce un autre type ou un nom par `Content-Disposition`, `null` s'il ne dit rien ; depuis le 2026-11-11), ou `error` (`code`, `message` : `URL_INVALID`, `SOURCE_UNREACHABLE`). `task.addBatch` reçoit `items[]` (1 à 1 000 paramètres de `task.add`) ; chaque élément est ajouté ou refusé pour lui-même. Une page injoignable : `SOURCE_UNREACHABLE` ; une réponse autre que 200 ou plus de 4 Mio : `INVALID_PARAMS`.
- **Metalink, phase 6, étape 1d** (2026-11-11, section 7.7 ; portée `add`, comme `task.add`) : `metalink.read` reçoit `data` (contenu du fichier en base64) ou `url` (adresse HTTP(S) que le moteur lit lui-même, 4 Mio au plus, sans en-têtes ni identifiants) et rend `format` (`"4"` ou `"3"`), `files[]` (`index`, `name`, `path` avec ses dossiers séparés par `/`, `size` ou `null`, `checksum` ou `null`, `urls[]` dans l'ordre retenu, la première étant la référence, `droppedUrls`) et `ignored[]` (`name`, `reason`) ; lu à une adresse, il rend aussi `data`, pour que l'ajout porte sur ce même document. `metalink.add` reçoit `data` ou `url` et crée une tâche HTTP par fichier choisi (`select[]`, tous sinon) : référence et miroirs, empreinte, nom, sous-dossiers créés sous `destDir` ; `idempotencyKey` devient `<clé>#<rang>` pour chaque fichier. Il rend `tasks[]` (`index`, `path`, `taskId`) et `errors[]` (`index`, `path`, `code`, `message`, le code qu'aurait eu `task.add`) : un fichier refusé n'empêche pas les autres. Un document illisible, sans fichier utilisable, ou une adresse qui ne rend pas de Metalink : `INVALID_PARAMS` ; une adresse injoignable : `SOURCE_UNREACHABLE` ; un rang inconnu dans `select` : `INVALID_PARAMS`, avant tout ajout.
- **Miroirs, phase 6, étape 1a** (2026-11-10, section 7.7) : `task.add` accepte plusieurs `sources` : la première est la référence, les suivantes des miroirs, toutes des adresses HTTP(S) (une même adresse deux fois, un lien magnet, un `.torrent` ou une vidéo avec miroirs : `INVALID_PARAMS`), 16 au plus. `task.addSource` (`taskId`, `url` ; portée `control`) rend `sourceId` ; un miroir d'un autre fichier est refusé par `SOURCE_MISMATCH`, un miroir injoignable par `SOURCE_UNREACHABLE`, une tâche terminée ou annulée par `INVALID_STATE`. `task.get` avec `include: ["sources"]` donne pour chaque source `sourceId`, `url`, `acceptsRanges`, `rank`, `state` (`unknown`, `ok`, `slow`, `failed`), `avgBps`, `failCount` et `lastError`.
- **Vidéo, étape 5c** (2026-11-09) : `task.update` refuse `checksum`, `destDir`, `fileName` et `url` pour une vidéo (`INVALID_PARAMS`), comme pour un torrent : l'empreinte d'un fichier assemblé sur place n'est publiée nulle part, ses sous-titres ne suivraient pas un déplacement, et l'adresse d'une vidéo est celle de sa page, relue à chaque exécution.
- **Paramètres refusés** : un paramètre prévu mais pas encore pris en charge est refusé par `CAPABILITY_MISSING`, et non ignoré en silence. Cela concerne :
  - dans `task.add` : rien depuis la phase 6 (plusieurs sources, des miroirs, depuis le 2026-11-10, section 7.7 ; `fileName` est pris en charge depuis le 2026-11-08, section 7.12 ; `checksum` depuis le 2026-11-08, section 7.9) ; dans `task.addSource`, `rank` ;
  - dans `task.update` : `maxConnections`. Sont pris en charge `speedLimitBps` ; `destDir` et `fileName` (section 7.12) ; `url` (section 7.13, depuis le 2026-11-08) ; `checksum` (section 7.9, depuis le 2026-11-08). Chacun de ces quatre groupes passe par un appel séparé (`INVALID_PARAMS` sinon) : chaque opération est vérifiée en entier avant de rien changer, mais pas leur combinaison ;
  - (`uploadBps` de `limits.set` était refusé jusqu'au 2026-11-09 ; il est pris en charge depuis, avec les torrents.)
- **Limites de débit** (`speedLimitBps`, `downloadBps`) : un entier d'au moins 1, en octets par seconde.
  - Dans `task.update`, `queue.update` et `limits.set`, `null` retire la limite et un paramètre absent la laisse telle quelle.
  - Une nouvelle limite s'applique aussitôt aux tâches en cours (section 7.6).
  - `task.update` annonce `task.updated`, avec `taskId` et les seuls champs modifiés.
  - Un changement de la limite globale est annoncé par `limits.updated`, sujet `queues`, avec une nouvelle révision (depuis le 2026-11-07 ; avant, rien ne l'annonçait). `sync.snapshot` porte les limites dans `limits`.
- **Nom et taille d'une tâche** (depuis le 2026-11-07) : `task.added` les ignore encore,
  la préparation les apprend (section 7.1). Après chaque préparation, le moteur annonce
  `task.updated` avec `fileName`, `displayName` et `totalBytes`, et une nouvelle révision ;
  avec `destDir` aussi depuis le 2026-11-17, puisqu'une règle de rangement choisit le
  dossier à la préparation (section 7.21).
  `displayName` est le nom affiché de la tâche : celui du fichier, ou le titre d'une vidéo
  (depuis le 2026-11-09, étape 5a ; avant, le nom du fichier même pour une vidéo).
  L'annonce peut suivre la fin d'une tâche rapide. Un client qui ouvre le fichier d'une
  tâche prend ce `fileName`, qui peut différer du nom de l'adresse (« nom (1).bin »).
- **Dates d'une tâche** (depuis le 2026-11-07) : une tâche, telle que la décrivent
  `task.get`, `task.list`, `task.added` et `sync.snapshot`, porte `createdAt` et
  `finishedAt` (millisecondes Unix, section 5.1). `finishedAt` vaut `null` tant que la
  tâche n'est pas terminée, en échec ou annulée, et redevient `null` quand elle repart.
  `task.stateChanged` ne la porte pas : un client la date à la réception, et l'instantané
  suivant donne celle du moteur.
- **Détail d'une tâche** (`task.get` avec `include`, depuis le 2026-11-07) :
  - `segments` ajoute `segments[]` : `idx`, `start` et `end` (octets, bornes incluses),
    `doneBytes` et `receiving`. Pour un segment qu'une connexion reçoit en ce moment
    (`receiving` vrai), `doneBytes` compte les octets reçus, sinon ceux vidés sur disque
    au dernier point de contrôle. Un segment en cours de réception porte aussi
    `sourceId`, la source qui l'envoie (miroirs, section 7.7 ; depuis le 2026-11-11) ;
    les autres ne l'ont pas. Un client qui veut suivre la carte des connexions
    rappelle `task.get` (une fois par seconde suffit) ;
  - `sources` ajoute `sources[]` : `url` et `acceptsRanges` (`null` avant la
    préparation). `acceptsRanges` faux signale un téléchargement sans reprise possible
    (F-04). L'adresse peut porter un jeton : un client l'affiche sans la journaliser
    (section 8.2) ;
  - une tâche terminée n'a plus de segments ; ses sources restent depuis le 2026-11-07
    (section 5.6, règle 4 ; ce paragraphe disait le contraire jusqu'au 2026-11-08) ;
  - `files` (torrents) : depuis le 2026-11-09, voir « Torrent » plus haut (avant :
    `CAPABILITY_MISSING`) ; une valeur inconnue : `INVALID_PARAMS`.
- **Retéléchargement** (`task.restart`, depuis le 2026-11-07 ; portée `control`) : section 5.5 pour les états.
  - Le `.part` est supprimé ; avec `deleteFiles`, le fichier final d'une tâche terminée aussi, et le nouveau téléchargement reprend son nom. Sans, l'ancien fichier reste (le moteur n'écrase jamais un fichier) et le nouveau prend un autre nom (« nom (1).ext »).
  - Annonce : `task.updated` avec `fileName`, `totalBytes`, `errorCode` et `errorDetail` à `null` et `doneBytes` à 0, puis `task.stateChanged` vers `queued`.
  - Une tâche sans adresse (terminée avant le 2026-11-07) est refusée par `INVALID_PARAMS`.
  - Les cookies d'une tâche terminée ont été effacés à sa fin (section 5.1) : un fichier qui demande d'être connecté se relance depuis le navigateur.
  - L'application : « Retélécharger… » dans le menu contextuel, avec une case « Remplacer le fichier déjà téléchargé », cochée par défaut (décision du 2026-11-07).
  - Un nom choisi par l'utilisateur (section 7.12) est gardé, contrairement au nom appris du serveur.
- **Déplacer/Renommer** (`task.update` avec `destDir` et `fileName`, depuis le 2026-11-08 ; portée `control`) : section 7.12.
  - Une tâche porte `moving`, vrai pendant une copie vers un autre volume.
  - Une tâche porte `publicOnly` (depuis le 2026-11-11, section 7.19) : ajoutée, ou modifiée (adresse, miroir), par une connexion à jeton ; elle ne joint que le réseau public, pour toute sa vie.
  - Une tâche porte `insecureRedirect` (depuis le 2026-11-23, section 8.1) : sa préparation a suivi une redirection de HTTPS vers HTTP ; le fichier arrive sans chiffrement.
  - Une tâche porte `host` (depuis le 2026-12-14, phase 9, section 7.23) : l'hôte de sa source préférée, `null` pour un lien magnet ; la recherche `site:` de la liste s'en sert. Le nom d'hôte seul, jamais l'adresse (section 8.2).
  - Déjà téléchargé (F-46, section 7.23, étape 8.4a, depuis le 2026-12-03) : `task.add` avec `checkDuplicate: true` refuse une adresse déjà dans la bibliothèque, terminée (l'adresse de la tâche comparée telle quelle, ou la page d'une vidéo ; ni un `.torrent` donné en contenu, ni une copie de site), par `ALREADY_DOWNLOADED`, dont `data.entry` est l'entrée de `history.list` (la plus récente) pour une connexion de portée `read` ou plus, absent sinon (un jeton « ajout seulement » ne lit pas la bibliothèque). La clé d'idempotence passe avant : un ajout rejoué rend sa tâche. À la préparation d'une tâche HTTP(S) ou FTP ainsi ajoutée, un fichier terminé de même nom (celui du serveur, ou `fileName`) et de même taille (connue) met la tâche en pause, cause `duplicate`, avant de prendre le nom (aucun `.part`) ; `duplicateOf` de la tâche donne l'entrée trouvée ; « Reprendre » (`task.resume`) continue sans revérifier, la vérification étant retirée dans la transaction de la pause. Sans `checkDuplicate`, rien ne change (clients de la version 1).
  - Annonce : `task.updated` avec `destDir`, `fileName`, `displayName` et `moving` ; avec `moveError` en plus si une copie échoue (la tâche est restée à sa place).
  - L'application : « Déplacer/Renommer… » dans le menu contextuel ; nom et dossier, l'erreur éventuelle dans la boîte.
- **Empreinte attendue** (`checksum` de `task.add` et de `task.update`, depuis le 2026-11-08 ; portée `add` pour l'ajout, `control` pour la modification) : section 7.9.
  - Forme : `{"algo": "sha256" | "sha1" | "md5", "value": "…"}`, valeur en hexadécimal (64, 40 ou 32 chiffres), majuscules acceptées et rendues en minuscules ; une forme fausse est refusée par `INVALID_PARAMS`.
  - Rendue, elle porte aussi `source` (depuis le 2026-11-08) : le nom du fichier voisin où le moteur l'a lue (« SHA256SUMS », « image.iso.sha256 »), ou `null` pour une empreinte donnée par l'utilisateur. `source` est ignoré à l'entrée : une empreinte donnée par `task.add` ou `task.update` est celle de l'utilisateur.
  - Une tâche, telle que la décrivent `task.get`, `task.list`, `task.added` et `sync.snapshot`, porte `checksum` : cet objet, ou `null`.
  - `task.update` avec `checksum` à `null` la retire. Refusé par `INVALID_STATE` pendant `verifying`, et pour une tâche terminée ou annulée. Annonce : `task.updated` avec `checksum`.
  - Empreinte trouvée dans un fichier voisin (section 7.9) : annoncée par le `task.updated` de la préparation (avec `fileName` et `totalBytes`), qui porte alors `checksum`. Un retéléchargement l'oublie ; son `task.updated` porte `checksum` (celle de l'utilisateur, ou `null`).
  - Les clients acceptent aussi « sha256:… », « sha1:… », « md5:… », ou la valeur seule, dont la longueur donne l'algorithme (`auro add --checksum`, `auro checksum`, champ « Empreinte attendue » de l'application), et envoient la forme du protocole.
- **Actualiser l'adresse** (`task.update` avec `url`, depuis le 2026-11-08 ; portée `control`) : section 7.13. Annonce : `task.updated` avec `displayName`. L'application : « Actualiser l'adresse… » ; elle relance une tâche en échec une fois l'adresse acceptée.
- **Historique** (`history.list`, `history.clear`, F-35, depuis le 2026-11-08) :
  - Une entrée par fin : une tâche terminée a la sienne à sa fin ; une tâche en échec ou annulée, à son retrait de la liste (section 5.6, règle 4), pour ne jamais être à la fois dans la liste et dans l'historique (décision du 2026-11-08, confirmée par l'utilisateur). Une tâche retéléchargée puis terminée de nouveau en a deux.
  - `history.list` rend `items[]`, les plus récentes d'abord : `historyId`, `taskId` (la tâche peut avoir été retirée), `displayName`, `finalPath` (tâche terminée ; il suit « Déplacer/Renommer »), `totalBytes`, `sourceHost` (le nom d'hôte, jamais l'adresse, section 8.2), `finalState`, `sha256` (SHA-256 du fichier calculée à la fin, sections 7.9 et 7.23, depuis le 2026-12-03 ; avant, seulement une empreinte SHA-256 vérifiée ; `null` pour un torrent de plusieurs fichiers, une copie de site, une fin sans fichier ou une entrée d'avant), `finishedAt` (millisecondes Unix).
  - Bibliothèque (section 7.23, depuis le 2026-12-03, migrations 22 et 24) : chaque entrée rend aussi `kind` (sorte de la tâche : `http`, `torrent`, `media`, `site` ; `null` pour une entrée d'avant la migration 24 dont la tâche était retirée), `url` (adresse d'origine entière : la source de rang le plus faible, lien magnet d'un torrent, page d'une vidéo ou d'une copie de site ; `null` pour une entrée d'avant la migration dont la tâche était retirée), `pageUrl` (page d'un plugin, sinon le `Referer` en clair donné à l'ajout), `tags[]` (ordre alphabétique) et `note`. Ces champs se lisent à toute portée (décision du 2026-12-03). Ils ne vont jamais dans un journal ni dans le diagnostic.
  - Doublons (étape 8.4a, depuis le 2026-12-03) : `duplicates: true` ne garde que les entrées dont la SHA-256 est aussi celle d'une autre entrée ; `sha256` (hexadécimal, casse ignorée), les entrées de cette empreinte : les copies d'un même fichier. Dans l'ordre habituel (plus récentes d'abord), par pages.
  - Filtres de `history.list` (étape 8.3a, depuis le 2026-12-03), qui se combinent : `after` (fin à partir de cette date, millisecondes Unix), `minSize` et `maxSize` (octets ; une entrée de taille inconnue est écartée), `host` (le site ou l'un de ses sous-domaines, casse ignorée ; un nom entier : `ample.org` ne trouve pas `exemple.org`), `types[]` (types de fichier des règles, section 7.21, calculés d'après le nom comme la page : archives en parties comprises ; fonction SQLite `auro_category`), `states[]` (`completed`, `failed`, `cancelled`). Un type ou un état inconnu : `INVALID_PARAMS`. Chaque entrée rend aussi `present` : vrai si son fichier est encore à son emplacement, faux s'il est introuvable, `null` sans fichier ; lu à chaque demande. La recherche reste un parcours de la table (`instr`) : l'index plein texte (FTS5) prévu par le plan ne s'ajoutera que si une mesure le demande (choix par défaut du 2026-12-03).
  - `history.locate` (portée `control`, canal local seulement : le chemin est celui de la machine du moteur ; une connexion à jeton reçoit `UNAUTHORIZED`) : `historyId` et `path`, chemin absolu d'un fichier. Accepté seulement si c'est le même fichier : sa SHA-256 égale celle de l'entrée, ou, pour une entrée sans empreinte, sa taille égale la sienne (choix par défaut du 2026-12-03) ; sinon `INVALID_PARAMS`, rien ne change. L'entrée prend ce chemin (la tâche, si elle est encore dans la liste, garde le sien). Rend l'entrée.
  - `history.update` (portée `control`) : `historyId`, et `tags` (remplace tous les tags : 32 au plus, 64 caractères chacun, sans virgule ni caractère de contrôle ; bords retirés, doublons sans égard à la casse gardés une fois) ou `note` (4 000 caractères au plus, sauts de ligne et tabulations permis ; vide ou `null` l'efface). Rend l'entrée ; une entrée inconnue ou une valeur refusée : `INVALID_PARAMS`. Rien n'est annoncé.
  - Paramètres : `query`, texte cherché dans le nom, le chemin, l'hôte, l'adresse, la page, la note et les tags, sans égard à la casse des lettres ASCII ; `search` (phase 9, depuis le 2026-12-14), texte à syntaxe lu par le moteur (section 7.23, « Recherche à syntaxe » : mots en ET sans casse ni accents, phrase, exclusion, mots-clés ; un mot-clé illisible est cherché comme du texte, jamais `INVALID_PARAMS`), en ET avec les autres filtres, `query` compris (fonction SQLite `auro_fold`) ; `tag`, seulement les entrées qui ont ce tag (entier, casse ignorée) ; `before`, seulement les entrées finies avant cette date (millisecondes Unix) ; `limit` et `cursor`, comme `task.list` : `nextCursor` vaut `null` sur la dernière page.
  - `history.clear` efface tout, ou les entrées finies avant `before` ; il rend `removed`, leur nombre. Ni les tâches ni les fichiers ne sont touchés. Rien n'est annoncé : un client relit l'historique quand il l'affiche.
  - `history.stats` (portée `read`, phase 9, depuis le 2026-12-14 ; section 7.23, « Statistiques ») : les filtres de `history.list` (`search` compris), sans `limit` ni `cursor`, sur les seules entrées terminées. Rend `total`, `months[]` (`month` « AAAA-MM », heure locale du moteur, les 12 plus récents qui ont des entrées, puis `null` pour « avant »), `types[]` (`type`, du plus gros volume au plus petit) et `sites[]` (`host` en minuscules, les 10 plus gros volumes, puis `host` à `null` avec `other: true` pour « autres sites », puis `host` à `null` sans `other` pour « sans site ») ; chaque ligne porte `count`, `bytes` (tailles connues) et, sauf les types, `bytesPerSecond` (ou `null`). Clients : boîte « Statistiques » de la bibliothèque, `auro stats [recherche] [--json]`.
  - Clients : `auro history [texte] [--tag T] [--csv] [--clear]` (adresse sans identifiants, tags et note sous chaque entrée, et les 8 derniers caractères de son identifiant après « # » ; le CSV ajoute l'adresse, la page, les tags séparés par « ; », la note et l'identifiant), `auro history edit <id> [--tags a,b] [--note …] [--clear-note]` (identifiant entier, ou ses derniers caractères, 8 au moins) ; filtres `--type documents,video`, `--site`, `--min-size`, `--max-size`, `--since AAAA-MM-JJ` (minuit, heure locale), `--state`, `--duplicates` (étape 8.4a) ; `auro add` et `auro get` vérifient la bibliothèque, sauf `--force` (refus en code 1 avec le fichier déjà là, ou pause avant de télécharger, F-46) ; « introuvable » sous une entrée dont le fichier manque ; `auro history locate <id> <fichier>` (`auro search`, prévu par le plan, n'est pas ajouté : `auro history` fait cette recherche) ; dans l'application, le bouton « Historique » (recherche, « Exporter en CSV… », « Effacer l'historique… »), devenu « Bibliothèque » à l'étape 8.3b (section 7.23). L'export de l'application sépare les champs par des points-virgules en français, des virgules en anglais, avec la marque d'ordre des octets UTF-8 (pour les tableurs) ; celui de la CLI, par des virgules (RFC 4180). Décision du 2026-11-08, confirmée par l'utilisateur. Dans les deux, une valeur qui commence par `=`, `+`, `-`, `@`, une tabulation ou un retour chariot prend une apostrophe devant, pour qu'un tableur ne la lise pas comme une formule (audit S2 de la porte de la phase 8, décision de l'utilisateur du 2026-12-05 : un nom de fichier vient du serveur, une note peut venir d'un jeton).
  - Réglages (depuis le 2026-12-03) : `history.enabled` (vrai par défaut ; faux, mode « sans historique », section 8.2 : ni la fin ni le retrait d'une tâche n'écrivent d'entrée ; les entrées déjà là restent) et `history.keepDays` (durée de conservation, section 5.6, règle 6).
- **Retrait** (`task.remove`, depuis le 2026-11-07) :
  - seules les tâches finies (`completed`, `failed`, `cancelled`) se retirent ; les autres
    sont refusées par `INVALID_STATE` et s'annulent d'abord ;
  - la ligne `history` reste ; une tâche en échec ou annulée, qui n'en a pas encore, reçoit
    la sienne au retrait, dans la même transaction (section 5.6, règle 4) ;
  - avec `deleteFiles`, le fichier est supprimé avant la tâche : le fichier final d'une
    tâche terminée, le `.part` des autres. Si la suppression échoue, la tâche reste ;
  - chaque retrait est annoncé par `task.removed` (sujet `tasks`), avec une nouvelle
    révision ;
  - le résultat porte `removed`, le nombre de tâches retirées, en plus de `taskIds` et
    `errors`, comme les autres actions groupées.
- **Résultat d'une action groupée** : `task.pause`, `task.resume` et `task.cancel` renvoient `taskIds[]`, les tâches acceptées, et `errors[]`, chaque refus avec `taskId`, `code` et `message`. Une tâche refusée n'empêche pas les autres.

### 6.6 Exemple d'échange

```json
--> {"jsonrpc":"2.0","id":7,"method":"task.add","params":{
      "sources":[{"url":"https://example.org/image.iso"}],
      "queueId":"018f3c2e-7a10-7b4c-9d21-5f1e8a90b3c4",
      "destDir":"/home/alice/Téléchargements",
      "checksum":{"algo":"sha256","value":"9f86d0…"},
      "idempotencyKey":"ext-4c1a9e"}}
<-- {"jsonrpc":"2.0","id":7,"result":{"taskId":"018f3c31-02d4-7e88-a6b0-3c7d9e12f450"}}
<-- {"jsonrpc":"2.0","method":"task.stateChanged","params":{
      "rev":1043,"taskId":"018f3c31-02d4-7e88-a6b0-3c7d9e12f450",
      "from":"queued","to":"active"}}
<-- {"jsonrpc":"2.0","method":"task.progress","params":{"rev":1043,"items":[
      {"taskId":"018f3c31-02d4-7e88-a6b0-3c7d9e12f450","doneBytes":52428800,
       "totalBytes":1073741824,"bps":38000000,"connections":8,"etaS":27}]}}
```

### 6.7 Erreurs de protocole

Les erreurs suivent JSON-RPC : `code` numérique, `message` lisible, et `data.code` en texte stable sur lequel les clients peuvent s'appuyer.

| Code | `data.code` | Cas |
| --- | --- | --- |
| -32700 à -32600 | (standard JSON-RPC) | Message mal formé, méthode inconnue, paramètres invalides. Depuis le 2026-11-23 : un message qui n'est pas de l'UTF-8 valide est illisible (-32700, audit R11) ; une requête invalide reçoit toujours -32600, `id` à `null` s'il manque ou ne se lit pas (audit R8) |
| -32001 | `UNAUTHORIZED` | Jeton absent, invalide ou sans la portée requise |
| -32002 | `PROTOCOL_UNSUPPORTED` | Aucune version de protocole commune |
| -32010 | `TASK_NOT_FOUND` | Identifiant de tâche inconnu |
| -32011 | `INVALID_STATE` | Transition interdite depuis l'état actuel de la tâche |
| -32012 | `QUEUE_NOT_FOUND` | Identifiant de file inconnu |
| -32013 | `SCHEDULE_NOT_FOUND` | Identifiant de planification inconnu (depuis le 2026-11-07) |
| -32014 | `LOGIN_NOT_FOUND` | Identifiants de site inconnus (depuis le 2026-11-08, section 7.14) |
| -32020 | `URL_INVALID` | Adresse non reconnue ou schéma non pris en charge |
| -32021 | `DEST_NOT_WRITABLE` | Dossier de destination inaccessible en écriture |
| -32022 | `INSUFFICIENT_SPACE` | Espace disque insuffisant pour la taille annoncée |
| -32023 | `SECRET_UNAVAILABLE` | Le coffre du système a refusé un secret de `task.add` (depuis le 2026-11-07) |
| -32024 | `FILE_EXISTS` | Un fichier porte déjà ce nom à la destination (depuis le 2026-11-08, section 7.12) |
| -32025 | `FILE_MISSING` | Le fichier d'une tâche terminée n'existe plus : rien à déplacer (section 7.12) |
| -32026 | `MOVE_FAILED` | Le système a refusé le déplacement : fichier ouvert par un autre programme, droits (section 7.12) |
| -32027 | `SOURCE_MISMATCH` | La nouvelle adresse donne un fichier d'une autre taille (section 7.13) |
| -32028 | `SOURCE_UNREACHABLE` | La nouvelle adresse ne répond pas, ou refuse (section 7.13) |
| -32030 | `CAPABILITY_MISSING` | Fonction non disponible dans ce moteur (torrent, vidéo) |
| -32031 | `TOOLS_MISSING` | yt-dlp ou ffmpeg n'est pas installé : `media.installTools` (depuis le 2026-11-09, section 7.17) |
| -32032 | `EXTRACTOR_FAILED` | yt-dlp n'a pas pu lire la page ; message sans l'adresse (section 7.17) |
| -32029 | `DEST_FORBIDDEN` | Connexion à jeton : dossier hors de celui des téléchargements (section 7.19, depuis le 2026-11-11) |
| -32033 | `ADDRESS_FORBIDDEN` | Connexion à jeton : adresse du réseau interne (écrite telle quelle, ou résolue ainsi), sauf `remote.allowPrivate` (section 7.19, depuis le 2026-11-11) |
| -32034 | `PLUGIN_FAILED` | Un plugin s'est arrêté (limite de calcul, de mémoire, de pile), a rendu une sortie refusée, ou n'a trouvé aucun lien (section 7.20, depuis le 2026-11-12) |
| -32035 | `PLUGIN_NOT_FOUND` | Plugin inconnu, aucun plugin activé pour ce site, ou résolution expirée (section 7.20) |
| -32036 | `PLUGIN_CHOICE` | `task.add` d'une page dont le plugin trouve plusieurs liens : les choisir par `plugin.resolve` et `plugin.add` (section 7.20) |
| -32037 | `CRAWL_NOT_FOUND` | Exploration inconnue de cette connexion, ou oubliée (section 7.18 bis, conçue le 2026-11-26) |
| -32038 | `CRAWL_BUSY` | Déjà 4 explorations en cours dans le moteur (section 7.18 bis) |
| -32039 | `PROJECT_NOT_FOUND` | Projet inconnu (section 7.18 quater, depuis le 2026-11-27) |
| -32040 | `PROJECT_EXISTS` | Un autre projet porte déjà ce nom, sans tenir compte de la casse (section 7.18 quater) |
| -32041 | `ALREADY_DOWNLOADED` | `task.add` avec `checkDuplicate` : l'adresse est déjà dans la bibliothèque ; `data.entry` : l'entrée, pour une portée `read` ou plus (section 7.23, depuis le 2026-12-03) |
| -32042 | `NOTIFY_NOT_FOUND` | Destination des notifications inconnue (section 7.24, depuis le 2026-12-15) |
| -32043 | `ARCHIVE_UNSUPPORTED` | Pas une archive reconnue, ou méthode de compression de son en-tête inconnue (section 7.25, depuis le 2026-12-15) |
| -32044 | `ARCHIVE_DAMAGED` | Structure de l'archive invalide (section 7.25) |
| -32045 | `ARCHIVE_AFTER_DOWNLOAD` | Contenu lisible seulement après le téléchargement : RAR, TAR ou fichier compressé, serveur sans plages, fichier changé entre deux lectures, répertoire trop grand (section 7.25) |
| -32046 | `SCAN_NO_KEY` | `scan.virustotal` sans clé VirusTotal réglée (section 7.26, depuis le 2026-12-16) |
| -32047 | `SCAN_KEY_REFUSED` | Clé VirusTotal refusée par le service (`401`, `403`) (section 7.26) |
| -32048 | `SCAN_RATE_LIMITED` | Limite de requêtes de la clé VirusTotal atteinte (`429`) : réessayer plus tard (section 7.26) |

`INSUFFICIENT_SPACE` n'est pas encore renvoyé : `task.add` ne connaît pas la taille, que seule la préparation apprend (section 7.1). Un manque de place met la tâche en pause, cause `disk_full`, code `DISK_FULL` (sections 6.8 et 7.6 bis).

### 6.8 Codes d'erreur d'une tâche

Quand une tâche échoue, `error_code` indique la cause. Le moteur décide seul s'il réessaie, selon la colonne « Réessai ».

| `error_code` | Réessai | Signification |
| --- | --- | --- |
| `NET_UNREACHABLE` | oui | Réseau coupé ou hôte injoignable |
| `NET_TIMEOUT` | oui | Délai dépassé |
| `HTTP_STATUS` | selon le statut | Réessai pour 408, 429 et 5xx ; échec définitif pour 401, 403, 404 et 410 |
| `TLS_INVALID_CERT` | non | Certificat refusé |
| `TLS_UNAVAILABLE` | non | HTTPS impossible : la vérification des certificats n'est pas initialisée (sous Android, si le moteur tourne sans l'application, qui l'initialise au démarrage ; section 7.5) |
| `RANGE_UNSUPPORTED` | non bloquant | Bascule en un seul flux, la reprise sera impossible |
| `FILE_CHANGED` | non | Le fichier distant a changé ; la tâche attend la décision de l'utilisateur |
| `DISK_FULL` | après libération | Plus d'espace ; la tâche reprend quand l'espace revient |
| `DEST_PERMISSION` | non | Écriture refusée dans le dossier |
| `DISK_IO` | non | Autre erreur de lecture, d'écriture ou de renommage sur le disque |
| `CHECKSUM_MISMATCH` | non | L'empreinte du fichier final diffère de celle attendue |
| `SECRET_UNAVAILABLE` | oui | Le coffre du système n'a pas rendu un secret de la tâche (trousseau verrouillé ; depuis le 2026-11-07) |
| `AUTH_REQUIRED` | non | Le serveur demande une identification (`401` avec `WWW-Authenticate`) et aucun identifiant de site ne convient (depuis le 2026-11-08, section 7.14) |
| `AUTH_FAILED` | non | Le serveur refuse les identifiants du site, ou demande Basic sur une connexion non chiffrée (section 7.14) |
| `INTERNAL` | non | Erreur du moteur lui-même (base illisible, incohérence, panique d'une exécution) ; détail dans `error_detail`. La tâche ne repart qu'à la demande de l'utilisateur |
| `TORRENT_SESSION` | oui | La session des torrents ne démarre pas (port d'écoute pris, réseau) ; depuis le 2026-11-09, section 7.16 |
| `TORRENT_FAILED` | non | Erreur du torrent lui-même : métadonnées invalides, refus de la bibliothèque, même torrent déjà en cours ; depuis le 2026-11-09, section 7.16 |
| `EXTRACTOR_FAILED` | non | yt-dlp n'a pas pu résoudre la page |
| `SITE_NOT_HTML` | non | Copie d'un site : la page de départ n'est pas une page HTML (section 7.18 ter, conçue le 2026-11-26) |
| `TOOLS_MISSING` | non | yt-dlp ou ffmpeg n'est pas installé (section 7.17, depuis le 2026-11-09) |
| `MERGE_FAILED` | non | ffmpeg n'a pas pu fusionner les flux, ou ffprobe refuse le fichier produit (section 7.17) |
| `ADDRESS_FORBIDDEN` | non | Tâche ajoutée ou modifiée par une connexion à jeton : une adresse (redirection ou miroir compris) mène au réseau interne (section 7.19, depuis le 2026-11-11) |
| `POSTPROCESS_FAILED` | non | La commande de fin de la règle a rendu un code non nul, dépassé son délai ou n'a pas pu être lancée ; le fichier reste en place, relancer la tâche relance la commande seule (section 7.21, depuis le 2026-11-16) |
| `EXPORT_FAILED` | non | La copie vers une destination document a échoué (permission perdue, carte retirée, fournisseur injoignable, place manquante, taille différente, document relu différent) ; le fichier reste dans le dossier d'attente, sans document partiel, et relancer la tâche refait la copie seule (section 7.5 bis, depuis le 2026-12-13) |
| `HOST_KEY_UNKNOWN` | non | SFTP : la clé du serveur n'a jamais été acceptée ; `error_detail` donne son algorithme et son empreinte. L'accepter (`hostkey.accept`) relance la tâche (section 7.22, depuis le 2026-11-17) |
| `HOST_KEY_CHANGED` | non | SFTP : la clé du serveur diffère de celle acceptée, attaque possible ; la tâche reste bloquée jusqu'à une nouvelle décision de l'utilisateur (section 7.22, depuis le 2026-11-17) |

FTP et FTPS (section 7.22, depuis le 2026-11-17) gardent ces codes, sans en ajouter :
- une réponse refusée du serveur devient `HTTP_STATUS`, avec le code FTP seul dans `error_detail` (« le serveur FTP a répondu 550… »), jamais le texte du serveur, qui peut citer le chemin. Les réponses 4xx (refus passager, RFC 959) sont réessayées ; les 5xx, comme `550` (fichier introuvable ou refusé), sont définitives. `421` (service indisponible, trop de connexions) compte aussi comme une surcharge (section 7.3) ;
- `530` : `AUTH_REQUIRED` pour un accès anonyme refusé, `AUTH_FAILED` pour des identifiants refusés ;
- un serveur sans `AUTH TLS` alors qu'un mot de passe doit partir, sans « autoriser sans chiffrement » pour le site : `AUTH_FAILED`, avec un message qui le dit ;
- un certificat ou une poignée de main TLS refusés : `TLS_INVALID_CERT` ;
- une connexion impossible ou coupée : `NET_UNREACHABLE`, réessayée.

SFTP (même section) : un statut d'erreur du serveur devient `HTTP_STATUS` avec son code `SSH_FX_*` seul (« le serveur SFTP a répondu 2 : fichier introuvable ») ; `SSH_FX_FAILURE`, `NO_CONNECTION` et `CONNECTION_LOST` sont réessayés, les autres définitifs. Identifiants refusés : `AUTH_FAILED` ; aucun identifiant pour ce serveur : `AUTH_REQUIRED` ; fichier de clé privée illisible (absent, format inconnu, phrase de passe fausse) : `AUTH_FAILED`.

### 6.9 Portées des jetons

| Portée | Autorise | Typiquement donnée à |
| --- | --- | --- |
| `read` | Méthodes `*.list`, `*.get`, abonnements | Un tableau de bord en lecture seule |
| `add` | `task.add`, `task.addBatch`, `media.probe`, `linkscan.run`, `linkscan.probe`, `linkscan.crawl`, `linkscan.crawlResult`, `linkscan.cancel` (section 7.18 bis), `metalink.read`, `metalink.add`, `torrent.fetch` | L'extension navigateur, un partage Android |
| `control` | Tout ce que fait `add`, plus `task.*` et `queue.*` | L'application de bureau, la CLI, l'interface web |
| `admin` | Tout, dont `settings.set`, `engine.shutdown` et la gestion des jetons | Le propriétaire de la machine |

Mise en œuvre (décision du 2026-11-07, phase 3) :
- **Canal local** : une connexion a d'emblée la portée `admin`, le système réservant le canal à l'utilisateur (section 6.2). Un client peut se restreindre à l'ouverture (`engine.hello`, paramètre `scope`), jamais s'élargir. Le relais de l'extension se limite ainsi à `add`. Aucun jeton : un programme qui pourrait lire celui du relais pourrait aussi bien se connecter lui-même au canal.
- **Jetons** : réservés aux transports réseau (WebSocket, HTTP), avec l'interface distante (F-39, phase 6). Depuis le 2026-11-11 (section 7.19) : un jeton a la portée `read`, `add` ou `control`, jamais `admin` (décision de l'utilisateur) ; une connexion à jeton passe par la poignée restreinte du moteur (dossier des téléchargements, réseau public), et se ferme quand son jeton est révoqué, appel en cours compris (depuis le 2026-11-23, audit R13 : elle attendait la fin de l'appel).
- **Portées exigées** :
  - aucune : `engine.hello` ;
  - `read` : `task.get`, `task.list`, `queue.list`, `limits.get`, `settings.get`, `schedule.list`, `history.list`, `events.subscribe`, `events.unsubscribe`, `sync.snapshot`, `media.tools`, `rules.list` (sans les commandes pour un jeton) ;
  - `add` : `task.add`, `task.addBatch`, `media.probe`, `linkscan.run`, `linkscan.probe` (depuis le 2026-11-11), `linkscan.crawl`, `linkscan.crawlResult` et `linkscan.cancel` (depuis le 2026-11-26), `metalink.read` et `metalink.add` (depuis le 2026-11-11), `torrent.fetch` (depuis le 2026-11-24), `plugin.match`, `plugin.resolve` et `plugin.add` (section 7.20) ;
  - `control` : `task.pause`, `task.resume`, `task.cancel`, `task.remove`, `task.restart`, `task.update`, `task.addSource`, `task.setFiles`, `queue.create` et `queue.update` sans `scheduleId`, `limits.set`, `engine.cancelEndAction`, `engine.setNetwork`, `history.clear` ;
  - projets (section 7.18 quater, depuis le 2026-11-27) : `project.list` en `read`, `project.run` en `control`, `project.set` et `project.delete` en `admin` (un projet fait lire le réseau à heure fixe) ;
  - analyse antivirus (section 7.26, depuis le 2026-12-16) : `scan.run` en `control` (l'antivirus réglé, sur un fichier que le moteur a enregistré), `scan.virustotal` en `control` (il se sert de la clé de l'utilisateur et envoie une empreinte au-dehors ; depuis le 2026-12-16), `scan.get`, `scan.set`, `scan.test` (lance le programme donné) et `scan.verdict` (pour le bureau ; un jeton n'a pas à sonder des chemins) en `admin` (le réglage choisit un programme que le moteur lance) ;
  - `admin` : `engine.shutdown`, `settings.set`, `schedule.set`, `schedule.delete`, et `queue.create` ou `queue.update` qui portent `scheduleId` (une planification peut éteindre la machine) ; `login.list`, `login.set` et `login.delete` (identifiants de sites, section 7.14) ; `hostkey.list`, `hostkey.accept` et `hostkey.remove` (clés des serveurs SSH, section 7.22) ; `media.installTools` (installation de programmes, section 7.17) ; `torrent.interfaces` (section 7.16) ; `token.create`, `token.list`, `token.revoke` et `remote.status` (jetons, section 7.19) ; `engine.diagnostic` ; `proxy.get` et `proxy.set` ; `rules.set` (section 7.21) ; `plugin.inspect`, `plugin.install`, `plugin.list`, `plugin.remove` et `plugin.enable` (section 7.20).
  - Liste complétée le 2026-11-23 (audit R18, décision 13). Une méthode qui n'a pas de portée n'est jamais exécutée : seul `engine.hello` s'en passe, toute autre répond « méthode inconnue » (audit R5).
- `read` et `add` ne se contiennent pas l'une l'autre ; `control` contient les deux ; `admin` contient tout.
- Refus : `UNAUTHORIZED`, avec la portée demandée et celle de la connexion.

### 6.10 Garanties de livraison

- Les messages d'une même connexion arrivent dans l'ordre.
- Les changements d'état ne sont jamais abandonnés ; seules les notifications `task.progress` peuvent être regroupées ou sautées si le client est lent.
- Le dernier avancement d'une tâche, s'il attend l'envoi groupé, part juste avant son `task.stateChanged`, avec la révision précédente (depuis le 2026-11-23, audit R4 : à la fin d'une tâche, il était perdu ; à une pause, il suivait l'état).
- La révision `rev` augmente de 1 à chaque changement d'état ; les notifications de progression portent la révision courante sans l'augmenter, si bien qu'en sauter une ne crée aucun trou. Un client qui constate un trou dans les révisions, ou qui se reconnecte, appelle `sync.snapshot` et repart de cet état complet. La révision repart de 0 à chaque démarrage du moteur.
- Pour ne rien manquer, un client s'abonne d'abord, puis appelle `sync.snapshot`. Il ignore ensuite les notifications de révision inférieure ou égale à celle de l'instantané.
- Le moteur ne suppose jamais qu'un client est présent : les téléchargements continuent sans interface ouverte.

## 7. Algorithmes clés

Les mécanismes ci-dessous décident de la vitesse et de la fiabilité du moteur. Les valeurs données sont des points de départ à régler par benchmark, pas des vérités.

### 7.1 Préparation d'une tâche

1. Le moteur envoie une requête `HEAD`. Si elle annonce `Accept-Ranges: bytes`, une taille (`Content-Length`) et un validateur (`ETag` ou `Last-Modified`), il s'arrête là (le validateur est exigé depuis le 2026-11-09, décision de l'utilisateur : l'API de Wikimedia Commons annonce les plages sans validateur et les ignore) ; `Accept-Ranges: none` suffit aussi, pour un seul flux. Sinon, si le serveur refuse le `HEAD`, ou s'il échoue en chemin (délai dépassé, connexion coupée sans réponse : depuis le 2026-11-23, audit T12), il envoie un `GET` avec `Range: bytes=0-0` et lit `Content-Range` dans la réponse, sans lire le corps. Un serveur injoignable ne reçoit pas de `GET`.
2. Une réponse `206` avec `Content-Range` prouve que `Range` est accepté, et donne la taille totale. Une réponse `200` signifie que le serveur l'ignore : tâche en un seul flux (F-04). Une réponse `416` avec `Content-Range: bytes */0` désigne un fichier vide ; avec une autre taille, elle contredit le refus de l'octet 0 et la tâche échoue (`HTTP_STATUS`, audit T10). Une taille ou une position au-delà de 2^63 − 1 est illisible (la base ne pourrait pas l'enregistrer, audit S3). Un corps compressé (`Content-Encoding` autre que `identity`) rend la taille inconnue : un seul flux. Chaque requête de segment vérifie de toute façon son `206`. Une redirection n'est suivie que vers HTTP ou HTTPS, dix fois au plus ; sinon la tâche échoue avec `HTTP_STATUS`, sans nouvelle tentative.
3. Le moteur mémorise `ETag`, `Last-Modified` et la taille dans `sources`, pour valider la reprise.
4. Les requêtes par plage demandent `Accept-Encoding: identity`, car une compression ferait dérailler les décalages d'octets.
5. Il crée le fichier `.part`, vérifie l'espace libre (F-18, section 7.6 bis) et découpe la plage `[0, taille − 1]` en segments initiaux.

Nom du fichier (depuis le 2026-11-06) : le moteur prend un nom libre dans le dossier de destination, puis crée aussitôt son `.part`, vide, avant d'enregistrer le nom. La création refuse un fichier existant ; si une autre tâche vient de prendre le même nom, il essaie le suivant (`nom (1).ext`, `nom (2).ext`…). Est libre un nom dont ni le fichier ni le `.part` n'existent, et qu'aucune autre tâche du dossier n'a enregistré, sauf les tâches terminées ou annulées. Sous Windows et sous Android (stockage partagé), la comparaison ignore la casse (`io::CASE_INSENSITIVE_NAMES`, Android depuis le 2026-11-23, audit S6). Si la préparation ne peut pas s'enregistrer, la réservation est défaite (`.part` vide effacé), et le nouvel essai reprend le même nom (audit S3). Ainsi, deux tâches n'écrivent jamais dans le même `.part`, même préparées en même temps, ni quand le `.part` de l'une manque. Un arrêt brutal entre la création du `.part` et l'enregistrement du nom laisse un `.part` vide, que la tâche ne reprend pas : elle prendra un autre nom.

Famille d'adresse (décision de l'utilisateur du 2026-12-09) : quand un nom d'hôte a des adresses IPv4 et IPv6, le moteur essaie l'IPv4 d'abord, pour HTTP, FTP et SFTP (`net::dial::ipv4_first`, appliqué par les résolveurs `reach::SystemResolver` et `reach::PublicResolver` et par `dial::resolve` ; l'ordre du système est gardé dans chaque famille). L'IPv6 reste le secours : en HTTP, la connexion IPv6 part si l'IPv4 n'a pas abouti au bout de 300 ms (« Happy Eyeballs » de hyper-util) ; en FTP et SFTP, chaque adresse est essayée à son tour. Un hôte qui n'a qu'une famille d'adresses n'est pas touché. Les torrents ne sont pas concernés (librqbit). Raison : sur une connexion réelle, la route IPv6 vers un serveur portait des paquets d'environ 1 160 octets au lieu de 1 500, soit 7 % d'octets en plus et environ 6 % de débit en moins pour le même fichier (relevé de `docs/MESURES.md` du même jour).

Version de HTTP (décision de l'utilisateur du 2026-12-11, F-05 écartée) : le moteur ne parle que HTTP/1.1, même quand le serveur propose HTTP/2 (`http1_only` des clients de `net::Client` et de `plugin_http` ; fonction `http2` de reqwest retirée ; test `the_client_never_offers_http2`). Raison : en HTTP/2, reqwest fait passer toutes les requêtes vers un même hôte par une seule connexion TCP, et les connexions multiples d'une tâche (F-01) n'en sont plus. Sur quatre serveurs publics, sous Windows et sous Linux, 16 connexions HTTP/1.1 ont été de 1,8 à 3 fois plus rapides que 16 flux HTTP/2 (médianes de 64 à 68 Mo/s contre 29 ; relevé de `docs/MESURES.md` du même jour). Les morceaux HLS (section 7.17) suivent la même règle.

### 7.2 Segmentation dynamique

Les segments initiaux sont au nombre de `N = min(connexions cibles, taille / taille minimale d'un segment)`. Ensuite, chaque connexion qui se libère reçoit du travail selon cette règle :

```text
quand une connexion est libre :
  s = un segment 'pending'
  si aucun :
    a = le segment 'active' qui a le plus d'octets restants (R)
    si R >= 2 × taille minimale :
      milieu = a.début_restant + R / 2
      dans une transaction :
        a.end_offset = milieu − 1
        s = nouveau segment [milieu, ancienne fin], état 'active'
      la connexion qui servait a s'arrête à la nouvelle borne
    sinon : la connexion reste libre (fin de tâche proche)
  démarrer la lecture de s avec  Range: bytes=(s.start + s.written)-(s.end)
```

La taille minimale d'un segment est de 1 Mio au départ : en dessous, le coût d'une connexion supplémentaire dépasse le gain. Le nouveau segment réutilise une connexion déjà ouverte (HTTP keep-alive ; HTTP/1.1 seulement, section 7.1) pour éviter une négociation TLS de plus.

Le milieu se calcule sur les octets déjà reçus par la connexion, y compris ceux qui ne sont pas encore enregistrés. La connexion du segment coupé recule d'abord sa borne : elle n'accepte plus rien au-delà. Ensuite seulement, la coupe est enregistrée, dans une transaction qui vérifie la couverture. Un arrêt entre les deux laisse en base l'ancien découpage, qui reste juste. Si la connexion a dépassé le milieu entre la lecture et la coupe, le calcul est refait.

### 7.3 Nombre de connexions automatique

Quand l'utilisateur ne fixe pas `maxConnections`, le moteur ajuste le nombre de connexions par tâche selon une règle de montée rapide tant qu'elle paie et de réduction rapide :

- Départ à 4 connexions.
- Toutes les 2 secondes, si le débit total a progressé d'au moins 10 % depuis la dernière augmentation, il double le nombre de connexions, jusqu'à 16 (plafond automatique ; 32 au maximum en réglage manuel). Depuis 4, le plafond est atteint en deux fenêtres.
- Si le gain est inférieur, il cesse d'augmenter.
- Sur une réponse 429 ou 503, ou une connexion refusée, il revient aux connexions que le serveur accepte, cesse d'augmenter, et mémorise ce nombre comme plafond pour cet hôte, pendant 10 minutes, puis essaie une connexion de plus toutes les 30 s (règles du 2026-11-07 et du 2026-12-08, détaillée plus bas ; auparavant, il divisait par deux à chaque refus).

Cette boucle est volontairement proche du démarrage de TCP (le nombre double à chaque fenêtre tant que le débit suit) : prudente quand le serveur résiste, rapide quand il répond. Une première version ajoutait une seule connexion par fenêtre ; elle laissait le mode automatique loin derrière sur les téléchargements courts face à un serveur qui bride chaque connexion (`docs/MESURES.md`).

Précisions de mise en œuvre :
- La première mesure double toujours le nombre de connexions, car il n'y a pas encore de débit de référence. Une fenêtre sans aucun octet reçu ne permet aucune conclusion : elle ne change rien.
- Chaque connexion ajoutée prend la moitié du plus gros segment en cours (section 7.2).
- Quand une connexion reçoit un 429 ou un 503, ou voit sa connexion refusée, alors que d'autres connexions tournent encore, la tâche n'échoue pas. Le segment de cette connexion attend son tour à partir de ses octets enregistrés, et les autres connexions continuent.
- Refus du serveur (depuis le 2026-11-07) :
  - Une salve de refus (montée de 8 à 16 face à un serveur qui en accepte 8) ramène aux connexions encore actives, jamais sous le plus grand nombre que le serveur a accepté en même temps pendant l'exécution. Avant cette règle, chaque refus de la salve divisait par deux : 16, 8, 4, 2 puis 1 connexion, et la fin du téléchargement se faisait sur une seule (constaté le 2026-11-07).
  - Un serveur compte encore un moment une connexion qui vient de se fermer : la connexion qui la remplace peut être refusée. Ce refus ne fait pas non plus descendre sous ce nombre.
  - Après un refus, aucune connexion ne s'ouvre pendant 1 s, ou pendant le délai de `Retry-After` (au plus 30 s). Les refus qui arrivent pendant cette pause sont du même épisode.
  - Si trois épisodes de refus se suivent sans qu'aucune connexion ne finisse son segment entre eux, le serveur a baissé sa limite : le moteur descend aux connexions encore actives.
  - Un refus quand aucune autre connexion ne tourne est traité de même (pause, puis nouvel essai), jusqu'au troisième épisode.
- Au-delà, sur la dernière connexion de la tâche, l'échec suit la section 7.8 (nouvelle tentative, `Retry-After`).
- Le plafond par hôte vit en mémoire, et s'oublie au bout de 10 minutes (`net::HOST_CAP_TTL`, décision de l'utilisateur du 2026-12-08) ; avant, il durait autant que le processus du moteur. Un plafond encore valable n'est remplacé que par un plus bas.
- Après un refus, ou pour une tâche partie sous le plafond appris de son hôte, le moteur essaie une connexion de plus toutes les 30 s (`transfer::PROBE_EVERY`), jusqu'au plafond automatique (16), comme IDM ; un nouveau refus la reprend, par les règles ci-dessus. Pas d'essai pendant la pause qui suit un refus, ni tant que le précédent n'est pas ouvert (même décision). Constat du 2026-12-08 : un compte de débridage dont un autre programme tenait les connexions n'en avait laissé qu'une ; le moteur restait dessus jusqu'au bout, et toutes les tâches suivantes vers ce serveur aussi, à 11 à 18 Mo/s au lieu d'une centaine.
- Un nombre de connexions fixé par l'utilisateur (`maxConnections`) n'est jamais ajusté.

### 7.4 Reprise après arrêt

Au démarrage, pour chaque tâche `active` ou `retry_wait` :

1. Le moteur ouvre le `.part` et vérifie que sa taille couvre tous les octets que `segments` déclare écrits. Sinon, les segments concernés repassent à `pending`, avec `written_bytes` remis à zéro.
2. Il vérifie les invariants de couverture (section 5.6).
3. Il rouvre les connexions avec `Range` et `If-Range` portant l'`ETag` mémorisé (ou la date `Last-Modified`). Seule une `ETag` forte et bien formée (entre guillemets) sert telle quelle. Une `ETag` sans guillemets laisse la place à la date ; sans date, elle part entre guillemets (`net::headers::if_range_validator`). Depuis le 2026-11-09 : `upload.wikimedia.org` envoie ses `ETag` sans guillemets mais n'accepte dans `If-Range` que la forme conforme. Renvoyée telle quelle, elle lui faisait rendre le fichier entier, que le moteur prenait pour un fichier changé.
4. Réponse `206` : le fichier n'a pas changé, le transfert reprend là où il s'était arrêté. Réponse `200` : le fichier distant a changé, la tâche passe en pause avec `pause_reason = file_changed` (F-13).
5. Sans `ETag` ni `Last-Modified`, le moteur compare la taille et signale une validation faible ; une empreinte fournie par l'utilisateur reste alors la seule garantie.
6. Une tâche sans plages, ou de taille inconnue, ne reprend pas en cours de route : elle repart du début.
7. Si le `.part` a disparu alors que tous les segments sont terminés et que le fichier final existe avec la bonne taille, l'arrêt a eu lieu entre le renommage et l'enregistrement de la fin : la tâche est terminée sans nouveau téléchargement. Pour une tâche de taille inconnue, la présence du fichier final suffit.

Le planificateur reprend ces tâches avant les autres de leur file. Un arrêt demandé du moteur (`engine.shutdown`) arrête chaque tâche en cours après son point de contrôle, puis la remet en `queued` (`active` → `paused` → `queued`), pour qu'elle reparte au démarrage suivant. Un arrêt brutal entre ces deux changements laisse la tâche en pause : aucune donnée n'est perdue, mais elle attend une reprise manuelle.

Redirections (décision de l'utilisateur du 2026-12-04, après l'essai réel des flux) : les requêtes des segments d'une exécution vont à l'adresse atteinte par les redirections, pas à celle de la tâche, pour que leurs octets et leur `If-Range` viennent du même serveur. Un site qui renvoie chaque requête vers un miroir pris au hasard, chacun avec son `ETag` (Hacker Public Radio), mettait sinon la tâche en pause `file_changed` dès son premier téléchargement.

- L'exécution qui suit la préparation prend l'adresse atteinte par celle-ci. Une reprise repart de l'adresse de la tâche : sa première requête cherche l'adresse atteinte, les autres attendent sa réponse puis y vont. Si la reprise tombe sur un autre miroir, ses validateurs diffèrent : pause `file_changed` (étape 4), comme avant.
- L'adresse atteinte n'est gardée qu'en mémoire, le temps de l'exécution. Refusée (`401`, `403`, `404`, `410` : lien signé expiré, miroir retiré), la requête repart de l'adresse de la tâche et la nouvelle adresse atteinte la remplace.
- Vers une autre origine, les en-têtes de la tâche suivent la règle des miroirs (section 7.7 : le seul `User-Agent`), comme pendant une redirection ; les identifiants du site gardent leur portée (section 7.14).
- Chaque source a la sienne : un miroir qui redirige est suivi de même.

### 7.5 Écriture sur disque

- Chaque segment s'écrit à sa position dans le fichier (écriture positionnée), avec un tampon de 256 Kio à 1 Mio par connexion.
  - Le tampon part à l'écriture dès qu'il est plein, ou quand il garde des octets depuis plus de 500 ms.
  - **File d'écriture** (depuis le 2026-12-09, décision de l'utilisateur du même jour, tous systèmes) : la connexion ne touche pas au fichier. Elle remet son tampon à la file du `.part`, puis retourne aussitôt au réseau ; un fil propre au fichier écrit les tampons dans l'ordre d'arrivée. La file garde au plus 64 Mio ; au-delà, la connexion attend qu'il y ait de la place.
    - Raison : sous Windows, un vidage (`FlushFileBuffers`) bloque toute écriture du même fichier. Mesuré le 2026-12-09 à 70 Mio/s : écritures bloquées 26 à 35 % du temps avec un vidage toutes les 0,5 ou 2 s, 0 à 1 % sans vidage. Quand elles écrivaient elles-mêmes, les connexions cessaient de lire pendant chaque vidage, et les fenêtres TCP se refermaient. Sur un fichier de 5,2 Gio d'un serveur public, à 16 connexions, alterné : 62,0 Mio/s sans la file, 86,3 avec (IDM : 105) ; ni des vidages moins nombreux à intervalle égal, ni plusieurs fils dans le mode `direct` n'y changeaient rien (`docs/MESURES.md`, 2026-12-09).
    - Le compteur d'un segment (octets remis au système) n'avance qu'une fois ses octets écrits par le fil. Un point de contrôle attend que les tampons remis avant lui soient écrits, puis relève les compteurs, vide le fichier, et les enregistre : la règle 1 ne change pas. La fin d'une connexion attend que la file ait écrit ses tampons.
    - Une écriture ratée (disque plein) revient à son segment seul : ses tampons suivants ne s'écrivent pas, son compteur ne les dépasse jamais, et la connexion s'arrête sur cette erreur (pause `disk_full`, section 7.6 bis). Les octets encore en file n'étaient pas comptés : la reprise les retélécharge.
    - Le fil s'arrête après une seconde sans travail et repart au tampon suivant.
  - Sans ce délai, une connexion lente ou bridée (section 7.6) garderait des secondes d'octets en mémoire : les points de contrôle ne les enregistreraient pas, et l'avancement affiché avancerait par sauts.
- Le moteur vide les données sur disque (`fdatasync`) à la fin de chaque segment et à chaque point de contrôle, avant d'enregistrer les compteurs (règle 1 de la section 5.6). Les vidages d'un même fichier sont groupés : un seul à la fois. Une demande faite pendant un vidage en cours attend le suivant, qui couvre toutes les demandes en attente, car un vidage commencé avant la demande ne suffit pas. Des vidages simultanés du même fichier multiplient le temps système et l'attente disque sous Linux (`docs/MESURES.md`, relevé du 2026-10-16). Au point de contrôle, les compteurs sont relevés avant le vidage : les octets écrits pendant le vidage attendent le point suivant. Un compteur enregistré ne recule jamais, sauf à la reprise (section 7.4, étape 1).
- Un point de contrôle a lieu toutes les 2 s, et aussi dès que les connexions ont remis 32 Mio au système depuis le précédent ; l'intervalle repart alors de lui.
  - Sans ce seuil, un téléchargement rapide reçoit tout avant son premier vidage, puis attend que le disque écrive tout le fichier : la réception et l'écriture se suivent au lieu de se recouvrir. Mesuré sous WSL, 512 Mio arrivent en 1,4 s, puis le vidage final dure 2,8 s (`docs/MESURES.md`, 2026-11-06).
  - Un téléchargement lent garde un vidage toutes les 2 s, pas plus.
  - Après un arrêt brutal, il reste aussi moins à retélécharger.
- À la fin, le `.part` est vidé, fermé, puis renommé en nom final ; un fichier déjà présent sous ce nom n'est jamais écrasé.
- Sous Android, l'écriture passe par le sélecteur de stockage du système. Je n'ai pas vérifié si les descripteurs de fichier qu'il fournit autorisent les écritures positionnées sur tous les appareils et versions ; c'est un point à valider dans le premier prototype Android, avec une solution de repli (fichier temporaire dans le stockage de l'application, déplacé à la fin).
- Essai de phase 1, premier relevé (2026-10-15, Galaxy S25 Ultra, Android 16, moteur compilé avec le NDK pour l'API 26) :
  - **Stockage interne de l'application** : tous les tests du moteur passent sur l'appareil, sauf les deux tests HTTPS, ignorés sous Android. Une ISO de 756 Mio téléchargée en HTTP, tuée deux fois puis reprise, garde l'empreinte publiée.
  - **HTTPS** : `rustls-platform-verifier` exige sous Android une initialisation par l'application (JNI et `Context`). Sans elle, il panique au premier certificat et refuse toute autorité ajoutée. Le moteur refuse donc HTTPS sous Android par l'erreur `TLS_UNAVAILABLE` (section 6.8), même après une redirection. Depuis le 2026-11-08, l'application fait cette initialisation au démarrage du moteur (`auro-android`, section 4.4), puis l'annonce au moteur (`net::platform_tls_ready`) : HTTPS est permis ; sans elle (tests du moteur sur l'appareil), le refus demeure.
  - **Sélecteur de stockage, dossier « Téléchargements »** (fournisseur `com.android.providers.downloads.documents`, outil `experiments/android-saf`) : tous les essais passent.
    - Le descripteur obtenu en `"rw"` est un fichier ordinaire du stockage partagé, et `lseek` et `ftruncate` fonctionnent.
    - 48 Mio écrits par `pwrite` depuis quatre fils, dans le désordre, à 675 Mio/s, puis `fdatasync` en 44 ms.
    - La relecture est exacte, par `pread` comme par flux.
    - Après la mort du processus, la permission persistante rouvre le fichier, dont le contenu est intact, et l'écriture des 16 Mio restants le complète. L'écriture positionnée par ce sélecteur est donc possible sur cet appareil.
  - **Sélecteur de stockage, Google Drive** (fournisseur `com.google.android.apps.docs.storage`) :
    - L'ouverture en `"rw"` est refusée (« Unsupported mode: rw »), donc toute écriture positionnée est impossible.
    - Le repli fonctionne. La copie finale d'un seul flux (`openOutputStream`) écrit 64 Mio à 476 Mio/s, et la relecture est exacte.
    - Le moteur devra donc savoir qu'un emplacement refuse `"rw"` et basculer alors sur le fichier temporaire interne, copié à la fin. Il lui faudra aussi l'espace pour ce fichier dans le stockage de l'application.
  - Restent à essayer : la carte SD, d'autres appareils et d'autres versions d'Android (phase 4).

### 7.5 bis Emplacements du sélecteur de stockage (Android, conception du 2026-12-13)

Restes d'Android, étape B (plan de l'utilisateur du 2026-12-12). Le moteur n'écrit sous Android que par chemins ordinaires (section 4.4) : un dossier du sélecteur qui ne se traduit pas en chemin écrivable (carte SD hors du dossier de l'application, Nextcloud, Google Drive, tout autre fournisseur) était refusé. Il devient une **destination document** : le fichier se télécharge dans le dossier de l'application, puis le moteur le copie à la fin vers l'emplacement choisi (le repli de la section 7.5).

Décisions de l'utilisateur :

- 2026-12-12 : téléchargement dans le **dossier de l'application** (`Android/data/org.aurodownloader/files`, stockage partagé, sans permission, effacé à la désinstallation), puis **copie faite par le moteur**, avec son journal et sa reprise, comme « Déplacer/Renommer » vers un autre volume (section 7.12).
- 2026-12-13 :
  - **fichiers simples d'abord** : HTTP(S), FTP et SFTP, un fichier par tâche ; les torrents restent dans les dossiers par chemin (plus tard) ;
  - un dossier que l'application écrit **par chemin** (sous `Download` ou `Documents`) reste traité comme aujourd'hui, sans copie : seuls les autres passent par la copie ;
  - pendant la copie, la ligne dit **« Copie vers <emplacement>… »** avec son avancement ; la tâche n'est terminée qu'une fois la copie faite ;
  - une copie ratée met la tâche en **échec relançable**, fichier gardé dans le dossier de l'application ; « Reprendre » refait seulement la copie, sans retélécharger.

Conception (validée par l'utilisateur le 2026-12-13, avec six points de détail : torrent vers le dossier par défaut, limite de débit hors de la copie, « Déplacer/Renommer » refusé après la copie, code `EXPORT_FAILED`, contrôle de la taille seulement, dossier choisi gardé par l'application). Révisé le 2026-12-14 (décision de l'utilisateur, après l'essai de l'étape C et sa carte contrefaite) : le document copié sur le stockage de l'appareil est aussi relu et comparé par son empreinte SHA-256 :

- **Choix** : le sélecteur de dossiers du système (`ACTION_OPEN_DOCUMENT_TREE`) accepte tout fournisseur. Un dossier traduit en chemin, où l'essai d'écriture réussit (`acceptFolder`, section 4.4), reste un dossier par chemin. Sinon, l'application garde la permission du dossier (`takePersistableUriPermission`, lecture et écriture) et son nom lisible (fournisseur et dossier, par exemple « Carte SD › Musique ») ; « Changer de dossier… » des Réglages en fait le dossier des nouveaux téléchargements (préférence de l'application, le moteur ne garde que `downloads.dir`), et celui de la boîte « Ajouter » vaut pour ce téléchargement seul. Un torrent ajouté pendant que le dossier des réglages est un emplacement document va dans le dossier par défaut, et l'application le dit.
- **Protocole** : `task.add` accepte `destTree` (champ facultatif) : l'adresse `content://` de l'arbre et `destLabel`, son nom lisible (200 caractères au plus). Exclusif avec `destDir` et `subDir` ; HTTP(S), FTP et SFTP seulement (torrent, vidéo, Metalink à plusieurs fichiers, copie de site : `INVALID_PARAMS`). Seul un moteur dont l'hôte sait ouvrir des documents l'accepte (capacité `documents`, annoncée par l'hôte Android ; ailleurs `CAPABILITY_MISSING`). Une tâche ainsi ajoutée porte `export` : `label`, `state` (`waiting` : téléchargement en cours ; `copying` ; `done`), `doneBytes` pendant la copie, et `documentUri` et `documentName` (nom réel) une fois copiée ; `null` pour une autre tâche. L'avancement de la copie passe par `task.progress` (`exportBytes`). `metalink.add` refuse `destTree` (`INVALID_PARAMS`).
- **Dossier d'attente** : `<dossier de l'application>/attente`, donné par l'hôte au démarrage du moteur. La tâche y est préparée comme une autre (`dest_dir`, noms pris par `claims::claim`, `.part`, reprise, empreintes, réservation de la place), mais aucune règle de rangement ne la déplace (sa destination est choisie).
- **Base** (migration 30) : table `task_exports` (`task_id`, `tree_uri`, `label`, `state`, `document_uri`, `display_name`, `done_bytes`). Le journal est cette ligne : `document_uri` y est écrit **avant** la première écriture dans le document.
- **Fin du téléchargement** : `postproc::finish` passe la tâche en `post_processing` (durable) quand elle a une destination document ; le nom final, l'empreinte SHA-256 du fichier (étape 8.2) et l'historique se font comme pour toute tâche, dans le dossier d'attente. Hors de la boucle du planificateur :
  1. l'hôte crée le document dans l'arbre, au nom du fichier (le fournisseur ajoute « (1) » si le nom est pris : jamais d'écrasement), et rend son adresse, son nom réel et un descripteur ouvert en écriture ; l'adresse et le nom sont enregistrés ;
  2. le moteur copie le fichier d'un seul flux dans ce descripteur (la plupart des fournisseurs refusent l'écriture positionnée), avec l'avancement, la limite de débit globale ne s'y applique pas ; l'empreinte SHA-256 de ce qui est lu se calcule pendant la copie ; puis vidage et fermeture, et contrôle de la taille quand le fournisseur la donne ;
  2 bis. **relecture** (décision du 2026-12-14) : quand le document est sur le stockage de l'appareil (mémoire, carte SD, clé USB : le fournisseur `com.android.externalstorage.documents`, le même qui donne la taille), l'hôte l'ouvre en lecture ; le moteur demande au système d'oublier ses pages en cache (`posix_fadvise` `POSIX_FADV_DONTNEED`, pour lire le support plutôt que la mémoire), le relit en entier et compare son SHA-256 à celui de la copie. Différent : document effacé, échec `EXPORT_FAILED` (« le document relu diffère du fichier copié : support défectueux ? »), fichier d'attente gardé. Un fournisseur en ligne n'est pas relu (il envoie le fichier après la fermeture). Pendant la relecture, l'avancement reste à 100 % ; un arrêt du moteur la traite comme une copie interrompue (document effacé, copie refaite au démarrage). Contrôle utile mais pas infaillible : sous le cache du système, le fournisseur ou la carte peuvent encore garder des données en mémoire ;
  3. une transaction passe la ligne à `done` et la tâche à `completed` (`history.final_path` : l'adresse du document) ;
  4. le fichier du dossier d'attente est effacé ensuite.
- **Fenêtre sans journal** (mise en œuvre du 2026-12-13) : un arrêt entre la création du document et l'enregistrement de son adresse laisse un document vide que le moteur ne connaît pas ; la copie suivante en crée un autre (« (1) »). Rien de tel une fois l'adresse notée.
- **Échec** (carte retirée, permission perdue, fournisseur injoignable, place manquante) : le document partiel est effacé, la tâche passe en `failed`, code `EXPORT_FAILED` (nouveau, section 6.8, non relançable seul) avec la raison sans adresse ; le fichier reste dans le dossier d'attente ; « Reprendre » la remet en `post_processing` et refait seulement la copie.
- **Reprise au démarrage**, avant toute exécution : ligne `copying` avec `document_uri` : le document partiel est effacé (par l'hôte) et la copie recommence depuis le début ; ligne `done` dont le fichier d'attente existe encore : il est effacé. Le fichier d'attente n'est jamais effacé avant `done` : à tout instant, la tâche désigne un fichier complet.
- **Ensuite** : « Ouvrir » ouvre le document (`ACTION_VIEW`, lecture accordée à l'application choisie) ; « Retirer » avec les fichiers efface le document par l'hôte (hors de la boucle, sans attendre) ; le fichier d'attente part toujours, au retrait comme au retéléchargement, ainsi qu'un document partiel resté au journal ; un retéléchargement repasse par le dossier d'attente et crée un nouveau document ; « Déplacer/Renommer » est refusé pour une tâche copiée (`INVALID_STATE`). Le moteur n'ouvre jamais un document lui-même : seul l'hôte (l'application Android) le fait, par une interface Rust (`DocumentHost` : créer, effacer, taille) branchée par JNI.
- **Mise en œuvre** : B1, moteur et protocole (écrite le 2026-12-13) : module `export` (`DocumentHost`, `Documents` de `transfer::Options`, faux hôte `FolderHost`, copie et reprise), `store::exports`, migration 30, `destTree` de `task.add`, capacité `documents`, `export` des tâches, `exportBytes`, `EXPORT_FAILED` ; B2, banc de reprise (écrit le 2026-12-13) : options d'essai `aurod --fake-documents <dossier>` (faux hôte `FolderHost` et dossier d'attente) et `--fake-documents-pace-ms` (pause après chaque morceau copié), banc `crash_export` (section 9.1), contrôles de la copie dans `testing::Checker` ; B3, hôte JNI et application (écrite le 2026-12-13, détail ci-dessous) ; B4, tests instrumentés (écrits le 2026-12-13 : `DocumentsTest`, fournisseur d'essai `EssaiDocuments` de l'APK de débogage, décision de l'utilisateur du même jour).
- **Hôte et application (B3)** : `NativeEngine.startEngine(context, db, staging)` démarre le moteur avec le dossier d'attente `getExternalFilesDir(null)/attente` (vide si ce stockage manque : pas de capacité `documents`). `crates/android` : `documents`, le `DocumentHost` par JNI, qui appelle les méthodes statiques `createDocument`, `deleteDocument` et `documentSize` de `NativeEngine` depuis les fils bloquants du moteur ; `reply`, la lecture de leurs réponses texte (`"ok\n<descripteur>\n<adresse>\n<nom>"` ou `"<sorte>\n<raison>"`, sortes `absent`, `permission`, `place`, `autre`), testée partout. Le descripteur du document est détaché (`ParcelFileDescriptor.detachFd`) et fermé par le moteur ; un document créé mais pas ouvert est effacé par l'application. La raison d'un refus est un texte de l'application, jamais celui de l'exception (qui peut citer l'adresse). La taille n'est donnée que par le fournisseur du stockage de l'appareil (mémoire, carte SD, clé USB) : un fournisseur en ligne envoie le fichier après la fermeture du descripteur, sa taille peut ne pas être encore à jour, et la copie n'y est pas contrôlée par la taille. Le sélecteur accepte un dossier par chemin quand l'essai d'écriture réussit, sinon une destination document si le fournisseur y accepte de nouveaux fichiers (`FLAG_DIR_SUPPORTS_CREATE`) ; nom lisible : la description du volume (« Carte SD ») pour le stockage de l'appareil, sinon le nom de l'application du fournisseur, puis le nom du dossier (`Destination.Tree`, préférences `folder` de l'application). La ligne et les détails disent « Copie vers <emplacement>… (n %) » ; « Ouvrir » lit l'adresse du document par `task.get` ; la protection d'arrière-plan (section 7.15) vaut aussi pendant la copie. Les permissions gardées ne sont jamais rendues : une tâche en a besoin jusqu'à sa copie, puis « Ouvrir » ; Android en garde 128 (512 à partir d'Android 11), choisir le même dossier n'en ajoute pas.
- **Tests** : moteur avec un faux hôte de documents (un dossier ordinaire) : chaque point d'arrêt de la copie et de la reprise ; nouveau banc de reprise de la copie (`aurod` tué pendant la copie, faux hôte imposé par une option de test) ; tests instrumentés Android sur les émulateurs de la CI (Android 8.0, 10, 13, 14) ; essai réel sur la carte SD de la tablette (étape C).
- **Tests instrumentés (B4)** : un test ne peut obtenir la permission d'un dossier du stockage du système qu'en pilotant le sélecteur, dont l'écran change selon la version et la langue. Décision de l'utilisateur (2026-12-13) : un fournisseur d'essai, `EssaiDocuments`, vrai `DocumentsProvider` déclaré seulement dans l'APK de débogage (`src/debug`, exporté et protégé par `MANAGE_DOCUMENTS` comme Android l'exige, sans racine : absent du sélecteur), dont les documents sont des fichiers du dossier de l'application ; le fournisseur du système est essayé à l'étape C. `DocumentsTest` : un téléchargement d'un serveur local copié dans un document de l'arbre d'essai, relu par le `ContentResolver` et comparé octet pour octet, le fichier d'attente parti ; le même nom une seconde fois donne « (1) » ; « Retirer » avec les fichiers efface le document ; une création refusée (panne du fournisseur d'essai) met la tâche en échec `EXPORT_FAILED`, fichier d'attente complet gardé et aucun document, la raison vue par l'interface sans rechargement, puis « Relancer » copie sans nouvelle requête au serveur.
- **Essai réel (étape C, 2026-12-14)** : carte SD de la tablette (Android 15, version publiée 0.2.4), fournisseur du stockage du système. Dossier choisi sur la carte par le sélecteur (nom lisible « disk › AuroEssai », nom du volume donné par Android) ; fichier de 53 Mo puis ISO de 758 Mio copiés depuis le dossier d'attente, vidé ensuite ; « Ouvrir » passe le document à l'application du type ; « Retirer de la liste » garde le fichier d'une tâche terminée. Carte démontée pendant le téléchargement (`sm unmount`) : échec `EXPORT_FAILED` à la copie, aucun document partiel, fichier d'attente complet gardé ; carte remontée, « Relancer » copie sans retélécharger ; « Retélécharger » crée « … (1) ». Chaque document relu sur la carte après un démontage (cache vidé) : empreinte SHA-256 publiée. Une première carte, contrefaite (1,9 To annoncés), abîmait tout fichier écrit, même posé par `adb push` : la taille seule (décision du 2026-12-13) ne le voit pas ; l'essai a été refait sur une autre carte. Trouvé pendant l'essai : la raison d'un échec n'arrivait dans les détails d'Android qu'au rechargement suivant (`task.stateChanged` ne porte que le code) ; l'application la relit depuis par `task.get` (`Downloads.readErrorDetail`), comme la page du bureau.

### 7.6 Limitation de débit

Trois seaux de jetons s'emboîtent : global, par file, par tâche. Avant chaque lecture réseau, une connexion demande des octets aux trois, et attend le plus restrictif. Les seaux se rechargent toutes les 10 ms. Le changement d'une limite agit immédiatement, sans couper les connexions (F-15).

Précisions de mise en œuvre (module `limit`) :
- **Lecture puis paiement.** Le client HTTP rend les octets par morceaux, dont la taille ne se choisit pas. La connexion attend donc qu'aucun de ses seaux ne soit en dette, lit un morceau, puis le paie aux trois seaux. Un seau peut ainsi passer en dette d'un morceau par connexion, et la lecture suivante attend qu'elle soit remboursée. Le débit moyen est tenu.
- **Rechargement.** Il se calcule en continu, selon le temps écoulé depuis le dernier passage : c'est la limite d'un rechargement toutes les 10 ms, sans minuterie.
- **Réserve.** Un seau inemployé accumule au plus 100 ms de son débit. La minuterie de Windows avance par pas d'environ 15 ms ; avec une réserve plus courte, un réveil en retard ferait perdre du débit.
- **Délai de lecture.** Les 30 s sans octet reçu qui font échouer une lecture (`NET_TIMEOUT`) ne courent que pendant l'attente du serveur : de l'envoi de la requête à ses en-têtes, puis de chaque demande de morceau à son arrivée. L'attente d'un seau n'y compte pas. Avant le 2026-11-07, le délai du client HTTP courait aussi entre deux lectures : sous une limite basse partagée par plusieurs tâches, des connexions échouaient alors qu'aucun serveur n'était en cause.
- **Changement de limite.** Il réveille les connexions qui attendent. Une dette reste due, sauf si la limite disparaît.
- **Coût.** Un seau sans limite ne coûte qu'une lecture atomique par morceau.
- **Où vivent les seaux.** Le planificateur tient le seau global, un seau par file et un par tâche en cours ; chaque exécution reçoit les trois. Le mode `direct` de la CLI n'en a aucun.
- **Où vivent les limites.** La limite globale est enregistrée dans `settings` (clé `limits.downloadBps`) ; celles des files et des tâches, dans leur colonne `speed_limit_bps`. Une limite vaut au moins 1 octet par seconde ; `null` la retire.

### 7.6 bis Espace disque (F-18)

- **Avant le départ.** Le moteur vérifie qu'il reste de quoi finir le fichier, plus une réserve de 64 Mio laissée libre (section 7.1, étape 5). Pour une tâche de taille inconnue, seule la réserve compte.
  - La place qu'il reste à prendre est la taille totale moins la place que le `.part` occupe déjà, car un fichier creux occupe moins que sa longueur. Sous Unix, on compte ses blocs ; sous Windows, ses clusters attribués (`GetCompressedFileSizeW`, depuis le 2026-12-09) ; ailleurs, sa longueur.
  - Sans préallocation, cette estimation peut être optimiste. Le contrôle à l'écriture reste donc nécessaire.
- **Réservation de la place** (F-10, depuis le 2026-11-08 ; réglage `downloads.preallocate`, activé par défaut, décision de l'utilisateur du même jour) : après le contrôle précédent, le moteur réserve la place de tout le fichier, dont le `.part` prend sa taille finale.
  - Linux et Android : `fallocate`, qui attribue les blocs sans écrire de zéros ; un système de fichiers qui ne le permet pas est laissé tel quel (pas de `posix_fallocate`, qui écrirait des zéros). Windows : rien depuis le 2026-12-09 (point suivant). Ailleurs : rien.
  - Un manque de place se voit alors avant le premier octet reçu : pause `disk_full`, comme plus bas, et rien n'est demandé au serveur. Il se voit aussi à chaque reprise, la réservation étant refaite (sans coût quand elle est déjà faite).
  - La réservation suit la reprise du `.part` (section 7.4, étape 2), qui juge les octets perdus d'après sa longueur ; les compteurs, eux, ne changent pas (section 5.6, règle 1).
  - Tâche de taille inconnue : rien à réserver.
  - Effet de bord : déplacer vers un autre volume un `.part` réservé copie toute sa taille (section 7.12).
  - Le contrôle à l'écriture reste nécessaire : sans réservation, ou si un autre programme prend la réserve.
- **Fichiers creux sous Windows** (depuis le 2026-12-09, décision de l'utilisateur du même jour, torrents compris) : chaque `.part` est déclaré creux (`FSCTL_SET_SPARSE`, NTFS et ReFS) à sa création et à chaque réouverture, y compris un `.part` d'une version précédente ; la réservation de la place n'y fait plus rien.
  - Raison : NTFS garde pour chaque fichier une limite des données valides. Une écriture au-delà fait d'abord écrire des zéros jusqu'à elle, d'une seule traite, et les autres écritures du fichier attendent. Le premier octet du dernier segment, ou d'un morceau lointain d'un torrent, faisait ainsi écrire presque tout le fichier en zéros : 35 s pour 8 Gio sur un SSD SATA, plus de 2 minutes sans rien recevoir pour un fichier de 30 Gio, quand un autre gestionnaire (qui écrit chaque connexion dans un fichier à part, réunis à la fin) commençait tout de suite. Allonger le fichier sans le rendre creux réserve ses clusters, mais n'évite pas ces zéros ; `SetFileValidData` les éviterait, mais il demande un privilège d'administrateur et laisserait lire d'anciennes données du disque.
  - Conséquences : la place se prend au fil des écritures ; un disque trop petit se voit par le contrôle de départ (plus haut) et par celui de l'écriture, pas avant le premier octet. Un fichier fini garde l'attribut creux, sans effet sur son contenu ni sur la place qu'il occupe, car tous ses octets sont écrits.
  - Un système de fichiers qui ne connaît pas les fichiers creux (FAT, exFAT), ou un refus du système, laisse le `.part` tel quel : seul le temps des écritures lointaines en dépend.
- **Pendant le téléchargement.** À chaque point de contrôle, le moteur vérifie que la réserve est encore libre. C'est le cas d'un autre programme, ou d'une autre tâche, qui remplit le disque.
- **À l'écriture.** Une écriture qui échoue faute de place (`ENOSPC`, `ERROR_DISK_FULL`) a le même effet.
- **Arrêt.** Dans tous ces cas, la tâche s'arrête comme sur une pause : chaque connexion vide ce qu'elle a écrit, et les compteurs sont enregistrés (section 5.6, règle 1). La tâche passe en pause, cause `disk_full`, code `DISK_FULL`, avec en détail la place nécessaire et la place libre.
- **Reprise.** Toutes les 30 s, le planificateur vérifie la place pour les tâches en pause `disk_full`. Quand il y a de quoi finir plus la réserve, il les remet en file.
- **Mesure impossible.** Si la place libre ne peut pas être mesurée, le moteur part quand même : un disque vraiment plein arrêtera la tâche proprement à l'écriture.
- **Essais.**
  - Un vrai disque plein est essayé sous Linux sur un `tmpfs` de 8 Mio, monté sans droits d'administrateur dans un espace de noms utilisateur. C'est le test ignoré `a_really_full_disk_loses_nothing`, lancé avec `AURO_FULL_DISK_DIR`.
  - Le 2026-11-06, l'écriture a échoué après 6 176 768 octets enregistrés. Chaque octet compté en base était exact sur disque, et la tâche a fini après libération de la place.
  - Sous Windows, le manque de place est simulé (mesure remplacée par les tests) ; l'échec réel d'écriture n'y est pas essayé.
  - Avec la réservation (depuis le 2026-11-08), le même `tmpfs` voit le manque avant tout octet reçu : test ignoré `a_really_full_disk_is_seen_before_downloading`. Le test précédent tourne sans réservation, pour garder l'essai de l'échec à l'écriture.

### 7.7 Multi-miroirs

- Le moteur refuse un miroir dont la taille ou les validateurs diffèrent de la source de référence, sauf si une empreinte fournie permet de trancher à la fin.
- Chaque source a un débit moyen lissé. Les segments sont confiés de préférence aux sources les plus rapides.
- Une source dont le débit tombe sous le quart de la médiane passe à `slow` : elle ne reçoit plus de nouveaux segments, sans être coupée.
- Après 3 échecs consécutifs, elle passe à `failed` pour un délai croissant, puis est retestée.

Conception (phase 6, étape 1, décisions de l'utilisateur du 2026-11-10) ; elle précise les règles ci-dessus :
- **Sources d'une tâche HTTP** : la première adresse est la source de référence (rang 0) ; les suivantes sont des miroirs (rangs 1 et plus), 16 sources au plus. `task.add` les reçoit toutes dans `sources[]` ; `task.addSource` (`taskId`, `url`, portée `control`) en ajoute une à une tâche HTTP pas encore terminée. Une adresse déjà présente est refusée. Un lien magnet, un `.torrent` ou une vidéo n'a qu'une source.
- **Validation d'un miroir** (décision : taille et échantillons) : les validateurs (`ETag`, date) diffèrent presque toujours d'un serveur à l'autre et ne servent qu'à la reprise sur chaque source. Un miroir est accepté s'il accepte les plages, annonce la même taille que la référence, et rend les mêmes octets sur 3 morceaux de 16 Kio tirés au hasard (le fichier entier s'il est plus petit), comparés à ceux de la référence. Un `206` plus court que demandé (permis par la RFC 9110) n'écarte pas le miroir : la suite de l'échantillon se redemande, 16 réponses au plus (depuis le 2026-11-23, audit T13). Sinon il passe à `failed`, avec la raison dans `last_error`, et n'est jamais utilisé. Un miroir donné à `task.add` est validé à la première exécution, après la préparation de la référence ; un miroir ajouté par `task.addSource` à une tâche préparée est validé tout de suite (refus nommé à l'appel), sinon à la première exécution. Une empreinte connue vérifie le tout à la fin (section 7.9).
- **En-têtes de la tâche** (`Referer`, `Cookie`, `Authorization`) : seulement vers les sources du même hôte que la référence ; vers un autre hôte, le seul `User-Agent`. Les identifiants de sites (section 7.14) valent pour l'hôte de chaque source.
- **Référence qui ne répond pas à la préparation** (décision de l'utilisateur du 2026-11-17, après l'essai réel d'un Metalink d'openSUSE dont le premier miroir ne servait plus le fichier) : les miroirs qui ne sont pas écartés reçoivent la même demande, dans l'ordre, trois au plus, avec les seuls en-têtes permis vers eux. Le premier qui répond devient la référence : son rang et celui de l'ancienne s'échangent, l'ancienne est écartée (`failed`, avec la raison), en une transaction. S'il est sur un autre hôte, la tâche ne garde que son `User-Agent` (cookies, `Referer` et `Authorization` effacés, de la base puis du coffre) : ils n'iront jamais ailleurs que sur leur site. Si aucun miroir ne répond (coupure du réseau), rien ne change, et l'échec de la référence suit la règle d'une source unique (nouvel essai, puis échec). Après la préparation, une référence qui échoue est remplacée par les autres sources pendant le téléchargement, comme avant. Tests : référence en 404 remplacée par un miroir d'un autre hôte, qui ne reçoit que le `User-Agent` ; coupure sans changement ; échange en base.
- **Changement d'un fichier distant** (décision) : une source dont le fichier a changé (`FILE_CHANGED`) passe à `failed` et ses segments vont aux autres ; la tâche ne se met en pause `file_changed` (F-13) que s'il ne reste aucune autre source utilisable.
- **Fin** : la tâche n'échoue que quand aucune source n'est plus utilisable ; le code d'échec est celui de la dernière erreur.
- **Interfaces** (décision) : CLI (`auro add <url> --mirror <url>…`, `auro mirror <tâche> <url>`) et application de bureau (champ « Miroirs » de la boîte « Ajouter », sources dans les Propriétés) ; Android et l'extension plus tard. Fichiers Metalink (`.meta4`, F-27) à la fin de l'étape.
- **Répartition et bascule** (étape 1b, 2026-11-10) :
  - Les miroirs déjà validés sont des sources dès le départ ; ceux à valider le sont pendant le téléchargement, et s'y joignent une fois acceptés. Une source validée puis écartée lors d'une exécution précédente est réessayée ; un miroir refusé à sa validation ne l'est plus.
  - Le nombre de connexions (automatique ou choisi) vaut pour chaque source, comme les connexions par serveur d'aria2 : un miroir accepté a les siennes. Une nouvelle connexion va à la source qui a le meilleur débit lissé par connexion ouverte ; une source pas encore mesurée compte pour la médiane des autres ; à égalité, la référence passe avant. Un segment libéré se coupe comme avant (section 7.2) : une source rapide reprend la moitié du plus gros segment en cours, souvent celui d'une source lente.
  - Débit lissé de chaque source, mesuré toutes les demi-secondes (au moins 0,2 s d'écart). Après 4 mesures, une source sous le quart de la médiane des autres passe à `slow` jusqu'à la fin de l'exécution. Le débit est enregistré (`avg_bps`) pendant l'exécution et à la fin.
  - Échec d'une connexion qui tient à sa source (réseau, serveur), alors qu'une autre source travaille (ni au repos, ni écartée) : définitif (fichier changé, refus du serveur, plages ignorées), la source est écartée pour l'exécution ; passager (coupure, délai), au bout de 3 d'affilée, elle se repose 30 s, deux fois plus à chaque repos, 10 min au plus. Le segment reprend sur les autres depuis ses octets enregistrés. La source passe à `failed` en base, avec la raison ; revenue de son repos, à `ok`. Sans autre source qui travaille, la règle d'une source unique s'applique (nouvel essai par le planificateur, pause, échec) : jamais d'attente sans fin.
  - **Connexion rouverte, source unique** (depuis le 2026-12-09, décision de l'utilisateur du même jour) : sans autre source qui travaille, une connexion en échec passager (silence de 30 s, coupure, réponse tronquée) est rouverte aussitôt pour le reste de son segment, depuis ses octets enregistrés ; les autres connexions continuent. Seuls comptent les échecs d'affilée de connexions qui n'ont rien reçu : une connexion qui a reçu des octets avant d'échouer, ou une connexion finie, remet le compte à zéro. Au troisième (`transfer::REOPENS`), la règle d'une source unique s'applique. Un échec définitif (fichier changé, refus) l'applique aussitôt, comme avant. Raison : sur un serveur public, une connexion figée à la fin d'un fichier de 5,2 Gio a arrêté toute l'exécution deux fois en quatorze passages (`NET_TIMEOUT`, échec en mode `direct`, nouvel essai complet sinon ; `docs/MESURES.md`, 2026-12-09). Tests : connexions coupées en cours de route rouvertes, fichier fini en une exécution ; connexions coupées sans octet, nouvel essai au troisième échec.
  - Tests : partage entre deux sources, miroir changé écarté seul, référence changée (le miroir finit), toutes changées (pause `file_changed`), miroir qui coupe tout (repos), miroir lent (`slow`) ; banc `crash_daemon` : deux tâches sur trois avec un miroir, qui doit servir des segments.
- Mise en œuvre par sous-étapes : 1a. protocole, stockage, validation, CLI (faite le 2026-11-10 : module `mirrors`, `store::sources`) ; 1b. répartition des segments et bascule, bancs (faite le 2026-11-10) ; 1c. bureau (faite le 2026-11-11, essai de l'interface validé par l'utilisateur, section 4.6 ; `sourceId` des segments de `task.get`) ; 1d. Metalink (faite le 2026-11-11, ci-dessous ; essai réel de la CLI sur les Metalink 4 et 3 d'openSUSE, essai de l'interface validé par l'utilisateur). Étape 1 terminée.
- **Metalink** (F-27, étape 1d, décisions de l'utilisateur du 2026-11-11) :
  - Formats : Metalink 4 (`.meta4`, RFC 5854, espace de noms `urn:ietf:params:xml:ns:metalink`) et Metalink 3 (`.metalink`, `http://www.metalinker.org/` ou `version="3…"`), 4 Mio au plus. Lecture XML sans DTD (refusée), seules les entités prédéfinies et les références de caractère ; module `metalink` du moteur, seul à lire ces fichiers.
  - Une tâche HTTP par fichier décrit (256 au plus), le choix des fichiers fait par le client (`select`). Le nom vient d'un tiers : un chemin absolu, vide, avec `.` ou `..`, est écarté ; chaque composante passe par `net::filename::sanitize` ; les dossiers (16 niveaux au plus) sont créés sous le dossier de destination (`AddTask::sub_dir`). Deux fichiers au même chemin une fois nettoyés (casse ignorée sous Windows et Android), ou un chemin qui en prolonge un autre : le second est écarté.
  - Sources : les adresses HTTP(S) seulement, triées par priorité (version 4 : `priority`, 1 la meilleure ; version 3 : `preference`, 100 la meilleure), sans priorité après les autres, à égalité dans l'ordre du document ; le pays (`location`) est ignoré ; doublons retirés ; les 16 premières gardées, la première est la référence, les suivantes des miroirs validés comme les autres. Les torrents (`metaurl`, version 3 `type="bittorrent"`) et les autres protocoles sont ignorés ; un fichier sans adresse HTTP(S) est écarté.
  - Empreinte : la plus forte du fichier entier (SHA-256, puis SHA-1, puis MD5) devient celle de la tâche, vérifiée à la fin (section 7.9) ; une valeur mal formée écarte le fichier ; les autres algorithmes (SHA-512…) sont ignorés. Les empreintes par morceau (`pieces`) et les signatures sont ignorées en v1. La taille annoncée n'est que montrée.
  - Interfaces : CLI (`auro metalink <fichier|adresse>` montre le contenu ; `auro add` et `auro get` prennent un fichier `.meta4` ou `.metalink`, ou une adresse dont le chemin finit ainsi, avec `--select 0,2-4` ; `get` suit tous les fichiers) et bureau (section 4.6) ; l'extension et Android plus tard.
  - Tests : `metalink::tests` (formats, ordre, empreinte, noms, refus, fuzzing par proptest), `rpc::tests` (lecture à une adresse, ajout, sous-dossier, clé d'idempotence, refus), test de la CLI.

### 7.8 Nouvelles tentatives

Après un échec temporaire, la tâche passe en `retry_wait` et le délai avant la nouvelle tentative est `min(plafond, base × 2^n) + aléa`, avec une base de 2 secondes et un plafond de 5 minutes. Un en-tête `Retry-After` prime sur ce calcul, dans la limite d'une heure (`RETRY_AFTER_MAX`, depuis le 2026-11-23, audit T5 : un serveur pouvait repousser la tâche d'un an). Au bout de 10 échecs d'affilée (réglable), la tâche passe en `failed`.

### 7.9 Vérification d'intégrité

Pour un fichier segmenté, l'empreinte se calcule à la fin, par une lecture séquentielle du fichier, pendant l'état `verifying`. En flux unique, la spécification prévoyait un calcul au fil de l'eau ; il n'est pas écrit (décision du 2026-11-08, confirmée par l'utilisateur le même jour) : un calcul en cours ne survit pas à un arrêt, et la lecture finale, à la vitesse du disque, coûte peu face au téléchargement. Le flux unique se vérifie donc comme le reste.

Déroulement (F-11, depuis le 2026-11-08) :

- **Ordre** : le `.part` complet est vidé sur disque et fermé, la tâche passe en `verifying` (le passage est annoncé par `task.stateChanged`), puis le moteur lit le fichier. Le `.part` ne prend son nom qu'après une empreinte juste ; la tâche passe alors en `completed`.
- **Empreinte différente** : la tâche passe en `failed`, code `CHECKSUM_MISMATCH`, avec dans `errorDetail` l'empreinte obtenue et celle attendue. Le fichier reste sous son nom provisoire (`.part`) : un fichier faux ne prend jamais le nom attendu (décision du 2026-11-08, confirmée par l'utilisateur le même jour). L'utilisateur corrige l'empreinte (`task.update`) et relance la tâche : le `.part`, complet, se vérifie de nouveau sans rien retélécharger, même d'un serveur sans plages (sauf taille inconnue, plus bas). Sinon, `task.restart` repart de zéro.
- **Arrêt pendant le calcul** : section 5.5 ; à la reprise, le calcul recommence depuis le début. Une tâche de taille inconnue (flux sans `Content-Length`) n'a pas de segments enregistrés : relancée après une pause ou une empreinte différente, elle se retélécharge.
- **Arrêt brutal pendant le calcul** : au démarrage, une tâche restée en `verifying` refait le calcul sur son `.part`. Si le `.part` a disparu et que le fichier final est là, l'arrêt a eu lieu entre le renommage, qui ne suit qu'une empreinte juste, et l'enregistrement de la fin : la tâche se termine. Si les deux manquent, elle passe en `failed`, code `DISK_IO`.
- **Empreinte changée en cours de route** : elle se relit au moment du calcul ; on peut la donner pendant le téléchargement.
- **Empreinte lue dans un fichier voisin** (depuis le 2026-11-08 ; réglage `downloads.neighborChecksum`) : quand la tâche n'a pas d'empreinte, le moteur la cherche à la préparation, une seule fois par téléchargement. Adresses HTTP(S) seulement : en FTP et SFTP, des requêtes sans identifiants n'aboutiraient qu'en anonyme (précisé le 2026-11-23, audit T14).
  - Fichiers essayés, à côté de l'adresse de la tâche (celle donnée à l'ajout, pas celle d'arrivée après les redirections, souvent signée ou sur un autre serveur), sans sa requête ni son fragment : `<fichier>.sha256` et `SHA256SUMS`, puis `<fichier>.sha1` et `SHA1SUMS`, puis `<fichier>.md5` et `MD5SUMS`. Tous en même temps, 10 s au plus en tout, 1 Mio au plus chacun ; la meilleure trouvaille dans cet ordre l'emporte.
  - Lecture : lignes `empreinte  nom`, `empreinte *nom` (GNU) et `SHA256 (nom) = empreinte` (BSD). Une ligne ne compte que si elle nomme exactement le fichier (`./` admis), d'après son adresse ou le nom proposé par le serveur ; une empreinte seule sur sa ligne seulement dans un fichier compagnon (`.sha256`). Deux empreintes différentes pour le même fichier : aucune.
  - Requêtes sans les en-têtes ni les identifiants de la tâche : un cookie ou un mot de passe ne suit pas une adresse que l'utilisateur n'a pas demandée. Un fichier voisin réservé aux membres n'est donc pas trouvé.
  - L'empreinte trouvée est enregistrée avec le nom du fichier voisin (`tasks.checksum_source`), avant la préparation : après un arrêt entre les deux, la recherche n'est pas refaite. Elle se vérifie ensuite comme celle de l'utilisateur, y compris une empreinte différente (`CHECKSUM_MISMATCH`, le `.part` gardé). L'utilisateur peut la remplacer ou la retirer (`task.update`) ; un retéléchargement l'oublie (le fichier a pu changer), mais garde celle de l'utilisateur.
  - L'application l'affiche avec son origine (« lue dans SHA256SUMS ») ; une case des options (« Enregistrement ») coupe la recherche.
  - Choix du 2026-11-08, confirmés par l'utilisateur le même jour : réglage activé par défaut ; requêtes sans cookies ni identifiants ; fichiers cherchés à côté de l'adresse de la tâche seulement ; empreinte voisine oubliée au retéléchargement.
- **Empreinte de chaque fichier** (bibliothèque, section 7.23, étape 2, depuis le 2026-12-03 ; décision de l'utilisateur du même jour) : toute tâche HTTP, FTP ou SFTP passe par `verifying` à la fin, même sans empreinte attendue, sauf une tâche interne (flux d'une vidéo, fichier d'une copie de site), qui n'entre pas dans la bibliothèque. La même lecture donne la SHA-256 du fichier, l'empreinte attendue dans un autre algorithme et celles des morceaux. La SHA-256 s'enregistre dans la tâche (`tasks.sha256`, migration 23) avant le renommage, puis passe dans `history.sha256` à la fin ; une tâche renommée sans elle (arrêtée sous une version d'avant) la calcule sur le fichier final avant d'enregistrer sa fin. SHA-256 par aws-lc (`aws-lc-rs`, déjà là pour TLS) : 1,7 fois plus rapide que `sha2` sur un processeur sans instructions SHA (`docs/MESURES.md`, 2026-12-03). Vidéo : SHA-256 du fichier fusionné, avant son nom final, effacée avant toute fusion (une fusion refaite n'écrit pas forcément les mêmes octets : identifiant aléatoire d'un Matroska) ; elle va à son terme comme la fusion (une tâche en `post_processing` ne passe pas en pause). Torrent d'un seul fichier à son nom (pas un fichier dans un dossier, dont l'entrée est le dossier) : SHA-256 après le renommage, avant le partage ; arrêtée, la reprise revérifie les morceaux et la refait. Ni torrent de plusieurs fichiers ni copie de site. La commande de fin (section 7.21) reprend cette SHA-256 pour `{sha256}` au lieu de relire le fichier. Banc face à aria2 : `auro direct --no-file-sha256` (option cachée) ne mesure que le transfert (décision du 2026-12-03).
- **Pas encore** : la vérification d'un fichier déjà terminé ; d'autres noms de listes (`sha256sum.txt`, `CHECKSUMS`) et SHA-512.

Si des empreintes par segment existent (torrent, Metalink), seul le segment fautif est téléchargé de nouveau (F-12). Les torrents le font déjà, morceau par morceau (section 7.16). Pour un Metalink qui publie des empreintes de morceaux (`pieces`), décisions de l'utilisateur du 2026-11-17 :
- **Moment** : à la fin, pendant `verifying`, en une seule lecture du `.part` (pas pendant le téléchargement).
- **Morceau faux** : seuls ses octets sont retéléchargés, de préférence depuis une autre source que celle qui l'a envoyé, puis le fichier est revérifié. Une source qui a envoyé 2 morceaux faux est écartée pour cette tâche, comme un miroir refusé (section 7.7).
- **Limite** : 3 tours « retéléchargement des morceaux faux, puis vérification » ; ensuite, échec `CHECKSUM_MISMATCH`, le `.part` gardé sous son nom provisoire, comme une empreinte du fichier différente.
- **Portée** : les empreintes de morceaux viennent seulement d'un Metalink, rien de nouveau dans `task.add` ni dans « Ajouter ». Les Propriétés montrent le nombre de morceaux, et combien ont été retéléchargés.
- **Mise en œuvre** (étape 5 de la phase 7, 2026-11-17) :
  - Lecture : `pieces` sous `file` (Metalink 4) ou `verification` (Metalink 3, rangs `piece` remis dans l'ordre, tous de 0 à n − 1). Les plus fortes (SHA-256, SHA-1, MD5) qui se lisent et dont le nombre convient à la taille annoncée ; sinon ignorées, sans écarter le fichier ni son empreinte entière. Enregistrées avec la tâche, dans la même transaction (table `task_pieces`, migration 12, section 5.2). Seulement par `metalink.add`.
  - Vérification : une seule lecture du `.part` donne l'empreinte de chaque morceau et, si la tâche en a une, celle du fichier. Des empreintes dont le nombre ne convient pas à la taille reçue sont ignorées (l'empreinte entière seule).
  - Tour de reprise, en une transaction : compte des tours et des morceaux, sources mises en cause, segments rouverts sur les morceaux faux (les octets autour restent, section 5.6, règle 2), passage de `verifying` à `active` (section 5.5). Le téléchargement reprend aussitôt, dans la même exécution, puis le fichier se vérifie de nouveau. Un arrêt avant ce tour laisse la tâche en `verifying` (la vérification se refait) ; après, en `active` avec ses morceaux à télécharger.
  - Source mise en cause : le moteur note la source de chaque segment quand une connexion le prend (`segments.source_id`). Un morceau faux compte contre la source qui l'a envoyé seule (`sources.bad_pieces`) ; un morceau venu de plusieurs sources ne met aucune d'elles en cause. Une nouvelle connexion va de préférence à une source qui a envoyé le moins de morceaux faux ; à 2, la source passe `failed` (« 2 morceaux faux envoyés », que les Propriétés montrent « Écartée : 2 morceaux faux envoyés ») et ne sert plus tant qu'une autre le peut.
  - Échec : après 3 tours, ou sans plages pour redemander un morceau (serveur sans `Range`, taille inconnue), `CHECKSUM_MISMATCH` avec le nombre de morceaux faux ; le `.part` reste sous son nom provisoire. Une relance manuelle (passage à `queued`) redonne 3 tours, et ne télécharge que les morceaux faux. Un retéléchargement remet les comptes à zéro.
  - Affichage : `task.get` (section 6.5) ; les Propriétés montrent « 10 morceaux de 64 Kio (SHA-1), 3 retéléchargés ». La CLI, après un échec d'une tâche aux empreintes de morceaux, conseille `auro resume` (trois tours aux seuls morceaux faux) ou `auro restart --delete-files`, et non de corriger l'empreinte.
  - Essai réel (2026-11-17, CLI sous Windows, moteur d'essai) : Metalink d'openSUSE (MirrorCache, `appdata.xml.gz` de Tumbleweed, 9 Mio, 10 morceaux SHA-1 de 1 Mio, 11 adresses) téléchargé et vérifié ; puis le même Metalink avec l'empreinte du 4ᵉ morceau changée : trois tours d'un seul morceau de 1 Mio redemandé au serveur réel, échec `CHECKSUM_MISMATCH`, `.part` gardé ; `auro resume` : trois nouveaux tours sans autre téléchargement. Il a corrigé un retour à la ligne dans le message d'échec.
  - Tests : lecture (formats 4 et 3, choix, rejets), réouverture des segments (couverture conservée, proptest), tour en base (mise en cause, écart, remise à zéro), téléchargements face à un serveur qui envoie des octets faux (seul le morceau faux redemandé, trois tours puis l'échec et la relance, miroir fautif écarté au profit de la référence, arrêt pendant la vérification, arrêt après un tour, empreinte entière lue dans la même lecture, serveur sans plages), protocole.

### 7.10 Paramètres par défaut

| Paramètre | Valeur de départ | Réglable |
| --- | --- | --- |
| Taille minimale d'un segment | 1 Mio | oui |
| Connexions au départ / plafond automatique | 4 / 16 | oui |
| Fenêtre de mesure du débit | 2 s | non |
| Point de contrôle de l'état | 2 s, ou 32 Mio reçus depuis le précédent | non |
| Délai de reprise (base / plafond) | 2 s / 5 min | oui |
| Échecs avant abandon | 10 | oui |
| Tampon d'écriture | 256 Kio à 1 Mio | non |
| Durée maximale d'octets en tampon | 500 ms | non |
| Réserve d'un seau de débit inemployé | 100 ms de son débit | non |
| Place laissée libre sur le disque de destination | 64 Mio | non |
| Vérification de la place pour les tâches en pause `disk_full` (seulement s'il y en a, audit P27) | 30 s | non |
| Contrôle des plages horaires (section 7.11 ; seulement s'il existe une planification, audit P27) | 15 s | non |
| Délai entre l'annonce d'une action de fin et son exécution | 60 s | non |

### 7.11 Planification (F-16)

Décisions du 2026-11-07 : une planification s'attache à une file ; ses actions de fin sont la mise en veille et l'extinction (la commande externe viendra avec F-34) ; une reprise manuelle hors des plages attend la plage suivante.

- **Règles.** Une planification porte un nom, un drapeau `enabled` et des règles : au moins une plage, et une action de fin (`onDone` : `none`, `sleep` ou `shutdown` ; `none` si absente).
  - Une plage : `days` (de 1, lundi, à 7, dimanche ; au moins un), `start` et `end` au format `HH:MM`, heure locale de la machine du moteur.
  - Une plage dont `end` est inférieur ou égal à `start` passe minuit, et appartient au jour où elle commence : « vendredi, 23:00 à 07:00 » couvre la nuit du vendredi au samedi. `start` égal à `end` : 24 h.
  - L'heure locale suit l'heure d'été du système (lue par SQLite, modificateur `localtime`). Un changement prévu de l'autre côté d'un changement d'heure se convertit avec le décalage de ce moment-là, pas celui d'aujourd'hui (`LocalNow::utc_of`, depuis le 2026-11-23, audit P19).
- **Ouverture.** Une file sans planification, ou dont la planification est désactivée, télécharge à toute heure. Sinon, elle est ouverte pendant ses plages et fermée en dehors.
  - Une file fermée ne démarre rien : ni ses tâches en file, ni ses nouvelles tentatives, ni une tâche reprise à la main, qui attend la plage suivante.
  - Quand elle ferme, ses tâches en cours s'arrêtent après leur point de contrôle et retournent en file (`active` → `paused` cause `schedule` → `queued`, comme à l'arrêt du moteur, section 7.4 ; la cause est `schedule` depuis le 2026-11-23, audit P10). Un partage de torrent, une vérification et une commande de fin continuent (audit P2, P3). Une remise en file refusée par la base se réessaie à chaque tour de la boucle, au lieu de laisser la tâche en pause (audit P11). Elles reprendront à la plage suivante, à partir de leurs octets enregistrés.
  - Une tâche restée `active` après un arrêt brutal du moteur, dans une file fermée à son redémarrage, retourne de même en file (`paused`, cause `schedule`, puis `queued`).
  - Le moteur contrôle les plages toutes les 15 s : une file s'ouvre ou se ferme au plus 15 s après l'heure prévue.
- **Protocole.** `schedule.list` et `sync.snapshot` décrivent chaque planification : `scheduleId`, `name`, `enabled`, `rules`, `open` (ses files peuvent télécharger ; toujours vrai si elle est désactivée) et `nextChangeAt` (prochain changement d'ouverture, millisecondes Unix, `null` s'il n'y en a pas).
  - `schedule.set` crée une planification (sans `scheduleId`) ou la remplace ; `enabled` vaut vrai s'il est absent. Des règles invalides sont refusées par `INVALID_PARAMS`, un identifiant inconnu par `SCHEDULE_NOT_FOUND`.
  - `queue.create` et `queue.update` acceptent `scheduleId` ; `null` détache la planification. Une file la décrit dans `scheduleId`.
  - `schedule.delete` la supprime ; ses files la perdent, ce qu'annonce `queue.updated`.
  - Chaque changement, et chaque ouverture ou fermeture, est annoncé par `schedule.updated` avec une nouvelle révision.
- **Action de fin.** Quand une tâche d'une file planifiée se termine, et que la planification active de cette file a une action de fin, le moteur l'arme. Dès que la file n'a plus rien à télécharger (aucune tâche en file, en cours, en attente d'une nouvelle tentative, en vérification ou en finition ; les pauses ne comptent pas), il l'annonce par `engine.endAction`, avec l'heure prévue `at`, une minute plus tard.
  - L'utilisateur qui met en pause ou annule une tâche d'une file armée la désarme (depuis le 2026-11-23, audit P5, décision 4) : une file vidée par ses pauses n'éteint pas la machine. Une autre tâche qui se termine d'elle-même la réarme. Un partage de torrent ne compte pas comme du travail (audit P4).
  - Pendant cette minute, `engine.cancelEndAction` l'annule ; elle tombe aussi d'elle-même si la file a de nouveau du travail, ou si sa planification ne la demande plus (désactivée, action changée, planification détachée). L'annulation est annoncée par `engine.endAction` avec `pending` à `null`.
  - À l'heure dite, le moteur exécute l'action, puis l'annonce de même ; si le système la refuse, `error` le dit. L'action s'exécute hors de la boucle du moteur (la veille ne rend la main qu'au réveil), qui continue de répondre ; son issue est annoncée quand elle revient (depuis le 2026-11-23, audit P6).
  - Une seule action de fin à la fois. `sync.snapshot` porte celle qui est annoncée dans `endAction`.
  - Exécution : sous Windows, `SetSuspendState` pour la veille, `%SystemRoot%\System32\shutdown.exe /s /t 0` pour l'extinction ; sous Linux, `systemctl suspend` ou `systemctl poweroff`. Ailleurs (Android), l'action est refusée.
  - Seul `aurod` branche ces actions. La bibliothèque du moteur, ses tests et ses bancs n'en ont aucune, et refusent. `aurod --simulate-power` écrit l'action dans son journal au lieu de l'exécuter, pour les essais.
  - Portée (section 6.9) : créer, modifier, supprimer ou attacher une planification demande la portée `admin` ; annuler une action de fin, `control`.

### 7.12 Déplacer et renommer (depuis le 2026-11-08)

« Déplacer/Renommer » change le dossier ou le nom du fichier d'une tâche qui ne tourne pas : `queued`, `paused`, `retry_wait`, `failed`, `cancelled` ou `completed`. Une tâche `active` est refusée (`INVALID_STATE`) : il faut d'abord l'arrêter. Protocole : `task.update` avec `destDir`, `fileName`, ou les deux.

- **Ce qui bouge** : le fichier final d'une tâche terminée, le `.part` des autres, que le téléchargement continue ensuite au nouvel endroit. Une tâche pas encore préparée n'a pas de fichier : la préparation prendra ce dossier et ce nom.
- **Nom choisi** : il est gardé dans `tasks.requested_name` (migration 0003) et sert aussi de nom affiché. La préparation le prend au lieu du nom du serveur, avec « nom (1).ext » s'il est déjà pris (section 7.1, étape 3), et il survit au retéléchargement. `task.add` accepte aussi `fileName`.
- **Vérifications**, avant de toucher au disque :
  - un nom valide sur ce système, tel quel : `net::filename::sanitize` doit le rendre inchangé. Sinon le refus est `INVALID_PARAMS`, avec une proposition ; le moteur ne corrige pas en silence ;
  - un dossier existant, en chemin absolu (`DEST_NOT_WRITABLE`) ;
  - aucun fichier ni `.part` à ce nom, et aucune autre tâche du dossier qui l'a réservé (`FILE_EXISTS`) : le moteur n'écrase jamais un fichier. Sous Windows, changer seulement la casse du nom est permis ;
  - le fichier d'une tâche terminée existe encore (`FILE_MISSING`). Un `.part` absent n'empêche rien : la reprise le recrée (section 7.4).
- **Même volume** : un renommage, durable (dossiers vidés sur disque sous Linux). Le fichier est à sa place au retour de `task.update`.
- **Autre volume** : le renommage échoue (`CrossesDevices`) et le fichier est copié hors de la boucle du planificateur, qui ne se bloque pas.
  - La copie va d'abord dans `<destination>.auro-move`. Elle est vidée sur disque avec la date de modification d'origine, puis renommée à sa destination.
  - `task.update` répond dès le début de la copie, avec `moving` à vrai et l'ancien emplacement.
  - La fin est annoncée par `task.updated`, avec `moving` à faux et le nouvel emplacement. Si la copie échoue, l'annonce porte l'ancien emplacement et `moveError`, et la copie partielle est effacée.
  - Pendant la copie, la tâche ne démarre pas. Elle ne se retire pas, ne s'annule pas, ne se retélécharge pas et ne se déplace pas ; ces demandes sont refusées par `INVALID_STATE`. Elle peut seulement être mise en pause ou reprise.
  - Un arrêt du moteur n'attend pas la fin d'une copie : la reprise au démarrage s'en occupe.
  - Une copie finie que la base refuse d'enregistrer garde son journal : l'annonce porte `moveError` (le déplacement se terminera au prochain démarrage), la tâche reste en déplacement jusque-là, et la reprise au démarrage la finit (depuis le 2026-11-23, audit P17 : le journal était oublié, la copie restait orpheline).
- **Journal** (table `file_moves`, section 5.3) : écrit avant le premier changement sur le disque.
  - Phase `moving` : la tâche porte encore l'ancien emplacement.
  - La tâche ne prend le nouveau que quand le fichier y est, dans la même transaction que la fin du journal. Pour une copie, l'original n'est effacé qu'ensuite, en phase `moved`. À tout instant, la tâche désigne donc un fichier complet.
- **Reprise au démarrage**, avant toute exécution (`moves::recover`) :
  - phase `moved` : l'original est effacé ;
  - copie temporaire présente : effacée ;
  - seule la destination existe : le renommage avait eu lieu, la tâche la suit ;
  - les deux existent après une copie, de même taille : la copie était complète et renommée ; la tâche la suit, l'original est effacé ;
  - sinon, la tâche garde son ancien emplacement, et aucun fichier n'est effacé.
- **Historique** : pour une tâche terminée, le chemin de sa dernière fin (`history.final_path`) suit le fichier.
- **Tests** : chaque point d'arrêt de la reprise (`moves::tests`) ; un arrêt simulé entre le renommage et l'enregistrement, suivi d'un redémarrage du moteur (`scheduler::tests`). Les copies vers un autre volume sont simulées dans les tests par un dossier `autre-volume`. Un essai sur deux vrais volumes reste à faire.

### 7.13 Actualiser l'adresse (depuis le 2026-11-08)

« Actualiser l'adresse » remplace l'adresse d'une tâche qui ne tourne pas, typiquement un lien expiré ou à usage limité, régénéré sur le site d'origine. Les états permis sont ceux de la section 7.12. Protocole : `task.update` avec `url`.

- **Tâche commencée** (taille connue, ni terminée ni annulée) : le moteur interroge d'abord la nouvelle adresse (préparation, section 7.1), hors de sa boucle, avec les en-têtes de la tâche.
  - Elle doit annoncer la même taille, sinon `SOURCE_MISMATCH`. Si elle ne répond pas, `SOURCE_UNREACHABLE`, avec la cause classée (section 6.8). Rien ne change alors.
  - Si elle est acceptée, ses validateurs (`ETag`, `Last-Modified`) et sa prise en charge des plages remplacent ceux de l'ancienne adresse. La suite du téléchargement les vérifie par `If-Range` (section 7.4).
  - **La validation repose uniquement sur la taille annoncée du fichier ; aucune comparaison de contenu ni d'empreinte n'est faite avant la reprise.** Décision du 2026-11-08, confirmée par l'utilisateur à titre provisoire : seule la taille relie les octets déjà reçus à la nouvelle adresse. Deux serveurs d'un même fichier ont rarement le même `ETag`, et l'exiger refuserait presque tout lien régénéré. C'est une validation faible (section 7.4, étape 5) ; une empreinte fournie (F-11, section 7.9) reste la seule garantie : elle est vérifiée à la fin, sur tout le fichier. Plus tard, peut-être : comparer aussi `ETag`, `Last-Modified`, ou une empreinte publiée, quand les deux adresses les donnent.
  - Une nouvelle adresse sans plages fait repartir le téléchargement du début.
- **Tâche pas encore préparée, terminée ou annulée** : l'adresse est remplacée sans être interrogée ; la prochaine préparation l'interrogera. Le nom affiché, tant que ni le serveur ni l'utilisateur n'en ont donné, suit la nouvelle adresse.
- **Cookies** : si l'hôte change, les en-têtes secrets de la tâche (`Cookie`, `Authorization`, `Proxy-Authorization`) ne suivent pas. Ils sont effacés, référence d'abord puis coffre (section 5.1), et la vérification se fait sans eux. Les autres en-têtes (`Referer`, `User-Agent`) restent.
- **Échecs** : les échecs comptés de la source sont oubliés. L'état de la tâche ne change pas ; l'application relance d'elle-même une tâche en échec après l'actualisation.
- **Annonce** : `task.updated` avec `displayName`.
- **Pas encore** : la capture du nouveau lien par l'extension (IDM ouvre la page d'origine et attend le prochain clic) ; aujourd'hui, l'adresse se colle.

### 7.14 Identifiants de sites (F-06, depuis le 2026-11-08)

Comme l'onglet « Logins de sites » d'IDM : un nom d'utilisateur et un mot de passe par site, envoyés quand un serveur de ce site les demande. Cela sert aux serveurs qui demandent une identification HTTP (`401` avec `WWW-Authenticate`), par exemple un dossier protégé, certains liens directs de services de débridage, un serveur privé. Un site qui identifie par un formulaire et des cookies se télécharge par l'extension, qui transmet les cookies (section 4.5).

- **Enregistrement** : table `site_logins` (migration 0004). Le mot de passe va au coffre du système (section 5.1), la base n'en garde que la référence ; il ne ressort jamais par le protocole.
- **Site** : une adresse ou un nom d'hôte, normalisé à l'enregistrement (`[protocole://]hôte[:port][chemin]`, sans `/` final, hôte en minuscules ; ni identifiants, ni paramètres, ni ancre).
  - `exemple.org` vaut pour HTTP et HTTPS, pour l'hôte et ses sous-domaines (`dl.exemple.org`), sur tous les ports. Depuis le 2026-11-17, aussi pour FTP, FTPS et SFTP (section 7.22) ; `ftp://`, `ftps://` et `sftp://` sont des protocoles de site acceptés (ports par défaut : 990 pour FTPS, 22 pour SFTP).
  - Un protocole, un port ou un chemin précisés restreignent la portée. Un chemin couvre ce qui est dessous : `/prive` couvre `/prive/a`, pas `/privee`.
  - Si plusieurs sites conviennent, le plus précis l'emporte : le chemin le plus long, puis l'hôte exact, puis le protocole précisé.
  - Un site n'a qu'un jeu d'identifiants.
- **Choix pour une tâche** : au départ de chaque exécution, les identifiants du site de son adresse, mot de passe lu au coffre. Si la tâche porte son propre en-tête `Authorization` (section 6.5, en-têtes), il passe avant, et aucun identifiant de site n'est utilisé. Un mot de passe absent du coffre : la tâche part sans.
- **Envoi** : rien d'avance.
  - À la première demande du serveur, le moteur répond et recommence la requête, à l'adresse qui l'a demandée. Il refuse si cette adresse n'est pas du site : après une redirection vers un autre hôte, rien n'est envoyé à celui-ci.
  - Ensuite, toutes les requêtes de l'exécution, toutes connexions confondues, portent l'identification.
  - Digest (RFC 7616) est préféré à Basic (RFC 7617), et SHA-256 à MD5. Variantes prises en charge : `MD5`, `MD5-sess`, `SHA-256`, `SHA-256-sess`, avec `qop=auth` ou sans `qop`. Ne sont pas prises en charge : `auth-int`, `SHA-512-256`, NTLM et Negotiate.
  - Un nonce Digest périmé (`stale=true`) est renouvelé sans compter comme un refus.
- **Basic sur une connexion non chiffrée** : refusé, car le mot de passe y circulerait en clair. Le moteur n'envoie rien, et la tâche échoue avec `AUTH_FAILED`, avec un message qui le dit. Digest reste permis en HTTP : le mot de passe n'y circule pas. Décision du 2026-11-08, confirmée par l'utilisateur : le moteur n'envoie **jamais** d'en-tête `Authorization: Basic` sur `http://`, même si d'autres outils (IDM) le font ; un site qui l'exige doit passer par HTTPS, et le message de l'échec le dit.
- **Échecs** (section 6.8) :
  - `AUTH_REQUIRED` : le serveur demande une identification, et aucun identifiant ne convient à cette adresse, ou le schéma demandé n'est pas pris en charge ;
  - `AUTH_FAILED` : les identifiants envoyés sont refusés, ou Basic est demandé en clair ;
  - les deux sont définitifs : la tâche se relance une fois les identifiants corrigés.
  - Un `401` sans `WWW-Authenticate` reste `HTTP_STATUS`.
- **Actualiser l'adresse** (section 7.13) : la vérification de la nouvelle adresse utilise les identifiants de son site.
- **Protocole** : `login.list` (`items[]` : `loginId`, `site`, `username`, `allowPlain`) ; `login.set` (`loginId` pour modifier, `site`, `username`, `password`, `allowPlain`), qui rend les identifiants enregistrés ; `login.delete` (`loginId`). Les trois demandent la portée `admin` (section 6.9), même la liste, qui montre les noms d'utilisateur.
  - `allowPlain` (depuis le 2026-11-17, section 7.22) : FTP sans chiffrement permis pour ce site. Absent, il garde la valeur enregistrée ; faux pour de nouveaux identifiants.
  - `keyPath` (depuis le 2026-11-17, section 7.22) : chemin absolu d'un fichier de clé privée, pour SFTP ; `password` est alors sa phrase de passe, vide permise (et donnée vide si absente pour de nouveaux identifiants). Chaîne vide : la clé est retirée, et un mot de passe doit être redonné ; absent : inchangé. Un fichier introuvable : `INVALID_PARAMS`. Des identifiants à clé ne servent ni à HTTP ni à FTP. Le chemin est rendu par `login.list` (pas le contenu de la clé, jamais lue par le protocole).
  - Pour de nouveaux identifiants, `password` est obligatoire ; pour une modification, absent, il garde celui enregistré.
  - Refus `INVALID_PARAMS` : site invalide, site déjà enregistré, nom vide, de plus de 256 octets, avec `:` (interdit par Basic) ou un caractère de contrôle, ou mot de passe vide.
  - Refus `LOGIN_NOT_FOUND` : identifiant inconnu.
  - Pas de notification : un client relit la liste quand il l'affiche.
- **Coffre** : le nouveau mot de passe est écrit avant sa référence, l'ancien effacé après ; un retrait efface la référence, puis le mot de passe. Le ramassage du démarrage garde les mots de passe des identifiants (`store::headers::all_secret_refs`).
- **CLI** : `auro login list`, `auro login set <site> -u <nom>` (mot de passe saisi sans écho, ou `--password-stdin`, jamais en argument ; `--allow-plain` ou `--require-tls` pour FTP, section 7.22 ; `--key <fichier>` (la phrase de passe est alors demandée) ou `--no-key` pour SFTP), `auro login remove <site>`.
- **Application** : onglet « Identifiants de sites » des options, avec une liste, « Nouveau… », « Modifier… » et « Supprimer ». Le champ du mot de passe reste vide à la modification, et vide garde celui enregistré.
- **Bearer** (F-06) : un jeton se donne par l'en-tête `Authorization` de la tâche (`auro add -H "Authorization: Bearer …"`), qui va au coffre (section 5.1).

### 7.15 Réseau utilisable et arrière-plan (depuis le 2026-11-09)

Le moteur ne sait pas seul si le réseau convient : l'application le lui dit (`engine.setNetwork`). Sans réseau utilisable, rien ne démarre, sauf le calcul d'une empreinte, qui n'en a pas besoin ; les tâches en cours retournent en file (`active`, puis `paused` cause `network`, puis `queued`), comme à la fermeture d'une plage horaire (la cause enregistrée était `user` jusqu'au 2026-11-23, audit P10 ; un changement d'interface des torrents est aussi `network`). Au retour du réseau, tout repart, et les tâches qui attendaient un nouvel essai après une erreur de réseau (`NET_UNREACHABLE`, `NET_TIMEOUT`, survenue avant que l'application ne dise la coupure) repartent aussitôt, sans attendre leur délai ; celles qu'un serveur a fait attendre gardent le leur. L'état est annoncé (`engine.network`) et figure dans l'instantané (`networkUsable`). Il n'est pas enregistré : vrai au démarrage d'`aurod`, qui ne le change jamais lui-même.

Application Android (phase 4, étape 4) :

- Le moteur y démarre sans réseau utilisable (`Planning::network_usable`). L'application le dit utilisable quand le réseau convient (connecté ; en Wi-Fi ou en Ethernet, facturé ou non, avec « Wi-Fi seulement » : jamais les données mobiles ; depuis le 2026-11-24, audit C17, décisions de l'utilisateur ; avant : « sans frais au volume », qui laissait passer des données mobiles déclarées sans frais et refusait un Wi-Fi facturé) **et** qu'Android protège le processus : un transfert lancé par l'utilisateur (Android 14 et plus, `JobScheduler`, `setUserInitiated`, contrainte de réseau : quelconque, ou avec « Wi-Fi seulement » une requête de réseau Wi-Fi ou Ethernet, VPN accepté par-dessus), un service au premier plan de type « synchronisation de données » (Android 8 à 13), ou l'application à l'écran. Un processus qu'Android peut tuer à tout moment ne télécharge pas sans protection ; rien ne part au démarrage de l'appareil sans l'utilisateur.
- Pourquoi le transfert lancé par l'utilisateur à partir d'Android 14 : à partir d'Android 15, un service « synchronisation de données » est limité à 6 heures par période de 24 heures (remises à zéro quand l'utilisateur revient dans l'application), et ne peut pas être démarré au démarrage de l'appareil (documentation d'Android, consultée le 2026-11-09). Le transfert n'a pas de limite fixe ; Android l'arrête si sa contrainte de réseau tombe, ou pour la santé de l'appareil, puis le relance de lui-même.
- Le transfert ou le service se demande quand une tâche est en file ou en cours et que l'application est à l'écran (Android l'exige) ; il se termine quand il n'y a plus rien à faire. Sa notification montre le nombre de téléchargements, l'avancement global et le débit, ou la cause de l'attente (« En attente du réseau », « En attente du Wi-Fi », aussi en bandeau dans la liste), avec « Tout mettre en pause ». Une fin ou un échec, l'application n'étant pas à l'écran, fait une notification.
- Redémarrage de l'appareil, avec l'option « Reprendre après le redémarrage » (désactivée par défaut) : sous Android 8 à 13, le service repart ; à partir d'Android 14, Android ne laisse démarrer ni service ni transfert à ce moment, et une notification propose de reprendre d'un geste.
- Liens partagés ou ouverts : reçus par une activité à part, sans fenêtre, toujours neuve (`ShareActivity`). Confiés à la fenêtre principale, ils se perdaient quand Android la recréait depuis son état sauvegardé (processus arrêté, fenêtre restée dans les applications récentes) : constaté sur la tablette le 2026-11-09.
- Essais du 2026-11-09 sur la tablette (Android 15) : ISO de 756 Mio menée à terme l'application en arrière-plan, notification à jour, transfert fermé à la fin ; Wi-Fi coupé en cours : transfert arrêté par Android, rien de reçu, puis relancé de lui-même au retour du Wi-Fi, l'application toujours en arrière-plan, et le téléchargement fini avec l'empreinte publiée ; « Wi-Fi seulement » avec le réseau déclaré facturé : rien de reçu, bandeau « En attente du Wi-Fi », reprise ensuite ; lien ouvert après l'arrêt du processus : ajouté. Le même jour, DVD Debian de 3,7 Gio : lien ouvert au tout premier démarrage de l'application (données effacées), application en arrière-plan, 25 à 29 Mio/s ; tablette redémarrée (`adb reboot`, accord de l'utilisateur) à 2,0 Gio ; après le déverrouillage par l'utilisateur, notification « Téléchargements à reprendre », touchée : reprise à 2,2 Gio sous un transfert lancé par l'utilisateur, fin en arrière-plan, empreinte publiée vérifiée par le moteur puis recalculée sur l'appareil (`sha256sum`). « Tout mettre en pause », touché dans la notification dépliée : transfert fermé, notification retirée, fichier immobile, tâche en pause. Pas encore essayés : Android 8 à 13 (service).
- Essais du 2026-11-09 sur le téléphone Galaxy S25 Ultra, passé entre-temps à Android 17 (API 37 ; l'application vise l'API 35) : DVD Debian de 3,7 Gio ouvert au tout premier démarrage, application à l'écran, 41 Mio/s, empreinte juste ; le même, application en arrière-plan sous un transfert lancé par l'utilisateur, 40 Mio/s, notification à jour, transfert fermé à la fin, empreinte juste ; le même encore, processus de l'application tué (`kill -9`) à 1,0 Gio : Android relance aussitôt le processus pour le transfert, qui reprend sans repartir de zéro et finit avec l'empreinte juste. Chaque empreinte est vérifiée par le moteur, puis recalculée sur l'appareil. L'antivirus AVG du téléphone signale l'application (paquet de mise au point signé par la clé d'essai, installé par adb) comme « application suspecte » à son installation : à suivre pour la diffusion (paquet signé, distribution par une boutique).
- Premier démarrage par un lien (essai du 2026-11-09) : le moteur d'Android n'a pas de dossier « Téléchargements » du système à prendre par défaut, et l'application ne règle `downloads.dir` qu'après une première réponse du moteur ; un ajout arrivé avant était refusé (`DEST_NOT_WRITABLE`), et le lien perdu. Les ajouts de l'application attendent désormais la fin de ce réglage.

### 7.16 Torrent (phase 5, conception du 2026-11-09)

Conception arrêtée après le prototype (`experiments/torrent/README.md`) et les décisions de l'utilisateur du 2026-11-09. Mise en œuvre par étapes (3a à 3e, CLAUDE.md) ; ce qui n'est pas encore fait reste refusé par `CAPABILITY_MISSING`.

**Bibliothèque.** librqbit 9.1.0, sans ses fonctions par défaut, avec `rust-tls` (rustls et aws-lc, comme le reste du moteur), derrière le module `torrent` : rien d'autre dans le moteur ne la connaît, pour pouvoir en changer (section 9.2). Une seule session par moteur, créée au premier torrent à démarrer : un moteur sans torrent n'ouvre ni port ni DHT.

**Ajout.** `task.add` reçoit dans `sources[0]` soit `url`, un lien `magnet:`, soit `torrent`, le contenu d'un fichier `.torrent` en base64. La tâche est de type `torrent`. Les métadonnées d'un lien magnet s'obtiennent au démarrage de la tâche, par le DHT et les pairs, comme la préparation d'un téléchargement HTTP (section 7.1). La table `torrents` garde l'empreinte d'information, le lien et les métadonnées une fois connues ; `task_files` reçoit les fichiers, tous choisis par défaut.

**Fichiers.**
- Torrent à un fichier : `destDir/<nom>`. À plusieurs fichiers : `destDir/<nom du torrent>/<chemins>`.
- Chaque composant de nom passe par `net::filename::sanitize` (section 8.1 : un chemin du torrent ne sort jamais du dossier).
- Refusés à l'ajout (`INVALID_PARAMS`, « fichier .torrent invalide ») : un composant `..`, un séparateur dans un nom, un fichier sans nom, deux noms identiques (librqbit) ; et, depuis la porte de la phase 5 (2026-11-10, décision de l'utilisateur), deux fichiers au même chemin une fois les noms nettoyés (`CON` et `_CON` sous Windows, `a\0b` et `a_b`) ou un fichier et un dossier de même nom (`fin` et `fin/x`), sans distinguer la casse sous Windows et Android. Sinon deux fichiers s'écriraient dans le même `.part`. Tests de propriétés (`torrent::fuzz`) : octets quelconques, `.torrent` abîmés ou aux noms hostiles, liens magnet quelconques ; jamais de panique, et un torrent accepté reste dans son dossier, chaque nom étant un seul composant nettoyé.
- Le premier élément (fichier ou dossier) évite un nom déjà pris, comme en HTTP (« nom (1) »).
- Chaque fichier s'écrit sous `<nom>.part` jusqu'à la fin du torrent.
- Les morceaux à cheval sur un fichier non choisi écrivent une partie de ce fichier : il reste en `.part` et part avec la tâche.

**Écriture et reprise : la vérité vient des données.**
- Le prototype l'a montré : librqbit et libtorrent font tous deux confiance à leur état de reprise, et finissent avec un fichier faux après des écritures perdues.
- Le moteur n'utilise donc ni la reprise rapide de librqbit ni sa persistance. Chaque démarrage d'une tâche torrent (ajout, reprise, redémarrage du moteur) revérifie l'empreinte de chaque morceau présent sur disque.
- Pendant cette vérification, la tâche est `active`, avec la phase `checking` dans son avancement. Elle a pris moins de 2 s pour 756 Mio au prototype.
- En conséquence, `done_bytes` et `task_files.done_bytes` ne sont qu'une indication pour un torrent. La règle 1 de la section 5.6, qui sert à ne compter que des octets vidés sur disque, n'y est pas nécessaire : un compteur trop optimiste ne fait rien perdre, puisque la reprise ne s'en sert pas.
- Le stockage du torrent est celui du moteur (trait `TorrentStorage` de librqbit) : écritures et lectures positionnées dans les `.part`.

**Fin.**
- Quand tous les morceaux des fichiers choisis sont là, chaque fichier est vidé sur disque, puis prend son nom final.
- La tâche passe ensuite à `seeding`, ou à `completed` si aucun partage n'est demandé.
- Un arrêt entre ces étapes laisse la tâche `active`. Au redémarrage, le stockage retrouve chaque fichier sous l'un ou l'autre nom, et la vérification complète refait le point.

**Partage** (décision de l'utilisateur du 2026-11-09 : jusqu'au ratio 1).
- Réglage `torrent.ratioLimit`, 1,0 par défaut : nombre réel, `0` pour ne pas partager, `null` pour partager sans limite. `torrents.ratio_limit` le remplace pour une tâche.
- `torrents.seed_time_limit_s` borne la durée, si l'utilisateur la fixe.
- La tâche reste `seeding` jusqu'à avoir envoyé `ratioLimit` × la taille des fichiers choisis, puis passe à `completed` et quitte la session.
- `torrents.uploaded_bytes` cumule les octets envoyés, d'une session à l'autre.
- Sous Android, le partage n'a lieu que sur un réseau sans frais au volume (précisé à l'étape 3b).

**Réseau** (décision de l'utilisateur du 2026-11-09 : port d'écoute, sans UPnP).
- Connexions entrantes en TCP sur un port fixe : `torrent.listenPort`, tiré au hasard entre 49152 et 65535 au premier démarrage de la session, puis gardé. Sous Windows, le pare-feu demande une fois s'il faut autoriser `aurod`.
- Pas d'UPnP par défaut (`torrent.upnp`, faux) : le moteur ne modifie pas la box.
- DHT actif, avec sa table gardée dans le dossier de données du moteur. Échange de pairs (PEX) actif. Pas de découverte sur le réseau local. uTP inactif (expérimental dans librqbit).
- Liaison à une interface (VPN, section 8.1) : étape 3d, y compris sous Windows, que librqbit ne gère pas (mise en œuvre ci-dessous).
- `engine.setNetwork` (section 7.15) arrête les torrents comme les autres tâches.

**Limites de débit.**
- La limite globale de réception s'applique aux torrents par le limiteur de librqbit, à part de celle des téléchargements HTTP. Les deux ensemble peuvent donc dépasser la limite globale, jusqu'au double.
- `uploadBps` (`limits.set`) limite l'envoi.
- `speedLimitBps` d'une tâche torrent limite sa réception.
- La limite d'une file ne s'applique pas aux torrents en v1.

**Pas en v1** (décision de l'utilisateur du 2026-11-09) : chiffrement du protocole (MSE/PE), sources web (BEP 19), torrents v2 (BEP 52).

**Mise en œuvre de l'étape 3a (2026-11-09).**
- **Fait** : ajout par lien magnet ou fichier `.torrent` (section 6.5) et téléchargement jusqu'à la fin.
  - Module `torrent` : session, stockage dans les `.part`, revérification à chaque démarrage, vidage sur disque puis renommage à la fin.
  - `store::torrents` ; colonne `kind` lue dans `TaskRow`.
  - Pas de nouvelle migration : la migration 1 avait déjà les tables `torrents` et `task_files`.
  - En attendant l'étape 3b, un torrent terminé passe directement à `completed`, sans partage.
- **Vérifications** :
  - Le moteur refuse un `.torrent` dont le nombre d'empreintes de morceaux ne correspond pas à la taille, ce que librqbit ne vérifie pas : un tel fichier n'échouait qu'à la vérification.
  - Le moteur attend que librqbit ait fermé tous les fichiers d'un torrent avant de les renommer ou de les effacer. Sous Windows, un fichier encore ouvert ne disparaît pas tout à fait.
- **Tests** : essaim local de deux pairs, sans Internet, couvrant :
  - un fichier seul, plusieurs fichiers avec dossiers et fichier vide ;
  - un lien magnet ;
  - un nom déjà pris (« nom (1) ») ;
  - un `.part` effacé pendant une pause, retrouvé et retéléchargé ;
  - la reprise après un redémarrage du moteur ;
  - l'annulation avec effacement des fichiers ;
  - le même torrent ajouté deux fois ;
  - des noms hostiles nettoyés (`CON`, `a<b`) et un chemin en `..` refusé.
- **Constaté** : `librqbit::create_torrent` (9.1.0) oublie l'empreinte du dernier morceau quand le dernier fichier est vide. Le moteur ne s'en sert pas ; les tests écrivent leurs `.torrent` eux-mêmes.

**Mise en œuvre de l'étape 3b (2026-11-09).**
- **Session** : elle s'ouvre avec le premier torrent en cours et se ferme avec le dernier. Sans torrent en cours, il n'y a ni port ouvert ni DHT. `engine.setNetwork` arrête les torrents, donc la session.
- **Partage** :
  - Fin du téléchargement : le torrent quitte la session, les fichiers choisis sont vidés sur disque puis renommés.
  - Si un partage est demandé, la tâche passe à `seeding` et le torrent revient dans la session sur les fichiers finaux. librqbit les revérifie en entier avant de partager, ce qui sert de vérification finale sur disque.
  - Le partage finit au ratio, compté sur la taille des fichiers choisis et les octets envoyés depuis l'ajout (`torrents.uploaded_bytes`). La tâche passe alors à `completed`, avec sa ligne d'historique.
  - Le ratio vient de `torrents.ratio_limit`, sinon du réglage `torrent.ratioLimit`. Il est lu au début de chaque exécution.
- **Interruptions du partage** :
  - Une pause pendant le partage l'arrête, et la tâche est terminée (`seeding` → `completed`). Une annulation pendant le partage l'annule ; avec `deleteFiles`, les fichiers terminés partent aussi.
  - Arrêt du moteur, réseau inutilisable, ou réseau facturé (`engine.setNetwork` avec `metered`) : la tâche reste `seeding`. Le planificateur relance son partage quand le réseau convient et n'est pas facturé.
  - Un partage ne prend pas de place dans sa file et ne suit pas ses plages horaires.
  - Si les fichiers terminés ont changé sur le disque, ou si la session ne s'ouvre pas, le partage s'arrête et la tâche est terminée.
- **Android** : l'application dit `metered` (réseau sans `NOT_METERED`). Le partage ne demande pas la protection d'Android : il n'a lieu que si l'application est à l'écran ou qu'un téléchargement est protégé, et jamais sur un réseau facturé.
- **Limites** : `uploadBps` global ; la limite globale de réception vaut aussi pour la session, à part du HTTP. Les deux s'appliquent aussitôt à la session ouverte. La limite propre à une tâche torrent vaut à sa prochaine reprise.
- **Choix des fichiers** : `task.setFiles` et `include: files` (section 6.5).
  - Une exécution en cours relit le choix à chaque seconde et le transmet à librqbit.
  - Seuls les fichiers choisis sont vidés et renommés à la fin.
  - Un fichier non choisi garde les octets des morceaux qu'il partage avec un fichier choisi, sous son `.part`, qui part avec la tâche.
- **Réglages** : `torrent.ratioLimit` et `torrent.upnp` (section 6.5).
- **Tests** : partage jusqu'au ratio avec un pair local qui vient télécharger, pause pendant le partage, reprise du partage après un redémarrage du moteur, partage retenu sur un réseau facturé puis repris, choix des fichiers en cours de téléchargement ; protocole (limites, ratio, UPnP, réseau facturé, `task.setFiles`).
- **Essai réel** (2026-11-09, WSL) : `aurod` d'essai et la CLI. Netinst Debian 13.7 (756 Mio) par un lien magnet sans tracker (DHT seul), ratio 0, envoi limité à 100 Kio/s : terminé en 27 s, empreinte publiée juste. La table du DHT ne s'est pas enregistrée en si peu de temps (librqbit l'écrit toutes les 60 s).
- **Reste après l'étape 3b** : le banc de reprise des torrents (3c) et la liaison à une interface réseau, Windows compris (3d). La durée de partage (`torrents.seed_time_limit_s`) n'est pas encore suivie.

**Mise en œuvre de l'étape 3c (2026-11-09) : banc de reprise des torrents.**
- **Banc** (`crates/daemon/tests/crash_torrent.rs`) : `aurod` télécharge plusieurs torrents à la fois depuis un pair local (`testing::swarm`, librqbit, envoi bridé pour que chaque cycle tombe en plein téléchargement). Le banc en ajoute par le protocole (`.torrent` en base64) pour en garder toujours trois en cours : un seul fichier ou un dossier, avec des sous-dossiers et des fichiers vides, sans partage (ratio 0).
  - Chaque cycle tue `aurod` à un instant aléatoire, sauf un sur cinq qui finit par `engine.shutdown`.
  - Un arrêt sur deux est suivi d'une écriture perdue simulée : une plage de 64 Kio au plus mise à zéro dans un `.part` au hasard, comme un cache du système perdu avec la machine.
  - Après chaque arrêt : aucune tâche en échec ni annulée ; chaque torrent terminé a tous ses fichiers sous leur nom final, identiques octet par octet au contenu partagé, et plus aucun `.part`. Le banc compte les arrêts tombés entre le renommage et l'enregistrement de la fin, que la reprise doit achever.
  - À la fin, `aurod` reprend tout sans arrêt jusqu'au bout, et chaque torrent est vérifié.
  - Réglages : `AURO_CRASH_CYCLES` (6 par défaut, version courte de `cargo test`), `AURO_CRASH_TASKS`, `AURO_CRASH_SIZE`, `AURO_CRASH_SECONDS`, `AURO_CRASH_SEED` pour rejouer un échec.
- **`aurod --torrent-peers`** (essais seulement) : les torrents ne passent que par ces pairs, sans DHT ni connexion entrante.
- **Campagnes** : voir la section 9.1.
- **Constaté** : sans dossier de destination explicite, librqbit (9.1.0) range sans son dossier un torrent « à plusieurs fichiers » qui n'en contient qu'un. Le moteur donne toujours le dossier et garde celui du torrent (test `a_folder_torrent_with_one_file_keeps_its_folder`) ; le pair de test, qui ne le donnait pas, ne trouvait pas ses données, d'où des torrents bloqués à 0 octet dans la première campagne.
- **Reste après l'étape 3c** : la liaison à une interface réseau, Windows compris (3d). La durée de partage (`torrents.seed_time_limit_s`) n'est pas encore suivie.

**Mise en œuvre de l'étape 3d (2026-11-09) : liaison à une interface réseau.** Décisions de l'utilisateur du même jour : copies corrigées de librqbit pour Windows, torrents en attente quand l'interface manque, liaison des seuls torrents.
- **Réglage** `torrent.interface` : le nom de l'interface (« wg0 », « tun0 » ; sous Windows, le nom affiché de la carte, celui du VPN), ou `null` pour aucune (section 6.5). Les téléchargements HTTP suivent toujours les routes du système.
- **Liaison** : la session librqbit reçoit l'interface (`bind_device_name`). DHT, connexions aux pairs, trackers UDP et HTTP, et écoute ne passent que par elle.
  - Sous Linux et Android : `SO_BINDTODEVICE`, par librqbit. Sous Android, ou sur un noyau Linux antérieur à 5.7, le système peut le refuser à une application : la session ne s'ouvre pas (`TORRENT_SESSION`). Pas encore essayé sur un appareil.
  - Sous Windows, que librqbit 9.1.0 refuse (`BindDeviceNotSupported`) : copies corrigées de `librqbit-dualstack-sockets` 0.7.0 et de `librqbit` 9.1.0 dans `third_party/` (`[patch.crates-io]`, détail dans `third_party/README.md`).
    - Chaque socket reçoit `IP_UNICAST_IF` (`IPV6_UNICAST_IF` en IPv6), puis se lie à l'adresse de l'interface : IPv4 d'abord, IPv6 sinon. Par le modèle d'hôte strict de Windows, elle n'envoie et ne reçoit que par l'interface.
    - Une connexion vers un pair d'une famille d'adresses que l'interface n'a pas est refusée, jamais tentée ailleurs.
    - Les requêtes HTTP des trackers partent de l'adresse de l'interface.
  - Les noms des trackers et des nœuds DHT de départ se résolvent par le DNS du système, que règle le VPN.
- **Surveillance** (`scheduler`) : toutes les 2 s (`INTERFACE_CHECK`), le moteur cherche l'interface par son nom (`torrent::system_interface`, crate `network-interface`). Elle est là si elle a au moins une adresse hors adresses locales au lien (169.254/16, fe80::/10, celles d'une carte VPN déconnectée sous Windows).
  - Absente : aucun torrent ne démarre, partage compris. Une tâche restée `active` par un arrêt brutal retourne en file.
  - Disparue, revenue ou changée (index ou adresses : VPN reconnecté) : les torrents en cours s'arrêtent et retournent en file ; un partage reste `seeding`. Ils repartent sur une nouvelle session, liée à l'interface du moment, quand elle est là et que les torrents de la session précédente l'ont tous quittée (génération de l'interface).
  - Changer le réglage fait de même aussitôt.
  - Entre deux vérifications, les sockets restent liées à l'interface disparue : rien ne passe par une autre.
  - Une exécution qui trouve l'interface absente à l'ouverture de la session attend, sans échouer, que le planificateur l'arrête.
- **Protocole** : `sync.snapshot` porte `torrentInterfaceUp`, et `engine.torrentInterface` en annonce les changements (section 6.5). Les interfaces s'en servent pour montrer pourquoi un torrent attend (étape 5).
- **Tests** : interfaces simulées, liées en vrai à l'interface de bouclage, où écoute le pair local. Ils couvrent :
  - un torrent qui attend son interface, puis part quand elle apparaît ;
  - une interface perdue en plein téléchargement, puis revenue avec un autre index : le torrent s'arrête, attend et finit sans défaut ;
  - une interface changée sans disparaître : le torrent repart ;
  - le réglage changé en cours de route, vers une interface absente puis vers aucune ;
  - la vraie interface de bouclage, trouvée par son nom : le pair local est joint ;
  - une session liée à une carte réseau : le pair local, qui n'est que sur l'interface de bouclage, n'est jamais joint ;
  - le protocole (réglage, valeurs refusées, instantané, notification).
- **Essai réel** (2026-11-09, Windows 11) : VPN de l'utilisateur (« Ma Protection » du Pack Vie Digitale, carte Wintun `FSVpnSDK-HydraTunnel`, une adresse IPv4 et une adresse locale au lien), `aurod` d'essai lié à elle, netinst Debian 13.7 (756 Mio) par lien magnet (DHT seul), ratio 0, envoi limité à 100 Kio/s, réception à 2 Mio/s. Relevé toutes les 5 s : jusqu'à 263 connexions TCP et les deux sockets UDP, toutes sur l'adresse du VPN, aucune ailleurs. À 4,4 %, l'utilisateur a coupé le VPN : le torrent est revenu en file en moins de 5 s, sans plus aucune connexion ; au retour du VPN, il est reparti seul sur une nouvelle session, liée à lui. Terminé en 7 min 20 s, empreinte publiée juste.
- **Reste de l'étape 3** : la durée de partage (`torrents.seed_time_limit_s`) n'est pas encore suivie ; la liaison sous Android n'a pas été essayée sur un appareil, et l'application Android ne la propose pas (décision de l'utilisateur du 2026-11-10, étape 5e : le VPN d'Android vaut pour toute l'application ; section 4.4).

- **Précisions du 2026-11-24** (audit, lot 5d) :
  - Les annonces aux trackers HTTP ne suivent jamais le proxy du système (copie corrigée de librqbit, `third_party/README.md`, V6).
  - Des fichiers encore tenus ouverts par librqbit à la fin d'un passage ne prennent pas leur nom final : échec passager, la tâche réessaie et revérifie (V7).
  - Un fichier de taille non nulle dont le `.part` a disparu avant la fin n'est plus remplacé par un fichier vide : la tâche réessaie et le télécharge de nouveau (V16).
  - Au partage, le stockage ne crée plus aucun fichier : un fichier final effacé ne fait plus naître de `.part` (V17).
  - Deux chemins du torrent sont le même chemin s'ils se confondent sous NTFS (chaque caractère mis en majuscule, puis en minuscule ; Windows et Android) : `ς` et `σ`, `ſ` et `s` (V20). Même règle pour les noms réservés (section 7.1).
  - Ratio propre à une tâche : écrit par `task.update` (`ratioLimit`, `null` pour revenir au réglage), annoncé par `task.updated`, lu au début de l'exécution suivante (V22, décision 5 de l'audit).
- **Précision du 2026-11-24** (audit C16, décision de l'utilisateur) : `torrent.fetch` (portée `add`) lit un `.torrent` à son adresse HTTP(S) par le client du moteur (proxy ; réseau public seulement pour une connexion à jeton, `ADDRESS_FORBIDDEN` sinon), 16 Mio au plus, premier octet `d` (sinon `INVALID_PARAMS`), sans en-têtes ni identifiants ; refusé sans requête (`SOURCE_UNREACHABLE`) quand l'application a dit le réseau inutilisable (`engine.setNetwork`). Il rend le contenu en base64, que le client ajoute par `task.add`. Android s'en sert ; le bureau et l'extension lisent toujours le leur (fichier local, ou le navigateur avec ses cookies).

### 7.17 Vidéo (phase 5, conception du 2026-11-09)

Module `media` du moteur : extraction par yt-dlp, téléchargement, fusion par ffmpeg (F-22 à F-25). Windows et Linux seulement en v1 : le moteur Android n'annonce pas la capacité `media`, et ses méthodes y rendent `CAPABILITY_MISSING`.

**Décisions de l'utilisateur (2026-11-09).**
- Architecture mixte. yt-dlp ne fait qu'extraire : adresses des flux, en-têtes, formats. Le moteur télécharge lui-même les flux directs, avec la règle 1, les limites, la reprise vérifiée et les segments. Il ne confie à yt-dlp que les flux fragmentés (HLS, DASH à fragments). ffmpeg fusionne ensuite les flux.
- yt-dlp et ffmpeg sont téléchargés au besoin, avec l'accord de l'utilisateur, depuis leurs publications officielles, empreinte publiée vérifiée. Rien de plus dans l'installateur.
- yt-dlp se met à jour automatiquement : au plus une fois par jour, empreinte et signature du projet vérifiées, remplacement seulement entre deux exécutions.
- Essais réels sur des vidéos sous licence libre (PeerTube, Wikimedia Commons, Internet Archive), jamais YouTube.

**Outils** (`media::tools`). Dossier `tools/` à côté de la base.
- **yt-dlp** : fichier de la plateforme publié par le projet (`github.com/yt-dlp/yt-dlp/releases`) :
  - Windows : `yt-dlp.exe`, ou `yt-dlp_arm64.exe` sur ARM ;
  - Linux : `yt-dlp_linux`, ou `yt-dlp_linux_aarch64`.
  - Le moteur télécharge aussi `SHA2-256SUMS` et sa signature `SHA2-256SUMS.sig`. Il vérifie la signature avec la clé publique du projet, intégrée au moteur (`public.key` du dépôt de yt-dlp, empreinte notée dans le code), puis l'empreinte du fichier. Le fichier est écrit sous un nom provisoire, vidé sur disque, puis renommé.
- **ffmpeg et ffprobe** :
  - Windows : version stable des builds BtbN (`ffmpeg-n8.1-latest-win64-gpl-8.1.zip`, `github.com/BtbN/FFmpeg-Builds`). Empreinte vérifiée dans `checksums.sha256` de la même publication ; les deux exécutables sont extraits de l'archive.
  - Linux : `ffmpeg` et `ffprobe` du système s'ils sont dans le `PATH`, sinon la même publication BtbN (`linux64` ou `linuxarm64`, `.tar.xz`).
  - BtbN ne signe pas ses builds : l'empreinte ne protège que contre un fichier abîmé, pas contre une publication compromise. Limite acceptée, à revoir si une source signée apparaît.
- **Installation** : jamais d'elle-même. `media.tools` rend l'état des outils : présents ou non, version, origine (téléchargés ou système). `media.installTools` les installe, sur l'accord que l'interface a demandé à l'utilisateur. Sans outils, `media.probe` et l'ajout d'une vidéo rendent `TOOLS_MISSING`.
- **Mise à jour de yt-dlp** (F-25) : réglage `media.autoUpdate` (vrai par défaut), désactivable comme toute vérification de mise à jour (section 8.2).
  - Au plus une fois par 24 heures, à l'occasion d'un `media.probe` ou d'un ajout, le moteur lit la dernière publication. Si elle diffère de la version installée, il la télécharge et la vérifie comme à l'installation.
  - Il la met en place quand aucun yt-dlp ne tourne, et l'annonce par `engine.warning` (`YTDLP_UPDATED`). Un échec garde l'ancienne version (`engine.warning`, `YTDLP_UPDATE_FAILED`).
  - ffmpeg ne se met à jour qu'à la demande (`media.installTools`).
- **Lancement des processus** :
  - arguments passés un à un, jamais par un interpréteur de commandes ;
  - l'adresse de la page placée après `--`, pour qu'elle ne puisse pas passer pour une option ;
  - adresses `http` et `https` seulement ;
  - sans fenêtre de console sous Windows ;
  - tués avec tout leur arbre quand leur exécution s'arrête ou dépasse son délai : yt-dlp publié est un « onefile » PyInstaller, qui lance lui-même l'interpréteur Python. Sous Windows, un Job Object (`KILL_ON_JOB_CLOSE`) les tue aussi si `aurod` meurt brutalement ; sous Linux, un groupe de processus, et `PR_SET_PDEATHSIG` (`SIGTERM`) : un `aurod` tué brutalement ne tue pas le groupe, mais le processus lancé reçoit alors `SIGTERM`, que le chargeur PyInstaller transmet à l'interpréteur (étape 4d ; sans lui, le banc de reprise des vidéos trouvait des fichiers de flux écrits après la fin de leur vidéo).
  - Les messages de yt-dlp ne citent pas l'adresse dans les journaux du moteur (section 8.2).

**Extraction** (`media.probe`, portée `add`).
- `yt-dlp -J --no-playlist -- <pageUrl>`, délai de 90 s : titre, durée, extracteur, vignette.
- `formats[]` avec, pour chaque format : `formatId`, `ext`, codecs vidéo et audio, `width`, `height`, `fps`, débit, taille (exacte ou estimée), `protocol`, `drm`.
- Langues des sous-titres.
- Une page de liste de lecture ne rend que sa vidéo (`--no-playlist`) ; les listes viendront plus tard, par l'analyse de liens (F-29).
- Échec : `EXTRACTOR_FAILED`, avec le dernier message de yt-dlp, sans l'adresse.
- Fichier ordinaire (2026-12-03) : yt-dlp rend toute adresse qui n'est pas une page web « comme un lien direct vers une vidéo » (un PDF ouvert dans le navigateur était proposé comme vidéo par la fenêtre de l'extension). Un format sans codec annoncé dont l'extension est celle d'un document, d'une archive, d'une image ou d'un programme (types de `rules::category`) n'est pas une vidéo : il est retiré des formats, et une page qui n'a que lui est refusée (`EXTRACTOR_FAILED`, « cette adresse est un fichier .pdf, pas une vidéo : à télécharger tel quel »), à l'extraction comme à l'ajout. Un format sans codec d'extension de vidéo, de son ou inconnue reste proposé.

**Ajout** (`task.add` avec `media`).
- `media` porte `pageUrl` et éventuellement :
  - `format` (sélecteur de yt-dlp ; par défaut `bv*+ba/b`, la meilleure vidéo et le meilleur audio) ;
  - `container` (`mp4`, `mkv`, `webm` ; par défaut, automatique) ;
  - `subtitles` (langues) ;
  - `title` (200 caractères au plus) : nom d'affichage dès l'ajout, et, depuis la 0.2.2 (`media_jobs.title`, migration 28, décision de l'utilisateur du 2026-12-08), nom du fichier à la place du titre de yt-dlp ; l'extension y met le titre de l'onglet pour un flux repéré, dont yt-dlp ne connaît que la liste (`manifest`, `…-master`).
- La tâche est de genre `media`, avec sa ligne `media_jobs` (migration 1). Sans `title`, elle prend le titre de la vidéo pour nom d'affichage et de fichier dès la résolution. `maxConnections` est gardé (depuis la 0.2.2) : il fixe les morceaux d'un flux fragmenté téléchargés à la fois.
- Un format protégé par DRM est refusé (section 8.3) : le moteur ne le télécharge pas, même si yt-dlp le proposait. Depuis la 0.2.2, un flux HLS chiffré l'est aussi (paragraphe suivant).

**Exécution** (`media::run`). États : `queued` → `active` (résolution et flux) → `post_processing` (fusion) → `completed`.
- **Résolution** : `yt-dlp -J -f <format> -- <pageUrl>` donne les flux retenus (`requested_formats`, ou le format seul). Chaque flux est enregistré comme fichier de la tâche (`task_files`), avec son genre (vidéo, audio, sous-titres), son protocole et son nom provisoire. Les adresses et en-têtes des flux ne sont gardés qu'en mémoire : ils expirent, et un `Cookie` fourni par yt-dlp est un secret (section 5.1). Chaque exécution refait la résolution.
- **Flux direct** (`http`, `https`, sans fragments) : téléchargé par le moteur, comme une tâche HTTP, dans `<nom>.f<id>.<ext>.part`.
  - Les règles habituelles s'appliquent : segments et règle 1 (base `segments` du flux), limites, reprise par `If-Range`, nom de fichier nettoyé.
  - Les en-têtes de yt-dlp s'appliquent (`User-Agent`, `Referer`…).
  - Une adresse expirée (`403`, `410`) fait refaire la résolution, au plus trois fois, puis le téléchargement reprend sur la nouvelle adresse.
- **Flux fragmenté** (`m3u8`, `m3u8_native`, `http_dash_segments`…) : confié à `yt-dlp -f <id> --newline --progress-template … -o <fichier du flux>`. Le moteur lit l'avancement sur la sortie de yt-dlp et le publie comme celui d'un flux.
  - Morceaux téléchargés à la fois (`--concurrent-fragments`, depuis la 0.2.2, décisions de l'utilisateur du 2026-12-08 après l'essai d'un site de cours) : les connexions fixées pour la tâche, 16 au plus et en automatique, comme IDM. Mesures sur ce site, chaque outil seul : un morceau à la fois 10 Mo/s, 4 morceaux 14 Mo/s, 8 morceaux 17,5 Mo/s ; à 16, yt-dlp se figeait le matin (trois fois sur trois, sans message) ; IDM, 16 connexions, 61 Mo/s. L'après-midi, sortie de yt-dlp écrite dans un fichier, sur une vidéo de 2,55 Go : 16 morceaux 20,3 puis 25,4 Mo/s, 8 morceaux 22,1 Mo/s, sans blocage ; par le moteur, 8 morceaux, 5,36 Go à 23 Mo/s. Faute de gain net, le plafond de 16 est le choix de l'utilisateur ; le HLS par le moteur viendra après la 0.2.2. La limite de débit (étape 4d, `--limit-rate`, que yt-dlp applique à chaque morceau) est partagée entre eux.
  - Garde contre un yt-dlp figé (même décision) : sans octet reçu de plus pendant 60 s, son arbre de processus est tué et il est relancé (`--continue` : il reprend ses morceaux) ; après 3 relances, la tâche réessaie plus tard (`retry_wait`, `NET_TIMEOUT`, section 7.8).
  - La sortie de yt-dlp se lit en octets, décodée sans échec : sous Windows, il écrit dans un tube avec la page de code du système (nom de fichier accentué). Une lecture en UTF-8 s'arrêtait à cette ligne, et yt-dlp, tube plein, se bloquait hors de la garde (essai réel du 2026-12-08).
  - Taille annoncée d'un flux fragmenté sans taille connue d'avance (HLS) : l'estimation de yt-dlp, plus la taille des autres flux de la vidéo ; sans elle, ni taille ni temps restant (même essai).
  - Pour approcher IDM, le moteur télécharge lui-même les morceaux HLS non chiffrés (étape après la 0.2.2, décision du même jour ; décisions de l'utilisateur du 2026-12-11, paragraphe suivant).
  - Pause : yt-dlp est arrêté ; à la reprise, il est relancé et reprend ses fichiers partiels.
  - À la fin, le moteur vide le fichier sur disque avant d'enregistrer le flux comme terminé.
  - Ici la règle 1 ne vaut qu'à la fin du flux. Une coupure de la machine pendant ce flux peut laisser des fragments perdus que yt-dlp ne revérifie pas. Limite acceptée avec l'architecture mixte ; ffprobe contrôle le fichier fusionné.
- **HLS par le moteur** (décisions de l'utilisateur du 2026-12-11) :
  - Périmètre : une liste HLS de morceaux d'une vidéo à la demande (`#EXT-X-ENDLIST`), non chiffrée, morceaux MPEG-TS ou fMP4 (en-tête `#EXT-X-MAP`), plages d'octets comprises (`#EXT-X-BYTERANGE`). DASH reste confié à yt-dlp.
  - Lecture (`media::hls::parse_media`, RFC 8216) : adresses des morceaux résolues sur celle de la liste, HTTP(S) seulement ; 50 000 morceaux au plus.
  - Repli sur yt-dlp, comme avant, pour toute autre forme : liste principale, liste sans fin (direct, mise à jour partielle), morceau manquant (`#EXT-X-GAP`), images clés seules, en-tête qui change en cours de liste, plage ou adresse illisible, nombre de morceaux hors limites. Une liste chiffrée reste refusée partout.
  - Écriture : un seul `.part` par flux, écrit dans l'ordre. Les morceaux se téléchargent à plusieurs à la fois, en mémoire (les connexions de la tâche, 16 au plus et en automatique, comme avec yt-dlp), puis s'écrivent bout à bout à la suite de l'en-tête. La base note le dernier morceau écrit et la longueur du `.part` après son vidage sur disque (règle 1). À la reprise, le `.part` est ramené à cette longueur et le téléchargement repart au morceau suivant.
  - Réglage caché `media.engineHls`, vrai par défaut, changé seulement par `auro config` : faux, yt-dlp télécharge tous les flux fragmentés, comme avant.
  - Exécution (`media::run::pieces`) : la liste est relue à chaque exécution, avec les en-têtes de yt-dlp complétés de ceux de la page. Les morceaux sont des tâches `tokio` à part : elles continuent de lire pendant que la boucle du flux, seul écrivain, écrit et vide le `.part`. Chaque lecture attend les seaux de débit, puis les paie (section 7.6). Vidage et note en base au rythme des points de contrôle des tâches HTTP, et à tout arrêt.
  - Empreinte de la liste (`pieces_key`, migration 29) : nombre de morceaux, en-tête, nom (dernier élément du chemin, sans la requête) et plage de chaque morceau. Une nouvelle résolution rend d'autres adresses mais la même empreinte ; une empreinte différente, ou un `.part` plus court que noté, fait tout recommencer.
  - Morceau de tête figé (décision de l'utilisateur du 2026-12-11, après l'essai réel du même jour : sur un site de cours, 16 morceaux sur 3 204 restaient 2,5 à 19 s sans réponse, et l'écriture dans l'ordre attendait avec 15 morceaux prêts derrière : 118 s perdues sur 170) : le morceau de tête sans réponse après dix fois le délai de réponse habituel (médiane des 32 derniers morceaux), entre 1 et 5 s, est redemandé sur une autre connexion, deux fois au plus ; la première réponse complète gagne, les autres requêtes sont abandonnées. Ces requêtes s'ajoutent aux connexions de la tâche ; la mémoire reste celle des morceaux en cours.
  - Morceau refusé (`403`, `404`, `410`) : la résolution se refait, comme pour un flux direct (trois fois au plus). Erreur passagère : le morceau est redemandé, quatre essais en tout, puis la vidéo réessaie plus tard. Morceau de plus de 32 Mio, ou plages ignorées par le serveur : le flux repart vers yt-dlp, son `.part` et son avancement oubliés (yt-dlp prendrait ce `.part` pour le sien) ; de même quand le réglage est à faux.
  - Avancement : octets écrits et reçus ; taille exacte si toutes les plages sont connues, sinon la moyenne des morceaux écrits, sinon l'estimation de yt-dlp.
  - Un flux seul fait de morceaux MPEG-TS (octet de synchronisation `0x47` en tête de ses deux premiers paquets) ne garde pas tel quel un autre conteneur : ffmpeg le recopie sans réencodage, comme yt-dlp le faisait.
- **Fusion** (`post_processing`, F-23) : `ffmpeg -i <flux>… -map … -c copy` vers un fichier provisoire, sans réencodage.
  - Conteneur : celui demandé, sinon `mp4` si tous les flux sont `mp4` ou `m4a`, `webm` si tous sont `webm`, `mkv` sinon.
  - `ffprobe` vérifie que le fichier produit se lit et qu'il a la durée annoncée, à 2 s près. Le fichier est vidé sur disque, renommé à son nom final (`nom (1).ext` si le nom est pris), puis les fichiers des flux sont effacés.
  - Un flux unique est seulement contrôlé par `ffprobe` et renommé, sans ffmpeg, sauf des morceaux MPEG-TS sous un autre conteneur (HLS par le moteur, 2026-12-11), que ffmpeg recopie.
  - Une coupure pendant la fusion la recommence : le fichier provisoire est effacé au démarrage.
- **Sous-titres** (F-24, priorité C) : téléchargés par le moteur, gardés à côté de la vidéo (`<nom>.<langue>.<ext>`). Sous-étape à part, après le reste (étape 4e, détail plus bas).
- **Erreurs** :
  - `EXTRACTOR_FAILED` : la résolution échoue ;
  - `TOOLS_MISSING` (nouveau, non réessayé) : yt-dlp ou ffmpeg absent ;
  - `MERGE_FAILED` (nouveau, non réessayé) : ffmpeg échoue, ou ffprobe refuse le fichier produit ;
  - les erreurs réseau et disque des flux sont celles d'une tâche HTTP.

**Détection des vidéos** (décisions de l'utilisateur du 2026-12-08, version 0.2.2). L'extension repère les flux vidéo dans les requêtes de l'onglet, à la manière d'IDM, et les confie au moteur avec les en-têtes de la page : une vidéo derrière une connexion (site de cours) se télécharge alors comme le navigateur la lit.
- **En-têtes de la page** (`media::auth`) : `task.add` avec `media` et `media.probe` acceptent `headers`, `Referer`, `User-Agent` et `Cookie` seulement (un autre en-tête est refusé, `INVALID_PARAMS`). À l'ajout, ils sont gardés comme ceux d'une tâche (`task_headers`), le `Cookie` au coffre (section 5.1), et quittent le coffre à la fin de la vidéo comme ses flux internes (audit V9) ; `media.probe` ne les garde qu'en mémoire.
- **Vers yt-dlp** : `--add-headers Referer:…` et `--add-headers User-Agent:…` ; les cookies jamais dans la ligne de commande (sous Linux, tout utilisateur de la machine la lit) : écrits juste avant chaque lancement de yt-dlp (description, résolution, flux fragmenté) dans un fichier au format Netscape de `tools/cookies/`, lisible par l'utilisateur seul (`0600`, dossier `0700` ; sous Windows, le dossier des données l'est déjà), passé par `--cookies`, effacé dès que yt-dlp a fini ; ceux qu'un arrêt brutal laisse le sont à l'ouverture des outils. Chaque cookie ne vaut que pour l'hôte de l'adresse de la vidéo, sans expiration, comme le navigateur l'aurait envoyé à cette adresse ; un hôte de diffusion différent (CDN) ne le reçoit pas.
- **Requêtes du moteur** (flux direct, liste HLS lue pour son chiffrement) : en-têtes de yt-dlp, complétés du `Referer` et du `User-Agent` de la page s'ils y manquent, et du `Cookie` vers l'hôte de la vidéo seulement, jamais de HTTPS vers HTTP (yt-dlp ne met plus les cookies dans ses `http_headers`).
- **Flux chiffrés refusés partout** (décision du même jour, toutes les vidéos, celles d'une page comprises ; section 1 et 8.3) : yt-dlp ne marque que les DRM (`has_drm`). Le moteur lit lui-même la liste de chaque flux HLS (`media::hls`, 4 Mio au plus, variantes d'une liste principale comprises, 8 au plus), avec les en-têtes ci-dessus : une clé `#EXT-X-KEY` ou `#EXT-X-SESSION-KEY` d'une autre méthode que `NONE` (AES-128 compris ; méthode absente : chiffrée par prudence), ou `#EXT-X-FAXS-CM`, refuse la vidéo avant tout téléchargement (`EXTRACTOR_FAILED`, « vidéo protégée (flux chiffré) : refusée ») ; une liste que le serveur ne rend pas la met en échec (`HTTP_STATUS`), une coupure la fait réessayer. Contrôlé après chaque résolution, et à la description : `media.probe` marque `drm` un format HLS chiffré (12 listes lues au plus ; une liste illisible y est laissée, l'exécution la relira).
- **Extension** (`sniff.js`, `background.js`, permission `webRequest` sans blocage, section 4.5) : les réponses des onglets (requêtes `media`, `xmlhttprequest` et `other`, `GET`, statut `200` ou `206`, HTTP(S)) sont lues, jamais modifiées ni retenues.
  - Repérés : une liste HLS (`.m3u8`, `application/vnd.apple.mpegurl`, `application/x-mpegURL`) ou DASH (`.mpd`, `application/dash+xml`), quel que soit le type de requête ; un fichier `video/*` ou `audio/*` lu par un lecteur (requête `media`) d'au moins 1 Mio (`Content-Length`, total de `Content-Range`), ou de taille inconnue. Écartés : les morceaux (`.ts`, `.m4s`, `.m4f`, `.cmfv`, `.cmfa`, `.aac`, types des morceaux), les morceaux chargés par script, les adresses `blob:`.
  - Une adresse n'est notée qu'une fois, 20 au plus par onglet ; seule la première liste d'un cadre est montrée (les suivantes sont ses variantes) ; le `Referer` envoyé avec la requête est noté avec elle (Chrome et Edge ne le montrent qu'avec `extraHeaders`).
  - Gardés dans `chrome.storage.session` (mémoire du navigateur, jamais sur disque ; sinon la mémoire de l'arrière-plan), effacés quand l'onglet change de page (l'ancre seule ne compte pas) ou se ferme. Leur nombre s'affiche sur l'icône de l'onglet ; rien n'est injecté dans les pages.
  - Les requêtes d'un site ne se voient qu'avec l'accès aux sites : Firefox peut le laisser à accorder depuis les options, comme pour les cookies, et Chrome ou Edge le restreindre (« Au moment du clic », vu à l'essai du 2026-12-08) ; d'ici là, rien n'est repéré.
  - Option « Repérer les vidéos lues dans les onglets » (`sniffVideos`), active par défaut ; une fenêtre privée seulement avec « Aussi en navigation privée » (`captureIncognito`), comme un téléchargement.
  - Fenêtre de l'icône : les flux repérés de l'onglet d'abord, chacun avec « Choisir » ; un flux choisi est décrit par le moteur (`probe`), puis ses qualités sont proposées, la meilleure cochée ; « Analyser la page » garde le chemin d'avant (la page entière confiée à yt-dlp). Sans flux repéré, la page est décrite comme avant.
  - En-têtes envoyés (par l'arrière-plan, relus à chaque envoi, jamais gardés), avec l'option « Transmettre les cookies et la page d'origine » (`sendCookies`) : pour un flux, le `Referer` noté (sinon celui que le navigateur enverrait depuis la page), le `User-Agent` du navigateur et les cookies de l'adresse du flux ; pour une page (fenêtre de l'icône, menu contextuel), le `User-Agent` et ses cookies, sans `Referer`. Sans l'option, aucun.

**Protocole** : `media.probe`, `media.tools`, `media.installTools` (portée `admin`), `task.add` avec `media`, réglage `media.autoUpdate`, `engine.warning` (`YTDLP_UPDATED`, `YTDLP_UPDATE_FAILED`, `SUBTITLES_MISSING`). Capacité `media` annoncée sous Windows et Linux. Détail en section 6.5, à chaque sous-étape.

**Tests** :
- Faux yt-dlp et faux ffmpeg : petits programmes de test qui rendent une extraction donnée et écrivent des fichiers, sur un serveur HTTP local.
- Faux serveur de publications (outils, empreintes, signature faite par une clé de test).
- Tests ignorés par défaut avec les vrais outils (`AURO_YTDLP`, `AURO_FFMPEG`), sur une page locale avec une vidéo directe et une liste HLS.
- Banc de reprise des vidéos sous arrêt brutal, comme ceux des tâches HTTP et des torrents.
- Essais réels sous Windows et Linux.

**Sous-étapes** :
- 4a. Outils : installation, vérification (signature, empreintes), mise à jour, `media.tools`, `media.installTools`.
- 4b. Extraction : `media.probe`, mise à jour de yt-dlp à cette occasion, `engine.warning`.
- 4c. Ajout et flux : `task.add` avec `media`, `media_jobs`, résolution ; flux directs par le moteur, fragmentés par yt-dlp, pause et reprise, adresse expirée. (L'ajout est passé de 4b à 4c le 2026-11-09 : une tâche vidéo ajoutée sans exécution serait lancée par le planificateur sans rien savoir en faire.)
- 4d. Banc de reprise des vidéos (arrêts pendant les flux et la fusion) ; limite de débit des flux fragmentés. (La fusion et son contrôle sont faits dès 4c, le 2026-11-09 : sans eux, une vidéo ne finissait pas.)
- 4e. Essais réels ; sous-titres (F-24).

**Mise en œuvre de l'étape 4a (2026-11-09) : outils.**
- **Signature** (`media::openpgp`) : lecture d'un paquet de signature OpenPGP v4 et d'une clé RSA v4. Seuls les cas de yt-dlp sont acceptés (signature binaire détachée, RSA, SHA-256 ou SHA-512) ; tout autre format est refusé.
  - La vérification RSA (PKCS #1 v1.5) est celle d'aws-lc, déjà dans le moteur par rustls et librqbit.
  - L'émetteur doit être la clé attendue, par son empreinte ou son identifiant.
  - La clé de yt-dlp est `crates/engine/src/media/yt-dlp-public.key`, copie exacte de `public.key` de son dépôt. Son empreinte, AC0C BBE6 848D 6A87 3464 AF4E 57CF 6593 3B5A 7581 (RSA 4096, relevée par `gpg` le 2026-11-09), est contrôlée au chargement.
- **Outils** (`media::tools`) :
  - L'installation suit la section ci-dessus. Les fichiers téléchargés sont écrits sous un nom provisoire, contrôlés pendant l'écriture, vidés sur disque, puis renommés. Le moteur ne tire de l'archive de ffmpeg que `bin/ffmpeg` et `bin/ffprobe`, et l'efface ensuite.
  - L'état est gardé dans `tools/tools.json` (version et empreinte de chaque outil : le programme pour yt-dlp, l'archive et, depuis le 2026-11-24, ffmpeg et ffprobe qui en sont tirés ; dernière recherche de mise à jour), écrit de la même façon. Au démarrage, un outil enregistré dont le fichier manque est oublié. Depuis le 2026-11-24 (audit V24, décision de l'utilisateur), les empreintes des outils téléchargés sont revérifiées une fois par processus, avant le premier usage (exécution d'une vidéo, `media.probe`) : un outil abîmé ou remplacé est oublié de même, et l'erreur des outils le dit (à réinstaller) ; un `tools.json` plus ancien, sans les empreintes de ffmpeg et de ffprobe, les reçoit à cette première vérification. Les outils du système ne sont pas vérifiés.
  - La mise à jour de yt-dlp (`update_ytdlp_if_due`) remplace le fichier sous un verrou en écriture : elle attend qu'aucune exécution de yt-dlp ne tienne le verrou en lecture.
  - Sous Linux, le ffmpeg du système est préféré s'il est dans le `PATH`, avec son ffprobe à côté.
- **Moteur et protocole** : `Engine::media_tools`, `Engine::install_media_tools` (en arrière-plan, une installation à la fois), `media.tools`, `media.installTools`, notification `media.tools`, réglage `media.autoUpdate` (section 6.5). Hors de Windows et Linux, pas d'outils : `CAPABILITY_MISSING`.
- **Dépendances** :
  - `aws-lc-rs` en dépendance directe (déjà présente) ;
  - `zip` (MIT, sous Windows) ;
  - `tar` (MIT ou Apache-2.0) et `xz2` (MIT ou Apache-2.0, avec liblzma ; sous Linux).
  - `cargo deny check licenses` passe.
- **Tests** :
  - **Vraie signature** : `SHA2-256SUMS` de la publication 2026.10.26 de yt-dlp et sa signature, gardés tels quels dans `testdata/`. `.gitattributes` empêche Git d'en convertir les fins de ligne, ce qui casserait la signature. Le test vérifie aussi qu'un octet changé, une fin de ligne Windows ou une autre clé font refuser le fichier.
  - **Faux serveur de publications** (`testing::tools`, clé de test, archives fabriquées par le test). Il couvre :
    - l'installation complète ;
    - une liste d'empreintes signée par une autre clé ;
    - un outil ou une archive différents de leur empreinte publiée ;
    - une archive sans ffprobe ;
    - la mise à jour au plus une fois par jour, retenue à travers un redémarrage ;
    - une mise à jour à la signature fausse, qui garde l'ancienne version ;
    - une mise à jour qui attend la fin d'un yt-dlp en cours ;
    - une seule installation à la fois.
  - **Protocole** : portée `admin`, aucune requête avant la demande, notification de fin, réglage.
- **Essai réel** (2026-11-09, test ignoré `real_tools_install_from_the_official_releases`), depuis les publications officielles :
  - Windows 11 : yt-dlp 2026.10.26 (23,6 Mo), ffmpeg et ffprobe 8.1 de BtbN (165 Mo chacun), en 50 s ;
  - Linux (WSL, sans ffmpeg dans le système) : yt-dlp 41,2 Mo, ffmpeg et ffprobe 173 Mo chacun, en 55 s.
- **Reste pour 4b** : déclencher la mise à jour de yt-dlp à l'occasion d'un `media.probe`, et l'annoncer (`engine.warning`) ; fait en 4b.

**Mise en œuvre de l'étape 4b (2026-11-09) : extraction.**
- **`media::extract`** : `yt-dlp --ignore-config --no-cache-dir --no-color -J --no-playlist --no-warnings -- <adresse>`, délai de 90 s.
  - La réponse est réduite à ce que montre `media.probe`. Une liste de lecture est refusée, une page sans format aussi.
  - Un format marqué `has_drm` (vrai, ou « maybe ») est signalé `drm`. Les sous-titres automatiques ne sont pas proposés.
  - Message d'erreur : le dernier `ERROR:` de yt-dlp, sinon sa dernière ligne. Les adresses y sont remplacées par `<adresse>`, et il est raccourci à 300 caractères.
- **`media::process`** : arbre de processus tué, comme décrit plus haut. Le test d'un faux yt-dlp qui dépasse son délai le montre : sous Windows, son processus enfant gardait la sortie ouverte 20 s ; tué avec l'arbre, l'essai finit en 0,6 s.
- **Moteur et protocole** : `Engine::probe_media` vérifie l'adresse, lance la mise à jour de yt-dlp en arrière-plan si `media.autoUpdate` le permet, puis extrait en gardant yt-dlp pendant l'extraction (une mise à jour attend). La mise à jour s'annonce par `engine.warning` (`YTDLP_UPDATED`, ou `YTDLP_UPDATE_FAILED` si l'ancienne version reste), puis par `media.tools`.
- **Essais** : `Sources::local_ytdlp` remplace yt-dlp par un faux (`testing::tools::fake_ytdlp` : script `.cmd` sous Windows, `sh` sous Linux, qui note ses arguments). Les tests couvrent :
  - la lecture d'une réponse représentative (flux séparés, HLS, DRM, sous-titres), d'une vidéo à format unique et d'une liste de lecture ;
  - des erreurs sans adresse ;
  - l'adresse placée après `--` ;
  - un yt-dlp lent arrêté à son délai ;
  - une sortie illisible et un programme absent ;
  - par le protocole : portée `add`, `TOOLS_MISSING`, `EXTRACTOR_FAILED` sans l'adresse, adresses refusées ;
  - la mise à jour à l'occasion d'un `media.probe`, empêchée par `media.autoUpdate` à faux, puis annoncée.
- **Essai réel** (2026-11-09, test ignoré `real_probe_of_free_videos`, yt-dlp 2026.10.26 officiel), sur Windows 11 :

  | Page | Titre | Formats | Hauteur max | Sous-titres |
  |---|---|---|---|---|
  | PeerTube de la Blender Foundation (CC BY-SA, 75 s) | Inverse Kinematics Bone Constraint | 1, direct | 400 | aucun |
  | Wikimedia Commons | Big Buck Bunny 4K | 5, directs | 2250 | 31 langues |
  | Internet Archive | Big Buck Bunny | 3, directs | 720 | aucun |

  Chaque extraction prend 4 à 5 s, et aucun format n'est protégé par DRM. Aucune de ces pages n'a de flux HLS : il en faudra une pour l'étape 4c.

**Mise en œuvre de l'étape 4c (2026-11-09) : ajout, flux et fusion.** Elle s'écarte sur un point de la conception ci-dessus : les flux ne sont pas des fichiers de la tâche (`task_files`).
- **Modèle** (migration 6, section 5.4) : les flux sont dans `media_streams`. Chaque flux direct se télécharge comme une **tâche HTTP interne**, rattachée à la vidéo par `tasks.parent_id`.
  - Elle passe par `transfer::run`, inchangé : règle 1, segments, limites (seaux de la vidéo), reprise par `If-Range`, banc de reprise.
  - Le planificateur ne la lance jamais (`runnable_tasks`). Les listes, les comptes de file, les nouvelles tentatives et l'historique l'ignorent ; elle disparaît avec sa vidéo (`ON DELETE CASCADE`).
  - Ses en-têtes viennent de yt-dlp (`http_headers`). Ceux que le moteur fixe lui-même sont écartés, et les secrets (`Cookie`…) vont au coffre (section 5.1).
- **Exécution** (`media::run`) :
  - La résolution se refait à chaque exécution, puisque les adresses expirent. La première retient le titre (nom affiché), le conteneur et le nom final, pris sur le disque (`.part`) comme pour une tâche HTTP. Les suivantes demandent les mêmes formats (`id1+id2`) ; si la page ne les propose plus, échec `EXTRACTOR_FAILED`.
  - Les flux se téléchargent un par un.
  - Un flux direct reçoit à chaque exécution son adresse fraîche (`replace_url`), ses validateurs restant pour `If-Range`. Un `HTTP_STATUS` (adresse expirée) fait refaire la résolution, au plus trois fois par exécution. Un `FILE_CHANGED` fait repartir le flux de zéro, une fois. Les autres issues (pause, place, nouvelle tentative, échec) deviennent celles de la vidéo.
  - Un flux fragmenté passe par `yt-dlp -f <id> --continue -o <fichier>` : modèle d'avancement `--progress-template`, `%` doublés dans le chemin, `--ffmpeg-location`, arbre tué à l'arrêt. À la fin, le fichier est vidé sur disque avant d'être enregistré.
  - L'avancement de la vidéo est la somme de ses flux ; les flux finis sont enregistrés comme indication (`done_bytes`).
- **Fusion** (`post_processing`, nouvelle transition `active` → `post_processing`, section 5.5) :
  - `ffmpeg -c copy -f <format>` vers le `.part` du nom final, puis `ffprobe` (durée annoncée, à 2 s près). Le fichier est vidé sur disque, renommé, et les flux sont effacés.
  - Un flux seul déjà dans le bon conteneur est seulement contrôlé et renommé.
  - Un arrêt pendant la fusion la recommence au démarrage : `post_processing` fait partie des tâches reprises.
  - Un arrêt après le renommage du fichier final et avant l'enregistrement de la fin (flux en cours d'effacement, ou tous effacés) : au démarrage, un flux manquant à côté du fichier final veut dire que la fusion est faite ; les flux restants sont effacés et la fin est enregistrée (`already_merged`, porte de la phase 5, 2026-11-10). Jusque-là, la fusion était relancée sur des flux effacés, et la vidéo, pourtant complète, finissait en échec `MERGE_FAILED` (trouvé par le banc des vidéos sous Windows, 3 passages sur 8).
  - Un outil (ffmpeg, ffprobe) qui échoue sans message est nommé, avec son code de sortie (le message de repli nommait yt-dlp).
  - Sous Windows, vider un fichier ouvert en lecture seule est refusé : il est ouvert en écriture, sans troncature.
- **Annulation et retrait** : les fichiers des flux, leurs `.part`, ceux des tâches internes et le `.part` du nom final sont effacés.
- **Protocole** : `task.add` avec `media`, et la capacité `media` (section 6.5).
- **Tests** :
  - Faux outils (`fake_ytdlp_answers`, `fake_ffmpeg` : ffmpeg met ses entrées bout à bout, ffprobe rend une durée), sur un site local :
    - deux flux directs donnent une vidéo identique octet par octet, sans flux ni `.part` restant ; les en-têtes de yt-dlp sont envoyés, sauf ceux du moteur ; une seule tâche visible, une seule ligne d'historique ;
    - pause et reprise en plein flux, sans perte ;
    - adresse expirée (`403`), résolue de nouveau ;
    - outils absents ; format protégé par DRM refusé avant toute requête ;
    - annulation qui efface tout.
  - Protocole : vérifications de `task.add` avec `media`, `kind: media`, capacité.
- **Essai avec les vrais outils, sans Internet** (test ignoré `real_local_videos_are_downloaded_and_merged`, outils de `AURO_TOOLS_DIR`). ffmpeg fabrique une vidéo de 6 s (mire et son), servie en local de trois façons, chacune téléchargée et contrôlée (image et son présents) :
  - un fichier mp4 seul : tâche interne, gardé tel quel ;
  - une liste HLS à image et son séparés : deux flux par yt-dlp, puis fusion ;
  - un manifeste DASH à fichiers directs (`BaseURL`) : deux tâches internes, puis fusion.
  
  Passé sous Windows 11 et Linux (WSL), avec yt-dlp 2026.10.26 et ffmpeg 8.1. Bancs de reprise longs passés sous Linux le même jour (crash_daemon, 150 cycles, 67 fichiers ; crash_resume, 300 cycles, 71 fichiers), les tâches internes et les requêtes du planificateur ayant changé. Le DASH « fichier unique » que fabrique ffmpeg (`-single_file`) fait échouer l'extracteur de yt-dlp (`KeyError: sourceURL`) : l'essai écrit son manifeste à la main.
- **Reste pour 4d** : banc de reprise des vidéos (arrêts brutaux pendant les flux et la fusion) ; limite de débit des flux fragmentés (yt-dlp ne suit pas encore les seaux du moteur).

**Mise en œuvre de l'étape 4d (2026-11-09) : banc de reprise et limite des flux fragmentés.**
- **Banc** (`crates/daemon/tests/crash_media.rs`, section 9.1) : `aurod` tué pendant les flux et la fusion. Les outils lui sont imposés par `--media-ytdlp`, `--media-ffmpeg` et `--media-ffprobe` (essais seulement).
- **Défauts trouvés et corrigés grâce au banc** :
  - **Vidéo bloquée en `post_processing`** : une vidéo arrêtée pendant sa fusion ne repartait jamais. Le planificateur prenait `post_processing` pour un état neuf, tentait `post_processing` → `active`, transition interdite, et la mettait de côté. Il la reprend maintenant telle quelle.
  - **Fusion non annoncée** : le passage à `post_processing` n'était pas annoncé. Il l'est désormais, comme `verifying` : nouveau champ `Progress::merging`, et note `RunNote::PostProcessing`.
  - **Fichiers de flux restants sous Linux** : un `aurod` tué laissait tourner ses outils, qui pouvaient écrire un fichier de flux après la fin de leur vidéo (2 fichiers restants en 150 cycles). Corrigé par `PR_SET_PDEATHSIG`, comme décrit plus haut.
- **Limite de débit des flux fragmentés** : yt-dlp reçoit `--limit-rate`, la plus petite des limites de la tâche, de sa file et globale, lue au lancement. Ce n'est pas un seau partagé avec les autres téléchargements, qui peuvent donc ensemble dépasser la limite globale ; un changement de limite vaut au flux suivant.
- **Tests** : flux fragmenté par yt-dlp (`-o`, `--limit-rate` à la plus petite limite) suivi de la fusion ; passage annoncé en `post_processing`.
- **Tests de HLS par le moteur** (2026-12-11) : lecture des listes et fuzzing (`media::hls`) ; morceaux MPEG-TS téléchargés une fois chacun, trois à la fois, avec les en-têtes de yt-dlp, puis fusionnés ; fMP4 en plages d'un seul fichier écrit tel quel ; pause et reprise après les morceaux notés, sans les redemander ; morceau de tête figé par le serveur, redemandé sur une autre connexion (délai de lecture plus long que le gel : sans la requête doublée, le test échoue) ; morceaux expirés et nouvelle résolution ; liste sans fin confiée à yt-dlp ; empreinte de la liste ; `.part` plus court que noté ; reconnaissance du MPEG-TS. Les tests du faux yt-dlp mettent `media.engineHls` à faux.
- **Reste pour 4e** : essais réels sur PeerTube, Wikimedia Commons et Internet Archive ; sous-titres (F-24).

**Mise en œuvre de l'étape 4e (2026-11-09) : sous-titres et essais réels.**
- **Sous-titres** (F-24 ; décisions de l'utilisateur du 2026-11-09 : à côté de la vidéo, au format du site ; une langue qui manque ne bloque pas la vidéo, elle est signalée) :
  - **Choix du format** (`media::extract`) : pour chaque langue demandée, parmi les sous-titres de la page (jamais les automatiques), le premier de `srt`, `vtt`, `ass`, `ssa`, `ttml`, `dfxp` qui se télécharge d'un seul tenant (`http`, `https`, sans fragments) ou que yt-dlp donne en ligne (`data`, 8 Mio au plus). Pas de conversion. Les formats propres à un site (`json3`, `srv3`…) et les sous-titres seulement en HLS ou DASH sont écartés : le moteur ne les télécharge pas par yt-dlp. Un code de langue hors lettres, chiffres, `-` et `_` est écarté (il entre dans un nom de fichier). `media.probe` ne propose que les langues ainsi téléchargeables.
  - **Modèle** (migration 7, section 5.4) : un sous-titre est une ligne de `media_streams` après les flux, avec sa langue, créée à la première résolution si la page le propose. Les en-têtes sont ceux du sous-titre, sinon ceux de la page.
  - **Téléchargement** : une fois les flux complets, avant la fusion. Un sous-titre à télécharger devient une tâche HTTP interne, comme un flux direct, sous `<nom>.<langue>.<ext>` (le nom final de la vidéo sans son extension) ; un sous-titre donné en ligne est écrit sous un nom libre, vidé sur disque puis renommé. Ils ne comptent ni dans la taille ni dans l'avancement de la vidéo.
  - **Sous-titre manquant** : absent de la page, ou refusé par le site (`HTTP_STATUS` après une nouvelle résolution, au plus trois en tout comme pour les flux ; `AUTH_REQUIRED`, `AUTH_FAILED`, `FILE_CHANGED`) : la vidéo se termine sans lui. À la fin, le planificateur annonce `engine.warning` `SUBTITLES_MISSING`, avec `taskId` et les langues manquantes. Une coupure passagère, un disque plein ou un arrêt traitent la vidéo comme pour un flux.
  - **Fusion** : les sous-titres n'y entrent pas.
  - **Effacement** : les sous-titres d'une vidéo terminée sont des fichiers finaux : un retéléchargement sans effacer les garde, un retrait ou un retéléchargement avec les fichiers les efface. Ceux d'une vidéo inachevée partent avec ses flux.
  - **Limite** : « Déplacer/Renommer » (section 7.12) ne déplace que la vidéo, pas ses sous-titres.
- **Défauts trouvés par les essais réels et corrigés** :
  - **Sous-titres invisibles** sur PeerTube : l'extracteur de yt-dlp ne les cherche que s'ils sont demandés. Le moteur lit donc les pages avec `--write-subs` (`-J` reste une simulation, rien n'est écrit).
  - **`If-Range` refusé** par `upload.wikimedia.org` (ETag sans guillemets) : toute vidéo de Commons, et tout fichier de ce serveur, échouait en `FILE_CHANGED`. Corrigé dans `net` (section 7.4), pour toutes les tâches HTTP.
  - **Plages annoncées puis ignorées** par l'API de Commons (sous-titres) : `Accept-Ranges: bytes` au `HEAD`, sans validateur, puis `200` à toute plage ; la vidéo échouait en `RANGE_UNSUPPORTED`. Un `HEAD` sans validateur ne suffit plus à prouver les plages (section 7.1, décision de l'utilisateur), pour toutes les tâches HTTP.
- **Défaut de 4c corrigé** : les tâches internes d'une vidéo cherchaient une empreinte dans un fichier voisin (`downloads.neighborChecksum`, section 7.9), soit des requêtes inutiles vers les serveurs des vidéos. Elles ne la cherchent plus.
- **Essais réels** (test ignoré `real_free_videos_are_downloaded_to_the_end`, vrais yt-dlp et ffmpeg) : flux direct seul (PeerTube de Blender ; Internet Archive, format `1`), flux direct et sous-titres WebVTT avec une langue absente (Wikimedia Commons, format `0`), HLS et son seul direct fusionnés en mp4 avec un sous-titre (Framatube, PeerTube de Framasoft : « Bruce Schneier introduces FSF EncryptFest », CC BY, formats `3+Audio_only-0`) ; le HLS par yt-dlp jusqu'au 2026-12-10, par le moteur depuis le 2026-12-11 (morceaux en plages d'un fichier fMP4 ; l'essai vérifie en base que le flux a été téléchargé par le moteur : 31 morceaux sous Linux le 2026-12-11).
- **Tests** : choix du format des sous-titres ; vidéo avec sous-titre téléchargé, sous-titre en ligne, refusé, seulement en HLS et absent, avertissement, retéléchargement et retrait ; `taskId` de `engine.warning` ; `If-Range` avec une `ETag` sans guillemets (serveur strict) ; plages annoncées sans validateur puis ignorées.
- **Résultats** (2026-11-09) : essai réel passé sous Windows et sous Linux (WSL), les quatre vidéos complètes, durées vérifiées par ffprobe, sous-titres `en` et `fr` de Commons et `en` de Framatube à côté, `xx` signalé, dossier sans flux ni `.part`. Bancs sans défaut : vidéos, 150 cycles (Windows 124 vidéos, Linux 132) ; `aurod`, 150 cycles (Linux, 56 tâches) ; reprise, 300 cycles (Linux, 73 fichiers).

- **Précisions du 2026-11-24** (audit, lot 5d) :
  - yt-dlp est tenu pendant toute l'exécution d'une vidéo : une mise à jour attend qu'elle finisse (V8) ; elle n'installe qu'une version plus récente que l'installée, jamais une plus ancienne, même signée (V10, décision 11).
  - Les cookies que yt-dlp donne aux flux internes quittent le coffre à la fin de la vidéo, et avec son retrait (V9).
  - Proxy « aucun » : en plus de `--proxy ""`, les variables de proxy héritées sont retirées de l'environnement de yt-dlp, et donc de ffmpeg qu'il lance (V11).
  - Sorties de yt-dlp bornées en cours de lecture : la réponse à 64 Mio, les messages réduits à leurs 64 derniers Kio (V12).
  - L'annulation avec les fichiers efface aussi les fichiers de travail de yt-dlp d'un flux fragmenté (`.ytdl`, `.part-FragN`) (V13).
  - La durée annoncée par la page est gardée (`media_jobs.duration_s`, migration 16) : une fusion relancée après un arrêt la contrôle encore (V14) ; si tous les flux sont faits et que la page ne se relit plus, la vidéo se finit, ses sous-titres non obtenus annoncés manquants (V15).
  - Sous Windows, yt-dlp et ffmpeg sont lancés suspendus, puis relancés une fois dans leur Job Object : aucun petit-processus ne naît hors de l'arbre (V18). Le moteur se range lui-même, au premier lancement, dans un Job Object tué à sa fermeture : un processus y entre dès sa création, et un moteur tué avant de l'avoir rangé dans le sien ne le laisse pas suspendu pour toujours (banc des vidéos du 2026-11-24). Sous Linux, la fin du processus de tête est attendue sans le libérer (`waitid` avec `WNOWAIT`), le reste de son groupe tué, puis il est libéré : le numéro du groupe ne peut pas avoir été repris (V19).

### 7.18 Analyse de liens (phase 6, étape 2, conception du 2026-11-11)

F-29 (texte ou page, filtres), F-31 (import d'une liste), F-30 (presse-papiers). Décisions de l'utilisateur du 2026-11-11 :
- **Page** : lue par le moteur (`linkscan.run`, 4 Mio au plus, sans en-têtes de tâche ni identifiants), HTML seul : pas de JavaScript (l'extension pourra plus tard envoyer les liens de la page ouverte), pas d'exploration des pages liées (l'exploration d'un site est à part, section 7.18 bis, depuis le 2026-11-26). Liens relevés : `href` de `a` et `area` ; `src` de `img`, `video`, `audio`, `source`, `track`, `embed`, `iframe`, `frame` ; `srcset` de `img` et `source` ; `data-src` de `img` ; `poster` de `video` ; `data` de `object` ; résolus par rapport à l'adresse finale de la page, ou à sa première balise `<base href>`. Puis les adresses écrites en clair dans le texte hors balises (scripts compris, `\/` lu `/`), commentaires exclus. Les adresses des autres attributs (feuilles de style, `<meta>`) ne comptent pas.
- **Texte et liste importée** (F-31) : toute adresse HTTP(S) ou lien magnet écrit en clair, quelle que soit la colonne ; une adresse s'arrête à une espace, un guillemet, un chevron, une virgule ou un point-virgule (séparateurs d'un CSV), sans sa ponctuation finale. Le nom vient de l'adresse.
- **Chaque lien** : adresse absolue sans ancre, sans doublon, dans l'ordre du document, 10 000 au plus ; HTTP(S) et magnet seulement (un lien magnet sans `xt` est ignoré) ; nom tiré du dernier segment, nettoyé (F-09), sinon l'hôte ; pour un lien magnet, `dn`. Sorte : `file` si une extension (1 à 10 lettres ou chiffres) hors pages web (`htm`, `html`, `php`, `asp`, `jsp`, `cgi`…), `page` sinon (pages et adresses sans extension, montrées seulement sur demande, décision), `magnet`.
- **Filtres** (extension, taille minimale et maximale, expression régulière sur l'adresse, « tous les liens ») : appliqués par chaque client, la boîte du bureau à chaque frappe sans relire la page ; le moteur n'en applique aucun. Un filtre de taille écarte un lien de taille inconnue.
- **Tailles** (décision : automatiques, limitées) : `linkscan.probe`, une requête `HEAD` et au besoin une requête d'un octet par lien, 4 à la fois, 500 au plus, liens magnet exclus : d'abord les liens montrés, puis les « pages » masquées. La même requête donne le type annoncé : un lien classé `page` que le serveur décrit comme un fichier (type autre que HTML, ou nom donné) devient un fichier et apparaît (décision du 2026-11-11, après l'essai de l'interface : `SHA256SUMS`, `README`, `/download?id=…` n'ont pas d'extension) ; jamais l'inverse, un fichier qui rend une page d'erreur reste un fichier.
- **Ajout** : `task.addBatch`, chaque lien ajouté ou refusé pour lui-même (décision).
- **Interfaces** (décision) : CLI `auro links <page|fichier|->` (filtres `-e`, `--regex`, `--min-size`, `--max-size`, `--all`, `--no-sizes` ; `--add -o <dossier> [--paused]`) ; bureau (étape 2b) ; presse-papiers du bureau (étape 2c, F-30, désactivé par défaut ; une adresse copiée fait apparaître une notification du système, un clic ouvre la boîte « Ajouter » préremplie, décision). L'extension et Android plus tard.
- Mise en œuvre : 2a. moteur (module `linkscan`, `linkscan.run`, `linkscan.probe`, `task.addBatch`) et CLI (faite le 2026-11-11) ; 2b. bureau (faite le 2026-11-11, section 4.6 ; essai de l'interface validé par l'utilisateur sur la variante d'essai : page Debian réelle, liste CSV importée, texte collé, filtres, ajout groupé ; il a fait ajouter la lecture du type des liens sans extension) ; 2c. presse-papiers (faite le 2026-11-11, ci-dessous ; essai de l'interface validé par l'utilisateur sur la variante d'essai : notification, clic, copies sans effet, lien magnet, option décochée, avertissement ; étape 2 terminée).
- **Presse-papiers** (F-30, étape 2c, décisions de l'utilisateur du 2026-11-11) : préférence de l'interface « Proposer d'ajouter les liens copiés » (Options, Général ; `watchClipboard`, désactivée par défaut ; le moteur n'en sait rien). Cochée, l'application lit le texte du presse-papiers une fois par seconde (`arboard`). Seule une nouvelle copie compte : ce qui était copié avant de cocher ne déclenche rien, ni une copie faite pendant que la fenêtre d'AuroDownloader est au premier plan. Déclenche une notification : une adresse HTTP(S) seule dont le dernier segment a une extension hors pages web (comme `linkscan`), ou un lien magnet avec `xt` ; une page, un texte, plusieurs adresses ne déclenchent rien. La notification (« Lien copié », nom du fichier) est celle du système : `tauri-winrt-notification` sous Windows (identifiant de l'application installée ; celui de PowerShell pour un exécutable lancé depuis `target`), `notify-rust` sous Linux (action par défaut), le greffon de notification de Tauri ne transmettant pas le clic sur ordinateur. Un clic ouvre la boîte « Ajouter » avec le lien, à confirmer ; rien n'est ajouté d'office. Vie privée (section 8.2) : le texte lu n'est ni gardé ni écrit ; seule une empreinte du dernier texte reste en mémoire, pour reconnaître une nouvelle copie. Notifications coupées dans Windows (interrupteur général `PushNotifications\ToastEnabled`, ou celles de l'application, `Notifications\Settings\<identifiant>\Enabled`, lus sans écrire) : un avertissement apparaît sous la case cochée, relu à chaque ouverture des Options (méthode de l'hôte `notificationsBlocked`) ; sans lui, l'option ne ferait rien sans le dire (trouvé pendant l'essai). Rien de tel sous Linux.

### 7.18 bis Exploration d'un site (étape A, conception du 2026-11-26)

F-42, demandée par l'utilisateur le 2026-11-26 sur le modèle du « Grabber » d'IDM, en trois étapes : **A**, l'exploration (cette section) ; **B**, la copie du site pour la navigation hors ligne (pages enregistrées avec leurs images, styles et scripts, liens réécrits) ; **C**, les projets enregistrés et leur lancement programmé. B est conçue à la section 7.18 ter ; C reste à concevoir. Les décisions de l'utilisateur du 2026-11-26 sont marquées « décision » ; le reste est un choix par défaut, à revoir à l'essai.
- **Principe** : le moteur lit les pages d'un site de lien en lien et rend les liens trouvés, comme l'analyse d'une page (section 7.18) : mêmes champs, mêmes filtres des clients, mêmes tailles (`linkscan.probe`), même ajout groupé (`task.addBatch`). Rien n'est téléchargé avant le choix de l'utilisateur. L'analyse d'une seule page (`linkscan.run`) reste telle quelle.
- **Parcours** : en largeur. La page de départ est au niveau 0 ; ses liens suivis sont lus au niveau 1, et ainsi de suite jusqu'à la profondeur choisie. Liens suivis : `href` de `a` et `area`, `src` de `frame` et `iframe`, de sorte `page` (section 7.18), en HTTP(S) ; jamais les images, scripts, sources des médias ni les adresses écrites en clair dans le texte. Une adresse n'est lue qu'une fois (sans ancre ; l'adresse après redirection compte aussi comme lue). Une page au-delà de la profondeur choisie est relevée sans être lue.
- **Pages suivies** (décision) : seulement celles du même hôte que la page de départ après ses redirections (nom exact et port : `www.exemple.org` et `exemple.org` sont deux hôtes) ; le schéma peut passer de `http` à `https`, jamais l'inverse. Case « Rester sous le dossier de départ » (décochée) : seulement les pages dont le chemin commence par le dossier de la page de départ. Une redirection vers un autre hôte (ou hors du dossier, exclue, refusée par robots.txt) : la page d'arrivée n'est pas lue, son corps n'est pas demandé au-delà des en-têtes ; le lien est relevé avec la raison.
- **Fichiers d'autres sites** (décision) : toujours relevés (images d'un CDN, vidéos hébergées ailleurs) ; les filtres des clients les écartent au besoin.
- **Lecture d'une page** : `GET`, réponse `200` de type `text/html`, XHTML ou sans type, 4 Mio au plus, lue par `linkscan::from_html`. Une réponse d'un autre type est abandonnée dès ses en-têtes (jamais téléchargée) et son lien devient un fichier, comme pour `linkscan.probe` ; une page de plus de 4 Mio, une autre réponse ou une erreur la laissent relevée, non lue. `429` ou `503` avec `Retry-After` : une seule nouvelle tentative, après 60 s au plus.
- **robots.txt** (décision : respecté, case « Ignorer robots.txt » décochée) : lu une fois par exploration à la racine de l'hôte (RFC 9309 : 500 Kio au plus, 5 redirections au plus), groupe `User-agent` qui nomme `AuroDownloader` (sans casse), sinon `*` ; `Allow` et `Disallow`, la règle la plus longue l'emporte, `Allow` à égalité ; `*` et `$`. Absent ou réponse `4xx` : tout est permis ; `5xx` ou injoignable : rien ne se lit sur l'hôte, sauf la page de départ, demandée par l'utilisateur. `Crawl-delay` allonge la pause entre deux lectures, jusqu'à 10 s. Une page interdite est relevée, non lue. robots.txt ne vaut que pour les pages lues : les tailles et les téléchargements choisis par l'utilisateur ne le consultent pas.
- **Rythme** (décision) : 2 lectures au plus en même temps, et 250 ms au moins entre deux débuts de lecture.
- **Limites** (décision) : profondeur de 1 à 5, 1 par défaut ; pages lues (réponses comprises, quelles qu'elles soient) : 200 par défaut, de 1 à 2 000 ; 256 Mio lus en tout ; 10 000 liens (section 7.18). Une limite atteinte arrête l'exploration et garde ce qui a été trouvé, avec sa raison.
- **Pages à ne pas ouvrir** (décision) : une expression régulière (syntaxe des règles, section 7.21) comparée à l'adresse absolue décodée (`%C3%A9` lu `é`) ; les clients la préremplissent de `(?i)logout|signout|deconnexion|déconnexion|[?&;]C=[NMSD][;&]O=[AD]` (les liens de tri des listes de dossiers d'Apache depuis le 2026-11-26, décision de l'utilisateur après l'essai réel de la copie sur `deb.debian.org` : chaque liste se lisait jusqu'à six fois), modifiable, vide pour aucune. Une page qui y répond est relevée, non lue.
- **Identifiants** (décision : ceux des sites, section 7.14) : une page qui répond `401` est redemandée avec les identifiants enregistrés pour son site (Basic, Digest ; Basic jamais en clair). Choix par défaut : sur le canal local seulement ; une connexion à jeton explore sans eux, car la liste des liens rendrait à l'appareil le contenu d'un site protégé. Ni cookies, ni en-têtes de tâche, ni page de connexion par formulaire dans l'étape A (plus tard, par les cookies de la page ouverte dans le navigateur, que l'extension enverrait).
- **Réseau** : par `net::Client`, donc par le proxy (F-07). Une connexion à jeton n'explore que le réseau public (section 7.19), chaque page vérifiée après la résolution, redirections comprises.
- **Résultat** : chaque lien porte les champs de `linkscan.run` (`url`, `name`, `ext`, `kind`), et en plus `depth` (niveau du lien : celui de sa page plus un), `foundOn` (adresse de la première page lue qui le cite) et `sitePath` (sous-dossier proposé pour garder l'arborescence : l'hôte, puis les dossiers du chemin, décodés et nettoyés comme un nom de fichier (F-09), 8 parties au plus, les plus profondes omises). Un lien de sorte `page` porte aussi `visit` : `read` (lue), `depth` (dernier niveau), `offsite` (autre hôte), `folder` (hors du dossier de départ), `robots`, `excluded`, `failed` (réponse ou erreur), `limit` (exploration arrêtée avant). La page de départ n'est pas dans la liste.
- **Rangement** (décision) : à plat par défaut, dans le dossier choisi et son sous-dossier, comme aujourd'hui ; case « Garder l'arborescence du site » (décochée) : chaque lien prend pour `subDir` le sous-dossier choisi suivi de son `sitePath`, 8 parties au plus. Les noms en double sont réglés à l'ajout, comme pour tout ajout (`claims`).
- **Protocole** (choix par défaut : une connexion traite ses requêtes une à une, dans l'ordre de leur arrivée, `rpc::session` ; une exploration de plusieurs minutes ne doit pas bloquer la connexion, ni empêcher son annulation) : capacité `crawl` annoncée par `engine.hello` ; portée `add`, comme `linkscan.run`.
  - `linkscan.crawl` : `pageUrl`, `depth` (1 à 5, 1 par défaut), `maxPages` (1 à 2 000, 200 par défaut), `exclude` (expression, facultative), `sameFolder` et `ignoreRobots` (faux par défaut) ; rend aussitôt `crawlId`, l'exploration tourne ensuite dans le moteur. Paramètre ou expression invalide : `INVALID_PARAMS` ; adresse : `URL_INVALID` ; au-delà de 4 explorations en cours dans le moteur : `CRAWL_BUSY`. Une page de départ injoignable s'annonce par la fin de l'exploration, pas par la réponse.
  - Notification `linkscan.progress`, envoyée seulement à la connexion qui a lancé l'exploration, sans abonnement, au plus toutes les 500 ms et une dernière fois à la fin : `crawlId`, `state` (`running`, `done`, `cancelled`, `failed`), `pagesRead`, `pagesQueued`, `links` (nombre trouvé), `bytesRead` ; à la fin, `stop` (`finished`, `maxPages`, `maxBytes`, `maxLinks`) ou `error` (`code`, `message` : `SOURCE_UNREACHABLE`, `ADDRESS_FORBIDDEN`, `INVALID_PARAMS` pour une page de départ autre que HTML).
  - `linkscan.crawlResult` (`crawlId`) : les champs de la notification, `pageUrl` (page de départ après redirections) et `links[]` trouvés jusque-là (ici la liste, à la place de leur nombre) (à tout moment : le tableau peut se remplir pendant l'exploration).
  - `linkscan.cancel` (`crawlId`) : arrête l'exploration, qui passe à `cancelled` ; ses liens restent lisibles.
  - Vie d'une exploration : elle appartient à sa connexion, qui ne voit qu'elle (`CRAWL_NOT_FOUND` pour un autre identifiant) ; une nouvelle exploration de la même connexion arrête et oublie la précédente ; la fermeture de la connexion l'arrête et l'oublie. Rien n'est enregistré en base : un arrêt du moteur la perd (les projets enregistrés sont l'étape C). `POST /rpc` (une requête par connexion, section 7.19) refuse `linkscan.crawl` (`INVALID_REQUEST`) : l'exploration s'arrêterait avec la réponse.
- **Journaux** (N-12) : l'identifiant de l'exploration, l'hôte (champ `host`), les nombres de pages et de liens ; jamais une adresse de page.
- **Interfaces** (décision : bureau et page distante, CLI ; Android plus tard) :
  - boîte « Analyser des liens » : pour une adresse de page, case « Explorer le site » et ses réglages (Profondeur, Pages lues au plus, Pages à ne pas ouvrir, Rester sous le dossier de départ, Ignorer robots.txt), liste « Modèle », avancement annoncé (pages lues, liens trouvés ; zone `status`), bouton « Arrêter » ; colonnes « Niveau » et « Trouvé sur » ; case « Garder l'arborescence du site » près du dossier. Fermer la boîte arrête l'exploration.
  - Modèles (dans les clients, le moteur n'en sait rien ; ils remplissent la profondeur et le champ « Extensions » d'après les types de `ui/src/model.js`) : « Toutes les images du site » (Images, profondeur 5), « Audio de la page et d'un niveau en dessous » (Musique, profondeur 1), « Toutes les vidéos du site » (Vidéos, profondeur 5), « Tous les fichiers sauf pages et images » (tous les types sauf Images, profondeur 5), « Documents de la page et d'un niveau en dessous » (Documents, profondeur 1), « Personnalisé ». La limite de pages n'est jamais changée par un modèle.
  - CLI : `auro links <page> --depth <1-5> [--max-pages <n>] [--exclude <expression>] [--same-folder] [--ignore-robots]`, avancement sur la sortie d'erreur, Ctrl-C arrête l'exploration et garde ce qui a été trouvé ; `--tree` avec `--add` garde l'arborescence. L'expression par défaut de la CLI est celle des clients ; `--exclude ''` n'exclut rien.
- **Tests** : faux site local (niveaux, boucles, autre hôte, redirections, robots.txt : `Allow`, `Disallow`, `*`, `$`, `4xx`, `5xx`, groupe nommé ; pages exclues, page non HTML abandonnée sans être lue, page trop grosse, `401` et identifiants, jeton sans identifiants, limites de pages, de volume et de liens, rythme mesuré, annulation, fermeture de la connexion, 4 explorations au plus) ; fuzzing du lecteur de robots.txt (proptest) ; schémas de `docs/protocol` ; banc `crash_daemon` (`rpc` et planificateur touchés).
- **Bureau et page** (étape A2, 2026-11-26) : section « Exploration du site » de « Analyser des liens », si le moteur annonce `crawl` (case, « Modèle », « Profondeur (1 à 5) », « Pages lues au plus », « Pages à ne pas ouvrir (expression régulière) », « Rester sous le dossier de départ », « Ignorer robots.txt ») ; « Analyser » lance l'exploration d'une adresse de page (un texte est refusé) ; l'avancement s'affiche sans être annoncé à chaque page (le début et la fin le sont) ; « Arrêter l'exploration » ; la fin remplit le tableau, colonnes « Niveau » (avec, pour une page, ce qu'il en est advenu) et « Trouvé sur » ; « Garder l'arborescence du site » (`subDir` : le sous-dossier choisi puis `sitePath`, 8 parties au plus). Fermer la boîte, ou perdre la connexion au moteur, arrête l'exploration. Le modèle « Tous les fichiers sauf pages et images » prend les extensions des archives, documents, musique, programmes et vidéos (le filtre ne sait pas exclure) ; un fichier d'extension inconnue n'y est pas.
- Mise en œuvre : A1. moteur (module `linkscan::crawl`, lecteur `linkscan::robots`), protocole et CLI (faite le 2026-11-26 : `net::Client::fetch_text` lit une page sans télécharger un fichier ni lire une page d'arrivée refusée ; `Engine::crawl_slot` et `crawl_login` ; exploration tenue par `rpc::session::Ctx`, arrêtée à la fermeture de la connexion ; `Peer::one_shot` pour `POST /rpc` ; schémas de `docs/protocol` et corpus de la CLI ; `auro links --depth`) ; A2. bureau et page, modèles, guide dans les deux langues (faite le 2026-11-26 ; essai de l'interface validé par l'utilisateur le même jour sur la variante d'essai, dossier `deb.debian.org/debian/doc/` : exploration, modèle, arrêt, ajout avec l'arborescence du site, texte refusé) ; A3. essais réels (dossier public de `deb.debian.org`, site libre) et essai de l'interface par l'utilisateur sur la variante d'essai.

### 7.18 ter Copie d'un site pour la navigation hors ligne (étape B, conception du 2026-11-26)

F-43, étape B du « Grabber » (section 7.18 bis). Les décisions de l'utilisateur du 2026-11-26 sont marquées « décision » ; le reste est un choix par défaut, à revoir à l'essai.
- **Principe** (décision : une tâche du moteur) : une tâche de sorte `site`, durable comme les autres : une ligne « Site : exemple.org » dans la liste, avancement, pause, reprise, reprise après un arrêt du moteur, historique. Elle lit le site avec les règles de l'exploration (section 7.18 bis : même hôte, profondeur, pages lues au plus, pages à ne pas ouvrir, dossier de départ, robots.txt, rythme, identifiants), enregistre chaque page lue avec ce qu'il faut pour l'afficher, ainsi que les fichiers choisis, puis réécrit les liens pour qu'on navigue dans la copie sans réseau. « Ouvrir » ouvre la page de départ copiée dans le navigateur ; « Ouvrir le dossier », le dossier de la copie.
- **Exploration de la tâche** (choix par défaut) : la tâche explore elle-même, avec les réglages de l'exploration montrée dans la boîte « Liens » ; elle ne reprend pas sa liste. Les pages sont donc lues deux fois (l'aperçu, puis la copie), mais la copie n'accepte rien d'un client sans le vérifier, garde ses pages sur disque au fil de la lecture, et la même tâche sert les projets programmés de l'étape C. Si le site a changé entre les deux, la copie suit le site.
- **Ressources d'affichage** (décision : images, styles, scripts, polices) : relevées dans chaque page copiée, d'où qu'elles viennent :
  - images : `src`, `srcset` (tous les candidats) et `data-src` de `img` ; `srcset` de `source` (dans `picture`) ; `poster` de `video` ; `src` de `input type="image"` ; `background` (attribut ancien des tableaux et de `body`) ; `href` et `xlink:href` de `image` et `use` (SVG dans la page) ;
  - `href` de `link` dont `rel` contient `stylesheet`, `icon`, `apple-touch-icon` ou `mask-icon`, ou `preload` et `modulepreload` (avec `as` à `style`, `script`, `font` ou `image`, ou sans `as` pour `modulepreload`) ;
  - `src` de `script` ;
  - dans les styles (fichiers `.css`, blocs `<style>`, attributs `style`) : `url(…)` et `@import`, styles importés compris (polices, images de fond) ; une adresse n'est relevée qu'une fois, ce qui arrête les boucles d'imports.
  - Jamais les sources des vidéos et des sons (`src` de `video`, `audio`, `source` sans `srcset`, `track`), ni `embed` et `object` : ce sont des fichiers, copiés seulement s'ils sont cochés. Ni les adresses `data:`, `javascript:`, `mailto:`, `tel:`, ni les adresses calculées par un script (aucun JavaScript n'est exécuté).
  - robots.txt ne vaut que pour les pages, comme dans l'étape A : une ressource d'affichage n'est pas une page lue.
- **Fichiers cités** (décision) : ceux que l'utilisateur a cochés dans le tableau de la boîte « Liens » (`files[]` de `task.add`), copiés dans l'arborescence comme le reste ; les liens des pages vers eux deviennent locaux. Un fichier coché que l'exploration de la tâche ne rencontre plus est copié quand même (à sa place dans l'arborescence). Chacun se télécharge comme une tâche HTTP interne de la tâche du site (`tasks.parent_id`, comme les flux d'une vidéo, section 7.17) : segments, reprise par plages, nombre de connexions, limites de débit ; le planificateur ne la lance jamais seule. Un fichier coché en échec définitif (`404`…) garde son lien en ligne, comme une page morte ; un échec passager met la copie en `retry_wait`.
- **Autres sites** (décision) : leurs pages ne sont jamais copiées ; leurs ressources d'affichage le sont, chacune sous le dossier de son hôte ; leurs fichiers cochés aussi.
- **Ce qui n'est pas copié** (décision) : un lien vers une page non copiée (au-delà de la profondeur, autre site, refusée, exclue, en échec), un fichier non coché, une ressource trop grosse ou en échec : le lien est réécrit vers son adresse en ligne, absolue, comme le fait wget avec `--convert-links`.
- **Rangement sur le disque** (décision : un nouveau dossier à chaque copie ; choix par défaut pour le reste) :
  - dossier de la copie : `<dossier choisi>/<sous-dossier>/<hôte>`, réservé par `claims` (règle 7 de la section 5.6) : une deuxième copie du même site prend `exemple.org (1)`, sans toucher à la première (numérotation de tout nom pris, décision du 2026-11-26 : « (1) » plutôt que « (2) »). La mise à jour d'une copie existante (seulement ce qui a changé) est l'étape C ;
  - dans ce dossier, un sous-dossier par hôte, celui du site compris : `exemple.org/exemple.org/doc/index.html`, `exemple.org/cdn.exemple.net/css/site.css` (disposition de wget ; aucun nom du site ne peut heurter un nom du moteur) ;
  - puis les dossiers et le nom de l'adresse, chaque partie décodée (`%C3%A9` lu `é`) et nettoyée comme un nom de fichier (F-09, `net::filename::sanitize`) ; un chemin qui finit par `/` (ou vide) prend `index.html` ; le port s'ajoute à l'hôte (`exemple.org+8080`) ; une adresse avec paramètres garde leur texte nettoyé derrière un `@` (`page.php@id=3`, comme wget sous Windows) ;
  - le nom garde ou reçoit l'extension de son type, pour que le navigateur le lise hors ligne : `.html` pour une page qui n'a ni `.html` ni `.htm` (`/a-propos` devient `a-propos.html`, `page.php@id=3.html`), `.css` pour un style ;
  - une partie de plus de 100 caractères est raccourcie, avec 8 caractères de son empreinte SHA-256 pour rester unique ; le dossier de la copie et 16 niveaux au plus (les plus profonds réunis en une partie) ;
  - les noms en double (casse ignorée sous Windows, `index.html` et `index.htm`…) sont réglés par `claims`, comme tout nom pris : le chemin réellement pris est enregistré avec l'élément, et la réécriture suit le chemin enregistré, jamais celui recalculé.
- **Lecture** (choix par défaut) :
  - pages : comme l'exploration (4 Mio au plus, HTML seulement, `429` et `503` réessayés une fois) ; une page au-delà de 4 Mio n'est pas copiée (lien en ligne) ;
  - ressources d'affichage (décision : 50 Mio au plus chacune) : `GET` d'un seul tenant, quel que soit le type rendu ; au-delà de 50 Mio (annoncés par `Content-Length` ou atteints en lisant), la lecture s'arrête, le `.part` s'efface et le lien reste en ligne ;
  - une redirection est suivie (même règles que l'exploration pour une page) ; la ressource est rangée sous son adresse demandée, et l'adresse d'arrivée la désigne aussi dans la réécriture ;
  - une réponse en erreur (`4xx`, `5xx` après la nouvelle tentative) laisse l'élément en échec et son lien en ligne, sans arrêter la tâche : un site a toujours des liens morts. `error` d'un élément : un code de la section 6.8, ou `NOT_HTML` (lien de page qui mène à autre chose qu'une page ; une réponse sans `Content-Type`, comme `README` ou `00-INDEX` d'un serveur de fichiers, n'est une page que si elle commence par une balise, après une marque d'ordre des octets et des espaces : essai réel du 2026-11-26 sur `deb.debian.org`), `REDIRECTED` (page redirigée vers une page refusée), `TOO_BIG`, `URL_INVALID` ;
  - un lien de navigation n'est suivi que s'il a l'allure d'une page (extension de page web ou aucune, comme la sorte `page` de la section 7.18) : un lien vers un fichier non coché n'est jamais demandé ;
  - **échecs techniques et liens ignorés** (décision de l'utilisateur du 2026-11-27, après l'essai de l'interface) : un élément `failed` est un échec technique (réponse en erreur, adresse refusée, disque) ; un lien laissé en ligne par choix est `ignored`, avec sa raison dans `error` : `ROBOTS` (robots.txt), `EXCLUDED` (pages à ne pas ouvrir), `OFFSITE` (autre site, ou de `https` vers `http`), `DEPTH` (au-delà de la profondeur), `FOLDER` (hors du dossier de départ), `NOT_TICKED` (lien vers un fichier non coché), `LIMIT` (lien de page trouvé après l'arrêt de l'exploration par une limite), `NOT_HTML`, `REDIRECTED` et `TOO_BIG` (ci-dessus, après la lecture). Les éléments `skipped` (en attente quand une limite a arrêté l'exploration) comptent aussi parmi les ignorés. Chaque lien ignoré s'enregistre une fois par copie, 10 000 au plus (hors de la limite des éléments) ; au-delà, il est seulement compté (`site_jobs.ignored_over` ; après une reprise, un lien déjà compté au-delà peut l'être de nouveau). Un élément à copier prend la place d'un lien ignoré de même adresse (une page trop profonde depuis une page peut se suivre depuis une autre, une adresse refusée comme page peut être une image), avec un numéro neuf ; Une erreur de réseau (hôte injoignable, délai, coupure) n'est pas un échec de l'élément : trois de suite sur l'hôte du site arrêtent l'exécution en `retry_wait` (`NET_UNREACHABLE` ou `NET_TIMEOUT`, réessais de la section 7.8), qui reprend où elle en était ;
  - une page de départ injoignable fait échouer la tâche comme toute source (`NET_UNREACHABLE`, `HTTP_STATUS`, réessais compris) ; une page de départ qui n'est pas du HTML : `failed` `SITE_NOT_HTML` (nouveau code, sans réessai).
- **Rythme** (choix par défaut, dans l'esprit de l'étape A) : pour chaque hôte, 2 requêtes au plus en même temps et 250 ms au moins entre deux débuts (allongé par `Crawl-delay` pour l'hôte du site) ; 4 requêtes au plus en tout pour la tâche. Les fichiers cochés passent après les pages et les ressources, un à la fois, avec le nombre de connexions d'une tâche ordinaire (ce sont des téléchargements demandés par l'utilisateur).
- **Limites** (décision : 1 Gio par défaut, réglable jusqu'à 20 Gio ; 50 Mio par ressource ; aucune limite par fichier coché) : le volume compte les pages et les ressources d'affichage enregistrées ; les fichiers cochés n'y entrent pas (leurs tailles sont sous les yeux de l'utilisateur dans le tableau ; choix par défaut, à confirmer). Pages : celles de l'exploration (200 par défaut, 2 000 au plus). Éléments en tout (pages, ressources, fichiers) : 20 000 au plus. Une limite atteinte arrête l'exploration et finit `completed` en disant la limite (`stop` : `maxPages`, `maxBytes`, `maxItems`) : au volume, rien de ce qui reste en attente n'est copié (lien en ligne) ; aux pages ou aux éléments, les pages en attente ne sont pas lues, mais les ressources des pages déjà lues se copient encore (sans quoi ces pages s'afficheraient incomplètes ; précision du 2026-11-26). La tâche passe ensuite aux fichiers cochés, puis à la réécriture.
- **Réécriture des liens** (décision : à la fin) : une fois tout téléchargé, la tâche passe à `post_processing` et réécrit chaque page et chaque style copiés :
  - attributs réécrits : ceux des ressources d'affichage ci-dessus, `href` de `a` et `area`, `src` de `frame` et `iframe`, tous les candidats d'un `srcset` ; dans les styles, `url(…)` et `@import` ;
  - adresse copiée : chemin relatif depuis le fichier réécrit, encodé pour une adresse (`%20` pour une espace, `%23` pour `#`, `%3F` pour `?`, UTF-8 encodé), ancre (`#…`) gardée ; adresse non copiée : son adresse en ligne absolue, résolue par rapport à la page (et à sa `<base href>`), ancre gardée ;
  - `<base href>` est retiré (les chemins relatifs se calculent depuis le fichier) ; `integrity` est retiré d'un `link` ou d'un `script` réécrit vers une copie locale (un style réécrit change d'empreinte, et un navigateur refuse l'empreinte d'un fichier local) ;
  - seule la valeur des attributs et des `url(…)` change : le reste de la page est gardé octet pour octet, encodage compris (pages en UTF-8 et dans les encodages compatibles avec l'ASCII ; une page en UTF-16 ou UTF-32 est gardée telle quelle, liens non réécrits). Si l'en-tête `Content-Type` donnait l'encodage et que la page ne le dit pas, `<meta charset="…">` est ajouté au début de `<head>` ;
  - les scripts sont copiés tels quels : une adresse qu'ils calculent mène au site en ligne (limite connue) ; les liens de `<meta http-equiv="refresh">` non plus.
- **Fiabilité** (règles de la section 5.6) :
  - chaque élément prend son nom par `claims` ; ses octets vont dans son `.part`, vidé sur disque (`sync_data`), puis il prend son nom final, et seulement ensuite l'élément est enregistré fait ;
  - une page et un style gardent leur contenu brut dans leur `.part` jusqu'à la réécriture : leurs liens sont relevés et mis en attente dans la transaction qui les enregistre « lus » ; la réécriture lit le `.part` brut, écrit le contenu réécrit dans un fichier voisin réservé, le vide sur disque, le renomme au nom final, enregistre l'élément fait, puis efface le `.part`. Elle part toujours du brut : refaite après un arrêt, elle donne le même fichier ;
  - après un arrêt du moteur, la tâche reprend depuis la table des éléments : ceux faits restent, ceux en cours repartent de zéro (pages et ressources) ou de leurs segments (fichiers cochés), l'exploration continue avec les pages en attente et leur niveau. robots.txt est relu à chaque reprise ;
  - manque de place : pause `disk_full`, comme toute tâche (section 7.6 bis) ;
  - une tâche du site finit par `postproc::finish`, sans règle de rangement (section 7.21 : ni dossier ni commande de fin pour une copie de site, choix par défaut).
- **Retrait et retéléchargement** (choix par défaut) : « Retirer et effacer les fichiers » efface les fichiers que la tâche a écrits (ceux de ses éléments, `.part` compris), puis les dossiers devenus vides, dossier de la copie compris ; jamais un fichier que la tâche n'a pas écrit. `task.restart` efface de même, puis recopie dans le même dossier. `task.update` refuse `fileName`, `url`, `checksum` et `destDir` (`INVALID_PARAMS`) ; `task.addSource`, `task.setFiles` et « Déplacer » aussi (comme pour une vidéo) ; `maxConnections` vaut pour les fichiers cochés, `speedLimitBps` pour toute la tâche.
- **Identifiants et réseau** : comme l'exploration : identifiants des sites sur le canal local seulement ; une tâche ajoutée par une connexion à jeton copie sans eux, pages, ressources et fichiers cochés compris, même quand `remote.allowPrivate` lui ouvre le réseau privé (`site_jobs.logins`, migration 21, audit G2 du 2026-12-01) ; sans ce réglage, seulement depuis le réseau public (`tasks.public_only`) ; proxy (F-07). Les identifiants valent pour un site ou un chemin (section 7.14) : ils sont cherchés pour chaque adresse (audit G14), y compris pour lire la taille d'un fichier (filtres d'un projet, mise à jour, audit G13). Ni cookies ni en-têtes de tâche dans l'étape B.
- **Garde du réseau local** (audit G1, décision de l'utilisateur du 2026-12-01) : quand la page de départ est sur le réseau public, une ressource, un style ou un fichier d'un autre hôte dont l'adresse désigne le réseau local (écrite telle quelle, ou résolue par le moteur) n'est pas lu : élément en échec `ADDRESS_FORBIDDEN`, lien en ligne. Une page publique ne fait donc pas envoyer de requête à la box, à l'imprimante ou à un service local de l'utilisateur, comme dans les navigateurs récents. Une copie d'un site du réseau local garde l'accès au réseau local ; celle d'une connexion à jeton passe déjà par le client restreint. Le proxy de l'utilisateur reste suivi : une redirection d'une adresse publique vers le réseau local n'est pas arrêtée par cette garde (risque résiduel, `docs/SECURITE.md`).
- **Protocole** (choix par défaut) : capacité `site` annoncée par `engine.hello` ; portée `add`, comme tout `task.add`.
  - `task.add` accepte `site` à la place de `sources` : `pageUrl`, et facultatifs `depth`, `maxPages`, `exclude`, `sameFolder`, `ignoreRobots` (mêmes valeurs et mêmes défauts que `linkscan.crawl`), `maxBytes` (1 Mio à 20 Gio, 1 Gio par défaut) et `files[]` (adresses HTTP(S) des fichiers cochés, 10 000 au plus). Avec `destDir`, `subDir`, `queueId`, `startPaused`, `speedLimitBps`, `maxConnections`, `idempotencyKey` ; `site` avec `sources`, `media`, `fileName`, `checksum`, `headers` ou `plugin` : `INVALID_PARAMS`. La tâche porte `kind: site` et pour nom affiché « exemple.org ».
  - `task.get` ajoute `site` : `pageUrl`, `startPath` (chemin de la page de départ copiée, relatif au dossier de la tâche, connu après sa lecture, sinon `null`), réglages (`depth`, `maxPages`, `maxBytes`, `exclude`, `sameFolder`, `ignoreRobots`), `stop` (`finished`, `maxPages`, `maxBytes`, `maxItems`, ou `null` tant que l'exploration continue), nombres `pages`, `resources`, `files` (copiés), `failed` (échecs techniques), `ignored` (depuis le 2026-11-27 : liens laissés en ligne par choix, éléments `ignored` et `skipped` et liens comptés au-delà des 10 000 enregistrés), `skipped` (dont ceux qu'une limite a laissés en attente), `queued` ; avec `include: ["items"]`, `site.items[]` (`url`, `kind` : `page`, `style`, `resource` ou `file` ; `state` : `queued`, `fetched`, `done`, `failed`, `skipped` ou `ignored` (depuis le 2026-11-27) ; `error` : code de l'échec ou raison du lien ignoré ; `path`, relatif au dossier de la tâche ; `size`, `error`).
  - `task.progress` porte pour une tâche du site `site` : `pages`, `resources`, `files`, `failed`, `ignored` (depuis le 2026-11-27), `queued` (relevés au plus deux fois par seconde pendant l'exploration) ; `doneBytes` compte tout ce qui est écrit, `totalBytes` reste `null` (le volume n'est connu qu'à la fin).
- **Journaux** (N-12) : identifiant de la tâche, hôte (`host`), nombres ; jamais une adresse ni un chemin de page.
- **Interfaces** (décision : la boîte « Liens » et la CLI ; Android plus tard) :
  - boîte « Analyser des liens » : après une exploration, case « Copier le site pour la navigation hors ligne » (si le moteur annonce `site`, page distante comprise) : « Ajouter » crée une seule tâche du site, avec les réglages de l'exploration et les fichiers cochés (les lignes de sorte `page` cochées sont ignorées : les pages sont copiées par l'exploration) ; « Garder l'arborescence du site » ne s'applique pas (la copie la garde toujours) et se désactive ;
  - liste : ligne « Site : exemple.org », avancement en nombres sans pourcentage (depuis le 2026-11-27, décision de l'utilisateur : « 54 téléchargée(s), 3 échec(s), 37 ignorée(s) », texte entier en info-bulle) ; Propriétés : page de départ, dossier de la copie, réglages, nombres « Téléchargées » (pages, ressources, fichiers), « Échecs techniques » et « Ignorées / laissées en ligne », puis la liste de chacun avec sa cause ou sa raison (1 000 lignes au plus ; essai de l'interface validé par l'utilisateur le 2026-11-27 sur la variante d'essai, copie réelle de `deb.debian.org/debian/doc/`) ; « Ouvrir » et « Ouvrir le dossier » ; CLI : bilan sur trois lignes de mêmes noms ;
  - CLI : `auro site <page> [-o <dossier>] [--depth …] [--max-pages …] [--exclude …] [--same-folder] [--ignore-robots] [--max-volume 1G]` (décision de l'utilisateur du 2026-11-26 : `auro mirror` ajoute déjà un miroir à une tâche, et `--max-size` reste le filtre des fichiers de `auro links`), avec les filtres de `auro links` (`-e`, `--regex`, `--min-size`, `--max-size`, `--no-sizes`) pour choisir les fichiers : la CLI explore d'abord (`linkscan.crawl`), filtre, puis ajoute la tâche avec les fichiers retenus (adresses HTTP(S), ni pages ni liens magnet) ; sans filtre, aucun fichier ni exploration préalable. Elle suit la tâche comme `auro get` (éléments copiés, réécriture des liens, page de départ à la fin) ; `--paused` l'ajoute en pause ; `-c`, `-q` et `-l` comme `auro get`.
- **Limites connues** : pas de JavaScript (pages faites par un script : copie vide ou incomplète) ; pas de formulaire de connexion ni de cookies ; liens calculés par un script vers le site en ligne ; une copie faite hors d'un projet ne se met pas à jour (section 7.18 quater).
- **Tests** : faux site local (pages, styles avec `@import` et polices, images `srcset`, ressources d'un autre hôte, liens morts, ressource de plus de 50 Mio, page en UTF-16, `<base href>`, `integrity`, adresses à paramètres, noms en double sans casse, chemins trop longs, fichiers cochés d'un autre hôte) ; réécriture comparée au fichier attendu et sans réseau (chaque lien local mène à un fichier copié) ; propriété de la réécriture (proptest : seule la valeur des liens change) ; limites de volume, de pages et d'éléments ; rythme par hôte ; arrêts réseau en `retry_wait` ; jeton (réseau public, sans identifiants) ; migration de la table `tasks` sur une base remplie (toutes ses lignes et celles qui la référencent gardées, clés étrangères vérifiées) ; schémas de `docs/protocol`. Nouveau banc `crash_site` (`crates/daemon/tests/crash_site.rs`) : `aurod` tué pendant que plusieurs copies tournent (pages, ressources, fichier coché, réécriture) ; après chaque arrêt, aucune page à moitié réécrite sous son nom final, aucun `.part` orphelin, et à la fin chaque copie est identique à celle d'une copie sans arrêt. Plus `crash_resume` (`store` et la migration) et `crash_daemon` (planificateur).
- Mise en œuvre : B1. moteur : migration, éléments, lecture et rangement, réécriture, reprise, banc `crash_site` ; B2. protocole et CLI (`auro site`, faite le 2026-11-26) ; B3. bureau et page (case de la boîte « Liens », ligne, Propriétés, « Ouvrir »), guide dans les deux langues (faite le 2026-11-26 : la copie prend les réglages de l'exploration lancée, même si les champs changent ensuite ; « Ouvrir » ouvre la page de départ dans le navigateur par la commande `open_site` du bureau, qui refuse une page hors du dossier de la copie ou qui n'est pas HTML ; les éléments sont lus dans les Propriétés une fois la copie arrêtée ou finie) ; B4. essais réels (dossier public de `deb.debian.org`, site libre) et essai de l'interface par l'utilisateur sur la variante d'essai (faite le 2026-11-26 et le 2026-11-27 : essais réels par la CLI sur `deb.debian.org/debian/doc` (25 pages, 57 fichiers cochés, aucun lien local cassé) et `www.debian.org/intro/about` (15 pages, 49 ressources), qui ont corrigé la page sans type annoncé (`NOT_HTML`) et exclu par défaut les liens de tri d'Apache ; essai de l'interface validé par l'utilisateur le 2026-11-27, case, ligne, Propriétés, « Ouvrir », anglais et « Supprimer » avec les fichiers, après correction de trois défauts d'affichage : taille d'une copie finie « inconnue », champ « Fichier » qui montrait le nom de la ligne au lieu du dossier de la copie, avancement coupé dans la colonne, désormais en info-bulle). Étape B terminée.

### 7.18 quater Projets enregistrés et programmés (étape C, conception du 2026-11-27)

F-44, étape C du « Grabber » (section 7.18 bis). Les décisions de l'utilisateur du 2026-11-27 sont marquées « décision » ; le reste est un choix par défaut, à revoir avant la mise en œuvre et à l'essai.

- **Principe** (décision : réglages et filtres) : un projet est une exploration enregistrée sous un nom, que l'on relance à la main ou à heure fixe. Il garde : nom (unique), page de départ, réglages de l'exploration (`depth`, `maxPages`, `exclude`, `sameFolder`, `ignoreRobots`), filtres des fichiers (extensions, expression sur l'adresse, tailles mini et maxi, comme `auro links`), copie du site ou fichiers seuls, volume maximal d'une copie, « Garder l'arborescence du site » (fichiers seuls), dossier (`null` : dossier des téléchargements du moteur), file d'attente, programme. Il ne garde pas la liste des fichiers cochés : à chaque lancement, l'exploration est refaite et les fichiers qui répondent aux filtres sont pris d'office ; un fichier nouveau sur le site l'est donc aussi.
- **Une tâche par projet** (choix par défaut) : chaque projet a sa tâche de sorte `site` (section 7.18 ter), créée à son premier lancement et reprise aux suivants : une seule ligne dans la liste, « Site : exemple.org » ou « Fichiers : exemple.org », qui montre le dernier lancement. Retirer cette tâche de la liste ne retire pas le projet : son lancement suivant crée une nouvelle tâche, dans un nouveau dossier (`exemple.org (1)`). Supprimer le projet ne retire pas sa tâche ni ses fichiers.
- **Fichiers seuls** (choix par défaut) : un projet sans copie du site est une tâche `site` de mode `files` : les pages sont lues pour l'exploration (même rythme, mêmes règles), sans être gardées ni réécrites ; aucune ressource d'affichage ; seuls les fichiers retenus par les filtres sont téléchargés, dans le dossier de la tâche (`<dossier>/<hôte>`, comme une copie), à plat ou sous `<hôte>/<chemin>` avec « Garder l'arborescence du site ». Ses nombres et sa liste d'éléments sont ceux d'une copie (pages lues comptées à part).
- **Filtres dans le moteur** (choix par défaut, nécessaire pour un lancement programmé, sans client) : pendant l'exploration d'un projet, un lien de navigation qui n'a pas l'allure d'une page devient un fichier à télécharger s'il passe les filtres (extension parmi la liste, ou toute extension si elle est vide ; expression trouvée dans l'adresse ; tailles), sinon un lien ignoré de raison `FILTERED` (« hors des filtres ») ; `NOT_TICKED` reste celle d'une copie lancée depuis la boîte « Liens ». Avec un filtre de taille, la taille se lit avant le téléchargement (`HEAD`, comme `linkscan.probe`) ; inconnue, le fichier n'est pas pris (même règle que `auro links`). Les filtres des clients et ceux du moteur sont décrits par les mêmes règles et vérifiés par les mêmes cas de test.
- **Mise à jour sur place** (décision) : un projet relancé met à jour sa copie dans le même dossier :
  - les pages sont toujours relues (elles donnent les liens, et la réécriture part de leur brut) ; une page inchangée est réécrite à l'identique ;
  - une ressource ou un fichier déjà copié est redemandé sous condition (`If-None-Match` avec son `ETag`, sinon `If-Modified-Since` avec sa date, gardés à chaque copie ; un fichier par la sonde de sa tâche interne, taille et validateur comparés) : `304` ou validateur égal, il est gardé tel quel (« inchangé ») ; sinon il est téléchargé dans son `.part` puis remplace l'ancien par un renommage, sans jamais laisser un fichier à moitié écrit ; sans validateur, il est retéléchargé ;
  - un élément qui n'est plus trouvé, ou qui échoue cette fois (`404`, réseau), reste sur le disque (décision), et les liens des pages réécrites continuent de mener à sa copie locale ;
  - les nombres d'un lancement : « Téléchargées » (nouvelles ou changées), « Inchangées » (nouveau nombre, choix par défaut), « Échecs techniques », « Ignorées / laissées en ligne » ; le volume maximal compte toute la copie, inchangés compris ;
  - un arrêt du moteur pendant une mise à jour reprend comme une copie (section 7.18 ter) ; le banc `crash_site` le vérifie (copie mise à jour comparée à une référence).
- **Programme** (décision : heure et jours propres) : `schedule` d'un projet : `time` (`HH:MM`, heure locale du moteur, mêmes règles que la section 7.11) et `days` (1 à 7 ; vide : une seule fois, à la prochaine occurrence de l'heure, puis le programme s'efface) ; ou `null`, à la main seulement.
  - Le moteur contrôle les projets avec les plages (toutes les 15 s) : un projet dû est lancé ; sa tâche passe par sa file, dont les plages horaires s'appliquent aussi (une file fermée le fait attendre).
  - Lancement manqué (décision) : moteur ou ordinateur arrêté à l'heure dite, le projet est lancé une seule fois au démarrage suivant, même si plusieurs heures ont été manquées.
  - Un projet dont la tâche tourne encore à l'heure dite n'est pas relancé ; l'occurrence est sautée et notée (`lastRun.skipped`).
  - `nextRunAt` : prochain lancement prévu (millisecondes Unix), `null` sans programme.
  - À intervalle (F-47, section 7.23, étape 8.5a, 2026-12-04) : `schedule` `{every}`, en minutes, de 15 à 10 080 (7 jours), à la place de l'heure fixe. Le prochain lancement est compté depuis le dernier, même fait à la main ou sauté ; un projet modifié le garde (dernier lancement plus l'intervalle, s'il est encore à venir). Lancement manqué et occurrence sautée : mêmes règles que l'heure fixe.
  - Nouveaux fichiers seulement (`newOnly`, même étape) : recopié dans la copie (`site_jobs.new_only`) ; un fichier copié par un lancement précédent est gardé sans requête (« inchangé »), même changé sur le site ou effacé du disque depuis ; seuls les fichiers nouveaux sont téléchargés. Les pages sont toujours relues. CLI : `auro project add … --every 2h --new-only`.
- **Flux** (F-47, section 7.23, étape 8.5b, 2026-12-04 ; `kind` `feed`, migration 27) : un projet lit à chaque lancement le flux de `pageUrl` (RSS 2.0, RSS 1.0, Atom ; module `feed`, quick-xml sans DTD ni entité externe, 16 Mio et 2 000 éléments au plus, fuzzing par proptest), hors de la boucle du moteur, par la connexion du projet (réseau public seulement pour un projet créé par jeton).
  - Lecture conditionnelle (`If-None-Match`, sinon `If-Modified-Since`) : `304`, rien de nouveau. Une page web qui annonce un flux (`<link rel="alternate" type="application/rss+xml">`, `atom+xml`, `rdf+xml`) : le premier flux annoncé est lu, et son adresse remplace celle du projet.
  - Un élément se reconnaît à son `guid` (`id` d'Atom, `rdf:about` de RSS 1.0), sinon à son lien, sinon à sa première pièce jointe, sinon à son titre et sa date. Vu une fois, il n'est jamais repris (`feed_items`), même changé ; une autre adresse, ou un flux devenu copie, oublie ce qui a été vu.
  - Premier passage (aucun élément vu) : les `firstItems` plus récents (par date si tous en ont une, sinon dans l'ordre du flux) ; les autres sont notés vus sans être pris. Ensuite, tous les éléments nouveaux, 100 au plus par passage (le reste au passage suivant).
  - Fichiers d'un élément : ses pièces jointes (`enclosure`, `link rel="enclosure"`, `media:content`, sans doublon) que gardent les filtres (extension, expression sur l'adresse, taille annoncée ; toutes sans filtre) ; sans pièce jointe, son lien, seulement s'il passe un filtre d'extension rempli. Chacun devient une tâche ordinaire de la file du projet, dans le sous-dossier au nom du projet sous son dossier, nommée « AAAA-MM-JJ titre.ext » (jour écrit dans le flux, sinon celui du moteur ; extension de l'adresse, sinon du type annoncé, sinon le nom du serveur ; une adresse de page ou de script, `ccdn.php?filename=…ogg` par exemple, cède au type annoncé, essai réel du 2026-12-04 ; « (2) »… pour les suivantes), avec une clé d'idempotence par élément et par fichier : un passage interrompu ne les ajoute pas deux fois. Un ajout refusé laisse l'élément non vu (repris au passage suivant) et l'erreur dans le passage.
  - Garde du réseau local (audit S1 de la porte de la phase 8, décision de l'utilisateur du 2026-12-05 : comme G1, section 7.18 ter) : quand l'adresse du projet est sur le réseau public, un flux annoncé par sa page sur le réseau local n'est pas lu (`ADDRESS_FORBIDDEN`, erreur du passage), et un fichier d'un autre hôte qui désigne le réseau local, écrit tel quel ou résolu, n'est pas pris : le passage le dit (« adresse du réseau local refusée »), et l'élément est noté vu, sans revenir. Au plus 64 hôtes différents vérifiés par lecture ; les fichiers des suivants ne sont pas pris (erreur du passage). Un flux du réseau local (celui d'un NAS) garde l'accès au réseau local ; un projet créé par jeton a déjà la connexion restreinte. Une redirection vers le réseau local n'est pas vue (risque résiduel, `docs/SECURITE.md`).
  - Dernier passage (`feed` du projet) : éléments nouveaux pris, erreur (lecture ou ajout), heure ; une erreur garde les validateurs d'avant. Un flux en cours de lecture n'est pas relancé (`INVALID_STATE`, occurrence sautée).
  - CLI : `auro project add <flux|page> --name Podcast --feed --first 3 -e mp3 --every 1h` ; `auro project run Podcast --wait` attend la fin de la lecture.
- **Données** (migration 20, section 5) : table `projects` (identifiant, nom unique, réglages et filtres, `copy_site`, `max_bytes`, `keep_tree`, `dest_dir`, `queue_id`, `schedule_time`, `schedule_days`, `next_run_at`, `task_id`, `last_run_at`, `last_skipped_at`, `public_only`) ; `site_jobs` reçoit `mode` (`copy` ou `files`), les filtres d'un projet, `keep_tree`, `run` (numéro du lancement) ; `site_items` reçoit `etag`, `last_modified`, `run` (dernier lancement qui l'a vu) et `fetched_run` (dernier qui a écrit ses octets) : un élément vu par le lancement en cours sans être réécrit est inchangé, sans nouvel état (mise en œuvre du 2026-11-27 : la table des éléments n'est pas refaite une deuxième fois). Un élément d'un lancement précédent retrouvé par l'exploration reprend un numéro neuf (comme un lien ignoré devenu à copier) ; une page de fichiers seuls est lue dans `.auro-pages` sous le dossier de la tâche, un fichier changé téléchargé dans `.auro-maj/<lancement>`, tous deux effacés ensuite ; un ancien fichier qui ne peut pas être remplacé (ouvert ailleurs, sous Windows) fait échouer ce seul fichier (`DISK_IO`), la nouvelle version restant dans `.auro-maj`, et la copie continue (audit G5 du 2026-12-01). Aucun secret.
- **Protocole** (choix par défaut) : capacité `projects` ; `project.list` (projets avec `projectId`, réglages, `schedule`, `nextRunAt`, `taskId`, `lastRun` : `at`, `state`, nombres, `skipped`) ; `project.set` (crée sans `projectId`, sinon remplace ; nom en double : `PROJECT_EXISTS`), `project.delete`, `project.run` (rend `taskId` ; projet en cours : `INVALID_STATE`) ; inconnu : `PROJECT_NOT_FOUND` ; notification `project.updated` avec révision, projets dans `sync.snapshot`. Portées (section 6.9) : `project.set` et `project.delete` demandent `admin`, `project.run` `control`, `project.list` `read`. Un projet créé par une connexion à jeton ne lit que le réseau public, comme ses tâches (`public_only`).
- **Interfaces** (décision : boîte « Projets » et CLI, pas Android) :
  - boîte « Liens » : bouton « Enregistrer comme projet… » (nom, programme : heure et jours, « Lancer maintenant ») qui garde la page, les réglages, les filtres, la case de copie, l'arborescence et le dossier de la boîte ;
  - boîte « Projets » (barre d'outils, page distante comprise) : liste (nom, page, programme, prochain lancement, dernier lancement et ses nombres), « Lancer », « Modifier » (rouvre la boîte « Liens » remplie, qui enregistre le projet au lieu d'ajouter), « Supprimer » ;
  - CLI : `auro project list`, `auro project add <page> --name <nom> [mêmes options que links et site] [--copy] [--at HH:MM --days 1-5]` (un nom existant est remplacé avec `--replace`), `auro project run <nom|id> [--wait]`, `auro project remove <nom|id>`.
- **Limites connues** : pas de suppression des fichiers disparus du site (décision) ; une page sans validateur est toujours relue ; pas de mise à jour d'une copie faite hors d'un projet ; pas de projets sur Android.
- Protocole, mise en œuvre (étape C2, 2026-11-27) : `sync.snapshot` porte `projects` ; `site` de `task.get` porte `mode`, `keepTree`, `filters` (`null` pour des fichiers cochés), `run` et `unchanged`, et `site.items` le lancement en cours seulement ; `site` de `task.progress` porte `unchanged` ; capacité `projects`.
- Interfaces, mise en œuvre (étape C3, 2026-11-28) : la boîte « Liens » a un mode projet (« Enregistrer comme projet… », ou « Modifier » et « Nouveau projet… » de la boîte « Projets ») : ses champs d'exploration, ses filtres (extensions, tailles, expression), la case de copie et l'arborescence font le projet, avec une partie « Projet » (nom, proposé d'après l'hôte ; « Lancer à heure fixe », heure et jours ; « Lancer maintenant », coché pour un projet neuf) ; ouverte depuis « Projets », elle retrouve ensuite ses champs d'avant et rouvre « Projets ». Boîte « Projets » (barre d'outils, portée `read`) : nom, page, programme, prochain et dernier lancement (état et nombres de sa copie), boutons « Lancer » (`control`), « Modifier » et « Supprimer » (`admin`) par ligne. La ligne d'une copie de fichiers seuls s'appelle « Fichiers : hôte » (mode lu dans l'avancement, sinon dans le projet de la tâche : l'instantané ne le porte pas) ; « inchangée(s) » s'ajoute à ses nombres ; les Propriétés donnent le projet, le mode, les filtres, le numéro du lancement et « Inchangées ». Raison `FILTERED` : « hors des filtres ». Sous-dossier de la page distante : `subDir` de `project.set`.
- Mise en œuvre : C1. moteur : migration 20, mode `files`, filtres, mise à jour sur place, programme, banc `crash_site` étendu (C1a, faite le 2026-11-27 : copie ; C1b, faite le même jour : `store::projects`, `scheduler::projects`, contrôle des projets dus à chaque tour de la boucle avec l'horloge des plages ; un projet modifié recopie ses réglages et ses filtres dans sa copie avant une mise à jour, et crée une nouvelle copie si sa page ou son mode a changé ; une copie en pause est reprise, une copie annulée ou retirée en fait créer une nouvelle ; un nom de 1 à 100 caractères) ; C2. protocole et CLI (faite le 2026-11-27) ; C3. bureau et page, guide dans les deux langues (faite le 2026-11-28) ; C4. essais réels et essai de l'interface par l'utilisateur (faits le 2026-11-30 sur deb.debian.org : CLI, projet en fichiers seuls puis en copie, mise à jour sur place sans rien retélécharger ; essai de l'interface validé par l'utilisateur sur la variante d'essai, lancement à heure fixe compris ; nom en double refusé ; tableau de la boîte « Projets » mis en forme, seul défaut trouvé).

### 7.19 Interface web distante (phase 6, étape 3, conception du 2026-11-11)

F-39, transports de la section 6.2, menaces de la section 8.1. Les décisions de l'utilisateur du 2026-11-11 sont marquées « décision » ; le reste est un choix par défaut, à revoir à la porte de la phase (revue de sécurité).
- **Serveur** (décision) : `aurod` lui-même, module `remote` du moteur, désactivé par défaut (réglage `remote.enabled`). Il sert la page de l'interface (`ui`, intégrée au binaire), le WebSocket `/ws` (un message JSON-RPC par trame texte, mêmes règles que le canal local) et `POST /rpc` (décision : dès la v1 ; une requête, une réponse, sans notifications).
- **Écoute** (décision) : adresse et port choisis par l'utilisateur (`remote.listen`, défaut `127.0.0.1:7380`). Sur la boucle locale (`127.0.0.1`, `::1`), sans TLS ; toute autre adresse (`0.0.0.0` et `::` compris : toutes celles de la machine) en TLS, jamais sans.
- **Certificat** (décision) : fabriqué par le moteur à la première écoute en TLS (auto-signé, noms `localhost`, nom de la machine et adresse d'écoute), son empreinte SHA-256 montrée par la CLI et le bureau pour la comparer dans le navigateur ; ou fourni par l'utilisateur (certificat et clé PEM, réglages `remote.tlsCert` et `remote.tlsKey`). Décisions de l'utilisateur du 2026-11-11 (étape 3b) : la clé fabriquée est gardée dans un fichier à côté de la base (`remote-key.pem`, lisible par l'utilisateur seul : `0600`, ou sous Windows un descripteur qui n'autorise que lui, sans droit hérité), pas dans le coffre du système, absent d'un serveur sans session graphique ; le certificat fabriqué dure 824 jours (les iPhone refusent plus de 825) et se refait seul 30 jours avant son expiration ou quand un nom voulu manque, l'empreinte changeant alors.
- **Jetons** : `token.create` (nom, portée) rend le jeton une seule fois (32 octets aléatoires) ; la base n'en garde que l'empreinte SHA-256, le nom, la portée et les dates de création et de dernier usage ; `token.list`, `token.revoke` (ferme ses connexions et ses sessions). Portée `read`, `add` ou `control` (décision : jamais `admin`, qui reste au canal local). Les méthodes `token.*` et les réglages `remote.*` ne s'atteignent que par le canal local (décision : aucun jeton ne crée de jeton).
- **Connexion du navigateur** (décision) : le jeton, saisi une fois dans la page, est envoyé à `POST /login`, qui pose un cookie de session `HttpOnly`, `SameSite=Strict`, `Secure` en TLS ; le navigateur ne garde jamais le jeton. Session aléatoire, empreinte seule en base, valable 30 jours en TLS et 12 heures sans TLS (boucle locale seulement : le cookie, en clair, part vers tout port de l'hôte ; audit D13, décision du 2026-11-24), effacée par `POST /logout` ou avec son jeton. Le WebSocket accepte le cookie ou `Authorization: Bearer` ; `POST /rpc` seulement `Authorization` (décision : jamais le cookie, contre le CSRF). Le QR code du bureau porte l'adresse et le jeton dans l'ancre (`#token=…`, jamais envoyée au serveur) ; la page l'échange aussitôt contre une session et l'efface de la barre d'adresse.
- **`Host` et `Origin`** (section 6.2) : `Host` doit nommer ce serveur, avec son port : toute adresse IP écrite en chiffres (décision de l'utilisateur du 2026-11-11, étape 3b : le DNS rebinding passe par un nom, jamais par une adresse), `localhost`, le nom de la machine (et `<nom>.local`) ou un nom ajouté par l'utilisateur (`remote.hosts`) : contre le DNS rebinding. Une requête avec `Origin` doit venir de la même origine ; sans `Origin` (scripts), seulement avec `Authorization`. Aucun CORS. Jetons comparés par empreinte ; au-delà de 10 échecs par minute d'une même adresse, refus (`429`) pendant une minute.
- **SSRF** (décision : pour toute connexion par jeton, même sur la boucle locale) : les adresses de boucle locale, privées, de lien local, non spécifiées et de multidiffusion sont refusées, vérifiées à chaque connexion après la résolution DNS, redirections comprises ; la tâche garde cette restriction pour toute sa vie, reprises comprises. Valent aussi pour les miroirs, `linkscan.*`, `metalink.*`, `media.probe` et l'actualisation de l'adresse. Limites connues : yt-dlp fait ses propres requêtes (seule l'adresse de la page est vérifiée) ; les traqueurs et les pairs des torrents ne sont pas filtrés. Réglage `remote.allowPrivate` (faux) pour les autoriser.
- **Dossiers** (décision) : une tâche ajoutée ou déplacée par jeton n'écrit que sous le dossier des téléchargements du moteur (`downloads.dir`) : chemin résolu, sans `..` ni lien qui en sorte.
- **Fichiers terminés** (décision) : non servis en v1 ; la page distante pilote les téléchargements, les fichiers restent sur la machine du moteur.
- **Page distante** : la page du bureau avec un hôte WebSocket, sans choix de dossier ni ouverture de fichier, zone de notification, démarrage avec la session, presse-papiers ni association ; sans les Options du moteur (`admin`). En-têtes : `Content-Security-Policy` stricte (`default-src 'none'`, scripts, styles et connexions de ce serveur seulement), `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, `X-Content-Type-Options: nosniff`. Décisions de l'utilisateur du 2026-11-11 (étape 3c) : mise en page adaptée aux petits écrans (cartes avec leur bouton Arrêter/Reprendre, boîtes en plein écran) ; sous-dossier facultatif sous le dossier des téléchargements (`subDir`) à la place du choix de dossier ; .torrent et liens magnet, vidéo, analyse de liens et Metalink, historique gardés (fichiers choisis sur l'appareil par le navigateur, export CSV téléchargé) ; préférences (langue) gardées par le navigateur.
- **Gestion** (décision : CLI et bureau) : `auro remote` (activer, couper, état, empreinte) et `auro token` (créer, lister, révoquer) ; rubrique « Accès à distance » des Options du bureau, avec le QR code pour le téléphone.
- Mise en œuvre : 3a. moteur sur la boucle locale (jetons, sessions, WebSocket et `POST /rpc`, `Host` et `Origin`, SSRF, dossiers) et CLI ; 3b. TLS (certificat fabriqué ou fourni), écoute sur le réseau ; 3c. page servie par le moteur et son hôte WebSocket ; 3d. bureau (rubrique, QR code) ; 3e. essais réels (téléphone sur le Wi-Fi), banc `crash_daemon`, fuzzing des lecteurs de requêtes.
- **3a, protections et jetons** (2026-11-11) : `net::reach` (adresses publiques, résolveur filtrant, adresses écrites telles quelles vérifiées à chaque requête et redirection ; le client restreint n'utilise aucun mandataire, qui résoudrait les noms à sa place), `net::Client::restricted` ; colonne `tasks.public_only` (migration 8), prise à chaque exécution, reprises comprises, et pour les vidéos (flux internes ; adresse de la page vérifiée avant yt-dlp) ; un miroir ou une adresse donnés par un jeton restreignent une tâche locale pour toujours ; `Engine::restricted` (poignée d'une connexion à jeton) ; `store::remote` et `remote` (jetons et sessions, empreintes SHA-256) ; méthodes `token.*` ; `rpc::serve_messages` (tout transport, révocation suivie) ; codes `ADDRESS_FORBIDDEN` et `DEST_FORBIDDEN` ; CLI `auro token`. Tests : classement des adresses, client restreint face à un serveur local (aucune requête reçue), jetons et sessions en base, connexion à jeton de bout en bout (refus, dossier, tâche locale restreinte qui échoue en `ADDRESS_FORBIDDEN`, révocation qui ferme la connexion), `remote.allowPrivate`, CLI.
- **3a, écoute** (2026-11-11) : `remote::server` (hyper, HTTP/1.1 ; en-têtes reçus en 10 s ; corps reçu en 10 s pour `/login` (4 Kio au plus) et en 2 min pour `/rpc`, `408` sinon ; 64 connexions à la fois ; `GET /ws` : poignée de main faite ici, `tokio-tungstenite` sur la connexion de hyper, trames texte de 24 Mio au plus, binaire refusé, fermé à l'arrêt de l'écoute ou à la révocation ; `POST /rpc` : `Content-Type: application/json` exigé, notifications écartées, `204` sans réponse ; `POST /login` : `Origin` de même origine et JSON exigés, cookie `auro_session` de 30 jours (12 heures sans TLS depuis le 2026-11-24), distinct du jeton ; `POST /logout`) ; `Host` accepté : l'adresse d'écoute avec son port, et pour la boucle locale `localhost`, `127.0.0.1` et `[::1]` (`421` sinon) ; `Origin` de même origine ou absent (`403` sinon) ; échecs comptés par adresse (`429`) ; en-têtes `nosniff`, `DENY`, `no-referrer`, `no-store`, CSP `default-src 'none'`. `remote::run` (lancé par `aurod`) tient l'écoute selon `remote.enabled` et `remote.listen`, la déplace ou la ferme (connexions comprises) à chaque changement, et refuse une adresse hors de la boucle locale tant que TLS manque (`remote.status`, `error`). CLI `auro remote` (`status`, `enable --listen`, `disable`, `allow-private on|off`). Tests : en-têtes falsifiés (`Host`, port, `Origin`, `null`), jeton absent, faux ou en cookie pour `/rpc`, type de contenu, portée, blocage après 10 échecs, session du navigateur (cookie `HttpOnly` et `SameSite=Strict`, refus sans `Origin` ou d'une autre origine, `/logout`), message binaire, révocation qui ferme les WebSocket, superviseur (ouverture, déplacement, refus hors de la boucle locale, fermeture), CLI.
- **3b, TLS** (2026-11-11) : `remote::tls` : certificat fabriqué (rcgen, ECDSA P-256, usage « serveur », pas une autorité ; noms : `localhost`, nom DNS de la machine et `<nom>.local`, noms et adresses de `remote.hosts`, `127.0.0.1`, `::1`, l'adresse d'écoute, ou pour `0.0.0.0` et `::` celles des interfaces hors adresses locales au lien) ; fichiers `remote-cert.pem` et `remote-key.pem` à côté de la base, écrits sous un nom provisoire, vidés sur disque puis renommés, la clé d'abord (une paire qui ne va pas ensemble après un arrêt est refaite) ; repris tels quels tant qu'ils vont ensemble, portent tous les noms voulus et ont plus de 30 jours devant eux, refaits sinon (fichier abîmé compris). Certificat fourni : chaîne et clé PEM lues à chaque ouverture ; refusé (écoute fermée, `error`) s'il manque, s'il a expiré ou si la clé ne va pas avec lui ; jamais refait par le moteur ; le message d'une clé illisible ne cite jamais son contenu. Serveur : rustls (aws-lc, TLS 1.2 et 1.3, ALPN `http/1.1`) par `tokio-rustls`, négociation comprise dans le délai de 10 s des en-têtes ; cookie de session `Secure` ; `Origin` en `https`. `remote::run` : le port d'abord, puis le certificat (rien n'est fabriqué pour une adresse qui ne s'ouvre pas) ; l'écoute ne repart que si `remote.enabled`, `remote.listen`, `remote.hosts`, `remote.tlsCert` ou `remote.tlsKey` ont vraiment changé, ou à l'échéance du certificat fabriqué (contrôlée au moins chaque jour), connexions fermées alors. `remote.status` : `tls`, `certificate`, `urls`. CLI : `auro remote` (adresses, empreinte, fin de validité, noms), `auro remote hosts <nom>… | --clear`, `auro remote cert --file <cert.pem> --key <clé.pem> | --generated` (chemins rendus absolus). Tests : fabrication, reprise, refait quand un nom manque, à 30 jours, avec une clé d'une autre paire ou un fichier abîmé ; droits de la clé (`0600` ; sous Windows une seule entrée, l'utilisateur, sans héritage) ; certificat fourni (empreinte, expiré, clé d'une autre paire, absent) ; valeurs de `Host` (adresses, ports, noms, formes piégées) ; de bout en bout en TLS sur la boucle locale (le superviseur peut l'imposer aux tests) : `POST /rpc` par un client qui vérifie l'empreinte, refus d'un client qui en attend une autre, client en clair sans réponse, `Origin` en `http` refusée, cookie `Secure`, WebSocket chiffré, nom ajouté (certificat refait, `Host` accepté) puis retiré (certificat repris), certificat fourni puis absent puis fabriqué ; renouvellement à l'échéance pendant que l'écoute tourne ; CLI.
- **3c, page** (2026-11-12) : `remote::page` : les fichiers de `ui/src` intégrés au binaire (`include_bytes!`), servis sans authentification par `GET /` et leur nom, rien d'autre (`404`) ; politique de sécurité de la page : `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self' ws(s)://<Host>; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`. `GET /session` : `{name, scope}` de la session du cookie, ou `401` ; sans `Origin` (un navigateur n'en envoie pas pour un `GET` de même origine ; le cookie `SameSite=Strict` ne part pas d'un autre site, et la réponse ne se lit pas d'ailleurs). `ui/src/web.js` (`webHost`) : WebSocket `/ws`, `engine.hello` puis `events.subscribe` (avancement chaque seconde), reconnexion espacée jusqu'à 15 s, page rechargée si la session a expiré, avancement omis page cachée puis état relu ; fichiers choisis sur l'appareil (`.torrent`, Metalink, listes) lus par le navigateur ; export CSV téléchargé ; préférences dans le stockage local du navigateur. Connexion : le jeton de l'ancre (`#token=`, QR code du bureau, étape 3d) est échangé aussitôt contre une session et effacé de l'adresse et de l'historique ; sinon une boîte demande le jeton (le texte collé peut être la ligne ou l'adresse qui le contient ; un texte sans jeton complet n'est pas envoyé, et le dit) ; « Se déconnecter » ferme la session. Ce que montre la page suit la portée de la session (`data-needs` : `read`, `add`, `control`, `admin`) et les services de l'hôte (`app`, `files`, `folders`, `remote`) ; un jeton `add` ne voit que l'ajout. Moteur : `subDir` (section 6.5), désormais pour tout téléchargement, résolu au début de l'ajout (le dossier peut rester vide si l'ajout est ensuite refusé) ; `settings.get` cache les réglages `remote.*` à une connexion à jeton ; `/login` ignore les espaces autour du jeton. Tests : page et politique de sécurité, fichiers absents, `Host` falsifié, `/session` (absente, ouverte, fermée) ; `subDir` (sous-dossiers, `..`, profondeur, nom invalide, destination hors du dossier, lien vers ailleurs sous Linux, lot, lien magnet) ; réglages cachés au jeton ; page : jeton de l'ancre et collé, sous-dossier, portées (`node --test`). Essai de la page validé par l'utilisateur le 2026-11-12 sur un moteur d'essai (jetons `control`, `read` et `add`, petit écran ; écart trouvé par l'audit du 2026-11-19, W2 : avec un jeton `add`, la page s'abonnait aux événements, ce que la portée refuse, et ne pouvait pas rester connectée ; l'essai de ce jeton n'avait donc pas pu aboutir comme noté. Corrigé le 2026-11-23, lot 4 : abonnement selon la portée ; jeton `add` à essayer de nouveau à la porte de la v1) ; reste à l'essayer dans l'application de bureau, qui partage la page, et depuis un vrai téléphone (étape 3e). Restent à l'étape 3e : essai réel depuis un téléphone sur le Wi-Fi (sous Windows, une écoute hors de la boucle locale fait apparaître la fenêtre du pare-feu), délai de négociation essayé face à un client muet.
- **3d, bureau** (2026-11-12, décisions de l'utilisateur du même jour) : rubrique « Accès à distance » des Options (portée `admin` et hôte qui sait faire un QR code : jamais dans la page distante). Case d'activation (`remote.enabled`) ; adresse d'écoute choisie dans une liste : « cet ordinateur seulement » (`127.0.0.1`) et les adresses des interfaces (`addresses` de `remote.status` : nom de l'interface et adresse, IPv4 puis IPv6, hors boucle locale et adresses locales au lien), jamais toutes les interfaces à la fois (une écoute sur `0.0.0.0` réglée par la CLI reste montrée telle quelle), plus le port ; après chaque changement, l'état est relu jusqu'à ce que l'écoute suive les réglages (5 s au plus). Certificat en place : fabriqué ou fourni, empreinte SHA-256 à comparer dans le navigateur de l'appareil, fin de validité ; « Utiliser mon certificat… » (chemins d'un certificat et d'une clé PEM, `remote.tlsCert` et `remote.tlsKey`, relus par le moteur) et « Revenir au certificat d'AuroDownloader ». Appareils : liste des jetons (nom, droits, dernière utilisation), « Ajouter un appareil… » (nom, droits : tout piloter, ajouter seulement ou regarder seulement), « Retirer » (révocation, sessions fermées). À la création, et seulement alors, la boîte montre le QR code de l'adresse de la page avec le jeton dans l'ancre (`https://<adresse>:<port>/#token=auro_…` ; adresses du réseau d'abord, au choix s'il y en a plusieurs ; avertissement si l'écoute est réservée à cet ordinateur ; accès pas encore ouvert : l'adresse qu'aura la page d'après les réglages, même règle que le moteur, sans quoi un appareil ajouté avant l'ouverture n'aurait jamais de QR code, trouvé pendant l'essai) et le jeton à copier ; fermer la boîte les efface de la page. QR code : matrice fabriquée par l'application (`qrcode`, correction moyenne, texte de 512 octets au plus ; commande `qr_code`), dessinée par la page en SVG noir sur blanc avec sa marge de 4 modules, quel que soit le thème. Tests : `addresses` de `remote.status` ; matrice (forme, refus) ; adresse d'écoute lue et écrite (IPv6 entre crochets), lien du QR code relu par la page, adresses du réseau d'abord, tracé, attente de l'écoute, adresse avant l'ouverture (`node --test`). Essai de l'interface validé par l'utilisateur le 2026-11-12 sur la variante d'essai (boucle locale : activation, port, ajout avant et après l'ouverture, QR code lu par un téléphone, retrait) ; trouvé pendant l'essai : le trait des icônes (règle `svg` de la page) épaississait les modules du QR code, rendu illisible.
- **3e, fuzzing et clients lents** (2026-11-12) : `remote::fuzz`. Tests de propriétés des lecteurs de requêtes (2 000 cas chacun) : `Host` n'est accepté que s'il nomme ce serveur, d'après une règle écrite autrement (adresse IPv4 en chiffres, IPv6 entre crochets ou nom connu, au bon port ; une IPv6 sans crochets jamais) ; `Origin` seulement unique et de même origine ; `Authorization` lu seulement après `Bearer` ; le cookie de session seulement sous son nom exact ; `Content-Type` JSON strict ; corps de `/login` (n'importe quels octets, jeton seulement s'il est une chaîne). Le serveur réel face à des requêtes abîmées (page, session, WebSocket, `/rpc`, `/login` avec un faux jeton ; octets remplacés, insérés, répétés, coupure, `Transfer-Encoding`, `Content-Length` démesuré, second `Host` ; 200 cas, `AURO_FUZZ_CASES` pour plus, répartis sur des adresses de 127.0.0.0/8, le blocage valant par adresse) : jamais d'erreur 5xx, de session ouverte, de WebSocket accepté ni de `/rpc` servi, et il sert encore la requête suivante ; la plupart des cas doivent recevoir une réponse (sans quoi le test ne prouverait rien). Clients lents : délai des en-têtes, de la négociation TLS et du corps de `/login` porté par l'écoute (10 s ; 1 s dans les tests, `serve_timed`) ; un client muet est fermé au bout du délai, en clair comme en TLS, des en-têtes envoyés goutte à goutte aussi ; quand 64 muets prennent toutes les places, la connexion suivante est fermée aussitôt, puis servie une fois le délai passé. Relance de l'écoute sur la même adresse (noms, certificat changés ou refaits) : l'écouteur est gardé par le superviseur et partagé avec la tâche qui sert, jamais rendu puis repris ; sous Linux, un test de la CLI lancé avec d'autres avait vu le port pris entre les deux (« Address already in use », trouvé pendant la campagne). Une copie du socket (`try_clone`) ne recevait pas les connexions sous Windows : écarté. Essai réel validé par l'utilisateur le 2026-11-12 : variante d'essai de l'application sous Windows, écoute sur l'adresse Ethernet du PC (port 7391, pare-feu de Windows autorisé pour l'essai puis règles retirées), téléphone Android sur le Wi-Fi de la même box : QR code lu, empreinte du certificat fabriqué comparée dans l'avertissement du navigateur, page entrée d'elle-même, fichier Debian ajouté, arrêté et repris depuis le téléphone, vu sur le PC.

### 7.20 Plugins d'hébergeurs (phase 6, étape 4, conception du 2026-11-12)

F-41. Un plugin apprend au moteur à trouver le lien direct d'un fichier sur la page d'un hébergeur ; le moteur télécharge ensuite lui-même, avec sa reprise et ses contrôles. Décisions de l'utilisateur du 2026-11-12 :

- **Moteur** : WebAssembly interprété par wasmi (prototype de l'étape 4a, section 4.3). Interface en WebAssembly de base (ni WASI ni modèle de composants), messages JSON.
- **Périmètre v1** : hébergeurs seulement (pas d'actions de fin de téléchargement). Windows et Linux ; Android plus tard.
- **Bac à sable** : aucun accès aux fichiers ni au système ; le réseau seulement par le moteur, vers les domaines que le plugin déclare (redirections comprises), réseau public seulement ; limites de calcul, de mémoire, de pile et de nombre de requêtes. Aucun secret de l'utilisateur en v1 : ni cookies, ni mots de passe, ni jetons.
- **Requêtes** : `GET`, et `POST` d'un petit formulaire (64 Kio au plus) ; en-têtes choisis par le plugin parmi `Referer`, `Accept`, `Accept-Language`, `Content-Type`, `X-Requested-With` ; 32 requêtes par résolution, réponses de 8 Mio au plus.
- **Cookies** : ceux que le site pose pendant la résolution (session de l'hébergeur) sont gardés en mémoire par le moteur, renvoyés aux requêtes suivantes du plugin, puis donnés au téléchargement du lien rendu (par le coffre du système, comme ceux de l'extension, section 5.1). Le plugin ne lit jamais leurs valeurs.
- **Format** : un seul fichier `.wasm` ; le manifeste est dans sa section personnalisée `auro-plugin` (JSON) : `id`, `name`, `version`, `author`, `description`, `sites` (domaines des pages prises en charge), `fetch` (domaines que le plugin peut demander), `abi` (1). L'empreinte SHA-256 du fichier couvre tout.
- **Installation** : depuis un fichier choisi par l'utilisateur, jamais d'un catalogue ni d'une mise à jour seule ; manifeste, permissions et empreinte montrés et acceptés ; de nouveau quand une nouvelle version demande plus de sites ou de domaines. Canal local seulement (portée `admin`) : rubrique « Plugins » des Options du bureau, `auro plugin`. La page distante s'en sert à l'ajout, jamais pour en installer.
- **Déclenchement** : « Ajouter » (bureau, CLI, page distante) reconnaît l'adresse d'une page d'un site qu'un plugin activé prend en charge et montre ses liens à choisir, comme pour Metalink ; `task.add` d'une telle page garde le lien s'il est seul. La tâche retient la page : si son lien direct a expiré à la reprise (`403`, `410`), le moteur redemande au plugin un lien neuf, une fois, puis reprend comme « Actualiser l'adresse » (section 7.13).

Conception :

- **Interface d'un plugin (ABI 1)** : exports `memory`, `auro_alloc(taille) -> adresse`, `auro_resolve(adresse, taille) -> (adresse << 32) | taille`. Entrée `{"url": …}`, sortie `{"links": [{"url", "name"?, "size"?, "referer"?}]}` ou `{"error": "…"}`. Imports du module `auro`, et rien d'autre : `fetch(adresse, taille) -> (adresse << 32) | taille` (requête `{"url", "method"?, "headers"?, "form"?}`, réponse `{"status", "url", "headers": {"content-type", "location"}, "body"}` ou `{"error"}`, écrite par l'hôte dans une zone obtenue par `auro_alloc`), `log(adresse, taille)`. Une instance neuve par résolution.
- **Validation à l'installation** : fichier de 8 Mio au plus, WebAssembly valide pour wasmi, imports et exports exactement ceux de l'ABI ; manifeste : `id` de 3 à 64 caractères `[a-z0-9.-]`, 1 à 16 `sites` et 1 à 16 `fetch`, noms de domaine (pas d'adresse IP, pas de joker ; un domaine vaut aussi pour ses sous-domaines), textes de 200 caractères au plus. Fichier gardé sous `plugins/<empreinte>.wasm` à côté de la base, enregistré dans la table `plugins` (migration 10).
- **Exécution** : sur un fil à part (2 résolutions à la fois au plus), 5·10⁹ unités de calcul, 64 Mio de mémoire, 10 000 appels imbriqués, 60 s en tout. Un plugin qui dépasse une limite, s'arrête ou rend une sortie illisible : `PLUGIN_FAILED`, sans effet sur le reste du moteur.
- **Liens rendus** : adresses HTTP(S) seulement, 1 000 au plus ; noms passés par `net::filename::sanitize` ; tâches au réseau public seulement (`publicOnly`), comme celles d'une connexion à jeton ; `Referer` seulement parmi les en-têtes, plus les cookies de la résolution pour l'hôte du lien.
- **4b, moteur et CLI** (2026-11-12) : module `plugins` (`manifest` : lecture de la section du fichier sans le moteur WebAssembly, puis validation ; `runtime` : wasmi, instance neuve, limites, imports `auro.fetch` et `auro.log` seulement ; `fetch` : client propre aux plugins, sans mandataire ni redirection automatique, résolution filtrée au réseau public, redirections suivies par le module vers les domaines déclarés seulement, `303` et `POST` redirigé changés en `GET`, boîte à cookies par résolution, un cookie `Domain` qui ne couvre pas l'hôte refusé, 64 cookies au plus), table `plugins` et colonnes `tasks.plugin_page`, `tasks.plugin_id` (migration 10), fichiers sous `plugins/<empreinte>.wasm` (écrits sous un nom provisoire, vidés, renommés ; empreinte revérifiée à chaque chargement, un fichier modifié est refusé). Ajout : la tâche d'un lien rendu garde le `Referer` (celui du plugin, sinon la page) en clair et les cookies du site par le coffre ; `task.add` d'une page lance son plugin (sauf `plugin: false`, ou des en-têtes, des miroirs, un torrent, une vidéo) ; résolutions gardées 10 minutes pour `plugin.add`. Lien expiré : un superviseur, poignée faible du moteur, écoute les passages en `failed` ; `HTTP_STATUS` avec `403` ou `410` (statut relu dans le détail de l'échec, `net::status_in_detail`) d'une tâche venue d'un plugin : le plugin relit la page, le lien de même nom (ou le seul) remplace l'ancien (en-têtes remplacés en une transaction, nouveaux secrets écrits avant, anciens effacés après ; adresse vérifiée sur le réseau public par « Actualiser l'adresse »), puis la tâche reprend ; une fois, de nouveau 10 minutes plus tard au plus tôt. CLI : `auro plugin install <fichier.wasm>` (manifeste, permissions, empreinte, domaines nouveaux d'une nouvelle version ; installé seulement avec `--yes`), `list`, `remove`, `enable`, `disable`, `resolve <page>`, `add <page> --select`, `auro add --no-plugin`. Tests : plugins d'essai écrits en texte WebAssembly (`testing::plugin_files`) : manifeste et fichiers refusés (import non permis, export manquant ou mal typé, sans manifeste) ; liens vérifiés, noms nettoyés, sorties refusées ; fichier modifié ou absent ; requêtes (domaine non déclaré, redirection hors des domaines, en-tête non permis, méthode, formulaire, réponse trop grande, `file://`), cookies du site rendus au lien de leur domaine seulement ; limites de calcul, de mémoire et de pile ; protocole (installation sur l'empreinte acceptée, portées, jeton `add` qui s'en sert sans voir les cookies, `Referer` en clair et cookie au coffre en base, désactivation, retrait du fichier) ; ajout direct d'une page, `PLUGIN_CHOICE`, `plugin: false`, lien expiré (403) renouvelé puis téléchargement complet vérifié octet par octet ; CLI ; fuzzing du lecteur de manifeste, de la sortie d'un plugin et des `Set-Cookie`.
- **4c, bureau et page** (2026-11-12, décisions de l'utilisateur) : rubrique « Plugins » des Options du bureau (liste, permissions et empreinte de chacun, « Installer un plugin… » : fichier `.wasm` choisi, lu par l'application, montré par `plugin.inspect` avec ses domaines et son empreinte, installé seulement sur « Installer » par `plugin.install` avec cette empreinte ; activer, désactiver, retirer ; absente de la page distante). Dans « Ajouter », bureau et page distante : les adresses qu'un plugin activé prend en charge sont signalées sous le champ (`plugin.match`, sans requête aux sites), avec une case « sans plugin » qui les ajoute telles quelles (`plugin: false`) ; à la validation, chaque page est lue par son plugin (`plugin.resolve`) : un seul lien est ajouté avec le reste, plusieurs (ou aucun) font revenir la boîte avec la liste à cocher et les messages du plugin repliés, comme un Metalink ; `plugin.add` ajoute les liens cochés. Ni empreinte ni miroir pour une page d'hébergeur. Les Propriétés d'une tâche venue d'un plugin montrent sa page et le plugin (`plugin` de `task.get`).
- **4d, plugin d'exemple** (2026-11-12, décisions de l'utilisateur) : `plugins/archive-org`, en Rust (`wasm32-unknown-unknown`, espace de travail Cargo à part, guide de l'auteur dans `plugins/README.md`) : une page `archive.org/details/<élément>` donne les fichiers d'origine de l'élément (métadonnées, vignette, `.torrent` et fichiers réservés écartés), lus par l'interface publique `archive.org/metadata/<élément>`, avec leur taille ; `/download/<élément>/<fichier>` donne ce seul fichier ; un élément retiré (`is_dark`) ou absent est une erreur claire. Le manifeste est rangé dans sa section par la compilation (`#[link_section]`), sans outil après. Module `auro.rs` recopiable (interface version 1) ; une bibliothèque séparée pour les auteurs viendra plus tard. Essai réel sous Windows par la CLI sur un moteur d'essai : installation montrée puis acceptée, résolution d'un dessin animé du domaine public, élément retiré et élément absent refusés. Essai de l'interface (rubrique « Plugins », ajout d'un élément de 22 fichiers et d'un élément d'un seul, Propriétés, « sans plugin ») validé par l'utilisateur sur la variante d'essai le même jour : étape 4 terminée.
- **5, revue de sécurité** (2026-11-12, porte de la phase 6, franchie le même jour, déclarée par l'utilisateur) : rapport dans `docs/SECURITE.md` (modèle de menace, revue point par point de l'interface distante, des plugins et du canal local, risques résiduels). Corrigé, chacun avec son test : tables WebAssembly limitées à 100 000 entrées (une table démesurée, déclarée ou agrandie, faisait allouer des Gio au moteur) ; module à fonction de démarrage refusé (elle s'exécutait à la vérification, avant l'accord) ; canal local vérifié par le client (propriétaire du canal nommé, dossier du socket) ; cookies d'un lien neuf retirés de la tâche si son adresse est refusée ; garde de la table des portées (chaque méthode servie a la sienne) ; 6to4, NAT64 d'usage local et IPv4 traduite jugés sur leur adresse IPv4.

### 7.21 Règles de rangement et commande de fin (phase 7, étape 4, conception du 2026-11-12)

F-32 et F-34. Une règle range le fichier d'une tâche (dossier, nom) et peut lancer une commande quand la tâche est terminée. Décisions de l'utilisateur du 2026-11-12 :

- **Moment** : à la préparation, dès que le nom du fichier est connu et avant la création du `.part` : le fichier naît dans son dossier et sous son nom, rien n'est déplacé à la fin.
- **Dossier choisi** : les règles ne rangent que les tâches ajoutées sans dossier (`destDir` absent : extension, page laissée telle quelle, `auro add --auto`) ; un dossier choisi l'emporte. La CLI garde le dossier courant quand `-o` manque (décision du 2026-11-07) : sans `--auto`, pas de rangement.
- **Critères** : type de fichier (catégories de la page : `compressed`, `documents`, `images`, `music`, `programs`, `video`, `other` ; ou extensions libres), domaine (sous-domaines compris), expression régulière sur l'adresse ou sur le nom. Chacun facultatif, tous doivent correspondre ; une règle sans critère vaut pour toutes les tâches. La première règle activée qui correspond, dans l'ordre, l'emporte, seule.
- **Actions** : dossier (absolu, ou relatif : sous le dossier des téléchargements), modèle de nom à variables, pour HTTP, FTP et vidéos ; les torrents ne reçoivent que le dossier.
- **Commande de fin** (F-34) : une action de la règle ; Windows et Linux seulement. Un programme et sa liste d'arguments, sans shell ; les variables sont remplacées dans chaque argument et données aussi en variables d'environnement `AURO_*`. La tâche attend la commande en `post_processing` (délai propre à la règle, 10 minutes par défaut) ; un code de sortie non nul ou un délai dépassé la met en `failed`, code `POSTPROCESS_FAILED`, fichier gardé, et la relancer relance la commande seule ; un arrêt du moteur pendant la commande la relance au démarrage.
- **Droits** : les règles ne s'écrivent que par le canal local (bureau, CLI : portée `admin`, qu'aucun jeton n'a) ; une connexion à jeton les lit sans leurs commandes. Un dossier de règle libre ou une commande écrits à distance vaudraient une exécution de programme sur la machine.

Conception :

- **Règle** (`rules.list`, `rules.set`) : `ruleId`, `name` (100 caractères au plus), `enabled`, `match` : `categories[]`, `extensions[]` (sans le point, 16 caractères au plus, lettres et chiffres), `domains[]` (noms de domaine, sans adresse IP ni joker), `urlRegex`, `nameRegex` ; `actions` : `folder`, `rename`, `command` (`program`, `args[]`, `timeoutS`). Type : la catégorie du nom est parmi `categories` ou son extension parmi `extensions` (l'un ou l'autre). Expressions : syntaxe de la crate `regex` (temps linéaire, sans retour arrière ; `(?i)` pour ignorer la casse), 1 000 caractères au plus, automate borné. 100 règles au plus, 50 valeurs au plus par liste.
- **Ce qui se compare** : HTTP et FTP : l'adresse de la source principale et son hôte, le nom de la préparation (celui choisi par l'utilisateur, sinon celui du serveur) ; vidéo : l'adresse de la page, le nom tiré du titre ; torrent : le lien magnet (sans hôte : une règle à domaine ne le prend pas), le nom du torrent. Les tâches internes d'une vidéo n'ont pas de règle. Une adresse comparée n'est jamais écrite dans un journal.
- **Dossier** : absolu, ou relatif, parties séparées par `/` (8 au plus, sans `.` ni `..`, chacune un nom valide tel quel) sous le dossier de la tâche à son ajout (le dossier des téléchargements d'alors). Créé s'il manque. Une connexion à jeton n'écrit jamais de règle : le dossier d'une règle vaut aussi pour les tâches qu'elle ajoute.
- **Nom** (`rename`) : modèle de 255 caractères au plus, sans séparateur de dossier ni caractère de contrôle ; variables `{nom}` ou `{name}` (nom sans extension), `{ext}` (extension, sans le point ; `.{ext}` disparaît quand il n'y en a pas), `{hôte}` ou `{host}`, `{date}` (jour de l'ajout, heure locale, `AAAA-MM-JJ`) ; toute autre accolade est refusée à l'écriture. Le résultat passe par `net::filename::sanitize` (il contient le nom du serveur) ; vide, le nom d'origine reste. Un nom choisi par l'utilisateur l'emporte sur le modèle.
- **Tâche ajoutée avec un dossier** : la règle est quand même retenue (sa commande s'exécute), mais ni son dossier ni son modèle de nom ne s'appliquent.
- **Base** : table `rules` (section 5.2 ; colonne `name`, migration 11), `tasks.rule_base` (ajoutée sans dossier : le dossier des téléchargements d'alors, base des dossiers relatifs ; un retéléchargement est rangé de nouveau de la même façon, et revient sous elle si plus aucune règle ne le prend, au lieu de rester dans le dossier de l'ancienne règle (depuis le 2026-11-23, audit S7) ; effacé quand « Déplacer/Renommer » change le dossier), `tasks.rule_id` (règle retenue à la préparation ; une règle retirée ou désactivée depuis ne lance plus sa commande). `rules.set` remplace toute la liste, dans l'ordre ; une règle sans `ruleId` en reçoit un.
- **Commande** : `program` en chemin absolu, jamais un script `.bat` ou `.cmd`, que Windows lancerait par `cmd.exe`, un shell (refusé à l'écriture de la règle, depuis le 2026-11-23, audit P18, décision 9), 64 arguments au plus de 4 Kio chacun, `timeoutS` de 1 à 86 400 ; variables `{chemin}`/`{path}` (fichier final, ou dossier d'un torrent à plusieurs fichiers), `{dossier}`/`{dir}`, `{nom}`/`{name}` (nom du fichier, extension comprise), `{taille}`/`{size}` (octets), `{sha256}` (calculé seulement si un argument le demande, ou repris d'une empreinte SHA-256 vérifiée), `{id}` ; mêmes valeurs dans `AURO_PATH`, `AURO_DIR`, `AURO_NAME`, `AURO_SIZE`, `AURO_SHA256` (si connue), `AURO_TASK_ID`. Lancée sans fenêtre, entrée vide, sorties jetées (rien n'en va aux journaux), dans le dossier du fichier ; arbre de processus tué au délai (`media::process`). Torrent : la commande s'exécute quand les fichiers sont complets et à leur nom, avant le partage.
- **4a, règles : moteur, protocole et CLI** (2026-11-16) : module `rules` (critères, modèle de nom, dossier, validation de tout ce qui vient du protocole ; catégories et extensions recopiées de la page, comparées par un test), `store::rules` (table, `place_task`, rangement enregistré dans la transaction qui enregistre le nom : `save_preparation_placed` pour HTTP, `save_resolution` pour une vidéo, `torrents::save_preparation`), migration 11. Le dossier d'une règle est créé avant de prendre le nom ; un retéléchargement est rangé de nouveau, sous la même base (`rule_base`), sans dossier emboîté. Méthodes `rules.list` et `rules.set` (schémas, corpus de la CLI). CLI : `auro rules` (liste), `rules add` (`--type` : catégories ou extensions, `--domain`, `--url-regex`, `--name-regex`, `--folder`, `--rename`, `--exec` et `--arg`, `--timeout`, `--at`, `--disabled`), `remove`, `enable`, `disable`, `move` (règle désignée par son rang, son identifiant ou son nom) ; `--auto` pour `add`, `get` et `video`. Tests : critères, modèles, dossiers refusés, règles refusées (dont une expression démesurée), première règle activée seule, dossier ou nom choisi qui l'emporte, protocole (HTTP rangé et renommé, dossier absolu, retéléchargement, jeton sans commandes ni écriture), torrent (dossier seulement), vidéo (dossier et nom, flux qui suivent), CLI.
- **4b, commande de fin : moteur** (2026-11-16) : module `postproc` (`finish` à la place de `complete_task` à la fin de chaque sorte de tâche : terminée, ou `post_processing` si la règle a une commande ; `run` : programme lancé sans shell ni fenêtre, entrée et sorties fermées, arbre de processus tué au délai ou à l'arrêt du moteur par `media::process`, `{sha256}` calculé hors de la boucle seulement s'il est demandé), lancée par l'exécution du planificateur après la fin de la tâche, et au démarrage pour une tâche restée `post_processing` ; torrent : `torrent::after_command` (partage ou fin), transition `post_processing` → `seeding`. Les flux internes d'une vidéo n'ont jamais de règle. Tests avec de vrais programmes du système (`cmd.exe`, `/bin/sh`) : variables en arguments et dans l'environnement, code non nul, délai dépassé (arbre tué), relance de la commande seule sans rien retélécharger, règle retirée, arrêt du moteur pendant la commande puis relance au démarrage, torrent (commande avant le partage).
- **4c, bureau et page** (2026-11-17) : rubrique « Règles » des Options (liste dans l'ordre avec le résumé « si… alors… » de la règle choisie ; Nouvelle, Modifier, Monter, Descendre, Activer ou Désactiver, Supprimer ; chaque changement enregistre toute la liste par `rules.set`). Boîte d'une règle : nom, activée ; « Si » : types en cases à cocher, extensions, domaines, expressions sur l'adresse et le nom ; « Alors » : dossier (« Parcourir… » au bureau), modèle de nom, commande (programme, arguments un par ligne, délai), au bureau seulement ; le refus du moteur s'affiche dans la boîte, qui reste ouverte. Page distante : la liste et les résumés seulement, sans commandes ni boutons. La boîte « Ajouter » n'envoyait déjà pas de dossier : les règles s'y appliquent. `POSTPROCESS_FAILED` a son libellé (« commande de fin en échec »). Fonctions de la page testées sans navigateur (`ruleFromFields`, `ruleForSet`, `ruleSummary`, `ruleError`, `moveRule`, `splitList`). Le refus d'un champ s'affiche sans son chemin technique (`rules[0] : actions.folder :`), curseur dans le champ ; une extension se lit avec son point dans le résumé.
- **Essai de l'interface** (2026-11-17, variante d'essai, validé par l'utilisateur) : règles et commande de fin (rangement et nom, refus de `../x`, ordre, désactivation, commande réussie puis en échec, reprise sans retéléchargement, retéléchargement d'une tâche rangée), proxy (adresse refusée, faux proxy, exception), journaux et diagnostic, anglais. Deux défauts d'affichage trouvés et corrigés : le `task.updated` de la préparation ne portait pas `destDir`, et les Propriétés montraient le dossier de l'ajout au lieu de celui de la règle (section 6.5) ; l'avancement d'une tâche dont la commande de fin échoue restait au dernier `task.progress` (64,7 % pour un fichier complet) : la page et Android tiennent `doneBytes` pour complet dès `verifying`, `post_processing`, `seeding` et `completed`.

### 7.22 FTP, FTPS et SFTP (F-08, phase 7, étape 6, conception du 2026-11-17)

Décisions de l'utilisateur du 2026-11-17 :
- **Bibliothèques** : Rust pur, sans bibliothèque C : `suppaftp` (FTP et FTPS) et `russh` avec `russh-sftp` (SFTP), après un prototype mesuré face à de vrais serveurs (comme pour le torrent et les plugins) ; licences vérifiées (section 8.3).
- **Connexions** : des segments comme pour HTTP (reprise, redécoupage, banc de reprise), mais un plafond automatique de 4 connexions, moins si le serveur refuse ; réglable par tâche. FTP reprend par `REST`, SFTP lit à n'importe quelle position.
- **Clé d'un serveur SFTP inconnu** : à la première connexion, la tâche s'arrête et l'application montre l'empreinte de la clé ; acceptée par l'utilisateur, elle est retenue pour ce serveur. Une clé qui change ensuite bloque la tâche (attaque possible), jusqu'à une nouvelle décision de l'utilisateur.
- **FTP sans chiffrement** : avec un mot de passe, le moteur demande d'abord TLS (`AUTH TLS`) ; sans TLS, refus, sauf autorisation explicite pour ce site (« autoriser sans chiffrement »). L'accès anonyme est permis en clair. `ftps://` : TLS implicite. Les certificats se vérifient comme en HTTPS (section 8.1, autorités ajoutées par `--ca-cert` comprises).
- **Authentification SFTP** : mot de passe (coffre du système, comme les identifiants de sites, section 7.14), ou fichier de clé privée choisi par l'utilisateur (chemin retenu, phrase de passe au coffre). Pas d'agent SSH en v1.
- **Proxy** (F-07) : SOCKS5 seulement (commande et données FTP en mode passif, SFTP) ; avec un proxy HTTP, FTP et SFTP vont en direct.
- **Portée en v1** : un fichier par adresse (`ftp://`, `ftps://`, `sftp://`), ni dossier ni liste ; Windows, Linux et Android. Pas de miroirs FTP des Metalink, ni de liens FTP par l'extension ou l'analyse de liens en v1.
- **6a, prototype** (2026-11-17, `experiments/ftp`, mesures dans son `README.md`) : suppaftp 13, russh 0.65 et russh-sftp 3 face à de vrais serveurs (démonstration publique `test.rebex.net` en FTP, FTPS explicite et implicite, SFTP ; FTP anonymes `ftp.gnu.org` et `ftp.acc.umu.se`) et à des serveurs locaux (libunftp, OpenSSH) : fichiers justes partout ; une connexion vaut `curl` (FTP) et le client d'OpenSSH (SFTP) ; 4 connexions : environ 320 Mio/s en FTP et 210 Mio/s en SFTP en local. Enseignements : `EPSV` d'abord (IPv6), puis `PASV` ; `PBSZ 0` et `PROT P` à envoyer en TLS implicite ; refus `421` d'un serveur qui limite les connexions par adresse (3 à Umeå) ; une connexion SSH par segment ; SOCKS5 possible par des connexions ouvertes par le moteur. Licences acceptées. suppaftp 10 et plus demande Rust 1.88 (le projet déclare 1.85).
- **Après le prototype** (décisions de l'utilisateur du 2026-11-17) : suppaftp, russh et russh-sftp retenus pour le moteur ; libunftp et un serveur SFTP russh seulement pour les tests. Version minimale de Rust relevée de 1.85 à 1.88 dans les deux espaces de travail (suppaftp 10 et plus l'exige) ; clippy y propose les conditions `if let … &&`, appliquées.
- **6b, moteur FTP et FTPS** (2026-11-17, module `net::ftp`) : FTP passe derrière les trois appels du transfert (préparation, plage, fichier entier), si bien que les segments, la reprise, le redécoupage, les limites de débit et le banc de reprise de HTTP valent tels quels.
  - **Préparation** : `SIZE` (taille), `MDTM` (date du fichier, le validateur, rangée comme `last_modified`), `FEAT` (`REST STREAM` : segments et reprise). Sans `SIZE` ou sans `REST STREAM` : un seul flux, comme un serveur HTTP sans plages. Le nom vient du chemin, nettoyé comme tout nom (section 8.1).
  - **Plage** : `SIZE` et `MDTM` revus avant chaque plage (un fichier changé : `FILE_CHANGED`, comme `If-Range`), puis `REST` et `RETR` ; le moteur lit les octets de la plage, puis envoie `ABOR`, ou attend la réponse de fin si la plage va jusqu'à la fin du fichier. `REST 0` est envoyé avant une lecture depuis le début : certains serveurs gardent la position d'un `REST` après un `ABOR` (libunftp).
  - **Chemin** : relatif au dossier de connexion (RFC 1738), `%2F` au début pour un chemin absolu ; `;type=i` ignoré ; refusé s'il est vide, finit par `/` (dossier), ou contient un retour à la ligne (injection de commande).
  - **Connexions** : 4 au plus en automatique (moins si le serveur répond `421`, compté comme une surcharge, section 7.3) ; un nombre imposé à la tâche reste permis. Les connexions de commande se réutilisent d'une plage à l'autre : réserve par serveur, identifiant et chemin réseau, 8 au plus, 30 s au repos, vérifiées par `NOOP` avant reprise ; fermées à la fin de leur repos même si plus rien ne passe (depuis le 2026-11-23, audit F8). Une plage abandonnée (redécoupage, arrêt) rend sa connexion après `ABOR`, en tâche de fond ; une nouvelle plage l'attend (10 s au plus) plutôt que d'en ouvrir une de plus, que le serveur compterait encore.
  - **Mode passif** : `EPSV` d'abord, `PASV` si le serveur ne le connaît pas (réponse `500` ou `502`, ou `501` qui nomme `EPSV` ; un `501` sur le chemin de `RETR` ne change pas de mode, audit F10). La connexion de données va toujours à l'hôte de la connexion de commande, au port annoncé : jamais à l'adresse que le serveur donne dans `PASV` (rebond FTP vers le réseau interne).
  - **Chiffrement** : `ftps://` en TLS implicite (`PBSZ 0` et `PROT P` envoyés ensuite) ; `ftp://` avec un mot de passe exige `AUTH TLS` (puis `PBSZ 0`, `PROT P`), sauf « autoriser sans chiffrement » pour le site (`site_logins.allow_plain`, migration 0013) : `AUTH TLS` est alors tenté, puis le moteur passe en clair, et retient pour la session que ce serveur n'a pas TLS. L'accès anonyme reste en clair. Certificats vérifiés comme en HTTPS (`rustls-platform-verifier`, autorités de `--ca-cert` comprises) ; les connexions de données reprennent la session TLS de la commande (exigé par certains serveurs).
  - **Identifiants** : l'en-tête `Authorization` (Basic) de la tâche, où l'ajout range ceux de l'adresse ; sinon ceux de l'adresse (mode `direct`) ; sinon ceux du site (section 7.14) ; sinon `anonymous`. L'autorisation « sans chiffrement » vient toujours du site de l'adresse, même quand l'en-tête de la tâche fournit les identifiants.
  - **Proxy** : seul un SOCKS5 manuel est suivi, commande et données, avec ses exceptions (nom et sous-domaines, `.domaine`, adresse, réseau `adresse/longueur`, `*`) ; `socks5h://` laisse le proxy résoudre. Avec un proxy HTTP ou celui du système : en direct. Limite : le TLS implicite (`ftps://`) ne passe pas par SOCKS5 (la bibliothèque ouvre elle-même cette connexion) ; refusé avec un message qui propose `ftp://`, chiffré par `AUTH TLS`.
  - **Réseau public** (connexions à jeton, section 7.19) : les noms sont résolus et vérifiés par le moteur, `localhost` refusé ; par SOCKS5, résolution locale.
  - **Ouverture des connexions** (depuis le 2026-11-23) : 30 s au plus, poignée de main SOCKS5 comprise ; une connexion de données abandonnée arrête sa tâche (audit F5). Chaque adresse d'un nom est essayée à son tour, en TLS implicite et par SOCKS5 en résolution locale aussi (audit F7). Un proxy SOCKS5 injoignable ou une destination qu'il ne joint pas : échec passager, la tâche réessaie ; un identifiant ou une méthode refusés, ou une réponse illisible : échec définitif, les réglages du proxy sont à corriger (audit F3).
  - **Codes d'erreur** : section 6.8.
  - **Hors de la v1** : miroirs FTP (Metalink), analyse de liens et `task.update` d'une adresse en FTP ; mode actif ; listes de dossiers.
  - **Tests** : serveur libunftp local (`testing::ftp`, anonyme, identifiant, TLS explicite exigé, refus `421` au-delà d'un plafond, pic de connexions mesuré) ; client SOCKS5 (`net::socks`) face au proxy de test.
- **6c, moteur SFTP** (2026-11-17, module `net::sftp`, décisions de l'utilisateur du même jour : une clé acceptée relance seule ses tâches ; seules les clés acceptées dans AuroDownloader comptent, `known_hosts` d'OpenSSH jamais lu ; clé privée dans les identifiants de sites). SFTP passe derrière les mêmes trois appels que FTP.
  - **Clé du serveur** : à chaque nouvelle connexion SSH, son empreinte SHA-256 (`SHA256:…`, comme OpenSSH) est comparée à celle acceptée pour `hôte:port` (table `ssh_host_keys`, migration 0014, chargée au démarrage). Inconnue : connexion arrêtée avant toute identification, tâche en échec `HOST_KEY_UNKNOWN` (empreinte dans `error_detail`), clé gardée en attente en mémoire (256 au plus, la plus ancienne part ; retirée quand la bonne clé revient ou que l'hôte est oublié, audit F6) ; différente : `HOST_KEY_CHANGED`, même chose. `hostkey.list` montre les clés acceptées et en attente ; `hostkey.accept` n'accepte que l'empreinte en attente pour ce serveur (sinon `INVALID_PARAMS` : relancer la tâche pour la revoir, par exemple après un redémarrage), l'enregistre et relance les tâches de ce serveur en échec pour une clé ; `hostkey.remove` l'oublie. Portée `admin` pour les trois (canal local). Une connexion déjà ouverte, vérifiée à son ouverture, peut encore servir 30 s au plus après un changement de clé.
  - **Identifiants** : l'en-tête `Authorization` (Basic) de la tâche, où l'ajout range ceux de l'adresse (`sftp://nom:mot@hôte/…`) ; sinon ceux de l'adresse ; un nom seul dans l'adresse prend le secret du site si c'est le même nom ; sinon ceux du site : mot de passe, ou fichier de clé privée (OpenSSH, PEM PKCS#1 ou PKCS#8, et `.ppk` de PuTTY, que la bibliothèque lit aussi) et sa phrase de passe au coffre. Pas d'agent SSH. Aucun identifiant : `AUTH_REQUIRED`.
  - **Chemin** : absolu (`sftp://hôte/srv/f.iso`) ; `/~/…` relatif au dossier de l'utilisateur. Un dossier est refusé.
  - **Préparation et plages** : `stat` (taille et date de modification, le validateur, rangée comme `last_modified`) ; une plage revoit les deux avant de lire (`FILE_CHANGED` sinon), puis lit à partir de sa position, par requêtes de 256 Kio. Une fin de fichier avant la fin de la plage : `FILE_CHANGED`.
  - **Connexions** : une connexion SSH par segment (prototype 6a : deux fois le débit d'un canal partagé), 4 au plus en automatique ; réutilisées d'une plage à l'autre (réserve par serveur, identifiant et chemin réseau, 8 au plus, 30 s au repos). Une plage abandonnée ferme seulement son fichier : rien n'est à interrompre côté serveur.
  - **Proxy et réseau public** : comme FTP (SOCKS5 seulement, module `net::dial` commun).
  - **Tests** : serveur russh et russh-sftp local (`testing::sftp` : mot de passe, clé publique, clé d'hôte neuve ou remplacée) ; clé privée chiffrée fabriquée par le test.
- **6d, interfaces** (2026-11-17, décisions de l'utilisateur du même jour : clé acceptée dans les Propriétés ; Android sans écran d'identifiants en v1).
  - **Page et bureau** : la boîte « Ajouter » prend `ftp://`, `ftps://` et `sftp://` (le moteur juge l'adresse) ; des miroirs pour une adresse FTP ou SFTP sont refusés avant l'envoi. La boîte « Identifiants d'un site » gagne « Clé privée SSH (SFTP, facultative) », chemin écrit ou choisi par « Parcourir… » (bureau, en partant de `~/.ssh`, sinon du dossier personnel), et la case « FTP : autoriser sans chiffrement » ; la liste marque les identifiants à clé. Une tâche arrêtée par `HOST_KEY_UNKNOWN` ou `HOST_KEY_CHANGED` montre dans ses Propriétés la section « Clé du serveur SSH » : l'empreinte (lue par `hostkey.list`), une explication (avertissement si la clé a changé) et « Accepter la clé… », qui ouvre une confirmation (bouton « Annuler » en premier, avertissement renforcé pour une clé changée) puis appelle `hostkey.accept`. Clé plus en attente (moteur redémarré) : la section dit de relancer la tâche. La rubrique « Identifiants de sites » des Options liste les clés acceptées (empreinte entière au survol), avec « Oublier la clé ». Tout cela demande la portée `admin` (caché pour une connexion à jeton). Libellés des erreurs `HOST_KEY_UNKNOWN` et `HOST_KEY_CHANGED`.
  - **Android** : adresses `ftp`, `ftps` et `sftp` dans la boîte d'ajout, le partage de texte et l'ouverture de liens (filtre d'intention) ; identifiants écrits dans l'adresse, rangés au coffre par le moteur. Les détails d'une tâche arrêtée par une clé montrent l'empreinte et « Accepter la clé… » avec confirmation. Pas d'écran d'identifiants de sites en v1 : ni « sans chiffrement » ni clé privée sous Android.
  - **Essai de l'interface** : validé par l'utilisateur le 2026-11-17 sur la variante d'essai du bureau (clé inconnue de `test.rebex.net` acceptée depuis les Propriétés, tâche relancée seule et finie ; liste des clés et « Oublier la clé » ; FTP chiffré ; miroir refusé ; identifiant à clé privée). Corrigés à cette occasion : « Parcourir… » partait du dossier courant de l'application sans `~/.ssh` ; empreinte coupée dans la liste des clés.
- **6e, essais réels** (faits le 2026-11-17). Par la CLI sous Windows, le 2026-11-17, moteur d'essai : SFTP sur `test.rebex.net` (arrêt `HOST_KEY_UNKNOWN`, `auro hostkey accept`, tâche relancée seule et finie) ; FTP avec `AUTH TLS` et FTPS implicite sur `test.rebex.net` ; FTP anonyme sur `ftp.gnu.org` et, par segments, une archive de 52 Mio sur `ftp.acc.umu.se` (5 s), fichiers identiques à ceux téléchargés en HTTPS. Ces essais ont trouvé des messages coupés par des retours à la ligne parasites (conseils de la CLI, deux messages du moteur), corrigés. SOCKS5, le même jour sous Windows et Linux (test ignoré `real_socks5_rebex`, proxy de test sur la boucle locale) : FTP avec `AUTH TLS` (commande sur le port 21 et données, nom résolu par le proxy) et SFTP (clé acceptée) vers `test.rebex.net` passent entièrement par le proxy ; FTPS implicite refusé avant toute connexion. Android, le même jour sur la tablette (Android 15) : lien `sftp://` ouvert (arrêt sur clé inconnue, empreinte et « Accepter la clé… » dans les détails, confirmation, tâche relancée seule et finie), lien `ftp://` ouvert (`AUTH TLS`) et texte partagé contenant une adresse `ftps://` ; trois fichiers identiques, aucun mot de passe dans les journaux du moteur ni de l'application.

### 7.23 Bibliothèque des téléchargements (phase 8, plan du 2026-12-03)

F-45, F-46 et F-47, sur la suggestion d'un utilisateur intensif : l'historique devient une bibliothèque de ce qui a été téléchargé, où l'on retrouve un fichier des années plus tard. Les décisions de l'utilisateur du 2026-12-03 sont marquées « décision » ; le reste est un choix par défaut, à revoir au début de chaque étape.

- **Adresse d'origine** (décision) : gardée dans la base locale, avec la page source (`Referer` transmis par le navigateur, page d'une vidéo ou d'un plugin). Elle revient sur la décision du 2026-11-08 (l'hôte seul, section 6.5). Jamais dans les journaux ni dans le diagnostic (N-12). Gardée en entier, paramètres compris (décision du même jour : « Retélécharger » en a besoin ; les jetons d'un lien signé expirent). Rendue à toute portée, `read` comprise, comme l'adresse des sources par `task.get` (décision du même jour, qui remplace celle de ne jamais la rendre à `read` : la version 1 figée du protocole rend cette adresse obligatoire dans `task.get`). Le mode « sans historique » (section 8.2) et la durée de conservation (section 5.6, règle 6) viennent avec.
- **Empreinte de chaque fichier** (décision) : SHA-256 calculée à la fin de chaque téléchargement, dans l'état `verifying` (durable, repris au démarrage), en une seule lecture avec l'empreinte demandée s'il y en a une ; une vidéo après sa fusion. Par défaut : un torrent d'un seul fichier aussi ; ni un torrent de plusieurs fichiers ni une copie de site.
- **Fichier déplacé ou effacé hors de l'application** (décision) : l'entrée est marquée « introuvable » quand on la consulte ; « Le retrouver… » laisse choisir le fichier, et ne retient le nouveau chemin qu'après une empreinte identique. Une entrée sans empreinte (faite avant la 0.2.0) se compare par la taille ; l'empreinte du fichier accepté entre alors dans l'entrée, et les doublons et la corbeille portent ensuite sur ce contenu-là (audit B4 de la 0.2.0, décision de l'utilisateur du 2026-12-07).
- **Doublons** : jamais rien d'automatique ni de « fusion » ; signalement à l'ajout (même adresse, ou même nom et même taille, déjà dans la bibliothèque) et vue des groupes de même empreinte, avec ouverture du dossier ou mise à la corbeille sur demande.
- **Recherche** : index plein texte de SQLite (FTS5, compilé dans `libsqlite3-sys` intégré) sur la bibliothèque, et les tâches en cours ; filtres de taille, domaine, date, type et état.

Étapes (plan validé par l'utilisateur le 2026-12-03) :

1. **Catalogue** : migration 22 (adresse, page source, tags, note), protocole et CLI ; mode « sans historique » et durée de conservation. Faite le 2026-12-03 (section 6.5, `history.update`, réglages `history.enabled` et `history.keepDays`, `auro history edit`).
2. **Empreinte de chaque fichier** : fin de téléchargement en `verifying` pour toutes les tâches concernées ; bancs de reprise. Faite le 2026-12-03 (section 7.9, migration 23 ; le contrôle commun des bancs, `testing::Checker`, compare l'empreinte de chaque fichier terminé à celle de la bibliothèque).
3. **Recherche partout et interface** : index, filtres ; bureau et page (champ de recherche de la fenêtre principale, Ctrl+F ; boîte « Bibliothèque » à la place de l'Historique : rouvrir la page source, retélécharger, le retrouver) ; CLI `auro search` ; guide. Décisions de l'utilisateur du 2026-12-03 : une boîte « Bibliothèque » élargie (recherche, filtres, tableau, volet de détails de l'entrée choisie et ses actions), pas une vue de la fenêtre principale ; Ctrl+F : un champ de la barre d'outils filtre la liste pendant la frappe, et un lien ouvre la bibliothèque sur la même recherche ; Android plus tard, dans une étape à part. Découpage : 8.3a moteur et protocole (filtres de taille, de site, de date, de type et d'état ; présence du fichier ; « Le retrouver » vérifié par empreinte ; faite le 2026-12-03, section 6.5), 8.3b boîte « Bibliothèque » (bureau et page ; faite le 2026-12-03 : le bouton « Historique » devient « Bibliothèque » ; recherche et filtres Type, Site, Taille, Fini, État ; nom de chaque entrée en bouton qui la choisit (`aria-pressed`) ; volet « Détails » : Adresse, Page source, Emplacement, SHA-256 ; « Ouvrir », « Afficher dans le dossier », « Ouvrir la page source » (commande `open_page` du bureau, adresses HTTP(S) seulement), « Copier l'adresse », « Retélécharger » (dans son dossier ; une vidéo par sa page, d'après la sorte gardée par l'entrée, `history.kind`, migration 24 ; pas une copie de site), « Le retrouver… » (commande `pick_file`, puis `history.locate`), tags et note ; export CSV avec l'adresse, la page, les tags et la note ; la page distante n'a ni ouverture de fichier ni « Le retrouver… » ; essai de l'interface validé par l'utilisateur le même jour sur la variante d'essai, avec deux retouches demandées : un bouton enfoncé change de couleur, et la confirmation d'une action du volet s'affiche sous ses boutons ; filtres à leur largeur), 8.3c Ctrl+F (écrite le 2026-12-03 : champ « Rechercher (Ctrl+F) » à l'extrémité droite de la barre d'outils, à hauteur de sa première rangée de boutons, le nombre de lignes et le lien dessous (décision de l'utilisateur à l'essai), repère de recherche ; la vue choisie de l'arborescence se filtre pendant la frappe, nom ou dossier, sans casse ni accents (`matchesSearch` de `ui/src/model.js`) ; sous le champ, le nombre de lignes trouvées et le lien « N résultats dans la bibliothèque », qui l'ouvre sur la même recherche ; `history.list` ne comptant pas, la page demande 101 entrées au plus et dit « Plus de 100 résultats » au-delà : rien ne change dans le protocole ; Échap vide le champ, Entrée ou flèche bas va à la première ligne ; dans la bibliothèque ouverte, Ctrl+F va à sa recherche ; le nombre des catégories de l'arborescence ne suit pas la recherche ; essai de l'interface validé par l'utilisateur le même jour sur la variante d'essai ; étape 8.3 terminée).
4. **Déjà téléchargé et doublons** (F-46). Décisions de l'utilisateur du 2026-12-03 : signalement à l'ajout (même adresse déjà dans la bibliothèque : avertissement, « Ajouter quand même » ou « Annuler ») et après la préparation (même nom et même taille : la tâche se met en pause « déjà dans la bibliothèque », continuer ou annuler) ; même règle pour la boîte « Ajouter », l'extension (notification qui propose de continuer) et la CLI (`auro add` et `auro get` refusent sans `--force`) ; les clients qui ne demandent pas la vérification ajoutent comme avant (paramètre facultatif de `task.add`, compatibilité de la version 1) ; doublons (même SHA-256 à un autre chemin : un fichier retéléchargé au même endroit n'est pas le doublon de lui-même, audit B3 de la 0.2.0) : un choix « Doublons » dans les filtres de la bibliothèque, les autres copies dans le volet « Détails », `auro history --duplicates` ; « Mettre à la corbeille… » sur demande et après confirmation, bureau seulement (corbeille du système, crate `trash`). Choix par défaut : seules les entrées terminées comptent ; la pause est une cause `duplicate` de `pause_reason` (table `tasks` refaite pour sa contrainte, comme à la migration 18), « Reprendre » continue sans revérifier ; Android plus tard. Découpage : 8.4a moteur, protocole et CLI (écrite le 2026-12-03 : migration 25, `checkDuplicate` et `ALREADY_DOWNLOADED`, pause `duplicate` et `duplicateOf`, filtres `duplicates` et `sha256` de `history.list`, section 6.5 ; CLI : `auro add` et `auro get` vérifient, sauf `--force` ; `auro history --duplicates` ; `auro video` et les Metalink ne vérifient pas encore) ; 8.4b bureau et page (écrite le 2026-12-04 : « Ajouter » demande la vérification, une adresse refusée reste dans le champ avec la date et l'emplacement du fichier, case « Les télécharger quand même » ; pause « déjà dans la bibliothèque » dans la liste, section « Déjà dans la bibliothèque » des Propriétés (« Le télécharger quand même », « Voir dans la bibliothèque ») ; bibliothèque : case « Doublons seulement », « Autres copies (même empreinte) » sous les détails, « Mettre à la corbeille… » après confirmation (commande `trash_file` du bureau, crate `trash` sous licence MIT, un fichier ordinaire seulement : `files::trashable` ; l'entrée reste, introuvable) ; `data` des erreurs transmis à la page par le bureau et par la page distante ; les autres boîtes d'ajout (vidéo, liens, Metalink, plugins) ne vérifient pas encore ; essai de l'interface validé par l'utilisateur le même jour sur la variante d'essai : pause et Propriétés, « Voir dans la bibliothèque », « Doublons seulement », autres copies, corbeille de Windows, refus puis « Les télécharger quand même ») ; 8.4c extension (écrite le 2026-12-04, décisions de l'utilisateur du même jour : signalée dans la fenêtre de l'icône, sans nouvelle permission ; le téléchargement du navigateur est annulé. Le relais transmet `checkDuplicate` seulement si le message le demande (une extension plus ancienne ajoute comme avant) ; `ALREADY_DOWNLOADED` sans l'entrée (portée `add`) ; l'arrière-plan annule le téléchargement capté, montre « = » sur l'icône et garde l'adresse, sa page et son magasin de cookies (10 au plus, `storage.local`, ni cookies ni en-têtes) ; la fenêtre de l'icône liste « Déjà téléchargés » avec « Télécharger quand même » (nouvelle clé d'idempotence, sans vérification, en-têtes relus) et « Oublier » ; options : « Dernier envoi » le dit ; essais 23 à 27 de `docs/ESSAI-EXTENSION.md`).
5. **Surveillance et flux** (F-47) : intervalle des projets (« toutes les N heures »), « Surveiller cette page » depuis la boîte « Liens » ; flux RSS, Atom et podcasts comme sorte de projet (lecteur sans DTD, fuzzing). Décisions de l'utilisateur du 2026-12-04 : intervalle en minutes ou en heures, 15 minutes au moins ; une page surveillée ne prend que les nouveaux fichiers (un fichier déjà pris n'est jamais redemandé ni retéléchargé, même changé sur le site) ; un flux prend au premier passage ses N derniers éléments (5 par défaut, réglable à l'ajout), puis seulement les nouveaux ; pour chaque élément d'un flux, ses pièces jointes (épisodes de podcast, `media:content`), sinon son lien s'il passe les filtres d'extension, fichiers nommés « date titre.ext ». Choix par défaut : intervalle de 15 minutes à 7 jours, à la place de l'heure fixe (un programme est l'un ou l'autre), compté depuis le dernier lancement, occurrence manquée faite une fois au démarrage comme l'heure fixe ; « Surveiller cette page » enregistre un projet de fichiers seuls « nouveaux seulement » ; Android plus tard. Découpage : 8.5a intervalle et « nouveaux seulement » (moteur, protocole, CLI) ; 8.5b flux (lecteur, sorte de projet, protocole, CLI) ; 8.5c bureau et page, guide. 8.5a écrite le 2026-12-04 (migration 26, `Schedule::Every`, `newOnly`, CLI `--every` et `--new-only`) ; bancs de reprise, d'aurod et des copies de sites verts sous Windows et Linux. Décisions de l'utilisateur pour 8.5b (2026-12-04) : chaque fichier d'un flux est une tâche ordinaire, dans la file du projet (la boîte « Projets » donne le nombre d'éléments nouveaux du dernier passage) ; dans un sous-dossier au nom du projet, sous son dossier ; les filtres d'extension, s'ils sont remplis, limitent aussi les pièces jointes (sans filtre : toutes ; le lien d'un élément sans pièce jointe n'est pris que s'il passe un filtre rempli) ; une page web qui annonce son flux (`<link rel="alternate">`) : le premier flux annoncé est suivi et son adresse gardée dans le projet. 8.5b écrite le 2026-12-04 (migration 27, module `feed`, `kind` et `firstItems` de `project.set`, `feed` du projet, CLI `--feed` et `--first` ; section 7.18 quater, « Flux »). Essai réel de la CLI le même jour, sur un moteur d'essai : page du blog de Rust (flux Atom annoncé suivi, adresse gardée, deuxième passage sans rien de nouveau), Free as in Freedom (épisode le plus récent seul, téléchargé jusqu'au bout), Hacker Public Radio (adresse de script `ccdn.php?filename=…ogg` : extension prise au type annoncé, corrigé). Constat hors de l'étape : HPR redirige chaque requête vers un miroir pris au hasard, aux validateurs différents ; les segments, demandés à l'adresse d'origine, s'arrêtaient en `file_changed`. Décision de l'utilisateur du même jour : les segments d'une exécution vont à l'adresse atteinte (section 7.4, « Redirections »). Décisions de l'utilisateur pour 8.5c (2026-12-04) : un flux s'ajoute par « Nouveau flux… » de la boîte « Projets », dans une boîte à lui (nom, adresse du flux ou de la page qui l'annonce, éléments pris au premier passage, extensions, programme, dossier), que « Modifier » rouvre ; le programme d'un projet est l'un de trois choix exclusifs, « À la main », « À heure fixe » (heure et jours) ou « Toutes les N minutes / heures » (15 minutes à 7 jours) ; un nouveau flux est proposé toutes les heures ; « Surveiller cette page… » de la boîte « Liens » ouvre le mode projet déjà réglé (fichiers seuls, « Nouveaux fichiers seulement » coché, toutes les heures), la case restant modifiable dans tout projet. 8.5c écrite le 2026-12-04 : boîte « Flux » (`feed-dialog`), programme à trois choix dans le mode projet de la boîte « Liens » et dans la boîte « Flux », case « Nouveaux fichiers seulement » (fichiers seuls), « Surveiller cette page… », colonne « Adresse » de la boîte « Projets » (« Flux : … ») et dernière lecture d'un flux ; un projet à intervalle le reste quand on le modifie (il passait à l'heure fixe) ; guide en français et en anglais. Essai de l'interface validé par l'utilisateur le même jour sur la variante d'essai : erreurs de la boîte « Flux », « Modifier » (intervalle gardé), « Lancer » d'un flux réel (Free as in Freedom : épisode lu et téléchargé, nommé « date titre »), « Surveiller cette page… » ; une erreur à la fois gardée, comme dans les autres boîtes (décision de l'utilisateur).
6. **Serveur et NAS** (section 4.6) : archive d'`aurod` et d'`auro` pour Linux x86_64 et aarch64, image Docker, unité `systemd` ; publication de l'image décidée et faite par l'utilisateur. Décisions de l'utilisateur du 2026-12-04 : l'image se règle au premier démarrage par des variables d'environnement (`AURO_LISTEN`, 0.0.0.0:7380 par défaut, et `AURO_HOSTS`), appliquées par la CLI (`auro remote enable`, `auro remote hosts`), sans changement du moteur ; les jetons se créent ensuite par `docker exec … auro token create` ; un coffre chiffré en fichier pour les serveurs sans Secret Service (section 5.1), clé donnée par l'administrateur, moteur refusé si la clé est illisible ou n'est pas celle du coffre, secrets dans un fichier à côté de la base ; l'image lancée sans clé tourne avec les secrets en mémoire et le dit au démarrage ; dépôt : `Dockerfile` et `compose.yaml` d'exemple, image construite par la CI à chaque envoi, sans publication (GHCR plus tard, sur décision de l'utilisateur) ; `--headless` retiré de la section 4.6 (`aurod` en tient lieu) ; unité `systemd` utilisateur, avec `loginctl enable-linger`. Découpage : 8.6a coffre en fichier (moteur, `aurod`, revue dans `docs/SECURITE.md`) ; 8.6b archive Linux et unité `systemd` ; 8.6c image Docker et CI ; guide. Décisions de l'utilisateur du 2026-12-05 (8.6b) : binaires statiques musl ; archive avec `install.sh` en plus du service, des pages de manuel, de la licence et d'une notice ; service aussi dans le `.deb`, désactivé ; clé du coffre par une ligne commentée du service ; après le banc face à aria2, `mimalloc` comme allocateur des seuls binaires musl. Décisions de l'utilisateur du 2026-12-05 (8.6c) : image sur `debian:stable-slim` ; utilisateur réglable par `PUID` et `PGID` ; binaires compilés dans le `Dockerfile` (les mêmes que l'archive), amd64 et arm64 construits par la CI sur leurs machines.

Porte de la phase : usage quotidien de la bibliothèque par l'utilisateur sans perte ; bancs de reprise verts avec l'empreinte de fin ; migration essayée sur une base fabriquée en version 0.1.1 (jamais sur la base réelle). Décisions de l'utilisateur du 2026-12-05 : d'abord la partie vérifiable sans lui (revues de sécurité et d'accessibilité des nouveautés de la phase, constats corrigés ; migration ; bancs de reprise comme à la porte de la phase 7, 1 000 cycles sur 1 Gio pour `crash_resume` et 150 pour les autres, sous Windows et Linux ; banc face à aria2), puis la version 0.2.0 publiée, et l'usage quotidien se juge sur elle, installée par sa mise à jour ; la porte est déclarée ensuite, les corrections vont en 0.2.x. Un essai avec un lecteur d'écran réel des interfaces de la phase vient après, hors de la porte. Partie vérifiable sans l'utilisateur faite le 2026-12-05 : revue de sécurité (`docs/SECURITE.md`, constats S1 à S3 corrigés, commit 36ce84f) et d'accessibilité (`docs/ACCESSIBILITE.md`, aucun défaut) ; migration d'une base fabriquée par la 0.1.1 compilée à son étiquette (tâches, miroir, cookie, torrent, copie de site, projet, file, règle, identifiants, jeton, plage, réglages) : contenu d'avant intact table par table, migrations 22 à 27, bibliothèque en état de marche, base refusée ensuite par la 0.1.1 sans y toucher ; bancs de reprise et banc face à aria2 verts sous Windows et Linux (section 9.1) ; intégration continue verte. Audit de la bibliothèque demandé par l'utilisateur le même jour, la première étiquette `v0.2.0` posée et non publiée (`docs/AUDIT-BIBLIOTHEQUE.md`) : « Retélécharger » s'arrêtait devant sa propre entrée (B1, grave) et un fichier retéléchargé au même endroit passait pour son propre doublon (B3), corrigés avant la publication, la 0.2.0 refaite (décision de l'utilisateur) ; mot de passe écrit dans une adresse HTTP(S) (B2) et « Le retrouver… » par la taille seule (B4) en 0.2.1.

**Recherche à syntaxe** (phase 9, étape 1, conception du 2026-12-14). Les décisions de l'utilisateur du 2026-12-14 sont marquées « décision » ; le reste est un choix par défaut, à revoir avant le code.

- **Portée** (décision) : la même syntaxe dans la recherche de la liste (Ctrl+F, lue par la page) et dans celle de la bibliothèque (lue par le moteur : `history.list`, donc aussi `auro history` et l'interface distante). Deux lecteurs, Rust (`search`, module du moteur) et JavaScript (`ui/src/model.js`), vérifiés par un même jeu d'exemples (fichier JSON commun : texte saisi, termes attendus), comme les types de fichier déjà recopiés. Les fichiers internes d'un torrent ou d'une copie de site ne sont pas cherchés (décision : plus tard, à décider à part).
- **Mots** (décision) : séparés par des espaces, tous exigés (ET), comparés sans casse ni accents (« pdf marine » trouve « Marine_2026.pdf », « deja » trouve « déjà »). `"phrase exacte"` entre guillemets (guillemet fermant manquant : jusqu'à la fin) ; `-mot`, `-"phrase"` ou `-clé:valeur` exclut (un `-` seul est du texte). Sans accents veut dire décomposition canonique (NFD) puis marques retirées, puis minuscules, comme `fold` de la page ; le moteur fait de même par une fonction SQLite `auro_fold`, enregistrée comme `auro_category` (décision du 2026-12-14 : crate `unicode-normalization`, MIT ou Apache-2.0, licences déjà admises, plutôt qu'une table maison).
- **Mots-clés** (décision : `site:`, `tag:`, `type:`, `ext:`, tailles, `depuis:` et `avant:`, `état:`, `doublon`). Un mot-clé s'écrit sans espace autour des deux-points ; il s'écrit aussi sans accent et en anglais (`etat:`, `state:`, `since:`, `before:`, `duplicate`) ; plusieurs valeurs d'un même mot-clé séparées par des virgules valent OU (`ext:iso,img`), deux mots-clés valent ET, comme deux mots, même répétés (`ext:iso ext:img` ne trouve rien ; décision du 2026-12-14 : l'espace vaut toujours ET).
  - `site:exemple.org` : l'hôte ou l'un de ses sous-domaines (comme le filtre `host`).
  - `tag:astronomie` : un tag égal, sans casse ni accents.
  - `type:` : un type de l'application, par son nom (`video`, `music`, `documents`, `compressed`, `images`, `programs`, `other`) ou son libellé français ou anglais sans accents ni casse, au singulier ou au pluriel (`vidéo`, `musique`, `document`, `archive`, `image`, `programme`, `autre`).
  - `ext:iso` : l'extension du nom du fichier, avec ou sans point.
  - Tailles : `>4G`, `>=4G`, `<100M`, `<=100M` ; unités K, M, G, T binaires (1 024), décimales admises (`1.5G` ou `1,5G`), suffixe `o`, `io`, `B` ou `iB` toléré ; sans unité, des octets. Une entrée de taille inconnue est écartée, comme par le filtre actuel.
  - Dates : `depuis:` (à partir de) et `avant:` (strictement avant), en `AAAA`, `AAAA-MM` ou `AAAA-MM-JJ` (début de l'année, du mois ou du jour, heure locale : celle du moteur pour la bibliothèque, celle du navigateur pour la liste), ou en durée `30j` (`d`), `2s` (`w`, semaines), `6m` (mois de 30 jours), `1a` (`y`, 365 jours) comptée depuis maintenant. Date de fin pour la bibliothèque ; pour la liste, date de fin d'une tâche finie, sinon date d'ajout.
  - `état:` : `terminé` (`completed`), `échec` (`failed`), `annulé` (`cancelled`) ; dans la liste aussi `attente` (`queued`, `retry_wait`), `actif` (`active`, `verifying`, `post_processing`), `pause` (`paused`), `partage` (`seeding`).
  - `doublon` : dans la bibliothèque, comme la case « Doublons seulement » (même SHA-256 à un autre chemin, audit B3) ; dans la liste, une tâche en pause « déjà dans la bibliothèque ».
  - `analyse:` (ou `scan:`, section 7.26, depuis le 2026-12-16) : verdict de l'antivirus, `sain` (`clean`), `suspect`, `erreur` (`error`), `aucune` (`none` : jamais analysé ; dans la liste, une analyse en cours compte comme `aucune`), avec leurs pluriels et féminins ; `-analyse:aucune` garde ce qui a été analysé.
- **Jamais d'erreur** (décision) : un mot-clé inconnu (`foo:bar`), sans valeur (`site:`) ou de valeur illisible (`>abc`, `depuis:hier`, `type:inconnu`) est cherché comme du texte, tel qu'écrit.
- **Liste** (décision du 2026-12-14 pour `site:`) : le texte porte sur le nom et le dossier (comme aujourd'hui) ; `site:` porte sur l'hôte de la source préférée, rendu par un nouveau champ facultatif `host` de la tâche (section 6.5 ; ajout sans nouvelle version du protocole) ; `tag:` ne garde aucune tâche (les tâches n'ont pas de tags : le lien « N résultats dans la bibliothèque » reste là pour elles).
- **Bibliothèque et protocole** (décision du 2026-12-14) : nouveau paramètre facultatif `search` de `history.list` (texte à syntaxe, lu par le moteur), en ET avec les autres filtres ; `query` garde son sens (texte tel quel), pour les clients de la version 1. La page et la CLI envoient `search` ; le lien de la liste ouvre la bibliothèque sur le même texte. Le texte porte sur le nom, le chemin, l'hôte, l'adresse, la page, la note et les tags (comme `query`). Requête SQL construite terme par terme, valeurs toujours en paramètres, 32 termes au plus (les suivants ignorés) ; aucune entrée du journal ne cite le texte cherché (N-12).
- **CLI** (choix par défaut) : `auro history <texte>…` lit la syntaxe : les arguments joints par des espaces partent en `search`, lus comme le champ de la page ; une exclusion, une phrase ou une taille s'écrit entre guillemets (`auro history 'rapport -brouillon "mot à mot" >4G'` : le shell lirait `>` et `<`, clap prendrait `-brouillon` pour une option) ou, pour une exclusion, après `--` ; ses options (`--type`, `--site`, `--min-size`, `--since`, `--tag`, `--duplicates`) restent et s'ajoutent en ET. Page de manuel refaite.
- **Aide** (décision) : un exemple dans le champ vide (« ex. : site:debian.org ext:iso >1G depuis:30j ») et un bouton « ? » à côté de chaque champ de recherche (liste et bibliothèque), qui ouvre le guide à la rubrique de la syntaxe (français et anglais) ; nom accessible du bouton : « Aide de la recherche ».
- **État** : écrite le 2026-12-14 (moteur : module `search`, `auro_fold`, `search` de `history.list`, champ `host` ; page : `parseSearch`, recherche de la liste, bibliothèque, exemple et « ? » ; CLI ; guide en français et en anglais) ; un nom de fichier passé à la bibliothèque par « Voir dans la bibliothèque » y va en phrase (`searchPhrase`), pour qu'un nom comme `-a.iso` ne soit pas lu comme une exclusion. Essai de l'interface validé par l'utilisateur le même jour sur la variante d'essai (exemple et « ? » de la liste et de la bibliothèque, mots-clés, exclusion, tailles, tags sans accent, lien vers la bibliothèque, guide ouvert par-dessus et focus rendu au « ? », au clavier) ; un défaut corrigé : un code des tableaux du guide (`-site:exemple.org`) se coupait après le signe moins.
- **Tests** : jeu d'exemples commun (lecteurs Rust et JavaScript) ; `history.list` avec `search` contre une base remplie (chaque mot-clé, exclusion, phrase, accents, OU par virgule, mots-clés inconnus) ; schéma et corpus du protocole ; tests de la page (liste filtrée, bouton « ? » et son nom accessible, axe-core) ; fuzzing des deux lecteurs (texte quelconque : jamais d'échec, au plus 32 termes).

**Statistiques** (phase 9, étape 2, conception du 2026-12-14). Les décisions de l'utilisateur du 2026-12-14 sont marquées « décision » ; le reste est un choix par défaut, à revoir avant le code.

- **Où** (décision) : un bouton « Statistiques… » de la boîte « Bibliothèque » ouvre une boîte à part, par-dessus (bureau et interface distante) ; la CLI a `auro stats`. Pas d'écran Android pour l'instant.
- **Sur quoi** (décision) : les entrées que garde la recherche de la bibliothèque, avec la même syntaxe et les mêmes filtres (vide : toute la bibliothèque) ; `auro stats <recherche>…` de même. Seules les entrées terminées comptent (choix par défaut : les issues ne sont pas un regroupement retenu, et la taille d'un échec n'est que celle annoncée) ; `état:échec` ne donne donc rien.
- **Regroupements** (décision : par mois, par type, par site ; pas par issue), chacun avec le nombre de fichiers et le volume (somme des tailles connues ; une entrée de taille inconnue compte dans le nombre, pas dans le volume), et le total en tête :
  - par mois : mois de fin, heure locale du moteur, les plus récents d'abord ; les 12 mois les plus récents qui ont des entrées, le reste regroupé en une ligne « avant » ;
  - par type : les types de l'application (section 7.21 : vidéo, musique, document, archive, image, programme, autre), du plus gros volume au plus petit ;
  - par site : l'hôte de l'entrée, les 10 plus gros volumes, le reste regroupé en « autres sites », et à part les entrées sans hôte (torrents, entrées anciennes) en « sans site ».
- **Vitesse moyenne** (décision : durée active enregistrée, migration) : le moteur compte le temps qu'une tâche passe à l'état `active` (ni la file, ni les pauses, ni la vérification de l'empreinte, ni la commande de fin ou la fusion d'une vidéo, ni le partage d'un torrent). Migration 31 : `tasks.active_ms` (0 pour une tâche nouvelle, inconnu pour celles d'avant la migration) et `tasks.active_since` (début de la période en cours) ; chaque écriture de `store::tasks` qui fait quitter l'état `active` ajoute la période, dans sa transaction ; un retéléchargement remet le compte à 0. Un arrêt brutal pendant `active` rend la durée inconnue (la fin de la période est perdue ; jamais une durée inventée), constaté au démarrage. `history.active_ms` reçoit la durée à l'écriture de l'entrée (inconnue pour les entrées d'avant). Vitesse moyenne d'un groupe : somme des tailles sur somme des durées, sur ses entrées de taille et de durée connues, hors copies de sites (qui attendent volontairement entre les pages) ; sans aucune, « — ». Rendue pour le total, par mois et par site.
- **Protocole** (choix par défaut) : nouvelle méthode `history.stats` (portée `read`), mêmes filtres que `history.list` (`search`, `query`, `tag`, `after`, `before`, `minSize`, `maxSize`, `host`, `types`, `states`, `duplicates`, `sha256`), sans `limit` ni `cursor` ; elle rend `total`, `months[]` (`month` « AAAA-MM », ou `null` pour « avant »), `types[]` (`type`), `sites[]` (`host`, ou `null` avec `other: true` pour « autres sites », `null` sans `other` pour « sans site ») ; chaque ligne : `count`, `bytes`, `bytesPerSecond` (ou `null` ; absent des types). Ajout sans nouvelle version du protocole.
- **Présentation** (choix par défaut) : trois tableaux titrés (« Par mois », « Par type », « Par site »), en-têtes de colonnes, une barre proportionnelle au volume dans chaque ligne, décorative (le nombre est écrit) ; la recherche appliquée rappelée en haut ; les tailles et vitesses au format de la liste. CLI : les mêmes tableaux en texte, `--json` pour la réponse telle quelle.
- **État** : écrite le 2026-12-14 (moteur : migration 31, durée active dans `store::tasks::change_state_in`, `complete_task_in`, `restart_task`, `store::site::begin_update`, `forget_interrupted_activity` au démarrage du moteur et du mode `direct` ; `store::history::stats`, filtres communs `filter_sql` ; méthode `history.stats` ; CLI `auro stats` ; page : bouton « Statistiques… » et boîte `stats-dialog` ; guide en français et en anglais). Essai de l'interface validé par l'utilisateur le 2026-12-15 sur la variante d'essai (bouton, boîte par-dessus la bibliothèque, trois tableaux, « — » des vitesses inconnues, « Sans site », clavier et focus rendu ; `auro stats` avec et sans recherche) ; corrigés : en-tête « Volume » aligné sur ses nombres, mêmes largeurs de colonnes dans les trois tableaux.
- **Tests** : comptes de `active_ms` à chaque sortie d'`active` (pause, échec, vérification, partage, fin, fusion), retéléchargement, arrêt brutal (durée inconnue, banc de reprise d'`aurod`) ; `history.stats` contre une base remplie (mois, « avant », types, dix sites et « autres », « sans site », taille inconnue, vitesse sans durée, copies de sites écartées, recherche appliquée) ; schéma et corpus du protocole ; migration 31 d'une base remplie ; tests de la page (boîte, tableaux, axe-core) ; CLI.

**Abonnements vidéo** (phase 9, étape 3, conception du 2026-12-15). Les décisions de l'utilisateur du 2026-12-15 sont marquées « décision » ; le reste est un choix par défaut, à revoir avant le code.

- **Principe** (décision : mode « vidéos ») : un projet de flux (section 7.18 quater, « Flux ») prend soit les fichiers joints de ses éléments (mode `files`, celui d'avant, inchangé), soit des vidéos (mode `videos`) : le lien de chaque élément nouveau (`link` de RSS, `link rel="alternate"` d'Atom : la page de la vidéo) est confié à yt-dlp et devient une tâche vidéo ordinaire (section 7.17), dans la file du projet ; les pièces jointes sont ignorées. Un élément sans lien HTTP(S) est noté vu sans rien prendre, et le passage le dit. Windows et Linux seulement : un moteur sans la capacité `media` (Android) refuse le mode `videos` (`INVALID_PARAMS`).
- **Qualité** (décision : plafond par abonnement) : meilleure (`best`, par défaut), 1080, 720 ou 480 lignes au plus, ou son seul (`audio`). Sélecteurs de la boîte « Ajouter une vidéo » (`bv*[height<=H]+ba/b[height<=H]`, `ba`), complétés par un repli (choix par défaut) : sans format sous le plafond, le plus petit disponible (`/wv*+ba/w`), plutôt qu'un échec. Pas d'analyse vidéo par vidéo avant l'ajout : la résolution de la tâche s'en charge.
- **Nom et sous-titres** (décision) : « AAAA-MM-JJ titre.ext », comme les fichiers d'un flux (jour écrit dans le flux, sinon celui du moteur ; titre de l'élément nettoyé ; extension du conteneur choisi à la résolution), donné comme titre de la vidéo (`media_jobs.title`), dans le sous-dossier au nom du projet ; « (2) »… pour les suivantes. Langues de sous-titres facultatives du projet (`fr,en`…), gardées à côté de la vidéo comme avec « Ajouter une vidéo » ; une langue absente donne `SUBTITLES_MISSING` sans faire échouer la vidéo (section 7.17).
- **Filtre** (décision : expression sur le titre) : en mode `videos`, un seul filtre facultatif, une expression cherchée dans le titre de l'élément (même syntaxe que les règles, section 7.21, sans casse) ; sans elle, toutes les vidéos nouvelles sont prises. Un élément écarté par le filtre est noté vu, comme en mode `files`. Les filtres d'extension, d'adresse et de taille ne s'appliquent pas (masqués dans la boîte, refusés par la CLI avec `--video`).
- **Outils absents** (décision : erreur, reprise après) : avant d'ajouter la première vidéo d'un passage, le moteur vérifie yt-dlp, ffmpeg et ffprobe ; s'il en manque un, le passage s'arrête sur l'erreur « outils vidéo manquants » (`TOOLS_MISSING`) et les éléments nouveaux restent non vus, pris au premier passage après l'installation. À l'enregistrement d'un abonnement, la boîte « Flux » propose l'installation des outils, comme « Ajouter une vidéo » (sur accord, section 7.17).
- **Adresse d'une chaîne** (décision : flux annoncé seulement) : rien de propre à un logiciel ; la page qui annonce un flux est suivie comme aujourd'hui (premier flux annoncé). Constat du 2026-12-15 sur une instance PeerTube : la page d'une chaîne (`/c/<nom>`) annonce d'abord les flux de la chaîne (lien de chaque élément : la page de la vidéo, lue par yt-dlp), mais celle d'un compte (`/a/<nom>`) n'annonce que le flux de toute l'instance.
- **Garde contre un flux trop large** (décision : titre montré et plafond) : le titre du flux réellement lu (`title` de RSS, d'Atom) est gardé à chaque lecture réussie et montré dans la boîte « Flux », la boîte « Projets » et `auro project list` (« Blender Video - Videos feed » au lieu du nom de la chaîne attendue) ; en mode `videos`, 10 vidéos au plus par passage (le reste au passage suivant) et `firstItems` de 0 à 10 (5 par défaut). Le guide conseille l'adresse de la chaîne ou l'icône RSS de sa page.
- **Données** (choix par défaut, migration 32) : `projects.feed_mode` (`files` par défaut), `projects.video_quality` (`NULL` : meilleure), `projects.video_subtitles` (langues séparées par des virgules, ou `NULL`), `projects.title_filter`, `projects.feed_title`. Clé d'idempotence par élément (celle du premier fichier d'un élément en mode `files`) : un passage interrompu n'ajoute pas deux fois la même vidéo. Garde du réseau local (audit S1) : l'hôte du lien d'un élément passe la même vérification que celui d'un fichier ; un projet créé par jeton donne des vidéos au réseau public seulement (`public_only`, vérifié à chaque exécution, section 7.19).
- **Protocole** (choix par défaut) : `project.set` reçoit `feedMode` (`files` ou `videos`), `video` (`{quality, subtitles[]}`) et `titleFilter` ; `project.list` les rend, avec `feed.title` ; schémas et corpus de `docs/protocol` ; champs facultatifs, rien ne casse.
- **Interfaces** (décision : boîte « Flux » et CLI, pas Android) : boîte « Flux » : choix « Prendre : fichiers joints / vidéos » ; en mode vidéos, « Qualité » (liste), « Sous-titres » (langues), « Titre contient » (expression), les autres filtres masqués ; ligne « Flux lu : <titre> » après une lecture ; boîte « Projets » : « Vidéos : … » dans la colonne « Adresse » et le titre du flux lu. CLI : `auro project add <flux|page> --name <nom> --feed --video [--quality best|1080|720|480|audio] [--subs fr,en] [--title <expression>] [--first N] [--every 1h]`. Guide en français et en anglais ; pages de manuel.
- **Tests** : passage en mode `videos` sur un flux servi en local et un faux yt-dlp (`testing::tools`) : tâches vidéo créées avec la qualité, le nom, le sous-dossier, les sous-titres ; filtre du titre ; élément sans lien ; plafond de 10 et passage suivant ; premier passage ; outils absents (éléments non vus, repris après installation) ; idempotence après arrêt pendant un passage ; garde du réseau local ; titre du flux gardé ; Android sans `media` ; migration 32 d'une base remplie ; schéma et corpus ; boîte « Flux » (page, axe-core) ; CLI. Bancs : reprise, `aurod`, vidéos.
- **Essai réel** : chaîne PeerTube de vidéos libres (Blender Foundation), premier passage d'une vidéo en 480 lignes au plus, sous Windows et sous Linux ; puis essai de l'interface par l'utilisateur sur la variante d'essai.
- **État** : écrite le 2026-12-15 (moteur : migration 32, `store::projects::VideoFeed` et `VideoQuality` (sélecteurs : `bv*[height<=H]+ba/b[height<=H]/wv*+ba/w`, son seul `ba/w`), `Scheduler::take_feed_videos`, `MAX_VIDEOS_PER_PASS`, `MAX_VIDEO_FIRST`, `feed::video_title`, `valid_languages` commun avec « Ajouter une vidéo », titre du flux dans `save_feed_pass` ; protocole : `feedMode`, `video`, `titleFilter`, `feed.title`, schémas et corpus ; CLI : `--video`, `--quality`, `--subs`, `--title`, mode et titre lu dans `auro project list` ; page : choix « Prendre » de la boîte « Flux », champs `fd-quality`, `fd-subs`, `fd-title`, offre d'installation `fd-tools`, « Flux lu à la dernière lecture », « Vidéos : … » et vidéos nouvelles dans la boîte « Projets » ; guide en français et en anglais, page de manuel). Le premier passage examine les `firstItems` plus récents, filtrés ou non, comme en mode `files` ; un élément refusé par le filtre ou sans lien compte parmi eux. Essai réel le 2026-12-15 par la CLI, sous Windows et sous Linux (WSL), moteur d'essai et outils officiels : `--first 11` refusé (`INVALID_PARAMS`) ; page de la chaîne des développeurs de Blender sur `video.blender.org`, flux du podcast de la chaîne trouvé par la page, `--quality 480 --first 3` et un filtre du titre : une seule vidéo prise parmi les trois plus récentes (celle sous CC BY-SA), nommée « date titre » dans le sous-dossier du projet (`:` du titre remplacé par `_` sous Windows), 12,3 Mio, H.264 en 480 lignes ; second passage : rien de nouveau ; titre du flux montré par `auro project list`. Essai de l'interface validé par l'utilisateur le même jour sur la variante d'essai : boîte « Flux » en mode vidéos (« Extensions » masqué, « Qualité », « Sous-titres », « Titre contient », outils déjà installés sans offre), même chaîne, une seule vidéo prise ; « Vidéos : … » et titre du flux lu dans « Projets » ; réglages gardés à la modification ; 11 vidéos refusées sur le champ.

Plus tard : déplacement selon l'âge (règles), commande ClamAV documentée dans le guide (déjà possible par une règle, F-34), aperçus.

### 7.24 Notifications du moteur (phase 9, étape 4, conception du 2026-12-15)

Le moteur prévient lui-même un service de notification quand un événement choisi arrive : utile surtout pour un moteur sur serveur ou NAS, sans interface ouverte. Les notifications locales des interfaces (Android, presse-papiers du bureau) ne changent pas. Les décisions de l'utilisateur du 2026-12-15 sont marquées « décision » ; le reste est un choix par défaut, à revoir avant le code.

- **Services** (décision : ntfy, Gotify et webhook ; courriel plus tard) : une destination est d'un de ces trois types.
  - `ntfy` : adresse du sujet (`https://ntfy.sh/mon-sujet`, ou un serveur auto-hébergé) ; publication en JSON à la racine du serveur (`{topic, title, message, tags, priority}`, priorité haute pour un échec ou une place manquante) ; jeton facultatif (`Authorization: Bearer`).
  - `gotify` : adresse du serveur ; `POST <serveur>/message` en JSON (`{title, message, priority}`), jeton d'application obligatoire (en-tête `X-Gotify-Key`, jamais dans l'adresse).
  - `webhook` : adresse quelconque ; `POST` d'un JSON documenté (`version` 1, `event`, `title`, `message`, `items[]`, `counts`), schéma dans `docs/protocol/webhook.json` (choix par défaut), pour Home Assistant, n8n ou un script ; jeton facultatif (`Authorization: Bearer`).
- **Événements** (décision : liste courte, choisis par destination) : `completed` (téléchargement terminé, après sa commande de fin s'il en a une), `failed` (échec définitif, après les nouvelles tentatives ; `POSTPROCESS_FAILED` et `CHECKSUM_MISMATCH` compris), `newItems` (passage d'un projet ou d'un flux qui a trouvé du nouveau : nom du projet et nombre), `queueDone` (plus rien à télécharger, avec la condition de l'action de fin, section 7.11 : aucune tâche en file, en cours, en attente d'une nouvelle tentative, en vérification ou en finition, les pauses ne comptent pas ; annoncé une fois par période d'activité, s'il y a eu au moins une fin), `diskFull` (pause faute de place, section 7.6 bis), `suspect` (fichier jugé suspect par l'antivirus, section 7.26, depuis le 2026-12-16 : nom et nom de la menace, champ `threat` du webhook ; message de priorité haute). Par défaut, une nouvelle destination reçoit `failed`, `newItems`, `diskFull` et `suspect` (`suspect` depuis le 2026-12-16 ; les destinations existantes gardent leur liste). Les tâches internes (flux d'une vidéo, fichiers cochés d'une copie de site : `parent_id` non nul) ne comptent jamais, sauf pour `suspect` (un fichier coché suspect est dit, section 7.26) ; une copie de site compte pour une tâche. Précisions de l'écriture : un torrent compte comme terminé à son entrée en partage (`seeding`), la fin du partage n'est pas annoncée ; `newItems` d'un projet de copie de site : les fichiers copiés par ce passage, annoncés à la fin de sa tâche ; `diskFull` n'est dit qu'une fois par tâche, jusqu'à ce qu'elle finisse ; `queueDone` est vérifié à chaque fin, et envoie aussitôt ce qui attendait sans finir la fenêtre de 30 secondes.
- **Contenu** (décision : nom et taille, sans adresse) : nom du fichier (ou de la vidéo, du torrent, de la copie de site), taille, état, nom du projet pour `newItems`, pour `failed`, le code d'erreur, sa cause lisible dans la langue de la destination (textes de la page, `ui/src/i18n.js`, recopiés par le moteur et comparés par un test) et le détail du moteur nettoyé par `logs::scrub_text` (adresses réduites à leur protocole ; chemins, nom de l'utilisateur et jetons masqués), coupé à 200 caractères ; le webhook les reçoit dans des champs séparés (`code`, `cause`, `detail`) (décision de l'utilisateur du 2026-12-15) ; jamais l'adresse du téléchargement, ni un chemin, ni l'hôte. Option « discret » par destination : le type d'événement et des nombres seulement, ni nom, ni cause, ni détail d'un échec (« 3 téléchargements terminés, 1 échec »). Textes dans la langue choisie pour chaque destination (`fr` ou `en` ; à la création, celle de l'interface qui l'écrit, `fr` par défaut) : choix à l'écriture, à la place d'un réglage `notify.language` commun, pour qu'une destination partagée garde la sienne.
- **Rafales** (décision : regroupés) : par destination, les événements arrivés dans les 30 secondes qui suivent le premier sont réunis en un message (« 12 terminés : a, b, c… », 10 noms au plus puis « et N autres ») ; une destination reçoit au plus 30 messages par heure (fenêtre glissante), au-delà les événements s'accumulent et partent en un résumé quand la fenêtre le permet.
- **Envoi** : par un abonné interne aux événements du moteur, hors de la boucle du planificateur : une notification ne retarde jamais un téléchargement. Requêtes par `net::Client` (le proxy s'applique, F-07), délai de 15 secondes, redirections jamais suivies (un jeton ne part que vers l'adresse réglée) (choix par défaut). Le réseau local est permis : l'adresse est choisie par un administrateur, et un service auto-hébergé y est courant. Garde de précaution : une destination écrite par une poignée restreinte (section 7.19) serait marquée `publicOnly`, n'enverrait qu'au réseau public, et une adresse littérale locale y serait refusée (`ADDRESS_FORBIDDEN`) ; aucun jeton distant n'a la portée `admin`, ce cas ne se présente donc pas par le protocole.
- **Échecs** (décision : 3 essais puis abandon) : nouvel essai après 10 secondes, puis 1 minute ; une réponse `4xx` autre que `408` et `429` n'est pas réessayée ; `Retry-After` est suivi jusqu'à 1 minute. Ensuite le message est abandonné. Rien n'est gardé en base : un arrêt du moteur perd les messages en attente. La dernière erreur (code, statut HTTP) et l'heure du dernier envoi réussi de chaque destination sont enregistrées et montrées ; le journal ne nomme que l'identifiant de la destination.
- **Jeton et HTTP en clair** (décision : réseau local seulement) : un jeton part en `http://` seulement vers une adresse du réseau local, reconnue à l'écriture : IP privée, de bouclage ou de lien local (IPv4 et IPv6), nom en `.local`, `.lan`, `.home.arpa` ou nom sans point ; ailleurs, une destination avec jeton exige `https://` (`INVALID_PARAMS`). Sans jeton, `http://` est accepté partout. Un sujet ntfy public fait office de mot de passe : son adresse n'est rendue qu'à la portée `admin`.
- **Secrets** : le jeton va au coffre (`secrets::Vault`), la table n'en garde que la référence, ajoutée à `store::headers::all_secret_refs` ; il ne ressort jamais par le protocole (seulement `hasToken`), ni dans un journal, ni dans le diagnostic.
- **Réglage** (décision : portée `admin`) : canal local seulement (aucun jeton distant n'a la portée `admin`, section 7.19). 10 destinations au plus ; nom de 1 à 100 caractères, unique.
- **Données** (choix par défaut) : migration 33, table `notify_targets` (`id`, `name` unique, `kind` `ntfy`/`gotify`/`webhook`, `url`, `secret_ref`, `events` (liste JSON), `discreet`, `enabled`, `language`, `public_only`, `last_ok_at`, `last_error`, `created_at`, `updated_at`).
- **Protocole** (choix par défaut) : méthodes `notify.list`, `notify.set` (création sans `targetId`, modification avec ; `token` : texte pour le régler, `null` pour l'effacer, absent pour le garder), `notify.remove`, `notify.test` (envoie aussitôt un message d'essai, sans regroupement ni plafond, et rend le résultat : réussi, ou code et statut HTTP) ; toutes de portée `admin` ; destination inconnue : `NOTIFY_NOT_FOUND` (`-32042`) ; schémas et corpus de `docs/protocol`. Pas de notification du protocole : un client relit la liste quand il l'affiche. Le moteur Android sait envoyer (même code), sans écran de réglage.
- **Interfaces** (décision : page et CLI, pas Android) : rubrique « Notifications » des Options du bureau (la page distante ne la montre pas : portée `admin`) : liste des destinations, résumé de celle choisie (service, adresse, événements, dernier envoi ou dernière erreur), « Nouvelle… », « Modifier… », « Envoyer un essai », « Supprimer » ; boîte « Destination des notifications » (nom, service, adresse, jeton en champ masqué, vide pour le garder, « Retirer le jeton enregistré », événements à cocher, langue des messages, « Discrète », « Activée »). CLI : `auro notify` (liste), `auro notify add <ntfy|gotify|webhook> <adresse> --name <nom> [--events failed,new,disk,done,queue] [--token | --token-stdin] [--discreet] [--lang en] [--disabled]` (jeton demandé sans écho, ou lu sur l'entrée standard, jamais en argument), `auro notify edit`, `auro notify remove`, `auro notify test`. Guide en français et en anglais ; pages de manuel.
- **Tests** : faux serveurs locaux de ntfy, Gotify et webhook (formats, en-têtes, jeton) ; chaque événement, tâches internes exclues ; regroupement et plafond sur une horloge réglable ; nouveaux essais, `4xx` non réessayé, `Retry-After`, abandon ; mode discret ; jamais d'adresse ni de chemin dans un message (tâches aux adresses porteuses de jetons) ; jeton en clair refusé vers Internet, accepté en local ; jeton au coffre, compté par `all_secret_refs`, absent du protocole et des journaux ; redirection non suivie ; migration 33 ; schémas, corpus et schéma du webhook ; portée `admin` ; rubrique (page, axe-core) ; CLI. Bancs : reprise et `aurod`.
- **Essai réel** : ntfy.sh (sujet d'essai au nom aléatoire) et un Gotify local sous WSL, depuis la CLI, sous Windows et sous Linux ; puis essai de l'interface par l'utilisateur sur la variante d'essai, avec son téléphone abonné au sujet ntfy.
- **État** : écrite le 2026-12-15 (moteur : migration 33, `store::notify`, `notify` (abonné `notify::run` lancé par `Engine::start`, regroupement `notify::batch`, textes `notify::message`, envoi `notify::deliver` par `net::Client::post_json` sans redirection), commandes `Engine::set_notify`, `delete_notify`, `test_notify` ; protocole : `notify.*`, `NOTIFY_NOT_FOUND`, schémas et `docs/protocol/webhook.json`, corpus de la CLI et de la page ; CLI `auro notify` ; page : rubrique « Notifications » ; guide et pages de manuel). Essais réels faits le 2026-12-15 en ligne de commande, sous Windows et sous Linux : ntfy.sh (sujet d'essai au nom aléatoire) et un Gotify 3.2.0 local (publication officielle, empreinte vérifiée) ; essai, regroupement d'une fin et d'un échec avec « Plus rien à télécharger », cause lisible et détail, mode discret, refus d'un Gotify sans jeton et d'un jeton en `http://` vers Internet, conformes. Essai de l'interface validé par l'utilisateur le même jour sur la variante d'essai, avec son téléphone abonné au sujet ntfy et la page du Gotify local : rubrique, boîte, essais, messages regroupés, jeton gardé et jamais réaffiché, mode discret, suppression. Défaut trouvé et corrigé : l'erreur du moteur, précédée de « demande invalide : », n'était pas reconnue par la page, ni liée à son champ (`notifyError` de `ui/src/model.js`). Constat de l'essai : la protection bancaire d'un antivirus coupe Internet aux programmes autres que le navigateur ; l'envoi échoue alors en `NET_UNREACHABLE`, montré dans la rubrique.
- **Sécurité** : `docs/SECURITE.md` reçoit la sortie de données vers un service choisi (portée `admin`, contenu sans adresse, jeton au coffre).

### 7.25 Contenu des archives sans extraction (phase 9, étape 5, conception du 2026-12-15)

Montrer ce que contient une archive, sans rien extraire ni écrire, avant son téléchargement quand le format le permet, et après sur le disque. L'extraction (F-33) reste à part. Les décisions de l'utilisateur du 2026-12-15 sont marquées « décision » ; le reste est un choix par défaut, à revoir avant le code.

- **Moment** (décision : avant et après) : avant le téléchargement, à partir de l'adresse, par quelques lectures par plage de la fin (ou du début) du fichier distant ; après, depuis le fichier terminé d'une tâche ou d'une entrée de la bibliothèque, lu sur le disque. Rien n'est gardé en base (décision : lecture à la demande, pas d'index du contenu ni de recherche `contient:` dans cette étape).
- **Formats** (décision : ZIP, 7z, RAR, TAR) : le format se reconnaît à ses octets, jamais à l'extension.
  - ZIP (ZIP64 compris, et les formats qui en sont faits : `.jar`, `.apk`, `.docx`…) : fin du répertoire central, puis répertoire central. Avant le téléchargement : les derniers 64 Kio (fin du répertoire et commentaire), puis le répertoire central (et le localisateur ZIP64), en 3 requêtes au plus.
  - 7z : en-tête de départ (32 premiers octets : place et taille de l'en-tête de fin), puis cet en-tête ; un en-tête compressé (le cas courant) est décompressé en mémoire (LZMA ou LZMA2 d'un seul codeur, ou sans compression, sinon `ARCHIVE_UNSUPPORTED` ; précision de l'écriture : 7-Zip n'en emploie pas d'autre pour l'en-tête). Avant le téléchargement : 3 requêtes au plus (début, en-tête de fin, en-tête compressé s'il n'est pas dans la fin lue). En-tête chiffré : « liste protégée par mot de passe », sans entrée.
  - RAR (versions 4 et 5) et TAR (décision : après le téléchargement seulement) : ces formats n'ont pas de liste rangée en un seul endroit (un en-tête devant chaque fichier). Avant le téléchargement, leurs premiers octets sont reconnus et la réponse est `ARCHIVE_AFTER_DOWNLOAD` (« le contenu sera visible après le téléchargement »). RAR : en-têtes seulement, par notre lecteur, d'en-tête en en-tête sur le disque ; rien n'est décompressé, aucun code de RARLAB n'est repris (la licence de son décompresseur n'est pas libre ; la description du format, publiée, suffit à lire les noms). En-têtes RAR 5 chiffrés : « liste protégée par mot de passe ».
  - TAR (décision : `.tar`, `.tar.gz`, `.tar.xz`, `.tar.bz2`, `.tar.zst`, et leurs formes courtes `.tgz`, `.txz`, `.tbz2`) : lu en flux du début à la fin, décompressé en mémoire, rien n'est écrit ; formats ustar, GNU (noms longs) et pax. Un `.gz`, `.xz`, `.bz2` ou `.zst` qui ne contient pas de TAR montre une seule entrée (nom d'origine du `gzip` s'il est donné, sinon le nom du fichier sans l'extension) ; sa taille décompressée se compte en lisant le flux, dans la même limite de temps (précision de l'écriture : la taille annoncée par `gzip` n'est juste qu'à 4 Gio près).
  - Archive en plusieurs volumes (`.part1.rar`, `.z01` et `.zip`, `.7z.001`) (décision : liste du volume seul) : ce que ce volume décrit, avec l'alerte « archive en plusieurs volumes : liste incomplète ». Un volume sans début reconnaissable : `ARCHIVE_UNSUPPORTED`.
- **Lecteurs** (choix par défaut) : écrits par le projet pour les structures (répertoire central ZIP, en-têtes 7z, RAR 4 et 5, TAR), passés au fuzzing (proptest, comme Metalink et les flux) ; décompresseurs pris dans des crates en Rust pur (gzip : `flate2`, déjà présent ; LZMA, LZMA2 et xz, bzip2, zstd : crates à choisir, licence vérifiée avant l'ajout et notée en section 8.3), compilables pour Android. Aucun programme externe.
- **Ce qui est montré** : pour chaque entrée, le chemin (noms ZIP en UTF-8 selon leur drapeau, sinon page de code 437 ; 7z en UTF-16 ; RAR 5 en UTF-8 ; TAR en UTF-8, octets invalides remplacés ; caractères de contrôle remplacés), dossier ou fichier, taille, taille compressée quand le format la donne par fichier, date de modification, chiffré ou non ; en tête, le format, le nombre d'entrées, la taille totale décompressée et celle de l'archive.
- **Alertes** (décision : les quatre) :
  - *programmes* : fichiers dont l'extension est dans la liste des exécutables que l'application refuse d'ouvrir (section 8.1, `files::EXECUTABLE` du bureau, recopiée par le moteur et comparée par un test) ;
  - *chemins dangereux* : chemin absolu, lettre de lecteur, chemin UNC, composant `..`, ou lien symbolique (ou lien physique d'un TAR) : ce qui sortirait du dossier, ou y écrirait ailleurs, à l'extraction ;
  - *bombe de décompression* (décision : taux et place libre) : taille décompressée totale de plus de 100 fois celle de l'archive, ou plus grande que la place libre du dossier de destination (avant le téléchargement : celui qui serait choisi, sinon le dossier des téléchargements ; après : celui du fichier), ou un fichier de plus de 1 000 fois sa taille compressée (ZIP et RAR, où elle est donnée par fichier ; 7z : par bloc) ; une taille inconnue ne déclenche rien ;
  - *fichiers chiffrés* : nombre de fichiers protégés par mot de passe (le nom reste lisible dans un ZIP et un RAR) ;
  - et, sans être demandées : *liste incomplète* (plusieurs volumes, limite atteinte).
- **Limites** (décision : 10 000 entrées, 16 Mio) : au-delà de 10 000 entrées, la liste est coupée ; le nombre total est donné quand le format l'annonce (ZIP, 7z) ou que la lecture va jusqu'au bout (RAR, TAR : les entrées suivantes sont comptées sans être gardées). Avant le téléchargement : au plus 16 Mio lus par plage, en 3 requêtes au plus ; au-delà, `ARCHIVE_AFTER_DOWNLOAD`. En-tête 7z : 16 Mio compressé, 64 Mio décompressé au plus (choix par défaut). Après le téléchargement : un TAR compressé est lu en 2 minutes au plus (au-delà, la liste lue est rendue, marquée incomplète) ; 2 lectures d'archive à la fois dans le moteur, une troisième attend (choix par défaut).
- **Réseau** : par `net::Client` (proxy, F-07) : `probe`, puis `get_range_as` (HTTP, HTTPS, FTP, FTPS, SFTP, avec les identifiants du site, section 7.14) ; serveur sans plages ou fichier changé entre deux lectures : `ARCHIVE_AFTER_DOWNLOAD`. En-têtes de la page (`Referer`, `User-Agent`, `Cookie`) comme `media.probe`, gardés en mémoire le temps de la lecture. Une poignée restreinte (section 7.19) ne lit que le réseau public (`Client::restricted`). Pas de plugin : une page d'hébergeur n'est pas une archive.
- **Protocole** (choix par défaut) : méthode `archive.list`, une des trois sources : `url` (et `headers`, `destination` pour l'alerte de place libre) : portée `add`, comme `media.probe` ; `taskId` (tâche terminée ou en partage ; `fileIndex` pour un fichier d'un torrent) ou `historyId` (fichier présent) : portée `read`. Réponse : `format` (`zip`, `7z`, `rar`, `tar`, `gzip`, `xz`, `bzip2`, `zstd`), `archiveSize`, `entryCount` (`null` si inconnu), `totalSize` (`null` si inconnue), `entries[]` (`path`, `dir`, `size`, `packedSize`, `modified`, `encrypted`, `link`, `executable`, `unsafePath`), `truncated`, `listEncrypted`, `multiVolume`, `alerts` (`executables`, `unsafePaths`, `encrypted` : nombres ; `bomb` : `null` ou sa raison `ratio`, `entryRatio`, `freeSpace`). Erreurs : `ARCHIVE_UNSUPPORTED` (`-32043`, pas une archive reconnue, ou méthode de compression de l'en-tête inconnue), `ARCHIVE_DAMAGED` (`-32044`, structure invalide), `ARCHIVE_AFTER_DOWNLOAD` (`-32045`), `FILE_MISSING` (fichier absent du disque), `TASK_NOT_FOUND`, erreurs réseau habituelles. Schémas et corpus de `docs/protocol` ; capacité `archive`.
- **Interfaces** (décision : page, extension, Android, et CLI) :
  - page (bureau et accès à distance) : bouton « Voir le contenu » de la boîte « Ajouter » (une seule adresse) ; section « Contenu de l'archive » des Propriétés d'une tâche terminée dont le fichier porte une extension d'archive, avec « Afficher le contenu » ; « Voir le contenu » dans la Bibliothèque. Une boîte « Contenu de l'archive » montre les alertes en tête, puis le tableau (Nom, Taille, Date), triable, avec un champ de filtre ; lecture en cours annoncée (zone `aria-live` créée d'avance, docs/ACCESSIBILITE.md) ;
  - extension : entrée « Voir le contenu de l'archive » du menu contextuel d'un lien, qui ouvre une page de l'extension (même liste, alertes, bouton « Télécharger avec AuroDownloader ») ; message `archive` du relais, avec les en-têtes de la page comme `probe` ;
  - Android : « Voir le contenu » dans l'écran d'ajout (une adresse) et dans les détails d'une tâche terminée, écran de liste avec les alertes (pas de tri ni de filtre en v1) ;
  - CLI : `auro archive <adresse|fichier|id>` (`--json`, `--all` sans la coupe d'affichage à 200 lignes) ; un fichier local est lu par la bibliothèque, sans moteur, comme le mode `direct`.
  - Guide en français et en anglais ; pages de manuel.
- **Tests** : archives fabriquées dans les tests (ZIP, ZIP64, 7z en-tête simple, compressé et chiffré, RAR 4 et 5 écrits à la main en octets, TAR ustar, GNU et pax, et leurs formes compressées), servies par le serveur de test avec et sans plages ; nombre de requêtes et d'octets lus avant le téléchargement ; chaque alerte (y compris noms hostiles : `../`, `C:\`, `\\serveur`, liens) ; limites (10 000 entrées, 16 Mio, temps) ; fuzzing de chaque lecteur (structures abîmées, tailles absurdes, boucles d'en-têtes) sans panique ni allocation démesurée ; schémas et corpus ; portées ; page (axe-core, `live.test.js`) ; extension ; Android (test instrumenté de l'écran). Bancs : `aurod` (méthode nouvelle du protocole).
- **Essai réel** : avant le téléchargement, sur des archives publiques libres (ZIP et 7z de projets libres, sources `.tar.xz` d'un noyau Linux en après-coup) ; depuis la CLI sous Windows et sous Linux, puis par l'utilisateur sur la variante d'essai (page), dans un navigateur d'essai (extension) et sur la tablette (Android, avec son accord pour l'installation).
- **Sécurité** : `docs/SECURITE.md` reçoit les lecteurs de formats hostiles (fuzzing, limites de mémoire et de temps, rien d'écrit sur le disque) et la lecture par plage d'adresses données par un client (portée `add`, réseau public pour une poignée restreinte).
- **Page (lot 9.5b, décisions de l'utilisateur du 2026-12-15)** :
  - *accès* (décision : les trois prévus, plus le menu contextuel et les fichiers d'un torrent) : bouton « Voir le contenu » de la boîte « Ajouter » (une seule adresse HTTP(S), FTP(S) ou SFTP dans le champ ; le dossier de la boîte, celui des téléchargements, est celui que le moteur prend par défaut pour l'alerte de place libre ; la boîte n'a pas d'en-têtes à transmettre) ; entrée « Contenu de l'archive… » du menu contextuel de la liste (une tâche terminée ou en partage) ; section « Contenu de l'archive » des Propriétés avec « Afficher le contenu » ; bouton « Contenu » sur chaque fichier d'archive du tableau « Fichiers du torrent » des Propriétés (`fileIndex`) ; bouton « Voir le contenu » de la fiche d'une entrée de la Bibliothèque (fichier présent) ;
  - *fichiers proposés* (décision : extensions d'archive) : l'action ne se montre que pour un nom en `.zip`, `.7z`, `.rar`, `.tar`, `.tgz`, `.txz`, `.tbz2`, `.tbz`, `.tzst`, `.gz`, `.xz`, `.bz2`, `.zst`, `.jar`, `.apk`, `.cbz`, `.cbr` (casse ignorée ; le moteur juge ensuite le format à ses octets) ; dans « Ajouter », le bouton reste offert pour toute adresse (le nom n'est pas toujours dans l'adresse) ;
  - *forme* (décision : tableau à plat) : une boîte « Contenu de l'archive » : en tête le nom du fichier, le format, le nombre d'entrées, la taille décompressée et celle de l'archive ; puis les alertes (programmes, chemins dangereux et liens, fichiers chiffrés, bombe avec sa raison, liste protégée par mot de passe, plusieurs volumes, liste coupée) ; puis un tableau d'une ligne par entrée, chemin complet, colonnes Nom, Taille, Date, triables (`aria-sort`), marques « programme », « chemin dangereux », « lien », « chiffré » dans la cellule du nom, dossiers terminés par `/` sans taille ; champ de filtre (texte du chemin, sans casse ni accents, comme la recherche de la liste) ;
  - *longues listes* (décision : par 500) : les 500 premières lignes après filtre et tri, puis « Afficher plus » (500 de plus), comme la Bibliothèque ; filtre et tri portent sur toutes les entrées reçues (10 000 au plus, demandées en une fois) ;
  - choix par défaut : lecture en cours puis résultat annoncés par une zone `aria-live` créée d'avance dans la boîte ; `ARCHIVE_AFTER_DOWNLOAD` montré comme un message dans la boîte (« Le contenu sera visible après le téléchargement »), pas comme une erreur ; erreurs du moteur (`ARCHIVE_UNSUPPORTED`, `ARCHIVE_DAMAGED`, `FILE_MISSING`, réseau) traduites par `ERRORS` d'`i18n.js` ; à distance, éléments marqués `data-needs` (`add` pour une adresse, `read` sinon) ; fonctions pures dans `model.js` (`isArchiveName`, filtre, tri, coupe par 500, texte des alertes) et leurs tests ; aucune commande nouvelle du bureau (tout passe par le moteur) ; guide en français et en anglais ; tests axe-core de la boîte et `live.test.js` (clavier, focus rendu à l'élément d'origine).
- **Extension et Android (lot 9.5c, décisions de l'utilisateur du 2026-12-16)** :
  - *extension, liens proposés* (décision : extensions d'archive) : entrée « Voir le contenu de l'archive » du menu contextuel d'un lien dont le chemin se termine par une des 17 extensions de la page (`targetUrlPatterns`, paramètres après `?` admis, minuscules et majuscules ; liste recopiée de `ui/src/model.js` et comparée par un test, comme les catégories de `decide.js`) ; un lien sans nom de fichier visible n'a pas l'entrée ;
  - *extension, page* (décision : comme sur le bureau) : une page de l'extension, `archive.html`, ouverte dans un nouvel onglet à côté de celui du lien : nom, résumé, alertes, tableau Nom, Taille, Date triable (`aria-sort`), filtre par nom (sans casse ni accents), 500 lignes puis « Afficher plus », marques dans la cellule du nom, mêmes textes que la page (fonctions pures recopiées de `model.js` et comparées par un test) ; bouton « Télécharger avec AuroDownloader », qui suit le chemin du menu « Télécharger avec AuroDownloader » (page d'origine, cookies du conteneur ou de la navigation privée de l'onglet du lien, clé d'idempotence neuve à chaque clic), offert aussi après « Le contenu sera visible après le téléchargement » ; AuroDownloader injoignable : message de la fenêtre de l'icône ; navigation privée (choix par défaut) : sous Firefox, la page s'ouvre dans la fenêtre privée du lien ; sous Chrome et Edge, qui ouvriraient la page de l'extension dans une fenêtre ordinaire (extension en mode `spanning`), l'entrée ne montre qu'un message « non disponible en navigation privée » : jamais l'adresse d'un lien privé dans une fenêtre ordinaire (décision de l'utilisateur du 2026-12-16 : boîte d'alerte du navigateur ouverte dans l'onglet privé par le script de contenu, et « ! » sur l'icône ; pas de permission `notifications`, que Firefox, qui n'en a pas besoin, ferait accepter à la mise à jour) ;
  - *extension, message* (décision : 2 000 entrées, total affiché) : message `archive` du relais (`{"type": "archive", "url", "headers"}`, en-têtes de la page comme `probe` : `Referer`, `User-Agent`, `Cookie`, gardés en mémoire le temps de la lecture), `archive.list` avec `url` et `limit` 2 000 (portée `add`) ; le relais retire encore des entrées à la fin si la réponse dépasse 1 Mio (limite du navigateur, `MAX_OUTGOING`), et la page montre « liste coupée » avec le nombre total quand il est connu (« tout voir après le téléchargement, dans l'application ») ;
  - *Android, accès* : bouton « Voir le contenu » de la boîte d'ajout (une seule adresse dans le champ), des détails d'une tâche terminée (ou en partage) dont le nom porte une extension d'archive, et de chaque fichier d'archive reçu de la liste « Fichiers du torrent » (`fileIndex`) ; écran « Contenu de l'archive » : résumé, alertes, puis une liste paresseuse (`LazyColumn`) de toutes les entrées reçues (10 000 au plus), chemin, taille, date et marques, sans tri ni filtre en v1 ; retour par la flèche et le geste du système ; textes en français et en anglais ; contrôlé par l'Accessibility Test Framework (test instrumenté) ;
  - *Android, destinations documents* (décision : lire le document) : pour une tâche copiée vers un document (section 7.5 bis), le moteur lit l'archive par le document (`DocumentHost::open_read`, déjà utilisé pour relire son SHA-256), sans copie, depuis la tâche ou l'entrée de la bibliothèque (qui garde l'adresse du document) ; document disparu ou illisible : `FILE_MISSING` ; fournisseur en ligne (Drive, Nextcloud…, décision de l'utilisateur du 2026-12-16 : stockage de l'appareil seulement, comme la relecture) : `ARCHIVE_UNSUPPORTED`, « document en ligne : contenu lisible seulement pour un fichier sur l'appareil », rien n'est retéléchargé du nuage ; banc `crash_export` inchangé (lecture seule) ; test du moteur sur le faux hôte `FolderHost` et test instrumenté sur le fournisseur de documents d'essai `EssaiDocuments` (précision de l'écriture du lot 3, 2026-12-16 : `NativeEngine.openDocument` n'ouvre que le stockage de l'appareil, `com.android.externalstorage.documents` ; le fournisseur d'essai en est un autre, et le test y vérifie donc le refus « document en ligne », sans requête au serveur ; la lecture réelle d'un document se vérifie sur la tablette) ;
  - choix par défaut : pas de bibliothèque sous Android (pas d'accès de ce côté) ; tests `node --test` de l'extension (page, menu, découpe du relais côté extension), axe-core de `archive.html`, tests du relais (`limit` et découpe à 1 Mio), corpus de l'extension (`docs/protocol/corpus`) ; essais réels : Firefox, Chrome et Edge par l'utilisateur dans un navigateur d'essai (`docs/ESSAI-EXTENSION.md`, essais nouveaux), Android sur la tablette avec son accord pour l'installation.
- **Après l'essai réel de l'extension (2026-12-16, décision de l'utilisateur)** : NVDA ne relit pas l'`aria-sort` d'un en-tête quand le focus reste sur son bouton « Trier par … », ni dans la page de l'extension ni dans la boîte de l'application ; le sens du tri se dit donc aussi dans la ligne du compte, zone polie créée d'avance et visible de tous (« 315 entrée(s), triées par Taille, ordre décroissant. », « … correspondent au filtre, triées par … »), dans la page et dans l'extension ; rien tant qu'aucune colonne n'est triée (ordre de l'archive).
- **Précisions de l'écriture (lot 9.5a, 2026-12-15)** : un fichier distant de 128 Kio au plus se lit en entier d'une requête, et toute sorte d'archive s'y lit alors ; ZIP : répertoire central pris juste avant sa fin (un ZIP précédé d'un programme se lit aussi), 64 Mio au plus sur le disque ; TAR reconnu à sa somme de contrôle (anciens TAR sans `ustar` compris) ; décompresseurs LZMA et xz bornés à 256 Mio de mémoire, dictionnaire d'un en-tête 7z borné par sa taille décompressée ; les deux taux de la bombe ne jouent qu'à partir de 256 Mio décompressés (de petits fichiers très répétitifs, à des taux de 1 000 et plus, ne menacent rien) ; heures MS-DOS (ZIP sans date étendue, RAR 4), sans fuseau, converties depuis le fuseau de la machine du moteur ; caractères de contrôle et de sens d'écriture des noms remplacés par U+FFFD (un nom écrit à l'envers ne cache pas un `.exe`) ; paramètre `limit` d'`archive.list` (une réponse plus courte pour le relais de l'extension) ; `destination` ignorée pour une connexion à jeton ; un premier volume 7z (`.7z.001`) : `ARCHIVE_UNSUPPORTED` (l'en-tête est dans le dernier). Après l'essai réel : un nom RAR 4 sépare toujours ses dossiers par `\`, rendu `/` quel que soit le système qui l'a fait (comme libarchive) ; un nom RAR 4 sans forme Unicode se lit en page OEM (437) s'il vient de MS-DOS ou de Windows, sinon en UTF-8 s'il est valide (archives faites sous Unix), sinon en Latin-1 ; la taille totale ne compte que les fichiers ordinaires (un lien TAR, sans taille, ne la rend plus inconnue).
- **État** : lot 9.5a écrit le 2026-12-15 (moteur : module `archive`, lecteurs `zip`, `sevenz`, `rar`, `tar`, lecture par plage `archive::remote`, `Engine::list_archive` ; protocole : `archive.list`, erreurs `-32043` à `-32045`, capacité `archive`, schéma et corpus de la CLI ; CLI : `auro archive` ; pages de manuel ; guide). Essai réel de la CLI le 2026-12-15 sous Windows et Linux : ZIP (Python embarqué, 7-Zip), 7z (7-Zip, 1 256 entrées), TAR en gzip, xz, bzip2 et zstd (GNU hello, busybox, zstd, 7-Zip), RAR 4 et 5 de l'essai de libarchive (Unicode, liens, chiffrés, liste chiffrée, volumes) ; fichiers de la machine sans moteur, adresses avant le téléchargement (ZIP et 7z identiques au fichier, les autres `ARCHIVE_AFTER_DOWNLOAD`) et tâche terminée par un moteur d'essai ; noms identiques à bsdtar 3.7.7 (ou aux noms attendus par libarchive), tailles identiques à Python, mêmes listes sous les deux systèmes. Trois défauts trouvés et corrigés (précisions ci-dessus : séparateur et noms RAR 4, total d'un TAR à liens). Lot 9.5b (page) écrit le 2026-12-15 : boîte « Contenu de l'archive » et ses cinq accès, guide en français et en anglais, corpus de la page, `docs/ACCESSIBILITE.md`. Essai de l'interface par l'utilisateur le 2026-12-16 sur la variante d'essai, conforme : menu, Propriétés, Bibliothèque (fichier introuvable compris), « Ajouter » (serveur sans plages : « visible après le téléchargement », comme prévu ; sources 7z de 7-Zip, 1 256 entrées, lues par plages), alertes (programmes, lien, liste chiffrée d'un RAR), noms Unicode d'un RAR, tri, filtre, « Afficher plus », retour du focus ; NVDA conforme. Lot 1 de 9.5c (moteur et relais) écrit le 2026-12-16 : lecture d'une archive copiée vers un document, message `archive` du relais. Lot 2 (extension) écrit le 2026-12-16 : `archive.js` (règles recopiées de la page, comparées par les tests), page `archive.html` et `archive-page.js`, entrée du menu (68 motifs : 17 extensions, minuscules et majuscules, avec ou sans paramètres), demandes gardées par l'arrière-plan sous une clé, boîte d'alerte en navigation privée sous Chrome et Edge. Essais 34 à 42 de `docs/ESSAI-EXTENSION.md` faits par l'utilisateur le 2026-12-16 sous Edge (variante d'essai : moteur, relais, base et application d'essai), conformes après une correction : NVDA n'annonçait pas le sens du tri, ni dans l'extension ni dans l'application (le premier essai de la boîte, la veille, l'avait cru annoncé) ; il se dit depuis dans la ligne du compte (précision ci-dessus), vérifié avec NVDA dans les deux ; la page de l'extension en fenêtre privée de Firefox (essai 40) reste à essayer. Lot 3 (Android) écrit le 2026-12-16 : `ui/Archive.kt` (`ArchiveScreen`, `ArchiveSource`, `isArchiveName` et `archiveAddress` recopiés de la page, extensions comparées par `extension/tests/archive.test.cjs`), boutons « Voir le contenu » de la boîte d'ajout (qui revient avec son adresse), des détails et des fichiers d'un torrent, `AuroApp.listArchive`, textes en français et en anglais (ceux de la page), refus d'un fournisseur en ligne montré par son propre texte ; tests instrumentés `AccessibilityTest.contenuDUneArchive` (ATF, avant et après le téléchargement) et `DocumentsTest.lArchiveDUnDocumentEnLigneNEstPasLue` ; corpus d'Android. Essai réel d'Android fait le 2026-12-16 sur la tablette (version de débogage installée avec l'accord de l'utilisateur à la place de la 0.2.5, réinstallée ensuite), conforme : boîte d'ajout (ZIP de Node.js, 3 149 entrées lues par plages ; la boîte revient avec son adresse), détails d'un `.tar.gz` téléchargé (315 entrées), archive 7z copiée vers un dossier de la carte SD (destination document) et lue par le document (1 256 entrées), TalkBack (focus en haut des détails au retour, comme les autres écrans : accepté). Reste l'essai 40 sous Firefox.

### 7.26 Analyse antivirus des fichiers téléchargés (phase 9, étape 6, conception du 2026-12-16)

Faire analyser chaque fichier fini par un antivirus de la machine et garder son verdict, sain ou suspect, avec la tâche et dans la bibliothèque ; chercher en plus, sur demande, l'empreinte d'un fichier sur VirusTotal. Rien ne part vers un service sans un geste de l'utilisateur (aucune télémétrie, N-08). La commande de fin d'une règle (section 7.21) reste à part et garde son rôle. Les décisions de l'utilisateur du 2026-12-16 sont marquées « décision » ; le reste est un choix par défaut, à revoir avant le code.

- **Moment** (décision : chaque fichier fini, réglage global) : réglage « Analyser chaque fichier téléchargé », désactivé par défaut. Une fois actif, chaque fichier est analysé quand il a pris son nom final et son SHA-256 (section 7.23), avant la commande de fin de sa règle, avant le partage d'un torrent, avant la copie vers une destination document (section 7.5 bis ; Android n'a pas d'antivirus, voir plus bas). La tâche attend en `post_processing`, état durable : un arrêt du moteur pendant l'analyse la relance au démarrage (`postproc`, comme une commande de fin).
- **Tâches analysées** (décision : toutes sauf les copies de sites) : HTTP, FTP, FTPS, SFTP, Metalink, éléments de flux : le fichier ; torrent : ses fichiers choisis, en une analyse de son dossier (ou du fichier seul) ; vidéo : le fichier final (pas les flux internes ; ni ses sous-titres, décision du 2026-12-16 au lot 1) ; copie de site (section 7.18 ter) : pas ses pages, mais ses fichiers cochés (tâches internes du site), chacun à sa fin.
- **Antivirus** (décision : Defender, ClamAV ou un autre programme) :
  - `defender` (Windows) : `MpCmdRun.exe -Scan -ScanType 3 -File <chemin>`, programme cherché dans `%ProgramFiles%\Windows Defender`, sinon la version la plus récente de `%ProgramData%\Microsoft\Windows Defender\Platform\*` ; code 0 : sain, 2 : suspect, autre : erreur. Defender garde sa propre mise en quarantaine (pas de `-DisableRemediation`) : un fichier qu'il retire devient introuvable, et la tâche est marquée suspecte. Un antivirus tiers qui remplace Defender le rend inutilisable : erreur, et l'utilisateur choisit `custom` ;
  - `clamav` (Windows et Linux) : `clamdscan --fdpass --no-summary <chemin>` si le démon répond, sinon `clamscan --no-summary <chemin>` (plus lent : la base se charge à chaque fois) ; programmes cherchés dans le `PATH`, et sous Windows dans `%ProgramFiles%\ClamAV` ; code 0 : sain, 1 : suspect, autre : erreur ;
  - `custom` : programme et arguments donnés par l'utilisateur, sans shell, `{chemin}` remplacé par le chemin (comme une commande de fin, section 7.21) ; code 0 : sain, 1 : suspect, autre : erreur ;
  - délai de 10 minutes par défaut (réglable, de 1 minute à 2 heures) ; dépassé, l'arbre des processus est tué (`media::process`) et l'analyse est en erreur ; sorties lues (64 Kio au plus) pour le seul nom de la menace (Defender : ligne `Threat`, ClamAV : `… FOUND`), coupé à 200 caractères, sans chemin.
- **Verdict** (décisions : suspect marqué ; erreur sans échec) : état d'analyse de la tâche et de l'entrée de la bibliothèque : aucun (analyse non demandée), `pending`, `clean`, `suspect` (avec le nom de la menace quand l'antivirus le donne), `error` (avec la raison : `SCAN_UNAVAILABLE`, antivirus absent ou inutilisable ; `SCAN_FAILED`, code inattendu ; `SCAN_TIMEOUT`), avec l'heure et l'antivirus. Un fichier suspect : la tâche finit (`completed`), marquée « suspect » dans la liste, les Propriétés et la bibliothèque ; l'application ne l'ouvre jamais (elle montre son dossier, comme pour un programme, section 8.1) ; un torrent suspect ne part pas en partage (choix par défaut : ne pas redistribuer un fichier jugé dangereux). Une erreur d'analyse : la tâche finit, avec l'état `error` et sa raison ; « Analyser » la relance à la demande.
- **À la demande** (décision : « Analyser », bureau seulement) : bouton « Analyser » dans les Propriétés d'une tâche terminée et dans la bibliothèque (fichier présent), commande `auro scan run` ; possible même quand l'analyse de chaque fichier est désactivée, si un antivirus est réglé. Le fichier n'est pas touché ; le verdict remplace le précédent.
- **VirusTotal** (décision : bouton, empreinte seule) : « Chercher sur VirusTotal » dans les Propriétés et la bibliothèque : le moteur envoie le SHA-256 déjà calculé (`GET https://www.virustotal.com/api/v3/files/<sha256>`, en-tête `x-apikey`), jamais le fichier ni son nom ; clé d'API de l'utilisateur, au coffre (référence comptée par `all_secret_refs`), jamais rendue par le protocole ; résultat montré (nombres de moteurs : malveillant, suspect, sain, non détecté ; date de la dernière analyse ; lien vers la page du fichier), pas gardé en base (choix par défaut) ; empreinte inconnue de VirusTotal : « inconnue », sans envoi du fichier ; limite de la clé gratuite (`429`) : message. Requête par `net::Client` (proxy, F-07).
- **Android** (décision) : rien en v1 (pas d'antivirus en ligne de commande) ; le bouton VirusTotal y viendra plus tard.
- **Réglages et protocole** (choix par défaut) : réglages `scan.enabled`, `scan.antivirus` (`defender`, `clamav`, `custom`), `scan.program`, `scan.args`, `scan.timeoutSeconds`, clé VirusTotal ; méthodes `scan.get` et `scan.set` (portée `admin`, canal local seulement, comme les règles : un jeton ne fait jamais lancer un programme de son choix), `scan.run` (`taskId` ou `historyId`, portée `control`), `scan.virustotal` (`taskId` ou `historyId`, portée `control`, voir les précisions du lot 2 ; refusé sans clé : `SCAN_NO_KEY`) ; champ `scan` des tâches et de la bibliothèque (`state`, `detail`, `at`, `antivirus`) ; événement `suspect` des notifications (section 7.24 ; reçu par défaut par une nouvelle destination) et du webhook ; mot-clé `analyse:` de la recherche (`sain`, `suspect`, `erreur`, `aucune`) ; schémas, corpus. Données : migration 34, colonnes d'analyse de `tasks` et de `history`.
- **Interfaces** (choix par défaut) : page : rubrique « Antivirus » des Options (choix, programme et arguments pour `custom`, délai, « Essayer » sur un fichier d'essai EICAR écrit par le moteur dans un dossier temporaire, clé VirusTotal), marque « suspect » dans la liste et la bibliothèque, section « Analyse » des Propriétés avec « Analyser » et « Chercher sur VirusTotal » ; CLI `auro scan` (réglages, `run`, `virustotal`, `--key-stdin`) ; guide en français et en anglais ; pages de manuel.
- **Interfaces, décisions du 2026-12-16 (lot 3)** :
  - onglet « Antivirus » des Options du bureau (portée `admin`, absent de la page distante, comme « Notifications ») : antivirus, programme et arguments (`custom`), délai, « Analyser chaque fichier téléchargé », clé VirusTotal (champ masqué, vide pour la garder, « Retirer la clé enregistrée ») ;
  - « Essayer » analyse un petit fichier sain écrit par le moteur dans un dossier temporaire à côté de la base, puis effacé : il prouve que l'antivirus se lance et répond « sain », sans alerte d'une protection en temps réel (pas de fichier EICAR) ; méthode `scan.test` (portée `admin`), avec les valeurs du formulaire (mêmes contrôles que `scan.set`) sans les enregistrer ;
  - un fichier suspect : l'état « Suspect » remplace « Terminé » dans la colonne d'état de la liste et de la bibliothèque (texte, avec une pastille), filtre `analyse:suspect` ;
  - ouverture d'un fichier suspect (double-clic, « Ouvrir ») : refusée avec le message « Fichier jugé suspect par l'antivirus : AuroDownloader ne l'ouvre pas » et « Ouvrir le dossier » ; aucun moyen de forcer depuis l'application ; la commande d'ouverture du bureau demande aussi au moteur le verdict du chemin (méthode `scan.verdict`, `path`, portée `admin`) et refuse un fichier suspect, quelle que soit la page.
- **Précisions de l'écriture (lot 3, 2026-12-16)** : « Suspect » remplace « Terminé » (et « Partage ») dans `stateText`, « Analyse antivirus en cours » remplace « Finition » pendant une analyse ; « Analyser » de la page reste en anglais « Analyse » (texte déjà traduit ainsi). `scan.verdict` : le verdict le plus récent qui couvre le chemin l'emporte (un fichier retéléchargé puis jugé sain se rouvre ; sans nouvelle analyse, l'ancien verdict suspect reste) ; à égalité, suspect. La commande `open_file` du bureau refuse aussi quand le moteur ne répond pas. `auro scan test` (CLI) essaie l'antivirus enregistré. Les textes des erreurs de VirusTotal sont ceux de la page (`VIRUSTOTAL_ERRORS` de `model.js`).
- **Journaux et secrets** : jamais le chemin, le nom du fichier ni les sorties de l'antivirus dans un journal (seulement l'identifiant de la tâche, le verdict, la raison d'une erreur) ; jamais la clé VirusTotal.
- **Tests** : faux antivirus (programme de `testing::tools` qui rend 0, 1, 2, un autre code, se fige, écrit une menace) ; arrêt du moteur pendant une analyse (reprise) ; ordre avec la commande de fin, le partage d'un torrent, la copie vers un document ; tâches de chaque sorte, flux internes exclus, copies de sites non analysées, fichiers cochés analysés ; Defender et ClamAV réels en essai ignoré (fichier EICAR) ; faux serveur VirusTotal (clé, `404`, `429`) ; clé au coffre, absente du protocole et des journaux ; migration 34 ; schémas et corpus ; portées ; page (axe-core) ; CLI. Bancs : reprise, `aurod`, torrents, vidéos, copies de sites.
- **Précisions de l'écriture (lot 1, 2026-12-16)** : l'analyse est la première étape de `postproc::run`, avant la commande de fin ; elle est due quand le réglage est actif (`enabled` et un antivirus), que la tâche n'est ni une copie de site ni une tâche interne, et qu'elle n'a pas de verdict (ou `pending`, analyse coupée par un arrêt). Un verdict déjà rendu n'est pas refait quand une commande de fin en échec est relancée ; un retéléchargement l'efface. Chemin analysé : celui du fichier final, et pour un torrent à plusieurs fichiers son dossier, en une analyse (`clamscan` avec `--recursive` ; `clamdscan` et Defender descendent d'eux-mêmes). Vidéo : le fichier final seulement, pas ses sous-titres gardés à côté (fichiers texte ; décision de l'utilisateur du 2026-12-16, qui remplace la conception). `clamdscan` qui ne rend ni 0 ni 1 (démon absent) : `clamscan`. Un antivirus `custom` ne donne pas de nom de menace. Défauts : délai de 600 s, de 60 à 7 200 ; 2 analyses à la demande à la fois, hors de la boucle du planificateur, arrêtées avec le moteur ; à la demande, une tâche copiée vers un document (section 7.5 bis) est refusée. `defender` n'est accepté que sous Windows, aucun antivirus sous Android. Le verdict d'une tâche s'écrit aussi dans ses entrées terminées de la bibliothèque, et celui d'une entrée dans sa tâche si elle est encore là et terminée. Les réglages `scan.*` ne s'écrivent que par `scan.set` (pas par `settings.set`). Lot 2 : VirusTotal, événement `suspect`, mot-clé `analyse:`, fichiers cochés d'une copie de site ; lot 3 : page, guide.
- **Précisions de l'écriture (lot 2, 2026-12-16)** :
  - `scan.virustotal` a la portée `control`, pas `read` comme prévu : la recherche se sert de la clé de l'utilisateur (quota de son compte) et envoie une empreinte au-dehors, ce qu'un jeton en lecture seule ne doit pas pouvoir déclencher.
  - Requête : `net::Client::get_api` (proxy, F-07), sans redirection suivie (la clé ne part que vers VirusTotal), délai de 30 s, réponse lue jusqu'à 8 Mio ; `404` : fichier inconnu ; `401` et `403` : `SCAN_KEY_REFUSED` ; `429` : `SCAN_RATE_LIMITED` ; autre statut ou JSON illisible : `SOURCE_UNREACHABLE`. Clé : 1 à 256 caractères ASCII imprimables, sans espace ; écrite au coffre avant sa référence (réglage `scan.virustotalKey`), l'ancienne oubliée après ; le journal ne dit que sa présence. L'empreinte d'une tâche est `tasks.sha256`, celle d'une entrée `history.sha256`.
  - Fichiers cochés d'une copie de site : analysés à leur fin dans `site::run`, avant d'être notés faits (une analyse coupée par un arrêt est refaite à la reprise, verdict `pending`) ; leur verdict est rendu par `task.get` avec `include: ["items"]` (champ `scan` des éléments) et n'est pas annoncé par `task.updated` (tâches internes) ; un suspect est notifié (`suspect`). La copie de site elle-même n'a pas de verdict.
  - Notification `suspect` : nom du fichier et menace nettoyée comme le détail d'un échec (`clean_detail`, 200 caractères) ; rien en mode discret ; le webhook gagne `counts.suspect` et `items[].threat` (champs ajoutés au schéma, sans nouvelle version).
  - CLI : `auro scan key` (clé demandée sans écho, ou `--key-stdin` ; `--clear` la retire), `auro scan virustotal <id> [--history]` ; `auro notify … --events suspect`.
- **État** : lot 1 écrit le 2026-12-16 (moteur : module `scan`, `store::scan`, migration 34, étape d'analyse de `postproc::run`, torrent suspect sans partage, `Engine::scan_file` ; protocole : `scan.get`, `scan.set`, `scan.run`, champ `scan` des tâches, de la bibliothèque et de `task.updated`, schémas, corpus de la CLI, portées ; CLI : `auro scan` (`show`, `use`, `on`, `off`, `run`), verdict dans `auro history` ; pages de manuel). Tests : faux antivirus (programmes du système : `cmd.exe`, `/bin/sh`) sain, suspect, en erreur, figé (délai et arrêt du moteur), bavard ; ordre avec la commande de fin, verdict dans la bibliothèque, analyse coupée par un arrêt refaite au démarrage, analyse à la demande, torrent suspect jamais partagé. Bancs verts sous Windows et Linux : reprise (300 cycles), `aurod`, torrents, vidéos, copie vers un document (150 cycles chacun). Essais réels de Defender et de ClamAV (EICAR) à faire avec l'accord de l'utilisateur. Lot 2 écrit le 2026-12-16 (moteur : `scan::virustotal`, `net::Client::get_api`, clé au coffre, fichiers cochés d'une copie de site analysés, événement `suspect` des notifications, mot-clé `analyse:` (moteur et page) ; protocole : `scan.virustotal`, `virustotalKey` et `hasVirustotalKey`, `scan` des éléments d'une copie, `SCAN_NO_KEY`, `SCAN_KEY_REFUSED`, `SCAN_RATE_LIMITED`, `suspect` et `threat` du webhook, schémas, corpus de la CLI, portées ; CLI : `auro scan key`, `auro scan virustotal`, `--events suspect` ; pages de manuel). Tests : faux serveur VirusTotal (clé bonne, refusée, limitée ; fichier connu, inconnu ; une seule requête, empreinte seule ; clé absente de la base et du WAL), fichiers cochés analysés et pages non, notification d'un suspect (webhook validé par son schéma, discret), recherche (exemples communs, bibliothèque, liste). Bancs verts sous Windows et Linux : reprise (300 cycles), `aurod`, copies de sites, torrents, vidéos, copie vers un document (150 cycles chacun). La page (case « suspect » des notifications, rubrique « Antivirus ») vient au lot 3. Lot 3 écrit le 2026-12-16 (moteur : `scan.test`, `scan.verdict`, `store::scan::path_is_suspect` ; bureau : `open_file` demande le verdict au moteur ; page : onglet « Antivirus » des Options, état « Suspect » et pastille dans la liste et la bibliothèque, boîte « Fichier suspect », section « Analyse antivirus » des Propriétés et analyse dans la bibliothèque (« Analyser », « Chercher sur VirusTotal », « Ouvrir le rapport »), case « Un fichier jugé suspect par l'antivirus » des notifications ; CLI `auro scan test` ; guide en français et en anglais ; pages de manuel ; corpus de la page et du bureau). Tests : essai sur un fichier sain effacé ensuite, rien d'enregistré ; verdict d'un chemin (fichier, dossier d'un torrent, casse, verdict plus récent) ; page vivante (onglet, erreurs liées aux champs, clé jamais gardée dans le champ, refus d'ouverture sans `open_file`, VirusTotal et son erreur, axe-core) ; modèle et traductions. Essai de l'interface validé par l'utilisateur le 2026-12-17 sur la variante d'essai, avec NVDA (antivirus `custom` d'essai : onglet, « Essayer », état « Suspect », refus d'ouverture depuis la liste, les Propriétés et la bibliothèque, « Analyser », VirusTotal sans clé, `analyse:`, case des notifications) ; deux défauts corrigés : focus rendu au bouton suivant au retour de l'Explorateur après « Ouvrir le dossier » (la boîte se ferme maintenant avant), « Suspect » écrit en vert dans la bibliothèque (règle de « Terminé » de même poids, placée après). Essais réels de Defender et de ClamAV (EICAR) seulement avec l'accord de l'utilisateur.

## 8. Sécurité, vie privée et cadre légal

Un gestionnaire de téléchargement écrit sur le disque des fichiers venus d'ailleurs et ouvre un port réseau local : ce sont les deux surfaces d'attaque à traiter en priorité. Les parades ci-dessous sont des exigences de conception, vérifiées par des tests dédiés (section 9).

### 8.1 Menaces et parades

| Menace | Exemple | Parade |
| --- | --- | --- |
| Attaque depuis une page web vers le port local | Une page ouverte dans le navigateur envoie des commandes au moteur (CSRF, DNS rebinding) | Jeton obligatoire même en local, contrôle des en-têtes `Host` et `Origin`, aucun CORS permissif |
| Nom de fichier piégé | `Content-Disposition` contenant `../../` ou un nom réservé du système | Nettoyage du nom, résolution du chemin final, refus de tout chemin qui sort du dossier de destination |
| Redirection dangereuse | Un lien HTTPS renvoie vers `file://` ou vers une adresse interne | Liste blanche de schémas, rétrogradation HTTPS vers HTTP signalée à l'utilisateur : par la CLI à la préparation, et depuis le 2026-11-23 notée dans la tâche (`tasks.insecure_redirect`, `insecureRedirect` de `task.get`) et annoncée par `engine.warning` `INSECURE_REDIRECT` (audit T11) |
| Requêtes vers le réseau interne (SSRF) | Un client distant demande au moteur d'un NAS de récupérer une adresse du réseau local | Adresses privées, de boucle locale et de lien local refusées pour les jetons distants, sauf réglage explicite |
| Fichier malveillant | Un exécutable téléchargé | Aucune ouverture ni exécution automatique ; avertissement sur les extensions exécutables ; le bureau n'ouvre jamais un programme, un script, un raccourci ni une image de disque (`.iso`, `.img`, `.vhd`, `.vhdx`, que Windows monte), il les montre dans leur dossier (`apps/desktop/src/files.rs`, liste complétée le 2026-11-24 d'après celles d'Outlook et de Windows, audit C5) ; commande externe (F-34) pour brancher un antivirus ; sous Windows, marque du Web sur chaque fichier reçu (flux `Zone.Identifier`, zone 3, sans l'adresse ; SmartScreen et le Mode protégé d'Office s'appliquent ; depuis le 2026-11-23, audit C3, décision de l'utilisateur) |
| Fuite de secrets | Mot de passe ou cookie dans la base ou les journaux | Secrets dans le coffre du système, masqués dans les journaux, adresses réduites au nom d'hôte par défaut |
| Plugin malveillant | Un plugin qui lit des fichiers ou envoie des données | Exécution dans un bac à sable, permissions déclarées (domaines réseau, dossiers) et acceptées par l'utilisateur |
| Mise à jour compromise | Faux installateur, faux yt-dlp | Mises à jour signées : `latest.json` et chaque paquet vérifiés par le greffon de Tauri avec la clé publique de la construction (la clé privée n'est que chez l'utilisateur et dans un secret GitHub), adresses HTTPS seulement, rien d'installé sans accord ; exécutables Windows signés par SignPath quand il est configuré (facultatif, décision du 2026-11-18) ; yt-dlp téléchargé depuis la source du projet avec contrôle de l'empreinte qu'elle publie |
| Exposition de l'adresse IP en torrent | Les pairs voient l'adresse de l'utilisateur | Option de liaison à une interface réseau précise (VPN) ; arrêt du torrent si cette interface disparaît (réglage `torrent.interface`, fait le 2026-11-09, section 7.16 : les torrents attendent son retour) |

Aléa cryptographique : TLS repose sur l'aléa du système (`getrandom` sous Linux et Android, le générateur du système sous Windows), sur lequel s'amorce aws-lc, le fournisseur cryptographique de rustls. Depuis le 2026-11-06, aws-lc est compilé sans sa source d'appoint, l'entropie de gigue du processeur (`AWS_LC_SYS_NO_JITTER_ENTROPY=1`, dans `.cargo/config.toml`). Cette source coûtait 56 à 60 ms de processeur au premier tirage de chaque processus (`docs/MESURES.md`). Elle sert surtout aux certifications FIPS, que le projet ne vise pas. L'aléa du système est celui qu'utilisent par défaut OpenSSL, GnuTLS et ring.

### 8.2 Vie privée

- Aucune télémétrie, aucun compte, aucune requête vers un serveur du projet en dehors de la vérification de mises à jour, désactivable.
- Un mode « sans historique » n'écrit ni `history` ni `event_log` (réglage `history.enabled` à faux, depuis le 2026-12-03 ; `event_log` n'est jamais écrit, section 5.4). L'adresse d'origine gardée par la bibliothèque (section 7.23) reste dans la base locale.
- Les journaux et rapports de diagnostic remplacent les adresses complètes par le nom d'hôte, sauf demande contraire.
- L'extension navigateur ne lit que les requêtes de téléchargement et les pages que l'utilisateur lui désigne ; elle ne transmet rien ailleurs qu'au moteur local. Les cookies qu'elle transmet sont ceux de l'adresse téléchargée, et seulement si l'option est active ; le moteur les garde dans le coffre du système, jamais dans la base ni dans ses journaux, et les efface à la fin de la tâche.

### 8.3 Cadre légal

Ce qui suit n'est pas un avis juridique ; un juriste doit le valider avant la première publication.

- **L'outil est légal, l'usage dépend du contenu.** Le projet ne doit pas faciliter le contournement de mesures techniques de protection (DRM), que prohibent la plupart des législations, dont la directive européenne 2001/29/CE et le DMCA américain. La v1 exclut donc ce périmètre (section 1) et le projet ne livre aucun plugin de ce type.
- **Composants externes.** yt-dlp et ffmpeg sont appelés comme processus séparés, sans être liés au programme, ce qui garde la licence du projet indépendante de la leur. Un contrôle automatique des licences (de type `cargo-deny`) vérifie à chaque build que chaque dépendance est compatible avec la GPL-3.0.
- **Mise en œuvre du contrôle (2026-11-09, phase 5).** `deny.toml` liste les licences admises : permissives (MIT, MIT-0, 0BSD, ISC, BSD-3-Clause, Zlib, Unicode-3.0, CC0-1.0, Unlicense), Apache-2.0 (avec ou sans l'exception LLVM ; compatible avec la GPL-3.0, pas avec la GPL-2.0 seule), MPL-2.0 (compatible par sa section 3) et CDLA-Permissive-2.0 (licence de données, attribution seule : les certificats racines de Mozilla dans `webpki-root-certs`). `cargo deny check licenses` contrôle l'espace de travail principal et, avec `--manifest-path apps/desktop/Cargo.toml --config deny.toml`, l'application de bureau, toutes cibles comprises (Windows, Linux, Android). Ajouter une licence à la liste demande d'avoir vérifié sa compatibilité et de la noter ici. Sans intégration continue pour l'instant, le contrôle se lance à la main avec les tests ; il rejoindra la CI. Les dépendances Gradle de l'application Android (AndroidX, Jetpack Compose, Kotlin : Apache-2.0 ; partie Kotlin de `rustls-platform-verifier` : MIT ou Apache-2.0) ne passent pas par `cargo-deny` : relevé à la main le même jour.
- **Copies corrigées de dépendances (2026-11-09, étape 3d de la phase 5).** `third_party/` contient `librqbit` 9.1.0 et `librqbit-dualstack-sockets` 0.7.0, modifiées pour la liaison à une interface sous Windows (section 7.16) et branchées par `[patch.crates-io]`. Leur licence, Apache-2.0, permet de les modifier et de les redistribuer : texte complet dans `third_party/LICENSE-APACHE-2.0`, et chaque fichier modifié le signale en tête (section 4 de la licence). `cargo deny` les contrôle comme les autres dépendances. La crate `network-interface` (MIT ou Apache-2.0), déjà tirée par librqbit, est désormais aussi une dépendance directe du moteur.
- **FTP et FTPS, phase 7, étape 6b (2026-11-17).** Nouvelles dépendances du moteur : `suppaftp` (MIT ou Apache-2.0), et ses dépendances `jiff` et `jiff-core` (Unlicense ou MIT), `lazy-regex` (MIT), `pin-project` (Apache-2.0 ou MIT) ; `rustls-platform-verifier` (MIT ou Apache-2.0), déjà tirée par reqwest, devient directe. Pour les tests seulement : `libunftp`, `unftp-sbe-fs`, `unftp-core` (Apache-2.0) et leurs dépendances (`cap-std`, `slog`, `moka`, `derive_more`…, MIT, Apache-2.0, avec ou sans l'exception LLVM, ou MPL-2.0 au choix). Aucune licence nouvelle (`cargo deny check licenses` passe). Le verrou a aussi monté tokio (1.53 vers 1.54), uuid et rustls-webpki, de versions mineures.
- **SFTP, phase 7, étape 6c (2026-11-17).** Nouvelles dépendances du moteur : `russh` et `russh-sftp` (Apache-2.0), sans leurs fonctions par défaut sauf `aws-lc-rs` et `rsa` (clés RSA des utilisateurs), et leurs dépendances : la cryptographie de RustCrypto (`ssh-key`, `ssh-cipher`, `ssh-encoding`, `ed25519-dalek`, `curve25519-dalek`, `p256`, `p384`, `p521`, `rsa`, `aes`, `aes-gcm`, `ctr`, `cbc`, `chacha20`, `poly1305`, `bcrypt-pbkdf`, `argon2`, `ml-kem`…, Apache-2.0 ou MIT ; BSD-3-Clause pour `ed25519-dalek` et `curve25519-dalek`) et `pageant` (Apache-2.0, agent de PuTTY, non utilisé). `rand` (MIT ou Apache-2.0, déjà tirée) pour les clés fabriquées par les tests. Aucune licence nouvelle (`cargo deny check licenses` passe).
- **Mises à jour de sécurité des dépendances (2026-11-25).** Après l'ouverture du dépôt public, les alertes de Dependabot et `cargo deny check advisories` : `zip` 9.8 (moteur ; 2.x et 4.x touchées par des lectures d'archives piégées ; `ZipFile::name` rend désormais un `Result`), `pageant` 0.2.5 (tiré par russh, non utilisé), `rusqlite` 0.43 et `libsqlite3-sys` 0.40 (SQLite intégré corrigé), `time` 0.3.55, `url` 2.5.9, `webpki-root-certs` 1.0.12 (racines d'emSign retirées), `wasmi` 2.0.3 (2.0.0 retirée par son auteur) ; au bureau aussi `cookie` 0.18.3, `plist` 1.10.4 et `quick-xml` 0.42. Nouvelles dépendances indirectes : `constant_time_eq` (CC0-1.0, MIT-0 ou Apache-2.0), `zeroize_derive` et `typed-path` (MIT ou Apache-2.0) ; aucune licence nouvelle. rusqlite 0.41 et plus demande Rust 1.89 : version minimale relevée de 1.88 à 1.89 dans les deux espaces de travail et les README. Restent, sans correction publiée : `ringbuf` dans `librqbit-utp` 0.7.0 (double libération seulement si le `Drop` d'un élément panique ; les éléments sont des `u8`), et des crates sans mainteneur (`chrono`, `zbus_names`, `zvariant`, `proc-macro-error`), sans faille connue. Alertes de `glib` (Linux, par Tauri) écartées par l'utilisateur. Politique de signalement des failles : `SECURITY.md` (avis de sécurité privés de GitHub). Le 2026-11-26, après le premier envoi, nouvelles alertes : `serde_with` 3.25 (tiré par librqbit et Tauri ; panique à la sérialisation d'un `KeyValueMap` vide) et, au bureau, `tauri-plugin-updater` 2.14.1, qui passe à `zip` 9 (2.14 corrige aussi l'installation d'une AppImage et revérifie le paquet avant de l'installer ; `minisign-verify` 0.3, plus strict) ; il demande Rust 1.90 : version minimale relevée à 1.90 dans les deux espaces de travail et les README. Nouvelles dépendances indirectes : `bs58` (MIT ou Apache-2.0), `jiff-tzdb` et `jiff-tzdb-platform` (Unlicense ou MIT) ; aucune licence nouvelle.
- **Tests d'accessibilité de la page, phase 7, étape 7a (2026-11-18).** Dépendances de développement npm de la page (`ui/package.json`, versions figées par `ui/package-lock.json`), jamais livrées : `axe-core` 4.10.3 (MPL-2.0 : copyleft par fichier, compatible avec la GPL 3, section 3.3 de la MPL) et `jsdom` 26.1.0 (MIT), avec 38 dépendances de `jsdom` sous MIT, MIT-0, ISC, BSD-2-Clause, BSD-3-Clause et Apache-2.0. Ce contrôle est manuel (`cargo deny` ne voit pas npm) : à refaire à chaque mise à jour de `package-lock.json`.
- **Contrôle et signature de l'extension (2026-12-02).** `web-ext` 10.8.0 de Mozilla (MPL-2.0), outil lancé par la CI et la publication seulement, jamais livré ni lié au programme (`scripts/web-ext/package.json`, versions et empreintes figées par `package-lock.json`, installé par `npm ci --ignore-scripts`). Ses 329 paquets : MIT (238), ISC, Apache-2.0, BSD-2-Clause, BSD-3-Clause, MPL-2.0, BlueOak-1.0.0, CC0-1.0, Python-2.0 et quelques doubles licences (relevé du même jour). Un outil qui ne fait pas partie de l'œuvre distribuée n'en change pas la licence ; contrôle manuel, à refaire à chaque mise à jour du verrou.
- **Tests d'accessibilité d'Android, phase 7, étape 7c (2026-11-18).** Dépendances Gradle des tests instrumentés seulement (`androidTestImplementation`, et `ui-test-manifest` dans la variante de débogage), jamais dans l'APK publié : `androidx.compose.ui:ui-test-junit4` et `ui-test-junit4-accessibility` 1.8.1 (nomenclature Compose 2025.05.00), `androidx.test:runner` 1.6.2, `androidx.test:rules` 1.6.1, `androidx.test.ext:junit` 1.2.1, et par elles l'Accessibility Test Framework de Google et Espresso, tous sous Apache-2.0 ; JUnit 4 (EPL-1.0) et Hamcrest (BSD-3-Clause), utilisés seulement pour les tests et jamais distribués avec l'application. Relevé à la main (SPEC 8.3 : Gradle n'est pas vu par `cargo deny`). Mis à jour le 2026-12-02 pour Android 17 : Espresso 3.5.0, amené par les tests Compose, appelait par réflexion `InputManager.getInstance`, retirée d'Android 17, et tout test échouait avant de commencer ; `androidx.test.espresso:espresso-core` 3.7.0, `androidx.test:core`, `runner` et `rules` 1.7.0, `androidx.test.ext:junit` 1.3.0, toujours sous Apache-2.0 (relevé à la main), tests seulement ; les deux tests passent sur le téléphone (Android 17).
- **Interface distante, phase 6, étape 3a (2026-11-11).** Nouvelles dépendances du moteur : `tokio-tungstenite` et `tungstenite` (MIT), et leurs dépendances `data-encoding` (MIT) et `httparse` (MIT ou Apache-2.0) ; `hyper`, `hyper-util`, `http-body-util` et `futures-util` (MIT, MIT ou Apache-2.0) étaient déjà dans l'arbre par reqwest. Aucune licence nouvelle.
- **Plugins d'hébergeurs, phase 6, étape 4b (2026-11-12).** Nouvelles dépendances du moteur : `wasmi`, `wasmi_core`, `wasmi_ir`, `wasmi_collections` (MIT ou Apache-2.0), `wasmparser` (Apache-2.0 WITH LLVM-exception, déjà admise) ; `wat` (même licence) pour les plugins d'essai, en développement et dans la fonctionnalité `testing` seulement. Aucune licence nouvelle (`cargo deny check licenses` passe).
- **Accès à distance du bureau, phase 6, étape 3d (2026-11-12).** Nouvelle dépendance de l'application de bureau : `qrcode` (MIT ou Apache-2.0), sans ses fonctions facultatives (aucune dépendance de plus). Aucune licence nouvelle.
- **Interface distante, phase 6, étape 3b (2026-11-11).** `rcgen` (MIT ou Apache-2.0), jusque-là réservée aux tests, devient une dépendance du moteur ; nouvelles : `x509-parser` et ses dépendances `asn1-rs`, `der-parser`, `oid-registry`, `rusticata-macros` (MIT ou Apache-2.0), `nom` 7 et `lazy_static` (MIT, MIT ou Apache-2.0) ; `tokio-rustls`, `time` et `yasna` (MIT ou Apache-2.0) étaient déjà dans l'arbre. Aucune licence nouvelle (`cargo deny check licenses` et sa variante du bureau passent).
- **Presse-papiers du bureau, phase 6, étape 2c (2026-11-11).** Nouvelles dépendances de l'application de bureau : `arboard` (lecture du texte du presse-papiers) et sa dépendance Windows `clipboard-win`, sous Boost Software License 1.0 (BSL-1.0), ajoutée à `deny.toml` : licence permissive (conserver l'avis de licence dans les copies du code source, rien pour les binaires), que la FSF classe compatible avec la GPL ; `tauri-winrt-notification` (MIT ou Apache-2.0, Windows) et `notify-rust` (MIT ou Apache-2.0, Linux) pour les notifications avec clic.
- **Vidéo, étape 4a (2026-11-09).** Nouvelles dépendances du moteur : `zip` (MIT, Windows), `tar` et `xz2` (MIT ou Apache-2.0, Linux ; `xz2` compile liblzma, du domaine public et sous 0BSD), `aws-lc-rs` en direct (déjà présente). yt-dlp (Unlicense) et ffmpeg (builds GPL de BtbN) ne sont ni liés ni fournis : le moteur les télécharge sur la demande de l'utilisateur et les lance comme processus séparés. La clé publique de yt-dlp copiée dans le dépôt vient d'un projet en Unlicense.
- **Archive pour serveur, phase 8, étape 6b (2026-12-05).** Nouvelles dépendances d'`aurod` et d'`auro`, pour les cibles musl seulement : `mimalloc` et `libmimalloc-sys` (MIT ; la seconde compile la bibliothèque C mimalloc de Microsoft, MIT). Aucune licence nouvelle (`cargo deny check licenses` passe). Le verrou a aussi réunifié `windows-sys` (0.52 vers 0.61) et `getrandom` (0.3 vers 0.4) pour quelques dépendances déjà présentes.
- **Contenu des archives, phase 9, étape 5 (2026-12-15).** Nouvelles dépendances du moteur, toutes cibles : `lzma-rust2` (Apache-2.0 ; LZMA, LZMA2 et xz, sans l'encodeur, réservé aux tests), `ruzstd` (MIT ; zstd, sans ses fonctions facultatives), `bzip2` (MIT ou Apache-2.0) et sa bibliothèque en Rust pur `libbz2-rs-sys`, sous la licence de bzip2 (`bzip2-1.0.6`, décision de l'utilisateur du 2026-12-15) ; `flate2` (MIT ou Apache-2.0), déjà tirée par `zip`, devient directe. Licence nouvelle : `bzip2-1.0.6`, permissive, de la famille BSD et zlib (notice et avertissement gardés dans le code source, origine non travestie, versions modifiées signalées, nom de l'auteur non utilisé pour une promotion). Ces conditions n'ajoutent rien que la section 7 de la GPL-3.0 n'autorise (b, c et e : notices, versions modifiées signalées, noms), et la bibliothèque bzip2 est liée à des programmes sous GPL depuis toujours ; ajoutée à `deny.toml`.
- **Nom et marques.** Le projet porte un nom original ; il n'utilise ni les noms, ni les logos, ni le code d'IDM, JDownloader, FDM ou d'autres produits.
- **Boutiques d'applications.** Les règles de Google Play limitent les applications qui téléchargent des contenus de plateformes en dehors de leurs conditions d'utilisation ; je ne les ai pas relues pour ce document. La distribution visée est un APK signé (publications GitHub), puis F-Droid. **Google Play est exclu** (décision de l'utilisateur du 2026-11-26).

## 9. Tests, risques et feuille de route

Le projet repose sur un principe simple : aucune version ne sort si un test de reprise ou d'intégrité échoue. La feuille de route place ces tests, et les points techniques les plus incertains, avant les fonctions de confort.

### 9.1 Plan de tests

| Niveau | Contenu | Bloquant pour une version |
| --- | --- | --- |
| Unitaires | Segmentation (tests à propriétés : après un nombre aléatoire de redécoupages, la couverture reste exacte), délais de reprise, seaux de jetons, lecture des en-têtes | Oui |
| Intégration | Serveur de test local qui simule `Range` accepté ou refusé, `ETag` qui change, coupures, lenteur, réponses 429 et 503, redirections, noms de fichiers piégés | Oui |
| Reprise sous arrêt brutal | Tuer le moteur à des instants aléatoires pendant un téléchargement de 1 Go, puis vérifier l'empreinte du fichier final ; 1 000 cycles (objectif de la section 1) | Oui |
| Performance | Mesures face à aria2, à nombre de connexions égal, sur serveur local bridé (HTTP et HTTPS) et sur serveurs réels. Bloquent : un débit inférieur de plus de 5 % à celui d'aria2, et un coût processeur par octet (processus et vidage sur disque) au-dessus du seuil de N-01. La porte se mesure sous Linux en intégration continue ; Windows se mesure à part, avec et sans exclusion antivirus du dossier de téléchargement | Oui |
| Sécurité | Cas de la section 8.1 (traversée de dossier, `Host` et `Origin` falsifiés, SSRF), fuzzing des lecteurs d'en-têtes, d'URL et de fichiers `.torrent` | Oui |
| Contrat du protocole | Échanges de référence validés par des schémas JSON ; un client de la version précédente doit toujours fonctionner | Oui. Fait le 2026-11-12 (phase 7, étape 1) : schémas JSON Schema 2020-12 de toutes les méthodes et notifications (`docs/protocol`), réponses et notifications de tous les tests du protocole validées, corpus des requêtes réelles de la page, de la CLI, du relais, d'Android et du bureau rejoué contre le moteur, garde de compatibilité avec la version 1 figée |
| Plateformes | Intégration continue sur Windows, Linux et émulateur Android | Oui |
| Accessibilité | Parcours au clavier et avec les lecteurs d'écran NVDA (Windows), Orca (Linux) et TalkBack (Android) | Pour la v1 seulement. Page (étape 7a, 2026-11-18) : `ui/tests/axe.test.js` (axe-core dans jsdom, WCAG 2.2 A et AA et bonnes pratiques, sur la fenêtre et chacune des boîtes, tout leur contenu montré ; une règle sautée par axe est un échec), `ui/tests/live.test.js` (la vraie page branchée à un faux moteur : lignes, arborescence, Propriétés de chaque état, menu, chaque rubrique des Options ; focus au clavier), `ui/tests/contrast.test.js` (contrastes des couleurs de `style.css`, thèmes clair et sombre). Extension (étape 7b, 2026-11-18) : `extension/tests/a11y.test.cjs` (fenêtre de l'icône et options avec leurs scripts et un faux `chrome.*`, en français et en anglais ; contrastes d'`options.css`). Android (étape 7c, 2026-11-18) : `apps/android/app/src/androidTest/…/AccessibilityTest.kt` (l'application réelle, contrôles de l'Accessibility Test Framework de Google à chaque action : liste vide et avec une tâche, boîte d'ajout, réglages jusqu'en bas, détails ; sur la tablette, sur l'émulateur de la CI à l'étape 8). Revue critère par critère et essais réels : `docs/ACCESSIBILITE.md` |

Le banc de reprise sous arrêt brutal (`crates/cli/tests/crash_resume.rs`) tue le processus à un instant aléatoire et relance la tâche. Après chaque arrêt, il vérifie les règles 1 à 4 de la section 5.6 sur la base et le `.part`, puis compare chaque fichier terminé octet par octet au contenu servi. Une version courte tourne à chaque intégration continue ; la version de la porte de phase 1 se règle par variables d'environnement. Tuer le processus laisse intact le cache du système : une coupure de la machine elle-même demande un banc séparé (machine virtuelle coupée net, ou système de fichiers qui simule la perte du cache), à prévoir.

Le banc de reprise du moteur autonome (`crates/daemon/tests/crash_daemon.rs`, phase 2) fait de même avec `aurod`. Plusieurs tâches tournent à la fois et le banc en ajoute par le protocole pour en garder toujours quatre en cours. Un cycle sur cinq finit par un arrêt demandé (`engine.shutdown`) au lieu d'un arrêt brutal. Les contrôles sont communs aux deux bancs (`testing::Checker`). Campagne du 2026-11-06 sous Windows 11, sans aucun défaut : 150 lancements (graine 1793925077934193901), 120 arrêts brutaux et 30 arrêts demandés, 73 fichiers de 4 Mio terminés et vérifiés octet par octet, en 4 min 8 s. Aucun arrêt n'y tombe sur un découpage redécoupé, car chaque tâche garde le nombre de connexions fixé à l'ajout : le redécoupage sous arrêt brutal reste couvert par le banc de la phase 1.

Le banc de reprise des torrents (`crates/daemon/tests/crash_torrent.rs`, phase 5, section 7.16) tue `aurod` pendant qu'il télécharge trois torrents à la fois depuis un pair local, et simule en plus, sur un arrêt sur deux, une écriture perdue dans un `.part`. Chaque torrent terminé est comparé octet par octet au contenu partagé. Campagnes du 2026-11-09, 150 lancements chacune, trois torrents d'environ 2 Mio, sans aucun défaut :
- Linux (WSL, graine 1794236763982147965) : 120 arrêts brutaux et 30 arrêts demandés, 242 torrents terminés et vérifiés, 51 plages effacées dans un `.part`, 6 arrêts entre un renommage et l'enregistrement de la fin, en 4 min 36 s ;
- Windows 11 (graine 1794245565815179301) : 120 arrêts brutaux et 30 arrêts demandés, 227 torrents terminés et vérifiés, 37 plages effacées, en 4 min 59 s.

La première campagne avait échoué par la faute du pair de test, et non du moteur (section 7.16, étape 3c).

Le banc de reprise des vidéos (`crates/daemon/tests/crash_media.rs`, phase 5, section 7.17) tue `aurod` pendant qu'il télécharge trois vidéos à la fois. Chaque vidéo a trois flux, depuis le 2026-12-11 (HLS par le moteur) : un flux HLS de 24 morceaux bridés, que le moteur télécharge lui-même ; un flux HLS sans fin, qu'il confie au faux yt-dlp, qui l'écrit en une à deux secondes ; et un flux direct de 1 Mio, servi en local, bridé, avec plages et ETag, que le moteur télécharge par sa tâche interne. Avant, deux flux : le fragmenté par yt-dlp et le direct. Le faux ffmpeg met une seconde à fusionner, pour que des arrêts tombent aussi pendant la fusion. Après chaque arrêt, le banc vérifie qu'aucune vidéo n'est en échec, que chaque vidéo terminée est juste octet par octet, et qu'elle ne laisse ni flux ni `.part` ; à la fin, que le dossier ne contient que les vidéos.

Campagnes du 2026-11-09, 150 lancements chacune, sans défaut :
- Windows 11 (graine 1794262139524606701) : 120 arrêts brutaux et 30 arrêts demandés, 119 vidéos terminées et vérifiées, 64 arrêts pendant une fusion, en 9 min 22 s ;
- Linux (WSL, graine 1794263431687590387) : 120 arrêts brutaux et 30 arrêts demandés, 141 vidéos terminées et vérifiées, 33 arrêts pendant une fusion, en 9 min 32 s.

Les premières campagnes avaient trouvé deux défauts du moteur, corrigés depuis (section 7.17, étape 4d) : une vidéo arrêtée pendant sa fusion restait bloquée, et, sous Linux, des outils survivaient à un `aurod` tué.

Le banc de reprise des copies de sites (`crates/daemon/tests/crash_site.rs`, étape B1, section 7.18 ter) tue `aurod` pendant qu'il copie trois sites à la fois (un arrêt demandé sur cinq). Le faux site a une page de départ, 8 pages de 4 images chacune, un style qui en importe un autre et cite une police, et un fichier coché de 1 Mio servi par un autre hôte avec plages ; tout est bridé, au rythme raccourci par `aurod --site-spacing-ms`. Les copies s'ajoutent en base, moteur arrêté (le protocole de la copie vient à l'étape B2). Une première copie, sans arrêt, sert de référence. Après chaque arrêt : aucune copie en échec ni annulée ; un élément fait a son fichier à son nom et de sa taille, un élément lu son brut entier dans son `.part` (la base n'annonce jamais plus que le disque) ; chaque copie terminée est identique à la référence, fichier par fichier, octet par octet, sans fichier provisoire. À la fin, un dossier par copie, rien d'autre.

Le banc de reprise de la copie vers une destination document (`crates/daemon/tests/crash_export.rs`, restes d'Android, étape B2, section 7.5 bis) tue `aurod` pendant qu'il télécharge trois fichiers de 8 Mio à la fois vers une destination document (un arrêt demandé sur cinq). Les documents sont servis par un dossier, comme l'hôte Android les servirait (`aurod --fake-documents`), et la copie est ralentie (`--fake-documents-pace-ms`) : la moitié du temps d'une tâche va au téléchargement, l'autre à la copie, et des arrêts tombent dans les deux, ainsi que pendant l'empreinte (une tâche sur deux). Après chaque arrêt : une tâche terminée a son document entier et juste, que la bibliothèque désigne, et son fichier d'attente est effacé ou encore entier ; une tâche en `post_processing` a son fichier d'attente entier et juste, et son document partiel n'a que des octets justes. À la fin, le dossier d'attente est vide, et il ne reste aucun document en plus, sauf des documents vides de la fenêtre sans journal (section 7.5 bis), comptés.

Premières campagnes du 2026-12-13, 150 lancements chacune, sans défaut :
- Windows 11 (graine 1797164915354942101) : 120 arrêts brutaux et 30 arrêts demandés, 73 documents vérifiés, 102 arrêts pendant une copie, en 4 min 7 s ;
- Linux (WSL, graine 1797166449805667701) : 120 arrêts brutaux et 30 arrêts demandés, 82 documents vérifiés, 121 arrêts pendant une copie et 1 pendant l'empreinte, en 4 min 18 s.

Les deux fenêtres étroites (arrêt entre la fin de la copie et l'effacement du fichier d'attente, document vide de la fenêtre sans journal) n'y sont pas tombées ; deux tests du module `export` les vérifient chacune à coup sûr (`recovery_of_an_interrupted_copy`, `a_stop_between_creation_and_journal_leaves_an_empty_document`).

Campagne de la porte de la phase 5 (2026-11-10), sur le code de la fin de l'étape 5, à 150 cycles (300 pour le banc de reprise) :
- Windows 11 : reprise, 70 fichiers vérifiés ; `aurod`, 64 ; torrents, 225 torrents vérifiés et 33 plages effacées ; vidéos : le premier passage a échoué (vidéo `MERGE_FAILED` après un arrêt tombé entre le renommage du fichier final et l'enregistrement de la fin), et trois passages sur huit en tout. Défaut corrigé (section 7.17, `already_merged`), puis onze passages de suite réussis. Un des passages en échec comptait aussi cinq fichiers de trop dans le dossier, sans que leurs noms aient été relevés ; non revu depuis la correction, le banc les nomme désormais.
- Linux (WSL), après la correction : reprise, 71 fichiers ; `aurod`, 71 ; torrents, 221 et 47 plages effacées ; vidéos, 144 vérifiées dont 30 arrêts pendant une fusion.
- Fuzzing des `.torrent` et des liens magnet (`torrent::fuzz`, section 7.16) : il a trouvé deux fichiers d'un torrent écrits au même chemin une fois les noms nettoyés ; ces torrents sont désormais refusés.
- Essais réels : vidéos libres (`real_probe`, `real_free`) sous Windows et Linux ; netinst Debian complet par lien magnet sous Linux (23 s, empreinte juste) ; torrents sur le téléphone Android (section 4.4) ; extension sous Edge (section 4.5).
- Licences : `cargo deny check licenses` sur les deux espaces de travail ; dépendances Gradle inchangées depuis leur relevé du 2026-11-09.

Version de la porte de phase 1, passée le 2026-10-15 sous Windows 11, sans aucun défaut. Le banc a fait 1 000 lancements sur un fichier de 1 Gio, en 1 h 41 (graine 1792094471405815701) :
- 845 arrêts brutaux, dont 456 sur un découpage redécoupé ;
- 782 reprises avec des octets déjà enregistrés ;
- 155 fichiers terminés et vérifiés octet par octet.

Campagne de la porte de l'étape 10 de la phase 7 (2026-11-25), sur le code corrigé après l'audit (`docs/AUDIT.md`, commit 882181b), Rust 1.100.0, 1 000 lancements sur 1 Gio, 8 s au plus par lancement, sans aucun défaut :
- Windows 11 (graine 1795616149492648401, dossier exclu de l'antivirus) : 794 arrêts brutaux, dont 342 sur un découpage redécoupé ; 733 reprises avec des octets déjà enregistrés ; 206 fichiers vérifiés octet par octet ; 1 h 34 ;
- Linux (WSL, graine 1795621776090296201) : 716 arrêts brutaux, dont 260 sur un découpage redécoupé ; 695 reprises ; 286 fichiers vérifiés ; 1 h 21.

Campagne refaite avant la publication de la version 0.1.0 (2026-12-01), sur le code du jour (commit 374028b, après les étapes A à C du « Grabber »), Rust 1.100.0, mêmes réglages, sans aucun défaut :
- Windows 11 (graine 1796140575606166901, antivirus actif sur le dossier) : 799 arrêts brutaux, dont 396 sur un découpage redécoupé ; 738 reprises avec des octets déjà enregistrés ; 201 fichiers vérifiés octet par octet ; 1 h 38 ;
- Linux (WSL, graine 1796146588054573957) : 699 arrêts brutaux, dont 251 sur un découpage redécoupé ; 665 reprises ; 302 fichiers vérifiés ; 1 h 15.

Campagne de la porte de la phase 8 (2026-12-05), sur le code de la phase et des correctifs de sa revue (commit 36ce84f, empreinte SHA-256 de chaque fichier à la fin), Rust 1.100.0, mêmes réglages, sans aucun défaut :
- Windows 11 (graine 1796480865080679601) : 824 arrêts brutaux, dont 456 sur un découpage redécoupé ; 770 reprises avec des octets déjà enregistrés ; 176 fichiers vérifiés octet par octet ; 1 h 46 ;
- Linux (WSL, graine 1796488897816079869) : 774 arrêts brutaux, dont 394 sur un découpage redécoupé ; 751 reprises ; 226 fichiers vérifiés ; 1 h 36 ;
- bancs d'`aurod`, des copies de sites, des vidéos et des torrents, 150 cycles chacun sur les deux systèmes : 69 et 78 fichiers, 22 et 25 copies identiques à leur référence, 101 et 126 vidéos, 214 et 220 torrents vérifiés ; fuzzing long de l'interface distante (5 000 cas) et licences sous Windows ; banc face à aria2 tenu sous Windows et Linux (`docs/MESURES.md`, 2026-12-05, second relevé).

Le banc de performance (`crates/cli/tests/perf_vs_aria2.rs`, ignoré par défaut) compare `auro` et `aria2c` à nombre de connexions égal : serveur local sans bridage, en HTTP puis en HTTPS ; serveur local bridé par connexion ; et un serveur réel au choix. Chaque mesure va jusqu'au fichier sur disque. `auro` vide ses données (règle 1 de la section 5.6), mais pas `aria2c` ni `curl` : le banc vide donc lui-même le fichier après chaque outil, et compte ce temps. Le banc relève trois temps processeur :
- **Celui du processus de l'outil, plus celui que le banc passe à vider sur disque ce que l'outil a laissé en mémoire.** Il fait la porte de N-01 (depuis le 2026-11-06, second choix du jour). `auro` paie ses vidages dans son processus (règle 1), aria2 les laisse au système : compter le vidage pour les deux les compare à armes égales. Ce que le système a déjà écrit de lui-même pendant le téléchargement n'y est pas compté, ce qui avantage encore un peu aria2.
- **Celui du seul processus de l'outil.** Il a fait la porte le 2026-11-06, avant le choix précédent. Il n'est plus qu'indicatif : il avantage les outils qui ne vident pas leurs données, et à 16 connexions le rapport `auro` / aria2 oscille de 0,93 à 1,07 d'un passage à l'autre autour de la parité, l'écart restant étant le vidage qu'`auro` paie seul (`docs/MESURES.md`).
- **Celui de toute la machine pendant la mesure, moins celui du banc et de son serveur de test.** Il compte ce que le système fait pour un outil hors de son processus, comme l'écriture différée sur disque ou l'analyse par l'antivirus. C'était la mesure de la porte jusqu'au 2026-11-06. Elle n'est plus qu'indicative : sur la machine virtuelle WSL d'un poste de travail, elle varie de ±30 % d'un passage à l'autre, même binaire et même aria2 (`docs/MESURES.md`).

Le banc alterne les outils d'un passage à l'autre et retient la médiane de chaque grandeur. Il relève le débit, les trois temps processeur et les rapports des coûts par octet entre `auro` et `aria2c`. Il doit tourner sur une machine au repos. Une validation périodique sur une machine Linux native, ou en intégration continue dédiée, est prévue. Le serveur HTTPS présente un certificat signé par une autorité créée pour le banc. `auro` la reçoit par `--ca-cert`, qui l'ajoute aux racines du système sans affaiblir la validation (N-07). `aria2c` la reçoit par `--ca-certificate`, sauf sous Windows : sa version Windows passe par la pile TLS du système, qui ignore cette option. Il y tourne donc sans vérification du certificat (`--check-certificate=false`). Cette vérification n'a lieu qu'une fois par connexion : l'écart qu'elle crée sur un long transfert est négligeable, et il joue en faveur d'aria2. Les relevés datés sont consignés dans `docs/MESURES.md`, avec la machine, le système et la présence d'un antivirus sur le dossier de téléchargement. Le seuil absolu de N-01 n'a de sens que sur la machine de référence nommée dans le relevé.

### 9.2 Risques principaux

| Risque | Conséquence | Réponse prévue |
| --- | --- | --- |
| Limites d'Android sur les services en arrière-plan | Les téléchargements longs peuvent être interrompus par le système, selon la version | Étudier dès la phase 1 les services au premier plan et les transferts lancés par l'utilisateur proposés par Android ; ma connaissance de leurs durées maximales n'est pas vérifiée, donc à tester sur appareils réels |
| Écriture positionnée via le sélecteur de stockage Android | Segmentation impossible ou plus lente sur certains appareils | Prototype en phase 1 ; repli par fichier temporaire interne (section 7.5) |
| yt-dlp est écrit en Python | Intégration lourde sur Android | Décision de l'utilisateur du 2026-11-09 : la vidéo seulement sous Windows et Linux en v1 ; le torrent va aussi sur Android |
| Capture dans le navigateur (Manifest V3 sous Chrome) | Moins de possibilités d'intercepter les téléchargements | Tester la capture dès la phase 3 ; s'appuyer sur l'API de téléchargements du navigateur plutôt que sur l'interception de requêtes |
| Faux positifs d'antivirus sur Windows | Blocage de l'installateur, perte de confiance | Signature du code, builds reproductibles, publication des empreintes |
| Étendue du projet | Livraison jamais atteinte | Les priorités M/S/C (section 2) découpent la v1 ; tout ajout passe par un arbitrage écrit |
| Dépendances torrent | Poids, licence ou maintenance d'une bibliothèque | Isoler le torrent derrière une interface interne, pour changer de bibliothèque sans toucher au reste |

### 9.3 Feuille de route

Les phases s'enchaînent dans l'ordre ; chaque porte (losange) est un critère à satisfaire avant de passer à la suite. Aucune durée n'est fixée : elle dépend du temps que l'équipe pourra y consacrer.

**Le moteur prouve sa fiabilité avant l'interface et les fonctions avancées.** Chaque porte est à franchir avant la phase suivante ; les phases s'enchaînent de haut en bas, sans dates.

| Phase | Contenu | Porte à franchir avant la suivante |
| --- | --- | --- |
| 1. Moteur minimal et essais de faisabilité | Moteur segmenté, reprise, SQLite, CLI, essai Android | 1 000 reprises sans corruption, écart avec aria2 sous 5 %, essai Android validé |
| 2. Application de bureau et files | Interface Windows et Linux, files, limites, planificateur | Utilisation quotidienne en interne sans aucune perte de données |
| 3. Extension navigateur | Firefox, Chrome, Edge, relais natif, jeton limité à l'ajout | Capture fiable sur Firefox, Chrome et Edge, y compris sous Manifest V3 |
| 4. Application Android | Application native, service au premier plan, partage, stockage | Téléchargements longs menés à terme sur des appareils réels de plusieurs versions d'Android |
| 5. Vidéo et torrent | yt-dlp et ffmpeg, HLS, DASH, torrent et magnet | Tests d'intégration vidéo et torrent réussis, licences des dépendances vérifiées |
| 6. Fonctions avancées | Miroirs, analyse de liens, plugins, interface web distante | Revue de sécurité de l'API distante et des plugins |
| 7. Version 1 | Installateurs signés, mises à jour, documentation, accessibilité | Tous les tests bloquants du plan de la section 9.1 réussis |
| 8. Bibliothèque | Catalogue, empreinte de chaque fichier, recherche, doublons, surveillance et flux, serveur et NAS (section 7.23) | Usage quotidien sans perte, bancs de reprise verts, migration essayée sur une base 0.1.1 |
| 9. Prolongements de la bibliothèque | Recherche à syntaxe, statistiques, abonnements vidéo par flux, notifications, contenu des archives, préréglages antivirus, export et import des réglages | À décider avec l'utilisateur avant la fin de la phase |

État des portes : phase 1 franchie le 2026-10-16. Phase 2 franchie le 2026-11-08, déclarée par l'utilisateur : l'application installée sert tous les jours depuis le 2026-11-07, sans perte de données. Phase 3 franchie le 2026-11-08 : les 9 essais de `docs/ESSAI-EXTENSION.md` validés par l'utilisateur sous Firefox, Chrome et Edge, ainsi que CCleaner Browser (Chromium). Phase 4 franchie le 2026-11-09, déclarée par l'utilisateur : la porte se jugeait sur deux appareils réels, une tablette Teclast T70 (Android 15) et un Galaxy S25 Ultra (Android 16), sans émulateur (décision de l'utilisateur du 2026-11-08) ; Android 8 à 14 (N-08) restent sans essai sur appareil. Essais de la porte faits le 2026-11-09 (section 7.15) : DVD Debian de 3,7 Gio mené à terme avec l'empreinte publiée sur les deux appareils, à travers un redémarrage sur la tablette et un arrêt brutal du processus sur le téléphone, passé entre-temps à Android 17 ; Android 17 accepté par l'utilisateur à la place d'Android 16. Phase 5 franchie le 2026-11-10, déclarée par l'utilisateur après la campagne du même jour (section 9.1 : tests d'intégration vidéo et torrent, bancs, essais réels, fuzzing des `.torrent`, licences) ; restent pour plus tard les essais de l'extension sous Firefox et Chrome, le partage d'un torrent et l'ouverture d'un `.torrent` depuis Fichiers sur Android. Phase 6 franchie le 2026-11-12, déclarée par l'utilisateur sur la revue de sécurité de l'interface distante, des plugins et du canal local (`docs/SECURITE.md`, six constats corrigés) et sur la campagne du même jour (bancs, fuzzing long, essais réels sous Windows et Linux). Phase 7 franchie le 2026-12-01, déclarée par l'utilisateur sur les tests bloquants de la section 9.1 : campagne de la porte du 2026-11-25 (1 000 reprises sur 1 Gio sous Windows et Linux, performance face à aria2, essais réels), refaite pour les reprises le 2026-12-01 sur le code de la version 0.1.0, et intégration continue verte (Windows, Linux, ARM64, émulateur Android, banc face à aria2) ; installateurs Windows non signés (décision du 2026-11-26). Version 0.1.0 publiée le 2026-12-02, après l'audit du Grabber (`docs/AUDIT-GRABBER.md`). Version 0.1.1 publiée le 2026-12-03 : mise à jour de bout en bout essayée depuis une installation en 0.1.0 (proposée, installée sur accord, application et moteur en 0.1.1 ; `docs/PUBLICATION.md`, section 6 bis). Version 0.2.0 publiée le 2026-12-07 (commit 2f5ff59), refaite après l'audit de la bibliothèque (`docs/AUDIT-BIBLIOTHEQUE.md`), sans `.xpi` : Mozilla ne l'avait pas encore validée après 24 heures (décision de l'utilisateur) ; mise à jour réussie depuis l'installation 0.1.1 de l'utilisateur, base migrée de la version 21 à la 27 après sa copie `auro.db.bak-v21` (`docs/PUBLICATION.md`, section 6 ter). Version 0.2.1 publiée le 2026-12-08 (commit 2794c19 ; constats B2 et B4 de l'audit) et version 0.2.2 le 2026-12-10 (commit 1a935ee ; détection des vidéos), chacune installée par mise à jour sur l'installation de l'utilisateur (`docs/PUBLICATION.md`, sections 6 quater et 6 quinquies). Phase 8 franchie le 2026-12-12, déclarée par l'utilisateur. La 0.2.0 a été publiée avant la porte, et non après comme le prévoyait cette feuille de route (décision de l'utilisateur du 2026-12-05) : l'usage quotidien de la porte s'est jugé sur la version publiée. Critères tenus : usage quotidien de l'application installée depuis la 0.2.0 (2026-12-07), sans perte ; bancs de reprise verts (campagne du 2026-12-05 sur le commit 36ce84f, section 9.1, et campagne longue du 2026-12-10 sur le code de la 0.2.2 : 1 000 reprises sur 1 Gio, bancs d'`aurod`, des copies de sites, des vidéos et des torrents, sous Windows et Linux) ; migration essayée sur une base fabriquée par la 0.1.1, le 2026-12-05 (migrations 1 à 27) puis le 2026-12-12 sur le code du jour (commit 4a8654a, migrations 1 à 29) : contenu d'avant intact, bibliothèque utilisable sur la base migrée (adresses, filtres, « déjà téléchargé », reprise vérifiée par SHA-256, tags et note, fichier introuvable puis retrouvé, projet et flux), et la 0.1.1 refuse la base migrée sans la toucher.

Phase 9, plan du 2026-12-14 (validé par l'utilisateur après un document de suggestions) : 1. recherche à syntaxe (section 7.23, « Recherche à syntaxe ») ; 2. statistiques (section 7.23, « Statistiques ») ; 3. abonnements vidéo par flux (section 7.23, « Abonnements vidéo ») ; 4. notifications ntfy, Gotify et webhook générique (section 7.24 ; courriel plus tard) ; 5. contenu des archives sans extraction (ZIP, aperçu par plage avant le téléchargement ; 7z ; pas de RAR, dont le lecteur n'est pas libre ; lecteurs passés au fuzzing ; décisions du 2026-12-15, section 7.25 : ZIP et 7z avant et après le téléchargement, RAR finalement retenu (en-têtes seulement, par notre lecteur, sans le décompresseur de RARLAB) et TAR (compressés compris) après, alertes, page, extension, Android et CLI) ; 6. préréglages antivirus (ClamAV, Defender) avec un état sain ou suspect, VirusTotal seulement sur choix explicite (aucune télémétrie) (décisions du 2026-12-16, section 7.26 : chaque fichier fini sur réglage global, avant la commande de fin ; suspect marqué, tâche terminée, jamais ouvert ; erreur d'analyse sans échec ; VirusTotal par un bouton, empreinte seule ; toutes les tâches sauf les copies de sites ; Defender, ClamAV ou un autre programme ; « Analyser » à la demande, bureau seulement) ; 7. export et import des réglages (projets, flux, règles, tags) à la place d'une synchronisation dans le nuage. Écartés ou bien plus tard : synchronisation dans le nuage, classement par IA, OCR, catalogue à la manière d'un serveur multimédia (s'y relier par les règles), téléchargement différentiel. Chaque étape commence par les choix de détail posés à l'utilisateur, écrits ici avant le code.

Phase 7, plan du 2026-11-12 (décisions de l'utilisateur) : contrat du protocole (schémas JSON, client de la version précédente) ; journaux et diagnostic (N-12) ; exigences S entrées dans la v1 : proxy (F-07), règles de rangement et commande de fin (F-32, F-34), segment fautif (F-12), FTP, FTPS et SFTP (F-08) ; accessibilité (contrôles WCAG 2.2 AA et tests automatiques, essais réels NVDA, Orca et TalkBack par l'utilisateur) ; dépôt GitHub et intégration continue (Windows, Linux, émulateur Android), ARM64 construits sans essai sur matériel réel, installateurs Windows signés par SignPath (rendue facultative le 2026-11-18), mise à jour du bureau signée, proposée au plus une fois par jour et installée sur accord ; guide de l'utilisateur en français et en anglais ; porte : tous les tests bloquants de la section 9.1, dont le banc de 1 000 reprises sur 1 Gio.

Hors plan, demande de l'utilisateur du 2026-11-26 : exploration d'un site, à la manière du « Grabber » d'IDM (F-42, section 7.18 bis), en trois étapes : A. exploration (conçue le 2026-11-26 ; A1 moteur, protocole et CLI, A2 bureau et page, A3 essais réels) ; B. copie du site pour la navigation hors ligne (F-43, section 7.18 ter, conçue le 2026-11-26 ; B1 moteur, B2 protocole et CLI, B3 bureau et page, B4 essais réels) ; C. projets enregistrés et programmés (F-44, section 7.18 quater, conçue le 2026-11-27 ; C1 moteur, C2 protocole et CLI, C3 bureau et page, C4 essais réels).

En phase 1, la ligne de commande appelle le moteur comme une bibliothèque ; l'API JSON-RPC (section 6) arrive en phase 2, avec l'application de bureau.

Les deux points les plus incertains, l'écriture sur le stockage Android et la capture dans le navigateur, sont testés dans les phases 1 et 3, avant que le reste du produit ne dépende d'eux.
