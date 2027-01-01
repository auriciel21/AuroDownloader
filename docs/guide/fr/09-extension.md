# Extension de navigateur

L'extension confie à AuroDownloader les téléchargements du navigateur, les liens magnet et la
vidéo de la page. Elle marche avec Firefox (128 et plus), Chrome (121 et plus) et Edge, avec
l'application de bureau installée (elle passe par son relais, `auro-relay`).

## Installer

L'extension n'est ni dans la boutique de Chrome ni dans le catalogue de Firefox. L'application
de bureau l'installe avec elle, dans le dossier `extensions` de son installation, et met ce dossier à
jour avec elle. Options, Général, « Ouvrir le dossier des extensions » ouvre ce dossier (sous Windows,
par défaut `%LOCALAPPDATA%\AuroDownloader\extensions` ; paquet `.deb` :
`/usr/lib/AuroDownloader/extensions`). Son fichier `README.txt` résume ce qui suit.
L'extension est aussi publiée seule, sur la page des [publications](https://github.com/auriciel21/AuroDownloader/releases), dans
`AuroDownloader_<version>_extension.zip`.

Le plus simple : Options, Général, **Navigateurs**. Pour Firefox, « Installer l'extension »
ouvre Firefox, qui demande votre accord ; autorisez ensuite l'accès à tous les sites (voir plus
bas). Pour Edge, « Installer l'extension » ouvre la page de l'extension dans la boutique d'Edge :
cliquez sur « Obtenir » ; Edge la met ensuite à jour de lui-même. La page est introuvable tant que
Microsoft n'a pas accepté l'extension : prenez alors « Installer à la main ». Pour Chrome,
« Installer à la main » ouvre le dossier et rappelle les étapes.
Rien ne s'installe dans un navigateur sans votre accord. Si l'extension signée manque, ou si
Firefox est un paquet Snap (celui d'Ubuntu), qui ne voit pas ce dossier, Firefox s'installe
aussi à la main.

- **Chrome** : `chrome://extensions`, « Mode développeur », « Charger l'extension non
  empaquetée », dossier `AuroDownloader` du dossier `extensions`. Après une mise à jour de
  l'application, « Recharger » sous l'extension, ou redémarrez Chrome.
- **Edge**, à la main : `edge://extensions`, « Mode développeur », « Charger l'élément décompressé »,
  même dossier. Edge signale un avertissement sur `background.scripts` (pour Firefox) : il est
  sans effet. Si vous installez ensuite l'extension de la boutique, retirez celle-ci : ensemble,
  elles prendraient chacune les téléchargements.
- **Firefox** :
  - si le dossier `extensions` contient `AuroDownloader-firefox.xpi`, l'extension signée par
    Mozilla : `about:addons`, roue dentée, « Installer un module depuis un fichier… », puis ce
    fichier. Elle reste installée, et Firefox la met à jour de lui-même à partir de la
    version 0.6.0 (une version plus ancienne demande d'installer ce fichier une dernière
    fois) ;
  - sinon : `about:debugging#/runtime/this-firefox`, « Charger un module complémentaire
    temporaire… », fichier `AuroDownloader/manifest.json` du dossier `extensions`, à recharger
    à chaque démarrage de Firefox.

  Puis, dans `about:addons`, AuroDownloader, Permissions : autoriser l'accès à tous les sites,
  sans quoi les cookies ne peuvent pas être lus.

Sous Linux, le relais n'est déclaré aux navigateurs que par le paquet `.deb`, pas par
l'AppImage.

Si IDM ou un autre gestionnaire de téléchargement est installé, désactivez son extension :
sinon il prend les téléchargements avant AuroDownloader.

## Ce qu'elle fait

- **Téléchargements** : ceux de plus de 1 Mio (réglable), de tout type (réglable aussi), vont à
  AuroDownloader. Le navigateur garde le sien tant qu'AuroDownloader ne l'a pas accepté ;
  l'icône montre « ✓ » ou « ! ».
- **Clic avec Alt** : laisse ce téléchargement, ou ce lien magnet, au navigateur.
- **Sites des navigateurs** : les téléchargements des sites de Mozilla (modules, comptes,
  assistance) et des boutiques de Chrome et d'Edge restent toujours au navigateur, qui seul
  y a votre session.
- **Liens magnet** : un clic les confie à AuroDownloader (option active par défaut). Les
  fichiers `.torrent` téléchargés deviennent des torrents.
- **Menu contextuel** : « Télécharger avec AuroDownloader » sur un lien, une image, une vidéo
  ou un son ; « Télécharger la vidéo de cette page avec AuroDownloader » (meilleure qualité).
- **Contenu d'une archive** : « Voir le contenu de l'archive » du menu contextuel d'un lien
  dont le nom finit par une extension d'archive (`.zip`, `.7z`, `.rar`, `.tar.gz`…) ouvre, dans
  un nouvel onglet, la liste des fichiers qu'elle contient, avant de la télécharger, comme la
  boîte [Contenu de l'archive](03-telechargements.md#contenu-dune-archive) de l'application :
  alertes, tri, filtre, 500 lignes puis « Afficher plus ». La liste s'arrête à 2 000 entrées
  (« Liste coupée », avec le nombre total). **Télécharger avec AuroDownloader** confie ensuite
  le fichier, avec les cookies de la page si ce réglage est coché. Un format ou un serveur qui
  ne permet pas cette lecture donne « Le contenu sera visible après le téléchargement ». En
  navigation privée, Firefox ouvre la liste dans la fenêtre privée ; Chrome et Edge ne
  l'ouvrent pas (elle irait dans une fenêtre ordinaire) et le disent par un message.
- **Liens de la page** : « Analyser les liens de cette page avec AuroDownloader » (clic droit
  sur la page), « Analyser les liens de la sélection avec AuroDownloader » (clic droit sur un
  texte sélectionné, à côté de ses liens : un clic droit sur un lien donne le menu du lien), le
  bouton **Liens de cette page** de la fenêtre de l'icône, ou le raccourci Alt+Maj+L envoient
  les liens de la page telle que vous la voyez (construite par JavaScript, cadres compris), ou de la sélection seule, à la boîte « Analyser des liens »
  d'AuroDownloader, qui s'ouvre s'il est fermé (voir
  [Liens d'une page ouverte dans le navigateur](06-liens.md#liens-dune-page-ouverte-dans-le-navigateur)).
  Les fichiers ajoutés ensuite partent avec la page en provenance et l'identification du
  navigateur, jamais avec ses cookies. L'icône montre « ✓ » quand AuroDownloader a reçu les
  liens, « ! » sinon : page que l'extension ne peut pas lire (pages du navigateur, boutique
  d'extensions, PDF affiché par le navigateur), aucun lien, ou AuroDownloader introuvable (les
  liens l'attendent alors dix minutes : ouvrez-le). Une page trop grande n'est lue qu'en
  partie, et AuroDownloader le dit. Un envoi depuis une fenêtre de navigation privée n'est
  noté nulle part dans l'extension. Le raccourci se change dans les réglages des raccourcis du
  navigateur (`chrome://extensions/shortcuts`, `edge://extensions/shortcuts`, ou « Gérer les
  raccourcis d'extensions » des modules de Firefox).
- **Fenêtre de l'icône** : la vidéo de la page, avec le choix de la qualité, du son seul et des
  sous-titres, puis « Télécharger ». Une page de liste de lecture est seulement nommée, avec le
  nombre de ses vidéos : ses vidéos se choisissent dans l'application, bouton « Vidéo » (voir
  [Listes de lecture](05-video.md#listes-de-lecture)).
- **Vidéos repérées** : quand un onglet lit une vidéo (liste HLS ou DASH, fichier vidéo ou son
  d'au moins 1 Mio), l'icône montre leur nombre, et sa fenêtre les liste sous « Vidéos
  repérées dans cet onglet ». **Choisir** décrit la vidéo et propose ses qualités, la meilleure
  cochée ; **Analyser la page** décrit plutôt la page entière, comme avant. La vidéo part avec
  les cookies et la page d'origine si ce réglage est coché : une vidéo d'un site où l'on est
  connecté (un site de cours, par exemple) se télécharge comme le navigateur la lit. Rien
  n'est ajouté dans les pages.
- **Vidéos protégées** : une vidéo protégée (DRM ou flux chiffré) n'est jamais téléchargée ;
  la fenêtre de l'icône le dit.
- **Déjà téléchargé** : un fichier déjà dans la
  [bibliothèque](07-organisation.md#bibliothèque) n'est téléchargé ni par AuroDownloader ni par
  le navigateur ; l'icône montre « = », et la fenêtre de l'icône le liste sous « Déjà
  téléchargés » avec **Télécharger quand même** et **Oublier**. Il en va de même d'une vidéo
  (fenêtre de l'icône ou menu contextuel) : elle y est listée sous son titre, et **Télécharger
  quand même** reprend la qualité et les sous-titres choisis.
- **Navigation privée** : ce qui part d'une fenêtre privée (téléchargement confié, lien
  magnet, `.torrent`, vidéo, menu contextuel) ne laisse rien sur le disque. Les réglages
  n'en montrent pas le « Dernier envoi » : seule l'icône dit le résultat. Un fichier déjà
  téléchargé est gardé en mémoire : il n'apparaît sous « Déjà téléchargés » que dans la
  fenêtre de l'icône d'une fenêtre privée, et il est oublié à la fermeture de la dernière
  fenêtre privée.

La page [Confidentialité](https://github.com/auriciel21/AuroDownloader/blob/main/docs/CONFIDENTIALITE.md), ouverte aussi
depuis les réglages de l'extension, dit ce qu'elle lit, à qui elle le transmet (l'application,
sur votre ordinateur) et ce qu'elle garde.

## Réglages

Fenêtre de l'icône, « Réglages » :

- Confier les téléchargements à AuroDownloader, seulement à partir d'une taille ;
- **Types de fichiers confiés** : « Tous les types » (par défaut), « Seulement les types
  choisis » ou « Tous sauf les types choisis ». Les types choisis sont des catégories
  (Archives, Documents, Images, Musique, Programmes, Vidéos) et, dans « Autres extensions »,
  des extensions écrites à la main (`dmg, apk, tar.gz`). Le type se lit sur le nom du
  fichier, sinon sur celui qu'annonce le serveur ; un fichier de type inconnu reste au
  navigateur avec « Seulement », et part vers AuroDownloader avec « Tous sauf ». Les fichiers
  `.torrent`, les liens magnet et le menu contextuel ne sont pas concernés ;
- Sites exclus (un par ligne ; leurs sous-domaines aussi) ;
- Aussi en navigation privée (téléchargements et liens magnet des fenêtres privées) ;
- **Transmettre les cookies et la page d'origine** : pour les téléchargements qui demandent
  d'être connecté ; AuroDownloader range les cookies dans le coffre du système. La page sert
  aussi à [actualiser un lien expiré](03-telechargements.md#déplacer-renommer-actualiser-retélécharger) ;
  elle n'est pas transmise depuis une fenêtre privée ;
- Confier les liens magnet à AuroDownloader ;
- **Repérer les vidéos lues dans les onglets** (actif par défaut) : le nombre de vidéos
  repérées sur l'icône, et leur liste dans sa fenêtre ;
- **Liaison avec AuroDownloader**, « Vérifier » : « Relais présent » si tout va bien.
