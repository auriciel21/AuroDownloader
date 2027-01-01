# Options

« Options » ouvre les réglages, en rubriques. Les flèches gauche et droite passent d'une
rubrique à l'autre.

## Général

- **Langue** : « Langue du système », Français ou English ; la fenêtre change aussitôt.
- **Démarrer avec la session, dans la zone de notification**.
- **Fermer la fenêtre la replie dans la zone de notification** : sinon, fermer la fenêtre
  quitte l'application (les téléchargements continuent, par le moteur).
- **Afficher la fenêtre au premier plan quand un téléchargement est ajouté** (par le
  navigateur ou la ligne de commande).
- **Afficher la fenêtre au premier plan quand un téléchargement en file démarre** : quand
  une place se libère dans sa file, ou à l'ouverture de sa plage horaire. Pas pour une
  nouvelle tentative après une erreur passagère, ni pour les téléchargements qui reprennent
  à l'ouverture de la session.
- **Proposer d'ajouter les liens copiés** : voir [Analyse de liens](06-liens.md#liens-copiés).
- **Mises à jour** : « Rechercher les mises à jour » (à chaque lancement, puis une fois par
  jour, auprès de GitHub, qui voit l'adresse IP et la version utilisée, rien d'autre) et
  « Rechercher maintenant ». Une version nouvelle s'affiche dans « Nouvelle version », avec
  ses « Nouveautés » : « Installer et redémarrer » (Windows, AppImage), « Ouvrir la page de la
  version » (paquet `.deb`), ou « Plus tard » (elle revient au lancement suivant, tant
  qu'elle n'est pas installée). La mise à jour est vérifiée par sa signature ;
  rien ne s'installe sans votre accord. Pendant l'installation, l'application se ferme, puis
  redémarre, et les téléchargements reprennent.
