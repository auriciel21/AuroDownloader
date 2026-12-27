# Audit de la phase 10 avant la publication de la version 0.4.0 (2026-12-27)

Premier point de la porte de la phase 10 (SPEC 9.3). Il porte sur le code ajouté depuis la
version 0.3.0 (étiquette `v0.3.0`) jusqu'au commit dd5ab28 : 84 commits, environ 29 600
lignes ajoutées dans `crates`, `apps`, `ui` et `extension`, tests compris. Ce sont les sept
étapes de la phase 10 : bibliothèque, projets, comptes et import des réglages sous Android
(SPEC 4.4), extraction des archives (7.28), listes de lecture et « déjà téléchargé » (7.29),
liens de la page ouverte (7.30), image Docker et navigation privée de l'extension (7.31),
entretien et durée de partage (7.32). Une partie est déjà publiée : les étapes 1 et 2 dans
la 0.3.1 et la 0.3.2.

Règles reprises de l'audit de la phase 9 :

- périmètre : la sécurité et les risques de perte d'abord, puis un survol du reste ;
- un défaut grave (perte de données, faille, migration fausse) se corrige avant la 0.4.0,
  un défaut mineur au choix de l'utilisateur, à la lecture de ce rapport ;
- rien n'est corrigé avant ses décisions ; les constats de sécurité seront ensuite reportés
  dans `docs/SECURITE.md`.

## Méthode

