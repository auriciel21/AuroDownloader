# Revue de sécurité : interface distante et plugins

Porte de la phase 6 (étape 5), revue du 2026-11-12. Elle porte sur l'interface web distante
(F-39, SPEC 7.19), les plugins d'hébergeurs (F-41, SPEC 7.20) et le canal local du
protocole (SPEC 6.2), par lequel passent les clients. Méthode, décidée par l'utilisateur :
- un modèle de menace ;
- la lecture du code point par point ;
- chaque point vérifié par un test ou un essai hostile ;
- les failles avérées corrigées au fil, chacune avec un test qui la couvre.

## 1. Modèle de menace

Ce qu'il faut protéger :
- les fichiers de l'utilisateur ;
- les secrets gardés au coffre du système : cookies des tâches, identifiants des sites ;
- le réseau interne de la machine (box, NAS, services de la boucle locale) ;
- la disponibilité du moteur ;
- la machine elle-même : aucune exécution de code venu de l'extérieur.

| Attaquant | Ce qu'il a | Ce qu'il ne doit pas obtenir |
|---|---|---|
| A. Réseau local, sans jeton | Accès au port de l'écoute | Aucun appel au moteur ; ni deviner un jeton, ni épuiser le moteur |
| B. Page web hostile dans le navigateur de l'utilisateur | Requêtes du navigateur vers l'écoute ou la boucle locale | Aucun appel (CSRF, DNS rebinding), aucune lecture de réponse |
| C. Détenteur d'un jeton (appareil perdu) | Sa portée : `read`, `add` ou `control` | `admin`, un fichier hors du dossier des téléchargements, le réseau interne, un secret |
| D. Auteur d'un plugin hostile, installé par l'utilisateur | Le code du plugin, ses domaines déclarés | Fichiers, système, autres domaines, réseau interne, secrets, arrêt du moteur |
| E. Site d'hébergement hostile (plugin honnête) | Les réponses aux requêtes du plugin | Plus que D |
| F. Autre compte de la même machine | Un accès local sans privilège | Les messages des clients de l'utilisateur, son moteur |

Hors périmètre : un administrateur de la machine, ou un programme qui tourne déjà sous le
compte de l'utilisateur. Ils ont de toute façon tous ses droits.

## 2. Revue point par point

### Interface distante

