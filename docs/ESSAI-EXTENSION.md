# Essai de l'extension dans les navigateurs (porte de la phase 3)

Porte de la phase 3 (SPEC 9.3) : « capture fiable sur Firefox, Chrome et Edge, y compris
sous Manifest V3 ». Cet essai se fait à la main, dans les navigateurs habituels, avec
l'application AuroDownloader installée et ouverte. Compter une demi-heure par navigateur.

Les téléchargements essayés vont dans le dossier des téléchargements de l'application,
comme en usage normal. Les fichiers proposés sont publics (miroir Debian).

## Avant de commencer

- AuroDownloader est installé (version du 2026-11-08 ou plus récente) et ouvert.
- **IDM** : désactiver son module d'intégration dans le navigateur essayé (page des
  extensions, « IDM Integration Module », interrupteur sur arrêt). Sinon IDM prend les
  téléchargements avant AuroDownloader et l'essai ne veut rien dire. Le réactiver après
  si besoin.
- Noter la version du navigateur (menu Aide, « À propos »).

## 1. Installer l'extension

L'extension n'est pas encore publiée dans les boutiques : elle se charge depuis le dossier
`C:\Dev\AuroDownloader\extension`.

**Chrome** (version 121 ou plus) :
1. Ouvrir `chrome://extensions`.
2. Activer « Mode développeur » (en haut à droite).
3. « Charger l'extension non empaquetée », choisir le dossier `extension`.
4. Vérifier l'identifiant affiché sous AuroDownloader : `blpdooihcodaljmhaldncnkgchpaaheo`.
   Un autre identifiant empêcherait la liaison avec l'application : le noter.

**Edge** :
1. Ouvrir `edge://extensions`.
2. Activer « Mode développeur » (en bas à gauche).
3. « Charger l'élément décompressé », choisir le dossier `extension`.
4. Même identifiant attendu : `blpdooihcodaljmhaldncnkgchpaaheo`.

**Firefox** (version 128 ou plus) :
1. Ouvrir `about:debugging#/runtime/this-firefox`.
2. « Charger un module complémentaire temporaire… », choisir le fichier
   `extension\manifest.json`.
3. L'extension reste jusqu'à la fermeture de Firefox (Firefox n'installe durablement que
   des extensions signées) : la recharger à chaque redémarrage.
4. Dans `about:addons`, AuroDownloader, onglet « Permissions » : autoriser l'accès à tous
   les sites. Sans lui, les cookies ne peuvent pas être lus (les options le signalent).

## 2. Liaison avec l'application

Cliquer sur l'icône AuroDownloader de la barre d'outils du navigateur : les options
s'ouvrent (depuis l'étape 5d, l'icône ouvre une fenêtre : y choisir « Réglages »).
Bouton « Vérifier », sous « Liaison avec AuroDownloader ».

- Attendu : « Relais présent (version 0.1.0) ».
- Sinon, noter le message exact.

## 3. Les essais

Pour chaque essai, noter **OK** ou **pas OK**, avec ce qui s'est passé. Quand un envoi
échoue, les options montrent « Dernier envoi refusé… » : recopier ce texte.

| N° | Essai | Ce qu'il faut faire | Résultat attendu |
| --- | --- | --- | --- |
| 1 | Gros fichier, clic | Ouvrir `https://deb.debian.org/debian/dists/bookworm/main/binary-amd64/` et cliquer sur `Packages.xz` (8,4 Mio) | Badge « ✓ » sur l'icône ; le téléchargement disparaît de la liste du navigateur et apparaît dans AuroDownloader ; il se termine ; le fichier fait 8 790 396 octets |
| 2 | Clic avec Alt | Même lien, en tenant la touche Alt pendant le clic | Le navigateur télécharge lui-même ; rien dans AuroDownloader |
| 3 | Menu contextuel | Clic droit sur un lien de la même page (par exemple `Release`), « Télécharger avec AuroDownloader » | Le fichier arrive dans AuroDownloader, même petit |
| 4 | Petit fichier | Ouvrir `https://deb.debian.org/debian/pool/main/h/hello/` et cliquer sur un fichier `.deb` (moins de 1 Mio) | Le navigateur le garde (seuil de 1 Mio). À noter si AuroDownloader le prend quand même : la taille n'est parfois pas connue au départ |
| 5 | Site exclu | Options : mettre `deb.debian.org` dans « Sites exclus », Enregistrer ; refaire l'essai 1 ; puis retirer l'exclusion | Le navigateur garde le téléchargement |
| 6 | Navigation privée | Fenêtre de navigation privée (sous Chrome et Edge, autoriser d'abord l'extension en navigation privée dans sa page de détails), essai 1 | Option « Aussi en navigation privée » décochée : le navigateur garde le fichier. Cochée : AuroDownloader le prend |
| 7 | Site où l'on est connecté | Sur un site où vous êtes connecté (débrideur, espace personnel…), lancer un téléchargement de plus de 1 Mio réservé aux membres | AuroDownloader télécharge le vrai fichier (pas une page de connexion de quelques Kio) ; l'ouvrir pour vérifier |
| 8 | Lien qui redirige | Un lien de téléchargement qui passe par une redirection (bouton « Télécharger » d'un site d'éditeur, par exemple) | AuroDownloader prend le fichier final, avec son vrai nom |
| 9 | Application fermée | Quitter AuroDownloader (menu de la zone de notification, « Quitter » en arrêtant le moteur), refaire l'essai 1 | Badge « ✓ » : le relais redémarre le moteur (sans ouvrir la fenêtre), qui télécharge ; en rouvrant AuroDownloader, la tâche est là. Si le relais n'y arrive pas : badge « ! », le navigateur garde le téléchargement, rien n'est perdu |

