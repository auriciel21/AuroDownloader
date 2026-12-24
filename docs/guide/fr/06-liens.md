# Analyse de liens

## Tous les fichiers d'une page

1. « Liens » ouvre « Analyser des liens ».
2. Collez dans « Adresse d'une page web, ou texte contenant des adresses » l'adresse d'une
   page, ou un texte qui contient des adresses, puis « Analyser » ; ou « Importer une liste
   (texte, CSV)… ». La page est lue telle quelle : ses pages liées ne sont parcourues
   qu'avec « Explorer le site » (ci-dessous).
3. AuroDownloader lit la page (sans exécuter de JavaScript) et liste les liens de fichiers,
   avec leur nom, leur taille et leur adresse. Les tailles se lisent auprès des serveurs,
   quatre à la fois.
4. **Filtres** : Extensions (`iso, zip`), Taille minimale et Taille maximale (`10M`,
   `1G`…), Expression régulière sur l'adresse. « Montrer aussi les pages et les liens sans
   extension » montre le reste. Les filtres s'appliquent aussitôt au tableau (Télécharger,
   Nom, Taille, Adresse).
5. Cochez (« Tout cocher », « Tout décocher »), choisissez « Enregistrer dans » et, si besoin,
   un « Sous-dossier », puis « Démarrer » ou « Télécharger plus tard ».

Chaque lien devient un téléchargement ; un lien refusé n'empêche pas les autres.

Les liens déjà dans la [bibliothèque](07-organisation.md#bibliothèque) sont marqués « Déjà
téléchargé » et décochés, et « Tout cocher » les laisse décochés ; cochés à la main, ils sont
téléchargés de nouveau. Un lien arrivé dans la bibliothèque entre l'analyse et l'ajout reste
dans la boîte, marqué et décoché.

## Liens d'une page ouverte dans le navigateur

Une page faite par JavaScript (boutique, galerie, page qui se remplit en défilant) n'a souvent
presque aucun lien pour « Analyser ». L'[extension du navigateur](09-extension.md) envoie
alors les liens de la page telle que vous la voyez, cadres compris, ou seulement ceux du texte
sélectionné :

1. Depuis l'extension (clic droit sur la page, ou sur une sélection, bouton de sa fenêtre, ou
   raccourci clavier), envoyez les liens à AuroDownloader. Rien n'est envoyé sans ce geste.
2. AuroDownloader passe au premier plan, et « Analyser des liens » s'ouvre avec ces liens ;
   fermé, il est lancé. Le champ d'adresse montre la page, et la ligne sous les réglages dit
   « … lien(s) envoyé(s) par le navigateur : » suivi du titre de la page.
3. Tout se passe ensuite comme pour une analyse : tailles, filtres, liens « Déjà
   téléchargé », « Démarrer » ou « Télécharger plus tard ».

Chaque fichier ajouté ainsi est demandé avec l'adresse de la page en provenance (`Referer`,
comme le navigateur : l'adresse du site seule pour un fichier d'un autre site) et
l'identification du navigateur (`User-Agent`), jamais avec ses cookies. « Explorer le site »,
la copie du site et les projets relisent l'adresse de la page sans JavaScript : ils ne
prennent pas les liens envoyés.

Si « Analyser des liens » montre déjà des liens, ou si une autre boîte est ouverte, les liens
envoyés attendent qu'elle se ferme. Non affichés, ils sont oubliés au bout de dix minutes, et
ne sont jamais enregistrés sur le disque.

## Explorer un site

Comme le « Grabber » d'IDM : AuroDownloader lit les pages d'un site de lien en lien et liste
les fichiers qu'elles citent. Rien n'est téléchargé avant votre choix.

1. Dans « Analyser des liens », collez l'adresse d'une page du site, puis, sous
   « Exploration du site », cochez « Explorer le site : lire aussi les pages liées du même
   site ».
