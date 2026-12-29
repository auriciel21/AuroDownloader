# Téléchargements

## Ajouter

La boîte « Ajouter des téléchargements » prend :

- des **adresses** `http://`, `https://`, `ftp://`, `ftps://` ou `sftp://`, une par ligne
  (plusieurs à la fois) ;
- des **liens magnet** (voir [Torrents](04-torrents.md)) ;
- des **fichiers `.torrent` ou Metalink** (« Choisir des fichiers .torrent ou Metalink… », ou
  glissés sur la fenêtre).

Champs facultatifs :

- **Miroirs**, un par ligne : d'autres adresses du même fichier. Chacun est vérifié (même
  taille, mêmes octets) avant de servir, et le téléchargement se répartit entre eux selon leur
  débit ; un miroir en panne est écarté.
- **Empreinte attendue** : SHA-256, SHA-1 ou MD5 (`sha256:…` ou la valeur seule). Le fichier
  ne prend son nom qu'une fois vérifié ; sinon, le téléchargement échoue avec « empreinte
  différente de celle attendue » et le fichier reste sous son nom provisoire.
- **Enregistrer dans** : le dossier (« Parcourir… » en choisit un autre).
- **Sous-dossier** : créé dans le dossier ci-dessus, par exemple `Musique/Album` ; utile depuis
  l'[interface distante](11-acces-distant.md), qui ne choisit pas de dossier.