## 4. Ce qu'il faut me renvoyer

Pour chaque navigateur :

- sa version ;
- l'identifiant affiché (Chrome, Edge) ;
- le résultat de la liaison (étape 2) ;
- pour chaque essai, OK ou pas OK, et ce qui s'est passé ; les messages exacts en cas
  d'échec.

Une capture d'écran aide pour tout ce qui est inattendu.

## Après l'essai

- Réactiver l'intégration d'IDM si on s'en sert encore.
- L'extension chargée peut rester (Chrome, Edge) ; sous Firefox, elle part à la fermeture.

## Résultat

2026-11-08 : les 9 essais validés par l'utilisateur sous Firefox, Chrome et Edge, ainsi que
CCleaner Browser (Chromium) : « tout fonctionne correctement ». Porte de la phase 3
franchie (SPEC 9.3).

## 5. Étape 5d (phase 5) : liens magnet, fichiers `.torrent`, vidéo de la page

À faire avec une version d'AuroDownloader qui contient la phase 5 (torrents et vidéo) : le
relais et le moteur installés doivent la connaître. Recharger l'extension (page des
extensions, bouton de rechargement ; sous Firefox, la charger de nouveau). Après le
rechargement, un clic sur l'icône ouvre une petite fenêtre (et non plus les options).

Torrents : seulement le netinst Debian. Si AuroDownloader ne tourne pas par le VPN,
choisir son interface dans Options, rubrique BitTorrent, avant l'essai 10. Le premier
torrent peut faire apparaître la fenêtre du pare-feu de Windows. Supprimer chaque torrent
de l'essai une fois vu dans la liste (inutile de le laisser finir). Vidéos : seulement
les pages libres ci-dessous. Les outils vidéo doivent être installés (Options, Vidéo).

| N° | Essai | Ce qu'il faut faire | Résultat attendu |
| --- | --- | --- | --- |
| 10 | Lien magnet, clic | Sur la page d'essai fournie (lien magnet du netinst Debian), cliquer sur le lien | Badge « ✓ » ; un torrent `debian-…-netinst.iso` apparaît dans AuroDownloader ; le navigateur n'ouvre rien d'autre |
| 11 | Lien magnet avec Alt | Même lien, avec Alt | Le navigateur le traite lui-même (il propose d'ouvrir un programme, ou rien) ; rien de nouveau dans AuroDownloader. Un lien déjà dans la liste, cliqué sans Alt, donne « ! » sur l'icône et reste à AuroDownloader (depuis le 2026-11-10) |
| 12 | Option magnet coupée | Options : décocher « Confier les liens magnet à AuroDownloader » ; refaire l'essai 10 ; puis recocher | Comme l'essai 11 |
| 13 | Fichier `.torrent` | Ouvrir `https://cdimage.debian.org/debian-cd/current/amd64/bt-cd/` et cliquer sur le `.torrent` du netinst | Badge « ✓ » ; un torrent (et non un fichier `.torrent`) apparaît dans AuroDownloader ; rien dans la liste du navigateur |
| 14 | Vidéo, fenêtre | Ouvrir `https://framatube.org/w/4Tg9KUhgBQSYB383W7VUKV`, cliquer sur l'icône AuroDownloader | « Lecture de la page… », puis le titre (« Bruce Schneier… »), la durée, les qualités avec leur taille, un sous-titre « anglais (en) ». Choisir une qualité, cocher le sous-titre, « Télécharger » : « Ajoutée à AuroDownloader. », badge « ✓ » ; la vidéo se termine, avec `….en.vtt` à côté |
| 15 | Vidéo, menu contextuel | Ouvrir `https://video.blender.org/w/55bb3q2JuqERvT88aLEYCb`, clic droit sur la page, « Télécharger la vidéo de cette page avec AuroDownloader » | Badge « ✓ » ; la vidéo arrive dans AuroDownloader, en meilleure qualité |
| 16 | Page sans vidéo | Cliquer sur l'icône sur `https://deb.debian.org/debian/`, puis sur la page des extensions du navigateur | Debian : « Aucune vidéo trouvée sur cette page », et « Réessayer ». Page des extensions : « Ce n'est pas une page web » |
| 17 | Réglages | Dans la fenêtre, « Réglages » | Les options s'ouvrent, avec la case des liens magnet |

Pour ces essais, renvoyer aussi les messages exacts de la fenêtre quand ils diffèrent.

Résultat de l'étape 5d : 2026-11-10, essais 10 à 17 validés par l'utilisateur sous Edge,
avec l'application installée mise à jour le même jour. Deux corrections en sont sorties :
l'entrée vidéo du menu contextuel manquait jusqu'au rechargement de l'extension (menus
recréés désormais à chaque démarrage), et un lien magnet déjà dans la liste était rendu
au navigateur (qBittorrent) : il ne l'est plus que si AuroDownloader est injoignable.
Pendant l'essai, la « Protection bancaire » de la suite de sécurité de l'utilisateur
(cadre vert) coupait le réseau des autres programmes, et un port réservé par Windows
(plage de WSL et Hyper-V) a fait servir la page d'essai sur le port 18765. Firefox et
Chrome repasseront à la porte de la phase 5.

## 6. Filtre par type (2026-12-02)

