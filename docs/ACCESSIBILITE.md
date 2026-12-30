# Revue d'accessibilité : WCAG 2.2, niveaux A et AA

Phase 7, étape 7 (exigence N-09, SPEC 3 et 9.1), revue du 2026-11-18. Cible : la conformité
WCAG 2.2 niveau AA de l'interface graphique.

**Méthode**, décidée par l'utilisateur le 2026-11-18 :
- des tests automatiques sur chaque interface ;
- la lecture du code et des styles, critère par critère ;
- des essais réels avec un lecteur d'écran sur chaque système, faits par l'utilisateur ;
- les défauts corrigés au fil, chacun couvert par un test quand c'est possible.

## 1. Périmètre

| Interface | Code | Lecteur d'écran de l'essai |
|---|---|---|
| Application de bureau (Windows, Linux) | page `ui/src` dans Tauri (WebView2, WebKitGTK) | NVDA (Windows), Orca (Linux) |
| Interface web distante | la même page, servie par le moteur | celui du navigateur ou du téléphone |
| Application Android | `apps/android` (Jetpack Compose, Material 3) | TalkBack |
| Extension (fenêtre de l'icône, options, contenu d'une archive) | `extension/popup.*`, `extension/options.*`, `extension/archive*` | NVDA, dans le navigateur |

Hors périmètre :
- la CLI : texte en terminal, lu tel quel par les lecteurs d'écran ;
- les menus contextuels et les notifications du navigateur et du système : dessinés par
  eux.

## 2. Tests automatiques

| Test | Ce qu'il vérifie | Ses limites |
|---|---|---|
| `ui/tests/axe.test.js` | axe-core 4.14 (règles WCAG 2.0 à 2.2, A et AA, et bonnes pratiques) sur le balisage de la fenêtre et de chacune des 23 boîtes. Le contenu caché est montré : messages d'erreur, sections selon l'état | Sans mise en page : ni contraste, ni taille, ni focus |
| `ui/tests/live.test.js` | La vraie page (`main.js`), branchée à un faux moteur qui tient des tâches dans tous les états. axe-core passe sur ce que le script dessine : lignes, arborescence, Propriétés de chaque état, clé SSH, menu, chaque rubrique des Options, boîtes de la barre d'outils. Le parcours au clavier est vérifié : flèches, Entrée, Maj+F10, Échap, focus qui entre dans une boîte puis revient. Les messages pendant qu'une boîte est ouverte sont vérifiés aussi (A14 à A17) : zones de messages de chaque boîte présentes dès le chargement, erreur dans la boîte et liée au champ avant qu'il prenne le focus, boîte « Ajouter » ouverte jusqu'au succès | jsdom ne montre rien : le focus de `showModal` et de `close` est imité, selon la norme HTML ; ce que lit vraiment un lecteur d'écran (ordre, coupures) ne se voit qu'aux essais réels |
| `ui/tests/contrast.test.js` | Les contrastes des couleurs de `style.css`, thèmes clair et sombre, couleur par couleur selon leur usage réel : 4,5:1 pour le texte (1.4.3) ; 3:1 pour le focus, les icônes et les bords des champs (1.4.11) | Couleurs pleines seulement ; les dégradés des barres de progression sont vus à la main |
| `extension/tests/a11y.test.cjs` | axe-core sur la fenêtre de l'icône (vidéo décrite, déjà téléchargés, flux repérés, relais absent), sur les options et sur le contenu d'une archive, avec leurs scripts, en français et en anglais ; contrastes d'`options.css` | Comme la page |
| `apps/android/app/src/androidTest/…/AccessibilityTest.kt` | L'application réelle, avec les contrôles de l'Accessibility Test Framework de Google à chaque action : liste vide et avec une tâche, boîte d'ajout, réglages vue par vue jusqu'en bas, détails, contenu d'une archive, bibliothèque (aide, puce, fiche, tags et note, retrait, statistiques). Ces contrôles couvrent la taille des cibles, les noms lus, les doublons et les contrastes que l'outil sait mesurer. En plus, l'arbre d'accessibilité réel d'Android, celui que lit TalkBack : tout élément cliquable porte son nom ou le tient de textes à l'intérieur, jamais d'une icône seule (A12, A13) | La section de la clé SSH demande un vrai serveur SFTP : elle est vue à l'essai réel (capture du 2026-11-17, essai TalkBack du 2026-11-18). Un élément coupé par le bord d'une zone qui défile n'est jugé que dans une vue où il est entier |

**Garde-fous des tests.**
- **axe.** Une règle qu'axe n'a pas pu exécuter compte comme un échec. Ce n'est pas
  théorique : une boîte ouverte lui faisait sauter toutes ses règles faute
  d'`elementFromPoint` dans jsdom, et les 20 boîtes « passaient » sans rien vérifier. De même,
  depuis axe-core 4.14, la règle du nom dans l'étiquette (2.5.3) mesure le texte au canvas,
  absent de jsdom : un contexte 2D minimal (`ui/tests/text-canvas.cjs`) lui fait lire tout texte
  comme du texte (aucune police d'icônes dans nos pages), et elle s'exécute en entier.
- **Défaut glissé.** Les tests de la page et de l'extension glissent un défaut (bouton
  sans nom, champ sans étiquette) et exigent qu'il soit vu.
- **Défauts remis.** Le contrôle de l'arbre réel d'Android a été essayé contre les deux
  défauts trouvés par TalkBack, remis un à un dans l'application : il échoue sur chacun
  (2026-11-18). De même, les tests des messages de la page échouent sur l'ancien code et
  sur la version intermédiaire essayée avec NVDA (erreur écrite après la réouverture de la
  boîte).

**Lancement.**
- Page et extension : `cd ui && npm ci --ignore-scripts`, puis `node --test ui/tests/*.test.js
  extension/tests/*.test.cjs`. axe-core et jsdom sont des dépendances de développement, jamais
  livrées (SPEC 8.3).
- Android : sur un appareil, par `am instrument` (`CLAUDE.md`).
- Les trois tourneront dans l'intégration continue de l'étape 8 ; Android y tournera sur
  l'émulateur.

## 3. Revue critère par critère

Légende des statuts :

| Statut | Sens |
|---|---|
| Oui | Conforme. Le test ou la vérification est indiqué |
| Corrigé | Défaut trouvé par cette revue, corrigé (section 4) |
| S. o. | Sans objet |
| Essai | À confirmer par l'essai réel (section 6) |

Colonnes :
- **Page** : l'application de bureau et l'interface distante.
- **Android** et **Ext.** (extension) : leur statut est le même que celui de la page quand
  la case est vide.

