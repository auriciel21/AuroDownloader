# Audit de la phase 11 avant la publication de la version 0.5.0 (2026-12-30)

Premier point de la porte de la phase 11 (SPEC 9.3). Il porte sur le code ajouté depuis la
version 0.4.0 (étiquette `v0.4.0`) jusqu'au commit 67cb2c2 : 22 commits, environ 9 300 lignes
ajoutées dans `crates`, `apps`, `ui` et `extension`, tests compris. Ce sont les cinq premières
étapes de la phase 11 : fiabilité, lien neuf attendu du navigateur (SPEC 7.13 bis),
compléments d'Android (4.4), rangement selon l'âge (7.33), lecteur d'écran.

Règles reprises de l'audit de la phase 10 :

- périmètre : la sécurité et les risques de perte d'abord, puis un survol du reste ;
- un défaut grave (perte de données, faille, migration fausse) se corrige avant la 0.5.0, un
  défaut mineur au choix de l'utilisateur, à la lecture de ce rapport ;
- rien n'est corrigé avant ses décisions ; les constats de sécurité seront ensuite reportés
  dans `docs/SECURITE.md`.

## Méthode

- **Relecture du code** :
  - migrations 39 et 40 ;
  - rangement : `scheduler::tidy`, `store::tidy`, `moves`, `claims`, `recycle`, règles et import ;
  - lien neuf : `scheduler::refresh`, `CheckSource`, `TakeLink` et `replace_url` du planificateur,
    relais, `originPage` et `likelyTabs` de l'extension, bande et questions de la page ;
  - protocole : portées, champs réservés au canal local, notifications ;
  - bureau : `bridge.rs`, `notice.rs`, `toast.rs`, `opened.rs`, `hooks.nsh` ;
  - Android : `AuroApp.kt`, `ShareActivity.kt`, `Links.kt`, `Metalink.kt`, VirusTotal.
- **Survol seulement** : mise en page des écrans Android, affichage de la CLI, annonces du
  lecteur d'écran (essayées avec NVDA et Orca à l'étape 5).
- **Dépendances** : les trois `Cargo.lock` comparés à la base OSV le 2026-12-30.
- **Vérification** : R1 reproduit sur un moteur d'essai, par la CLI et par le relais du
  navigateur. R6, signalé par le banc `crash_tidy` de la CI n° 220, reproduit sur un moteur
  d'essai et par un test direct de la reprise. R2 à R4 constatés dans le code, pas reproduits :
  le test de chaque correctif le fera d'abord.

## Synthèse

