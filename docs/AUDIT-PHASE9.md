# Audit de la phase 9 avant la publication de la version 0.3.0 (2026-12-17)

Premier point de la porte de la phase 9 (SPEC 9.3, décision de l'utilisateur du 2026-12-17).
Il porte sur le code ajouté depuis la version 0.2.5 (étiquette `v0.2.5`) jusqu'au commit
affd949 : 40 commits, environ 24 000 lignes ajoutées dans `crates`, `apps`, `ui` et
`extension`, tests compris. Ce sont les sept étapes de la phase 9 : recherche à syntaxe et
statistiques (SPEC 7.23), abonnements vidéo, notifications (7.24), contenu des archives
(7.25), analyse antivirus (7.26), export et import des réglages (7.27).

Décisions de l'utilisateur prises avant l'audit :

- périmètre : la sécurité et les risques de perte d'abord, puis un survol du reste ;
- un défaut grave (perte de données, faille, migration fausse) se corrige avant la 0.3.0,
  un défaut mineur en 0.3.1 ou au fil, au choix de l'utilisateur à la lecture de ce
  rapport ;
- rapport : ce fichier ; les constats de sécurité sont reportés dans `docs/SECURITE.md`.

Les revues de sécurité de chaque étape sont déjà écrites dans `docs/SECURITE.md`
(compléments du 2026-12-15 au 2026-12-17). Cet audit les relit avec un regard neuf, et
cherche surtout ce qu'elles n'ont pas vu.

## Méthode

- **Relecture du code** :
  - migrations 31 à 35 et `store.rs` ;
  - `store::headers::all_secret_refs`, pour les nouveaux secrets ;
  - recherche à syntaxe : `store::history::search_sql` et `search` ;
  - contenu des archives : `archive::remote` et le repérage du répertoire ZIP, ZIP64
    compris ; `Engine::list_archive` et `list_remote_archive` ;
  - analyse antivirus : `postproc` (`finish`, `run`, `scan`, `analyse`), `scan::scan` et
    `store::scan` (`wanted`, `due`, `mark_pending`, `save_task`) ;
  - au bureau : `open_file` (`scan.verdict`) ;
  - abonnements vidéo : `Scheduler::take_feed_videos`, `feed::video_title`, et les appels
    de yt-dlp ;
  - import des réglages : `rpc::settings_file` (réglages, proxy, règles, identifiants,
    clés SSH, garde-fous), la page (`importRow` de `ui/src/main.js`) et la CLI
    (`crates/cli/src/remote.rs`).
- **Vérification** : chaque constat a été vérifié dans le code. Aucun n'a encore été
  reproduit par un essai : le test de chaque correctif le reproduira d'abord.

## Synthèse

| Gravité | Nombre |
| --- | --- |
| Grave (perte de données) | 1 (P1) |
| Grave (faille des garde-fous de l'import ou de l'analyse) | 3 (P2, P3, P4) |
| Mineure | 1 (P5) ; puis 2 trouvées par l'essai de migration (P6, P7, section 4) |

Les quatre constats graves sont dans des parties récentes : l'import des réglages, écrit le
2026-12-17, et l'analyse antivirus, écrite le 2026-12-16. Ils ont la même origine : un
garde-fou pensé pour un réglage, mais pas pour un autre de même effet.

## Points vérifiés, sans défaut

- **Migrations 31 à 35.** Elles ne font qu'ajouter des colonnes ou une table : rien n'est
  réécrit ni effacé. Les durées actives d'avant restent inconnues (`NULL`), jamais
  inventées. La copie `.bak-v30` est faite avant elles (test
  `migration_31_leaves_older_durations_unknown`).
- **Nouveaux secrets.** Les jetons des destinations de notification et la clé VirusTotal
  sont comptés par `all_secret_refs` : le ramassage du démarrage ne les efface pas.
- **Recherche à syntaxe.** Toute valeur passe en paramètre SQL (`bind`), jamais dans le
  texte de la requête ; les comparaisons viennent d'une énumération. Les termes sont
  limités à 32 (`search::MAX_TERMS`).
- **Contenu d'une archive à son adresse.**
  - La lecture est bornée : 3 requêtes et 16 Mio au plus, avec `If-Range`.
  - Le répertoire ZIP64 est situé par soustraction vérifiée (`checked_sub`), jamais au-delà
    du fichier.
  - Une connexion à jeton passe par le client restreint au réseau public, avec en plus
    `check_public`, et n'envoie aucun identifiant de site (`crawl_login`).
- **Analyse antivirus, déroulement.**
  - L'état `pending` est écrit avant de lancer l'antivirus, et l'analyse se refait au
    démarrage.
  - Le chemin passé à l'antivirus est absolu : il ne peut pas être lu comme une option.
  - L'ouverture d'un fichier au bureau échoue si le verdict est inconnu : un moteur qui ne
    répond pas n'ouvre rien.
  - Defender garde sa mise en quarantaine : c'est un choix écrit dans la SPEC 7.26, pas un
    défaut.
- **Abonnements vidéo.**
  - Seul le lien http(s) d'un élément est pris, après la garde du réseau local.
  - yt-dlp reçoit l'adresse après `--` : un lien ne peut pas devenir une option.
  - Le titre de l'élément passe par `sanitize` avant de nommer le fichier.
- **Import, garde-fous déjà en place.** Commande de fin et antivirus « programme »
  désactivés, projets programmés en pause, destinations de notification désactivées, plages
  à action de fin désactivées, réglages `remote.*` et coffre jamais importés, clé SSH jamais
  remplacée. Le fuzzing des documents abîmés passe.

## 1. Graves

### P1. Une durée de conservation importée efface la bibliothèque de cette machine

- **Où** : `rpc::settings_file::import_settings`, réglage `history.keepDays` ;
  `Scheduler::purge_history`.
- **Ce qui se passe** : le fichier importé porte `history.keepDays`, par exemple 30 jours.
  Si ce réglage est vide sur cette machine (conserver tout) ou plus long, l'import le
  remplace. Au passage suivant de la purge, toutes les entrées de plus de 30 jours sont
  effacées de la bibliothèque, avec leurs tags, leurs notes et leurs empreintes. Rien ne
  les rend.
- **Ce que l'utilisateur voit** : une ligne « Remplacement — Réglage history.keepDays :
  aucun → 30 », qui ne dit pas que des entrées seront effacées. Et décocher le groupe
  « Réglages du moteur » écarterait aussi tous les autres réglages.
- **Correctif proposé** : ne jamais importer une durée plus courte que celle de cette
  machine (élément écarté, raison « à régler à la main ») ; une durée plus longue reste
  importée.

### P2. L'aperçu ne montre pas les valeurs : adresse du proxy, dossier d'une règle

- **Où** : `importRow` de `ui/src/main.js` et la ligne de `crates/cli/src/remote.rs` qui
  écrit l'aperçu ; les valeurs, elles, sont bien dans la réponse du moteur (`changes`, avec
  `from` et `to`, et `value`).