2. Réglez l'exploration, ou choisissez un **Modèle** :
   - « Toutes les images du site », « Toutes les vidéos du site », « Tous les fichiers sauf
     pages et images » (archives, documents, musique, programmes, vidéos) : profondeur 5 ;
   - « Audio de la page et d'un niveau en dessous », « Documents de la page et d'un niveau
     en dessous » : profondeur 1.

   Un modèle coche l'exploration et remplit la profondeur et le filtre « Extensions » ;
   changés à la main, le modèle redevient « Personnalisé ».
   - **Profondeur (1 à 5)** : 1 lit la page et les pages qu'elle cite ; 2, aussi celles
     qu'elles citent, et ainsi de suite.
   - **Pages lues au plus** : 200 par défaut, 2 000 au plus.
   - **Pages à ne pas ouvrir (expression régulière)** : par défaut les pages de déconnexion
     (`logout`, `signout`, `déconnexion`…), qui fermeraient une session, et les liens de tri
     des listes de dossiers (`?C=M;O=A`…), qui redonnent la même liste ; videz le champ pour
     tout ouvrir.
   - **Rester sous le dossier de départ** : seulement les pages sous le dossier de la page
     collée.
   - **Ignorer robots.txt** : lit aussi les pages que le site demande aux robots de ne pas
     lire ; à réserver à vos propres sites.
3. « Analyser » : l'avancement s'affiche (pages lues, en attente, liens trouvés) ;
   « Arrêter l'exploration » s'arrête en gardant ce qui a été trouvé. Fermer la boîte
   l'arrête aussi.
4. À la fin, le tableau gagne deux colonnes : **Niveau** (1 pour un lien de la page de
   départ, 2 pour un lien d'une page qu'elle cite…) et **Trouvé sur** (la page qui le cite).
   Avec « Montrer aussi les pages et les liens sans extension », chaque page dit si elle a été
   lue, ou pourquoi elle ne l'a pas été (au-delà de la profondeur, autre site, robots.txt,
   exclue…).
5. Filtrez et cochez comme pour une page. **Garder l'arborescence du site** range chaque
   fichier dans un sous-dossier au nom du site, puis de ses dossiers (8 niveaux au plus) ;
   sinon, tous vont dans le dossier choisi.

Ce que fait l'exploration :

- seules les pages du **même site** (même nom d'hôte) sont lues ; les fichiers cités par
  elles sont montrés même s'ils sont sur un autre site (images d'un service tiers, par
  exemple) ;
- deux pages à la fois au plus, avec une pause d'un quart de seconde entre deux, pour ne pas
  surcharger le site ; robots.txt est respecté ;
- une page protégée par un mot de passe se lit avec les identifiants enregistrés pour son
  site (Options, Identifiants de sites) ; une page de connexion par formulaire n'est pas remplie ;
- un lien qui mène à un fichier n'est jamais téléchargé pendant l'exploration : il est rangé
  parmi les fichiers ;
- l'exploration s'arrête aussi après 256 Mio de pages lues ou 10 000 liens trouvés.

Depuis la [page distante](11-acces-distant.md), l'exploration se fait sans les identifiants
des sites, et seulement sur Internet (jamais le réseau local).

## Copier un site pour la navigation hors ligne

Après une exploration, la case **Copier le site pour la navigation hors ligne** (sous le
tableau) fait d'« Ajouter » une seule tâche, « Site : exemple.org », qui copie le site sur le
disque pour le lire sans connexion :

- les pages explorées, avec les réglages de l'exploration (profondeur, pages au plus, pages à
  ne pas ouvrir, dossier de départ, robots.txt), et leurs images, styles, scripts et polices,
  même venus d'un autre site ;
- les fichiers cochés dans le tableau (les pages cochées sont ignorées : les pages viennent de
  l'exploration) ;
- les liens des pages mènent à la copie ; un lien vers ce qui n'a pas été copié garde son
  adresse en ligne.

La copie prend un dossier au nom du site dans le dossier choisi (« exemple.org », puis
« exemple.org (1) » pour une deuxième copie), avec un sous-dossier par site. Elle garde
toujours l'arborescence du site : « Garder l'arborescence du site » ne s'applique pas.

Pendant la copie, la liste montre au lieu d'un pourcentage (le volume n'est connu qu'à la
fin) trois nombres : les éléments téléchargés, les échecs techniques (serveur qui refuse,
réseau) et les liens ignorés, laissés en ligne par choix. Un lien est ignoré quand
robots.txt le refuse, qu'il répond aux « Pages à ne pas ouvrir », qu'il mène à un autre site,
au-delà de la profondeur ou hors du dossier de départ, vers un fichier non coché ou une page
redirigée vers une page refusée, qu'il ne mène pas à une page web (un fichier texte, par
exemple), qu'il est trop gros, ou qu'une limite a arrêté la copie : ce ne sont pas des
échecs. Une fois finie, **Ouvrir** montre la page de départ dans le navigateur, et
**Afficher dans le dossier** le dossier de la copie. Les Propriétés donnent la page de
départ, les réglages, les nombres **Téléchargées** (pages, ressources et fichiers),
**Échecs techniques** et **Ignorées / laissées en ligne**, puis la liste de chacun avec sa
cause ou sa raison.