| Gravité | Nombre |
| --- | --- |
| Grave (fichier abîmé sans alerte) | 1 (R1) |
| Grave, mais rare (la base désigne le fichier d'un autre téléchargement) | 1 (R6) |
| Mineure | 4 (R2 à R5) |

R1 existe **dans toutes les versions publiées** pour une adresse donnée à la main (« Actualiser
l'adresse », SPEC 7.13). Le lien neuf pris au navigateur, qui n'est pas encore publié, le rend plus
facile à rencontrer. R3 est aussi dans la 0.4.0 (Android). R6 vient du rangement, pas encore publié ;
la même faiblesse se lit dans « Déplacer/Renommer », qui l'est.

## Points vérifiés, sans défaut

- **Migrations 39 et 40.** Elles n'ajoutent que des colonnes, une table et des index.
- **Rangement.** Journal écrit avant de toucher au disque, nom réservé, jamais d'écrasement,
  original effacé seulement s'il n'a pas changé ; reprise de chaque étape au démarrage, sauf le cas
  de R6.
- **Fichiers protégés.** Changé, déplacé, devenu lien ou dossier, employé par une tâche, suspect :
  jamais touché. Sous Windows, la corbeille ne fait que recycler, jamais d'effacement définitif.
- **Import des réglages.** Il n'active jamais le rangement (`AGE_NOT_IMPORTED`).
- **Connexions à jeton.** `refresh.*` leur est refusé ; les chemins du rangement leur sont cachés.
- **Lien neuf.** Une seule attente, 10 minutes, demandée par l'utilisateur. Page d'origine sans
  ancre, nom ni mot de passe ; rien depuis une fenêtre privée ; jamais l'onglet d'un autre site.
- **Notifications.** Jamais de chemin. L'adresse `aurodownloader:` ne fait que montrer la fenêtre.
- **Page.** Noms, règles et adresses écrits en texte, jamais en HTML.
- **Android.** Un lien partagé pour analyse ne télécharge rien avant « Ajouter ». La clé
  VirusTotal va au coffre et n'entre pas dans l'état gardé par Android ; seule l'empreinte part.

## 1. Graves

### R1. Un lien neuf vers un autre fichier de même taille abîme le téléchargement sans rien dire

- **Où** : `offer_refresh` (`scheduler/refresh.rs`), `CheckSource` et `replace_url`
  (`scheduler.rs`), donc aussi « Actualiser l'adresse » et `auro refresh`.
- **Ce qui se passe** : la nouvelle adresse est acceptée si elle annonce la même taille. Le moteur
  garde les octets déjà reçus et prend la suite dans le nouveau fichier. Les validateurs
  (`ETag`, date) sont ceux de la nouvelle adresse : `If-Range` ne voit rien.
- **Cas ordinaire** : une archive en plusieurs volumes. `part1.rar` et `part2.rar` ont en général
  exactement la même taille, et se trouvent sur la même page.
- **Reproduit** (deux fichiers de 24 Mio, arrêt en cours de route) :

  | Chemin | Résultat | Blocs du bon fichier | Blocs de l'autre |
  | --- | --- | --- | --- |
  | Adresse donnée à la main (`auro refresh <id> <adresse>`) | « terminé », aucune alerte | 2 288 | 3 856 |
  | Lien pris par le relais du navigateur | « Lien neuf pris », puis « terminé » | 2 032 | 4 112 |

- **Effet** : le fichier fini n'est ni l'un ni l'autre, et son SHA-256 faux entre dans la
  bibliothèque. Seule une empreinte fournie l'aurait montré.
- **Écart avec la SPEC** : aucun ; c'est une limite écrite (7.13, « à titre provisoire », et
  7.13 bis, « à revoir avant la porte »). La capture automatique la rend trop risquée.
- **Correctif proposé** : comparer à la nouvelle adresse quelques morceaux déjà écrits sur le
  disque, comme pour un miroir (SPEC 7.7), dont le début du fichier s'il est reçu.
  - Différents : même suite qu'une autre taille. Lien du navigateur : fichier ajouté à part, en
    pause, et question posée, avec un texte qui dit « même taille, contenu différent ». Adresse
    donnée à la main : refus `SOURCE_MISMATCH`.
  - Rien de reçu encore : rien à comparer, et rien à mélanger. Au pire, c'est l'autre fichier,
    entier.
  - Nouvelle adresse sans plages : inchangé, le téléchargement repart du début.
- **Limite qui restera** : deux fichiers identiques dans les morceaux comparés, mais différents
  ailleurs.

### R6. Après un arrêt brutal, un rangement peut faire désigner le fichier d'un autre téléchargement

- **Où** : `recover` (`scheduler/tidy.rs`) et `reserved_names` (`store/tasks.rs`) ; par lecture,
  `moves::recover` (« Déplacer/Renommer »).
- **Ce qui se passe** : le fichier est renommé vers le dossier d'archives, puis la base est mise à
  jour. Entre les deux, son ancien nom est libre sur le disque, et rien ne le réserve : les noms des
  tâches terminées ne comptent pas. Si un autre téléchargement prend ce nom et finit, puis que le
  moteur est tué avant la mise à jour, la reprise voit un fichier à l'ancienne place et conclut que
  « le fichier n'a pas bougé ».
- **Trouvé par** : `killed_engine_never_loses_a_file_it_tidies`, CI n° 220 (Windows). Ce n'est donc
  pas un test instable. 15 passages locaux du banc n'ont pas suffi à le revoir.
- **Reproduit** en rejouant l'enchaînement (A et B, tous deux `film.mov`) :

  | Moment | Disque | Base |
  | --- | --- | --- |
  | Après l'arrêt brutal | `Archives/film.mov` = A, `film.mov` = B | A en cours de rangement, à `film.mov` |
  | Après le redémarrage | inchangé | A **à `film.mov`, le fichier de B** |
  | Passage suivant | `Archives/film (1).mov` = B | A « introuvable » |

- **Effet** : aucun fichier détruit par le rangement, et « Le retrouver… » retrouve A. Mais tant que
  A désigne le fichier de B, supprimer A avec son fichier peut effacer celui de B.
- **Fréquence** : très faible. La fenêtre est de quelques millisecondes, et il faut le même nom et un
  arrêt brutal ; le banc l'élargit exprès.
- **Correctif proposé** :
  - tant que la base n'a pas suivi le fichier, son ancien nom reste réservé, pour le rangement comme
    pour « Déplacer/Renommer » ;
  - à la reprise d'un renommage, le fichier reconnu à sa destination (taille et date) suffit, quoi
    qu'il y ait à l'ancienne place ;
  - tests : les deux reprises avec un nom repris, et l'enchaînement ci-dessus.

## 2. Mineures

### R2. Un nombre de jours augmenté pendant un passage n'est pas pris en compte

- **Où** : `tidy_launch` (`scheduler/tidy.rs`).
- **Ce qui se passe** : un passage dresse sa liste (200 fichiers au plus), puis agit fichier par
  fichier. Avant chacun, il relit la règle, mais pas l'âge. Si l'utilisateur passe de 30 à 90
  jours pendant de longues copies, les fichiers restants partent quand même. La SPEC 7.33 dit
  qu'un nombre de jours modifié vaut pour les fichiers déjà notés.
- **Effet** : fichiers déplacés ou mis à la corbeille trop tôt, récupérables.
- **Correctif proposé** : revérifier l'âge juste avant d'agir.

### R3. Android : un mot de passe en cours de saisie entre dans l'état gardé par le système

- **Où** : `password` des identifiants d'un site et `token` d'une destination de notification,
  dans `ui/Accounts.kt` (`rememberSaveable`).
- **Ce qui se passe** : Android garde cet état hors de l'application pour refaire l'écran. La clé
  VirusTotal, écrite plus tard, l'évite exprès ; ces deux champs, plus anciens, non.
- **Effet** : le secret quitte la mémoire de l'application avant d'être au coffre. Une autre
  application ne peut pas le lire.
- **Correctif proposé** : `remember` à la place. En contrepartie, un mot de passe tapé mais pas
  enregistré est à retaper si l'écran tourne.

### R4. Prise d'un lien neuf en deux temps

- **Où** : `Command::TakeLink` (`scheduler.rs`).
- **Ce qui se passe** : l'adresse est remplacée, puis les en-têtes. Si le coffre refuse les
  cookies, l'attente est annoncée arrêtée et le lien est ajouté à part, alors que la tâche a déjà
  changé d'adresse.
- **Effet** : un doublon et une tâche arrêtée avec le lien neuf sans ses cookies. Rien n'est perdu.
- **Correctif proposé** : ranger les secrets d'abord, puis remplacer adresse, en-têtes et page
  dans une seule transaction.

### R5. Alertes publiques sur des dépendances

| Dépendance | Alerte | Portée ici | Proposition |
| --- | --- | --- | --- |
| `zbus` 6.9.0 et 5.19.1, `zvariant` 5.15.1 | RUSTSEC-2026-0740 et 0741 (2026-12-29) : un message D-Bus peut couper la liaison ou remplir la mémoire | Linux seulement ; il faut un autre programme de la même session | monter à 6.11.0, 5.19.2 et 5.15.2, versions compatibles |
| `ringbuf` 0.4.8, par `librqbit-utp` | RUSTSEC-2026-0293 : double libération si la destruction d'un élément échoue | non atteignable : la file ne contient que des octets, qui n'ont pas de destruction | rien ; corrigé en 0.5.2, que `librqbit-utp` ne prend pas encore |
| `chrono`, `zvariant`, `zvariant_derive`, `zbus_names` | plus maintenus, sans faille signalée | par `librqbit-dht` et `zbus` 5 (Tauri) | attendre ces bibliothèques |

Aucune alerte pour les plugins (`plugins/Cargo.lock`).

## 3. Limites relevées, sans correctif proposé

- **Horloge fausse.** Un appareil sans horloge gardée, ou une horloge qui saute en avant, peut
  rendre des fichiers « assez vieux » tout de suite. Déplacement et corbeille se défont.
- **Dossier d'archives sur un volume non monté** (Linux) : le dossier absolu manquant est créé sur
  le disque local, et les fichiers y vont, entiers.
- **Volume FAT et heure d'été** : une date décalée d'une heure fait croire à un fichier modifié ;
  il reste en place.
- **Commentaire de `recycle.rs`** : il décrit un appel de Windows que la version actuelle de
  `trash` n'emploie plus ; à corriger avec le reste.

## 4. Décisions et suivi

Décision de l'utilisateur du 2026-12-30 : R1 à R6 corrigés comme proposé.

| | Correctif | Test |
| --- | --- | --- |
| R1 | `mirrors::matches_part` : jusqu'à trois morceaux déjà reçus comparés à la nouvelle adresse ; texte « même taille, mais un contenu différent » (page et CLI) | `another_file_of_the_same_size_is_never_mixed_in`, `disk_samples_prefer_telling_blocks` ; page : `live.test.js` |
| R2 | âge revérifié juste avant d'agir (`tidy_launch`) | `more_days_during_a_pass_spare_the_files_still_queued` |
| R3 | `remember` à la place de `rememberSaveable` pour le mot de passe et le jeton | compilation, lecture, puis essai réel (section 5) |
| R4 | secrets d'abord, puis adresse, en-têtes et page en une transaction (`tasks::replace_url`) | `a_refusing_vault_leaves_the_task_as_it_was` |
| R5 | `zbus` 6.11.0 et 5.19.2, `zvariant` 5.15.2 ; `ringbuf` et `chrono` inchangés | licences, compilation sous Linux |
| R6 | ancien nom réservé tant que la base n'a pas suivi ; reprise d'après la destination | `a_name_taken_again_before_a_stop_is_not_the_tidied_file`, `the_old_name_stays_reserved_until_the_base_follows`, `a_name_taken_again_is_not_the_moved_file`, `the_old_name_is_reserved_until_the_end` |

Les tests de R1, R2 et R6 échouaient sur le code d'avant ; celui de R4, en remettant l'ancien ordre
d'écriture. Le commentaire de `recycle.rs` est
corrigé aussi.

## 5. Bancs et migration de la porte

### Bancs longs, sur le commit 0644f2a (2026-12-30)

| | Windows | Linux (WSL) |
| --- | --- | --- |
| Licences (moteur, bureau, plugins) | vertes | — |
| Reprise, 1 000 cycles sur 1 Gio | vert : 841 arrêts brutaux, 819 reprises, 160 fichiers vérifiés | vert : 814 arrêts brutaux, 793 reprises, 187 fichiers vérifiés |
| `aurod`, 150 cycles | vert (65 fichiers vérifiés) | vert (87) |
| Rangement selon l'âge, par renommage puis par copie, 150 arrêts chacun | vert | vert |
| Extractions vers un dossier, 150 cycles | vert (189 résultats vérifiés) | vert (184) |
| Extractions vers des documents, 150 cycles | vert (136 résultats) | vert (127) |
| Extractions par une règle, corbeille d'essai, 150 cycles | vert (164 tâches) | vert (168) |
| Copie vers un document, 150 cycles | vert (60 documents) | vert (74) |
| Copies de sites, 150 cycles | vert (22 copies identiques à leur référence) | vert (21) |
| Vidéos, 150 cycles | vert (77 vidéos) | vert (103) |
| Torrents, 150 cycles | vert (62 torrents) | vert (66) |
| Fuzzing de l'interface distante, 5 000 cas | vert | vert |
| Fuzzing de l'import des réglages, 3 000 cas | vert | vert |

Aucun fichier abîmé, aucun résultat partiel. Les arrêts tombent au hasard : aucun n'est tombé,
sur aucun des deux systèmes, entre la réservation du nom d'une extraction et son renommage. Entre
le renommage d'un fichier téléchargé et l'enregistrement de sa fin : aucun sous Windows, 4 sous
Linux (bancs de reprise et d'`aurod`) ; pour les torrents, aucun sous Windows, 3 sous Linux.

CI n° 222 verte sur le même commit, tests instrumentés d'Android 8.0, 10, 13 et 14 compris ; le
travail Windows, rouge au n° 220 à cause de R6, passe.

### Migration d'une base 0.4.0 (2026-12-30)

Essai sous WSL (`~/mig040`, sockets et corbeille d'essai, jamais la base réelle) : la 0.4.0,
compilée à son étiquette, fabrique une base (téléchargements, dont quatre ZIP, l'un chiffré,
l'un déjà extrait ; tâche commencée puis mise en pause, tâches en pause, à cookie, en échec ;
torrent, copie de site, projet, flux lu puis mis en pause, tags et note, verdict de l'antivirus,
destination de notification, règle, identifiants, jeton, plage horaire, limite, réglages) ; le
moteur actuel en migre une copie.

- Contenu d'avant intact, table par table (colonnes communes, multiensemble des lignes) ;
  intégrité et clés étrangères bonnes ; migrations 1 à 38 avant, 1 à 40 après ; copie
  `.bak-v38` faite avant.
- Tâche commencée par la 0.4.0 : un autre fichier de même taille est refusé (R1), le même
  fichier à une autre adresse est accepté, et le téléchargement finit octet pour octet.
- Rangement selon l'âge (jours raccourcis) : rien avant l'âge ; un fichier déplacé, intact, un
  autre mis à la corbeille d'essai, un troisième gardé par `auro tidy keep` ; les fichiers
  d'avant ne sont jamais rangés ; pages d'origine d'avant inconnues.
- Bibliothèque, projets, flux, extraction, recherche, statistiques, antivirus, notifications,
  export et import essayés de nouveau sur la base migrée ; un export fait par la 0.4.0 se lit,
  sans rien à changer.
- La 0.4.0 refuse la base migrée (« la base est en version 40, plus récente que la version
  38 ») ; la base migrée et la base d'origine restent inchangées (empreintes MD5).

Aucun défaut du moteur. Un contrôle du script était faux au premier passage : `auro extract
--list` ne montre que les extractions en cours. Hors de cet essai : la base de l'application
Android (essayée ci-dessous), et la page d'origine donnée par l'extension.

### Essais réels sur la tablette et le téléphone (2026-12-30)

Tablette (Android 15) et téléphone (Android 17), faits avec l'utilisateur : application d'essai
à identifiant distinct (« Auro Essai », dossier à part), à côté de la sienne ; la 0.4.0, puis le
code du commit 6933f84 installé par-dessus ; fichiers servis par le PC. Bases relevées avant et
après, fichiers des appareils comparés aux originaux par leur SHA-256.

| Essai | Tablette | Téléphone |
| --- | --- | --- |
| Mise à jour de la 0.4.0, base de 38 à 40 : contenu identique table par table, copie `.bak-v38`, mot de passe d'un site relu du coffre, tag, note, projet | conforme | conforme |
| Téléchargement mis en pause par la 0.4.0, repris et fini après la mise à jour, avec un miroir | conforme | conforme |
| Miroir de même taille mais au contenu différent refusé, bon miroir accepté | conforme | conforme |
| Écran tourné pendant la saisie d'un mot de passe de site, puis d'un jeton de notification (R3) : secret effacé, autres champs gardés | conforme | conforme |
| Metalink, analyse de liens, extraction d'un ZIP | conforme | conforme |

Les écrans d'Android ajoutés en phase 11 avaient été essayés le 2026-12-28, carte SD et TalkBack
compris (SPEC §4.4) ; ils n'ont pas été refaits en entier.

### Suite

Porte de la phase 11 franchie le 2026-12-30, déclarée par l'utilisateur.
Version 0.5.0 publiée le même jour (`docs/PUBLICATION.md`, section 6 quaterdecies).