- **Ce qui se passe** : pour un « Remplacement » autre qu'un réglage simple, l'aperçu ne
  donne que les noms des champs : « Remplacement — Proxy (mode, url) », « Remplacement —
  Règle « X » (actions) ». Un « Ajout » de règle ou de projet ne montre que son nom.
  Un fichier venu d'ailleurs peut donc, sans rien montrer d'autre que ces noms :
  - envoyer toutes les connexions HTTP du moteur vers un proxy de son choix ;
  - ranger les programmes téléchargés dans le dossier de démarrage de Windows
    (`…\Start Menu\Programs\Startup`). Ce dossier existe, donc aucun avertissement de
    chemin ne s'affiche, et tout `.exe` téléchargé ensuite s'y lancerait à la connexion
    suivante.
- **Écart avec `docs/SECURITE.md`** : le risque résiduel « un proxy importé… L'aperçu le
  montre avant l'import » y est accepté, mais l'adresse du proxy n'est pas montrée.
- **Correctif proposé** : montrer les valeurs dans l'aperçu, de la page et de la CLI.
  - Pour un remplacement : chaque champ changé, ancienne → nouvelle valeur.
  - Pour un ajout : ce qui agit sur la machine, c'est-à-dire l'adresse et le mode du
    proxy, les critères et le dossier d'une règle, le dossier et la page d'un projet,
    l'adresse d'une destination.