Options de l'extension, « Types de fichiers confiés », avec « Seulement à partir de » à 0
pendant les essais (remis à 1 à l'essai 22). Fichiers d'essai (Debian) : l'archive
`https://deb.debian.org/debian/dists/stable/main/Contents-all.gz` (36 Mio) et le document
`https://www.debian.org/doc/manuals/debian-reference/debian-reference.en.epub` (330 Kio).
Pas de PDF : un lecteur de PDF (celui du navigateur, ou l'extension Adobe Acrobat) l'ouvre
au lieu de le télécharger, et son propre bouton d'enregistrement passe par une adresse
`blob:` qu'AuroDownloader ne peut pas relire (laissée au navigateur, comme prévu). Ouvrir
chaque adresse dans un onglet ; ce qui arrive dans AuroDownloader peut y être retiré
aussitôt. Sous Chrome et Edge, le tri attend le nom du fichier : quelques dixièmes
de seconde, jusqu'à 3 s si « Demander où enregistrer » est activé.

| N° | Essai | Ce qu'il faut faire | Résultat attendu |
| --- | --- | --- | --- |
| 18 | Par défaut | Options : « Tous les types » est coché, « Types choisis » est grisé | Les deux fichiers vont à AuroDownloader |
| 19 | Seulement | « Seulement les types choisis », cocher « Archives » | L'archive va à AuroDownloader ; l'EPUB reste au navigateur |
| 20 | Tous sauf | « Tous sauf les types choisis », décocher « Archives », cocher « Documents » | L'EPUB reste au navigateur ; l'archive va à AuroDownloader |
| 21 | Extension écrite | « Seulement les types choisis », tout décocher : l'avertissement « Aucun type choisi… » s'affiche ; écrire `epub` dans « Autres extensions », quitter le champ | L'avertissement disparaît ; l'EPUB va à AuroDownloader ; l'archive reste au navigateur |
| 22 | Retour | Remettre « Tous les types », vider « Autres extensions », taille minimale à 1 ; fermer et rouvrir les options | Les réglages sont retenus ; comportement de l'essai 18 |

Avec un lecteur d'écran : les trois choix se lisent comme un groupe « Types de fichiers
confiés », les cases comme un groupe « Types choisis », et l'avertissement de l'essai 21
est annoncé.

Résultat : 2026-12-03, essais 18 à 22 validés par l'utilisateur sous Chrome, et l'essai 19
sous Edge et sous Firefox 161 (extension du dépôt, application installée 0.1.0). Firefox
donne le nom du fichier dès la création du téléchargement, Chrome et Edge après : les deux
chemins du tri sont donc essayés. Essai avec un lecteur d'écran non fait.

## 7. Déjà téléchargé (étape 8.4c, 2026-12-04)

Décisions de l'utilisateur du 2026-12-04 : signalé dans la fenêtre de l'icône, sans
nouvelle permission ; le téléchargement du navigateur est annulé. Il faut l'application et
le relais de la version qui contient l'étape 8.4c. Fichier d'essai : l'EPUB de la section 6,
téléchargé une première fois par l'extension (il va dans la bibliothèque).

| N° | Essai | Ce qu'il faut faire | Résultat attendu |
| --- | --- | --- | --- |
| 23 | Refusé | Ouvrir de nouveau l'adresse de l'EPUB | Rien n'est téléchargé, ni par AuroDownloader ni par le navigateur ; l'icône montre « = » quelques secondes |
| 24 | Fenêtre de l'icône | Cliquer sur l'icône | « Déjà téléchargés » : `debian-reference.en.epub`, avec « Télécharger quand même » et « Oublier » |
| 25 | Quand même | « Télécharger quand même » | « Ajoutée à AuroDownloader. » ; le fichier arrive dans AuroDownloader (nom suffixé), et quitte la liste |
| 26 | Oublier | Refaire l'essai 23, puis « Oublier » dans la fenêtre de l'icône | La liste se vide ; rien n'est téléchargé |
| 27 | Réglages | Options de l'extension, « Dernier envoi » après l'essai 23 | « … déjà dans la bibliothèque d'AuroDownloader ; le navigateur ne l'a pas téléchargé… » |

Un fichier de même nom et de même taille venu d'une autre adresse est accepté par
l'extension, puis s'arrête dans AuroDownloader avant de télécharger (« En pause (déjà dans la
bibliothèque) ») : l'extension ne suit pas les tâches, c'est l'application qui le montre.

## 8. Détection des vidéos (0.2.2, 2026-12-08)

Décisions de l'utilisateur du 2026-12-08 : nombre sur l'icône et liste dans sa fenêtre, rien
dans les pages ; listes HLS et DASH, fichiers vidéo ou son d'au moins 1 Mio ; cookies de la
page passés à yt-dlp par un fichier temporaire ; choix de la qualité ; toute vidéo protégée
(DRM ou flux chiffré) refusée. Il faut l'application et le relais de la version qui contient
la détection (0.2.2), et l'extension rechargée : elle demande la permission nouvelle
`webRequest` (Chrome et Edge peuvent la désactiver jusqu'à son acceptation). Vidéos libres
seulement, outils vidéo installés ; chaque vidéo de l'essai peut être retirée d'AuroDownloader
une fois arrivée.

| N° | Essai | Ce qu'il faut faire | Résultat attendu |
| --- | --- | --- | --- |
| 28 | Flux repéré | Ouvrir la page Framatube de l'essai 14 et lancer la lecture quelques secondes | L'icône montre un nombre (1 attendu : la liste HLS principale, pas ses variantes ni ses morceaux) |
| 29 | Choisir | Cliquer sur l'icône | « Vidéos repérées dans cet onglet », un nom en `.m3u8` avec « HLS » et « Choisir », le focus sur ce bouton. « Choisir » : « Lecture de la page… », puis le titre de l'onglet, les qualités, la meilleure cochée. « Télécharger » : « Ajoutée à AuroDownloader. » ; la vidéo se termine dans AuroDownloader |
| 30 | Analyser la page | Rouvrir la fenêtre, « Analyser la page » | Comme l'essai 14 : la page entière décrite, sous-titre compris |
| 31 | Nouvelle page | Dans le même onglet, ouvrir la page Blender de l'essai 15, sans lancer la lecture | Le nombre de l'icône disparaît ; la fenêtre décrit la page comme avant (aucune vidéo repérée). Après la lecture, un nombre revient |
| 32 | Option coupée | Options : décocher « Repérer les vidéos lues dans les onglets » ; recharger la page de l'essai 28 et lancer la lecture ; puis recocher | Aucun nombre sur l'icône ; la fenêtre décrit la page comme avant |
| 33 | Site où l'on est connecté | Sur le site de cours de l'utilisateur, connecté, lancer la lecture d'une vidéo, puis « Choisir » et « Télécharger » | La vidéo se télécharge et se lit. Si elle est protégée (DRM ou flux chiffré) : « Cette vidéo est protégée (DRM ou flux chiffré) : AuroDownloader ne la télécharge pas. », et rien n'est téléchargé |

Pour ces essais, renvoyer les messages exacts de la fenêtre quand ils diffèrent, et le code
d'erreur affiché dans AuroDownloader en cas d'échec (jamais d'adresse ni de capture du site de
cours).

### Résultat (2026-12-08)

Essais 28 à 33 faits par l'utilisateur sous Edge, avec une variante d'essai à part (moteur,
relais, base et application d'essai ; Edge lancé avec `AURO_ENDPOINT`, clé du relais rétablie
ensuite). 28 à 32 conformes du premier coup. L'essai 33 (vidéo HLS d'un site de cours, sans
chiffrement) a révélé, corrigé ensuite (commit 6f979b5) :

- fichier nommé d'après la liste `.m3u8` : le titre envoyé à l'ajout nomme désormais le fichier ;
- débit de 10 Mo/s, un morceau à la fois, face aux 34 à 61 Mo/s d'IDM : morceaux simultanés,
  16 au plus (décision de l'utilisateur après mesures, SPEC 7.17) ;
- téléchargement qui ne démarrait pas (33 bis, puis 33 ter) avec un titre accentué : sortie de
  yt-dlp lue en UTF-8, arrêtée à la page de code de Windows ; yt-dlp bloqué tube plein. Lue en
  octets ; garde contre un yt-dlp figé ajoutée (60 s, 3 relances, puis `NET_TIMEOUT`) ;
- « Taille » et « Temps restant » vides pendant un flux HLS : l'estimation de yt-dlp les remplit.

33 ter (8 morceaux) : 5,36 Go en 234 s ; 33 quater (16 morceaux) : 210 s, 25,5 Mo/s en moyenne
et des pointes à 57 Mio/s, taille et temps restant affichés ; fichier contrôlé par ffprobe
(H.264 1080p, AAC, 3 h, décodé sans erreur au début et à la fin), puis effacé.

## 9. Contenu d'une archive (phase 9, étape 9.5c, 2026-12-16)

Décisions de l'utilisateur du 2026-12-16 (SPEC 7.25) : « Voir le contenu de l'archive » dans
le menu contextuel des liens dont le nom porte une des 17 extensions d'archive ; page
`archive.html` comme la boîte de l'application ; 2 000 entrées au plus, total affiché ; en
navigation privée, Firefox ouvre la page dans la fenêtre privée, Chrome et Edge ne l'ouvrent
pas et le disent par une boîte d'alerte dans l'onglet. Aucune permission nouvelle. Il faut
l'application et le relais de la version qui contient l'étape 9.5c (variante d'essai, comme
pour la section 8 : moteur, relais, base et application d'essai, navigateur lancé avec
`AURO_ENDPOINT`), et l'extension rechargée. Fichiers publics : Node.js 22.12.0
(`https://nodejs.org/dist/v22.12.0/`, ZIP de 3 149 entrées lu par plages) et le paquet
source de GNU hello de Debian (`https://deb.debian.org/debian/pool/main/h/hello/`).

| N° | Essai | Ce qu'il faut faire | Résultat attendu |
| --- | --- | --- | --- |
| 34 | Entrée du menu | Sur la page de Node.js, clic droit sur `node-v22.12.0-win-x64.zip`, puis sur `SHASUMS256.txt` | « Voir le contenu de l'archive » sur le premier lien seulement (et « Télécharger avec AuroDownloader » sur les deux) |
| 35 | Liste coupée | « Voir le contenu de l'archive » sur `node-v22.12.0-win-x64.zip` | Un nouvel onglet juste à droite, titré « node-v22.12.0-win-x64.zip — Contenu de l'archive » ; « Archive ZIP, 3 149 entrée(s), … décompressés, archive de 33,3 Mio. … alerte(s) ci-dessous. » ; alertes : programmes ou scripts, « Liste coupée : 2 000 entrées reçues sur 3 149. », « Tout voir après le téléchargement, dans l'application. » ; 500 lignes, « Afficher plus » |
| 36 | Tri, filtre, plus | « Taille » (deux fois), « Nom », « Date » ; filtre `npm.cmd` puis vidé ; « Afficher plus » jusqu'au bout | Flèche ▼ puis ▲ sur la colonne triée, dossiers et tailles inconnues en bas ; « 1 entrée(s) sur 2 000 correspondent au filtre. » (ou le nombre trouvé) ; « Afficher plus » disparaît à 2 000 lignes. `node.exe` porte la marque « programme » |
| 37 | 7z | « Voir le contenu de l'archive » sur `node-v22.12.0-win-x64.7z` | « Archive 7z, … », liste coupée à 2 000 entrées comme l'essai 35 |
| 38 | Après le téléchargement | Sur la page de Debian, « Voir le contenu de l'archive » sur `hello_2.10.orig.tar.gz` | « Le contenu sera visible après le téléchargement : ce format, ce serveur ou cette taille ne permet pas de le lire avant. » ; bouton « Télécharger avec AuroDownloader » présent |
| 39 | Télécharger | Dans la page de l'essai 38, « Télécharger avec AuroDownloader » ; une fois le fichier arrivé, cliquer de nouveau | « Ajouté à AuroDownloader. » ; le fichier arrive dans AuroDownloader. Au second clic : « Déjà dans la bibliothèque d'AuroDownloader : « Télécharger quand même » dans la fenêtre de l'icône. », et la fenêtre de l'icône le liste |
| 40 | Navigation privée | Autoriser l'extension en navigation privée ; dans une fenêtre privée, ouvrir la page de Node.js et « Voir le contenu de l'archive » sur le ZIP | Chrome et Edge : une boîte d'alerte « Non disponible en navigation privée… », « ! » sur l'icône, aucun onglet ouvert. Firefox : la page s'ouvre dans la fenêtre privée, comme l'essai 35 |
| 41 | AuroDownloader arrêté | Arrêter le moteur d'essai, puis l'essai 35 ; redémarrer le moteur, puis « Réessayer » | D'abord un refus avec son code et « Réessayer » ; ensuite la liste |
| 42 | Lecteur d'écran (facultatif) | Avec NVDA, l'essai 35 puis 36 au clavier | Titre de l'onglet, puis le résumé lu ; « Trier par Taille » et le sens du tri annoncés ; nombre d'entrées annoncé après la saisie du filtre |

Pour ces essais, renvoyer les messages exacts quand ils diffèrent (jamais d'adresse privée ni
de capture d'un onglet privé).

### Résultat (2026-12-16)

Essais 34 à 42 faits par l'utilisateur sous Edge, sur la variante d'essai (moteur, relais, base
et application d'essai ; Edge lancé avec `AURO_ENDPOINT`), conformes :

- 34 à 38 : entrée du menu sur les seules archives, liste coupée (3 149 entrées, 1 404
  programmes ou scripts), tri, filtre, « Afficher plus » jusqu'à 2 000 lignes, 7z, `.tar.gz`
  « visible après le téléchargement » ;
- 39 : ajout, puis « Déjà dans la bibliothèque » et l'entrée de la fenêtre de l'icône ; le
  `.tar.gz` téléchargé se lit ensuite en entier dans l'application (315 entrées) ;
- 40 : boîte d'alerte dans l'onglet InPrivate, aucun onglet ouvert ; le « ! » de l'icône ne
  reste que 4 secondes, comme pour les autres erreurs ;
- 41 : `ENGINE_UNAVAILABLE` et « Réessayer », puis la liste une fois le moteur relancé ;
- 42 : NVDA n'annonçait pas le sens du tri, ni ici ni dans la boîte de l'application
  (`aria-sort` de l'en-tête non relu quand le focus reste sur le bouton). Corrigé le même jour
  (décision de l'utilisateur) : la ligne du compte le dit (« … triées par Taille, ordre
  décroissant. ») ; vérifié avec NVDA dans l'extension et dans l'application, lu après une
  courte attente.

Essai 40 sous Firefox 162.0.1 fait par l'utilisateur le 2026-12-17, conforme : extension chargée
en module temporaire, autorisée en navigation privée ; dans une fenêtre privée, « Voir le contenu
de l'archive » sur le ZIP de Node.js ouvre la page dans cette fenêtre, comme l'essai 35 (moteur
et relais d'essai, Firefox lancé avec `AURO_ENDPOINT`). L'avertissement de `about:debugging`
(« An unexpected property was found ») vient de la clé `key` du manifeste, propre à Chrome et
Edge, que Firefox ignore. Essais de la section 9 terminés.

## 10. Listes de lecture et vidéos déjà téléchargées (phase 10, étape 4, 2026-12-23)

Décisions de l'utilisateur du 2026-12-23 (SPEC 7.29) : la fenêtre de l'icône dit seulement
qu'une page est une liste de lecture (ses vidéos se choisissent dans l'application) ; la vidéo
de la fenêtre de l'icône et « Télécharger la vidéo de cette page avec AuroDownloader » du menu
contextuel vérifient la bibliothèque comme les captures : « = » sur l'icône, vidéo rangée dans
« Déjà téléchargés » sous son titre, avec « Télécharger quand même » et « Oublier ». Il faut
l'application et le relais de la version qui contient l'étape 4 (variante d'essai, comme pour
les sections 8 et 9 : moteur, relais, base et application d'essai, navigateur lancé avec
`AURO_ENDPOINT`, outils vidéo installés), et l'extension rechargée. Pages publiques : une liste
de lecture PeerTube (Framatube par exemple) et une de ses vidéos, jamais YouTube.

| N° | Essai | Ce qu'il faut faire | Résultat attendu |
| --- | --- | --- | --- |
| 43 | Liste de lecture | Ouvrir la page d'une liste de lecture, puis la fenêtre de l'icône ; si elle montre des flux repérés (la liste joue sa première vidéo), « Analyser la page » | « Liste de lecture « … » (N vidéos) : à ouvrir dans AuroDownloader, bouton « Vidéo », pour choisir ses vidéos. » ; rien d'autre à choisir |
| 44 | Vidéo nouvelle | Sur la page d'une vidéo pas encore téléchargée, fenêtre de l'icône (« Analyser la page » s'il y a des flux repérés), « Son seul » (proposé seulement si la page a un son seul ; sinon la plus petite qualité), « Télécharger » | « ✓ » sur l'icône, la vidéo ajoutée dans l'application ; attendre sa fin |
| 45 | Vidéo déjà téléchargée | Même page, fenêtre de l'icône, « Télécharger » | « = » sur l'icône ; la fenêtre dit « Cette vidéo est déjà dans la bibliothèque d'AuroDownloader : voir « Déjà téléchargés ». », la vidéo y est listée sous son titre, le focus sur « Télécharger quand même » |
| 46 | Télécharger quand même | « Télécharger quand même » de l'essai 45 | « ✓ », une nouvelle tâche dans l'application, à la même qualité, au même titre ; l'entrée disparaît de « Déjà téléchargés » |
| 47 | Menu contextuel | Clic droit sur la page de la même vidéo, « Télécharger la vidéo de cette page avec AuroDownloader » | « = » sur l'icône, la vidéo de nouveau dans « Déjà téléchargés » ; « Oublier » l'en retire |
| 48 | Lecteur d'écran (facultatif) | Avec NVDA, l'essai 45 au clavier | Le message lu, puis « Télécharger quand même » suivi du titre de la vidéo |

Pour ces essais, renvoyer les messages exacts quand ils diffèrent (jamais d'adresse privée).

Essais 43 à 47 sous Firefox 162.0.1 faits par l'utilisateur les 2026-12-23 et 24, conformes après deux
correctifs (moteur, relais, base et application d'essai, Firefox lancé avec `AURO_ENDPOINT`, extension
chargée en module temporaire ; liste « Time-lapses Grise Bouille » d'aperi.tube et une de ses vidéos,
en 144p : elle n'a pas de son seul). Le premier lancement de Firefox, sans `AURO_ENDPOINT`, a parlé
au moteur réel 0.3.2, qui ignore `playlist` (« seule une page de vidéo est prise en charge ») : relancé
par le script. Correctifs : adresse de la barre d'une liste PeerTube (`?playlistPosition=1`), dont
yt-dlp ne lisait aucune vidéo, nettoyée par le moteur ; « ✓ », « = » et « ! » cachés par le nombre de
flux repérés de l'onglet (badge propre à l'onglet), posés aussi sur l'onglet actif (SPEC 7.29, lot 4).
Essais 43 à 48 sous Edge faits par l'utilisateur le 2026-12-24 avec ces correctifs, conformes, NVDA
compris (essai 48 : message lu, puis « Télécharger quand même » suivi du titre). Essais de la section 10
terminés.


## 11. Liens de la page ouverte (phase 10, étape 5, 2026-12-24)

Décisions de l'utilisateur du 2026-12-24 (SPEC 7.30) : quatre déclencheurs (menu de la page,
menu de la sélection, bouton « Liens de cette page » de la fenêtre de l'icône, raccourci
Alt+Maj+L) ; la page telle que le navigateur la montre, cadres compris ; l'application ouverte
par le relais si elle est fermée ; fichiers ajoutés avec la page en `Referer` et le
`User-Agent` du navigateur, jamais de cookies. Il faut l'application et le relais de la version
qui contient l'étape 5 (variante d'essai : moteur, relais, base et application d'essai,
navigateur lancé avec `AURO_ENDPOINT`, et `AURO_DESKTOP`, `AURO_DESKTOP_ARGS` pour que le
relais lance l'application d'essai, jamais la vraie), l'extension rechargée (nouvelle
permission `scripting`, sans nouvel avertissement), et la page d'essai servie en local, préparée
par Claude : liens ajoutés par JavaScript après le chargement, un cadre d'une autre origine,
un cadre `srcdoc`, un paragraphe de deux liens à sélectionner ; son serveur note les en-têtes
reçus.

| N° | Essai | Ce qu'il faut faire | Résultat attendu |
| --- | --- | --- | --- |
| 49 | Menu de la page | Application d'essai ouverte ; clic droit sur la page d'essai, « Analyser les liens de cette page avec AuroDownloader » | « ✓ » sur l'icône ; l'application passe au premier plan, « Analyser des liens » ouverte, la page dans le champ d'adresse, « N lien(s) envoyé(s) par le navigateur : » suivi du titre ; les liens ajoutés par JavaScript et ceux des deux cadres y sont (page d'essai : 9 liens envoyés, 8 montrés, la page du cadre étant une page web, masquée) |
| 50 | Sélection | Fermer la boîte ; sélectionner le paragraphe de deux liens (triple clic), clic droit sur le texte sélectionné à côté des liens (sur un lien, c'est le menu du lien), « Analyser les liens de la sélection avec AuroDownloader » | « 2 lien(s) de la sélection envoyé(s) par le navigateur : … », seulement ces deux liens |
| 51 | Fenêtre de l'icône | Fermer la boîte ; fenêtre de l'icône, « Liens de cette page » | La fenêtre dit « N lien(s) envoyé(s) à AuroDownloader. » ; la boîte comme à l'essai 49 |
| 52 | Raccourci | Fermer la boîte ; Alt+Maj+L dans la page | Comme l'essai 49 |
| 53 | Boîte occupée | Laisser la boîte de l'essai 52 ouverte ; renvoyer par le menu de la page | La boîte garde ses liens et dit « Liens envoyés par le navigateur en attente : ils s'afficheront à la fermeture de cette boîte. » ; à sa fermeture, elle se rouvre avec le nouvel envoi |
| 54 | Application fermée | Quitter l'application d'essai (menu de l'icône de notification, « Quitter », jamais « Quitter et arrêter », qui arrête le moteur d'essai : le relais ne démarre que le moteur par défaut) ; renvoyer par le menu de la page | « ✓ » ; l'application d'essai démarre et montre les liens (jamais l'application installée) |
| 55 | Ajout | Cocher un fichier de la page, « Démarrer » | Le fichier se télécharge ; le serveur d'essai a reçu `Referer` (la page qui porte le lien, page du cadre comprise ; l'adresse du site seule pour un fichier d'une autre origine que cette page) et le `User-Agent` du navigateur, et aucun `Cookie` |
| 56 | Page illisible | Ouvrir une page du navigateur (`about:addons`, `edge://extensions`) ; fenêtre de l'icône, « Liens de cette page » | « L'extension ne peut pas lire cette page (page du navigateur, boutique d'extensions, PDF…). » ; le menu de la page n'y apparaît pas ; rien dans l'application |
| 57 | Navigation privée | L'extension permise en navigation privée ; la page d'essai dans une fenêtre privée, menu de la page | Comme l'essai 49 ; rien n'en reste dans l'extension |
| 58 | Lecteur d'écran (facultatif) | Avec NVDA, l'essai 51 au clavier | « Liens de cette page » lu ; l'application prend le focus avant la lecture du résultat de la fenêtre : la boîte lit le champ d'adresse puis « N lien(s) envoyé(s) par le navigateur : … » |

Pour ces essais, renvoyer les messages exacts quand ils diffèrent (jamais d'adresse privée).

**Résultats (2026-12-24)** : essais 49 à 58 conformes sous Edge et sous Firefox, sur la
variante d'essai (moteur, relais, application et base d'essai ; le relais a lancé
l'application d'essai à l'essai 54). Journal du serveur d'essai : `Referer` de la page, de
la page du cadre d'une autre origine, ou l'origine seule pour un fichier d'une autre origine ;
`User-Agent` d'Edge ou de Firefox ; aucun `Cookie`, alors que la page en pose un ; tailles lues
par le moteur sans `Referer`. Corrigés au fil : la ligne d'état de la boîte n'avait pas de
point avant « N déjà téléchargé(s), décoché(s). » ni avant les phrases de coupe et d'arrêt
d'une exploration (`addSentence` de `main.js`) ; NVDA ne lisait pas le résultat, la boîte
prenant le focus aussitôt (ligne d'état liée au champ d'adresse par `aria-describedby` avant
son focus, déliée à la première analyse ou à la fermeture) ; un envoi depuis un onglet privé
notait l'adresse de la page dans `storage.local` (`noteLinks` : badge seul). Attendus corrigés :
nombre de liens de l'essai 49, sélection de l'essai 50, « Quitter » de l'essai 54.


## 12. Navigation privée en mémoire seulement (phase 10, étape 6, 2026-12-24)

Décision de l'utilisateur du 2026-12-24 (SPEC 7.31) : ce qui part d'une fenêtre privée ne laisse
rien dans `storage.local` ; une adresse déjà téléchargée est gardée en mémoire, montrée seulement
dans la fenêtre de l'icône d'une fenêtre privée, oubliée à la fermeture de la dernière fenêtre
privée. Variante d'essai comme à la section 11 (moteur, relais, base et application d'essai,
navigateur lancé avec `AURO_ENDPOINT`), l'extension rechargée, permise en navigation privée
(Firefox : « Exécuter dans les fenêtres privées » ; Chrome et Edge : « Autoriser en mode
InPrivate / navigation privée »), et « Aussi en navigation privée » coché dans ses réglages. Un
fichier d'essai servi en local, préparé par Claude. Avant l'essai 59, noter le « Dernier envoi »
des réglages de l'extension (ou son absence).

| N° | Essai | Ce qu'il faut faire | Résultat attendu |
| --- | --- | --- | --- |
| 59 | Téléchargement privé | Dans une fenêtre privée, télécharger le fichier d'essai | « ✓ » sur l'icône, une tâche dans l'application d'essai ; le « Dernier envoi » des réglages n'a pas changé |
| 60 | Déjà téléchargé, privé | Une fois la tâche finie, le retélécharger dans la fenêtre privée | « = » ; la fenêtre de l'icône de la fenêtre privée le liste sous « Déjà téléchargés » ; celle d'une fenêtre ordinaire ne le liste pas |
| 61 | Télécharger quand même | « Télécharger quand même » dans la fenêtre de l'icône de la fenêtre privée | « ✓ », une nouvelle tâche ; l'entrée disparaît ; le « Dernier envoi » n'a toujours pas changé |
| 62 | Fermeture | Refaire l'essai 60 ; fermer toutes les fenêtres privées, en rouvrir une | La fenêtre de l'icône ne montre plus « Déjà téléchargés » |
| 63 | Vidéo (facultatif) | Dans une fenêtre privée, une vidéo déjà dans la bibliothèque, fenêtre de l'icône, « Télécharger » | Listée sous son titre dans « Déjà téléchargés » de la fenêtre privée seulement |

Pour ces essais, renvoyer les messages exacts quand ils diffèrent (jamais d'adresse privée).


**Résultats (2026-12-24)** : essais 59 à 62 conformes sous Edge et sous Firefox, sur la variante
d'essai (moteur, relais, application et base d'essai ; page et fichiers de 4 Mio servis en local
à 1 Mio/s). Essai 63 laissé de côté (pas de yt-dlp dans le moteur d'essai ; couvert par les tests
de l'arrière-plan). Sous Edge, le premier essai 59 n'a rien capté, la permission InPrivate ou le
réglage « Aussi en navigation privée » manquant (contrôle dans une fenêtre ordinaire capté). Corrigé au fil : essai 62 sous Edge,
l'adresse notée réapparaissait dans une nouvelle fenêtre InPrivate, Edge n'annonçant pas la
fermeture de la dernière (`windows.onRemoved`) ; la session privée est maintenant regardée à
chaque lecture et à chaque adresse notée (`privateSession`, SPEC 7.31).

**Essai 63 (2026-12-26)** : conforme sous Edge, sur la variante d'essai (yt-dlp et ffmpeg officiels
installés dans le moteur d'essai, vidéo PeerTube courte déjà téléchargée). « Analyser la page »,
puis « Télécharger » dans la fenêtre InPrivate : rien de téléchargé de nouveau, vidéo listée sous
son titre dans « Déjà téléchargés » de cette fenêtre, absente de celle d'une fenêtre ordinaire ;
« Télécharger quand même » : seconde tâche dans l'application d'essai. Non essayé sous Firefox.


## 13. Lien expiré : page d'origine et lien neuf (phase 11, étape 2, 2026-12-28)

Décisions de l'utilisateur du 2026-12-28 (SPEC 7.13 bis) : « Ouvrir la page d'origine » dans
« Actualiser l'adresse » ; le prochain téléchargement capté remplace l'adresse s'il a la même
taille, sinon l'application demande ; 10 minutes au plus, annulable ; reprise d'elle-même.
Variante d'essai (moteur, relais, base et application d'essai), l'extension rechargée. Page
d'essai servie en local, préparée par Claude : ses liens mènent à un autre site, avec un jeton
neuf à chaque ouverture ; « Faire expirer les liens » coupe les envois en cours et refuse les
jetons déjà donnés ; débit de 2 Mio/s.

| N° | Essai | Ce qu'il faut faire | Résultat attendu |
| --- | --- | --- | --- |
| 64 | Page d'origine | Télécharger `film-essai.bin` ; pendant qu'il avance, « Faire expirer les liens » sur la page ; dans l'application, clic droit sur la ligne, « Actualiser l'adresse… » | Le téléchargement s'arrête en échec (le serveur refuse) ; la boîte montre la page d'origine entière (`…/essai/liens.html?dossier=7`), le focus sur « Ouvrir la page d'origine » |
| 65 | Lien neuf | « Ouvrir la page d'origine » ; dans l'onglet qui s'ouvre, cliquer sur `film-essai.bin` | La bande « Lien neuf attendu pour « film-essai.bin » jusqu'à … » s'affiche, la page s'ouvre dans le navigateur par défaut (si ce n'est pas celui de l'essai, recharger la page d'essai dans celui-ci) ; après le clic, la bande disparaît et le téléchargement reprend là où il en était, sans nouvelle ligne ; le navigateur ne garde pas le sien |
| 66 | Autre fichier | De nouveau « Faire expirer les liens », puis « Ouvrir la page d'origine » ; cliquer sur `autre-fichier.bin` | L'application passe au premier plan et demande « Nouveau téléchargement ? », avec les deux noms et les deux tailles ; « L'oublier » : la ligne disparaît, la bande reste ; `film-essai.bin` cliqué ensuite reprend |
| 67 | Le télécharger | Comme l'essai 66, avec « Le télécharger » | `autre-fichier.bin` se télécharge à part ; la bande reste |
| 68 | Ne plus attendre | « Ne plus attendre » dans la bande, puis cliquer sur `autre-fichier.bin` dans la page | La bande disparaît ; le fichier est traité comme d'habitude (déjà téléchargé après l'essai 67 : « = » sur l'icône) |
| 69 | Option coupée | Décocher « Transmettre les cookies et la page d'origine » dans les réglages de l'extension ; retirer `film-essai.bin` de l'application, le télécharger de nouveau, faire expirer les liens, « Actualiser l'adresse… » | « Page d'origine inconnue : collez l'adresse d'un lien neuf. », aucun bouton ; recocher l'option ensuite |
| 70 | Lecteur d'écran (facultatif) | Avec NVDA, les essais 65 et 66 au clavier | Le bouton et son explication sont lus à l'ouverture de la boîte ; la question est lue avec ses deux noms ; au retour du navigateur, le focus est dans la liste |

Pour ces essais, renvoyer les messages exacts quand ils diffèrent (jamais d'adresse privée).

### Résultat sous Edge (2026-12-28)

Essais 64 à 69 conformes. L'essai 64 a d'abord montré l'accueil du site au lieu de la page entière :
l'extension cherche maintenant la page parmi tous les onglets du même site quand l'onglet actif ne
convient pas (`originPage`), et l'essai refait est conforme. Après « Faire expirer les liens », la page
doit être rechargée : ses anciens liens sont refusés par le serveur, et Edge montre lui-même son échec.

### Résultat sous Firefox (2026-12-28)

Extension en module temporaire : essais 64 à 69 conformes. Essai 70 (lecteur d'écran, facultatif)
pas fait ce jour-là : reporté à l'étape 5 de la phase 11.

### Essai 70 avec NVDA sous Edge (2026-12-29)

Conforme, après une correction de la page faite avant l'essai (A28 de `docs/ACCESSIBILITE.md`) :
l'attente et le lien reçu, annoncés pendant que le navigateur est devant, sont dits au retour dans
la fenêtre d'AuroDownloader.