« Démarrer » lance aussitôt les téléchargements ; « Télécharger plus tard » les ajoute en
pause. **Voir le contenu de l'archive**, avec une seule adresse dans le champ, montre ce
qu'elle contient avant de la télécharger (voir [Contenu d'une archive](#contenu-dune-archive)).

Si l'adresse est refusée, la boîte reste ouverte et dit pourquoi, le curseur dans le champ en
cause.

**Déjà téléchargé** : une adresse déjà dans la [bibliothèque](07-organisation.md#bibliothèque)
reste dans le champ, avec la date et l'emplacement du fichier ; cochez **Les télécharger quand
même**, puis « Démarrer », pour l'ajouter de nouveau. Un fichier de même nom et de même taille
venu d'une autre adresse s'arrête avant de télécharger, « En pause (déjà dans la
bibliothèque) » : ses Propriétés proposent **Le télécharger quand même** et **Voir dans la
bibliothèque** ; « Annuler » le retire.

Une page d'un hébergeur de fichiers pris en charge par un [plugin](08-options.md#plugins) est
lue par lui ; « Ajouter ces pages telles quelles, sans plugin » l'évite.

## Statuts

En attente (file pleine, ou plage horaire fermée), En cours, En pause, Nouvel essai bientôt
(coupure du réseau ou du serveur : AuroDownloader réessaie de lui-même), Vérification de
l'empreinte, Finition (la commande d'une [règle](07-organisation.md#règles-de-rangement)
tourne), Terminé, Échec (la raison est dite), Annulé, Partage (torrent), Suspect (l'antivirus
juge le fichier dangereux : voir [Antivirus](08-options.md#antivirus)).

Chaque fichier terminé passe par « Vérification de l'empreinte » : AuroDownloader le relit
une fois pour calculer son empreinte SHA-256, gardée dans l'historique (et comparée à
l'empreinte attendue, s'il y en a une, dans la même lecture). Pour un gros fichier, cela
prend quelques secondes de plus à la fin.

Un disque plein met le téléchargement en pause (« disque plein ») : il repart seul quand la
place revient.

## Propriétés

Double clic sur une ligne, Entrée, ou « Propriétés ». La boîte se met à jour pendant le
téléchargement.

- **En tête** : Fichier, Dossier, Adresse, Page d'origine (celle d'où vient le lien, par
  l'extension ou un plugin), Statut, Taille, Téléchargé, Débit, Temps restant, Ajouté le, Fini
  le, puis une barre d'avancement et une **carte** de ce qui est reçu, morceau par morceau.
- **Connexions** : le nombre de connexions de ce téléchargement (automatique par défaut :
  AuroDownloader en ajoute tant que le débit y gagne, en retire si le serveur sature, puis
  en réessaie une de plus toutes les 30 secondes).
- **Reprise possible** : si le serveur permet de reprendre là où le téléchargement s'est
  arrêté ; sinon, une reprise recommence au début.
- **Empreinte** : celle attendue, ou celle trouvée à côté du fichier, et si elle est vérifiée.
  **Morceaux** (Metalink) : leur nombre et leur taille, et combien ont été retéléchargés
  parce qu'ils étaient faux.
- **Envoyé aux autres pairs** (torrent) : ce qui a été partagé ; le statut donne le ratio.
- **Partagé pendant** (torrent) : le temps de partage actif.
- **Clé du serveur SSH** (SFTP) : l'empreinte d'une clé encore inconnue, et « Accepter la
  clé… » (voir plus bas).
- **Segments et connexions** : chaque morceau en cours (N°, Téléchargé, État) et la source
  qui l'envoie.
- **Sources** : la Principale et chaque Miroir, avec leur état (À vérifier, Bonne, Lente,
  Écartée) et leur Débit moyen. « Ajouter un miroir », puis
  « Ajouter » : une autre adresse du même fichier, vérifiée avant de servir ; un
  téléchargement en cours repart aussitôt avec elle.
- **Fichiers du torrent** : Télécharger (case), Fichier, Taille, Reçu, Contenu ; décochez ce
  que vous ne voulez pas, puis « Appliquer le choix ». La liste arrive avec les métadonnées du
  torrent, une fois qu'il a démarré. Le bouton « Contenu » d'une archive reçue en entier
  montre ce qu'elle contient, « Extraire… » l'extrait (jamais à la corbeille).
- **Contenu de l'archive** (archive terminée) : « Afficher le contenu », et « Extraire… » (voir
  [Extraire une archive](#extraire-une-archive)) ; grisés, avec « Fichier introuvable sur le
  disque. », si le fichier a été déplacé, effacé ou mis à la corbeille.
- **Dernière extraction** (archive déjà extraite, à la demande ou par une
  [règle](07-organisation.md#règles-de-rangement)) : sa date, le chemin du résultat, le nombre
  de fichiers et ce qui a été sauté, la corbeille, ou la raison d'un échec ou d'un refus ;
  « Afficher le résultat dans le dossier ».
- **Rangement selon l'âge** (fichier qu'une règle rangera ou a rangé) : le jour et la
  destination, ou pourquoi il est resté en place ; « Garder ce fichier » (voir [Ranger selon
  l'âge](07-organisation.md#ranger-selon-lâge)).
- **Analyse antivirus** (fichier terminé) : le verdict (Sain, Suspect et le nom de la menace,
  Non analysé et sa raison), l'antivirus et l'heure ; « Analyser » le fait analyser
  maintenant, « Chercher sur VirusTotal » demande l'avis de VirusTotal sur son empreinte (voir
  [Antivirus](08-options.md#antivirus)), puis « Ouvrir le rapport » montre sa page.
- **Débit maximal de ce téléchargement**, puis « Appliquer » : la limite globale s'applique
  aussi, la plus basse l'emporte. Pour un torrent, une nouvelle limite vaut à sa prochaine
  reprise.
- **Empreinte attendue**, puis « Enregistrer » : SHA-256, SHA-1 ou MD5 ; vide pour n'en
  vérifier aucune. Elle se change tant que le téléchargement n'est pas terminé. Après un échec
  d'empreinte, « Relancer » vérifie de nouveau le fichier reçu, sans le retélécharger.
- **En bas** : « Pause » (ou « Reprendre », « Relancer » après un échec, « Arrêter le
  partage » pour un torrent), « Annuler le téléchargement », et, une fois terminé, « Ouvrir »
  et « Afficher dans le dossier ». Un fichier suspect ne s'ouvre jamais : la boîte « Fichier
  suspect » le dit et propose « Ouvrir le dossier ».

## Contenu d'une archive

AuroDownloader montre ce que contient une archive sans rien extraire ni écrire :

- **avant le téléchargement**, à partir de son adresse (bouton « Voir le contenu de
  l'archive » d'« Ajouter ») : ZIP et 7z seulement, par quelques lectures de la fin du
  fichier. Pour un RAR, un TAR, un fichier compressé, un serveur qui ne permet pas de lire un
  morceau du fichier ou un répertoire trop grand, la boîte dit « Le contenu sera visible après
  le téléchargement » ;
- **après**, pour un fichier terminé en `.zip`, `.7z`, `.rar`, `.tar` (`.tar.gz`, `.tgz`,
  `.tar.xz`, `.tar.bz2`, `.tar.zst`…), `.gz`, `.xz`, `.bz2`, `.zst`, `.jar`, `.apk`, `.cbz` ou
  `.cbr` : « Contenu de l'archive… » du menu, « Afficher le contenu » des Propriétés, le
  bouton « Contenu » de chaque fichier d'un torrent, « Voir le contenu » de la
  [bibliothèque](07-organisation.md#bibliothèque).

La boîte **Contenu de l'archive** donne le format, le nombre d'entrées, la taille une fois
décompressée et celle de l'archive, puis les **alertes** :

- programmes ou scripts (`.exe`, `.msi`, `.bat`, `.sh`…) : ne les ouvrez que si la source est
  sûre ;
- chemins qui sortiraient du dossier à l'extraction (`../`, chemin absolu, lettre de
  lecteur) et liens ;
- bombe de décompression possible (plus de 100 fois la taille de l'archive, un fichier plus
  de 1 000 fois plus grand une fois décompressé) ou plus grande que la place libre du dossier ;
- fichiers protégés par mot de passe, liste protégée par mot de passe (noms illisibles),
  volume d'une archive en plusieurs volumes (liste de ce volume seulement), liste coupée
  (10 000 entrées au plus).

Puis le tableau Nom, Taille, Date : cliquez sur un titre de colonne pour trier (une seconde
fois pour l'ordre inverse) ; **Filtrer par nom** garde les entrées dont le chemin contient le
texte, sans tenir compte des majuscules ni des accents ; les marques « programme », « chemin
dangereux », « lien » et « chiffré » suivent le nom. Les 500 premières lignes s'affichent,
puis **Afficher plus**.

## Extraire une archive

Une archive terminée s'extrait depuis « Extraire l'archive… » du menu, « Extraire… » des
Propriétés (section « Contenu de l'archive »), le bouton « Extraire… » de chaque fichier
d'archive d'un torrent, celui de la boîte « Contenu de l'archive » ou « Extraire… » de la
[bibliothèque](07-organisation.md#bibliothèque). Formats : ZIP, 7z, TAR (compressé ou non) et
fichier compressé seul (`.gz`, `.xz`, `.bz2`, `.zst`) ; un RAR se liste, mais ne s'extrait pas.

La boîte **Extraire l'archive** lit d'abord la liste et montre ses alertes (voir plus haut),
puis :

- l'archive s'extrait **dans un dossier neuf à côté d'elle**, à son nom (`photos.zip` →
  `photos`, numéroté s'il est pris) ; rien n'est jamais remplacé. Un fichier compressé seul
  donne ce fichier (`image.iso.xz` → `image.iso`) ; une archive dont tout est dans un seul
  dossier ne crée pas de dossier de plus ;
- **Mot de passe de l'archive**, quand des fichiers ou la liste sont protégés : laissé vide,
  les fichiers protégés sont sautés (une archive toute protégée est refusée) ; faux, rien
  n'est écrit et le champ le dit. Le mot de passe n'est jamais enregistré ;
- **Extraire quand même**, quand une bombe de décompression est signalée : sans cette case,
  l'extraction est refusée ;
- **Mettre l'archive à la corbeille ensuite** : seulement après une extraction complète, jamais
  pour un fichier d'un torrent (il se partage) ni depuis l'interface distante ; la tâche et la
  bibliothèque marquent ensuite le fichier introuvable. L'archive reste, et la boîte dit
  pourquoi, si des entrées n'ont pas été extraites (elles n'existent alors que dans
  l'archive), si elle a changé depuis le début de l'extraction, ou si la corbeille la refuse
  (lecteur réseau, fichier trop grand).

Une archive que l'antivirus a jugée suspecte peut être extraite, mais la boîte le rappelle, et
AuroDownloader n'ouvre pas ce qui en sort.

**Extraire** lance l'extraction (deux à la fois, les suivantes attendent, 100 au plus ; une
même archive ne s'extrait qu'une fois à la fois), avec son
avancement et **Annuler l'extraction**. Elle se fait dans un dossier temporaire caché, puis
prend son nom d'un coup : une extraction annulée, en échec (archive abîmée, place
insuffisante) ou interrompue par l'arrêt du moteur ne laisse rien. Fermer la boîte ne l'arrête
pas. À la fin, la boîte donne le chemin, le nombre de fichiers, ce qui a été sauté (chemins
dangereux, liens, fichiers protégés, méthode de compression non prise en charge), renommé, et
les programmes ; **Ouvrir le dossier** le montre. Ce résultat reste ensuite dans « Dernière
extraction » des Propriétés et de la bibliothèque (la dernière seulement). Une
[règle](07-organisation.md#règles-de-rangement) peut aussi extraire chaque archive à la fin de
son téléchargement.

## FTP, FTPS et SFTP

- FTP sans chiffrement n'envoie jamais de mot de passe, sauf si vous l'autorisez pour ce site
  (« FTP : autoriser sans chiffrement », dans les
  [identifiants de sites](08-options.md#identifiants-de-sites)).
- SFTP : au premier contact, AuroDownloader montre l'**empreinte de la clé du serveur**, dans
  les Propriétés (« Clé du serveur SSH », « Accepter la clé… », qui demande « Accepter la clé
  de ce serveur ? »). Vérifiez-la auprès de l'administrateur du serveur avant de l'accepter ; les téléchargements de ce serveur
  reprennent ensuite. Une clé qui change bloque les téléchargements : c'est peut-être une
  attaque.
- Identifiants : nom et mot de passe, ou clé privée SSH, dans les identifiants de sites. Une
  adresse comme `ftp://nom:motdepasse@serveur/fichier` marche aussi : le mot de passe est
  rangé dans le coffre du système et retiré de l'adresse.

## Sites qui demandent un compte

Les identifiants d'un site (Basic ou Digest) se règlent dans les
[identifiants de sites](08-options.md#identifiants-de-sites). Les mots de passe sont gardés
dans le coffre du système (Gestionnaire d'identification de Windows, trousseau de Linux),
jamais dans la base d'AuroDownloader. Pour un site où l'on se connecte par une page, passez par
l'[extension](09-extension.md), qui transmet les cookies.

Une adresse comme `https://nom:motdepasse@site/fichier` marche aussi pour un téléchargement :
le mot de passe est rangé dans le coffre du système et retiré de l'adresse. En `http://`, elle
est refusée : le mot de passe partirait en clair sur le réseau. Pour un miroir, une vidéo, une
copie de site ou un projet, passez par les identifiants de sites.

## Metalink

Un fichier `.meta4` ou `.metalink`, ou son adresse, donne pour chaque fichier ses adresses et
son empreinte. S'il contient plusieurs fichiers, la boîte vous les fait cocher. Un fichier déjà
dans la bibliothèque y est marqué « Déjà téléchargé » et décoché ; coché à la main, il est
téléchargé de nouveau. Il en va de même des liens d'une page lue par un plugin. Chaque morceau
faux est téléchargé de nouveau, de préférence depuis une autre source ; une source qui en
donne deux est écartée.

## Déplacer, renommer, actualiser, retélécharger

- **Déplacer/Renommer…** : « Nom du fichier » et « Dossier » (« Parcourir… »), puis
  « Déplacer » ; même vers un autre disque (le fichier est alors copié, puis l'original
  effacé). Possible pour un téléchargement qui ne tourne pas, terminé ou non. Un nom refusé
  (caractère interdit, nom déjà pris) est dit, jamais corrigé en silence.
- **Actualiser l'adresse…** : remplace un lien expiré ; la boîte montre l'« Adresse
  actuelle », vous donnez la « Nouvelle adresse », puis « Actualiser ». Pour un
  téléchargement commencé, la nouvelle adresse doit donner le même fichier ; ce qui est reçu
  est gardé.
- **Ouvrir la page d'origine** (dans « Actualiser l'adresse », application de bureau) : le
  lien neuf vient tout seul du navigateur. La page s'ouvre, vous y relancez le téléchargement,
  l'[extension](09-extension.md) transmet le lien, et le téléchargement reprend. Une bande en
  haut de la fenêtre dit jusqu'à quand le lien est attendu, 10 minutes au plus ; « Ne plus
  attendre » arrête l'attente. Si le lien donne un autre fichier, il est ajouté à part, en
  pause, et AuroDownloader demande : « Le télécharger », « L'oublier » ou « Laisser en pause ».
  Si la page d'origine n'est pas connue, collez l'adresse. La page s'ouvre dans votre navigateur
  par défaut : si l'extension est dans un autre, ouvrez-y la page vous-même. Une page déjà
  ouverte se recharge d'abord, ses anciens liens étant expirés.
- **Retélécharger…** : recommence depuis le début. « Remplacer le fichier déjà téléchargé »
  l'écrase ; sinon le nouveau prend un autre nom.

## Où vont les fichiers

Pendant le téléchargement, le fichier porte un nom provisoire en `.part` ; il prend son nom à
la fin. Un nom déjà pris reçoit un suffixe (`fichier (1).iso`). Les
[règles de rangement](07-organisation.md#règles-de-rangement) peuvent choisir le dossier et
le nom.