### P3. L'import peut autoriser l'envoi en clair du mot de passe d'un site existant

- **Où** : `rpc::settings_file::import_logins`.
- **Ce qui se passe** : pour un identifiant déjà enregistré sur cette machine, l'import
  remplace `allowPlain`. Une valeur `true` venue du fichier autorise alors l'envoi du mot
  de passe local sans TLS, en FTP ou en HTTP. C'est justement ce que la SPEC 7.22 ne
  permet que sur un choix explicite, site par site. L'aperçu dit seulement
  « (allowPlain) ».
- **Pour un identifiant nouveau** : il est écarté (mot de passe à saisir), mais la boîte
  « Saisir… » s'ouvre avec la case « envoi en clair » déjà cochée.
- **Correctif proposé** : un import n'active jamais `allowPlain`. Un identifiant existant
  garde sa valeur (avertissement « envoi en clair non importé »), et la boîte « Saisir… »
  s'ouvre case décochée.

### P4. La commande de fin se lance sur un fichier jugé suspect

- **Où** : `postproc::run` : l'analyse passe d'abord, puis la commande se lance quel que
  soit le verdict.
- **Ce qui se passe** : l'application refuse d'ouvrir un fichier suspect (SPEC 7.26), mais
  la commande de fin d'une règle le reçoit quand même. Une commande comme
  `7z x {chemin}` déballerait son contenu, et un script d'installation le lancerait. La
  SPEC ne dit rien de ce cas. Le partage d'un torrent suspect, lui, est déjà arrêté
  (`torrent::after_command`).
- **Correctif proposé** : ne pas lancer la commande sur un fichier suspect. La tâche finit
  « Suspect », avec la commande notée « non lancée, fichier suspect ». Ce choix est à
  écrire dans la SPEC 7.26.

## 2. Mineure

### P5. Mémoire d'une lecture 7z à distance

- **Où** : `archive::sevenz`, `LZMA_MEMORY_KB` (256 Mio).
- **Ce qui se passe** : un en-tête 7z compressé peut annoncer un grand dictionnaire LZMA.
  La limite du décompresseur est de 256 Mio, mais le dictionnaire est aussi borné par la
  taille décompressée de l'en-tête (64 Mio au plus) : une lecture prend donc environ
  130 Mio (dictionnaire et sortie), et 2 lectures à la fois environ 260 Mio, pour une
  demande de portée `add`, permise à un jeton. Le moteur reste borné et ne plante pas.
  (Correction du 2026-12-17, à l'écriture du correctif : la première version de ce rapport
  donnait 256 Mio par lecture, sans compter la borne de la taille décompressée.)
- **Correctif possible** : réduire la limite pour un en-tête lu à distance (un en-tête 7z
  réel tient dans quelques Mio), ou la laisser telle quelle.

## 3. Décisions et suivi

Décisions de l'utilisateur du 2026-12-17, à la lecture de ce rapport, toutes selon les
correctifs proposés :

- **P1** : une durée plus courte que celle de la machine n'est jamais importée
  (`KEEP_DAYS_SHORTER`, à régler à la main) ; une durée plus longue l'est.
- **P2** : l'aperçu de la page et de la CLI montre les valeurs (pas de choix à faire).
- **P3** : un import n'active jamais `allowPlain` (`PLAIN_NOT_IMPORTED`), et la boîte
  « Saisir… » s'ouvre case décochée.
- **P4** : la commande de fin n'est pas lancée sur un fichier suspect ; la tâche finit
  « Suspect ».
- **P5** : limité maintenant : 16 Mio pour un en-tête 7z lu à distance (taille
  décompressée, qui borne aussi le dictionnaire LZMA) ; au-delà, « visible après le
  téléchargement ».

