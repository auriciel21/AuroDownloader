# Android

L'application Android contient le même moteur que la version de bureau : téléchargements
HTTP(S), FTP(S), SFTP et torrents, avec la même reprise sûre. La vidéo de sites (yt-dlp) n'y
est pas.

## Ajouter

- **Ajouter**, puis l'adresse : `https://…`, `ftp://…`, `sftp://…` ou un lien magnet.
- **Partager** un lien depuis une autre application (navigateur, messagerie), ou **ouvrir**
  un lien magnet ou un fichier `.torrent` avec AuroDownloader : il est ajouté directement.
- Un **Metalink** (`.meta4` ou `.metalink`), par son adresse (écrite ou partagée), ou choisi par
  **Choisir un fichier .torrent ou Metalink…** : l'application montre les fichiers qu'il décrit,
  à cocher, puis **Ajouter**. Ceux déjà téléchargés sont marqués et décochés ; ceux qui ne
  peuvent pas l'être sont montrés avec la raison. Certaines applications de
  fichiers proposent aussi AuroDownloader pour ouvrir ou partager un Metalink, d'autres non.
- **Analyser les liens…**, dans la boîte d'ajout, ou l'entrée **Analyser les liens** du menu
  « Partager » d'Android : au lieu d'ajouter l'adresse, l'application lit cette page et montre
  ses liens de fichiers, avec leur taille. Filtrez par type ou par nom, cochez, choisissez le
  dossier, puis **Ajouter**. Seuls les liens montrés et cochés sont ajoutés ; ceux déjà
  téléchargés sont marqués et décochés. La page est lue sans exécuter son JavaScript, et ses
  pages liées ne sont pas parcourues : pour un site entier, voyez l'onglet **Projets**.
- Une adresse déjà téléchargée (dans la bibliothèque) n'est pas ajoutée d'office : l'application
  montre le fichier trouvé et demande « Télécharger quand même ? » (**Télécharger** ou
  **Annuler**). Un téléchargement qui trouve, avant de commencer, un fichier de même nom et de
  même taille dans la bibliothèque s'arrête « déjà dans la bibliothèque » : **Reprendre** le
  télécharge quand même.

Les fichiers vont dans `Download/AuroDownloader`, où les autres applications les voient, ou
dans le dossier choisi dans les Réglages. **Changer de dossier…**, dans la boîte d'ajout, en
choisit un autre pour ce téléchargement seul.

## La liste et les détails

Touchez un téléchargement pour ses détails : statut, taille, débit, temps restant, empreinte ;
Pause, Reprendre, Relancer, Annuler le téléchargement, Retirer de la liste, Ouvrir ;
pour un téléchargement terminé, ses tags et sa note, avec **Tags et note** pour les changer, et
**Chercher sur VirusTotal** ;
pour un fichier HTTP(S) pas encore terminé, **Ajouter un miroir…** (une autre adresse du même
fichier) et, dès qu'il y en a plusieurs, ses **Sources** et leur état ;
pour un torrent, le choix de ses fichiers ; pour un serveur SFTP inconnu, l'empreinte de sa
clé et « Accepter la clé… ».

## Bibliothèque

L'onglet **Bibliothèque**, en bas de l'écran, montre les téléchargements finis, même retirés de
la liste, les plus récents d'abord, comme la [bibliothèque](07-organisation.md#bibliothèque) de
la version de bureau.