- **Navigateurs** : Firefox, Edge et Chrome trouvés sur l'ordinateur ; « Installer
  l'extension » (Firefox, Edge) ou « Installer à la main », et « Ouvrir le dossier des
  extensions » ; voir [Extension de navigateur](09-extension.md#installer).
- **Réglages** : voir [Exporter et importer les réglages](#exporter-et-importer-les-réglages).

### Exporter et importer les réglages

Un fichier garde les réglages d'AuroDownloader, pour les recopier sur une autre machine ou
les retrouver après une réinstallation. Absent de l'interface distante (portée
d'administration), comme `auro settings` en ligne de commande.

**Exporter les réglages…** ouvre la boîte « Exporter les réglages », avec quatre groupes
cochés : « Réglages du moteur, plages horaires et files » (dossier, limites, torrents,
vidéo, bibliothèque, journaux, proxy, antivirus), « Règles de rangement et projets »,
« Notifications, identifiants de sites et clés SSH », « Tags et notes de la bibliothèque ».
**Enregistrer…** demande où écrire le fichier JSON. Aucun mot de passe, jeton ni clé n'y
est écrit, ni l'accès à distance, ni les plugins ; gardez-le pour vous tout de même : il
contient les adresses de vos notifications et de votre bibliothèque.

**Importer des réglages…** demande le fichier, puis montre la boîte « Importer des
réglages » : d'où vient le fichier (date, système, version), les groupes « À importer »
que le fichier contient, avec leur nombre de changements, et **Ce qui changera**, groupe par groupe : chaque
**Ajout**, **Remplacement** (avec ce qui change) et élément **Écarté** (avec la raison :
dossier absent de cette machine, chemin d'un autre système, réglage inconnu de cette
version…). Rien n'est écrit avant **Importer**. Décocher un groupe le laisse de côté :
après l'import, il est marqué « (non importé) ».

L'import ajoute et remplace, sans rien supprimer de cette machine. Par prudence :

- une règle avec une commande de fin, l'antivirus « Autre programme », une plage horaire
  qui met en veille ou éteint et toute destination de notification ajoutée ou modifiée
  arrivent désactivés ; le programme et ses arguments sont montrés dans l'aperçu ;
- une règle qui extrait les archives arrive sans leur mise à la corbeille, sauf si la règle du
  même nom de cette machine le fait déjà : à cocher à la main ;
- un projet programmé arrive en pause (« Reprendre », dans la boîte « Projets ») ;
- une clé SSH n'est ajoutée que si le serveur n'en a pas déjà une ; une autre clé déjà
  acceptée n'est jamais remplacée ;
- une durée de conservation de la bibliothèque plus courte que celle de cette machine n'est
  pas importée (les entrées plus anciennes seraient effacées) : à régler à la main ;
- l'envoi en clair du mot de passe d'un site n'est jamais activé par un import.

L'aperçu montre les valeurs : pour un remplacement, l'ancienne et la nouvelle valeur de chaque
champ ; pour un ajout, ce qui agira sur cette machine (adresse du proxy, types et dossier d'une
règle, page et dossier d'un projet, adresse d'une notification). Les relire avant
**Importer**, surtout pour un fichier venu d'ailleurs.

Après l'import, la boîte montre **Ce qui a changé**. Les secrets qui existaient sur l'autre
machine (mot de passe du proxy, clé VirusTotal, jeton d'une notification, mot de passe d'un
site) ne sont jamais dans le fichier : ils restent listés sous la rubrique « Réglages »,
chacun avec **Saisir…**, qui ouvre la rubrique, ou la boîte des identifiants préremplie
(site et nom d'utilisateur). Une notification dont le fichier change l'adresse perd le jeton
de cette machine, à saisir de nouveau. **Effacer cette liste** la retire.

## Enregistrement

- **Dossier des nouveaux téléchargements**, quand aucun n'est choisi (extension, liens
  copiés, interface distante).
- **Réserver la place de chaque fichier dès le départ** (Linux seulement) : le disque plein
  se voit tout de suite, et le fichier est moins morcelé. Sous Windows, la place se prend au
  fil du téléchargement, qui commence ainsi tout de suite, même pour un très gros fichier.
- **Chercher l'empreinte à côté du fichier (SHA256SUMS, .sha256…)** : quand vous n'en donnez
  pas, AuroDownloader cherche l'empreinte publiée à côté du fichier, et la vérifie.

## Règles

Les [règles de rangement](07-organisation.md#règles-de-rangement) : Nouvelle…, Modifier…,
Monter, Descendre, Désactiver, Supprimer ; et, en dessous, les « Derniers rangements » [selon
l'âge](07-organisation.md#ranger-selon-lâge).

## Connexion

- **Limite de débit globale** : la même que dans la barre d'état.
- **Proxy** : « Celui du système » (par défaut), « Aucun (toujours en direct) », ou
  « Celui-ci : » avec :
  - **Adresse** : `http://hôte:port`, `https://hôte:port` ou `socks5://hôte:port` ;
  - **En direct pour (séparés par des virgules)** : les hôtes joints sans proxy
    (`localhost, nas.maison`) ;
  - **Identifiant (facultatif)** et **Mot de passe** (rangé dans le coffre du système) ;
  - **Appliquer** : enregistre le proxy.

  Les torrents ne passent jamais par le proxy ; la recherche des mises à jour prend celui du
  système.

## BitTorrent

- **Après le téléchargement, partager** : voir [Partage](04-torrents.md#partage).
- **Durée de partage au plus** : la limite de temps du partage, sans limite par défaut.
- **Limite d'envoi** : le débit d'envoi aux autres pairs.
- **Interface réseau des torrents (VPN)** : « Actualiser la liste » relit les interfaces de
  l'ordinateur.
- **Ouvrir le port d'écoute sur le routeur (UPnP)**.
- **Ouvrir les liens magnet et les fichiers .torrent avec AuroDownloader** : l'association,
  désactivée par défaut.

Le détail : [Torrents](04-torrents.md#réglages-options-bittorrent).

## Vidéo

- La version de yt-dlp et de ffmpeg ; « Installer yt-dlp et ffmpeg » tant qu'ils manquent,
  puis « Réinstaller » pour les télécharger de nouveau (par exemple s'ils sont abîmés).
- **Mettre à jour yt-dlp de lui-même** : au plus une fois par jour, signature vérifiée.

Le détail : [Vidéos](05-video.md).

## Identifiants de sites

- **Identifiants** d'un site (Nouveau…, Modifier…, Supprimer), dans la boîte « Identifiants
  d'un site » : **Site**, **Nom d'utilisateur**, **Mot de passe**, **Clé privée SSH (SFTP,
  facultative)** (« Parcourir… »), et « FTP : autoriser sans chiffrement ». Les mots de passe
  vont au coffre du système et ne ressortent jamais.
- **Clés des serveurs SSH** acceptées, avec leur empreinte ; « Oublier la clé ».

## Notifications

AuroDownloader peut prévenir votre téléphone ou un autre service quand un téléchargement se
termine ou échoue, même application fermée : c'est le moteur qui envoie les messages.

- **Destination** (Nouvelle…, Modifier…, Supprimer), dans la boîte « Destination des
  notifications » : **Nom**, **Service** (ntfy, Gotify ou « Adresse web (webhook) »),
  **Adresse**, **Jeton**.
  - ntfy : le serveur et le sujet, par exemple `https://ntfy.sh/un-sujet-difficile-a-deviner`,
    puis abonnez-vous à ce sujet dans l'application ntfy. Sans jeton, quiconque connaît le
    sujet lit les messages : choisissez-le long et imprévisible.
  - Gotify : l'adresse de votre serveur, et le jeton d'une application créée dans Gotify.
  - Adresse web : reçoit chaque message en JSON, par une requête POST (format décrit dans
    `docs/protocol/webhook.json`).
- Le jeton va au coffre et n'est jamais affiché ; en modifiant une destination, laissez le
  champ vide pour le garder, ou cochez « Retirer le jeton enregistré ». Un jeton ne part en
  `http://` que vers le réseau local.
- **Prévenir pour** : « Chaque téléchargement terminé », « Chaque échec », « Les nouveautés
  d'un flux ou d'un projet », « Plus rien à télécharger », « Place manquante sur le disque »,
  « Un fichier jugé suspect par l'antivirus », « Un rangement selon l'âge » (un fichier
  déplacé ou mis à la corbeille par une [règle](#règles)).
  Une destination nouvelle prévient des échecs, des nouveautés, de la place manquante et des
  fichiers suspects (avec le nom de la menace, voir [Antivirus](#antivirus)).
- Les messages rapprochés sont regroupés (30 secondes), et une destination reçoit 30 messages
  par heure au plus.
- Les messages donnent le nom et la taille des fichiers, jamais leur adresse ni leur
  dossier. Un échec donne sa cause (« délai dépassé ») et son détail, adresses, chemins et
  nom d'utilisateur masqués. **Discrète** : les nombres seulement, sans aucun nom de
  fichier ni détail. **Langue des
  messages** : français ou anglais.
- « Envoyer un essai » envoie aussitôt un message ; la rubrique montre le dernier envoi
  réussi ou la dernière erreur de la destination choisie.

## Antivirus

Un antivirus de cet ordinateur peut analyser chaque fichier téléchargé. Un fichier jugé
suspect est marqué « Suspect » dans la liste et la bibliothèque, et AuroDownloader ne l'ouvre
jamais (« Ouvrir le dossier » reste possible) ; un torrent suspect n'est pas partagé, et la
commande de fin d'une [règle](#règles) n'est pas lancée sur un fichier suspect.

- **Antivirus** : Aucun, Microsoft Defender (Windows), ClamAV (`clamdscan` si son service
  tourne, sinon `clamscan`), ou « Autre programme » : **Programme (chemin complet)** et
  **Arguments, un par ligne**, où `{chemin}` devient le fichier analysé (`{dossier}` : son
  dossier ; `{nom}` : son nom). Code de sortie 0 : sain ; 1 : suspect ; autre : erreur.
  Jamais un script `.bat` ou `.cmd`, ni un shell.
- **Délai d'une analyse, en minutes** (10 par défaut) : au-delà, l'analyse s'arrête, « Non
  analysé : délai dépassé ».
- **Analyser chaque fichier téléchargé** : après le calcul de l'empreinte, avant la commande
  de fin de sa règle (statut « Analyse antivirus en cours »). Les pages d'une copie de site
  ne sont pas analysées, ses fichiers cochés le sont ; d'une vidéo, le fichier final
  seulement. Un antivirus absent, en erreur ou trop lent ne fait jamais échouer le
  téléchargement : il finit « Non analysé », avec la raison.
- « Enregistrer », puis « Essayer » : AuroDownloader fait analyser un petit fichier sans
  danger, aussitôt effacé ; l'antivirus doit répondre « sain ». Rien n'est enregistré par
  l'essai.
- « Analyser », dans les Propriétés et la bibliothèque, marche même sans la case, dès qu'un
  antivirus est choisi.
- Microsoft Defender garde sa propre quarantaine : un fichier qu'il retire devient
  « (introuvable) » dans la bibliothèque. Si un autre antivirus remplace Defender, choisissez
  « Autre programme » avec l'outil en ligne de commande de cet antivirus.

**VirusTotal** : « Chercher sur VirusTotal » envoie l'empreinte SHA-256 du fichier, jamais le
fichier ni son nom, avec votre clé (compte gratuit sur virustotal.com, « API key » de votre
profil). Collez-la dans **Clé VirusTotal**, puis « Enregistrer la clé » : elle est rangée
dans le coffre du système et n'est jamais affichée ; « Retirer la clé enregistrée » l'efface.
La réponse donne combien d'antivirus jugent le fichier malveillant ou suspect, et la date de
leur dernière analyse ; un fichier inconnu de VirusTotal n'y est pas envoyé. Une clé gratuite
a une limite de requêtes par minute et par jour.

## Plugins

Un plugin d'hébergeur transforme la page d'un hébergeur de fichiers en liens directs.

- « Installer un plugin… » : choisissez un fichier `.wasm`. Avant l'installation,
  AuroDownloader montre son nom, son auteur, les pages qu'il prend en charge, les domaines
  qu'il contactera et son empreinte : n'installez que des plugins de confiance.
- Un plugin tourne isolé : il ne voit ni vos fichiers, ni vos mots de passe, ni vos cookies,
  et ne contacte que ses domaines déclarés.
- Désactiver, Retirer. Une nouvelle version qui demande plus de domaines redemande votre
  accord.

## Accès à distance

- **Piloter les téléchargements depuis un autre appareil**, **Adresse d'écoute**
  (« Actualiser la liste ») et **Port**.
- Le certificat en place et son empreinte ; « Utiliser mon certificat… » (boîte « Certificat
  fourni » : « Certificat (chaîne comprise) » et « Clé privée », puis « Utiliser ») ;
  « Revenir au certificat d'AuroDownloader ».
- **Appareils** : chacun avec ses droits et sa dernière utilisation ; « Ajouter un
  appareil… », « Retirer ».

Le détail : [Accès à distance](11-acces-distant.md).

## À propos

- La version d'AuroDownloader.
- **Détail des journaux** : Erreurs seulement, Erreurs et avertissements, Ordinaire
  (conseillé), Détaillé, pour un dépannage.
- **Exporter un diagnostic…** : voir [Dépannage](14-depannage.md#diagnostic).
- **Quitter et arrêter les téléchargements**.