Choix écrits dans la SPEC (7.25 pour P5, 7.26 pour P4, 7.27 pour P1 à P3). Les correctifs
se font en un lot, chacun avec un test qui reproduit d'abord le défaut, puis passent les
bancs de la porte.

Suivi (lot des correctifs, 2026-12-17) : chaque test ci-dessous a d'abord échoué sur le
code d'avant, puis passé avec le correctif.

| Constat | Correctif | Test |
| --- | --- | --- |
| P1 | `rpc::settings_file::import_settings` et `shortens_library` : `skip` `KEEP_DAYS_SHORTER` | `an_import_never_shortens_the_library_nor_allows_plain_passwords` ; l'aller-retour entre deux moteurs l'attend aussi |
| P2 | `importDetails`, `detailValue`, `IMPORT_FIELD_LABELS` de `ui/src/model.js`, liste sous chaque ligne d'`importRow` ; `import_details` de `crates/cli/src/remote.rs` | `importDetails` de `model.test.js`, aperçu de `live.test.js`, `the_import_preview_shows_values` |
| P3 | `import_logins` : `allowPlain` jamais activé, avertissement `PLAIN_NOT_IMPORTED`, `toEnter` case décochée | le même que P1 |
| P4 | `postproc::run` : commande non lancée après un verdict suspect | `a_suspect_file_completes_marked_without_the_command` |
| P5 | `archive::MAX_REMOTE_7Z_UNPACKED` (16 Mio), `sevenz::Packed::fits`, avant toute requête de l'en-tête et dans la lecture d'un fichier entier | `a_huge_7z_header_waits_for_the_download` |