- **Rechercher** : la même [syntaxe](07-organisation.md#syntaxe-de-la-recherche) que sur le
  bureau (`site:`, `ext:`, `type:`, `fichier:`, `depuis:30j`, `doublon`…) ; le bouton **?** en
  rappelle l'essentiel. Un torrent trouvé par un de ses fichiers le dit sous son nom
  (« Contient : notice.pdf et 3 autres ») ; sa fiche montre les premiers.
- Puces **Type** (Vidéos, Musique, Documents, Archives, Images, Programmes) et **Période**
  (7 jours, 30 jours, 1 an) : une de chaque au plus, avec la recherche.
- Une entrée dit « Introuvable » si son fichier a été déplacé ou effacé, « Suspect » si
  l'antivirus l'a jugé ainsi, « Échec » ou « Annulé ».
- Touchez une entrée pour sa **Fiche** : taille, date, site, adresse, page d'origine,
  emplacement, SHA-256, analyse antivirus, tags et note ; puis **Ouvrir**, **Partager**
  (jamais un fichier suspect), **Ouvrir la page d'origine**, **Copier l'adresse**, **Tags et
  note**, **Chercher sur VirusTotal**, **Voir le contenu** et **Extraire…** (archive présente), **Retélécharger** (pas une
  vidéo ni une copie de site), **Effacer le fichier** (après
  confirmation ; l'entrée reste, « Introuvable » ; refusé tant que le téléchargement est en
  cours ou partage) et **Retirer de la bibliothèque** (après confirmation ; le fichier reste).
- **Statistiques** : nombre, volume et vitesse moyenne, en tout puis par mois, par type et par
  site, selon la recherche et les puces.

« Le retrouver » n'existe que sur le bureau et dans la ligne de commande.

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
- sous chaque fichier d'archive reçu d'un torrent ;
- dans la fiche d'une entrée de la bibliothèque dont le fichier est là.

La liste montre 10 000 entrées au plus, sans tri ni filtre. Un fichier enregistré dans un
dossier choisi par le sélecteur du système se lit s'il est sur l'appareil (mémoire interne,
carte SD) ; sur un stockage en ligne (Drive, Nextcloud…), l'écran le dit et rien n'est
retéléchargé.

## Extraire une archive

**Extraire…** se trouve à côté de **Voir le contenu** (sauf pour un RAR, qui se lit sans
s'extraire), et dans l'écran du contenu. L'écran **Extraire l'archive** fonctionne comme la
boîte [Extraire une archive](03-telechargements.md#extraire-une-archive) de la version de
bureau : il lit d'abord la liste et montre ses alertes, puis

- **Mot de passe de l'archive**, quand des fichiers ou la liste sont protégés : laissé vide,
  les fichiers protégés sont sautés ; jamais enregistré ; un mot de passe faux le dit sous le
  champ, et rien n'est extrait ;
- **Extraire quand même**, quand une bombe de décompression est signalée ;
- **Supprimer l'archive ensuite** (décochée au départ ; jamais pour un fichier d'un torrent) :
  la suppression est définitive, Android n'ayant pas de corbeille, et n'a lieu qu'après une
  extraction complète : l'archive reste, et l'écran le dit, si des entrées n'ont pas été
  extraites ou si elle a changé entre-temps. La tâche et la bibliothèque marquent ensuite
  l'archive introuvable.

**Extraire** lance l'extraction (deux à la fois, les suivantes attendent) dans un dossier neuf
à côté de l'archive, à son nom (numéroté s'il est pris) : rien n'est remplacé. L'écran montre
l'avancement et **Annuler l'extraction** ; le quitter ne l'arrête pas, et elle continue
application fermée, sous la notification. À la fin : le dossier, le nombre de fichiers et de
dossiers, et ce qui a été sauté ou renommé. Une archive enregistrée dans un dossier choisi par
le sélecteur (carte SD…) est extraite d'abord chez AuroDownloader, puis copiée à côté d'elle,
chaque fichier relu ; « copie dans le dossier de l'archive » s'affiche pendant ce temps, et
rien n'apparaît sous le nom final avant la fin. Sur un stockage en ligne, l'extraction est
refusée. Les fichiers extraits dans un dossier ordinaire apparaissent dans les autres
applications (Fichiers, Galerie). **Dernière extraction**, dans les détails et la fiche,
rappelle la dernière, sa date et son résultat.

## Projets

L'onglet **Projets**, en bas de l'écran, montre les [projets](06-liens.md#projets--explorations-enregistrées-et-programmées)
et les [flux](06-liens.md#flux-rss-atom-et-podcasts) de la version de bureau : ceux créés ici, et
ceux ramenés par **Importer des réglages…**. Chaque ligne dit sa sorte, son programme, son
dernier et son prochain passage. Touchez-la pour **Lancer maintenant**, **Mettre en pause**
(ou **Reprendre**), **Modifier…** ou **Supprimer…** ; les fichiers déjà téléchargés restent.

**Nouveau projet** crée l'une de deux sortes :

- **Fichiers d'une page** : l'**Adresse de la page**, les **Types de fichiers** (puces) ou
  **Autres extensions**, la **Profondeur** (1 : les liens de la page seulement ; jusqu'à 5 :
  les pages liées du même site, puis les leurs) et **Nouveaux fichiers seulement**, pour
  surveiller une page ;
- **Flux RSS ou Atom** : l'adresse du flux (ou d'une page qui l'annonce), les types de
  fichiers à prendre, et les **Éléments pris au premier passage**.

Le **Programme** est **À la main**, **À heure fixe** (heure et jours ; aucun jour : une seule
fois) ou **À intervalle** (de 15 minutes à 7 jours). Android ne réveille pas l'application :
un projet passe quand elle tourne avec le réseau, ouverte ou pendant un téléchargement, une
seule fois même s'il a manqué plusieurs passages. Un nouveau projet va dans le dossier des
téléchargements, sous un sous-dossier à son nom (dans `Download/AuroDownloader` si ce dossier
est sur une carte SD ou en ligne). Une copie complète d'un site, faite au bureau, se lance,
se met en pause et se supprime ici ; elle se modifie au bureau. Un abonnement vidéo se lance
seulement depuis le bureau.

## En arrière-plan

Un téléchargement continue quand l'application est fermée : une notification montre
l'avancement, avec « Tout mettre en pause ». Une extraction d'archive aussi, jusqu'à sa fin. Android peut demander d'autoriser les
notifications au premier téléchargement.

## Nouvelle version

Quand vous ouvrez l'application, elle regarde sur GitHub, une fois par jour au plus, si une
version plus récente existe (à partir de la 0.6.0). Un bandeau l'annonce en haut des
téléchargements : **Plus tard** le cache jusqu'à la version suivante, **Voir** montre les
nouveautés. Ensuite :

1. **Télécharger** : la nouvelle version arrive comme un téléchargement ordinaire (reprise,
   « Wi-Fi seulement »), et son empreinte est vérifiée.
2. **Autoriser…**, la première fois : Android demande de laisser AuroDownloader installer des
   applications. Activez ce réglage, puis revenez dans l'application.
3. **Installer** : Android demande votre accord. L'application se ferme pendant l'installation ;
   rouvrez-la, et les téléchargements en cours reprennent.

Vos téléchargements, vos réglages et votre bibliothèque restent. Android refuse une version qui
ne serait pas signée par la même clé. Certains antivirus signalent qu'une application peut en
installer une autre : ici, seulement elle-même. **Ouvrir la page de la version** permet toujours
de prendre l'APK à la main.

Dans les **Réglages**, **Rechercher les nouvelles versions** coupe cette recherche, et
**Rechercher maintenant** la lance.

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
- **BitTorrent** : partage après le téléchargement, durée de partage au plus, limite d'envoi. Rien
  n'est partagé sur une connexion facturée au volume.

Pour passer par un VPN, utilisez celui d'Android : il vaut pour toute l'application.

### Comptes et réglages

En bas des **Réglages**, la rubrique **Comptes et réglages** ouvre cinq écrans.

- **Identifiants de sites** : un nom et un mot de passe pour un site qui en demande un (HTTP,
  FTP, SFTP). **Ajouter des identifiants** ouvre la boîte : **Site** (`exemple.org` vaut aussi
  pour ses sous-domaines ; `https://exemple.org/dossier` ne vaut que pour ce dossier), **Nom
  d'utilisateur**, **Mot de passe**. Pour SFTP, **Choisir une clé privée…** copie une clé dans
  l'application, qui la garde pour elle seule ; le mot de passe devient alors la phrase de passe
  de la clé. **FTP : autoriser sans chiffrement** n'est utile que pour un serveur FTP sans TLS :
  le mot de passe y passe en clair. Les mots de passe sont rangés dans le coffre de
  l'application et ne sont jamais affichés ; une ligne marquée « mot de passe à saisir » attend
  qu'on le saisisse de nouveau. Touchez une ligne pour la modifier ou **Retirer ces
  identifiants…**.
- **Clés SSH enregistrées** : les clés des serveurs SFTP que vous avez acceptées. **Retirer**
  oublie une clé : elle sera montrée de nouveau à la prochaine connexion, à accepter dans les
  détails du téléchargement.
- **Notifications** : prévenir un service ntfy, Gotify ou une adresse web (webhook) quand un
  téléchargement se termine, échoue, quand un flux a des nouveautés… (voir les
  [notifications](08-options.md#notifications) de la version de bureau). **Ajouter une destination**, puis le service, l'adresse, le jeton (rangé dans
  le coffre), les événements, la langue, **Discrète** (les nombres seulement). **Essayer**
  envoie un message d'essai. Sous Android, les messages partent quand l'application tourne avec
  le réseau.
- **Clé VirusTotal** : la clé de votre compte (gratuit) sur virustotal.com, rangée dans le coffre et
  jamais affichée. **Chercher sur VirusTotal**, dans les détails d'un téléchargement terminé et
  dans la fiche, demande alors l'avis de ses antivirus : seule l'empreinte SHA-256 du fichier est
  envoyée, jamais le fichier ni son nom. **Ouvrir le rapport** montre la page dans le
  navigateur. **Retirer la clé** l'efface.
- **Exporter et importer les réglages** : **Exporter les réglages…** écrit un fichier, à
  l'endroit choisi dans le sélecteur d'Android, sans aucun mot de passe, jeton ni clé.
  **Importer des réglages…** lit un fichier exporté ici ou par l'application de bureau, et
  montre d'abord **Ce qui changera**, groupe par groupe, avec les valeurs (l'adresse d'un proxy
  ou d'une notification, par exemple) : lisez-les si le fichier vient d'ailleurs. **Importer** applique ce qui est coché,
  en ajoutant et en remplaçant, sans rien supprimer. Sous Android, les règles de rangement et
  l'antivirus ne sont pas importés, et chaque projet va dans le dossier des téléchargements,
  dans un sous-dossier à son nom ; une destination de notification arrive désactivée et un
  projet programmé arrive en pause. Les secrets à fournir sont listés sous **À saisir après
  l'import** : **Saisir…** ouvre la boîte des identifiants ou de la notification.

Si **Mots de passe indisponibles** s'affiche dans cette rubrique, Android n'a pas rendu la clé
qui protège les mots de passe et les jetons. Rien n'est effacé, mais ils ne servent pas pour
cette fois : fermez l'application puis rouvrez-la, ou redémarrez l'appareil. Si le message
revient à chaque démarrage, **Repartir d'un coffre vide…** crée un coffre neuf au démarrage
suivant ; les mots de passe et les jetons sont alors à saisir de nouveau.

La dernière ligne, **À propos**, donne la version de l'application et celle du moteur.