Limites : les pages faites par un script (JavaScript) sont copiées telles que le serveur les
envoie, souvent vides ; un formulaire de connexion n'est pas rempli ; la copie s'arrête
d'explorer après 1 Gio de pages et de ressources. « Supprimer aussi les fichiers terminés du
disque » n'efface que ce que la copie a écrit.

## Projets : explorations enregistrées et programmées

Un projet garde une exploration pour la refaire à la main, à heure fixe ou à intervalle : la
page de départ, les réglages de l'exploration, les filtres (extensions, tailles, expression sur
l'adresse), le choix entre la copie du site et les fichiers seuls, l'arborescence du site
et le dossier. Il ne garde pas les fichiers cochés : chaque lancement explore de nouveau le
site et prend les fichiers qui passent les filtres, nouveaux compris.

Dans la boîte « Liens », **Enregistrer comme projet…** (avec « Explorer le site ») montre
la partie **Projet** : **Nom du projet** (celui du site, proposé), **Nouveaux fichiers
seulement** (voir [Surveiller une page](#surveiller-une-page)), le **Programme** et **Lancer
maintenant**. Le programme est l'un de trois choix :

- **À la main** ;
- **À heure fixe**, avec l'**Heure** et les jours (sans jour coché : une seule fois) ;
- **À intervalle** : **Toutes les** N **minutes** ou **heures**, de 15 minutes à 7 jours,
  compté depuis le dernier lancement.

**Enregistrer le projet** l'enregistre ; **Retour aux liens** revient à l'ajout. Les filtres
de la boîte choisissent les fichiers ; sans **Copier le site pour la navigation hors ligne**,
le projet ne télécharge que ces fichiers (« Fichiers seuls »), à plat ou avec **Garder
l'arborescence du site**, et sa ligne s'appelle « Fichiers : exemple.org ».

La boîte **Projets** (barre d'outils) liste les projets : nom, adresse, programme,
prochain et dernier lancement, avec l'état de sa copie et ses nombres. **Lancer** le lance
tout de suite, **Modifier** rouvre la boîte « Liens » remplie, **Mettre en pause** arrête
ses lancements programmés sans perdre son programme (son programme se lit alors « (en
pause) », **Reprendre** les rétablit), **Supprimer** le supprime (sa tâche et ses fichiers
restent) ; **Nouveau projet…** en crée un, **Nouveau flux…** suit
un flux (voir [Flux RSS, Atom et podcasts](#flux-rss-atom-et-podcasts)).

Un projet n'a qu'une tâche, reprise à chaque lancement : sa copie est mise à jour sur place,
dans le même dossier. Les pages sont relues ; une ressource ou un fichier que le serveur dit
inchangé n'est pas retéléchargé, et compte dans **Inchangées** (dans la liste et les
Propriétés) ; un fichier changé remplace l'ancien ; un fichier disparu du site reste sur le
disque. Un lancement manqué (ordinateur éteint, moteur arrêté) se fait une fois au démarrage
suivant ; si la copie tourne encore à l'heure dite, ce lancement est sauté. Retirer la tâche
de la liste ne supprime pas le projet : son lancement suivant fait une nouvelle copie.

## Surveiller une page

**Surveiller cette page…** (boîte « Liens ») enregistre un projet qui guette les nouveaux
fichiers d'une page : la partie **Projet** s'ouvre déjà réglée, en fichiers seuls, avec
**Nouveaux fichiers seulement** coché et **À intervalle**, toutes les heures. Chaque
lancement explore la page selon les réglages et les filtres de la boîte, et ne prend que
les fichiers qu'aucun lancement précédent n'a pris : un fichier déjà pris n'est jamais
redemandé ni retéléchargé, même s'il a changé sur le site. La case vaut pour tout projet de
fichiers seuls ; elle ne s'applique pas à une copie du site.

## Flux RSS, Atom et podcasts

Un flux est un projet qui suit un flux RSS, Atom ou de podcast. **Nouveau flux…** (boîte
**Projets**) ouvre la boîte **Nouveau flux** :

- **Nom** : celui du flux, et du sous-dossier où vont ses fichiers ;
- **Adresse du flux ou de sa page** : l'adresse du flux, ou celle d'une page qui l'annonce
  (le flux annoncé est suivi, et son adresse gardée) ;
- **Prendre** : **Les fichiers joints** (par défaut), ou **Les vidéos, par yt-dlp** pour une
  chaîne vidéo (voir plus bas) ;
- **Éléments pris à la première lecture** : les plus récents, de 0 à 100 (5 par défaut ;
  de 0 à 10 pour des vidéos) ; les autres sont notés comme vus. Ensuite, seulement les
  nouveaux ;
- **Extensions (facultatif)** : sans extension, toutes les pièces jointes d'un élément (les
  épisodes d'un podcast) ; un élément sans pièce jointe n'apporte son lien que s'il a l'une
  de ces extensions ;
- le **Programme** (toutes les heures, proposé) et **Lire maintenant**.

Chaque fichier d'un élément nouveau devient un téléchargement ordinaire de la liste, dans un
sous-dossier au nom du flux, nommé par la date de l'élément et son titre (« 2026-12-04
Épisode 12.mp3 »). Un élément n'est pris qu'une fois. La lecture se fait en arrière-plan :
dans la boîte **Projets**, l'adresse s'écrit « Flux : … », et le dernier lancement dit le
nombre d'éléments nouveaux, ou l'erreur de la lecture. **Modifier** rouvre la boîte du flux.
Une lecture qui ne trouve rien de changé ne coûte presque rien au serveur.

Un flux pris sur Internet ne fait jamais télécharger un fichier de votre réseau local (box,
imprimante, NAS) : un tel fichier n'est pas pris, et la lecture le dit (« adresse du réseau
local refusée »). Le flux d'un appareil de votre réseau local, lui, y garde l'accès.

### Chaînes vidéo

Avec **Les vidéos, par yt-dlp**, chaque élément nouveau du flux est une vidéo : son lien, la
page de la vidéo, est confié à yt-dlp, comme avec **Ajouter une vidéo** (Windows et Linux).
Les pièces jointes sont alors ignorées, et la boîte montre d'autres champs :

- **Qualité** : **La meilleure**, **1080 lignes au plus**, **720 lignes au plus**, **480
  lignes au plus** ou **Son seul**. Si une vidéo n'existe pas sous le plafond, la plus
  petite est prise ;
- **Sous-titres (facultatif)** : des langues séparées par des virgules (« fr, en ») ; les
  sous-titres sont gardés à côté de chaque vidéo ;
- **Titre contient (facultatif)** : une expression cherchée dans le titre de chaque
  élément, sans tenir compte de la casse (« épisode » ne prend que les épisodes) ; vide :
  toutes les vidéos.

Chaque vidéo est nommée par sa date et le titre de l'élément (« 2026-12-09 Épisode
12.mp4 »), dans le sous-dossier du flux. Une lecture prend 10 vidéos au plus ; les
suivantes viennent à la lecture d'après. Si yt-dlp et ffmpeg manquent, la boîte propose de
les installer ; sinon la lecture dit « outils vidéo manquants », et les vidéos sont prises à
la première lecture après leur installation. Dans la boîte **Projets**, l'adresse s'écrit
« Vidéos : … », et le dernier lancement dit le nombre de vidéos nouvelles.

Donnez l'adresse de la chaîne elle-même, ou celle de son flux (icône RSS de sa page). Sur
PeerTube, la page d'une chaîne (`/c/…`) annonce son flux, mais celle d'un compte (`/a/…`)
n'annonce que le flux de toutes les vidéos du site : la boîte du flux et la boîte
**Projets** montrent le titre du flux réellement lu (« flux lu : … »), pour s'en apercevoir.

## Liens copiés

Option « Proposer d'ajouter les liens copiés » (Options, Général, désactivée par défaut) :
quand vous copiez l'adresse d'un fichier ou un lien magnet, une notification du système le
propose ; un clic ouvre « Ajouter ». Le presse-papiers n'est lu que pour cela, et rien n'en est
gardé. Si les notifications d'AuroDownloader sont coupées dans le système, les Options le
disent.