Documents : guide (« Par prudence » de l'import, aperçu, antivirus) en français et en
anglais, schéma de `settings.import` (raison et avertissement nouveaux), `docs/SECURITE.md`
(complément du 2026-12-17). Commit : 1f7c21a (CI verte).

## 4. Bancs et migration de la porte (2026-12-17)

### Bancs longs, sur le commit 1f7c21a

| | Windows | Linux (WSL) |
| --- | --- | --- |
| Licences (moteur, bureau, plugins) | vertes | — |
| Fuzzing de l'interface distante, 5 000 cas | vert | — |
| `aurod`, 150 cycles | vert (63 fichiers vérifiés) | vert |
| Copies de sites, 150 cycles | vert (22 copies identiques à leur référence) | vert |
| Vidéos, 150 cycles | vert (90 vidéos) | vert |
| Torrents, 150 cycles | vert (195 torrents) | vert |
| Copie vers un document, 150 cycles | vert (82 documents) | vert (84) |
| Reprise, 1 000 cycles sur 1 Gio | vert : 825 arrêts brutaux, 802 reprises, 178 fichiers vérifiés | vert : 791 arrêts brutaux, 770 reprises, 209 fichiers vérifiés |
| Fuzzing de l'import des réglages, 1 000 cas | rouge, défaut du test (ci-dessous) | — |

Le fuzzing de l'import, en version longue pour la première fois, a paniqué dans le test et
non dans le moteur : quand un dommage précédent avait remplacé le premier élément d'une
liste par un booléen, le test y écrivait un champ (`first[champ] = …`), ce que `serde_json`
refuse par une panique. Les 60 cas de chaque `cargo test` n'y tombaient pas. Test corrigé
(l'élément qui n'est pas un objet est remplacé), puis relancé en version longue sous
Windows et Linux : 3 000 cas chacun, verts, avec les correctifs P6 et P7 ci-dessous.

### Migration d'une base 0.2.5

Essai sous WSL (`~/mig025`, sockets d'essai, jamais la base réelle) : la 0.2.5, compilée à
son étiquette, fabrique une base (téléchargements, dont un ZIP, tâches en pause, à cookie,
en échec, torrent, copie de site, projet, flux lu, tags et note, règle, identifiants, jeton,
plage horaire, limite, réglage) ; le moteur actuel en migre une copie.

- Contenu d'avant intact, table par table (colonnes communes, multiensemble des lignes) ;
  intégrité et clés étrangères bonnes ; migrations 1 à 30 avant, 1 à 35 après ; copie
  `.bak-v30` faite avant.
- Bibliothèque : adresses, déjà téléchargé, reprise d'une tâche d'avant avec son SHA-256,
  tags et note, introuvable puis retrouvé, projet et flux d'avant.
- Nouveautés de la phase 9 sur la base migrée : recherche à syntaxe, statistiques (durées
  d'avant inconnues), contenu du ZIP d'une tâche d'avant (programme signalé), antivirus
  « programme » sain puis suspect et verdict dans la bibliothèque, destination de
  notification, pause d'un projet d'avant, export sans aucun secret et aperçu de l'import.
- La 0.2.5 refuse la base migrée ; la base migrée et la base d'origine restent inchangées
  (empreintes MD5 comparées).

Deux vérifications du script étaient fausses, pas le moteur : `tag:avant` cherché après
que l'essai avait remplacé ces tags, et le contenu d'une archive à son adresse sur un
serveur sans plages (`python3 -m http.server`), qui répond « visible après le
téléchargement », comme prévu (SPEC 7.25). L'essai a montré deux défauts mineurs, corrigés
avant la 0.3.0 (décisions de l'utilisateur du 2026-12-17) :

#### P6. L'import de la bibliothèque confond les copies d'un même fichier

- **Où** : `store::history::matching`.
- **Ce qui se passait** : une entrée importée se retrouvait par son SHA-256, la plus récente
  d'abord. Avec plusieurs copies d'un même fichier (doublons, F-46 : ici l'élément d'un
  flux qui pointait vers un fichier déjà téléchargé, même contenu et même adresse), les tags
  et la note d'une copie allaient sur une autre, et l'aperçu d'un aller-retour sur la même
  machine annonçait un remplacement. Aucune perte : les tags s'ajoutent, une note ne
  remplace jamais une note existante.
- **Correctif** : l'export porte le nom de l'entrée (champ facultatif `name` ; un ancien
  fichier se lit toujours) ; l'import cherche l'empreinte avec l'adresse et le nom, puis
  avec l'adresse, puis avec le nom, puis l'empreinte seule, puis l'adresse (avec le nom
  d'abord).
- **Tests** : `annotated_entries_and_their_match_by_sha256_then_address`,
  `copies_of_one_file_keep_their_own_tags` ; tous deux ont échoué avec l'ancien
  appariement.

#### P7. La CLI panique sur une sortie fermée

- **Où** : `crates/cli/src/main.rs` ; déjà dans la 0.2.5.
- **Ce qui se passait** : `auro history | head` finissait par une panique « failed printing
  to stdout: Broken pipe ».
- **Correctif** : un crochet de panique reconnaît seulement l'écriture sur une sortie fermée
  (`EPIPE` sous Unix, `ERROR_BROKEN_PIPE` et `ERROR_NO_DATA` sous Windows) et quitte sans
  message, code 141 (celui d'un outil Unix arrêté par `SIGPIPE`) ; un disque plein derrière
  `>` ou toute autre panique garde son message.
- **Tests** : `only_a_closed_output_is_quiet`, `a_closed_output_stops_quietly` (`auro
  archive` d'un ZIP de 5 000 entrées, lu 100 octets) ; le second a échoué sans le crochet
  (code 101, « os error 109 »).

Après P6 et P7 (2026-12-18) : lots verts sous Windows et Linux (bancs de reprise et
d'`aurod`, bureau), fuzzing de l'import à 3 000 cas, et essai de migration refait avec le
code corrigé et le script corrigé : 0 échec ; la CLI de la 0.2.5 y panique encore sur
`| head`, plus la CLI actuelle ; l'aperçu de l'import sur la même machine n'annonce plus
aucun changement.

Commit : 7997bc3 (CI verte). Porte de la phase 9 franchie le 2026-12-18, déclarée par
l'utilisateur ; suite : publication de la 0.3.0.
