# Android

L'application Android contient le même moteur que la version de bureau : téléchargements
HTTP(S), FTP(S), SFTP et torrents, avec la même reprise sûre. La vidéo de sites (yt-dlp) n'y
est pas.

## Ajouter

- **Ajouter**, puis l'adresse : `https://…`, `ftp://…`, `sftp://…` ou un lien magnet.
- **Partager** un lien depuis une autre application (navigateur, messagerie), ou **ouvrir**
  un lien magnet ou un fichier `.torrent` avec AuroDownloader : il est ajouté directement.

Les fichiers vont dans `Download/AuroDownloader`, où les autres applications les voient, ou
dans le dossier choisi dans les Réglages. **Changer de dossier…**, dans la boîte d'ajout, en
choisit un autre pour ce téléchargement seul.

## La liste et les détails

Touchez un téléchargement pour ses détails : statut, taille, débit, temps restant, empreinte ;
Pause, Reprendre, Relancer, Annuler le téléchargement, Retirer de la liste, Ouvrir ;
pour un torrent, le choix de ses fichiers ; pour un serveur SFTP inconnu, l'empreinte de sa
clé et « Accepter la clé… ».

## Contenu d'une archive

**Voir le contenu** montre les fichiers d'une archive (`.zip`, `.7z`, `.rar`, `.tar.gz`…)
sans l'extraire, comme la boîte [Contenu de
l'archive](03-telechargements.md#contenu-dune-archive) de la version de bureau : format,
nombre d'entrées, tailles, alertes (programmes, chemins dangereux, bombe de décompression,
fichiers protégés par mot de passe), puis chaque entrée avec sa taille, sa date et ses
marques. Le bouton est :

- dans la boîte d'ajout, pour une seule adresse écrite, avant de la télécharger (ZIP et 7z
  d'un serveur qui accepte la lecture par morceaux ; sinon « Le contenu sera visible après le
  téléchargement ») ; la flèche de retour ramène la boîte, avec son adresse ;
- dans les détails d'un téléchargement terminé dont le nom porte une extension d'archive ;
- sous chaque fichier d'archive reçu d'un torrent.

La liste montre 10 000 entrées au plus, sans tri ni filtre. Un fichier enregistré dans un
dossier choisi par le sélecteur du système se lit s'il est sur l'appareil (mémoire interne,
carte SD) ; sur un stockage en ligne (Drive, Nextcloud…), l'écran le dit et rien n'est
retéléchargé.

## En arrière-plan

Un téléchargement continue quand l'application est fermée : une notification montre
l'avancement, avec « Tout mettre en pause ». Android peut demander d'autoriser les
notifications au premier téléchargement.

## Réglages

- **Dossier des téléchargements** (`Download/AuroDownloader` au départ) : **Changer de
  dossier…** ouvre le sélecteur de dossiers d'Android, **Revenir au dossier par défaut** le
  remet. Sous `Download` ou `Documents`, AuroDownloader écrit directement dans le dossier.
  Ailleurs (carte SD, Nextcloud, Google Drive…), il télécharge d'abord dans son propre
  dossier, puis copie le fichier à la fin : la ligne dit « Copie vers … » pendant la copie,
  et le téléchargement n'est terminé qu'une fois copié. Sur la mémoire de l'appareil, une
  carte SD ou une clé USB, la copie est ensuite relue et comparée au fichier téléchargé : une
  carte défectueuse donne un échec plutôt qu'un fichier abîmé. Si la copie échoue (carte
  retirée, accès retiré, plus de place, copie relue différente), le fichier reste chez
  AuroDownloader, et **Relancer** refait
  seulement la copie. Les torrents ne vont pas vers un tel dossier : ils vont dans
  `Download/AuroDownloader`, et l'application le dit. Les téléchargements déjà ajoutés
  gardent leur dossier.
- **Limite de débit globale**.
- **Chercher l'empreinte à côté du fichier**, **Réserver la place de chaque fichier**.
- **Wi-Fi seulement** : téléchargements seulement en Wi-Fi (ou Ethernet), jamais sur les
  données mobiles. Un Wi-Fi facturé, comme le partage de connexion d'un téléphone, compte
  comme du Wi-Fi.
- **Reprendre après le redémarrage de l'appareil** : les téléchargements inachevés
  reprennent, ou une notification propose de les reprendre (Android 14 et plus).
- **BitTorrent** : partage après le téléchargement, limite d'envoi. Rien n'est partagé sur une
  connexion facturée au volume.

Pour passer par un VPN, utilisez celui d'Android : il vaut pour toute l'application.