| Critère | Niv. | Page | Android | Ext. | Vérification, remarques |
|---|---|---|---|---|---|
| 1.1.1 Contenu non textuel | A | Corrigé | Oui | Oui | Les icônes ont `aria-hidden` à côté d'un texte. La carte des segments (`role="img"`) n'avait pas de nom. Android : icônes avec `contentDescription`, ou décoratives à `null` à côté d'un texte (ATF) |
| 1.2.1 à 1.2.5 Médias temporels | A, AA | S. o. | S. o. | S. o. | Aucune vidéo ni aucun son dans l'interface ; les vidéos téléchargées ne sont pas lues par l'application |
| 1.3.1 Information et relations | A | Corrigé | Oui | Oui | Repères `header`, `nav`, `main`, `footer` (la barre d'outils était hors de tout repère). Tableau `role="grid"` avec `aria-sort` et `aria-selected`. Groupes de champs avec `fieldset` et `legend`. Boîtes nommées par leur titre. Android : `selectableGroup` et `Role.RadioButton` pour les choix |
| 1.3.2 Ordre séquentiel logique | A | Oui | Oui | Oui | L'ordre du DOM suit l'ordre visuel ; aucun `tabindex` positif |
| 1.3.3 Caractéristiques sensorielles | A | Oui | Oui | Oui | Aucune consigne ne repose sur la forme, la place ou la couleur seules |
| 1.3.4 Orientation | AA | Oui | Oui | Oui | Aucune orientation imposée : manifeste Android sans `screenOrientation`, page fluide |
| 1.3.5 Finalité des champs | AA | Oui | S. o. | S. o. | Aucun champ ne recueille des données de l'utilisateur au sens du critère : les identifiants de sites et du proxy sont ceux de tiers, rangés au coffre, et leurs champs gardent `autocomplete="off"` (décision de l'utilisateur du 2026-11-18 : aucun gestionnaire de mots de passe du navigateur ne garde ces secrets, qui restent au coffre du système, SPEC 8.2). Le jeton de l'interface distante a `autocomplete="new-password"` |
| 1.4.1 Utilisation de la couleur | A | Oui | Oui | Oui | L'état d'une tâche est toujours écrit (colonne État, résumé Android) ; la couleur ne fait que le doubler |
| 1.4.2 Contrôle du son | A | S. o. | S. o. | S. o. | Aucun son |
| 1.4.3 Contraste (minimum) | AA | Corrigé | Oui | Oui | `contrast.test.js` sur 17 couples par thème. « Terminé » sur une ligne choisie était à 4,03:1 en thème clair. Android : couleurs de Material 3, et ATF. Extension : `a11y.test.cjs` |
| 1.4.4 Redimensionnement du texte | AA | Corrigé | Oui | Oui | Le bureau n'avait aucun zoom (Tauri le coupe par défaut) : `zoomHotkeysEnabled`, Ctrl+ et Ctrl−. Distante : zoom du navigateur. Android : tailles en `sp`, qui suivent la taille de police du système. **Essai** : 200 % sur le bureau |
| 1.4.5 Texte sous forme d'image | AA | Oui | Oui | Oui | Aucun. Le QR code de l'accès à distance est accompagné de son adresse en texte |
| 1.4.10 Redistribution | AA | Oui | Oui | Oui | Disposition étroite par requêtes média : barre défilante, tableau en cartes, cibles de 44 px ; essayée sur téléphone avec l'interface distante (étape 3e). À 400 %, une fenêtre de 1 280 px fait 320 px CSS et prend cette disposition. **Essai** |
| 1.4.11 Contraste du contenu non textuel | AA | Corrigé | Oui | Corrigé | Les bords des champs, listes et boutons étaient à 1,6:1 (page) et 1,4:1 (extension) : couleurs `--control-border` et `--control`, à 3:1 au moins. Contour du focus de 4,8:1 à 9,7:1 |
| 1.4.12 Espacement du texte | AA | Oui | Oui | Oui | Hauteurs en `min-height`, textes qui passent à la ligne (`overflow-wrap`). Les colonnes du tableau coupent par points de suspension, avec le texte entier dans les Propriétés |
| 1.4.13 Contenu au survol ou au focus | AA | Oui | S. o. | Oui | Seules infobulles : les `title` natifs, gérés par le navigateur. Le menu s'ouvre au clic ou au clavier, et se ferme par Échap |
| 2.1.1 Clavier | A | Oui | Oui | Oui | Toutes les commandes au clavier : flèches, Entrée, Suppr, menu par Maj+F10 ou la touche Menu, Ctrl+N (`live.test.js`). Le glisser-déposer de liens a son équivalent : « Ajouter ». Android : navigation au clavier de Compose |
| 2.1.2 Pas de piège au clavier | A | Oui | Oui | Oui | Boîtes natives `dialog` (Échap) ; le menu se ferme par Échap et rend le focus (`live.test.js`) |
| 2.1.4 Raccourcis à caractère unique | A | Oui | S. o. | S. o. | Aucun raccourci d'un seul caractère. Suppr et les flèches n'agissent que dans le tableau qui a le focus |
| 2.2.1 Réglage du délai | A | Oui | Oui | Oui | Aucun délai imposé. Une session distante dure 30 jours (exception des plus de 20 heures). Les messages « Enregistré » qui s'effacent ne demandent aucune action |
| 2.2.2 Mettre en pause, arrêter, masquer | A | Oui | Oui | Oui | Seul mouvement : le reflet des barres de progression. Il s'arrête avec « Réduire les animations » (`prefers-reduced-motion`) et n'existe pas sous Linux. L'avancement chiffré est une mise à jour d'un état demandé par l'utilisateur |
| 2.3.1 Pas plus de trois flashs | A | Oui | Oui | Oui | Aucun flash |
| 2.4.1 Contourner des blocs | A | Corrigé | S. o. | Oui | Repères (voir 1.3.1) ; titre `h1` caché en tête de la fenêtre, puis titres `h2` |
| 2.4.2 Titre de page | A | Oui | Oui | Oui | `<title>` ; chaque boîte nommée par son titre ; titres d'écran Android dans la barre du haut |
| 2.4.3 Parcours du focus | A | Oui | Oui | Oui | Le focus entre dans chaque boîte et revient à son origine : Propriétés et menu dans `live.test.js`, autres boîtes par le même code |
| 2.4.4 Fonction du lien | A | Oui | S. o. | Oui | Liens au texte explicite (« Options », pages d'aide) |
| 2.4.5 Accès multiples | AA | S. o. | S. o. | S. o. | Application à un seul écran principal : l'exception du critère (étape d'un processus) s'applique aux boîtes |
| 2.4.6 En-têtes et étiquettes | AA | Oui | Oui | Oui | Chaque champ a son étiquette visible (axe) ; rubriques titrées |
| 2.4.7 Visibilité du focus | AA | Oui | Oui | Oui | `:focus-visible` à 2 px partout, ligne active du tableau comprise ; contraste vérifié (1.4.11). Android : indication de Compose |
| 2.4.11 Focus non masqué (minimum) | AA | Corrigé | Oui | Oui | L'en-tête du tableau reste collé en haut : une ligne atteinte en remontant pouvait passer dessous. `scroll-padding-top` la fait s'arrêter dessous. **Essai** |
| 2.5.1 Gestes de pointeur | A | Oui | Oui | Oui | Aucun geste à plusieurs points ni à tracé |
| 2.5.2 Annulation du pointeur | A | Oui | Oui | Oui | Les actions partent au relâchement (clics natifs) |
| 2.5.3 Nom accessible dans l'étiquette | A | Oui | Oui | Oui | Les boutons à texte ont ce texte pour nom, ou un nom qui commence par lui (« Parcourir : dossier de destination », A20 bis). Le bouton de ligne Android, icône seule, ajoute le nom du fichier à l'action |
| 2.5.4 Activation par le mouvement | A | S. o. | S. o. | S. o. | Aucune |
| 2.5.7 Mouvements de glissement | AA | Écart (2026-11-26) | Oui | Oui | Déposer un lien ou un `.torrent` sur la fenêtre, avec « Ajouter » pour équivalent. Le redimensionnement des champs de texte est natif et facultatif. Depuis le 2026-11-26 (décision de l'utilisateur), une boîte se déplace en glissant son titre : commodité seulement, la boîte et la fenêtre restent entièrement utilisables sans la déplacer, et Alt+flèches la déplace au clavier (Alt+Début la remet au centre) ; mais aucun équivalent à un seul pointeur sans glisser : écart, noté |
| 2.5.8 Taille de la cible (minimum) | AA | Corrigé | Corrigé | Oui | Page : la flèche de l'arborescence faisait 22 px de large, elle fait 24 px ; boutons de 28 px de haut ; cibles de 44 px en disposition étroite. Android : les choix des réglages faisaient 36 dp, ils font 48 dp (ATF) |
| 3.1.1 Langue de la page | A | Oui | Oui | Oui | `lang` suit la langue choisie (français ou anglais) ; Android suit la langue du système |
| 3.1.2 Langue d'un passage | AA | Oui | Oui | Oui | Noms de fichiers et adresses non traduits, sans langue propre ; aucun passage dans une autre langue |
| 3.2.1 Au focus | A | Oui | Oui | Oui | Le focus ne déclenche rien |
| 3.2.2 À la saisie | A | Oui | Oui | Oui | Un réglage changé s'applique sans changer d'écran ni de contexte |
| 3.2.3 Navigation cohérente | AA | Oui | Oui | S. o. | Barre d'outils et rubriques au même endroit partout |
| 3.2.4 Identification cohérente | AA | Oui | Oui | Oui | Mêmes libellés pour les mêmes fonctions (bureau et Android partagent leurs libellés) |
| 3.2.6 Aide cohérente | A | S. o. | S. o. | S. o. | Aucun mécanisme d'aide répété d'un écran à l'autre ; le guide viendra à l'étape 9 |
| 3.3.1 Identification des erreurs | A | Corrigé | Oui | Oui | Messages en texte avec `role="alert"`, focus sur le champ fautif (règles, miroirs, adresses, empreinte), qui porte l'erreur (`aria-invalid`, `aria-describedby` : A15, A17) ; Android : texte d'erreur sous le champ et messages en bas d'écran |
| 3.3.2 Étiquettes ou instructions | A | Oui | Oui | Oui | Étiquettes visibles, notes liées par `aria-describedby` (format attendu, exemples) |
| 3.3.3 Suggestion après une erreur | AA | Oui | Oui | Oui | Les messages disent quoi faire (ex. : « essayer l'adresse en ftp:// », format du jeton) |
| 3.3.4 Prévention des erreurs | AA | Oui | Oui | S. o. | Aucune transaction juridique ou financière. Ce qui efface des fichiers demande une confirmation (Supprimer, Retélécharger, clé SSH) |
| 3.3.7 Saisie redondante | A | Oui | Oui | Oui | Rien n'est redemandé dans un même parcours ; les champs gardent leur saisie après un refus |
| 3.3.8 Authentification accessible (minimum) | AA | Oui | S. o. | S. o. | Interface distante : un jeton collé (copier-coller permis), ou le QR code qui le porte ; aucun test cognitif |
| 4.1.2 Nom, rôle et valeur | A | Corrigé | Oui | Oui | axe : `aria-labelledby` interdit sur deux `<pre>` (devenus `role="region"`), titres et boutons vides dans le balisage avant le script. Android : ATF, rôles des choix et des interrupteurs |
| 4.1.3 Messages d'état | AA | Corrigé | Oui | Oui | `role="status"` et `role="alert"` ; zone `aria-live` des annonces après une action (miroir, empreinte, limite) ; dans la boîte ouverte, s'il y en a une (A14 à A16, essai NVDA). Android : messages en bas d'écran, lus par TalkBack |

## 4. Constats et corrections

| # | Défaut | Critère | Interface | Correction | Commit |
|---|---|---|---|---|---|
| A1 | Bords des champs, listes et boutons à 1,6:1 | 1.4.11 | page | Couleur `--control-border` (3,7:1 clair, 3:1 au moins sombre) | 960260a |
| A2 | « Terminé » sur une ligne choisie à 4,03:1 (thème clair) | 1.4.3 | page | Vert `#256b29` (5,1:1) | 960260a |
| A3 | Carte des segments (`role="img"`) sans nom | 1.1.1, 4.1.2 | page | Nommée par son titre | 960260a |
| A4 | `aria-labelledby` interdit sur les `<pre>` du diagnostic | 4.1.2 | page | `role="region"` | 960260a |
| A5 | Barre d'outils hors de tout repère, aucun `h1` | 1.3.1, 2.4.1 | page | `<header>`, `<h1>` caché | 960260a |
| A6 | Titre des Propriétés et bouton Pause vides avant le script | 4.1.2 | page | Textes par défaut | 960260a |
| A7 | Flèche de l'arborescence de 22 px de large | 2.5.8 | page | 24 px | 960260a |
| A8 | Bords des champs à 1,4:1 | 1.4.11 | extension | Couleur `--control` | fb10073 |
| A9 | Choix à bouton radio des réglages de 36 dp | 2.5.8 | Android | Hauteur de 48 dp au moins, composant `Choice` partout | 2d458f5 |
| A10 | Aucun zoom au bureau | 1.4.4 | bureau | `zoomHotkeysEnabled` (Ctrl+, Ctrl−, Ctrl+0) | c474b91 |
| A11 | Ligne active masquable par l'en-tête collé du tableau | 2.4.11 | page | `scroll-padding-top` | c474b91 |
| A12 | Bouton flottant « Ajouter » sans nom pour TalkBack, inopérant au double appui : la forme à `text` et `icon` de Material 3 retire le texte de l'arbre d'accessibilité | 4.1.2, 2.5.3 | Android | Forme à contenu libre : le texte fait le nom du bouton | 07a08d5 |
| A13 | « Réglages » et les deux « Retour » lus sur leur icône, qui ne réagit pas au double appui : le nom était sur un nœud intérieur non cliquable | 4.1.2 | Android | Nom posé sur le bouton lui-même, icône sans description | 07a08d5 |
| A14 | Erreurs et annonces muettes pendant qu'une boîte est ouverte : bandeau d'erreur et zone `aria-live` de la fenêtre sont inertes derrière une boîte modale (ajout refusé, miroir, empreinte, limite des Propriétés, action de fin) | 4.1.3, 3.3.1 | page | Messages dans la boîte au premier plan, zones de chaque boîte | 130103b |
| A15 | Ajout refusé lu en dernier, après tout le texte de la boîte, et sans l'état « non valide » : la boîte se refermait puis se rouvrait, et NVDA la relisait en entier | 3.3.1, 4.1.3 | page | La boîte « Ajouter » reste ouverte jusqu'au succès ; l'erreur est liée au champ (`aria-invalid`, `aria-describedby`) avant qu'il prenne le focus (aussi : empreinte et miroir des Propriétés, champ refusé d'une règle) | 130103b |
| A16 | Première annonce d'une boîte muette (« Empreinte retirée ») : zone `aria-live` créée au moment du message | 4.1.3 | page | Zones de chaque boîte créées au chargement | 130103b |
| A17 | Échec de suppression d'identifiants ou d'une clé SSH invisible : effacé aussitôt par la relecture de la liste | 3.3.1 | page | Liste relue, focus placé, puis le message | 130103b |
| A18 | Ligne du tableau muette sous Orca : sans nom propre, WebKitGTK ne le tire pas de ses cellules (Chromium, oui) | 4.1.2 | page (bureau Linux) | Chaque ligne nommée par ses cellules (`aria-labelledby`) | 2103498 |
| A19 | Focus rendu au bouton suivant (« Afficher dans le dossier ») au retour de l'Explorateur ouvert par « Ouvrir le dossier » de la boîte « Fichier suspect » : la boîte se fermait après l'ouverture de l'Explorateur, fenêtre inactive, et WebView2 ne rendait pas le focus à ce qui l'avait ouverte (essai NVDA du 2026-12-17) | 2.4.3 | page (bureau Windows) | Boîte fermée d'abord, puis l'Explorateur ; test de la page vivante | lot 3 de l'étape 9.6 |
| A20 | Résultat d'un envoi de liens par l'extension jamais lu : la boîte « Analyser des liens » de l'application prend le focus aussitôt, avant que NVDA lise la ligne de résultat de la fenêtre de l'icône, et la ligne d'état de la boîte, remplie avant l'ouverture, n'était pas annoncée (essai 58 du 2026-12-24) | 4.1.3 | page (bureau), extension | Ligne d'état liée au champ d'adresse (`aria-describedby`) avant son focus, lue avec lui ; déliée à la première analyse ou exploration et à la fermeture ; test de la page vivante | lot 4 de l'étape 5 de la phase 10 |
| A20 bis | Six boutons « Parcourir… » nommés sans leur texte visible (« Changer le dossier de destination », « Choisir le certificat »…), et « Download anyway » de l'extension nommé « Download <nom> anyway » en anglais : un utilisateur de la commande vocale qui dit ce qu'il voit ne les atteint pas (trouvé par axe-core 4.14, 2026-12-26) | 2.5.3 | page, extension | Nom qui commence par le texte visible : « Parcourir : dossier de destination », « Parcourir : certificat »…, « Download anyway: <nom> » | lot 3 de l'étape 7 de la phase 10 |
| A21 | Nombre de résultats de la recherche de la liste jamais lu : écrit 0,3 s après la dernière lettre, juste après la refonte du tableau et de l'arborescence, il se perdait (mesuré avec NVDA : perdu à 0,3 s, lu à 1 s ; la même zone parle sans changement autour) | 4.1.3 | page | Annonces dites à part, 0,9 s après l'affichage (`announceLater`) : recherche de la liste, nombre d'entrées de la bibliothèque, confirmations de son volet, total des statistiques ; redites après la ligne quand Entrée suit la frappe | phase 11, étape 5 |
| A22 | Bibliothèque : « (introuvable) » écrit à côté du bouton du nom, donc jamais lu en avançant avec Tab | 1.3.1, 4.1.2 | page | Nom du bouton : « rapport.pdf (introuvable) » | phase 11, étape 5 |
| A23 | Bibliothèque : choisir une entrée ouvre ses détails sous la liste sans que rien ne le dise | 4.1.3 | page | Annonce « Détails affichés sous la liste. » | phase 11, étape 5 |
| A24 | Boîtes « Vidéo », « Liens », « Projets » et « Flux » : états écrits en même temps qu'un tableau refait ou qu'un champ qui prend le focus (perdus comme A21) ; titre de la vidéo ou de la liste trouvée, effet d'un filtre et nombre de cases cochées jamais dits | 4.1.3 | page | Annonces dites à part (`sayStatus`, `announceLater`) : début et fin d'une analyse, « Vidéo trouvée », « Liste de lecture trouvée », nombres cochés, nombre de projets, actions d'un projet, flux enregistré | phase 11, étape 5 |
| A25 | Adresse refusée des boîtes « Vidéo » et « Liens » : message affiché sans être lié au champ, qui prend le focus | 3.3.1 | page | Erreur liée au champ avant son focus (`linkedError`) | phase 11, étape 5 |
| A26 | Bouton grisé pendant son propre travail (« Analyser » des liens, installation de yt-dlp et ffmpeg) : le focus se perd ; fin de l'installation jamais dite dans les boîtes « Vidéo » et « Flux » | 2.4.3, 4.1.3 | page | Focus rendu à la fin de l'analyse ; bouton d'installation en `aria-disabled` ; début et fin dits dans la boîte ouverte | phase 11, étape 5 |
| A27 | Extraction et règles : étapes, fin, règle choisie et actions écrites en même temps que la boîte ou la liste se refait (perdues comme A21) ; mise à la corbeille arrivée aussitôt après la fin, qui la remplaçait ; focus perdu quand « Extraire » ou « Enregistrer » d'une règle est refusé sans champ en cause | 2.4.3, 4.1.3 | page | Annonces dites à part (`sayStatus`, `announceLater`), fin et corbeille ensemble ; résumé de la règle lu en entrant dans la liste (`aria-describedby`) ; focus rendu au bouton | phase 11, étape 5 |
| A28 | Lien expiré : attente commencée, lien reçu, lien illisible ou délai passé, annoncés pendant que le navigateur est devant : le lecteur d'écran les tait | 4.1.3 | page, bureau | Annonce gardée et dite au retour dans la fenêtre (`announceOnReturn`) | phase 11, étape 5 |
| A29 | Notifications, export et import des réglages, identifiants, clés SSH, plugins, appareils, proxy, diagnostic : résultats écrits en même temps que la liste refaite, la boîte fermée ou le focus déplacé (perdus comme A21) ; focus perdu quand le bouton, grisé pendant son travail, échoue ou que l'on renonce dans la boîte du système ; avancement d'une mise à jour redit à chaque morceau | 2.4.3, 4.1.3 | page | Annonces dites à part (`announceLater`, `sayStatus`) ; résumé de la destination lu en entrant dans la liste ; début de l'essai d'envoi dit ; focus rendu au bouton (`enableAgain`) ; texte d'avancement hors des zones annoncées | phase 11, étape 5 |
| A30 | Avertissements des petites boîtes montrés mais jamais lus à l'ouverture : clé d'un serveur SSH changée et son empreinte, fichiers partiels supprimés (« Supprimer », « Retélécharger »), éléments importés désactivés, fermeture de l'application par une mise à jour | 1.3.1, 3.3.2 | page | Boîte liée à ceux de ses textes qui sont montrés (`describeBy`) | phase 11, étape 5 |
| A31 | Sous Linux, Orca 46 tait l'élément choisi aux flèches dans les listes des Options (règles, identifiants, clés SSH, notifications, plugins, appareils) : rien ne dit ce que « Modifier… » ou « Supprimer » va toucher ; il tait aussi le champ du mot de passe d'une archive, donc « Mot de passe faux ». Plus large : WebKitGTK rend une description vide quand `aria-describedby` vise un élément `role="alert"` ou `role="status"`, donc aucune erreur de champ n'accompagnait son champ (l'arbre et une page d'essai le montrent) | 3.3.1, 4.1.2 | page (bureau Linux) | Boutons de ces listes décrits par l'élément choisi (`describeChosen`) ; texte d'une erreur de champ dans un `span` de l'alerte, seul lié (`writeLive`, `errorTextId`) ; trois notes liées passées de `role="status"` à `aria-live` ; erreur du mot de passe liée aussi au bouton « Extraire » | phase 11, étape 5 |
| T1 | Les tests axe des boîtes passaient sans rien vérifier | — | tests | `elementFromPoint` fourni, règle sautée = échec, défaut glissé | 960260a |
| T3 | La règle 2.5.3 (`label-content-name-mismatch`), marquée expérimentale jusqu'à axe-core 4.10, ne tournait pas : A20 bis passait | — | tests | axe-core 4.14, où elle tourne par défaut, avec un contexte 2D minimal pour jsdom (`text-canvas.cjs`) | lot 3 de l'étape 7 de la phase 10 |
| T2 | A12 et A13 passaient les contrôles de l'ATF et l'arbre sémantique de Compose, qui les voyaient nommés | — | tests | Contrôle de l'arbre réel d'Android (`assertButtonsNamed`) | 07a08d5 |

## 5. Restes et risques connus

- **Couleur des barres de progression d'Android.** Le vert des tâches terminées
  (`#43A047`) est à environ 3,3:1 sur une surface blanche du thème clair : il tient le minimum de
  1.4.11 de justesse. L'état est toujours écrit à côté.
- **Zoom sous Linux.** Tauri l'imite par `set_webview_zoom` (pas de 20 %) : vérifié à
  l'essai Orca, correct.
- **Orca 46.1 et WebKitGTK.** Orca traite l'application comme une application WebKitGTK
  (script `WebKitGtk`), pas comme une page de navigateur. Constaté le 2026-11-18, sans
  correction possible dans l'application :
  - les lettres restent des raccourcis de navigation structurelle dans un champ : il faut
    Orca+Z avant de taper, et Orca les réactive quand le focus revient sur la boîte ;
  - les zones `aria-live` ne sont pas annoncées (le script ne sait que s'y déplacer) :
    « Empreinte retirée », « Miroir ajouté »… se taisent ; une erreur liée à un champ
    (A15) est lue, avec lui, quand il prend le focus. Le 2026-12-30, la même version de
    WebKitGTK (2.52.6) rendait pourtant cette description vide : corrigé (A31). Les versions suivantes d'Orca ne sont
    pas vérifiées ;
  - constaté le 2026-12-30 (journal d'Orca) : le champ « Mot de passe de l'archive » prend le
    focus sans être lu, ni son nom ni « Mot de passe faux », alors que la page expose le nom,
    la description et le focus. Contourné (A31) : l'erreur est dite sur « Extraire », vérifié
    dans le journal d'Orca le même jour ;
  - constaté le même jour : dans la liste des règles (`<select size>`), les flèches changent la
    règle choisie sans que son nom soit lu ; à l'entrée dans la liste, seul son résumé l'est.
    Contourné (A31) : les boutons disent l'élément choisi (« Modifier…, 2. Notices », vérifié).
    Les autres listes du même genre des Options (notifications, identifiants, clés SSH, plugins,
    appareils) n'ont pas été essayées avec Orca.
- **Ligne nommée (A18).** Le nom tiré des cellules change ce que lit NVDA sur une ligne :
  revérifié avec NVDA le 2026-11-18, chaque ligne lue une fois, sélection annoncée.
- **Annonces des changements d'état.** Une tâche qui finit ou échoue n'est pas annoncée
  par la zone `aria-live`. C'est voulu (pas de bavardage pendant les téléchargements) ;
  la notification du système le dit. À revoir si les essais réels le demandent.
- **Contrastes mesurés par ATF.** Ils dépendent de ce que l'outil capture à l'écran ; les
  couleurs de Material 3 sont conformes par construction.
- **Ce que l'ATF ne voit pas.** L'ATF et l'arbre sémantique de Compose ne sont pas ce que
  lit TalkBack : A12 et A13 leur échappaient. Le contrôle de l'arbre réel les couvre
  désormais, mais seulement pour les noms des éléments cliquables ; l'ordre de lecture et
  les annonces restent vérifiés par les essais réels.
- **WebKitGTK et WebView2.** Leur arbre d'accessibilité peut différer de celui de Chromium
  que modèle axe : seuls les essais réels le disent.
- **Focus après un ajout.** Une fois, à l'essai NVDA, le focus a fini sur « Tous les
  téléchargements » au lieu du bouton « Ajouter », après un ajout qui suivait une erreur
  dans la même boîte. Non reproduit ensuite, avec ou sans l'option « afficher la fenêtre à
  l'ajout » ; rien changé. À surveiller.
- **Projets (étape C3, 2026-11-28).** Boîte « Projets » et mode projet de la boîte
  « Liens » contrôlés par axe (balisage et page vivante), erreurs liées au champ (A15),
  annonces dans la boîte au premier plan (A14), boutons de chaque ligne nommés avec le
  projet (« Lancer Docs »), colonne « Dernier lancement » mise à jour à sa place pendant une
  copie (le tableau n'est pas refait sous le lecteur d'écran). Pas encore essayés avec un
  lecteur d'écran réel.
- **Bibliothèque (étape 8.3b, 2026-12-03).** Boîte contrôlée par axe (balisage et page
  vivante, volet « Détails » ouvert). Le nom de chaque entrée est un bouton qui la choisit
  (`aria-pressed`) et garde le focus ; le volet a son titre (le nom de l'entrée) ; les filtres
  sont des listes et un champ nommés, dans un groupe « Filtres ». La confirmation d'une action
  du volet s'écrit sous ses boutons, dans une zone `role="status"` présente dès le chargement
  (lue une fois, visible six secondes) ; un bouton enfoncé change de couleur (remarques de
  l'utilisateur à l'essai du 2026-12-03, couleurs d'une ligne choisie, contraste déjà
  contrôlé). Essai de l'interface validé par l'utilisateur à l'œil ; pas encore essayée avec
  un lecteur d'écran réel.
- **Doublons (étape 8.4b, 2026-12-04).** Boîte « Ajouter » : une adresse déjà téléchargée
  est dite dans le message d'erreur lié au champ (lu avec lui), et listée sous lui ; la case
  « Les télécharger quand même » est décrite par cette liste. Section « Déjà dans la
  bibliothèque » des Propriétés titrée (`h3`) ; « Doublons seulement » est une case nommée des
  filtres ; « Mettre à la corbeille… » ouvre une confirmation (titre, texte qui décrit la
  boîte, « Annuler » en premier), la confirmation de l'action est écrite dans la zone
  `role="status"` du volet, et le focus revient au nom de l'entrée. Contrôlés par axe ; pas
  encore essayés avec un lecteur d'écran réel.
- **Recherche de la liste (étape 8.3c, 2026-12-03).** Champ nommé dans un repère
  `role="search"` (contrôlé par axe), Ctrl+F (`aria-keyshortcuts`) ; dans la bibliothèque
  ouverte, Ctrl+F va à sa recherche, et le guide garde la sienne. Le nombre de lignes trouvées
  et le lien vers la bibliothèque s'écrivent ensemble dans une zone `aria-live` présente dès le
  chargement, 300 ms après la dernière touche (pas une annonce par lettre). Échap vide le
  champ ; Entrée ou flèche bas va à la première ligne trouvée ; la bibliothèque ouverte par le
  lien rend le focus au lien. Pas encore essayée avec un lecteur d'écran réel.
- **Flux et surveillance (étape 8.5c, 2026-12-04).** Boîte « Flux » contrôlée par axe
  (balisage et page vivante, boîte ouverte) : champs nommés et décrits par leur note,
  programme en groupe « Programme » (`fieldset`, `legend`) de trois boutons radio
  exclusifs (« À la main », « À heure fixe », « À intervalle »), jours en groupe nommé,
  unité de l'intervalle nommée (« Unité », masqué à l'œil) ; un intervalle refusé est une
  erreur liée au champ (A15), dans la zone d'alerte de la boîte au premier plan (A14). Même
  programme dans la boîte « Projets » ; « Surveiller cette page… » de la boîte « Liens » est
  un bouton nommé qui ouvre le mode projet préréglé. Essai de l'interface validé par
  l'utilisateur à l'œil le 2026-12-04 ; pas encore essayée avec un lecteur d'écran réel.
- **Extension, déjà téléchargés (étape 8.4c, 2026-12-04).** Section « Déjà téléchargés »
  de la fenêtre de l'icône titrée (`h2`, `aria-labelledby`), liste de noms ;
  chaque bouton porte le nom du fichier dans son nom accessible (« Télécharger quand même
  notice v2.pdf », « Oublier notice v2.pdf »). Contrôlée par axe en français et en
  anglais ; les essais navigateur 23 à 27 (`docs/ESSAI-EXTENSION.md`) viennent avec la
  version 0.2.0.
- **Extension, vidéos repérées (0.2.2, 2026-12-08).** Section « Vidéos repérées dans cet
  onglet » de la fenêtre de l'icône titrée (`h2`, `aria-labelledby`), liste de noms ; chaque
  bouton « Choisir » porte le nom du flux dans son nom accessible (« Choisir la qualité de
  master.m3u8 ») ; le premier reçoit le focus à l'ouverture ; après « Choisir », la lecture
  est annoncée (zone `status`), puis les qualités s'affichent sous la liste, le focus sur la
  première, comme pour une page décrite. Le nombre sur l'icône n'est qu'un repère
  visuel : la fenêtre donne la même liste. Contrôlée par axe en français et en anglais, avant
  et après le choix ; pas encore essayée avec un lecteur d'écran réel.
- **Essais réels de la phase 8.** Bibliothèque, doublons, recherche de la liste, Projets et
  Flux n'ont pas encore été essayés avec un lecteur d'écran réel. Revue de la porte de la
  phase 8 (2026-12-05) : aucun défaut trouvé dans le balisage ni dans les tests ; essai NVDA
  sur la variante d'essai après la version 0.2.0, hors de la porte (décision de
  l'utilisateur du 2026-12-05).
- **Recherche à syntaxe (phase 9, étape 1, 2026-12-14).** Bouton « ? » à côté du champ de
  la liste et de celui de la bibliothèque, nommé « Aide de la recherche » (`aria-label` et
  infobulle) ; il ouvre le guide sur la rubrique de la syntaxe, le focus sur son titre, par-dessus
  la bibliothèque comme F1, et le focus revient au bouton à la fermeture. Le champ de la
  bibliothèque garde son libellé visible (`label for`) ; l'exemple n'est qu'un texte indicatif
  du champ vide, la syntaxe est décrite dans le guide. Le texte d'exemple (`placeholder`)
  garde la couleur du moteur de rendu, comme l'ancien « Rechercher (Ctrl+F) ». Contrôlée par axe et les tests de la page vivante ;
  pas encore essayée avec un lecteur d'écran réel.
- **Statistiques (phase 9, étape 2, 2026-12-14).** Boîte ouverte par-dessus la bibliothèque par
  « Statistiques… » ; le focus va sur son contenu (zone nommée « Contenu des statistiques »,
  qui défile au clavier) et revient au bouton à la fermeture. Le total est dans une zone
  d'état créée d'avance dans la boîte (« Calcul… », puis le total ou « Aucun fichier terminé
  ne correspond. »). Trois tableaux titrés (`h3`, `aria-labelledby`), en-têtes de colonnes
  (`th scope="col"`) ; la barre de chaque volume est décorative (`aria-hidden`), le volume
  est écrit ; une vitesse inconnue s'écrit « — ». Contrôlée par axe et les tests de la page
  vivante ; pas encore essayée avec un lecteur d'écran réel.
- **Abonnements vidéo (phase 9, étape 3, 2026-12-15).** Boîte « Flux » : le choix
  « Prendre » est un groupe de boutons radio titré (`fieldset`, `legend`), décrit par sa note ;
  les champs des vidéos (« Qualité », « Sous-titres (facultatif) », « Titre contient
  (facultatif) ») ont leur libellé visible et leur note liée (`aria-describedby`), et sont
  masqués (`hidden`) en mode fichiers, comme le champ des extensions en mode vidéos ; une
  erreur (vidéos du premier passage, langue illisible) est liée à son champ, qui prend le
  focus. L'offre d'installation des outils reprend celle de « Ajouter une vidéo ». Le titre du
  flux lu est un texte de la boîte. Contrôlée par axe et les tests de la page vivante ; pas
  encore essayée avec un lecteur d'écran réel.
- **Notifications (phase 9, étape 4, 2026-12-15).** Rubrique « Notifications » des Options :
  liste des destinations nommée par l'onglet et décrite par la note et le résumé de la
  destination choisie (zone `aria-live` polie, créée d'avance) ; résultat de « Envoyer un
  essai » annoncé dans la boîte des Options, refus dans l'alerte de la rubrique. Boîte
  « Destination des notifications » : champs à libellé visible, notes de l'adresse et du jeton
  liées (`aria-describedby`) et refaites selon le service ; événements en cases dans un groupe
  titré (« Prévenir pour ») ; une erreur du moteur est liée au champ qu'elle vise (nom,
  adresse, jeton), qui prend le focus. Contrôlée par axe et les tests de la page vivante ; pas
  encore essayée avec un lecteur d'écran réel.
- **Contenu d'une archive (phase 9, étape 5b, 2026-12-15).** Boîte « Contenu de l'archive »,
  ouverte par-dessus ce qui l'a appelée (« Ajouter », menu contextuel, Propriétés, fichiers
  d'un torrent, Bibliothèque) ; décrite par le nom du fichier (`aria-describedby`). Le focus va
  au champ « Filtrer par nom » ; la lecture puis le résumé (format, entrées, tailles, nombre
  d'alertes) sont annoncés par une zone d'état créée d'avance dans la boîte ; un refus (« Le
  contenu sera visible après le téléchargement », archive abîmée) y est écrit, et le focus va
  à « Fermer ». Alertes en liste nommée ; tableau nommé dans une zone qui défile au clavier,
  en-têtes de colonnes en boutons « Trier par … » avec `aria-sort` ; marques « programme »,
  « chemin dangereux », « lien », « chiffré » écrites dans la cellule du nom ; nombre
  d'entrées montrées dans une zone polie ; « Afficher plus » rend le focus au tableau quand
  il disparaît. Entrée ne ferme pas la boîte depuis le filtre. À la fermeture, le focus
  revient à ce qui l'a ouverte (la ligne, pour le menu contextuel). Contrôlée par axe et les
  tests de la page vivante. Essai réel avec NVDA le 2026-12-16 sur la variante d'essai,
  conforme : boîte et nom du fichier à l'ouverture, puis le résumé ; « Trier par Taille » ;
  nombre d'entrées après la saisie du filtre ; retour sur la ligne par Échap. Le sens du tri,
  cru annoncé ce jour-là, ne l'était pas (essai de l'extension, même jour) : NVDA ne relit pas
  l'`aria-sort` de l'en-tête quand le focus reste sur son bouton. La ligne du compte, zone
  polie, le dit depuis (« 315 entrée(s), triées par Taille, ordre décroissant. ») ; vérifié
  avec NVDA, lu après une courte attente (une zone polie attend la fin de la parole en cours).
- **Extension, contenu d'une archive (phase 9, étape 5c, 2026-12-16).** Page `archive.html`
  dans un nouvel onglet, titré du nom du fichier puis « Contenu de l'archive », langue de
  l'interface sur `html` ; mêmes éléments que la boîte de la page (zone d'état du résumé,
  alertes en liste nommée, tableau nommé dans une zone qui défile au clavier, en-têtes en
  boutons « Trier par … » avec `aria-sort`, marques écrites, nombre d'entrées dans une zone
  polie, « Afficher plus » qui rend le focus au tableau). Pas de focus déplacé à l'ouverture
  (un onglet neuf se lit depuis son titre). Résultat de « Télécharger avec AuroDownloader »
  dans une seconde zone d'état. Navigation privée sous Chrome et Edge : boîte d'alerte du
  navigateur, lue par les lecteurs d'écran. Couleur des alertes `--warn` à 4,5:1 au moins
  dans les deux thèmes. Contrôlée par axe en français et en anglais (liste, tri et filtre,
  lisible après le téléchargement, relais absent) ; essai réel avec NVDA le 2026-12-16 sous
  Edge (essai 42 de `docs/ESSAI-EXTENSION.md`), conforme après la même correction que la boîte
  de l'application : titre de l'onglet puis résumé, « Trier par Taille », sens du tri dit par
  la ligne du compte, nombre d'entrées après la saisie du filtre ; boîte d'alerte de la
  navigation privée lue.
- **Android, contenu d'une archive (phase 9, étape 5c, 2026-12-16).** Boutons « Voir le
  contenu » nommés par leur texte ; sous les fichiers d'un torrent, chacun porte le nom du
  fichier (« Voir le contenu de sources.zip »). Écran « Contenu de l'archive » : flèche de
  retour nommée (et geste du système), nom du fichier, zone annoncée (`liveRegion` polie)
  présente d'avance pour la lecture puis le résumé ou le refus, titre « Alertes » marqué
  comme titre, chaque entrée lue d'un seul tenant (chemin, marques, taille et date) dans une
  liste paresseuse. Retour depuis la boîte d'ajout : la boîte revient avec son adresse.
  Contrôlé par l'Accessibility Test Framework (`AccessibilityTest.contenuDUneArchive`, avant
  et après le téléchargement, noms vérifiés dans l'arbre réel d'Android) ; essai réel avec
  TalkBack sur la tablette le 2026-12-16 (version de débogage), conforme : « Voir le contenu,
  bouton », titre puis résumé lus d'eux-mêmes à la fin de la lecture, « Alertes », chaque
  entrée d'un seul tenant, flèche de retour nommée. Au retour, TalkBack se place en haut des
  détails (flèche de retour), pas sur « Voir le contenu » : comme à chaque changement d'écran
  de l'application (convention d'Android), constat accepté par l'utilisateur le même jour.
- **Android, bibliothèque (phase 10, étape 1, lot 2, 2026-12-18).** Onglets du bas
  « Téléchargements » et « Bibliothèque » nommés par leur texte, l'icône sans nom à elle.
  Champ « Rechercher » avec son libellé ; bouton « ? » nommé « Syntaxe de la recherche », qui
  ouvre une boîte d'aide ; puces Type et Période de Material 3 (cases à cocher pour TalkBack),
  chaque rangée précédée de son nom ; refus du moteur dans une zone annoncée présente
  d'avance. Chaque entrée lue d'un seul tenant (nom, taille, date, site, marques, tags), avec
  l'action « Fiche ». Fiche : flèche de retour nommée, chaque ligne (libellé et valeur) lue
  d'un tenant, actions en boutons à texte ; boîte « Tags et note » avec ses deux champs
  nommés et le refus du moteur annoncé dans la boîte ouverte ; confirmations du retrait et de
  l'effacement en boîtes à deux boutons ; résultat de chaque action dans la zone de messages
  de l'écran. Statistiques : total dans une zone annoncée, titres « Par mois », « Par type »,
  « Par site » marqués comme titres, chaque ligne d'un seul texte (pas de graphique).
  Contrôlé par l'Accessibility Test Framework (`AccessibilityTest.bibliothequeFicheEtStatistiques`,
  noms vérifiés dans l'arbre réel d'Android).
  « Déjà téléchargé » (lot 3) : boîte à deux boutons à texte, posée par-dessus l'écran en cours,
  qui dit le nom, la date et l'emplacement du fichier trouvé (`AccessibilityTest.dejaTelecharge`).
  Essai réel avec TalkBack sur la tablette le 2026-12-18 (version de débogage), conforme :
  onglet « Bibliothèque », ordre de lecture de l'en-tête (titre, « Statistiques », réglages,
  champ, aide, puces cochées ou non), entrée lue d'un seul tenant avec « Introuvable », fiche
  (titre en en-tête, lignes avec leur libellé, pas d'« Ouvrir » ni d'« Effacer » pour un fichier
  introuvable), « Déjà téléchargé » arrivé par un lien partagé (titre lu, focus gardé dans la
  boîte, « Annuler »), statistiques (titres de section navigables, types sans vitesse), boîte
  « Tags et note » (champs nommés, tag enregistré relu dans la fiche).