| Point | Ce qui est fait | Vérifié par |
|---|---|---|
| Jetons | 32 octets de l'aléa du système ; seule leur empreinte SHA-256 est en base ; rendus une seule fois ; jamais la portée `admin` | `remote::tests`, `store::remote::tests` |
| Sessions | Cookie aléatoire (empreinte en base), `HttpOnly`, `SameSite=Strict`, `Secure` en TLS, 30 jours (12 heures sans TLS, D13) ; supprimé avec son jeton | `server_tests` |
| Révocation | Ferme aussitôt les connexions en cours du jeton (WebSocket compris), même après des événements perdus | `rpc::tests` (jeton révoqué) |
| Authentification | `Bearer` partout ; cookie seulement pour le WebSocket, `/session` et `/logout`, avec un `Origin` de même origine ; jamais pour `POST /rpc` (CSRF) | `server_tests` |
| `Host` | Adresse IP écrite telle quelle, ou nom connu, avec le bon port (DNS rebinding) | `server_tests`, fuzzing |
| `Origin` | Même origine, une seule valeur ; aucun en-tête CORS | `server_tests`, fuzzing |
| Ouverture du WebSocket | `Upgrade`, `Connection`, version 13 et clé de 16 octets en base64 exigés, sinon `400` (RFC 6455 §4.2.1 ; clé vérifiée depuis le 2026-12-26, tungstenite 0.30) ; messages et trames de 24 Mio au plus | `server_tests` (`a_malformed_websocket_key_is_refused`) |
| Essais refusés | Plus de 10 échecs en une minute : l'adresse est refusée une minute | `server_tests`, fuzzing (adresses 127.0.0.x) |
| Épuisement | 64 connexions ; négociation TLS et en-têtes en 10 s ; corps de `/login` 4 Kio, de `/rpc` 24 Mio en 120 s ; tampon de 64 Kio | `remote::fuzz` (clients muets et lents) |
| TLS | Hors de la boucle locale, toujours ; certificat fabriqué, ou fourni ; empreinte montrée pour la vérifier | `remote::tls::tests` |
| Clé privée | Créée lisible par l'utilisateur seul : `0600`, ou un descripteur Windows à une seule entrée | `remote::tls::tests` (deux systèmes) |
| Portées | Table `rpc::scope::required` ; `admin` (réglages, jetons, plugins, identifiants, arrêt) inaccessible par jeton | `scope::tests` ; **garde nouvelle**, voir C5 |
| Dossier | Une tâche d'un jeton reste sous le dossier des téléchargements, chemin résolu (`canonicalize` : liens et jonctions) | `rpc::tests` (sous-dossier, `..`, lien vers ailleurs) |
| Réseau interne (SSRF) | Résolveur filtrant, à chaque connexion et à chaque redirection ; adresses écrites telles quelles refusées ; sans mandataire ; pour toute la vie de la tâche | `net::reach::tests`, `net::tests`, `rpc::tests` ; **6to4 et NAT64 local ajoutés**, voir C6 |
| Secrets | Jamais rendus par le protocole ; les cookies d'une tâche ne suivent pas un changement d'hôte ; réglages `remote.*` cachés à un jeton | `rpc::tests` |
| Page | Liste blanche de fichiers intégrés ; politique de sécurité stricte ; `X-Frame-Options`, `nosniff`, `no-referrer`, `no-store` ; aucune donnée insérée par `innerHTML` (seulement deux icônes fixes, et la copie du guide, fragment figé dans le binaire, produit avec échappement et vérifié sans script ni attribut `on*` par `scripts/tests/guide.test.mjs` ; mise à jour de l'audit du 2026-11-19, D15) | `remote::page::tests`, lecture de `ui/src` |
| Canal local | Canal nommé réservé au SID de l'utilisateur, ou socket `0600` dans un dossier `0700` ; **le client vérifie désormais le propriétaire**, voir C3 | `winsec::tests`, `rpc::local::tests` |

### Plugins

| Point | Ce qui est fait | Vérifié par |
|---|---|---|
| Installation | Depuis un fichier choisi ; manifeste, domaines et empreinte montrés ; installé seulement sur l'empreinte acceptée ; revérifié à chaque chargement ; portée `admin` | `plugins::tests`, `rpc::tests`, CLI, essai de l'interface |
| Imports | `auro.fetch` et `auro.log` seulement : ni fichiers, ni système, ni WASI, ni horloge | `plugins::tests` |
| Limites | Calcul 5·10⁹, mémoire 64 Mio, 10 000 appels imbriqués, 60 s, deux résolutions à la fois, instance neuve à chaque fois ; **tables limitées**, voir C1 | `limits_stop_a_hostile_plugin`, `a_huge_table_is_refused` |
| Exécution | Le code ne tourne que par `auro_resolve` : **fonction de démarrage refusée**, voir C2 | `a_start_function_is_refused` |
| Requêtes | Domaines déclarés seulement, redirections comprises ; réseau public ; sans mandataire ; `GET` et `POST` de formulaire ; liste fermée d'en-têtes (valeurs sans retour à la ligne) ; 32 requêtes ; réponses de 8 Mio | `requests_stay_within_declared_domains…`, `fetch::tests` |
| Cookies du site | Gardés par le moteur, jamais montrés au plugin ; un cookie ne va qu'aux hôtes qu'il couvre ; 64 au plus ; donnés au téléchargement par le coffre | fuzzing `cookies_never_leak_to_other_hosts`, `rpc::tests` |
| Liens rendus | `http(s)` seulement, 1 000 au plus ; noms nettoyés ; tâches au réseau public seulement | `links_are_checked_and_names_cleaned`, fuzzing de la sortie |
| Lien expiré | Redemandé une fois, de nouveau 10 minutes plus tard au plus tôt ; jamais à un plugin désactivé ou retiré ; **cookies du lien neuf retirés s'il est refusé**, voir C4 | `rpc::tests` |
| Textes du plugin | Manifeste et messages sans caractère de contrôle (ni séquence d'échappement de terminal), longueur bornée, toujours affichés comme du texte | `manifest::tests`, lecture de `ui/src` |
| Résolutions gardées | Identifiant aléatoire (UUID v4), 32 au plus, 10 minutes ; jamais leurs cookies dans une réponse | `resolutions_are_kept_for_a_while` |
| Fonctions de test | Le réseau interne et les noms imposés (`plugins_allow_private`, `plugins_resolve_to`) n'existent qu'avec la fonctionnalité `testing`, prise seulement par les dépendances de développement | `Cargo.toml` des crates |

## 3. Constats et corrections

Chaque correction est couverte par un test. Celui de C4 a été lancé sans le correctif, et
il échoue.

**C1. Tables WebAssembly sans limite de taille.** Gravité : élevée pour la disponibilité.
- Scénario (D) : les limites du magasin de wasmi bornaient le *nombre* de tables, pas leur
  taille. Un plugin qui déclare `(table 4294967295 funcref)`, ou qui agrandit une table sans
  fin, fait allouer au moteur des dizaines de Gio. L'allocation échoue et le processus
  s'arrête. Il suffisait d'un `plugin.inspect`, avant même l'accord de l'utilisateur.
- Correction : 100 000 entrées par table au plus (`MAX_TABLE_ELEMENTS`). Un plugin Rust en a
  quelques centaines.
- Test : `a_huge_table_is_refused` (table déclarée, agrandie, et une table ordinaire qui
  reste permise).

**C2. Fonction de démarrage exécutée à l'inspection.** Gravité : moyenne.
- Scénario (D) : `plugin.inspect` instancie le module pour le vérifier. Une section `start`
  faisait donc tourner du code avant que l'utilisateur ait accepté le plugin (dans le bac à
  sable et ses limites, mais contre la règle « rien ne s'exécute avant l'accord »).
- Correction : tout module qui a une fonction de démarrage est refusé, à la vérification
  comme à l'exécution (`manifest::refuse_start`) ; le code ne tourne que par
  `auro_resolve`.
- Test : `a_start_function_is_refused`.

**C3. Canal local usurpable par un autre compte de la machine.** Gravité : moyenne, sur une
machine à plusieurs comptes.
- Scénario (F) : sous Windows, le client ouvrait `\\.\pipe\aurodownloader-<nom>` sans
  vérifier qui l'avait créé. Un autre compte qui le crée le premier, avant le démarrage du
  moteur, reçoit les messages des clients, dont les cookies transmis par le relais de
  l'extension. Sous Linux sans `XDG_RUNTIME_DIR`, le socket est sous `/tmp`, avec le même
  risque.
- Correction :
  - sous Windows, le client vérifie que le propriétaire du canal est l'utilisateur
    (`winsec::owned_by_current_user`). Le moteur fait de l'utilisateur le propriétaire de
    son canal, même s'il tourne élevé ;
  - sous Linux, le client refuse un dossier du socket qui n'appartient pas à l'utilisateur
    ou qui est ouvert à d'autres.
- Tests : `the_owner_of_an_object_is_read_from_its_handle` (un fichier à soi, un fichier du
  système), `a_client_refuses_an_endpoint_folder_open_to_others` ; tous les tests de la CLI
  passent par le contrôle.

**C4. Cookies d'un lien neuf laissés sur l'ancienne adresse.** Gravité : faible.
- Scénario (D, E) : quand un lien expire, le moteur range les en-têtes du lien neuf
  (cookies compris), puis vérifie son adresse. Si cette vérification échouait, la tâche
  gardait son ancienne adresse avec les cookies d'un autre hôte, et une reprise à la main
  les y envoyait.
- Correction : sur un refus, seuls les en-têtes en clair restent.
- Test : `a_refused_fresh_link_leaves_no_cookie_on_the_old_address`. Sans le correctif, le
  cookie de `autre.exemple` partait vers l'ancien hôte.

**C5. Table des portées ouverte par défaut.** Gravité : renforcement, aucune faille actuelle.
- Constat : une méthode servie mais oubliée dans `rpc::scope::required` aurait été permise
  à toute portée, un jeton `read` compris. Toutes y étaient.
- Correction : le test `every_served_method_has_a_scope` lit les méthodes servies par
  `rpc/methods.rs` et exige la portée de chacune.

**C6. Filtre du réseau public.** Gravité : faible.
- Constat : les adresses 6to4 (`2002::/16`), NAT64 d'usage local (`64:ff9b:1::/48`) et IPv4
  traduite (`::ffff:0:a.b.c.d`) n'étaient pas jugées sur leur adresse IPv4.
- Correction : elles le sont désormais.
- Test : `internal_addresses_are_not_public`.

## 4. Risques résiduels acceptés

- **yt-dlp** fait ses propres requêtes. Seule l'adresse de la page est vérifiée pour un
  jeton. Les traqueurs et les pairs des torrents ne sont pas filtrés (SPEC 7.19, limites
  connues).
- **Résolutions d'un plugin** : leur identifiant vaut pour toute connexion de portée
  `add`. Il est aléatoire (122 bits) et n'est rendu qu'au client qui l'a demandé. Une tâche
  ajoutée ainsi garde les limites de la connexion qui l'ajoute.
- **Domaines d'un plugin** : un suffixe public partagé (`co.uk`, `github.io`) est accepté
  comme domaine. Il est montré à l'installation, que l'utilisateur accepte ou non.
- **Détenteur d'un jeton** : il peut occuper les deux places de résolution des plugins
  (60 s chacune), ou lancer des téléchargements. Un jeton se retire à tout moment.
- **Messages d'un plugin** : texte libre, affiché sous la mention « Messages du plugin ».
- **Certificat fabriqué** : le navigateur de l'appareil le signale ; l'utilisateur compare
  l'empreinte.
- **Essais refusés** : la limite est par adresse. Une plage IPv6 permet d'en changer, mais
  un jeton de 256 bits ne se devine pas.
- **Session expirée** : un WebSocket ouvert par cookie dure jusqu'à sa fermeture. Le retrait
  du jeton, ou la fermeture de l'écoute, le ferme aussitôt.

## Complément du 2026-11-12 : proxy (F-07, phase 7)

- **Connexions limitées au réseau public.** Un proxy HTTP ou HTTPS résout lui-même les
  noms (`CONNECT hôte`). Un proxy d'entreprise à DNS séparé pourrait donc joindre une
  adresse interne qu'un nom public cache, hors du contrôle du moteur.
  - Ces connexions (jetons distants, plugins, leurs tâches) ne suivent qu'un proxy SOCKS5,
    interrogé en `socks5://`. Le moteur y résout le nom par son résolveur filtrant, refuse
    une adresse interne, puis donne l'adresse IP au proxy.
  - Avec un proxy HTTP, ou celui du système, elles sortent en direct (décision de
    l'utilisateur).
  - Tests : `public_connections_never_go_through_an_http_proxy`, et
    `socks5_proxies_resolve_where_asked_and_public_connections_stay_checked` (une adresse
    interne est refusée avant que le proxy soit joint).
- **Mot de passe du proxy.**
  - Il est rangé au coffre du système ; la base n'en garde que la référence, comptée dans
    le ramassage des secrets du démarrage.
  - Il n'est jamais rendu par le protocole ni écrit dans un journal.
  - yt-dlp le reçoit par son environnement, jamais en argument : les arguments d'un
    processus se lisent par les autres comptes de la machine.
  - Test : `downloads_follow_the_proxy_and_its_password_stays_in_the_vault` (il n'apparaît
    ni dans la base ni dans son journal WAL).

## Complément du 2026-11-16 : règles de rangement et commande de fin (F-32, F-34)

- **Écriture des règles.** Une règle choisit un dossier (absolu) et un nom, et peut lancer
  un programme : écrite à distance, elle vaudrait une exécution de code sur la machine
  (un fichier `.bat` rangé dans le dossier de démarrage de Windows, ou une commande).
  - `rules.set` a la portée `admin`, qu'aucun jeton n'a : seul le canal local (bureau,
    CLI) écrit les règles (décision de l'utilisateur).
  - `rules.list` est permise à toute portée, mais une connexion à jeton n'y voit pas les
    commandes, seulement qu'il y en a une (leurs arguments peuvent porter un secret).
  - Les règles écrites localement valent pour toutes les tâches, y compris celles qu'un
    jeton ajoute : une tâche distante peut donc finir hors du dossier des téléchargements,
    là où l'utilisateur l'a voulu. Le jeton ne choisit toujours pas le dossier.
  - Test : `rules_place_tasks_added_without_a_folder`.
- **Noms venus du serveur.** Le modèle de nom contient le nom du serveur : le résultat
  passe par `net::filename::sanitize`, et un modèle ne peut pas contenir de séparateur de
  dossier. Un dossier relatif n'a ni `.` ni `..`.
- **Expressions régulières.** Crate `regex` : temps linéaire, sans retour arrière ;
  automate borné à 1 Mio, une expression plus grosse est refusée à l'écriture
  (test `bad_rules_are_refused`).
- **Commande de fin.**
  - Programme en chemin absolu et arguments, jamais de shell : un nom de fichier venu du
    serveur ne peut rien injecter, chaque variable reste un seul argument.
  - Entrée fermée, sorties jetées ; ni ses arguments ni ses sorties ne vont aux journaux
    (seulement son issue et l'identifiant de la tâche).
  - Délai propre à chaque règle ; à son terme, ou à l'arrêt du moteur, tout l'arbre de
    processus est tué (Job Object sous Windows, groupe sous Linux).
  - Pas de commande sous Android.

## Complément du 2026-11-19 : audit du code avant la version 1 (`docs/AUDIT.md`, lot 3)

Constats de sécurité de l'audit, corrigés avec un test qui échouait avant le correctif
(sauf mention) :

- **D1, jeton et tâches locales.** La poignée d'une connexion à jeton ne contrôlait le
  dossier qu'à l'ajout et au déplacement vers un autre dossier : sur une tâche locale
  existante, elle pouvait changer l'adresse, retélécharger, renommer sur place ou ajouter
  un miroir, et faire écrire son contenu dans un dossier quelconque. Ces quatre actions
  exigent désormais une tâche sous le dossier des téléchargements (`DEST_FORBIDDEN`,
  `Engine::guard_folder`). Le renouvellement d'un lien de plugin passe par une poignée
  « réseau public seulement » du moteur (`public_network`), sans ces limites de jeton.
  Test : `a_token_cannot_rewrite_a_task_outside_the_download_folder`.
- **R1, réglages de l'écoute.** `settings.get` les cachait au jeton, mais `sync.snapshot`
  et `settings.updated` les donnaient (chemins du certificat et de sa clé, noms). Les trois
  les cachent ; l'annonce garde sa révision, sans valeur. Test étendu :
  `a_sub_folder_is_created_under_the_destination_and_never_escapes_it`.
- **D2, révocation pendant l'ouverture d'un WebSocket.** Le jeton se relit après
  l'abonnement aux événements : une révocation arrivée entre la vérification et
  l'abonnement ne laisse plus une connexion ouverte pour toujours.
- **D4, limite des WebSocket.** hyper rend la place d'une connexion à sa mise à niveau :
  la limite de 64 ne valait pas pour les WebSocket. Ils ont la leur (64, au-delà `503`).
  Test : `websockets_have_their_own_limit`.
- **D6, table des échecs.** Comptés par réseau /64 en IPv6, table bornée, ménage amorti.
- **D7, client qui ne lit plus.** Chaque envoi vers un WebSocket a un délai de 30 s (sans
  test dédié : il faudrait remplir les tampons du système).
- **R3, `AURO_ENDPOINT`.** Les gardes contre un moteur d'essai ouvert sur la base réelle
  comparaient au point d'accès effectif, qui rend la variable : un navigateur d'essai
  faisait démarrer par le relais un `aurod` d'essai sur la base réelle. Ils comparent
  désormais à `paths::default_endpoint()` (`aurod`, CLI, relais). Test :
  `crates/daemon/tests/test_endpoint.rs`.
- **T6, T7, origine des secrets.** `Cookie` et `Authorization` ne suivent une adresse que
  de même origine (protocole, hôte, port : `net::same_origin`), ni sa variante en clair,
  ni un autre port, y compris après une redirection qui demande à s'identifier.
- **F4, compte FTP nommé `ftp`.** Avec un vrai mot de passe, ce n'est plus un accès
  anonyme : le mot de passe ne part plus en clair sans autorisation.
- **V3, V21, sorties de yt-dlp.** Une extension hostile devient `bin` ; un flux n'est direct
  (tâche interne) que si son adresse est en HTTP(S).
- **W1, W10, extension.** Un clic fabriqué par la page (`a.click()`) ne confie plus de lien
  magnet à AuroDownloader, et ne passe plus pour un Alt+clic. Test :
  `extension/tests/content.test.cjs`.
- **Plugins.** D5 : un fichier de plugin abîmé est réécrit à la réinstallation ; D8 : la
  lecture d'un module est bornée par `EnforcedLimits::strict` de wasmi ; D9 : le préfixe
  NAT64 local `64:ff9b:1::/48` est toujours refusé ; D11 : un cookie `Secure` ne repart
  qu'en HTTPS, une date `Expires` passée l'efface ; D12 : la réponse d'`auro.fetch` est
  bornée à 12 Mio une fois encodée.
- **D13, session sans TLS (lot 5e, 2026-11-24).** Sans TLS, l'écoute ne s'ouvre que sur
  la boucle locale, mais le cookie de session, en clair, part vers tout port de l'hôte :
  un autre service local pouvait le recevoir. La session y dure 12 heures au lieu de
  30 jours, en base comme dans `Max-Age`. Test étendu :
  `a_browser_session_opens_the_websocket_from_its_own_origin_only` (et 30 jours en TLS :
  `the_network_listener_serves_tls_with_its_certificate`).
- **D14, chargement d'un plugin.** La lecture du fichier et le contrôle de son empreinte
  se font hors des fils de l'exécuteur (`spawn_blocking`) ; le contrôle lui-même est
  inchangé (sans test dédié : les tests des plugins couvrent fichier absent et modifié).
- **C14, fichiers lus pour la page (bureau, lot 5f2, 2026-11-24).** `read_torrent`,
  `read_plugin` et `read_list` lisaient tout chemin absolu donné par la page (défense en
  profondeur : une page détournée aurait fait lire un fichier de l'utilisateur). Elles ne
  lisent plus que les fichiers choisis dans un sélecteur ou reçus du système (arguments,
  glisser-déposer) : `opened::Granted`. Test : `only_granted_files_may_be_read`.
- **C5, fichiers jamais ouverts.** Liste complétée (scripts Python, aide compilée, consoles,
  raccourcis, images de disque montées par Windows). Test étendu.

## Complément du 2026-12-01 : exploration, copie de site et projets (`docs/AUDIT-GRABBER.md`)

Le « Grabber » (F-42 à F-44, SPEC 7.18 bis à quater) fait lire au moteur des pages et des
ressources choisies par un site, écrit sur le disque des fichiers dont le chemin vient de
leurs adresses, réécrit du HTML et du CSS ouverts ensuite dans le navigateur, et lance des
copies à heure fixe. Menaces ajoutées au modèle : un **site hostile** que l'utilisateur
explore ou copie ; un **détenteur d'un jeton** qui explore, copie ou lance un projet.

Points vérifiés sans défaut :

- **Chemins** : chaque partie d'une adresse décodée puis nettoyée par `sanitize` (jamais
  `..`, séparateur ni point en tête), propriété vérifiée par proptest ; noms réservés par
  `claims` ; un dossier par hôte sous le dossier de la copie, qui ne peut tomber dans
  `.auro-pages` ni `.auro-maj`. « Ouvrir » (bureau, `files::site_page`) n'ouvre qu'une page
  HTML existante, chemin canonique sous le dossier de la copie.
- **Réécriture** : seules les valeurs des liens changent, échappées (`&`, `"`, `<`, `>`,
  `'`) ; les adresses en ligne sérialisées par `Url` ; `<meta charset>` filtré. Rien ne
  sort d'un attribut ni d'un bloc `<style>`. Les pages copiées portent la marque « venu
  d'Internet » sous Windows ; leurs scripts, copiés tels quels, tournent dans le navigateur
  comme ceux de toute page HTML téléchargée.
- **Jetons** : exploration et copie par le client restreint au réseau public (sauf
  `remote.allowPrivate`), tâches internes comprises ; dossier sous celui des
  téléchargements ; `project.set` et `project.delete` en portée `admin`, `project.run` en
  `control` (le projet garde son propre réseau) ; `linkscan.crawl` refusé par `POST /rpc`.
- **Limites** : 4 explorations à la fois, 256 Mio et 2 000 pages par exploration ; copie :
  20 Gio au plus, 50 Mio par ressource, 20 000 éléments, 10 000 liens ignorés enregistrés ;
  expressions par `rules::compile` (automate borné).

Constats corrigés (lot G-a, avec un test qui échouait avant le correctif) :

- **G1, réseau local.** Une page publique qui citait une image ou un style sur une adresse
  du réseau local (box, imprimante, `127.0.0.1`) faisait envoyer au moteur des `GET` vers
  elle. Quand la page de départ est publique, une adresse d'un autre hôte qui désigne le
  réseau local, écrite ou résolue, n'est plus lue (`ADDRESS_FORBIDDEN`, lien en ligne) ;
  décision de l'utilisateur du 2026-12-01. Test :
  `a_public_page_never_makes_the_engine_read_the_local_network`.
- **G2, identifiants et `remote.allowPrivate`.** La copie décidait des identifiants des
  sites par `tasks.public_only`, faux pour une connexion à jeton quand ce réglage ouvre le
  réseau privé : elle lisait alors les pages protégées, dont `task.get` rendait les liens à
  l'appareil ; ses fichiers cochés partaient avec les identifiants dans tous les cas. La
  copie porte désormais sa propre marque (`site_jobs.logins`, migration 21), lue pour ses
  pages, ses ressources et ses fichiers. Test :
  `a_copy_added_with_a_token_never_uses_the_site_logins`.

Risques résiduels acceptés :

- **Redirection vers le réseau local** : la garde de G1 juge l'adresse demandée, pas celles
  des redirections, pour laisser au proxy de l'utilisateur (souvent celui du système) le
  chemin des requêtes ; un site public qui redirige une ressource vers le réseau local fait
  encore envoyer ce `GET`. De même, un nom dont la réponse change entre la vérification et
  la connexion (rebinding).
- **Tailles des liens** (`linkscan.probe`, SPEC 7.18) : demandées par le client pour les
  adresses qu'il choisit, réseau local compris sur le canal local, comme avant le Grabber.
- **robots.txt hostile** : corrigé au lot G-b (G4) : les règles se comparent en temps
  linéaire, quel que soit le nombre d'étoiles (test `a_hostile_robots_file_is_judged_quickly`,
  et un test de propriété qui compare au filtre d'avant).

## Complément du 2026-12-04 : coffre en fichier (phase 8, étape 6a)

Un serveur, un NAS ou un conteneur n'a pas de coffre du système (Secret Service) : sans
lui, les cookies des tâches et les mots de passe des sites et du proxy restaient en
mémoire, perdus à chaque redémarrage. Le coffre en fichier (`secrets::file`, SPEC 5.1) les
garde chiffrés à côté de la base. Menaces ajoutées au modèle : une **copie des données**
(sauvegarde, volume Docker, disque du NAS) qui tombe entre d'autres mains ; un **fichier de
coffre abîmé ou remplacé**.

Choix (décisions de l'utilisateur du 2026-12-04) et points vérifiés :

- **Clé donnée, jamais fabriquée.** Le coffre ne sert que si l'administrateur donne un
  fichier de clé (`aurod --vault-key`, `AURO_VAULT_KEY_FILE`), qu'il crée lui-même
  (`openssl rand -base64 32`) et range hors du volume des données : secret Docker,
  `LoadCredential` de systemd. Une copie des seules données ne livre donc pas les secrets.
  Le moteur ne fabrique pas de clé : rangée à côté de la base, elle partirait avec elle.
- **Chiffrement.** AES-256-GCM d'aws-lc (déjà le fournisseur de TLS, aucune dépendance
  nouvelle hors de `zeroize`), sur tout le contenu d'un coup : ni le nombre de secrets, ni
  leurs références, ni leurs espaces de noms ne se lisent sans la clé. En-tête
  `AUROVLT1` en données authentifiées ; nonce de 96 bits tiré de l'aléa du système à
  chaque écriture (risque de collision négligeable bien avant 2³² écritures).
- **Clé fausse ou fichier abîmé.** L'étiquette de GCM échoue : `aurod` refuse de
  démarrer, sans rien réécrire (décision de l'utilisateur). Un octet changé n'importe où,
  un fichier coupé ou une autre clé sont refusés (test
  `a_wrong_key_or_a_damaged_file_is_refused_and_left_alone`) ; aucun secret n'est perdu en
  silence. Le contenu déchiffré est relu strictement (longueurs bornées, rien en trop).
- **Écriture.** Fichier entier refait (fichier temporaire créé en `0600` sous Unix, vidé,
  renommé, dossier vidé) : un arrêt brutal laisse l'ancien ou le nouveau. Un changement qui
  ne s'écrit pas est annulé en mémoire et rendu en erreur, si bien que la référence n'est
  jamais enregistrée sans son secret (ordre de la SPEC 5.1 ; test
  `a_change_that_cannot_be_written_is_undone`).
- **Fuites.** Les messages d'erreur ne citent ni la clé ni le contenu de son fichier (test
  `a_key_file_must_hold_32_bytes_in_base64`) ; le fichier ne contient aucun secret ni
  aucune référence en clair (test `secrets_survive_a_restart_and_never_appear_in_the_file`).
  Les secrets en mémoire et la clé lue sont effacés à leur libération (`zeroize`).

Risques résiduels acceptés :

- **Même compte, même machine.** Un processus du compte qui fait tourner `aurod` lit la clé
  comme lui : le coffre protège les copies des données, pas une machine compromise. C'est
  aussi le cas du Gestionnaire d'identification de Windows et de Secret Service.
- **Secrets en mémoire.** Déchiffrés au démarrage, ils restent dans la mémoire du moteur
  tant qu'il tourne (une copie de sa mémoire, un fichier d'échange, les livrent), comme
  avec les autres coffres une fois lus.
- **Clé perdue.** Les secrets du coffre le sont aussi : l'administrateur déplace le fichier
  `.vault` pour repartir sans eux (les tâches à cookie partent sans lui, les identifiants
  des sites sont à ressaisir).
- **Droits sous Windows.** Le fichier prend ceux du dossier de la base (celui de
  l'utilisateur) ; le coffre en fichier vise d'abord les serveurs Linux.

## Complément du 2026-12-05 : porte de la phase 8 (bibliothèque, flux, serveur et NAS)

La phase 8 (SPEC 7.23) garde l'adresse d'origine de chaque fichier et sa page, lit des flux
RSS et Atom à intervalle, retrouve et met à la corbeille des fichiers, et fait tourner le
moteur seul sur un serveur, un NAS ou dans un conteneur Docker. Revue faite pour la porte
de la phase (décision de l'utilisateur du 2026-12-05). Menaces ajoutées au modèle : un
**flux hostile** auquel l'utilisateur s'abonne ; un **fichier de la bibliothèque** au nom
choisi par un serveur, exporté puis ouvert dans un tableur ; le **démarrage de l'image
Docker**, en root.

Points vérifiés sans défaut :

- **Page** : aucune valeur venue du moteur n'est écrite en HTML (`innerHTML` seulement pour
  des constantes et pour le guide de l'application) ; notes, étiquettes, adresses et titres
  de flux le sont comme du texte.
- **Bibliothèque** : `history.update` et `history.clear` en portée `control`,
  `history.locate` sur le canal local seulement (il lit un fichier choisi par
  l'utilisateur, et ne retient le chemin qu'après une empreinte identique) ; l'entrée déjà
  téléchargée (`ALREADY_DOWNLOADED`, `data.entry`) n'est rendue qu'à une portée qui peut
  lire ; requêtes et filtres liés en paramètres SQL.
- **Bureau** : « Mettre à la corbeille… » (`trash_file`) n'accepte qu'un fichier ordinaire
  en chemin absolu, ni dossier ni lien, après une confirmation, et seule la page de
  l'application peut l'appeler (la page distante n'a pas cette commande) ; « Ouvrir la page
  source » (`open_page`) n'ouvre que du `http` ou du `https`, sans espace ni caractère de
  contrôle.
- **Flux** : lus sans DTD ni entité externe, 16 Mio et 2 000 éléments au plus, 16 pièces
  jointes par élément, 100 éléments pris par passage, fuzzing par proptest ; noms de
  fichiers par `sanitize` dans un sous-dossier au nom nettoyé du projet ; un projet créé
  par jeton lit par le client restreint au réseau public, et ses tâches aussi.
- **Image Docker** : le moteur ne tourne jamais en root ; `chown -R` ne suit pas les liens
  symboliques ; `/downloads` n'est jamais changé sauf un volume neuf vide ; l'accès à
  distance garde TLS, les jetons et la vérification de `Host` (`421`).

Constats corrigés (avec un test qui échouait avant le correctif, ou un essai réel) :

- **S1, flux et réseau local.** Un flux public, ou une page publique qui annonce un flux,
  pouvait citer une adresse du réseau local (box, imprimante, `127.0.0.1`) : le moteur y
  lisait le flux annoncé, ou ajoutait la pièce jointe comme une tâche ordinaire, et
  envoyait ces `GET`. C'est le cas G1 des copies de sites, que les flux n'avaient pas. La
  garde de G1 (`net::reach::LocalGuard`) sert désormais aux deux : quand l'adresse du
  projet est publique, un flux annoncé sur le réseau local n'est pas lu, et les fichiers
  d'un autre hôte du réseau local ne sont pas pris ; le passage le dit, l'élément est noté
  vu (décision de l'utilisateur du 2026-12-05). Au plus 64 hôtes différents vérifiés par
  lecture (pas de résolution sans fin pour un flux hostile). Tests :
  `a_public_feed_never_makes_the_engine_read_the_local_network`,
  `a_public_feed_never_names_a_local_host_to_take`.
- **S2, formules dans l'export CSV.** Un nom de fichier venu d'un serveur, ou une note
  écrite par un jeton, qui commence par `=` devenait une formule à l'ouverture du CSV de la
  bibliothèque dans un tableur (défaut présent depuis l'historique, F-35 ; la phase 8 y a
  ajouté adresses, notes et étiquettes). Une valeur qui commence par `=`, `+`, `-`, `@`,
  une tabulation ou un retour chariot prend une apostrophe devant, dans l'export de la page
  et dans `auro history --csv` (décision de l'utilisateur). Tests de `csvField` et de
  `csv_field`.
- **S3, durcissement de l'image Docker** (pas de faille trouvée) : `setpriv
  --no-new-privs` pour le moteur, ses programmes (yt-dlp, ffmpeg, commandes de fin) et
  `docker exec … auro`, qui ne peuvent plus reprendre de droits par un programme setuid de
  l'image (`su`…) ; `PGID=0` refusé comme `PUID=0` ; `AURO_HOSTS` découpé en mots sans
  expansion des motifs (`set -f`). Essai réel dans la distribution d'essai : `NoNewPrivs: 1`
  pour `aurod`, `PGID=0` refusé (code 2), `AURO_HOSTS='*'` jamais remplacé par un nom de
  fichier.

Risques résiduels acceptés :

- **Adresse entière rendue à toute portée.** L'adresse d'origine et la page source sont
  gardées en entier (paramètres compris) et rendues à toute portée, `read` comprise
  (décision de l'utilisateur du 2026-12-03 : la version 1 figée du protocole rend l'adresse
  dans `task.get`) : le détenteur d'un jeton voit les liens signés et les pages visitées.
  Jamais dans les journaux ni le diagnostic ; le mode « sans historique » et la durée de
  conservation les limitent.
- **Corbeille.** `trash_file` fait confiance à la page de l'application pour le chemin ; il
  ne vérifie pas que le fichier appartient à la bibliothèque.
- **Redirection vers le réseau local**, et nom dont la réponse change (rebinding) : comme
  pour G1, la garde des flux juge l'adresse citée, pas celles des redirections.
- **Image Docker non reproductible.** Images de base désignées par leur étiquette
  (`rust:1-bookworm`, `debian:stable-slim`) et chaîne Rust `stable` installée à la
  construction : à figer par leur empreinte avant toute publication de l'image (GHCR, sur
  décision de l'utilisateur). Le port de l'exemple `compose.yaml` est publié sur toutes les
  interfaces de l'hôte, protégé par TLS, les jetons et `Host`.

## Complément du 2026-12-15 : notifications du moteur (phase 9, étape 4, SPEC 7.24)

Le moteur envoie lui-même des messages à un service choisi (ntfy, Gotify, adresse web) : une
sortie de données nouvelle, vers une adresse réglée par l'utilisateur.

- **Qui règle.** `notify.*` est de portée `admin`, donc du canal local seulement : aucun
  jeton distant n'a cette portée. Par précaution, une destination écrite par une poignée
  restreinte serait marquée `publicOnly` (réseau public seulement, adresse locale littérale
  refusée).
  - Test : `notify_targets_are_managed_by_admins_and_never_show_their_token`.
- **Contenu.** Nom et taille des fichiers, nom du projet ; pour un échec, son code, sa
  cause lisible et son détail. Jamais l'adresse d'un téléchargement, un chemin ni un hôte.
  Le mode « discret » n'envoie que des nombres.
  - Le détail d'un échec (décision de l'utilisateur du 2026-12-15) passe par
    `logs::scrub_text`, comme le diagnostic : adresses réduites à leur protocole, dossiers de
    la machine, autres chemins absolus, nom de l'utilisateur et jetons masqués ; une ligne,
    200 caractères au plus.
  - Tests : `messages_name_files_without_addresses` (tâches aux adresses porteuses d'un
    jeton ; webhook validé contre `docs/protocol/webhook.json`),
    `the_detail_of_a_failure_is_cleaned_before_it_leaves`.
- **Jeton.** Rangé au coffre ; la base n'en garde que la référence, comptée par
  `all_secret_refs`. Il ne ressort jamais par le protocole (`hasToken`), ni dans un journal.
  La CLI le demande sans écho ou le lit sur l'entrée standard, jamais en argument. La page
  efface son champ à la fermeture de la boîte.
  - Il ne part en `http://` que vers le réseau local (IP privée, de bouclage, de lien
    local, nom sans point ou en `.local`, `.lan`, `.home.arpa`) ; ailleurs, `https://` est
    exigé.
  - Les redirections ne sont jamais suivies : le jeton ne part que vers l'adresse réglée.
  - Tests : `destinations_are_checked_and_their_token_kept_in_the_vault`,
    `a_refused_message_is_retried_then_given_up` (302 non suivie).
- **Abus d'envoi.** 10 destinations au plus, 30 messages par heure et par destination,
  3 essais puis abandon, délai de 15 secondes. Les envois tournent hors de la boucle du
  planificateur : un service lent ne retarde aucun téléchargement.
  - Test : `a_destination_gets_at_most_its_hourly_messages`.
- **Journal.** Seul l'identifiant de la destination y est écrit, jamais son adresse ni son
  nom.

Risque résiduel accepté :

- un sujet ntfy public sans jeton fait office de mot de passe : quiconque le connaît lit
  les messages (noms de fichiers). Le guide conseille un sujet long et imprévisible, ou le
  mode « discret ».

## Complément du 2026-12-15 : contenu des archives (phase 9, étape 5, SPEC 7.25)

Le moteur lit des structures d'archives venues d'ailleurs (ZIP, 7z, RAR, TAR, gzip, xz,
bzip2, zstd), sur le disque et, pour ZIP et 7z, par plage avant le téléchargement. Rien
n'est extrait ni écrit.

- **Lecteurs.** Les structures sont lues par nos lecteurs, par un curseur qui ne dépasse
  jamais la fin d'un en-tête ; seuls les décompresseurs viennent de crates en Rust pur
  (`flate2`, `lzma-rust2`, `bzip2` et `libbz2-rs-sys`, `ruzstd`). Aucun programme externe,
  aucun code de RARLAB (en-têtes RAR seulement, d'après la description publiée).
  - Fuzzing (proptest) : octets quelconques derrière chaque signature, archives valides
    abîmées et coupées, fin de répertoire ZIP abîmée : jamais de panique, liste toujours
    bornée (`any_bytes_never_panic`, `damaged_archives_never_panic`,
    `zip_end_never_panics`).
- **Mémoire et temps.** 10 000 entrées gardées au plus ; répertoire ZIP de 64 Mio au plus
  sur le disque, 16 Mio par plage ; en-tête 7z de 16 Mio compressé et 64 Mio décompressé au
  plus, dictionnaire borné par cette taille ; décompresseurs LZMA et xz à 256 Mio de mémoire
  au plus ; listes d'un en-tête 7z bornées avant toute allocation ; en-tête RAR 5 de 2 Mio,
  métadonnées TAR (nom long, pax) d'1 Mio ; lecture en flux arrêtée au bout de 2 minutes ;
  2 lectures à la fois dans le moteur. Un flux qui se décompresse sans fin (bombe) est lu,
  jamais gardé, et arrêté par le temps.
- **Ce qui est montré.** Programmes (même liste que celle des fichiers que l'application
  refuse d'ouvrir, comparée par un test), chemins qui sortiraient du dossier (absolu, lettre
  de lecteur, UNC, `..`) et liens, fichiers chiffrés, bombe de décompression. Les caractères
  de contrôle et de sens d'écriture des noms sont remplacés : un nom écrit à l'envers ne
  cache pas un `.exe` (`hostile_names_programs_and_encryption_are_flagged`).
- **Réseau.** La lecture par plage passe par `net::Client` (proxy) avec `If-Range` : un
  fichier changé entre deux lectures n'est pas lu à moitié. 3 requêtes et 16 Mio au plus.
  À une adresse, `archive.list` demande la portée `add`, comme `media.probe` ; une
  connexion à jeton ne lit que le réseau public (`Client::restricted`, et l'adresse vérifiée
  avant), sans les identifiants de sites, et ne sonde pas la place libre d'un dossier de
  son choix. Les en-têtes de la page (`Referer`, `User-Agent`, `Cookie`) restent en mémoire
  le temps de la lecture ; tout autre en-tête est refusé.
  - Test : `archive_contents_are_listed_by_task_history_or_address` (portées).
- **Fichiers.** Depuis une tâche ou la bibliothèque, seul le fichier que le moteur a
  enregistré est lu ; aucun chemin n'est reçu du client. Sous Android, une tâche copiée vers
  un document (SPEC 7.5 bis) se lit par le document que le moteur a enregistré
  (`DocumentHost::open_read`), sur le stockage de l'appareil seulement, comme la relecture
  du SHA-256 ; l'adresse du document n'entre pas dans les journaux (étape 5c, 2026-12-16).
- **Relais de l'extension** (étape 5c, 2026-12-16). Le message `archive` passe par la
  session du relais, à la portée `add`, comme `probe` ; mêmes en-têtes de la page, gardés en
  mémoire le temps de la lecture. La réponse est bornée : 2 000 entrées demandées au moteur,
  puis coupée sous la limite de 1 Mio du navigateur (`fit_listing`), jamais refusée en
  entier. Test : `the_relay_lists_an_archive_at_its_address`.
- **Extension, page `archive.html`** (étape 5c, 2026-12-16). La page ne porte qu'une clé tirée
  au hasard (`?id=`) : l'adresse du lien, sa page et son magasin de cookies restent dans
  l'arrière-plan (`chrome.storage.session`, mémoire du navigateur, 20 demandes au plus), et
  les cookies se relisent à chaque lecture et à chaque envoi, jamais gardés. Les messages
  `archiveList` et `archiveDownload` ne sont acceptés que de cette page de l'extension
  (`sender.url`), jamais d'un script de contenu, qui a aussi un onglet. Navigation privée :
  sous Chrome et Edge, l'adresse d'un lien privé n'entre jamais dans une fenêtre ordinaire ;
  le script de contenu n'affiche que le texte des traductions de l'extension, jamais celui
  du message. Aucune permission nouvelle. Tests : `extension/tests/background.test.cjs`
  (clé seule dans l'adresse de la page, script de contenu refusé, onglet privé),
  `content.test.cjs`.

Risque résiduel accepté :

- un décompresseur tiers pourrait avoir un défaut que notre fuzzing n'atteint pas. Les
  crates choisies sont en Rust pur ; `lzma-rust2` est compilée sans sa fonction
  `optimization`, et interdit alors tout code `unsafe` (`forbid(unsafe_code)`), comme
  `miniz_oxide` sous `flate2` ; `ruzstd` et `libbz2-rs-sys` en contiennent (relevé du
  2026-12-15). Les données décompressées ne sont jamais gardées au-delà d'un en-tête
  borné.

## Complément du 2026-12-16 : analyse antivirus (phase 9, étape 6, SPEC 7.26, lot 1)

Le moteur lance un antivirus de la machine sur chaque fichier fini (réglage, désactivé par
défaut) ou à la demande : un programme externe de plus, comme la commande de fin d'une
règle (complément du 2026-11-16).

- **Qui règle.** `scan.get` et `scan.set` sont de portée `admin`, donc du canal local
  seulement : aucun jeton distant ne choisit le programme lancé ni ses arguments.
  `settings.set` n'accepte que sa liste fermée de clés : les réglages `scan.*` ne s'y
  écrivent pas, et ne passent donc jamais à côté de la vérification de `scan.set`.
  `scan.run` est de portée `control` : un jeton peut relancer l'antivirus réglé sur le
  fichier d'une tâche ou d'une entrée de la bibliothèque, jamais un autre programme ni un
  chemin de son choix (le moteur prend le chemin qu'il a enregistré).
  - Tests : `each_method_has_its_scope`, `every_served_method_has_a_scope`.
- **Programme.** Defender (`MpCmdRun.exe`, cherché dans `%ProgramFiles%`, puis dans la
  version la plus récente de `%ProgramData%\Microsoft\Windows Defender\Platform`), ClamAV
  (`clamdscan`, sinon `clamscan`, dans le `PATH` et sous Windows dans
  `%ProgramFiles%\ClamAV`), ou un programme choisi : chemin absolu, jamais un script `.bat`
  ou `.cmd` (que Windows lancerait par `cmd.exe`), variables `{chemin}`, `{dossier}`,
  `{nom}` remplacées argument par argument, sans shell, comme une commande de fin.
  - Tests : `settings_are_checked`, `custom_arguments_get_the_path`.
- **Ressources.** Délai de 60 s à 2 h (10 minutes par défaut) ; dépassé, ou le moteur
  arrêté, l'arbre des processus est tué (`media::process` : Job Object sous Windows, groupe
  sous Linux). 2 analyses à la demande à la fois ; la sortie est lue jusqu'au bout (pas de
  blocage sur un tuyau plein) et 64 Kio seulement en sont gardés.
  - Tests : `a_hung_antivirus_is_killed`, `a_chatty_antivirus_is_read_to_the_end`.
- **Ce qui est gardé.** Le verdict, l'heure, l'antivirus et, pour un fichier suspect, le
  nom de la menace (ligne `Threat` de Defender, `… FOUND` de ClamAV), sans chemin, caractères
  de contrôle retirés, 200 caractères au plus. Jamais la sortie de l'antivirus ni un chemin
  dans un journal : l'identifiant de la tâche, le verdict, la raison d'une erreur.
  - Test : `threat_names_are_cut_and_cleaned`, `clamav_found_line_without_the_path`.
- **Un fichier suspect** finit sa tâche, marqué ; un torrent suspect ne part jamais en
  partage (`a_suspect_torrent_is_never_shared`). Une erreur d'analyse (antivirus absent,
  code inattendu, délai) ne fait jamais échouer la tâche : elle est notée avec sa raison
  (`a_scan_error_never_fails_the_task`). L'ouverture par l'application d'un fichier suspect
  (bureau) vient avec la page, au lot 3.

Risques résiduels acceptés :

- l'antivirus réglé lit le fichier avec les droits de l'utilisateur : un antivirus `custom`
  choisi par l'utilisateur fait ce qu'il veut, comme une commande de fin ;
- Defender garde sa propre mise en quarantaine : il peut retirer un fichier jugé dangereux,
  qui devient introuvable dans la bibliothèque (voulu, SPEC 7.26) ;
- un verdict « sain » ne vaut que pour l'antivirus et ses définitions du moment.

### Lot 2 : VirusTotal et fichiers cochés d'une copie de site

- **Ce qui part.** « Chercher sur VirusTotal » (`scan.virustotal`) envoie le SHA-256 déjà
  enregistré du fichier, seul : jamais le fichier, son nom, son chemin ni son adresse. Rien
  ne part sans un geste de l'utilisateur (aucune télémétrie).
  - Test : `virustotal_gets_the_hash_only_with_the_key_from_the_vault` (une seule requête,
    au chemin de l'empreinte, sans le nom du fichier).
- **La clé.** Clé de l'utilisateur, au coffre du système ; la base ne garde que sa
  référence (réglage `scan.virustotalKey`), comptée par `store::headers::all_secret_refs`
  (sinon le ramassage du démarrage l'effacerait). Écrite au coffre avant sa référence,
  l'ancienne oubliée après. Elle ne ressort jamais par le protocole (`hasVirustotalKey`
  seulement) ni dans un journal (sa présence seule). Elle ne s'écrit que par `scan.set`,
  portée `admin`. Caractères ASCII imprimables seulement (pas de retour à la ligne glissé
  dans l'en-tête), 256 au plus.
  - Même test : clé absente de la base et de son journal WAL ; clé invalide refusée ;
    `null` la retire.
- **La requête.** Par `net::Client` (proxy, F-07), vers une adresse fixe en HTTPS
  (`www.virustotal.com`), redirections jamais suivies : la clé (`x-apikey`, en-tête marqué
  sensible) ne part que là. Délai de 30 s, réponse lue jusqu'à 8 Mio ; JSON illisible ou
  sans résultats : erreur, nombres manquants : zéro.
- **Qui cherche.** `scan.virustotal` est de portée `control` (la SPEC prévoyait `read`) : un
  jeton en lecture seule ne doit pas dépenser le quota de la clé ni faire sortir une
  empreinte.
  - Test : `each_method_has_its_scope`.
- **Fichiers cochés d'une copie de site.** Analysés comme les autres fichiers, par
  l'antivirus réglé et sur le chemin que le moteur a enregistré ; les pages ne le sont pas.
  Leur verdict n'est rendu qu'à qui peut lire la tâche (`task.get` avec `items`).
  - Test : `checked_files_are_scanned_but_not_the_pages`.
- **Notification `suspect`.** Nom du fichier et nom de la menace nettoyé (`clean_detail` :
  adresses, chemins, nom de l'utilisateur masqués ; 200 caractères) ; rien en mode discret.
  - Tests : `a_suspect_file_is_told`, `a_suspect_file_names_its_threat`.

### Lot 3 : page, « Essayer », refus d'ouverture

- **« Essayer » (`scan.test`).** Il lance le programme donné dans la requête, avec les mêmes
  contrôles que `scan.set` (chemin absolu, pas de `.bat` ni `.cmd`, pas de shell) : portée
  `admin`, donc canal local seulement. Le fichier analysé est un petit texte sain écrit par
  le moteur dans `scan-test/` à côté de la base, au nom aléatoire, effacé ensuite ; aucun
  fichier EICAR (qu'une protection en temps réel intercepterait). Rien n'est enregistré.
  - Test : `trying_the_antivirus_scans_a_harmless_file_then_removes_it`.
- **Jamais ouvert.** La page n'ouvre pas un fichier suspect (boîte « Fichier suspect », avec
  « Ouvrir le dossier ») ; la commande `open_file` du bureau demande en plus le verdict au
  moteur (`scan.verdict`, portée `admin`) et refuse un fichier suspect ou un fichier sous le
  dossier suspect d'un torrent, quelle que soit la page, et aussi quand le moteur ne répond
  pas. Le verdict le plus récent l'emporte ; à égalité, suspect. Le refus ne couvre que
  l'ouverture par l'application : le fichier reste sur le disque, à la main de l'utilisateur.
  - Tests : `a_suspect_file_completes_marked_before_the_command` (verdict d'un chemin, casse,
    dossier), test de la page vivante « antivirus ».
- **Clé VirusTotal dans la page.** Champ masqué, vidé après l'envoi, jamais rempli à partir
  du moteur (qui ne rend que `hasVirustotalKey`).

Risque résiduel accepté : l'empreinte d'un fichier dit à VirusTotal qu'on le possède (un
fichier rare ou personnel peut ainsi être reconnu) ; la recherche reste un geste explicite.

## Complément du 2026-12-17 : export et import des réglages (phase 9, étape 7, SPEC 7.27, lot 1)

Un fichier de réglages peut venir d'ailleurs (un forum, un collègue, une sauvegarde
modifiée) : l'import le traite comme une entrée hostile, et l'export comme une donnée qui
quitte le coffre.

- **Qui exporte et importe.** `settings.export` et `settings.import` sont de portée
  `admin`, donc du canal local seulement : un jeton distant ne lit jamais les commandes de
  fin, les adresses des notifications ni la bibliothèque par ce biais, et n'importe rien.
  - Tests : `bad_documents_and_other_scopes_are_refused`, `every_served_method_has_a_scope`.
- **Aucun secret dans le fichier.** L'export lit l'état par les méthodes du protocole, qui
  ne rendent jamais un secret : seulement leur présence (`proxy.hasPassword`,
  `scan.hasVirustotalKey`, `hasToken`, `hasPassword`). Ni `remote.*` (écoute, noms,
  certificat), ni jetons ni sessions, ni plugins, ni `torrent.interface`, ni
  `vault.namespace`. À l'import, ces clés écrites à la main sont écartées
  (`NOT_IMPORTED`), jamais écrites.
  - Test : `settings_go_from_one_engine_to_another_without_their_secrets` (les secrets
    donnés au premier moteur cherchés dans le document ; document validé par son schéma,
    qui refuse ces clés).
- **Rien ne se lance.** Une règle importée avec une commande de fin arrive désactivée, un
  antivirus `custom` laisse l'analyse désactivée, une plage horaire à veille ou extinction
  arrive désactivée, un projet programmé arrive en pause : un fichier reçu ne fait lancer
  aucun programme, n'éteint pas la machine et ne fait lire aucune page à heure fixe tant
  que l'utilisateur ne l'a pas activé lui-même (choix confirmés le 2026-12-17). L'aperçu montre chaque programme et ses
  arguments.
  - Tests : le même, `an_import_merges_and_explains_what_it_leaves`,
    `damaged_documents_never_break_the_import` (après des documents abîmés au hasard, aucune
    règle à commande, aucun antivirus `custom`, aucune plage à action de fin, aucune
    destination de notification actifs, aucun projet programmé hors pause, aucun
    identifiant créé).
- **Notifications.** Toute destination ajoutée ou changée par l'import arrive désactivée,
  avec ou sans jeton (décision de l'utilisateur du 2026-12-17) : aucun nom de fichier ne
  part vers une adresse venue d'un fichier tant que l'utilisateur ne l'a pas activée. Le
  jeton de cette machine ne suit jamais une adresse ou un service changés par le fichier :
  il est retiré, à saisir de nouveau.
  - Test : `an_import_merges_and_explains_what_it_leaves` (destination `Bureau`), et le
    fuzzing.
- **Mêmes vérifications que l'interface.** Chaque élément est écrit par la méthode qui le
  règle (`rules.set`, `scan.set`, `project.set`, `proxy.set`…) : chemins absolus, pas de
  `.bat` ni `.cmd`, variables connues, dossiers existants, adresses vérifiées. Rien n'est
  supprimé.
- **Clés SSH.** Une clé importée n'est ajoutée que si le serveur n'en a pas ; une clé
  différente de celle déjà acceptée n'est jamais remplacée (`KEY_DIFFERENT`) : le fichier ne
  peut pas faire accepter un serveur qui usurpe un hôte connu.
  - Tests : `an_imported_key_never_replaces_an_accepted_one`, test de la fusion.
- **Lecteur.** Document de 16 Mio au plus (JSON compact ; la CLI lit 64 Mio au plus),
  format et version vérifiés (`IMPORT_UNSUPPORTED`), listes et objets vérifiés avant toute
  écriture, valeurs inattendues écartées une à une (`INVALID`).
  - Test : fuzzing `damaged_documents_never_break_the_import` (60 cas à chaque
    `cargo test`, `AURO_FUZZ_CASES` pour plus) : jamais d'erreur interne.
- **Le fichier écrit.** La CLI crée un fichier neuf, jamais par-dessus un autre, lisible par
  l'utilisateur seul sous Linux et macOS (`0600`) : il contient les adresses des
  notifications (un sujet ntfy vaut un mot de passe) et celles de la bibliothèque.
  Au bureau (lot 2), seule la boîte d'enregistrement du système désigne le fichier (son
  remplacement est confirmé par elle), écrit `0600` hors de Windows, droits d'un fichier
  remplacé compris (`opened::write_settings`) ; la page ne lit qu'un fichier choisi dans le
  sélecteur (`pick_settings`, accord de l'audit C14), 64 Mio au plus. La rubrique n'existe
  pas dans la page distante (portée `admin`).
  - Test : `a_settings_file_is_read_as_utf8_and_written_for_the_user_alone` (bureau).

Risques résiduels acceptés (à revoir avec l'utilisateur) :

- un proxy importé fait passer les connexions HTTP par l'adresse du fichier. L'aperçu le
  montre avant l'import (son adresse n'y était pas : corrigé par l'audit de la phase 9,
  constat P2, complément suivant) ;
- le fichier exporté n'est pas chiffré : il est à garder comme une liste d'adresses
  personnelles.

## Complément du 2026-12-17 : audit de la phase 9 (`docs/AUDIT-PHASE9.md`)

Audit du code ajouté depuis la 0.2.5, avant la 0.3.0. Quatre constats graves et un mineur,
tous corrigés avant la publication (décisions de l'utilisateur du 2026-12-17). Chaque test
a d'abord échoué sur le code d'avant le correctif.

- **P1, une durée de conservation importée effaçait la bibliothèque.** Un fichier qui
  portait `history.keepDays` plus court que celui de la machine (ou une durée quand la
  machine garde tout) le remplaçait, et la purge suivante effaçait les entrées plus
  anciennes. Désormais écarté (`KEEP_DAYS_SHORTER`, à régler à la main) ; une durée plus
  longue reste importée (`shortens_library`).
  - Test : `an_import_never_shortens_the_library_nor_allows_plain_passwords`.
- **P2, l'aperçu ne montrait pas les valeurs.** Il ne donnait que les noms des champs
  changés : un fichier pouvait changer l'adresse du proxy, ou ranger les programmes dans le
  dossier de démarrage de Windows, sans que l'aperçu le montre. Il montre désormais,
  dans la page (`importDetails` de `model.js`) et dans la CLI (`import_details`), chaque
  champ changé avec son ancienne et sa nouvelle valeur, et pour un ajout ce qui agit sur la
  machine (adresse et mode du proxy, critères et dossier d'une règle, page et dossier d'un
  projet, adresse d'une destination). Les commandes de fin étaient déjà montrées à part.
  - Tests : `the_import_preview_shows_values` (CLI), `importDetails` (`model.test.js`),
    aperçu de la vraie page (`live.test.js`).
- **P3, l'import pouvait autoriser l'envoi en clair d'un mot de passe.** `allowPlain`
  venu du fichier remplaçait celui d'un identifiant existant, et un identifiant nouveau
  arrivait à saisir case cochée. Un import ne l'active plus jamais : l'identifiant existant
  garde sa valeur (`PLAIN_NOT_IMPORTED`), le nouveau est à saisir case décochée.
  - Test : le même que P1.
- **P4, la commande de fin se lançait sur un fichier suspect.** Elle ne se lance plus
  (`postproc::run`, après l'analyse) : la tâche finit « Suspect », la commande notée non
  lancée dans le journal du moteur.
  - Test : `a_suspect_file_completes_marked_without_the_command`.
- **P5, mémoire d'un en-tête 7z lu à distance.** Son dictionnaire LZMA n'était borné que
  par sa taille décompressée (64 Mio au plus), soit environ 130 Mio par lecture avec la
  sortie, deux lectures à la fois, pour une demande permise à un jeton de portée `add`.
  Lu avant le téléchargement, un en-tête de plus de 16 Mio décompressé n'est plus
  décompressé (`MAX_REMOTE_7Z_UNPACKED`, `ARCHIVE_AFTER_DOWNLOAD`).
  - Test : `a_huge_7z_header_waits_for_the_download`.

## Complément du 2026-12-23 : extraction des archives (phase 10, étape 3, SPEC 7.28)

Le moteur écrit désormais sur le disque ce que contient une archive venue d'ailleurs (ZIP,
7z, TAR, fichier compressé seul ; RAR seulement listé), à la demande (page, CLI, page
distante, Android) ou par une règle. Les lecteurs et leurs bornes sont ceux du contenu des
archives (complément du 2026-12-15) ; ce complément couvre l'écriture.

- **Sortie du dossier.** Rien ne s'écrit hors d'un dossier temporaire caché neuf
  (`.auro-extract-<identifiant>`, créé par le moteur), renommé à la fin sous un nom réservé
  qui ne remplace jamais rien (`claims::reserve`, numéroté s'il est pris). Chemins absolus,
  lettres de lecteur (`a:b.txt` compris), chemins UNC et `..` ne s'écrivent pas ; les liens
  symboliques et physiques non plus, jamais suivis. Les noms sont nettoyés comme ceux du
  serveur (caractères de contrôle et de sens d'écriture, noms réservés de Windows) ; deux
  entrées au même nom, ou de casse différente sur un système qui l'ignore, sont numérotées,
  jamais écrasées. Chaque fichier se crée par `create_new`.
  - Tests : `hostile_paths_and_links_are_never_written`,
    `names_are_cleaned_and_duplicates_numbered`, `windows_names_are_made_valid` ; fuzzing
    `damaged_archives_never_escape` (aucune écriture hors du dossier temporaire, aucune
    panique).
  - Essai réel (lot 6) : sources du noyau Linux 6.12 sous Windows, 62 liens non écrits et
    13 paires de noms de casse différente gardées toutes les deux (7-Zip en écrase 13).
- **Bombes.** Taux de compression de 100 (1 000 pour une entrée) au-delà de 256 Mio, et
  place libre, jugés avant l'écriture : une bombe demande une confirmation
  (`EXTRACT_CONFIRM`), qu'une règle ne donne jamais. Pendant l'écriture, plus d'octets que
  l'archive n'en annonce, ou plus que le plafond du taux, arrête l'extraction ; la place
  libre est relue au fil de l'eau. Tests : `bombs_need_a_confirmation_and_rar_is_refused`,
  `no_space_and_cancel_leave_nothing`,
  `an_archive_a_rule_cannot_extract_alone_is_refused_without_the_command`.
- **Mémoire et calcul.** LZMA et xz à 256 Mio de mémoire au plus, fenêtre zstd à 128 Mio
  (borne de `ruzstd`), BZip2 et Deflate en mémoire fixe ; dérivation de la clé AES d'un 7z
  bornée à 2^24 tours (`MAX_7Z_CYCLES`) ; 2 extractions à la fois, les suivantes attendent.
- **Tout ou rien.** CRC de chaque fichier contrôlé ; un échec, une annulation ou un arrêt
  efface le dossier temporaire et ne laisse rien sous le nom final ; l'annulation est
  respectée jusqu'au renommage. Journal `extractions` et reprise au démarrage ; banc
  `crash_extract` (à la demande, par une règle, vers un document). Tests :
  `damaged_data_leaves_nothing`, `extractions_left_by_a_crash_are_settled_at_start`.
- **Mots de passe.** Tapés à chaque fois, jamais gardés : `Password` et les clés dérivées
  s'effacent de la mémoire (`zeroize`) ; jamais dans la base, son journal, les journaux du
  moteur, une réponse, une annonce ni le corpus des clients ; la file d'attente les garde en
  mémoire seulement. Un mot de passe faux est refusé avant toute écriture
  (`EXTRACT_BAD_PASSWORD`). La CLI le demande sans écho (ou `--password-stdin`) ; sous
  Android, il n'entre pas dans l'état sauvegardé de l'écran et le champ se vide après
  l'appel. Une règle saute les fichiers chiffrés.
  - Tests : `an_encrypted_archive_is_extracted_with_its_password` (réponses, base et journal
    relus), `a_wrong_password_is_refused_before_writing`.
  - Essai réel (lot 6) : archives chiffrées par 7-Zip (liste 7z chiffrée à mot de passe
    accentué, ZIP AES-256, ZipCrypto) extraites par un moteur d'essai ; ni le bon ni le
    mauvais mot de passe dans sa base ni dans ses journaux, en UTF-8 comme en UTF-16.
- **Corbeille et suppression.** « Mettre l'archive à la corbeille » ne vient que du canal
  local (`trash` refusé à une connexion à jeton), jamais pour un fichier d'un torrent, et
  seulement après une extraction réussie ; les tests n'utilisent jamais la corbeille du
  système (`the_system_trash_is_never_used_by_tests`). Sous Android, « Supprimer l'archive
  ensuite » est définitive et dite telle. Test :
  `an_extraction_on_demand_can_send_the_archive_to_the_trash`.
- **Connexion à jeton.** Portée `control` ; seulement une archive sous le dossier des
  téléchargements, extraite à côté d'elle, sans corbeille, jamais une archive d'un document.
  Test : `a_token_extracts_only_under_the_download_folder`.
- **Programmes.** Comptés et annoncés (même liste que celle des fichiers que l'application
  refuse d'ouvrir) ; sous Windows, chaque fichier extrait reçoit la marque du Web
  (`extracted_files_carry_the_mark_of_the_web`). Une règle analyse l'archive puis le
  résultat par l'antivirus réglé avant de lancer sa commande (section 7.26).
- **Android.** Une archive copiée vers un document se lit par le document enregistré, sur
  le stockage de l'appareil seulement (fournisseur en ligne : `ARCHIVE_UNSUPPORTED`),
  s'extrait dans le dossier d'attente de l'application puis se copie à côté du document.
  Test : `an_archive_in_a_document_is_extracted_next_to_it`.
- **Journaux.** L'identifiant de l'extraction seulement, jamais un nom de fichier ni un
  chemin d'entrée.

Constats corrigés pendant l'étape :

- **Annulation ignorée pendant le vidage final** (essai du lot 4) : acceptée puis sans effet
  pendant les secondes du vidage d'un gros fichier, l'extraction allait jusqu'au nom final.
  Elle est respectée jusqu'au renommage (`extract_commit_pace` des tests).
- **Données après un flux gzip** (essai réel du lot 6, image d'OpenWrt) : l'archive entière
  était refusée. Après un membre complet (CRC et taille contrôlés), seul ce qui commence
  comme un membre se décode ; le reste est ignoré, jamais écrit, comme le font gzip et
  7-Zip ; un second membre abîmé reste refusé. Tests : `data_after_a_gzip_stream_is_ignored`
  (liste et extraction).

Risques résiduels acceptés :

- les liens ne sont jamais écrits : une arborescence qui en dépend (sources du noyau) est
  extraite sans eux, le bilan le dit ;
- deux extractions à la fois peuvent demander chacune jusqu'à 256 Mio pour LZMA : sur un
  appareil Android modeste, une archive au dictionnaire maximal peut échouer faute de
  mémoire, sans rien laisser ;
- un programme extrait est annoncé et marqué, mais l'utilisateur peut toujours le lancer
  depuis l'explorateur de fichiers ;
- ZipCrypto est un chiffrement faible ; AuroDownloader ne fait que le lire.

## Complément du 2026-12-24 : liens de la page ouverte (phase 10, étape 5, SPEC 7.30)

L'extension envoie désormais au moteur, sur un geste de l'utilisateur, le HTML de la page
ouverte et de tous ses cadres (ou le fragment d'une sélection) ; le moteur en tire les liens
et les annonce à l'application de bureau, que le relais peut lancer. Une page hostile choisit
ce HTML : ce complément couvre son chemin jusqu'à l'ajout.

- **Lecture.** Le HTML envoyé passe par le lecteur de `linkscan`, le même que pour une page
  lue par le moteur, déjà passé au fuzzing (`any_text_never_panics`,
  `markup_like_text_never_panics` : jamais de panique, liens toujours absolus, HTTP(S) ou
  magnet, noms nettoyés). Bornes : 4 Mio par document, 16 Mio et 64 documents en tout,
  10 000 liens ; titre et `User-Agent` ramenés à une ligne (300 et 512 octets). L'extension
  applique les mêmes bornes avant l'envoi, puis 20 Mio de JSON, sous la limite d'entrée du
  relais (24 Mio moins 64 Kio), qui reste la garde. Seule une page web (HTTP ou HTTPS) est
  acceptée ; un cadre sans adresse web prend celle de la page. Le moteur ne charge rien de
  ce qu'il lit : aucune requête avant l'ajout, hors tailles des fichiers (`linkscan.probe`,
  sans en-têtes de la page). Tests : `the_page_and_its_frames_are_read_in_order_without_duplicates`,
  `only_a_web_page_is_accepted`, `documents_beyond_the_limits_are_cut`,
  `title_and_user_agent_are_one_short_line` ; extension : `tests/links.test.cjs`.
- **Canal local seulement.** `linkscan.offer` (portée `add`, le relais), `linkscan.take`
  (portée `control`, l'application, jamais le relais) et le sujet `links` sont refusés à
  une connexion à jeton (`UNAUTHORIZED`) : le contenu d'une page du navigateur ne part
  jamais vers la page servie à distance. Le relais n'accepte le message que de l'extension
  (manifeste de messagerie native, section 4.5), et l'extension seulement d'une de ses
  pages, jamais d'un script de contenu. Test :
  `links_sent_by_the_extension_reach_the_listening_app_once`.
- **Mémoire seulement.** Un envoi n'est jamais écrit sur disque ni dans un journal : 5 au
  plus, oublié une fois pris ou après 10 minutes. Navigation privée : l'extension n'en note
  rien dans son stockage (badge seul ; test « un envoi d'un onglet privé est montré sur
  l'icône, jamais noté »). Test : `offers_are_taken_once_and_forgotten_when_old_or_too_many`.
- **Lancement de l'application.** Le relais ne lance que `aurodownloader` de son propre
  dossier, sans argument venu de la page, détaché du navigateur, et seulement pour le moteur
  par défaut (un moteur d'essai ne fait jamais lancer l'application réelle ; essais par
  `AURO_DESKTOP`, posé par l'utilisateur dans l'environnement du navigateur). Les tests ne
  lancent jamais rien (`Relay::with_app_opener`). Test :
  `the_relay_hands_page_links_and_opens_the_app_when_none_listens`.
- **En-têtes des fichiers ajoutés.** `Referer` calculé comme le navigateur
  (`strict-origin-when-cross-origin` : origine seule vers un autre site, rien de HTTPS vers
  HTTP, jamais l'ancre ni des identifiants) et `User-Agent` du navigateur ; jamais de
  cookies. Test : `the_referer_is_what_a_browser_would_send`. Essai réel (lot 4, Edge et
  Firefox) : le serveur d'essai, qui pose un cookie, n'en a reçu aucun ; `Referer` conforme
  pour la page, un cadre d'une autre origine et un fichier d'une autre origine.
- **Fenêtre au premier plan.** Une annonce montre la fenêtre de l'application ; elle ne
  remplace jamais une boîte occupée (l'envoi attend sa fermeture) et n'ajoute rien seule :
  l'utilisateur coche et ajoute.

Constat corrigé pendant l'étape :

- **Adresse d'une page privée notée** (essai 57 du lot 4) : un envoi depuis un onglet privé
  notait l'adresse de la page et le résultat dans le stockage de l'extension (dernier
  résultat des options), qui survit à la fenêtre privée. Il n'est plus montré que par le
  badge.

Risques résiduels acceptés :

- une page peut afficher des liens trompeurs (nom et adresse différents) : la boîte montre
  l'adresse de chaque lien, et rien ne se télécharge sans que l'utilisateur coche ;
- le `User-Agent` envoyé est celui du navigateur : il dit au serveur la même chose que le
  navigateur lui dit déjà.

## Complément du 2026-12-27 : audit de la phase 10 (`docs/AUDIT-PHASE10.md`)

Constats Q1 à Q8 de `docs/AUDIT-PHASE10.md`, corrigés. Points de sécurité qui en restent :

- **Archive jetée après l'extraction.** Elle ne va à la corbeille (ou n'est supprimée, sous
  Android) que si toutes ses entrées ont été extraites et si sa taille et sa date sont celles
  d'avant sa lecture (`extract::keep`). Tests : `extract::keep`, `scheduler::extracts`,
  `postproc::extract`, CLI.
- **Réglages venus d'ailleurs.** Une règle importée n'arrive jamais avec une mise à la corbeille
  que cette machine n'avait pas (`TRASH_DISABLED`), et l'aperçu montre l'extraction en clair.
  Sous Android, l'aperçu montre les valeurs, dont l'adresse d'un proxy ou d'une destination.
- **Coffre d'Android.** Une erreur du Keystore ne fait plus effacer la clé du coffre : les
  secrets restent en mémoire pour cette fois, et seul l'utilisateur peut repartir d'un coffre
  vide.
- **File des extractions.** 100 en attente au plus et une seule à la fois par archive
  (`EXTRACT_BUSY`) : un jeton de portée `control` ne remplit plus la mémoire du moteur.
- **Archive suspecte.** L'extraire à la main reste permis, avec une alerte ; ce qui en sort
  compte comme suspect, et l'application ne l'ouvre pas.
- **Mot de passe d'une archive 7z « sans tours ».** Sa copie est maintenant effacée de la mémoire
  comme les autres (relu dans le code, sans test propre).

Risques résiduels acceptés :

- l'extraction d'une règle reprise après un arrêt du moteur ne sait plus si l'archive a changé
  pendant cet arrêt ;
- entre le dernier contrôle de l'archive et sa mise à la corbeille, un autre programme peut
  encore la remplacer ;
- le journal ne garde que la dernière extraction de chaque archive : le résultat d'une plus
  ancienne n'est plus reconnu comme suspect.

## Complément du 2026-12-28 : lien neuf attendu du navigateur (phase 11, étape 2, SPEC 7.13 bis)

Pendant une attente demandée par l'utilisateur, un téléchargement capté par l'extension peut
remplacer l'adresse d'une tâche arrêtée.

- **Canal local seulement.** `refresh.start`, `refresh.get`, `refresh.cancel` (portée `control`)
  et `refresh.offer` (portée `add`, le relais) sont refusés à une connexion à jeton.
- **Bornes.** Une seule attente, en mémoire, commencée par l'utilisateur, 10 minutes au plus,
  annulable. Test : `a_wait_ends_by_itself_and_never_takes_a_late_link`.
- **Rien ne change avant la vérification.** L'adresse n'est prise que si elle donne la même
  taille et les octets déjà reçus (audit R1 de la phase 11, le 2026-12-30) ; sinon le fichier est ajouté à part, en pause, et l'application demande. Les secrets
  de l'ancienne adresse sont oubliés. Test :
  `the_next_link_of_the_browser_replaces_an_expired_one`.
- **Page d'origine.** Gardée en base sans ancre, nom ni mot de passe
  (`a_page_keeps_neither_anchor_nor_password`) ; jamais donnée depuis une fenêtre privée ni
  quand l'option de l'extension est coupée ; un onglet d'un autre site n'est jamais pris.

Risques résiduels acceptés :

- un autre fichier de même taille, identique dans les morceaux comparés, passerait, sauf
  empreinte fournie (SPEC 7.13) ;
- l'adresse de la page est gardée entière, paramètres compris, dans la base locale, comme celle
  du fichier.

## Complément du 2026-12-29 : adresse propre à l'application (phase 11, étape 4, SPEC 7.33)

Sous Windows, l'installateur déclare l'adresse `aurodownloader:`, que le clic d'une notification
ouvre. N'importe quelle page web peut aussi l'ouvrir, en général après une question du navigateur.

- **Elle ne fait que montrer la fenêtre.** L'effet d'un clic (un lien copié mis dans « Ajouter »,
  à confirmer) est désigné par un jeton tiré au hasard, gardé en mémoire et servi une seule fois ;
  un jeton inventé n'a pas d'effet. Test : `a_click_acts_once_and_only_for_a_known_token`.
- **Aucune option glissée.** Tout argument placé après l'adresse est ignoré, au premier lancement
  comme à la relance : une adresse mal formée, aux guillemets non échappés, ne change ni le moteur,
  ni la base, ni l'association aux liens. Test : `the_address_of_a_click_brings_nothing_else`.
- **Une autre installation garde la sienne.** La désinstallation ne retire l'adresse que si elle
  lance ce programme ; l'application ne s'en sert qu'à la même condition.

Risque résiduel accepté : une page peut faire passer la fenêtre au premier plan, ou ouvrir
l'application.

## Complément du 2026-12-30 : audit de la phase 11 (`docs/AUDIT-PHASE11.md`)

- **R3, secrets en cours de saisie sous Android.** Le mot de passe d'un site et le jeton d'une
  notification entraient dans l'état que le système garde pour recréer la fenêtre. Ils ne sont
  plus tenus que par l'écran : tourner l'appareil les efface. Essayé sur les deux appareils.
- **R4, adresse et secrets d'un lien neuf.** Les secrets vont d'abord au coffre, puis l'adresse,
  les en-têtes et la page changent en une seule transaction. Test :
  `a_refusing_vault_leaves_the_task_as_it_was`.
- **R5, dépendances.** `zbus` mis à jour ; les alertes restantes sont décrites dans le rapport.

## Complément du 2027-01-02 : mise à jour sous Android (SPEC 7.35)

- **Ce qui s'ajoute.** La permission `REQUEST_INSTALL_PACKAGES`, et une requête par jour au plus
  vers GitHub, à l'ouverture, sans modèle d'appareil ni version installée.
- **Fausse version.** Seule une adresse de la publication de ce dépôt est acceptée, et Android
  refuse un APK signé par une autre clé. L'empreinte vient du même endroit que l'adresse : elle
  protège d'un fichier abîmé, pas d'un compte GitHub compromis. La clé de signature le fait.
- **Fichier échangé entre le contrôle et l'installation.** L'APK reste dans le dossier privé de
  l'application, prêté en lecture à l'installateur.
- **Rien sans accord.** Télécharger et installer demandent chacun un geste ; Android ajoute sa
  propre demande. Une autre application ne peut pas déclencher la boîte : l'adresse d'essai
  n'est lue que par un APK de débogage.

## 5. Vérifications

- Campagne de la porte, sous Windows et sous Linux :
  - `fmt`, `clippy -D warnings`, tous les tests ;
  - licences, bureau et page ;
  - bancs `crash_resume` (300 cycles) et `crash_daemon` (150 cycles) ;
  - fuzzing long des lecteurs de requêtes de l'interface distante (5 000 cas).
- Fuzzing ordinaire, à chaque `cargo test` :
  - requêtes de l'interface distante ;
  - manifeste d'un plugin, sortie d'un plugin, cookies posés par un site (2 000 cas
    chacun).
- Essais réels :
  - interface distante depuis un vrai téléphone sur le Wi-Fi (étape 3e) ;
  - plugin d'exemple Internet Archive par la CLI, puis dans l'interface (étape 4), et de
    nouveau après les corrections C1 et C2.

## 6. Porte

Porte de la phase 6 franchie le 2026-11-12, déclarée par l'utilisateur sur ce rapport et sur
la campagne du même jour.

## Complément du 2027-01-02 : désinstallation sous Windows

Jusqu'à la 0.5.0, la case « Supprimer aussi les données » du désinstallateur n'effaçait pas les
données du moteur (base, journaux, outils, certificat de l'accès à distance et sa clé, secrets du
coffre de Windows) : l'installateur publié se prenait pour celui d'essai (SPEC 7.36). Corrigé pour
la 0.6.0. Une version antérieure désinstallée laisse donc le dossier
`%LOCALAPPDATA%\AuroDownloader`, à effacer à la main, et ses secrets dans le Gestionnaire
d'identification.