- **Relecture du code** :
  - migrations 36 à 38 ;
  - extraction : `extract` (ZIP, TAR, 7z), `archive::crypto`, `scheduler::extracts`,
    `store::extractions`, `postproc`, `recycle`, `export::tree`, `claims::reserve` ;
  - liens de la page : `linkscan::offer`, méthodes `linkscan.offer` et `linkscan.take`,
    relais (`links`, lancement de l'application), pont du bureau, `links.js` et
    `background.js` de l'extension ;
  - listes de lecture : `media::extract`, `history.known`, `checkDuplicate` ;
  - import des réglages : différences de `rpc::settings_file`, aperçus de la page, de la CLI
    et d'Android ;
  - Android : `VaultKey.kt`, `AuroApp.kt`, `Accounts.kt`, `Projects.kt`, `Extraction.kt`,
    `Extract.kt`, `crates/android` ;
  - durée de partage, « Retélécharger », image Docker (`docker.yml`, `packaging/docker`).
- **Survol seulement** : mise en page des autres écrans Android (`Screens.kt`, `Library.kt`,
  `Projects.kt`), affichage de la CLI, et code interne des dépendances mises à jour (leurs
  alertes publiques ont été vérifiées dans la base OSV).
- **Vérification** : chaque constat a été vérifié dans le code. Q1 a aussi été reproduit par
  un essai de la CLI, avec une corbeille d'essai. Les autres n'ont pas encore été
  reproduits : le test de chaque correctif le fera d'abord.

## Synthèse

| Gravité | Nombre |
| --- | --- |
| Grave (perte de données) | 2 (Q1, Q2) |
| Grave (garde-fous de l'import des réglages) | 2 (Q3, Q4) |
| Mineure | 4 (Q5 à Q8) |

Q1, Q3, Q5, Q6, Q7 et Q8 viennent de l'extraction, qui n'est dans aucune version publiée. **Q2 et
Q4 sont déjà dans la 0.3.2 pour Android.**

## Points vérifiés, sans défaut

- **Migrations 36 à 38.** Elles n'ajoutent qu'une table et des colonnes : rien n'est réécrit
  ni effacé.
- **Écriture d'une extraction.** Dossier temporaire sur le même volume, rien n'est remplacé,
  tailles et CRC contrôlés, octets vidés sur disque avant le nom final, nom réservé et étape
  notée dans la même transaction, reprise au démarrage. Un lien ou un chemin qui sort du
  dossier n'est jamais écrit.
- **Archives hostiles.** Mémoire du décompresseur, codeurs, niveaux d'en-têtes et tours du
  mot de passe 7z sont bornés ; aucun codeur ni flux n'est lu deux fois.
- **Connexions à jeton.** La corbeille leur est refusée (deux contrôles), comme les documents
  Android et les archives hors du dossier des téléchargements. `linkscan.offer`,
  `linkscan.take` et l'abonnement `links` le sont aussi.
- **Règles.** Une archive suspecte n'est ni extraite, ni mise à la corbeille, ni donnée à la
  commande ; un fichier d'un torrent ne va jamais à la corbeille.
- **Liens de la page ouverte.** Gardés en mémoire (5 envois, 10 minutes), jamais écrits ni
  journalisés, sans cookies. Le relais lance l'application sans aucun argument venu de la
  page, et pour le moteur par défaut seulement. La page affiche tout en texte, jamais en HTML.
- **Navigation privée.** Adresses, archives et résultats d'une fenêtre privée ne sont pas
  écrits sur le disque par l'extension, et ne se montrent que dans une fenêtre privée.
- **Listes de lecture.** L'adresse passe à yt-dlp après `--` ; 200 vidéos au plus ; titres et
  dossier nettoyés ; seules des pages http(s) sont prises.
- **Projets sous Android.** Ce que l'éditeur ne montre pas est gardé quand un projet est
  modifié.
- **Image Docker.** Étiquette vérifiée, actions épinglées, couches envoyées comparées à
  l'image essayée, version jamais remplacée, secrets donnés à la seule étape de connexion.

## 1. Graves

### Q1. L'archive part à la corbeille même si une partie n'a pas été extraite

- **Où** : `scheduler::extracts` (`staged`, `copied`), fin de `postproc::run`,
  `extract_local` de `crates/cli/src/main.rs`.
- **Ce qui se passe** : une extraction réussit même quand des entrées ont été laissées :
  chemin dangereux ou lien, fichier chiffré sans mot de passe, méthode non prise en charge.
  L'option « Mettre l'archive à la corbeille ensuite » s'applique quand même, alors que
  l'archive garde le seul exemplaire de ces fichiers.
- **Reproduit** : un ZIP de trois entrées, dont un chemin `../` et un lien. `auro extract
  --trash` écrit un fichier, annonce « 2 chemin(s) dangereux ou lien(s) non écrit(s) », puis
  « Archive mise à la corbeille ».
- **Effet** : sous Windows et Linux, l'archive se reprend dans la corbeille, mais avec une
  règle rien n'attire l'attention. **Sous Android, elle est effacée pour de bon.**
- **Correctif proposé** : garder l'archive dès qu'une entrée a été laissée, et le dire dans
  le résultat (« Archive gardée : 2 entrées non extraites »). À écrire dans la SPEC 7.28, qui
  dit seulement « après une extraction réussie ».

### Q2. Android : une erreur passagère du Keystore efface les mots de passe enregistrés

- **Où** : `VaultKey.load`, dans `engine/VaultKey.kt` ; `secrets::file::open_or_set_aside`.
- **Ce qui se passe** : l'application prend toute `UnrecoverableKeyException` pour une clé
  perdue. Elle efface alors la clé du Keystore, en crée une neuve et remplace `vault.key`. Or
  Android lève cette même exception pour toute erreur de son service de clés autre que « clé
  absente » (`AndroidKeyStoreProvider`, sources d'Android 10 et 15), erreurs passagères
  comprises.
- **Effet** : mots de passe des sites, jetons et cookies des tâches sont perdus. Le coffre
  est mis de côté (`.illisible`), mais plus aucune clé ne peut l'ouvrir. Les téléchargements
  et la bibliothèque ne sont pas touchés.
- **Écart avec la SPEC 4.4** : si le Keystore ne répond pas, les secrets restent en mémoire
  pour cette fois et rien ne doit être touché.
- **Ce qui n'est pas connu** : la fréquence de cette erreur sur de vrais appareils. Elle n'a
  pas été vue pendant les essais.
- **Correctif proposé** : sur cette exception, ne rien effacer et garder les secrets en
  mémoire jusqu'au prochain lancement. Une clé neuve ne se crée que si la clé est vraiment
  absente, ou si le fichier est illisible par elle ; l'ancien `vault.key` est alors mis de
  côté avec le coffre. Si l'erreur dure, les Réglages le disent et proposent un bouton pour
  repartir d'un coffre vide.

### Q3. L'aperçu de l'import ne montre pas qu'une règle extrait et jette les archives

- **Où** : `IMPORT_ADD_FIELDS` et `IMPORT_FIELD_LABELS` de `ui/src/model.js`,
  `import_details` de `crates/cli/src/remote.rs`, `rpc::settings_file::import_rules`.
- **Ce qui se passe** : une règle importée avec « Extraire l'archive, puis la mettre à la
  corbeille » arrive active. Pour une règle ajoutée, ni la page ni la CLI ne montrent cette
  action. Pour une règle remplacée, elle n'apparaît que sous son nom technique,
  `actions.extract.trash`. C'est la même famille que P2 de la phase 9.
- **Effet** : un fichier de réglages venu d'ailleurs peut faire extraire puis jeter chaque
  archive téléchargée, sans que l'aperçu le dise.
- **Correctif proposé** : montrer l'action en clair dans les deux aperçus, et importer la
  règle sans la mise à la corbeille (avertissement « à cocher à la main »). L'extraction
  seule, qui ne détruit rien, reste importée.

### Q4. Android : l'aperçu de l'import ne montre pas les valeurs

- **Où** : `ImportItem` de `engine/Accounts.kt` et `ImportLine` de `ui/Accounts.kt`.
- **Ce qui se passe** : le correctif P2 de la phase 9 a été fait dans la page et la CLI, mais
  l'écran Android, écrit ensuite, ne donne que le nombre de champs changés, et le dossier
  d'un projet. L'adresse d'un proxy, d'une destination de notification ou de la page d'un
  projet n'est pas montrée.
- **Effet** : un fichier venu d'ailleurs peut faire passer les connexions HTTP du moteur par
  un proxy de son choix, sans que l'adresse s'affiche avant l'accord.
- **Correctif proposé** : les mêmes détails que la page sous chaque ligne : ancienne et
  nouvelle valeur d'un remplacement, champs qui agissent d'un ajout.

## 2. Mineures

### Q5. La mise à la corbeille ne vérifie pas que le fichier est toujours l'archive extraite

- **Où** : `trash_archive` et `Recycle::put`, qui agissent sur le chemin.
- **Ce qui se passe** : pendant une longue extraction, la tâche peut être retéléchargée,
  retirée ou déplacée : aucune de ces actions ne regarde les extractions en cours. Si un autre
  fichier prend entre-temps le même nom au même endroit, c'est lui qui part (définitivement
  sous Android). Il faut un enchaînement précis, d'où la gravité mineure.
- **Correctif proposé** : noter la taille et la date de l'archive au début ; si elles ont
  changé à la fin, garder le fichier et le dire.

### Q6. Aucune limite au nombre d'extractions en attente

- **Où** : `Extracts::waiting`.
- **Ce qui se passe** : deux extractions tournent à la fois, les autres attendent, chacune
  avec sa liste en mémoire (10 000 entrées au plus). Un jeton de portée `control` peut en
  empiler sans limite, y compris pour une même archive.
- **Correctif proposé** : 100 en attente au plus, et une seule à la fois par archive.

### Q7. Une copie du mot de passe n'est pas effacée de la mémoire

- **Où** : clé d'une archive 7z au réglage rare « sans tours » (`RAW_KEY`), dans
  `archive::crypto`.
- **Ce qui se passe** : cette copie est libérée sans être effacée, alors que
  `docs/SECURITE.md` l'annonce. Rien n'est écrit sur le disque ni dans un journal.
- **Correctif proposé** : la même enveloppe effaçante que pour les autres clés.

### Q8. L'extraction à la main d'une archive « Suspect » ne prévient pas

- **Où** : `openExtract` de la page, `ExtractScreen` d'Android, `path_is_suspect`.
- **Ce qui se passe** : c'est permis, choix écrit dans la SPEC. Mais ni la page ni Android ne
  rappellent le verdict, et le dossier obtenu n'est ni analysé ni marqué. L'application
  n'ouvre pas elle-même ces fichiers : elle montre seulement leur dossier.
- **Correctif proposé** : une alerte dans la boîte (« Cette archive a été jugée suspecte »),
  et un résultat marqué suspect comme pour une règle.

## 3. Décisions et suivi

Décisions de l'utilisateur du 2026-12-27, à la lecture de ce rapport : Q1 à Q8 corrigés comme
proposé. Choix écrits dans la SPEC (4.4 pour Q2 et Q4, 6 pour les codes, 7.26 pour Q8, 7.27
pour Q3, 7.28 pour Q1, Q5, Q6 et Q8).

| Constat | Correctif | Test |
| --- | --- | --- |
| Q1 | `extract::keep`, commun au moteur, aux règles, à la CLI et à Android ; `trashKept` du bilan | `an_archive_with_entries_left_out_is_never_trashed`, `an_archive_is_kept_when_incomplete_or_changed`, CLI (`tests/cli.rs`), `live.test.js` |
| Q2 | `VaultKey.load`, `AuroApp.vaultUnavailable` et `resetVault`, « Repartir d'un coffre vide… » | `VaultTest.uneErreurPassagereDuKeystoreNePerdRien`, `AccessibilityTest.motsDePasseIndisponibles` (instrumentés) |
| Q3 | `import_rules` (`TRASH_DISABLED`), `extractValue` de la page, `extract_value` de la CLI | `an_import_never_turns_on_the_trash_of_a_rule`, `the_import_preview_shows_values`, `model.test.js`, `live.test.js` |
| Q4 | `importDetails` de `engine/Accounts.kt`, `ImportLine` | `VaultTest.lApercuDeLImportMontreLesValeurs` (instrumenté) |
| Q5 | `Stamp` relevé avant la lecture, comparé avant la corbeille | `another_file_under_the_name_of_the_archive_is_never_trashed`, `an_archive_changed_by_the_command_is_kept` |
| Q6 | `MAX_WAITING` et `extractions::busy` : `EXTRACT_BUSY` | `the_queue_of_extractions_is_bounded` |
| Q7 | clé « sans tours » dans un `Zeroizing` | aucun : relu dans le code, l'effacement ne se voit pas d'un test sûr |
| Q8 | alerte de la page et d'Android, `path_is_suspect` | `the_result_of_a_suspect_archive_is_suspect`, `live.test.js` |

Les tests du moteur de Q1, Q5, Q6 et Q8 ont d'abord échoué sur le code d'avant. Ceux de Q3, de
la page et d'Android ont été écrits avec le correctif, sans être passés sur le code d'avant.

Limites :

- l'extraction d'une règle reprise après un arrêt du moteur ne connaît plus l'état de l'archive
  avant sa lecture : seules les entrées laissées la font garder ;
- seule la dernière extraction de chaque archive est au journal : le résultat d'une plus
  ancienne n'est pas marqué suspect ;
- sous Android, l'alerte ne vient que d'une entrée de la bibliothèque : aucune analyse n'y est
  faite.

## 4. Bancs et migration de la porte

### Bancs longs, sur le commit b35f8ff (2026-12-27)

| | Windows | Linux (WSL) |
| --- | --- | --- |
| Licences (moteur, bureau, plugins) | vertes | — |
| Reprise, 1 000 cycles sur 1 Gio | vert : 814 arrêts brutaux, 782 reprises, 189 fichiers vérifiés | vert : 779 arrêts brutaux, 761 reprises, 221 fichiers vérifiés |
| `aurod`, 150 cycles | vert (72 fichiers vérifiés) | vert (72) |
| Extractions vers un dossier, 150 cycles | vert (200 résultats vérifiés) | vert (166) |
| Extractions vers des documents, 150 cycles | vert (140 résultats) | vert (115) |
| Extractions par une règle, corbeille d'essai, 150 cycles | vert (168 tâches) | vert (171) |
| Copie vers un document, 150 cycles | vert (72 documents) | vert (79) |
| Copies de sites, 150 cycles | vert (22 copies identiques à leur référence) | vert (23) |
| Vidéos, 150 cycles | vert (87 vidéos) | vert (96) |
| Torrents, 150 cycles | vert (85 torrents) | vert (55) |
| Fuzzing de l'interface distante, 5 000 cas | vert | vert |
| Fuzzing de l'import des réglages, 3 000 cas | vert | vert |

Aucun fichier abîmé, aucun résultat partiel. Les arrêts tombent au hasard : aucun n'est tombé,
sur aucun des deux systèmes, entre le renommage d'un fichier téléchargé et l'enregistrement
de sa fin (bancs de reprise et d'`aurod`), ni entre la réservation du nom d'une extraction et
son renommage. Entre le renommage et la fin d'une extraction : 4 arrêts sous Windows, aucun
sous Linux ; entre un renommage et la fin d'un torrent : 10 sous Linux, aucun sous Windows.

CI n° 207 verte sur le même commit, tests instrumentés d'Android 8.0, 10, 13 et 14 compris
(premier passage de ceux de Q2 et Q4).

### Migration d'une base 0.3.0 (2026-12-27)

Essai sous WSL (`~/mig030`, sockets et corbeille d'essai, jamais la base réelle) : la 0.3.0,
compilée à son étiquette, fabrique une base (téléchargements, dont trois ZIP, l'un chiffré ;
tâches en pause, à cookie, en échec ; torrent, copie de site, projet, flux lu puis mis en
pause, tags et note, verdict de l'antivirus, destination de notification, règle,
identifiants, jeton, plage horaire, limite, réglages) ; le moteur actuel en migre une copie.
La 0.3.2 a les mêmes migrations que la 0.3.0 (35).

- Contenu d'avant intact, table par table (colonnes communes, multiensemble des lignes) ;
  intégrité et clés étrangères bonnes ; migrations 1 à 35 avant, 1 à 38 après ; copie
  `.bak-v35` faite avant.
- Bibliothèque et projets : adresses, déjà téléchargé, reprise d'une tâche d'avant avec son
  SHA-256, tags et note, introuvable puis retrouvé, projet d'avant lancé, flux toujours en
  pause ; un export des réglages fait par la 0.3.0 se lit, sans rien à changer.
- Nouveautés de la phase 10 : ZIP d'une tâche d'avant extrait, fichiers identiques à
  l'archive ; ZIP extrait depuis la bibliothèque, archive à la corbeille ; mot de passe faux
  refusé, juste accepté, absent de la base et des journaux ; extraction et corbeille par une
  règle ; durée de partage réglable, torrent d'avant à 0 s.
- Nouveautés de la phase 9 essayées de nouveau sur la base migrée (recherche, statistiques,
  contenu d'une archive, antivirus, notifications, pause d'un projet, export et import).
- La 0.3.0 refuse la base migrée (« la base est en version 38, plus récente que la version
  35 ») ; la base migrée et la base d'origine restent inchangées (empreintes MD5).

Aucun défaut du moteur. Les échecs des premiers passages venaient du script : dossiers
d'essai manquants, plage horaire qui fermait la file principale (l'essai attendait sans fin),
flux ajouté deux fois. Hors de cet essai : listes de lecture et liens de la page ouverte
(rien de nouveau en base) et la base de l'application Android.

### Essais réels sur la tablette et le téléphone (2026-12-27)

Tablette (Android 15) et téléphone (Android 17), faits avec l'utilisateur : application d'essai
à identifiant distinct (« Auro Essai », dossier à part), à côté de la sienne ; la 0.3.2, puis le
code du commit e5433ad installé par-dessus ; archives servies par le PC. Fichiers des appareils
comparés aux originaux par leur SHA-256.

| Essai | Tablette | Téléphone |
| --- | --- | --- |
| Mise à jour de la 0.3.2, base de 35 à 38 : contenu identique, copie `.bak-v35`, reprise d'une tâche en pause, mot de passe d'un site relu du coffre, tag, note, projet | conforme | conforme |
| Extraction d'un ZIP, jamais par-dessus un dossier existant | conforme | conforme |
| « Supprimer l'archive ensuite » : archive gardée si une entrée est laissée (Q1), supprimée sinon | conforme | conforme |
| Archive chiffrée : mot de passe faux refusé, juste accepté | conforme | conforme |
| Import des réglages : valeurs montrées dans l'aperçu (Q4), destination désactivée | conforme | conforme |
| Extraction sur la carte SD (documents), 60 fichiers relus | conforme | — |
| TalkBack : écran d'extraction et aperçu de l'import | conforme | — |
| Application retirée des récentes pendant un téléchargement (200 Mo), puis pendant une extraction (30 000 fichiers, 2 min 20 s après le retrait) : finis | — | conforme |
| « Wi-Fi seulement », Wi-Fi coupé 52 s : téléchargement arrêté à 655 Mio, repris seul à 655 Mio au retour ; environ 140 Kio de données mobiles pour tout le téléphone | — | conforme |

Pas essayés à la main : « Mots de passe indisponibles » (Q2 : erreur du Keystore, tests
instrumentés de la CI) et l'alerte d'une archive suspecte sous Android (Q8 : aucune analyse n'y
est faite). Remarque, sans défaut : les tags et la note ne se voient que dans la Bibliothèque, pas
dans les détails d'un téléchargement.

### Suite

Porte de la phase 10 franchie le 2026-12-27, déclarée par l'utilisateur. Version 0.4.0
publiée le 2026-12-28 (`docs/PUBLICATION.md`, section 6 terdecies).