- **Android, avis du coffre (phase 10, étape 2, lot 1, 2026-12-19).** « Mots de passe à saisir de
  nouveau » : boîte au titre et au texte lus, bouton « OK » nommé, montrée une fois
  (`AccessibilityTest.avisDuCoffreMisDeCote`, Accessibility Test Framework).
- **Android, comptes et réglages (phase 10, étape 2, lot 3, 2026-12-19).** Rubrique « Comptes et
  réglages » des Réglages : titre de section, quatre lignes nommées par leur titre et leur note,
  rôle de bouton. Dans chaque écran, titre dans la barre du haut et retour nommé ; lignes des identifiants
  nommées par le site, le nom et l'état du mot de passe (« mot de passe à saisir » aussi en
  couleur d'erreur, jamais par la couleur seule) ; « Retirer » d'une clé SSH nommé par l'hôte
  (« Retirer la clé de … »), « Essayer » d'une notification par son nom. Boîtes : champs nommés,
  mot de passe et jeton masqués, cases et boutons radio sur toute leur ligne (`toggleable`,
  `selectable`), erreur dans une zone annoncée créée d'avance dans la boîte ouverte, jamais en
  la refermant ; retrait après confirmation. Aperçu de l'import : groupes cochables, lignes
  lues en une phrase (« Projet « Docs » : ajout »). Test
  `AccessibilityTest.comptesNotificationsEtReglages` ; TalkBack à l'essai réel (lot 5).
- **Android, projets (phase 10, étape 2, lot 4, 2026-12-19).** Troisième onglet du bas,
  « Projets », nommé par son texte. Lignes lues d'un tenant (nom, sorte et programme, état),
  rôle de bouton ; actions dans une boîte, boutons nommés par leur texte, erreur dans une zone
  annoncée de la boîte ; suppression après confirmation. Éditeur : titres de section, champs
  nommés, boutons radio et cases sur toute leur ligne, puces de types, de profondeur et de
  jours lues par leur texte (le nom du jour en entier). Constat corrigé avant le commit : un
  nom posé sur une puce (« Profondeur 1 ») arrivait dans l'arbre d'Android sur un élément qui
  ne réagit pas ; les puces portent maintenant leur texte seul. Test
  `AccessibilityTest.ongletProjetsEtEditeur` ; `checkWholeScreen` ne suit plus que le
  défilement vertical de l'écran (les rangées de puces défilent de côté).
- **Android, essais réels de l'étape 2 (lot 5, 2026-12-19).** TalkBack sur la tablette :
  onglet « Projets », boîte d'un projet, éditeur, « Comptes et réglages », « À propos », boîte
  d'une destination : conformes. Constats corrigés : (1) dans les boîtes des identifiants et
  des notifications, le clavier couvrait « Annuler » et « Enregistrer » (la boîte glissait vers
  le haut au lieu de se réduire) : boîtes hors des marges du système
  (`decorFitsSystemWindows = false`) et `safeDrawingPadding`, elles se réduisent au-dessus du
  clavier et leur contenu défile ; (2) la boîte ouverte se perdait en tournant l'appareil :
  gardée par `rememberSaveable` ; (3) « Essayer » d'une destination, « Retirer » d'une clé SSH,
  « Saisir… » d'un secret et « Voir le contenu » d'un fichier de torrent portaient leur nom sur
  le bouton, qui n'arrivait pas à l'élément cliquable de l'arbre d'Android (trouvé par
  `comptesNotificationsEtReglages` dès qu'une destination existe) : nom posé sur le texte du
  bouton, fusionné dans l'élément cliquable ; (4) puces de l'éditeur alignées sur le reste de
  l'écran, sans libellé redondant après leur titre (« Jours » devient un titre).
- **Extraction d'une archive (phase 10, étape 3, lot 4, 2026-12-22).** Boîte « Extraire
  l'archive », ouverte par-dessus ce qui l'a appelée (menu contextuel, Propriétés, fichiers d'un
  torrent, boîte « Contenu de l'archive », qu'elle remplace, Bibliothèque) ; décrite par le nom
  du fichier. Pendant la lecture de la liste, le focus est sur « Fermer » ; puis il va au champ
  « Mot de passe de l'archive » s'il est montré, sinon à « Extraire ». Résumé, avancement par
  étapes (en attente, en cours, dernière étape), fin, échec, annulation et corbeille annoncés
  par la zone d'état créée d'avance ; les octets s'écrivent à côté de la barre de progression
  (nommée par eux) sans être annoncés. Un refus du moteur est lié au champ qu'il vise avant
  son focus (mot de passe faux ou manquant, case « Extraire quand même » d'une bombe) ; les
  autres dans l'alerte de la boîte. Entrée dans un champ extrait au lieu de fermer la boîte.
  Focus : « Annuler l'extraction » pendant l'extraction, puis « Ouvrir le dossier » (ou
  « Fermer ») à la fin ; à la fermeture, il revient à ce qui l'a ouverte. Bilan en liste nommée
  (« Bilan »). Boutons « Extraire… » des fichiers d'un torrent nommés par le fichier
  (« Extraire Lot/sources.tar.xz »). Contrôlée par axe et les tests de la page vivante ; essai
  avec un lecteur d'écran réel au lot 6.
  Lot 4b : cases « Extraire l'archive » et « puis la mettre à la corbeille » de la boîte d'une
  règle, groupées sous la légende « Archive téléchargée » et décrites par la même note ; la
  seconde est désactivée (et dite indisponible) tant que la première n'est pas cochée ; une
  erreur du moteur sur l'une d'elles est liée à sa case. Section « Dernière extraction » des
  Propriétés (titre de niveau 3) et de la fiche de la Bibliothèque (niveau 4) : une liste nommée
  par son titre (date et état, raison d'un échec ou d'un refus, chemin, nombres, bilan,
  corbeille), tenue à jour par les annonces sans être dite (pas de zone `aria-live` : la boîte
  d'extraction annonce déjà), et « Afficher le résultat dans le dossier ».
  Essai de l'interface du 2026-12-22 et 23 : le refus d'avant s'efface à chaque essai (il
  restait sous le résultat) ; « Afficher le contenu » et « Extraire… » d'un fichier introuvable
  sont grisés, et la raison est écrite au-dessus (« Fichier introuvable sur le disque. ») plutôt
  qu'un bouton désactivé sans explication.
- **Android, extraction d'une archive (phase 10, étape 3, pièce 5b, 2026-12-23).** Boutons
  « Extraire… » nommés par leur texte (détails, écran du contenu, fiche de la bibliothèque) ;
  sous les fichiers d'un torrent, chacun porte le nom du fichier (« Extraire sources.zip »).
  Écran « Extraire l'archive » : flèche de retour nommée (et geste du système), nom du fichier,
  zone annoncée (`liveRegion` polie) présente d'avance pour la lecture, le résumé, l'étape (en
  attente, en cours, dernière étape ou copie dans le dossier de l'archive), la fin, l'échec,
  l'annulation et un refus sans champ ; titres « Alertes » et « Résultat » marqués comme
  titres ; cases « Extraire quand même » et « Supprimer l'archive ensuite » cliquables sur toute
  leur ligne (48 dp), la seconde suivie de sa note (suppression définitive). Champ « Mot de
  passe de l'archive » sans écho, sa note dessous ; un refus du moteur (mot de passe faux ou
  manquant, bombe à confirmer) est posé comme erreur du champ visé (`error` de la sémantique,
  texte sous le champ) avant que le focus y aille. Le mot de passe n'est gardé qu'en mémoire,
  jamais dans l'état sauvegardé de l'écran. Les octets s'écrivent sous la barre sans être
  annoncés ; la suppression de l'archive, qui arrive après la fin, a sa propre zone annoncée.
  Section « Dernière extraction » (titre) des détails et de la fiche, lue d'un seul tenant.
  Contrôlé par l'Accessibility Test Framework (`AccessibilityTest.extraireUneArchive`, avant
  et après l'extraction, noms vérifiés dans l'arbre réel d'Android). Essai avec TalkBack sur la
  tablette (Android 15, pièce 5c, 2026-12-23) : conforme (écran lu dans l'ordre, mot de passe
  faux annoncé et focus sur le champ, fin annoncée sans déplacer le focus, « Dernière
  extraction » des détails).
- **Séance 1 de la phase 11, étape 5 (2026-12-29).** Recherche de la liste, bibliothèque, tags
  et note, doublons, question de la corbeille, statistiques : conformes avec NVDA après
  correction d'A21 à A23. Leçon : une annonce écrite en même temps qu'un tableau se refait, ou
  juste après, peut se perdre ; la dire à part, environ une seconde plus tard. Effacer la
  recherche de la liste ne dit rien (voulu). Test : « bibliothèque au lecteur d'écran ».
- **Séance 2 de la phase 11, étape 5 (2026-12-29).** Boîtes « Vidéo » (adresse refusée, vidéo,
  liste de lecture, vidéo protégée, page non reconnue), « Liens » (analyse, focus, filtre,
  cases), « Projets » (nombre, pause, reprise, lancement, suppression) et « Flux » (erreur liée
  au champ, flux enregistré) : conformes avec NVDA après correction d'A24 à A26. Vidéos
  simulées par un faux yt-dlp : l'installation réelle des outils n'a pas été essayée avec NVDA,
  seulement par le test « vidéo, liens, projets et flux au lecteur d'écran ».
- **Séance 3 de la phase 11, étape 5, partie A (2026-12-29).** Extraction (alertes, corbeille
  d'essai, mot de passe faux puis juste, annulation, bombe), règles (résumé, désactiver, activer,
  descendre, erreur liée au champ) et rangement selon l'âge (« Garder ce fichier », bilan) :
  conformes avec NVDA après correction d'A27.
- **Séance 3 de la phase 11, étape 5, partie B (2026-12-29).** Lien expiré (essai 70 de
  `docs/ESSAI-EXTENSION.md`), avec l'extension dans Edge : bouton « Ouvrir la page d'origine » et
  son explication, attente et lien reçu dits au retour dans la fenêtre, question « Nouveau
  téléchargement ? » lue avec ses deux noms, attente arrêtée : conformes avec NVDA après
  correction d'A28.
- **Séance 4 de la phase 11, étape 5 (2026-12-29).** Notifications (résumé de la destination, essai
  réussi et refusé, erreur liée au champ, suppression), export et import des réglages, secrets à
  saisir, « Supprimer », « Retélécharger », retrait d'une entrée et effacement de la bibliothèque :
  conformes avec NVDA après correction d'A29 et A30. Vérifiés par le code et les tests seulement,
  pas avec NVDA : avertissement d'une clé SSH changée ; ni essai ni test propre : textes liés de la
  boîte « Nouvelle version ».
- **Messages hors d'une boîte.** La bannière de l'action de fin reste dans la fenêtre :
  derrière une boîte, son texte est dit dans la boîte, mais « Annuler » ne se joint
  qu'après Échap.

## 6. Essais réels

Faits par l'utilisateur, sur des variantes d'essai : un moteur et une base d'essai, jamais
ses données. Résultats à reporter ici.

| Essai | Système | Lecteur | État |
|---|---|---|---|
| Bureau, variante d'essai | Windows 11 | NVDA | conforme le 2026-11-18, après correction d'A14 à A17 : fenêtre, tableau, menu, Propriétés, boîte « Ajouter » (erreur et succès), Options, zoom, annonces des Propriétés (empreinte, limite). Un premier essai sur l'application installée avait été fait le 2026-11-08 : fonctionnel |
| Bureau, phase 11, étape 5, séance 1 | Windows 11 | NVDA | conforme le 2026-12-29 après correction d'A21 à A23 : recherche de la liste et lien vers la bibliothèque, bibliothèque (recherche, noms, détails, tags et note, doublons, question de la corbeille), statistiques |
| Bureau, phase 11, étape 5, séance 2 | Windows 11 | NVDA | conforme le 2026-12-29 après correction d'A24 à A26 : boîtes « Vidéo », « Liens », « Projets » et « Flux » (12 points) ; installation des outils vidéo non essayée |
| Bureau, phase 11, étape 5, séance 3, partie A | Windows 11 | NVDA | conforme le 2026-12-29 après correction d'A27 : extraction, règles, rangement selon l'âge (10 points) |
| Bureau, phase 11, étape 5, séance 3, partie B | Windows 11, Edge avec l'extension | NVDA | conforme le 2026-12-29 après correction d'A28 : lien expiré, essai 70 (6 points) |
| Bureau, phase 11, étape 5, séance 4 | Windows 11 | NVDA | conforme le 2026-12-29 après correction d'A29 et A30 : notifications, export et import des réglages, petites boîtes de confirmation (14 points) |
| Bureau, variante d'essai sous WSLg | Ubuntu 24.04 | Orca 46.1 | conforme le 2026-11-18 après correction d'A18, avec les limites d'Orca 46 (section 5) : noms et rôles, tableau (lignes lues), menu par la touche Menu, Propriétés, boîte « Ajouter » (champ non valide), Options, zoom. Annonces `aria-live` non lues par Orca 46 |
| Bureau, phase 11, étape 5, séance courte | Ubuntu 24.04 (WSLg) | Orca 46.1 | faite le 2026-12-30, 9 points déclarés conformes par l'utilisateur : bibliothèque, extraction, règles. Le journal d'Orca montre deux manques (section 5) : champ du mot de passe d'une archive et son erreur, nom de la règle choisie aux flèches ; contournés et revérifiés dans le journal le même jour, son coupé, sans l'utilisateur (A31) |
| Bureau, vérification d'A31 | Windows 11 | NVDA | conforme le 2026-12-30 : mot de passe faux lu avec le champ et avec « Extraire », règle choisie lue avec « Modifier… », adresse de proxy refusée lue avec son champ (10 points) |
| Préparation de l'essai Orca sous WSLg | — | — | Écueils de l'environnement, pas de l'application : NVDA (Windows) garde Insert, à quitter pendant l'essai ; Verr. Maj n'arrive que comme état, inutilisable comme touche Orca ; Maj+F10 retenu par la fenêtre WSLg (la touche Menu ouvre le menu) ; speech-dispatcher lancé par systemd sans `PULSE_SERVER` (bloquait Orca) ; `xkbcomp` manquant (`x11-xkb-utils`) ; crochet d'apport qui figeait Orca ; Orca en français par `language-pack-fr` et `language-pack-gnome-fr` |
| Application Android | Android 15 (tablette) | TalkBack | conforme le 2026-11-18, après correction d'A12 et A13 : liste, ajout, détails, clé SSH acceptée, réglages, boîte d'ajout. Bibliothèque, fiche, statistiques, « Tags et note » et « Déjà téléchargé » conformes le 2026-12-18 (section 5) |
| Extension | Windows 11, Edge | NVDA | conforme le 2026-11-18 : fenêtre de l'icône (page sans vidéo, page Framatube avec vidéo), options (« Vérifier », réglage enregistré), zoom à 200 %. L'avertissement d'Edge sur `background.scripts` (gardé pour Firefox) est sans effet |
| Liens de la page envoyés par l'extension | Windows 11, Edge et Firefox, application de bureau d'essai | NVDA | conforme le 2026-12-24 après correction d'A20 : bouton « Liens de cette page » lu, puis la boîte « Analyser des liens » ouverte, son champ d'adresse lu avec « 9 lien(s) envoyé(s) par le navigateur : … » |
