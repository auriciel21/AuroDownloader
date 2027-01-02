# AuroDownloader : gestionnaire de téléchargement libre

Gestionnaire de téléchargement gratuit et open source pour Windows, Linux et Android.
Un moteur unique, processus autonome, piloté par une API JSON-RPC 2.0. Les interfaces
(bureau, Android, web, CLI, extension navigateur) ne contiennent aucune logique de
téléchargement.

## Référence

- `docs/SPEC.md` : cahier des charges, modèle de données (section 5), protocole du moteur
  (section 6), algorithmes (section 7), tests et feuille de route (section 9). À lire avant
  toute modification du moteur.
- `docs/ESSAI-EXTENSION.md` : procédure de l'essai de l'extension dans les navigateurs, faite
  par l'utilisateur le 2026-11-08 (porte de la phase 3, franchie) ; essais 10 à 17 de
  l'étape 5d (torrents et vidéo) validés sous Edge le 2026-11-10.
- `docs/protocol` : contrat du protocole (SPEC 9.1, phase 7) : schémas JSON de chaque méthode
  et notification, définitions communes, corpus des requêtes de chaque client, version 1
  figée ; tests dans `crates/engine/src/rpc/contract.rs` ; mode d'emploi dans son
  `README.md`.
- `docs/SECURITE.md` : revue de sécurité de l'interface distante, des plugins et du canal
  local (porte de la phase 6, 2026-11-12) : modèle de menace, points vérifiés, constats
  corrigés, risques résiduels. À tenir à jour quand ces parties changent.
- `docs/ACCESSIBILITE.md` : revue d'accessibilité WCAG 2.2 A et AA (phase 7, étape 7, 2026-11-18) :
  tests automatiques, revue critère par critère de la page, d'Android et de l'extension,
  constats corrigés, restes, essais réels (NVDA, Orca, TalkBack, faits le 2026-11-18). À
  tenir à jour quand l'interface change. Leçons des essais : jamais d'erreur montrée en
  refermant puis rouvrant une boîte ; zones `aria-live` créées d'avance, dans la boîte
  ouverte ; erreur liée au champ avant son focus ; sous Android, l'arbre réel
  (`AccessibilityNodeInfo`), pas celui de Compose ; sous WebKitGTK, nommer les lignes ;
  fermer une boîte avant d'ouvrir une autre application (Explorateur), sinon WebView2 rend
  le focus au bouton suivant ; une boîte ouverte par un événement venu d'ailleurs (envoi de
  l'extension) lie sa ligne d'état au champ qui prend le focus (`aria-describedby`), sinon
  rien n'est lu ; une annonce qui suit de trop près un tableau refait se perd avec NVDA : la dire à
  part, une seconde plus tard (`announceLater`, A21) ; `aria-describedby` ne vise jamais un élément
  `role="alert"` ou `role="status"` (description vide sous WebKitGTK, A31) : `fieldError` lie le
  `span` de l'alerte (`errorTextId`).
- `docs/AUDIT-BIBLIOTHEQUE.md` : audit de la phase 8 avant la publication de la 0.2.0
  (2026-12-05) : risques de perte, constats B1 à B5, correctifs et suivi.
- `docs/AUDIT-PHASE9.md` : audit de la phase 9 avant la 0.3.0 (porte, 2026-12-17) : sécurité
  et risques de perte, constats P1 à P5, décisions et suivi.
- `docs/AUDIT-PHASE10.md` : audit de la phase 10 avant la 0.4.0 (porte, 2026-12-27) : sécurité
  et risques de perte, constats Q1 à Q8, décisions et suivi.
- `docs/AUDIT-PHASE11.md` : audit de la phase 11 avant la 0.5.0 (porte, 2026-12-30) : constats
  R1 à R6, décisions et suivi.
- `docs/MESURES.md` : relevés datés du banc de performance face à aria2. Ajouter une
  section datée à chaque nouvelle campagne, sans réécrire les anciennes.
- `docs/guide` : guide de l'utilisateur (phase 7, étape 9), en français (`fr`) et en anglais
  (`en`), copié dans l'application (boîte « Guide », F1, Options › À propos) par
  `scripts/guide.mjs`. `docs/man` : pages de manuel faites depuis clap (étape 9a).
  `README.md` (anglais) et `README.fr.md`. `docs/PUBLICATION.md` : procédure du mainteneur.
- Les deux schémas du document d'origine (architecture, feuille de route) ne sont pas dans
  l'export Markdown, qui les remplace par des marqueurs « embedded content ». L'architecture
  est décrite en texte aux sections 4.2 à 4.6 et 6.2 ; la feuille de route a été recopiée en
  tableau à la section 9.3.
- Si le code et la spécification divergent, ne pas trancher en silence : le signaler, puis
  mettre à jour l'un ou l'autre.

## Structure

- `crates/engine` (`auro-engine`) : le moteur. Phase 1 : `store` (SQLite et migrations,
  fait), `segmenter` (couverture et redécoupage faits ; sources et nombre de connexions à
  écrire), `io` (`.part`, écriture positionnée, points de contrôle, renommage final,
  espace libre et place occupée, réservation de la place : F-10 ; file d'écriture
  `io::queue`, un fil par `.part`, 64 Mio au plus, 2026-12-09), `net` (préparation, requêtes de segments avec
  `If-Range`, IPv4 d'abord puis IPv6 en secours : `dial::ipv4_first`, SPEC 7.1, 2026-12-09 ; HTTP/1.1 seulement, jamais HTTP/2 :
  une seule connexion TCP par hôte, deux fois plus lente, SPEC 7.1 et F-05, 2026-12-11 ; noms de fichier, classement des erreurs, autorités de certification
  ajoutées par `--ca-cert` ; FTP et FTPS : `net::ftp`, voir F-08 plus bas),
  `store::tasks` (tâches, sources, états de la SPEC 5.5, fin de vie), `transfer`
  (exécution d'une tâche : relie `net`, `io` et `store`, redécoupage dynamique ;
  nombre de connexions automatique). Phase 2 : `scheduler` (objet `Engine` : une boucle
  unique reçoit les commandes par canal, démarre les tâches selon les files et
  priorités, nouvelles tentatives, reprise au démarrage, événements avec révision `rev`),
  `rpc` (JSON-RPC un message par ligne : `methods`, `session` avec abonnements et
  avancement regroupé, `local` pour le canal nommé Windows réservé au SID de
  l'utilisateur ou le socket Unix), `paths` (base et point d'accès par défaut), `launch`
  (démarrage détaché d'`aurod` par ses clients, CLI et bureau), `limit`
  (seaux de jetons des limites de débit ; le planificateur tient le global, ceux des
  files et ceux des tâches en cours), `store::settings` (réglages, dont la limite
  globale), `schedule` (plages horaires et action de fin, F-16 : règles, ouverture à
  une heure locale lue par SQLite), `store::schedules` (planifications en base),
  `scheduler::planning` (files fermées hors plage, action de fin annoncée puis
  exécutée), `power` (veille et extinction ; branchées par `aurod` seulement). Phase 3 :
  `secrets` (coffre du système des cookies et jetons : Gestionnaire d'identification,
  Secret Service, sinon mémoire ; un espace de noms par base ; `secrets::file` : coffre
  chiffré en fichier des serveurs, AES-256-GCM, `<base>.vault`, clé donnée par `aurod
  --vault-key` ou `AURO_VAULT_KEY_FILE`, étape 8.6a), `store::headers`
  (en-têtes des tâches, secrets par référence). Hors phase (IDM, 2026-11-08) : `moves`
  (« Déplacer/Renommer », SPEC 7.12 : renommage, copie vers un autre volume, reprise au
  démarrage) et `store::moves` (emplacement d'une tâche, journal `file_moves`) ;
  « Actualiser l'adresse » (SPEC 7.13) : `Engine::set_url`, `store::tasks::replace_url`.
  Identifiants de sites (F-06, SPEC 7.14) : `net::auth` (Basic, Digest, portée d'un site,
  réponse au `401`), `store::logins` (table `site_logins`, mot de passe au coffre).
  Empreinte du fichier (F-11, SPEC 7.9, 2026-11-08) : `io::checksum` (SHA-256, SHA-1,
  MD5 ; lecture du `.part` fermé), état `verifying` durable (`transfer::finish_part`,
  reprise par `resume_verifying`).
  Empreinte lue dans un fichier voisin (F-11, 2026-11-08) : `net::sums` (`.sha256`,
  `SHA256SUMS`…, cherchés à la préparation, sans en-têtes de la tâche), colonne
  `tasks.checksum_source` (migration 5), réglage `downloads.neighborChecksum` ; les
  réglages oui ou non passent par `settings::Flag` (commandes `Engine::flag`, `set_flag`).
  Historique (F-35, 2026-11-08) : `store::history` (recherche, pages par curseur,
  effacement), méthodes `history.list` et `history.clear`. Bibliothèque (F-45, SPEC 7.23,
  étape 8.1, 2026-12-03) : migration 22 (`history.url`, `page_url`, `note`, table
  `history_tags`), `history::origin` à chaque fin, `history.update`, réglages
  `history.enabled` (mode sans historique) et `history.keepDays` (`Scheduler::purge_history`).
  Mots de passe écrits dans une adresse (audit B2, 0.2.1) : `net::split_credentials` et
  `basic_header` (au coffre à l'ajout d'un téléchargement direct HTTPS, FTP, SFTP ;
  `take_url_credentials` du planificateur), refus partout ailleurs par `net::parse_url`
  (`PASSWORD_IN_URL`), nettoyage des bases existantes au démarrage (`store::url_passwords`).
  Empreinte de chaque fichier (étape 8.2, 2026-12-03) : `io::checksum::hash_all` (SHA-256
  par aws-lc, toujours, plus l'empreinte attendue et les morceaux, une lecture),
  `tasks.sha256` (migration 23, `store::tasks::save_file_sha256`) avant le nom final ;
  `transfer::finish_part` et `hash_final`, `media::run::finish`, torrent d'un seul
  fichier ; `transfer::Options::file_sha256` (faux seulement pour le banc face à aria2 :
  `auro direct --no-file-sha256`). Filtres et « Le retrouver » (étape 8.3a) : filtres de
  `history.list` (`after`, `minSize`, `maxSize`, `host`, `types`, `states` ; fonction SQLite
  `auro_category` enregistrée par `store::configure`, feature `functions` de rusqlite),
  champ `present`, `history.locate` (canal local, SHA-256 sinon taille). Boîte « Bibliothèque »
  (étape 8.3b) : `ui/src/main.js` (`openHistory`, `historyAction`), aides pures de
  `model.js` (`libraryParams`, `splitPath`, `tagsOf`, `sourcePage`, `redoParams`), commandes du
  bureau `open_page` (`files::is_web_address`) et `pick_file` ; `history.kind` (migration 24).
  Recherche de la liste (étape 8.3c) : champ `ls-query` de l'en-tête, Ctrl+F, `matchesSearch`
  et `fold` de `model.js` (`TaskStore.list(…, query)`), lien `ls-library` vers la bibliothèque
  (101 entrées demandées au plus : `history.list` ne compte pas).
  Recherche à syntaxe (phase 9, étape 9.1, SPEC §7.23, 2026-12-14) : `search` (lecteur des
  termes, `fold` ; jeu d'exemples `search/examples.json` commun avec `parseSearch` de
  `ui/src/model.js` : toute règle se change dans les deux lecteurs et dans les exemples),
  fonction SQLite `auro_fold` (`store::configure`), paramètre `search` de `history.list`
  (`store::history::search_sql`, valeurs toujours en paramètres), champ `host` des tâches
  (`site:` dans la liste) ; page : `parseSearch`, `matchesSearch`, `searchPhrase`, exemple dans
  les champs, boutons « ? » `ls-help` et `h-help` vers la rubrique du guide (`GUIDE_SEARCH`) ;
  CLI : `auro history <recherche>…` (arguments joints).
  Statistiques (phase 9, étape 9.2, SPEC §7.23, 2026-12-14) : durée active (migration 31 :
  `tasks.active_ms`, `active_since`, `history.active_ms` ; comptée par `change_state_in`,
  `complete_task_in`, remise à zéro par `restart_task` et `begin_update`, inconnue après un
  arrêt brutal : `store::tasks::forget_interrupted_activity` au démarrage), `store::history::stats`
  (filtres communs `filter_sql`), méthode `history.stats` ; CLI `auro stats` ; page : bouton
  `h-stats` et boîte `stats-dialog` (`openStats`, `renderStats`).
  Abonnements vidéo (phase 9, étape 9.3, SPEC §7.23, 2026-12-15) : mode `videos` d'un projet de
  flux (migration 32 : `projects.feed_mode`, `video_quality`, `video_subtitles`, `title_filter`,
  `feed_title`), `store::projects::VideoFeed` et `VideoQuality` (sélecteurs de yt-dlp),
  `Scheduler::take_feed_videos` (lien de l'élément en tâche vidéo, 10 par passage, outils absents :
  rien de noté vu), `feed::video_title` ; `feedMode`, `video`, `titleFilter`, `feed.title` du
  protocole ; CLI `--video`, `--quality`, `--subs`, `--title` ; page : choix « Prendre » de la
  boîte « Flux » (`renderFeedTake`, `fd-tools`), `subtitleLanguages` de `model.js`.
  Notifications du moteur (phase 9, étape 9.4, SPEC §7.24, 2026-12-15) : migration 33
  (`notify_targets`, `store::notify`, jeton au coffre compté par `all_secret_refs`), `notify`
  (abonné `notify::run` lancé par `Engine::start`, hors de la boucle ; `batch` : fenêtre de
  30 s et 30 messages par heure ; `message` : textes fr et en, jamais d'adresse ni de chemin,
  causes des échecs `CAUSES` recopiées de `ERRORS` de `ui/src/i18n.js` et comparées par un
  test, détail nettoyé par `clean_detail` (`logs::scrub_text`, 200 caractères) ;
  `deliver` : 3 essais, `net::Client::post_json` sans redirection), `Engine::set_notify`,
  `delete_notify`, `test_notify` ; `notify.*` (portée `admin`, `NOTIFY_NOT_FOUND`),
  `docs/protocol/webhook.json` ; CLI `auro notify` (jeton sans écho ou `--token-stdin`) ;
  page : rubrique « Notifications » des Options (`loadNotify`, `openNotify`, boîte
  `notify-dialog`), `notifyParams` et `notifyError` de `model.js`.
  Contenu des archives (phase 9, étape 9.5, SPEC §7.25, 2026-12-15) : `archive` (lecteurs
  `zip`, `sevenz`, `rar` (en-têtes seulement), `tar` (gzip, xz, bzip2, zstd en flux), lecture
  par plage `archive::remote`, ZIP et 7z seulement ; `Builder` juge chaque entrée :
  `EXECUTABLE` recopiée de `files.rs` du bureau et comparée par un test, chemins dangereux,
  chiffrées, bombe ; heures MS-DOS converties par SQLite ; fuzzing par proptest),
  `Engine::list_archive` (2 lectures à la fois), `archive.list` (portée `add` avec `url`,
  `read` sinon ; `ARCHIVE_UNSUPPORTED`, `ARCHIVE_DAMAGED`, `ARCHIVE_AFTER_DOWNLOAD`),
  `Listing::to_json` ; CLI `auro archive` (fichier local lu sans moteur). Décompresseurs :
  `lzma-rust2`, `ruzstd`, `bzip2` (licence `bzip2-1.0.6`, SPEC §8.3). Page (étape 9.5b) :
  boîte `archive-dialog` (`openArchive`, `renderArchive`, `renderArchiveRows`, préfixe `ar-`),
  accès `add-archive`, entrée `archive` du menu, section `d-archive`, colonne « Contenu » de
  `d-files`, `hd-archive` ; aides pures de `model.js` (`isArchiveName`, `archiveAddress`,
  `archiveRows`, `archiveFailure`, `ARCHIVE_PAGE`). Extension et Android (étape 9.5c) : archive
  copiée vers un document lue par `DocumentHost::open_read` et `archive::list_open_file`
  (`Engine::list_document_archive`, `ArchiveFile` ; fournisseur en ligne :
  `ARCHIVE_UNSUPPORTED`) ; message `archive` du relais (2 000 entrées, réponse coupée sous
  1 Mio par `relay::fit_listing`) ; serveur d'octets des tests `testing::serve_bytes`.
  Extraction des archives (phase 10, étape 3, F-33, SPEC §7.28, lots 1a à 1c le 2026-12-21) :
  `extract` (jugement `check`, dossier temporaire caché `.auro-extract-<id>`, écriture `stage`,
  nom final `commit`, `discard` ; `extract::zip`, `extract::tar` (TAR compressé et fichier
  compressé seul), `extract::sevenz` (en-tête par `archive::sevenz::load` et `parse_header`) ;
  tout ou rien, CRC contrôlés, garde-fous de la §7.25 ; fuzzing par proptest), CLI
  `auro extract <fichier>` sans moteur ; moteur : migration 36 (`extractions`,
  `store::extractions`, dernière extraction finie seulement), `claims::reserve` (nom final
  réservé sans rien créer), `scheduler::extracts` (file de 2, `Engine::extract`,
  `cancel_extract`, `Event::Extract` à la révision courante sans l'augmenter, reprise au
  démarrage avant `claims::recover` ; `transfer::Options::extract_pace`, `aurod
  --extract-pace-ms` pour le banc `crash_extract`, archives d'essai `testing::archives`) ;
  protocole : `extract.start`, `extract.cancel`, `extract.list`, `extract.updated` (sujet
  `tasks`), `extract` de `task.get` et de `history.list`, `rpc::extraction_json`, capacité
  `extract`, `EXTRACT_NOT_FOUND` ; CLI `auro extract <id> [--history]`, `--list`, `--cancel`.
  Mots de passe (lot 2a, 2026-12-22) : `archive::crypto` (`Password` effacé par `zeroize`,
  ZipCrypto, AES de WinZip, AES de 7z ; crates RustCrypto déjà dans `Cargo.lock`), liste 7z
  chiffrée (`sevenz::Packed::decode`), `extract::verify_password` avant écriture,
  `EXTRACT_BAD_PASSWORD`, `password` d'`archive.list` (`Engine::list_archive_with`) ;
  archives d'essai de 7-Zip dans `extract/tests/chiffrees` (mot de passe `secret-auro`).
  Lot 2b : `password` d'`extract.start` (`Engine::extract_with`, file `Waiting` en mémoire,
  jamais au journal) ; CLI `remote::PasswordMode` (demande sans écho, trois essais,
  `--password-stdin`, `--no-password`).
  Règles (lot 3a, 2026-12-22) : action `extract` des règles (`rules::ExtractAction`, `trash`),
  chaîne de `postproc::run` (analyse de l'archive, `postproc::extract`, analyse du résultat,
  commande avec `{extrait}` et `AURO_EXTRACTED`, corbeille) ; archive reconnue par
  `archive::sniff_file`, jamais un document, une image, une musique, un programme ni une vidéo
  d'après l'extension ; refus noté `refused`, échec `EXTRACT_FAILED` ; lignes `origin` `rule`
  reprises à la relance (`store::extractions::latest_by_rule`), oubliées par `restart_task` ;
  nom final par `scheduler::extracts::commit_named` (commun) ; annonces par
  `RunNote::Extracted`. Corbeille dans le moteur : `recycle` (`Recycle::System` par la crate
  `trash`, `Folder` d'essai par `AURO_FAKE_TRASH` que lit `aurod`, `Unavailable` sous
  Android ; dans les tests du moteur, la corbeille du système fait paniquer : toujours
  `Recycle::Folder`), `transfer::Options::recycle`, `trash` d'`extract.start`
  (`scheduler::ExtractAsk`, canal local seulement, jamais un fichier d'un torrent ; résultat
  `report.trashed`, `trashError` : `store::extractions::set_trash`). Lot 3b : CLI `auro rules add
  --extract [--trash-archive]`, `auro extract … --trash` (moteur, ou `Recycle::from_env` sans
  moteur) ; tests de la CLI : `AURO_FAKE_TRASH` toujours posé (`spare_trash`, `auro_trash`) ;
  second banc de `crash_extract` (extractions par une règle, corbeille d'essai).
  Page, lot 4a : boîte `extract-dialog` (préfixe `xt-` ; `openExtract`, `startExtract`,
  `renderExtraction`, `onExtractUpdated` appelée par `onEngine` avant le modèle,
  `refreshExtract` après une resynchronisation), accès `extract` du menu, `d-archive-extract`,
  `hd-extract`, `ar-extract`, bouton « Extraire… » des fichiers d'un torrent ; aides de
  `model.js` (`isExtractableName`, `extractFields`, `extractParams`, `extractRefusal`,
  `extractFailure`, `extractReport`) ; corbeille `data-needs="app control"`.
  Lot 4b : cases `rule-extract` et `rule-trash` de la boîte d'une règle (`data-needs="app"`,
  comme la commande ; `actions.extract` de `ruleFromFields`, `ruleSummary`), sections
  « Dernière extraction » `d-extract` (Propriétés, `renderExtractSection`, champ `extract` de
  `task.get`) et `hd-extract-box` (fiche de la Bibliothèque), tenues à jour par
  `onExtractUpdated` ; `extractionSummary` de `model.js` ; corpus de la page (`extract.*`,
  `rules.set` avec `extract`) ; `present` de `task.get` (`task_present`, boutons grisés).
  Android, pièce 5a (moteur, 2026-12-23) : archive d'un document lue par `extract::Input`
  (chemin ou fichier de l'hôte lu par position ; `check_input`, `stage_input`,
  `verify_input`, `Options::free_dir`), extraite dans le dossier d'attente puis copiée dans
  son arborescence par `export::tree` (dossier caché `.auro-extract-<id>`, relecture SHA-256,
  nom par `io::name_candidates` noté avant le renommage : `set_dest_name`), étape
  `committing`, `copiedBytes` en mémoire ; migration 37 (`dest_tree`, `archive_name`,
  `result_uri`) ; `DocumentHost::create_dir`, `rename`, `find`, `tree_of` (Kotlin :
  `createDirectory`, `renameDocument`, `findDocument`) ; reprise par `recover_copy` ;
  `Recycle::Delete` sous Android (« Supprimer l'archive ensuite ») ; troisième banc de
  `crash_extract` (documents).
  Android, pièce 5b (application, 2026-12-23) : `engine/Extraction.kt` (`Extraction`,
  `extractParams`), `Downloads.extractions` (`extract.updated`, relu par `extract.list`,
  `onExtracted`), `ui/Extract.kt` (`ExtractScreen`, `LastExtraction`, `latestExtraction`),
  `isExtractableName` et `ArchiveSource.torrent`/`ofEntry` (`ui/Archive.kt`), « Extraire… » des
  détails, des fichiers d'un torrent, du contenu et de la fiche (qui reçoit « Voir le
  contenu ») ; `Background.extracting` (travail protégé, notification) ;
  `AuroApp.indexExtraction` (`MediaScannerConnection`) ; tests `extraireUneArchive`,
  `lHoteCreeTrouveRenommeEtEffaceUnDossier` (`renameDocument` du fournisseur d'essai).
  Pièce 5c (essais réels, 2026-12-23, tablette carte SD et téléphone) : `present` de `task.get`
  demandé à l'hôte pour un document (`task_present`), « Terminé — Introuvable » des détails ;
  attente d'une liste lue en entier (`readsWhole`, `WHOLE_READ_EXTENSIONS` de `model.js` et
  `ui/Archive.kt`) ; `AuroApp.indexing` (protection gardée jusqu'à la fin de l'indexation),
  dossier caché de l'extraction annoncé à l'index pour qu'Android l'oublie.
  Lot 6 (essais réels, 2026-12-23) : noyau Linux, 7-Zip, ripgrep, OpenWrt comparés à 7-Zip et
  GNU tar ; données après un flux gzip ignorées (`archive::tar::Gzip`, liste et extraction) ;
  complément « extraction des archives » de `docs/SECURITE.md`. Étape 3 terminée.
  Audit de la phase 10 (`docs/AUDIT-PHASE10.md`, correctifs du 2026-12-27) : `extract::keep`
  (`Stamp`, `kept` : archive gardée si des entrées ont été laissées ou si elle a changé ;
  `trashKept` du bilan ; toute mise à la corbeille d'une archive passe par lui, règles, CLI et
  Android compris), `EXTRACT_BUSY` (une extraction à la fois par archive,
  `scheduler::extracts::MAX_WAITING` en attente), `TRASH_DISABLED` (règle importée sans sa mise à
  la corbeille), résultat d'une archive suspecte suspect (`store::scan::path_is_suspect`),
  `trashNote` et `extractValue` de `model.js` ; Android : `VaultKey.load` ne touche à rien sur une
  erreur du Keystore (`UnrecoverableKeyException` ne prouve jamais une clé perdue),
  `AuroApp.vaultUnavailable` et `resetVault`, `importDetails` de `engine/Accounts.kt`.
  Listes de lecture et « déjà téléchargé » partout (phase 10, étape 4, SPEC §7.29, lot 1 le
  2026-12-23) : `media::extract::describe` (`Described`, `Playlist`, `parse_playlist`,
  `--flat-playlist`, 200 vidéos au plus), `playlist` de `media.probe`
  (`Engine::describe_media`), `history.known` (portée `add`, entrée pour `read`),
  `checkDuplicate` de `metalink.add` et `plugin.add`, `entry` des refus groupés
  (`rpc::batch_error`) ; relais : `playlist` de `probe`, `checkDuplicate` de `video` ; CLI :
  `auro video info` (liste), `--all`, `--select`, `--force` d'`auro video add|get`, `--force`
  d'`auro links` et `auro plugin add`, fichiers connus sautés (`remote::already_line`).
  Page (lot 2) : section `v-list` de la boîte « Ajouter une vidéo » (préfixe `v-list-` ;
  `renderVideoList`, `addListVideos`, `listChosen`, `listKnown`, `listAdded`), note d'une vidéo
  seule (`videoKnown`, `videoKnownText`), `knownUrls` (`history.known`), marques de la boîte
  « Liens » (`linkKnown`, `markKnownLinks`) et des groupes Metalink et plugins d'« Ajouter »
  (`markKnownRanks`, `addChosenRanks`), option `mark` de `checkLabel` ; aides de `model.js`
  (`videoQualityFormat` et `PLAYLIST_MAX` comparés par un test du moteur, `playlistWidth`,
  `playlistTitle`, `playlistItems`).
  Extension (lot 3) : `playlist` du `probe` d'une page (`probeVideo`), `checkDuplicate` de
  `handVideo`, vidéo refusée notée dans `already` (`kind: "video"`, `video`, en-têtes relus par
  `videoSource` et `videoHeaders`), « Télécharger quand même » d'une vidéo ; messages
  `popupPlaylist`, `popupVideoAlready` ; essais 43 à 48 de `docs/ESSAI-EXTENSION.md`.
  Essais réels (lot 4, 2026-12-23 et 24 ; CLI sous Windows et Linux, page, extension sous Firefox et
  Edge) : page d'une entrée prise dans `url` quand `webpage_url` est la liste (Internet Archive),
  `media::extract::peertube_list_address` (`?playlistPosition` retiré d'une liste PeerTube avant
  yt-dlp), badge de résultat posé aussi sur l'onglet actif (`flash`, `streamBadge` de
  `background.js`) ; limite de yt-dlp : listes PeerTube des instances qu'il connaît. Étape 4 terminée.
  Liens de la page ouverte envoyés par l'extension (phase 10, étape 5, SPEC §7.30, lot 1 le
  2026-12-24) : `linkscan::offer` (HTML de la page et de ses cadres lu par `linkscan::from_html`,
  `Referer` comme le navigateur, `Offers` en mémoire seulement : 5 envois, 10 minutes, jamais sur
  disque ni au journal ; sessions comptées par `Listener`), `Engine::offer_links`, `take_links`,
  événement `LinksOffered` ; `linkscan.offer` (`add`), `linkscan.take` (`control`), sujet `links`
  et notification `linkscan.offered`, canal local seulement ; relais : message `links`,
  application lancée par `relay::desktop_command` (moteur par défaut seulement ; essais :
  `AURO_DESKTOP`, `AURO_DESKTOP_ARGS`) et `launch::spawn_detached`, `Relay::with_app_opener`
  dans les tests (jamais un vrai lancement).
  Bureau et page (lot 2) : capacité `browserLinks`, pont abonné au sujet `links` (`LINK_TOPICS`,
  repli sans lui pour un moteur plus ancien ; `Outgoing::offers_links` montre la fenêtre) ; page :
  `onLinksOffered`, `takeOffer` (à chaque connexion), `linksFree`, `presentOffer`, ligne d'attente
  `l-offer`, `offeredLinks` de `model.js` (`Referer` et `User-Agent` dans `headers` de
  `task.addBatch`) ; guide 06.
  Essais réels (lot 4, 2026-12-24, Edge et Firefox, essais 49 à 58) : `addSentence` de
  `main.js` (phrases de la ligne d'état séparées par un point), ligne d'état liée au champ
  `l-source` avant son focus (`unlinkOfferStatus` la délie), envoi d'un onglet privé jamais
  noté (`noteLinks` de `background.js`) ; complément de `docs/SECURITE.md`. Étape 5 terminée.
  Analyse antivirus (phase 9, étape 9.6, SPEC §7.26, lot 1 le 2026-12-16) : `scan` (Defender par
  `MpCmdRun.exe`, ClamAV par `clamdscan` puis `clamscan`, programme `custom` vérifié comme une
  commande de fin ; arbre des processus par `media::process`, délai, sortie bornée ; verdict
  `Verdict`, nom de la menace sans chemin), `store::scan` (réglages `scan.*`, verdict des tâches
  et de la bibliothèque, migration 34), première étape de `postproc::run` (`postproc::needed`,
  `pending` durable), torrent suspect jamais partagé (`torrent::after_command`),
  `Engine::scan_file` (« Analyser », 2 à la fois, `Event::Scanned` vers `task.updated`) ;
  `scan.get`, `scan.set` (portée `admin`), `scan.run` (`control`), champ `scan` ; CLI `auro scan`.
  Lot 2 (2026-12-16) : `scan::virustotal` (empreinte seule, `net::Client::get_api` sans
  redirection, clé au coffre par `scan.set` `virustotalKey`, réglage `scan.virustotalKey`
  compté par `all_secret_refs`), `scan.virustotal` (`control` ; `SCAN_NO_KEY`,
  `SCAN_KEY_REFUSED`, `SCAN_RATE_LIMITED`), fichiers cochés d'une copie de site analysés
  (`postproc::scan_site_file` depuis `site::run`, `Event::Scanned` `internal`, `scan` des
  éléments), événement `suspect` des notifications (champ `threat` du webhook), mot-clé
  `analyse:` de la recherche ; CLI `auro scan key`, `auro scan virustotal`.
  Lot 3 (2026-12-16) : `scan.test` (« Essayer », fichier sain dans `scan-test/`, jamais EICAR),
  `scan.verdict` (`store::scan::path_is_suspect`, demandé par `open_file` du bureau, qui
  refuse un fichier suspect) ; page : onglet `tab-scan` des Options (`loadScan`, `saveScan`,
  `testScan`), état « Suspect » (`stateText`, `data-scan`), boîte `suspect-dialog`
  (`showSuspect`), section `d-scan` et `hd-scan-run`, `hd-vt` ; `scanFields`, `scanParams`,
  `isSuspect`, `VIRUSTOTAL_ERRORS` de `model.js` ; CLI `auro scan test`.
  Essais réels ignorés `real_defender_eicar`, `real_clamav_eicar` : jamais sans l'accord de
  l'utilisateur (F-Secure installé sur sa machine). ClamAV essayé le 2026-12-17 sous WSL
  Ubuntu-24.04 (ClamAV 1.5.5, installé puis retiré ; 0.103 d'Ubuntu 20.04 refusé par le réseau
  de ClamAV) ; Defender impossible sur cette machine (F-Secure).
  Export et import des réglages (phase 9, étape 9.7, SPEC §7.27, lot 1 le 2026-12-17) :
  `rpc::settings_file` (export et import par les méthodes du protocole, appelées par
  `methods::call` ; groupes `engine`, `rules`, `accounts`, `library` ; aperçu puis `apply`,
  fusion sans suppression, éléments `add`, `replace`, `same`, `skip`, `failed` ; garde-fous :
  commande de fin, antivirus `custom` et plage à action de fin désactivés, projet programmé en
  pause, identifiants jamais créés sans mot de passe (`toEnter`), clé SSH ajoutée seulement si
  absente : `Engine::import_host_key`, `store::host_keys::add_if_absent`), bibliothèque par
  `store::history::annotated` et `matching` ; pause des projets (migration 35,
  `projects.paused`, `Engine::pause_project`) ; `settings.export`, `settings.import`
  (`IMPORT_UNSUPPORTED`), `project.pause`, document `docs/protocol/settings-file.json` ; CLI
  `auro settings export|import`, `auro project pause|resume`. Lot 2 (page) : rubrique
  « Réglages » d'Options › Général (`openExport`, `pickImport`, `applyImport`,
  `renderSettingsEnter`, boîtes `export-dialog` et `import-dialog`, préfixes `ex-` et `im-`),
  « Mettre en pause » de « Projets » ; aides de `model.js` (`importGroups`, `pendingSecrets`…) ;
  bureau : `save_settings`, `pick_settings`, `read_settings` (`opened::read_settings`,
  `write_settings`).
  Pour Android (phase 10, étape 2, lot 2) : `projectDir` (projets importés rangés dans
  `<projectDir>/<nom nettoyé>`, `subDir` de `project.set`) et `without[]` (`rules`, `scan` :
  `skip`, `NOT_ON_THIS_DEVICE`) de `settings.import` ; projets programmés retenus tant que
  le réseau est inutilisable (`Scheduler::check_projects`).
  Correctifs de l'audit de la phase 9 (`docs/AUDIT-PHASE9.md`, 2026-12-17) : durée de
  conservation plus courte jamais importée (`KEEP_DAYS_SHORTER`), `allowPlain` jamais activé
  (`PLAIN_NOT_IMPORTED`), valeurs dans l'aperçu (`importDetails` de `model.js`,
  `import_details` de la CLI), commande de fin non lancée sur un fichier suspect
  (`postproc::run`), en-tête 7z lu à distance borné à 16 Mio (`archive::MAX_REMOTE_7Z_UNPACKED`).
  Après l'essai de migration (P6, P7) : copies d'un même fichier départagées à l'import par
  l'adresse puis le nom (`name` de l'export, `store::history::matching`, `LibraryKey`) ; CLI
  silencieuse sur une sortie fermée, code 141 (`quiet_on_closed_output` de `main.rs`).
  Porte de la phase 9 franchie le 2026-12-18, déclarée par l'utilisateur (SPEC 9.3) ; **version
  0.3.0 publiée le même jour** (étiquette `v0.3.0`, commit 4e7a234 ; `.xpi` signé) : mise à jour
  réussie depuis l'installation 0.2.5 de l'utilisateur, base migrée de 30 à 35
  (`docs/PUBLICATION.md`, section 6 nonies).
  Déjà téléchargé et doublons (F-46, étape 8.4a) : migration 25 (`tasks` refaite pour la
  cause `duplicate`, `store::rebuild_tasks` commun avec la migration 18 ; `check_duplicate`,
  `duplicate_of`), `checkDuplicate` de `task.add` (`EngineError::AlreadyDownloaded`,
  `ALREADY_DOWNLOADED` avec `data.entry` selon la portée : `RpcError::extra`), pause à la
  préparation (`transfer::execute`, `store::history::same_file`,
  `store::tasks::pause_as_duplicate`), filtres `duplicates` et `sha256` ; CLI `--force`,
  `auro history --duplicates`. Bureau et page (étape 8.4b) : `addAlready` et case `add-force`
  d'« Ajouter », section `d-duplicate` des Propriétés, case `h-dups`, copies (`loadCopies`),
  « Mettre à la corbeille… » (`trash_file` du bureau, crate `trash`, `files::trashable`) ;
  `data` des erreurs (`CallError::data`, `web.js`). Extension (étape 8.4c) : `checkDuplicate` du
  relais (seulement s'il est demandé), `hand(…, {force})`, liste `already` de
  `storage.local` (`rememberAlready`, messages `force` et `forget`), section `already-box` de
  la fenêtre de l'icône.
  Surveillance (F-47, étape 8.5a) : migration 26, programme `Schedule::Every` des projets
  (`schedule_every`, 15 minutes à 7 jours, compté depuis le dernier lancement :
  `Scheduler::next_run_of`), « nouveaux seulement » (`projects.new_only`, recopié dans
  `site_jobs.new_only` : `site::run::file` garde sans requête un fichier déjà copié) ;
  `schedule.every` et `newOnly` de `project.set` ; CLI `--every`, `--new-only`. Flux (étape
  8.5b) : `feed` (RSS, Atom, Media RSS par quick-xml sans DTD, fuzzing ; `picks` : fichiers
  et noms « date titre.ext » ; `read` : lecture conditionnelle, flux annoncé par une page,
  `site::html::announced_feed` ; garde du réseau local `net::reach::LocalGuard`, commune avec `site::run`, audits G1 et S1), migration 27 (`projects.kind`, `feed_first`, validateurs et
  dernier passage, table `feed_items`), `Scheduler::read_feed` hors de la boucle
  (`Command::FeedRead`, émetteur faible), `take_feed_items` (tâches ordinaires, sous-dossier
  au nom du projet, clé d'idempotence) ; `kind`, `firstItems` de `project.set`, `feed` du
  projet ; CLI `--feed`, `--first`. Interface (étape 8.5c) : boîte « Flux » (`feed-dialog`,
  `openFeed`, `saveFeed`), programme à trois choix (`scheduleParams`, `scheduleFields` de
  `model.js` ; `fillRunSchedule`, `readRunSchedule` de `main.js`, préfixes `l-p` et `fd`),
  `feedParams`, `feedFields`, `feedPass`, case `l-p-new-only`, bouton `l-watch`
  (« Surveiller cette page… »).
  Réservation de la place (F-10, 2026-11-08) : `io::preallocate` (`fallocate`, Linux et
  Android seulement), réglage `downloads.preallocate`, vrai par défaut. Sous Windows, `.part`
  creux à chaque ouverture (`io::sparse`, aussi `torrent::storage`, 2026-12-09) : sinon NTFS
  écrit des zéros jusqu'à toute écriture lointaine ; place occupée par `io::space::allocated`
  (`GetCompressedFileSizeW`).
  Torrent (SPEC 7.16, phase 5, 2026-11-09) : `torrent` (librqbit derrière ce seul module :
  session partagée créée au premier torrent, `torrent::storage` écrit dans les `.part`,
  revérification des morceaux à chaque démarrage, vidage puis renommage à la fin ; tests
  sur un essaim local, `.torrent` écrits à la main), `store::torrents` (tâche torrent, sa
  source magnet, métadonnées, `task_files`, octets envoyés, fichiers choisis). `execute`
  aiguille selon `TaskRow::kind`. Session ouverte avec le premier torrent en cours, fermée
  avec le dernier ; partage (`seeding`) jusqu'au ratio, hors des places de la file.
  Réglages `torrent.ratioLimit`, `torrent.upnp`, `torrent.listenPort` ; `limits.uploadBps`.
  Durée de partage (F-20, phase 10, étape 7, lot 4, 2026-12-26) : réglage `torrent.seedLimitS`,
  `seedLimitS` de `task.update` (`torrents.seed_time_limit_s`), temps compté dans
  `Counters::seeded_ms` de `torrent.rs` (`torrents.seeded_ms`, migration 38, `seededS` de
  `task.get` et `task.progress`), fin au premier du ratio ou de la durée (`sharing_done`) ;
  interfaces (lot 5) : `pref-seed-time` et `d-seeded` de la page, `SEED_TIMES` de `main.js` et
  de `ui/Screens.kt` (mêmes durées), `Task.seededS` d'Android.
  Liaison à une interface (étape 3d) : réglage `torrent.interface`, `torrent::Binding` et
  `system_interface` ; le planificateur la surveille (`INTERFACE_CHECK`) et arrête les
  torrents quand elle manque ou change (génération de l'interface).
  Vidéo (SPEC 7.17, phase 5) : `media` (yt-dlp et ffmpeg en processus séparés ; Windows et
  Linux seulement), `media::openpgp` (signature des publications de yt-dlp, clé
  `media/yt-dlp-public.key`), `media::tools` (installation sur demande, empreintes,
  `tools/tools.json`, mise à jour de yt-dlp au plus une fois par jour),
  `media::extract` (`media.probe` : `yt-dlp -J`), `media::process` (arbre des processus tué :
  Job Object sous Windows, groupe sous Linux),
  `media::run` (exécution d'une vidéo : résolution, flux, sous-titres gardés à côté, fusion
  par ffmpeg), `store::media` (`media_jobs`, `media_streams` ; sous-titres : lignes avec
  `language`, migration 7) ; un flux direct est une tâche HTTP interne
  (`tasks.parent_id`, migration 6) téléchargée par `transfer::run` ; faux serveur de
  publications des tests : `testing::tools`.
  Détection des vidéos (SPEC 7.17, 0.2.2, 2026-12-08) : `media::auth` (`Referer`,
  `User-Agent`, `Cookie` de la page : `headers` de `media.probe` et de `task.add` avec `media`,
  `check_media_headers` ; cookies vers yt-dlp par un fichier Netscape de `tools/cookies/`,
  `0600`, effacé après chaque lancement, jamais en argument ; `complete` pour les requêtes du
  moteur), `media::hls` (liste HLS lue par le moteur : flux chiffré refusé partout,
  `hls::ENCRYPTED`, `drm` de `media.probe`) ; `extract::Page`, `run::refuse_encrypted`.
  Après l'essai réel du 2026-12-08 : titre donné à l'ajout qui nomme le fichier
  (`media_jobs.title`, migration 28), morceaux HLS simultanés (`run::fragment_count`,
  `--concurrent-fragments`, 16 au plus, limite de débit partagée), garde contre un yt-dlp
  figé (60 s sans octet, 3 relances, puis `NET_TIMEOUT` ; `media::Options::fragment_stall`) ;
  sortie de yt-dlp lue en octets (page de code de Windows, `testing::tools::fake_ytdlp_noisy`).
  HLS par le moteur (SPEC 7.17, décisions de l'utilisateur du 2026-12-11) : `media::hls::parse_media`
  (liste de morceaux d'une vidéo à la demande, sinon repli sur yt-dlp), `media::run::pieces`
  (morceaux à plusieurs à la fois en mémoire, écrits dans l'ordre à la suite du `.part`,
  avancement noté après vidage : `media_streams.pieces_*`, migration 29 ;
  `net::Client::get_piece` ; morceau de tête figé redemandé sur une autre connexion,
  `pieces::hedge_delay`, essai réel du 2026-12-11), réglage caché `media.engineHls` (`Flag::MediaEngineHls`),
  MPEG-TS seul recopié par ffmpeg (`run::looks_like_mpeg_ts`).
  Destinations documents (SPEC 7.5 bis, Android, restes d'Android étape B, 2026-12-13) :
  `export` (`DocumentHost` de l'hôte : créer, effacer, taille ; `Documents` de
  `transfer::Options`, dossier d'attente ; copie d'un seul flux en `post_processing` après
  `postproc::run`, journal `store::exports`, table `task_exports`, migration 30 ; faux hôte
  `FolderHost` des tests), `destTree` et `destLabel` de `task.add`, capacité `documents`,
  `EXPORT_FAILED` ; relecture SHA-256 du document sur le stockage de l'appareil, cache oublié
  (`DocumentHost::open_read`, `openDocument` de `NativeEngine`, 2026-12-14) ; banc `crash_export` (`aurod --fake-documents`, `--fake-documents-pace-ms`,
  contrôles de la copie dans `testing::Checker`).
  Miroirs (SPEC 7.7, phase 6) : `mirrors` (validation d'un miroir face à la référence :
  taille et échantillons ; en-têtes envoyés à chaque source), `store::sources` (ajout d'un
  miroir, état, refus, échecs) ; `task.addSource`. Répartition dans `transfer::pool` :
  une `Slot` par source (état, débit lissé, repos), `pick_slot`, `measure_slots`, miroirs
  validés pendant le téléchargement (`check_mirror`) ; le nombre de connexions vaut par
  source ; tests dans `transfer/mirror_tests.rs`. Le serveur de test `FileSite` a `shift` pour servir un
  autre fichier de même taille.
  Metalink (F-27, SPEC 7.7, étape 1d) : `metalink` (lecture des formats 4 et 3 par `quick-xml`,
  sans DTD ; noms nettoyés, sources triées par priorité, 16 au plus, empreinte la plus forte ;
  fuzzing par proptest), `Engine::read_metalink` (contenu ou adresse lue par le moteur),
  `AddTask::sub_dir` (dossiers créés sous la destination) ; méthodes `metalink.read` et
  `metalink.add` (une tâche par fichier choisi).
  Analyse de liens (F-29, F-31, SPEC 7.18, étape 2) : `linkscan` (liens d'une page HTML par
  un petit lecteur de balises, adresses écrites en clair, nom, extension et sorte ; fuzzing
  par proptest), `Engine::scan_page`, `Engine::probe_links` (tailles, 4 à la fois),
  `net::Client::fetch_page` ; méthodes `linkscan.run`, `linkscan.probe`, `task.addBatch`.
  Les filtres sont dans les clients (`crates/cli/src/links.rs`, page).
  Exploration d'un site (F-42, SPEC 7.18 bis, étape A du « Grabber », 2026-11-26) :
  `linkscan::crawl` (parcours en largeur, même hôte, 2 lectures à la fois et 250 ms,
  limites, `Judge` des pages, tâche `tokio` tenue par la connexion : `rpc::session::Ctx`,
  arrêtée à sa fermeture ; `POST /rpc` la refuse, `Peer::one_shot`), `linkscan::robots`
  (RFC 9309, fuzzing par proptest), `net::Client::fetch_text` (corps lu seulement pour une
  page web à une adresse acceptée), `Engine::crawl_slot` (4 au plus) et `crawl_login`
  (identifiants des sites, canal local seulement) ; méthodes `linkscan.crawl`,
  `linkscan.crawlResult`, `linkscan.cancel`, notification `linkscan.progress` ; CLI
  `auro links <page> --depth`.
  Copie d'un site (F-43, SPEC 7.18 ter, étape B du « Grabber », 2026-11-26) : tâche de sorte
  `site` (migration 18 : `tasks` refaite pour la sorte, `Migration::rebuild` ; tables
  `site_jobs` et `site_items`, `store::site` ; migration 19 : liens laissés en ligne par
  choix, état `ignored` et sa raison, `store::site::reason`, à part des échecs techniques ;
  migration 20 : mode `files`, filtres d'un projet, lancements `run`/`fetched_run`,
  validateurs, table `projects` ; mise à jour sur place, `Engine::update_site`,
  `store::site::begin_update`, SPEC 7.18 quater ; projets : `store::projects`,
  `scheduler::projects`, `Engine::set_project`, `run_project`, `schedule::next_at`), `site::html` (liens d'une page par rôle,
  réécriture octet pour octet), `site::css` (`url(…)`, `@import`), `site::layout` (de
  l'adresse au chemin : un dossier par hôte, `@paramètres`, `.html` et `.css` ajoutés),
  `site::run` (exploration avec le `Judge` de `linkscan::crawl`, lecture au fil de l'eau par
  `net::Client::open_get` dans le `.part`, 2 par hôte et 4 en tout, fichiers cochés en
  tâches HTTP internes, réécriture en `post_processing` depuis le brut, `delete_files`) ;
  `transfer::Options::site_spacing` (`aurod --site-spacing-ms` pour le banc) ; protocole
  (étape B2) : `site` de `task.add`, de `task.get` (`include: ["items"]`) et de
  `task.progress` (`Progress::site`), capacité `site` ; CLI `auro site` (`crates/cli` :
  `remote::add_site`, fichiers cochés par `links::find`) ; bureau et page (étape B3) : case
  « Copier le site pour la navigation hors ligne » de la boîte « Liens » (réglages de
  l'exploration lancée), ligne « Site : … » et ses éléments, section « Copie du site » des
  Propriétés, « Ouvrir » vers la page de départ ; projets (étape C3) : boîte « Projets », mode
  projet de la boîte « Liens » (« Enregistrer comme projet… »), ligne « Fichiers : … ».
  Interface distante (F-39, SPEC 7.19, étape 3) : `remote` (jetons et sessions, empreintes
  seules ; `remote::run`, l'écoute selon `remote.enabled` et `remote.listen`, lancée par
  `aurod`), `remote::server` (hyper et tokio-tungstenite : `/ws`, `POST /rpc`, `/login`,
  `/logout` ; `Host` et `Origin` vérifiés ; TLS hors de la boucle locale ; fuzzing des
  lecteurs de requêtes et clients lents dans `remote::fuzz`), `remote::page` (la page `ui/src` intégrée, `GET /session`), `remote::tls` (certificat
  fabriqué à côté de la base, `remote-cert.pem` et `remote-key.pem` lisible par l'utilisateur
  seul, 824 jours, refait à 30 jours ou quand un nom manque ; ou fourni par
  `remote.tlsCert` et `remote.tlsKey`), `winsec` (droits Windows réservés à l'utilisateur :
  canal nommé, clé), `store::remote`, `net::reach` (réseau public
  seulement : résolveur filtrant, `Client::restricted`), `Engine::restricted` (poignée
  d'une connexion à jeton : dossier des téléchargements, `tasks.public_only`),
  `rpc::serve_messages` (tout transport) ; méthodes `token.*` et `remote.status`.
  Plugins d'hébergeurs (F-41, SPEC 7.20, étape 4b) : `plugins` (`manifest` : section
  `auro-plugin` du `.wasm` ; `runtime` : wasmi, instance neuve, limites ; `fetch` : requêtes
  du plugin vers ses domaines, réseau public, cookies du site tenus par le moteur ;
  `watch` : lien expiré redemandé au plugin, poignée faible `scheduler::WeakEngine`),
  `store::plugins` (table `plugins`, migration 10 ; `tasks.plugin_page`, `plugin_id`),
  `store::headers::replace` ; méthodes `plugin.*`, `plugin` de `task.add` ; plugins
  d'essai en texte WebAssembly : `testing::plugin_files`.
  Journaux (N-12, phase 7) : `logs` (événements `tracing` en lignes JSON dans `logs/` à côté
  de la base, fichiers tournants `Rotating`, niveau `logs.level` suivi par `logs::follow`,
  `AURO_LOG` qui l'impose ; seuls nos modules y écrivent ; `scrub`, `collect` et
  `write_archive` pour le diagnostic) ; méthode `engine.diagnostic` ; installés par `aurod`
  et par l'hôte Android (`logs::init`).
  Proxy (F-07, phase 7) : `net::proxy` (modes, validation, chemin d'une connexion
  `route`, `apply` au client, variables d'environnement de yt-dlp), `net::Client` qui se
  refait quand le proxy change (génération partagée par ses copies), réglages `proxy.*`
  (`store::settings::proxy`, mot de passe au coffre, compté par `all_secret_refs`) ;
  méthodes `proxy.get`, `proxy.set` ; proxys de test HTTP et SOCKS5 : `testing::proxies`.
  Règles de rangement et commande de fin (F-32, F-34, SPEC 7.21, phase 7) : `rules`
  (critères, modèle de nom, dossier, validation ; types recopiés de `ui/src/model.js`,
  comparés par un test), `store::rules` (table `rules`, `tasks.rule_base` et
  `tasks.rule_id`, migration 11 ; `place_task` à la préparation de chaque sorte de tâche),
  `postproc` (`finish` à la place de `complete_task`, commande lancée par l'exécution du
  planificateur, état `post_processing` durable, `POSTPROCESS_FAILED`) ; méthodes
  `rules.list`, `rules.set`.
  Morceaux faux (F-12, SPEC 7.9, phase 7) : `pieces` (empreintes de morceaux d'un Metalink,
  plages des morceaux faux), `io::checksum::hash_pieces` (une lecture, fichier entier
  compris), `segmenter::reopen`, `store::pieces` (table `task_pieces`, migration 12 ;
  `start_round` : mise en cause des sources, segments rouverts, `verifying` vers `active`),
  `sources.bad_pieces`, `segments.source_id` noté par `transfer::pool` ; boucle de
  `transfer::execute` (`Finish::Redo`) ; tests dans `transfer/piece_tests.rs`, octets faux
  du serveur de test (`FileSite::corrupt`).
  FTP et FTPS (F-08, SPEC 7.22, phase 7, étape 6b) : `net::ftp` (suppaftp derrière
  `probe_as`, `get_range_as`, `get_all_as` ; `net::Body` en énumération ; `SIZE`, `MDTM`
  validateur, `REST`, `ABOR` ; réserve des connexions de commande `ftp::Shared` ; données
  toujours vers l'hôte de la commande ; TLS implicite ou `AUTH TLS` exigé avec un mot de passe,
  sauf `site_logins.allow_plain`, migration 13), `net::socks` (client SOCKS5 des connexions
  FTP), `net::parse_task_url` et `check_task_url` (HTTP(S) et FTP(S) ; `parse_url` reste
  HTTP(S) : miroirs, analyse de liens, plugins), identifiants de l'adresse rangés au coffre à
  l'ajout (`ftp::split_credentials`) ; tâches FTP de sorte `http`, une source, 4 connexions
  au plus en automatique ; serveur de test `testing::ftp` (libunftp, tests seulement).
  SFTP (F-08, SPEC 7.22, étape 6c) : `net::sftp` (russh et russh-sftp ; clé du serveur
  comparée à `HostKeys`, chargées de `ssh_host_keys` au démarrage, migration 14 ; clé inconnue
  ou changée gardée en attente en mémoire, `HOST_KEY_UNKNOWN` / `HOST_KEY_CHANGED` ; une
  connexion SSH par segment, réserve `sftp::Shared` ; identifiants à clé privée
  `site_logins.key_path`, `Auth::with_key`), `net::dial` (connexions TCP communes à FTP et
  SFTP : SOCKS5, réseau public), `store::host_keys` ; méthodes `hostkey.list`,
  `hostkey.accept` (relance les tâches bloquées), `hostkey.remove` ; CLI `auro hostkey`,
  `auro login set --key` ; serveur de test `testing::sftp` (russh, tests seulement).
  Rangement selon l'âge (phase 11, étape 4, SPEC §7.33, lot 1 le 2026-12-28) : action `age` des
  règles (`rules::AgeAction`, `AgeTo` : dossier ou corbeille, jamais d'effacement ; refusée sous
  Android), migration 40 (`tidy_files`, `history.trashed_at`, `trashed_rule`), `store::tidy`
  (`note_completed` dans `complete_task_in`, `forget_unruled` dans `rules::replace_all`, journal,
  bilan de 30 jours, `Mark` : taille et date), `scheduler::tidy` (`Timing`, passage par jour, `act`
  hors de la boucle, `recover` avant `claims::recover`, `Event::Tidied`, `Engine::tidy_files`,
  `tidy_keep`) ; import : `AGE_NOT_IMPORTED` ; essais : `aurod --tidy-day-ms`, `--tidy-pace-ms`,
  `--tidy-copy`, toujours avec `AURO_FAKE_TRASH`.
  Lot 2 (2026-12-29) : `scheduler::tidy::TidyView` (`Engine::tidy_views`, `tidy_of_task`,
  `tidy_keep_file`), `tidy.list`, `tidy.keep`, `tidy.done` (révision courante sans l'augmenter),
  `tidy` de `task.get`, `trashed` de `history.list`, capacité `tidy`, `rpc::tidy_json` (chemins
  sur le canal local seulement) ; événement `tidied` des notifications (`Happening::tidy`,
  `refused`) ; CLI `auro tidy`, `rules add --after-days`.
  Lot 3 (2026-12-29) : page (`rule-age…` et `syncRuleAge`, `d-tidy`, `tidy-box`, `hd-trashed` ;
  `loadTidy`, `renderTidySection`, `onTidyDone` ; `tidySummary`, `tidyWorthTelling` de
  `model.js`), bureau : `notice.rs` et `clipboard::notify` (commun avec le presse-papiers).
  Audit de la phase 11 (correctifs du 2026-12-30) : `mirrors::matches_part` (morceaux déjà reçus
  comparés à une nouvelle adresse, `Engine::same_content`, `EngineError::SourceContent`) ;
  `tasks::reserved_names` garde aussi l'ancien nom d'un fichier en cours de déplacement ou de
  rangement ; `tasks::replace_url` prend adresse, en-têtes et page ensemble.
  Lot 4 (essais, 2026-12-29) : `toast.rs` du bureau (clic d'une notification de Windows, panneau
  compris : adresse `aurodownloader:<jeton>` déclarée par `windows/hooks.nsh`, `opened::split_click`
  qui ignore tout ce qui la suit ; remplace `tauri-winrt-notification`), `refreshHistoryFiles` de
  la page.
  Fichiers contenus dans un torrent ou une copie de site (phase 12, étape 5, SPEC §7.37, lot 1
  le 2027-01-02) : `store::contents` (`save` dans la transaction qui écrit l'entrée, `inside`,
  `find`), migration 41 (`history_files` : une liste par tâche, sur sa dernière entrée), mot-clé
  `fichier:` (`What::File` ; `file` du jeu d'exemples), `task.findFiles` (hors de la boucle,
  capacité `findFiles`), `inside` de `history.list` ; un mot exclu ne regarde que l'entrée.
  Lot 2 (page) : `findListFiles` et `findFilesSoon` de `main.js`, `fileHits`, `insideOf`,
  `insideText`, `insideLines` de `model.js`, `.inside` des lignes, `hd-inside`.
  Lot 3 (Android) : `Inside` de `engine/Library.kt` (gardé par `Library.replace`), `insideText` et
  `insideLines` de `ui/Library.kt`, test `entreeTrouveeParSesFichiers`.
- `packaging/linux` (étape 8.6b) : archive pour serveur et NAS, `archive.sh <cible musl>`
  (`aurod` et `auro` statiques, vérifiés par `readelf` ; allocateur `mimalloc` sous musl seulement, `docs/MESURES.md` du 2026-12-05), `aurod.service` (service `systemd` de
  l'utilisateur ; aussi dans le `.deb`, désactivé, par `tauri.bundle.json`), `install.sh`
  (sans root, `--prefix`, `--no-service`, `--uninstall`), `README.txt`, `LISEZMOI.txt` ;
  travail `server` de `ci.yml` (construite et essayée) et de `release.yml`.
- `Dockerfile`, `compose.yaml`, `.dockerignore` et `packaging/docker` (étape 8.6c) : image du
  moteur seul (binaires de `archive.sh`, `debian:stable-slim`, `tini`), démarrage
  `entrypoint.sh` (`PUID`/`PGID`, `AURO_LISTEN`, `AURO_HOSTS` appliqués par la CLI, puis
  `aurod`), `auro` qui passe à l'utilisateur du moteur sous `docker exec` ; travail `docker`
  de `ci.yml` (construite et essayée, jamais publiée). Docker Desktop seulement sous Windows.
  Image publiée (phase 10, étape 6, lot 2, SPEC §7.31) : `.github/workflows/docker.yml`
  (`release: published` ou à la main avec l'étiquette d'une publication publiée ; source de
  l'étiquette, essai de ce commit ; amd64 et arm64 sur leurs machines ; envoi par empreinte,
  couches comparées à l'image essayée, puis étiquettes `X.Y.Z`, `X.Y`, `latest` ; GHCR, et
  Docker Hub si `DOCKERHUB_USERNAME`, `DOCKERHUB_TOKEN`, variable `DOCKERHUB_REPOSITORY` ;
  `X.Y.Z` jamais remplacée), `packaging/docker/essai.sh` (essai commun avec la CI),
  `packaging/docker/labels.sh` (étiquettes OCI en ligne de commande, pas dans le
  `Dockerfile`) ; `compose.yaml` prend `ghcr.io/auriciel21/aurodownloader:latest` ;
  `docs/PUBLICATION.md`, section 8. Première image publiée le 2026-12-25 (`v0.3.2`, lancement à
  la main ; Docker Hub `auriciel21/aurodownloader`) ; jamais de sortie de travail qui contient
  la valeur d'un secret (GitHub la retire).
- `third_party` : copies corrigées de `librqbit` et `librqbit-dualstack-sockets` (liaison à une
  interface sous Windows), branchées par `[patch.crates-io]` dans les deux espaces de
  travail, hors de l'espace de travail ; modifications et mise à jour dans
  `third_party/README.md`.
- `crates/daemon` (`auro-daemon`, binaire `aurod`) : le moteur en processus autonome, qui
  sert le protocole sur le point d'accès local.
- `crates/engine/migrations/` : migrations SQL numérotées, intégrées au binaire.
- `crates/cli` (`auro-cli`, binaires `auro` et `auro-relay`) : ligne de commande, cliente
  d'`aurod` (bibliothèque `auro_cli` : `client`, connexion, appels, démarrage d'`aurod`
  par `launch` ; `relay`, hôte de messagerie native de l'extension, SPEC 4.5 ; binaire
  `auro` : `remote`, commandes, et `display`), `video` (`auro video`). Le mode `direct` exécute une tâche avec la bibliothèque, sans moteur : les
  deux bancs l'utilisent, pour mesurer le transfert seul.
- Essais manuels de la CLI : toujours sur un point d'accès et une base d'essai
  (`--endpoint`, `engine start --db`), jamais sur le moteur réel de l'utilisateur ; finir
  par `engine stop` et vérifier qu'aucun `aurod` d'essai ne reste. Sous Windows,
  `--endpoint` est un chemin complet (`\\.\pipe\auro-essai-…`) ; `--no-start` sur toutes
  les commandes d'un script d'essai ; un script qui se trompe s'arrête avant d'en lancer un
  autre, et un script arrêté se vérifie (`Win32_Process`) : ses processus survivent à
  l'arrêt de la tâche. Incident du 2026-11-08 : un `auro list` d'essai au point d'accès
  invalide a démarré `aurod` sur la base réelle, migrée en version 3 (contenu intact,
  copie `auro.db.bak-v2`). Depuis, `aurod` refuse un point d'accès autre que celui par
  défaut sans `--db`, et la CLI ne démarre d'elle-même que le moteur par défaut.
- Garde de la base réelle (phase 12, étape 1, SPEC §4.6, 2026-12-31) : `paths::RELEASE_BUILD`
  (`AURO_RELEASE_BUILD=1` à la compilation, posée par `bundle.ps1` sauf `-Essai`, `bundle.sh` et
  `archive.sh`, vérifiée par `aurod --check-release-build`), `paths::check_database` (`aurod`
  avant le coffre, `direct::open_db` de la CLI), code 78 `launch::TEST_BUILD_EXIT` et
  `ConnectError::TestBuild`. Toute commande de ce fichier faite par `cargo run` ou `target` est
  donc une construction d'essai : `--endpoint` et `--db` obligatoires. Ne jamais poser la
  variable pour un essai, ni dans l'environnement de la machine ; tout nouveau programme qui
  ouvre une base appelle `check_database`. Les moteurs publiés jusqu'à la 0.5.0 ne l'ont pas.
- `apps/desktop` (`auro-desktop`, binaire `aurodownloader`) : application de bureau Tauri 2
  (SPEC 4.3), espace de travail Cargo à part (Tauri demande WebKitGTK 4.1, absent de
  l'Ubuntu 20.04 de WSL). `bridge` : liaison avec le moteur (démarrage d'`aurod`, session,
  abonnement, reconnexion, avancement suspendu fenêtre cachée), sans dépendre de Tauri ;
  `prefs` : préférences de l'interface (JSON, aucun secret) ; `files` : ouverture d'un
  fichier terminé, jamais d'un exécutable (SPEC 8.1), et de la page de départ d'une copie
  de site (`site_page`, commande `open_site` : page HTML dans le dossier de la copie, sans
  en sortir ; étape B3) ; `opened` : liens magnet et
  `.torrent` reçus (arguments, relance, glisser-déposer), lus pour le moteur ; `links` :
  association aux liens magnet et aux `.torrent` (option, désactivée par défaut ; ses tests
  n'écrivent que sous `HKCU\Software\AuroDownloaderEssai` ou dans un dossier temporaire ;
  ne jamais l'activer pour de vrai sans l'accord de l'utilisateur) ; `clipboard` : liens
  copiés (F-30, option désactivée par défaut ; notification du système, clic vers
  « Ajouter » ; sous Windows, une variante lancée depuis `target` notifie sous le nom de
  PowerShell) ; `qr` : matrice du QR code de l'accès à distance (étape 3d, rubrique des
  Options ; la page la dessine) ; plugins (étape 4c) : `pick_plugin` et `opened::read_plugin`
  (`.wasm` choisi, lu en base64 pour le moteur, jamais exécuté par l'application), rubrique
  « Plugins » des Options de la page. SFTP (étape 6d) : `pick_key` (fichier de clé privée choisi,
  relu par le moteur), section « Clé du serveur SSH » des Propriétés et clés SSH des Options
  dans la page. `update` (étape 8b, SPEC 4.6) : mise à jour signée par
  `tauri-plugin-updater` (commandes `update_*`, au plus une fois par jour, installée sur
  accord ; `.deb` averti ; construction sans paquet jamais ; clé publique vide dans
  `tauri.conf.json` tant que l'utilisateur ne l'a pas créée ; essais par `AURO_UPDATE_KIND`
  et `AURO_UPDATE_ENDPOINT`), rubrique « Mises à jour » d'Options › Général et boîte
  « Nouvelle version » de la page. Paquets : `bundle.ps1`,
  `bundle.sh`, `tauri.bundle.json` (ajoute `aurod` et `auro`, et le dossier `extensions` :
l'extension sans ses tests, copiée par les deux scripts dans `target/extensions`, avec
`extensions-readme.txt` ; `.xpi` signé par `AURO_FIREFOX_XPI` ; commande `open_extensions`,
`files::extensions_dir`, jamais sous une AppImage ; SPEC 4.5, 2026-12-02), `windows/hooks.nsh`
  (arrêt du moteur, effacement des données sur demande), `icons/icon.svg` (source des
  icônes).
- `ui` : la page web de l'application, destinée aussi à l'interface distante (F-39). `src/web.js`
  (hôte WebSocket de la page servie par le moteur, étape 3c ; éléments marqués `data-needs` selon
  la portée et l'hôte),
  `src/model.js` (instantané, notifications et révisions, SPEC 6.10 ; vues de
  l'arborescence, types de fichier, tri des colonnes), `src/i18n.js` (français source,
  anglais), `src/host.js` (services de l'hôte), `src/main.js` (fenêtre principale :
  barre d'outils, arborescence, tableau à sélection multiple, menu contextuel,
  propriétés, options) ; tests `node --test` dans `tests/`. Accessibilité (étape 7a) :
  `tests/axe.test.js` (balisage, chaque boîte), `tests/live.test.js` (la vraie page et un
  faux moteur par `window.__TAURI__`, focus au clavier), `tests/contrast.test.js`
  (couleurs de `style.css`) ; axe-core et jsdom en dépendances de développement npm
  (`package-lock.json`, `node_modules` hors du dépôt, jamais livrés).
- Essais manuels de l'application : `--endpoint`, `--db` et `--prefs` d'essai (elle lance
  `aurod` avec les deux premiers), jamais le moteur ni les préférences réels ; ne pas
  toucher au démarrage avec la session (clé `Run` de l'utilisateur) ; finir par
  `engine stop` sur ce point d'accès. Pour essayer sans fermer l'application de
  l'utilisateur : la construire avec l'identifiant d'essai (`cargo tauri build --no-bundle
  --config tauri.essai.json`), qui a sa propre instance unique et ne se met jamais à jour
  (clé publique vide dans `tauri.essai.json`, même en installateur d'essai : sinon il
  installerait la vraie version par-dessus). Depuis le 2026-11-24 (audit C23), elle refuse
  de démarrer sans `--endpoint`, `--db` et `--prefs`. Ne jamais arrêter les
  processus `aurodownloader` ou `aurod` par leur nom : seulement ceux de `target\` ou du
  dossier d'essai (celui de l'utilisateur porte le même nom).
- L'utilisateur se sert de l'application installée (depuis le 2026-11-07) : instance
  unique, donc un essai de l'application ne démarre pas tant que la sienne est ouverte
  (il lui passe la main et se ferme). Ne jamais fermer ni piloter la sienne, ni toucher à
  son moteur (`\\.\pipe\aurodownloader-<utilisateur>`) ; lui demander de la quitter s'il
  faut un essai de l'interface.
- Essais d'un installateur Windows : toujours l'installateur d'essai (`bundle.ps1 -Essai`,
  « AuroDownloader Essai ») : l'installateur normal partage les clés de registre
  (désinstallation, dossier mémorisé) et les raccourcis d'une vraie installation, et sa
  désinstallation d'essai les efface (incident du 2026-11-07, réparé à la main). Relever
  avant, et rétablir après, les clés `NativeMessagingHosts\org.aurodownloader.relay`,
  communes aux deux. `/S /D=<dossier d'essai>` (jamais le dossier par
  défaut, qui est aussi celui des données réelles), lancé avec `USERNAME` changé dans
  son environnement (ses crochets arrêtent le moteur du point d'accès par défaut, dérivé
  de `USERNAME` : sinon ils arrêteraient le moteur réel de l'utilisateur), application
  installée lancée avec `--endpoint`, `--db` et `--prefs` d'essai ; finir par la
  désinstallation (`/S`) et vérifier que la clé `Run` de l'utilisateur n'a pas changé, et
  que les clés `NativeMessagingHosts` du relais sont revenues à leur état d'avant.
- Essais d'une action de fin (veille, extinction) : toujours avec un `aurod` d'essai lancé
  à la main avec `--simulate-power` avant l'application (qui s'y connecte au lieu d'en
  lancer un), et vérifier sa ligne de commande ; jamais avec un `aurod` qui pourrait
  éteindre la machine de l'utilisateur.
- `extension` : extension navigateur (SPEC 4.5, F-37), Manifest V3 pour Firefox, Chrome et
  Edge ; `decide.js` (décision de capture, `.torrent` et liens magnet, filtre par type : catégories
  recopiées de `ui/src/model.js`, nom attendu par `background.js` sous Chrome et Edge ; testée par
  `node --test extension/tests/*.test.cjs`), `background.js`, `content.js` (clic avec Alt, clic sur un
  lien magnet), `popup.*` et `video.js` (fenêtre de l'icône : vidéo de la page ; qualités
  recopiées de `ui/src/model.js`, comparées par les tests), `options.*`, `_locales` (en, fr).
  Détection des vidéos (0.2.2) : `sniff.js` (fonctions pures : flux repéré dans une réponse,
  liste d'un onglet, en-têtes ; `tests/sniff.test.cjs`), `webRequest` sans blocage et
  `storage.session` dans `background.js` (messages `streams` et `probe` de la fenêtre de
  l'icône), option `sniffVideos`.
  Contenu d'une archive (étape 9.5c) : `archive.js` (extensions, motifs du menu, tri, filtre,
  alertes ; recopié de `ui/src/model.js`, comparé par `tests/archive.test.cjs`, textes des
  `_locales` comparés à ceux de `ui/src/i18n.js`), page `archive.html` et `archive-page.js`
  (clé `?id=` seule ; messages `archiveList`, `archiveDownload` acceptés de cette page
  seulement), entrée `auro-archive` du menu ; navigation privée sous Chrome et Edge : message
  `archivePrivate` vers `content.js` (boîte d'alerte).
  Liens de la page ouverte (phase 10, étape 5, lot 3, SPEC §7.30) : `links.js` (`collect` injectée
  par `chrome.scripting.executeScript` dans tous les cadres, `frameDocuments`, `fitMessage` :
  limites du moteur et 20 Mio de JSON pour le relais ; `tests/links.test.cjs`), `sendLinks` de
  `background.js` (menus `auro-links-page`, `auro-links-selection`, commande `auro-links`,
  message `links` de la fenêtre de l'icône), bouton `send-links` et ligne `links-status` de
  `popup.html` ; permission `scripting` ; essais 49 à 58 de `docs/ESSAI-EXTENSION.md`.
  Navigation privée en mémoire seulement (phase 10, étape 6, lot 1, SPEC §7.31) : `privately`
  de `submit`, `hand`, `handTorrent`, `videoSource` (jamais `last`) ; adresses déjà téléchargées
  d'une fenêtre privée dans `chrome.storage.session` (`alreadyPrivate`, marque `private`),
  rendues par le message `already` (avec `incognito`) à la fenêtre de l'icône d'une fenêtre
  privée seulement, oubliées avec la session privée (`privateSession` : fenêtres privées vues,
  regardées à chaque lecture, Edge n'annonçant pas toujours la dernière fermée) ; essais
  59 à 63 de `docs/ESSAI-EXTENSION.md`.
  Installer et mettre à jour (phase 12, étape 2, SPEC §7.34) : lot 1, Firefox (2026-12-31) :
  `update_url` du manifeste (sous `gecko` seulement, jamais à la racine) vers
  `releases/latest/download/firefox-updates.json`, écrit par `scripts/firefox-updates.mjs`
  dans `release.yml` (sans `.xpi` signé, celui de la publication précédente est repris) ;
  `web-ext lint --self-hosted`. Lot 2 (2026-12-31) : rubrique « Navigateurs » d'Options ›
  Général (`loadBrowsers`, `renderBrowsers`, `installInBrowser` ; bureau : `browsers.rs`,
  commandes `browsers`, `install_extension` ; navigateur lancé sans variables `AURO_*`).
  Lot 3 (2026-12-31) : `docs/CONFIDENTIALITE.md` et `docs/PRIVACY.md` (à tenir à jour quand ce
  que l'extension lit, transmet ou garde change), `docs/boutique/EDGE.md` (fiche, permissions
  justifiées, comparées au manifeste par un test), `scripts/extension-edge.mjs`
  (`_edge.zip` : manifeste sans `key` ni Firefox), rappel des droits de la fenêtre (`rights`).
  Lot 4 (2026-12-31) : identifiant de la boutique d'Edge `imjdijcnbofdjdglflbkcdpibchapipn` dans les
  deux `native-messaging/*/chromium.json` (l'ancien reste, pour le dossier) et dans `EDGE_PAGE`
  de `browsers.rs`, comparés par un test ; `install_extension(browser)` ; fiche à ne publier
  qu'après la version de l'application qui l'admet.
  Accessibilité (étape 7b) : `tests/a11y.test.cjs` (axe-core et jsdom pris dans `ui/node_modules`).
  Contrôle et signature par Mozilla (2026-12-02) : `scripts/web-ext` (web-ext figé par son
  `package-lock.json`, outil seulement) ; `web-ext lint` dans la CI, `web-ext sign --channel
  unlisted` dans `release.yml` (travail `extension`, secrets `AMO_JWT_ISSUER` et
  `AMO_JWT_SECRET`, créés par l'utilisateur ; `docs/PUBLICATION.md`, section 7) ; publication :
  `_extension.zip`, et `_firefox.xpi` signé.
  `AURO_ENDPOINT` remplace le point d'accès par défaut (`paths::endpoint`) : un navigateur
  d'essai lancé avec lui fait parler le relais à un moteur d'essai.
- `AURO_DAEMON` : jamais dans l'environnement d'une application d'essai qui peut ouvrir un
  navigateur (celui-ci en hérite, puis le vrai relais lance l'`aurod` d'essai sur la base réelle :
  incident du 2026-12-29, base migrée de 38 à 40, contenu intact). En fin d'essai avec un
  navigateur : le faire fermer entièrement, puis vérifier en lecture seule que la version du
  schéma de la base réelle n'a pas changé.
- Essais de l'extension : jamais dans les profils de navigateur de l'utilisateur. Un profil
  d'essai Edge se connecte de lui-même à son compte Microsoft et synchronise : ne pas
  l'utiliser. Chrome de marque ignore `--load-extension` ; Chrome for Testing a été refusé
  par la session (exécutable téléchargé). Essai automatisé : simuler le navigateur
  (`tools/fake_browser.py` du bloc-notes : clé de registre, manifeste, relais) ; l'essai
  dans un vrai navigateur revient à l'utilisateur. IDM, installé, intercepte certains
  téléchargements avant l'extension et ouvre ses propres fenêtres.
- `crates/android` (`auro-android`, `libauro_android.so`) : le moteur dans le processus de
  l'application Android (SPEC 4.4) : `Host` (runtime, moteur, connexion JSON-RPC dans le
  processus, testé partout) et `jni_glue` (Android seulement : `NativeEngine.startEngine`, `send`,
  `stop`, rappel `onMessage` ; initialise `rustls-platform-verifier`, puis
  `net::platform_tls_ready`) ; coffre des secrets (phase 10, étape 2, lot 1) : `Host::start` reçoit la clé
  du coffre en fichier gardée par l'application (`vault_key`, `secrets::Vault::file_with_key`, coffre
  illisible mis de côté), `vaultSetAside` ; destinations documents (SPEC 7.5 bis, étape B3) : `documents`
  (Android seulement, `DocumentHost` par les méthodes statiques `createDocument`,
  `deleteDocument`, `documentSize` de `NativeEngine`) et `reply` (leurs réponses, testé
  partout).
- `apps/android` : application Android (Gradle 8.14.9, AGP 8.13.2, Kotlin 2.5 ; projet à part,
  hors de l'espace de travail Cargo). `app/build.gradle.kts` compile la bibliothèque par
  Cargo et le NDK (tâches `cargoBuild-<abi>`, arm64 par défaut ; `-PauroAbis=arm64-v8a,x86_64`
  pour l'émulateur x86_64 de la CI) et prend la partie Kotlin de
  rustls-platform-verifier (groupe `org.rustls`) à la version de `Cargo.lock`.
  `ci-instrument.sh` : tests instrumentés de la CI (accessibilité, `StorageTest`,
  `DocumentsTest` avec le fournisseur de documents d'essai `EssaiDocuments` de l'APK de
  débogage, `src/debug`, SPEC 7.5 bis ; serveur commun `Essais.kt` ; APK
  installés, `am instrument`, résultat lu, journal de l'application joint en échec ;
  `ANDROID_SERIAL` pour viser un appareil). Signature de l'APK de publication par
  l'environnement (`AURO_KEYSTORE`, `AURO_KEYSTORE_PASSWORD`, `AURO_KEY_ALIAS`,
  `AURO_KEY_PASSWORD`), jamais de clé dans le dépôt.
  Nouvelle version (phase 12, étape 3, SPEC §7.35, 2027-01-02) : `Updates.kt` (`latest.json`,
  champ `android` écrit par `scripts/latest-json.mjs` ; APK téléchargé par le moteur dans
  `files/updates/<version>`, puis installateur d'Android ; ménage au démarrage suivant),
  `ui/Update.kt` (`UpdateBanner`, `UpdateDialog`, `UpdateSettings`), tests `UpdatesTest` ; essais :
  `-PauroEssai=<version>` (APK de débogage `org.aurodownloader.essai`, à côté de l'application
  de l'utilisateur) et `--es update <adresse d'un latest.json>`.
  `local.properties` (chemin du SDK, non versionné). `AuroApp` (moteur démarré une fois
  par processus, dossier par défaut `Download/AuroDownloader`, dossier choisi par le sélecteur
  du système et traduit en chemin, essai d'écriture (`acceptFolder`, 2026-12-02), sinon
  destination document `Destination.Tree` (permission gardée, nom lisible, préférences
  `folder`, torrents vers le dossier par défaut ; SPEC 7.5 bis, 2026-12-13), indexation par
  `MediaScannerConnection`, actions) ; `engine/` : `NativeEngine`, `EngineClient` (client
  JSON-RPC Kotlin), `Downloads` (état des tâches pour Compose, mêmes règles de révision que
  `ui/src/model.js`) ; `ui/` : `Screens` (liste, détails, réglages, ajout ; Material 3),
  `Format` ; bibliothèque (phase 10, étape 1) : `engine/Library.kt` (`Library`,
  `HistoryEntry`, `libraryParams`, `LibraryStats`), `engine/VaultKey.kt` (clé du coffre chiffrée par le Keystore, `files/vault.key`, phase 10,
  étape 2), `ui/Library.kt` (onglets `MainTabs`,
  `LibraryScreen`, `EntryScreen`, `StatsScreen`) ; comptes et réglages (phase 10, étape 2,
  lot 3) : `engine/Accounts.kt` (identifiants, clés SSH, notifications, export et import),
  `ui/Accounts.kt` (rubrique « Comptes et réglages », « À propos »), clés privées copiées
  dans `files/keys/` (`AuroApp.copyKey`, `forgetKey`) ; projets (lot 4) : `engine/Projects.kt`
  (`Project`, `projectParams` qui garde les champs non montrés, `TYPE_EXTENSIONS` et
  `DEFAULT_EXCLUDE` comparés par des tests Rust), `ui/Projects.kt` (onglet « Projets », éditeur),
  projets suivis par `Downloads` ; compléments (phase 11, étape 3, SPEC §4.4) :
  tags, note et VirusTotal des détails (`taskId` de `history.list`, `VirusTotalButton`,
  `VirusTotalScreen`), `engine/Metalink.kt` et `ui/Metalink.kt` (`MetalinkSheet`,
  `MetalinkDialog`, `SourcesSection`, « Ajouter un miroir… » ; destination document :
  `destTree` et `destLabel` de `metalink.add`), `engine/Links.kt` et `ui/Links.kt` (`LinkScan`,
  `LinksScreen` ; alias `.ScanLinks` du menu Partager, `ShareActivity.SCAN_ALIAS`), états
  `metalink` et `linkScan` gardés par `AuroApp` (rotation) ; contenu d'une archive (étape 9.5c) :
  `ui/Archive.kt` (`ArchiveScreen`,
  `ArchiveSource`, extensions comparées par `extension/tests/archive.test.cjs`), boutons
  « Voir le contenu » de l'ajout, des détails et des fichiers d'un torrent ; textes dans
  `res/values` (français) et `values-en` ; icône adaptative
  vectorielle (`mipmap-anydpi-v26/ic_launcher.xml`, `drawable/ic_launcher_*`), recopiée de
  `apps/desktop/icons/icon.svg`. `MainActivity` : Compose,
  `--es url <adresse>` (essais), ouverture par `FileProvider`. `ShareActivity` : liens
  partagés ou ouverts (activité sans fenêtre, toujours neuve ; liens magnet et `.torrent`
  depuis l'étape 5e, lus par `AuroApp.readTorrent`). `Background` (SPEC 7.15) :
  dit au moteur si le réseau est utilisable (`engine.setNetwork`), demande la protection
  d'Android (`Transfers.kt` : `TransferJob`, transfert lancé par l'utilisateur, Android 14
  et plus ; `TransferService`, Android 8 à 13), notifications, « Wi-Fi seulement »,
  redémarrage (`BootReceiver`). Le moteur Android démarre sans réseau utilisable.
- `scripts/winget.mjs` et `.github/workflows/winget.yml` (phase 12, étape 4, SPEC §7.36,
  2027-01-02) : fichiers winget d'une publication (`Auriciel.AuroDownloader`), validés et
  essayés (installation, réinstallation, désinstallation) sur une machine de GitHub, jamais sur
  le poste de l'utilisateur ; proposés à Microsoft par lui (`docs/PUBLICATION.md`, section 10).
  Captures des README : `docs/guide/images`. `windows/hooks.nsh` : tout choix « vrai ou essai »
  passe par la macro `AURO_SETUP`, jamais au premier niveau (`PRODUCTNAME` n'y est pas défini ;
  défaut de toutes les versions jusqu'à la 0.5.0).
- `.github/workflows/` (étape 8, SPEC 4.6) : `ci.yml` (8a : moteur et bureau sous Windows,
  Linux et ARM64 natif, page, extension et scripts, licences, Android sur l'émulateur
  (Android 8.0, 10, 13 et 14 : travail `android-emulator`, 2026-12-12) ;
  banc de performance le lundi) ; `release.yml` (8c : étiquette `v0.x.y`, paquets de toutes
  les plateformes, SignPath facultatif, signature des mises à jour après Authenticode, APK
  signé, brouillon de publication avec `latest.json` et `SHA256SUMS` ; premier passage réussi
  avec `v0.1.0`, publiée le 2026-12-02 ; publications immuables). Dépôt GitHub `auriciel21/AuroDownloader` (public, créé vide par l'utilisateur le
  2026-11-25 ; poussé par lui seul). `scripts/version.sh` (version des cinq
  fichiers, `--check` pour la publication), `scripts/latest-json.mjs` (tests dans
  `scripts/tests`). Procédure du mainteneur (dépôt, clés, secrets, SignPath, publication) :
  `docs/PUBLICATION.md` ; clés et secrets créés par l'utilisateur seul, jamais par Claude.
- Essais Android : tablette Teclast T70 (Android 15, `adb -s <série de la tablette>`) et
  téléphone Galaxy S25 Ultra (Android 17, `adb -s <série du téléphone>` ; antivirus AVG installé, qui signale l'application à l'installation : ne pas toucher à sa fenêtre) ; messages du moteur par
  `adb logcat -s AuroDownloader:I`. Sous Git Bash, `MSYS_NO_PATHCONV=1` pour les chemins
  passés à `adb shell`.
  Liens d'essai : `am start -a android.intent.action.VIEW -d <adresse> -t
  application/octet-stream`, une adresse différente à chaque fois (paramètre `?essai=…`).
  « Wi-Fi seulement » exige le Wi-Fi ou l'Ethernet, facturé ou non, depuis le 2026-11-24
  (audit C17) : `cmd netpolicy set metered-network <SSID> true` ne le simule plus (un Wi-Fi
  facturé passe) ; il s'essaie sur le téléphone en données mobiles, Wi-Fi coupé. Sinon,
  relever avant (`cmd netpolicy list wifi-networks`) et remettre ensuite (`undefined`). adb ne peut
  pas envoyer `BOOT_COMPLETED` sur la tablette : vrai redémarrage par `adb reboot`, seulement
  avec l'accord de l'utilisateur ; l'annonce n'arrive qu'après son déverrouillage (code de
  l'utilisateur, jamais saisi par adb). « Tout mettre en pause » : `cmd statusbar
  expand-notifications`, déplier le groupe puis la notification (`uiautomator dump`). Le
  volet montre les notifications privées de l'utilisateur : ne rien en citer. Finir par `pm clear org.aurodownloader` et
  supprimer `Download/AuroDownloader`.
- `experiments/android-saf` : essai de faisabilité Android (application Java minimale,
  construite sans Gradle par `build.sh --install`) ; ne fait pas partie du produit.
- `experiments/desktop` : prototypes Qt Quick (`qt`, CMake et Qt 6 MSVC dans `C:\Qt`) et
  Tauri (`tauri`, hors de l'espace de travail Cargo) de l'application de bureau, au
  périmètre identique, et leurs mesures (`README.md`) ; ne font pas partie du produit.
- `experiments/torrent` : prototype torrent (phase 5, étape 2) : `rqbit` (librqbit, hors de
  l'espace de travail Cargo, compilé sous WSL Ubuntu), `libtorrent/lt_proto.py` (liaisons
  Python dans un environnement de la distribution Ubuntu-24.04), scripts `run.sh` et
  `magnet.sh` (`PROTO_DIR`), mesures dans `README.md`. Essais sur l'essaim Debian
  seulement, envoi limité, arrêt sans partager ; mesurer sous WSL (sous Windows, un port
  d'écoute fait apparaître la fenêtre du pare-feu).
- `experiments/plugins` : prototype des plugins (phase 6, étape 4a) : `sample` (plugin
  d'essai, `wasm32-unknown-unknown`, exports hostiles), `host` (wasmtime ou wasmi selon
  `--features`, sans eux binaire de référence), espace de travail Cargo à part ; mesures et
  décision (wasmi) dans `README.md`. Ne fait pas partie du produit.
- `experiments/ftp` : prototype FTP, FTPS et SFTP (phase 7, étape 6a) : `proto` (suppaftp,
  russh et russh-sftp ; `serve-ftp`, serveur libunftp local), espace de travail Cargo à
  part ; essais réels (`test.rebex.net`, FTP anonymes) et mesures dans `README.md`. Ne fait
  pas partie du produit.
- `plugins` : plugins d'hébergeurs d'exemple (étape 4d), espace de travail Cargo à part
  (`wasm32-unknown-unknown`) : `archive-org` (éléments d'Internet Archive par l'interface
  `archive.org/metadata`), module `auro.rs` recopiable (interface version 1), manifeste rangé
  par `#[link_section = "auro-plugin"]` ; guide de l'auteur dans `README.md`. Tests sur la
  machine (`cargo test`), licences par `cargo deny --manifest-path plugins/Cargo.toml
  --config deny.toml check licenses`.

## Commandes

```
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
# Licences des dépendances (deny.toml ; cargo install cargo-deny --locked) :
cargo deny check licenses
cargo deny --manifest-path apps/desktop/Cargo.toml --config deny.toml check licenses
cargo run -p auro-cli -- db migrate auro.db
cargo run -p auro-cli -- probe https://deb.debian.org/debian/README
# Client du moteur. Une construction d'essai refuse la base par défaut (SPEC 4.6) : démarrer
# d'abord un moteur d'essai (--endpoint et `engine start --db`), puis `engine stop`.
cargo run -p auro-cli -- get https://deb.debian.org/debian/README -o .
cargo run -p auro-cli -- add <url>… --paused ; list ; resume <id>… ; watch ; remove <id>… ; engine stop
cargo run -p auro-cli -- restart <id>… --delete-files   # retélécharger depuis le début
cargo run -p auro-cli -- move <id> -o <dossier> -n <nom>   # déplacer, renommer
cargo run -p auro-cli -- refresh <id> <nouvelle-url>       # lien expiré
cargo run -p auro-cli -- get <url> --mirror <url>… ; mirror <id> [<url>]   # miroirs
cargo run -p auro-cli -- metalink <fichier.meta4|adresse> ; get <fichier.meta4> --select 0,2   # Metalink
cargo run -p auro-cli -- links <page|liste.csv|-> -e iso,zip --min-size 10M ; links … --add -o .
cargo run -p auro-cli -- links <page> --depth 2 --max-pages 300 -e pdf ; links … --add --tree -o .
cargo run -p auro-cli -- site <page> -o . --depth 2 --max-volume 500M ; site <page> -e pdf,zip   # copie hors ligne
cargo run -p auro-cli -- project add <page> --name Docs -e pdf --at 03:30 --days 1-5 ; project list ; project run Docs --wait ; project remove Docs
cargo run -p auro-cli -- project add <page> --name Veille -e pdf --every 2h --new-only   # surveiller une page
cargo run -p auro-cli -- project add <flux|page> --name Podcast --feed --first 3 -e mp3 --every 1h ; project run Podcast --wait
cargo run -p auro-cli -- project add <chaîne> --name Chaîne --feed --video --quality 720 --subs fr --title épisode   # abonnement vidéo
cargo run -p auro-cli -- settings export -o reglages.json ; settings import reglages.json ; settings import reglages.json --yes
cargo run -p auro-cli -- project pause Docs ; project resume Docs
cargo run -p auro-cli -- notify add ntfy https://ntfy.sh/<sujet> --name Téléphone --events failed,new,disk --token ; notify ; notify test Téléphone
cargo run -p auro-cli -- login set <site> -u <nom> ; login list ; login remove <site>
cargo run -p auro-cli -- token create <nom> --scope control ; token list ; token revoke <nom|id>
cargo run -p auro-cli -- plugin install <fichier.wasm> [--yes] ; plugin list ; plugin resolve <page>
cargo run -p auro-cli -- plugin add <page> --select 0,2 -o . ; add <page> --no-plugin
# Plugin d'exemple (dans plugins ; cible : rustup target add wasm32-unknown-unknown) :
cargo test ; cargo build --release --target wasm32-unknown-unknown
cargo run -p auro-cli -- remote enable --listen 127.0.0.1:7380 ; remote ; remote disable
cargo run -p auro-cli -- remote hosts nas.maison ; remote cert --file c.pem --key k.pem ; remote cert --generated
cargo run -p auro-cli -- add <url> --checksum sha256:<hex>   # ou la valeur seule
cargo run -p auro-cli -- checksum <id> <empreinte> ; checksum <id> --clear
cargo run -p auro-cli -- history [texte] [--tag T] [--csv] ; history --clear
cargo run -p auro-cli -- history edit <id> --tags a,b --note "…" ; config history.keepDays 365
cargo run -p auro-cli -- history --type documents --site exemple.org --min-size 1M --since 2026-01-01 ; history locate <id> <fichier>
cargo run -p auro-cli -- history 'site:debian.org ext:iso >1G depuis:30j -brouillon "mot à mot"'   # recherche à syntaxe
cargo run -p auro-cli -- stats ; stats 'site:debian.org depuis:1a' --json   # statistiques de la bibliothèque
cargo run -p auro-cli -- archive <adresse|fichier|id> [--all] [--json]   # contenu d'une archive
cargo run -p auro-cli -- extract <fichier|id> [--history] [--yes] ; extract --list ; extract --cancel <id>   # extraction
cargo run -p auro-cli -- extract <fichier|id> --password-stdin < mdp.txt ; extract <fichier> --no-password   # chiffrée
cargo run -p auro-cli -- scan use clamav ; scan on ; scan ; scan run <id> ; scan run <id> --history ; scan off   # antivirus
cargo run -p auro-cli -- scan use custom --exec <programme> --arg {chemin} --timeout 600
cargo run -p auro-cli -- scan key ; scan virustotal <id> ; scan virustotal <id> --history ; scan key --clear
cargo run -p auro-cli -- schedule set --days 1-5 --from 23:00 --to 07:00 --then sleep ; schedule list
cargo run -p auro-cli -- dir <dossier> ; dir --reset   # dossier des ajouts sans dossier (extension)
cargo run -p auro-cli -- add <url> -H "Referer: …" -H "Cookie: …"   # Cookie : coffre du système
cargo run -p auro-cli -- add fichier.torrent ; files <id> --select 0,2-4 ; limit --upload 500K
cargo run -p auro-cli -- config ; config torrent.ratioLimit 1.5 ; config media.autoUpdate false
cargo run -p auro-cli -- config logs.level debug ; diagnostic ; diagnostic --save diag.zip
cargo run -p auro-cli -- proxy ; proxy manual socks5://hôte:1080 --except localhost -u moi ; proxy none ; proxy system
cargo run -p auro-cli -- rules ; rules add --type video --folder Vidéos --rename "{date} {nom}.{ext}" ; rules remove 1
cargo run -p auro-cli -- rules add --exec /usr/bin/clamscan --arg {chemin} --timeout 600 ; get <url> --auto
cargo run -p auro-cli -- rules add --type video --after-days 30 --archive-to Archives ; rules add --after-days 90 --then-trash ; tidy ; tidy keep <id>
cargo run -p auro-cli -- video tools --install ; video info <page> ; video get <page> --subs fr,en
# Pages de manuel (docs/man, étape 9a) : refaites après tout changement des commandes ;
# sans la variable, le test vérifie qu'elles sont à jour (et la liste du .deb) :
AURO_UPDATE_MAN=1 cargo test -p auro-cli -p auro-daemon man_pages
# Sans moteur (bancs, dépannage) : la bibliothèque sur une base donnée.
cargo run -p auro-cli -- direct --db essai.db get https://deb.debian.org/debian/README -o .
cargo run -p auro-daemon -- --db essai.db   # moteur ; Ctrl-C l'arrête proprement
# Vidéo : installation réelle des outils depuis les publications officielles (Internet,
# rien n'est exécuté) :
# … et yt-dlp sur des pages de vidéos sous licence libre (outils gardés dans AURO_TOOLS_DIR) :
AURO_TOOLS_DIR=<dossier> cargo test -p auro-engine --lib -- --ignored real_probe --nocapture
# … et vidéos fabriquées par ffmpeg, servies en local et téléchargées (sans Internet) :
AURO_TOOLS_DIR=<dossier> cargo test -p auro-engine --lib -- --ignored real_local --nocapture
# … et vidéos libres réelles téléchargées jusqu'au bout, sous-titres et HLS compris
# (PeerTube, Commons, Archive, Framatube ; une centaine de Mio) :
AURO_TOOLS_DIR=<dossier> cargo test -p auro-engine --lib -- --ignored real_free --nocapture
# FTP (AUTH TLS) et SFTP réels vers test.rebex.net par le proxy SOCKS5 de test (Internet) :
cargo test -p auro-engine --lib -- --ignored real_socks5_rebex --nocapture
# Fuzzing du serveur de l'interface distante, version longue (requêtes abîmées) :
AURO_FUZZ_CASES=5000 cargo test -p auro-engine --lib remote::fuzz -- --nocapture
# Banc de reprise sous arrêt brutal, version longue (la courte tourne avec cargo test) :
AURO_CRASH_CYCLES=1000 AURO_CRASH_SIZE=1073741824 AURO_CRASH_SECONDS=8 \
  cargo test --release -p auro-cli --test crash_resume -- --nocapture
# Banc de reprise du moteur autonome (aurod tué pendant que plusieurs tâches tournent ;
# la version courte tourne avec cargo test) :
AURO_CRASH_CYCLES=150 cargo test --release -p auro-daemon --test crash_daemon -- --nocapture
# Banc de reprise des torrents (aurod tué pendant que plusieurs torrents se téléchargent
# depuis un pair local, écritures perdues simulées ; aurod --torrent-peers) :
AURO_CRASH_CYCLES=150 cargo test --release -p auro-daemon --test crash_torrent -- --nocapture
# Banc de reprise des vidéos (aurod tué pendant les flux et la fusion ; faux yt-dlp et
# ffmpeg imposés par aurod --media-ytdlp --media-ffmpeg --media-ffprobe) :
AURO_CRASH_CYCLES=150 cargo test --release -p auro-daemon --test crash_media -- --nocapture
# Banc de reprise des copies de sites (aurod tué pendant l'exploration, les fichiers cochés et
# la réécriture, en mode copie et fichiers seuls ; chaque copie finie comparée à une copie
# faite sans arrêt) :
AURO_CRASH_CYCLES=150 cargo test --release -p auro-daemon --test crash_site -- --nocapture
# Banc de reprise de la copie vers une destination document (aurod tué pendant le
# téléchargement et la copie ; documents servis par un dossier : aurod --fake-documents) :
AURO_CRASH_CYCLES=150 cargo test --release -p auro-daemon --test crash_export -- --nocapture
# Banc de reprise des extractions (aurod tué pendant l'écriture, le renommage et la fin ;
# résultats comparés aux archives, jamais de résultat partiel ; aurod --extract-pace-ms ;
# second banc : extractions par une règle et corbeille d'essai, AURO_FAKE_TRASH) :
AURO_CRASH_CYCLES=150 cargo test --release -p auro-daemon --test crash_extract -- --nocapture
# Banc de reprise du rangement selon l'âge (aurod tué pendant les déplacements, par renommage
# puis par copie, et les mises à la corbeille d'essai) :
AURO_CRASH_CYCLES=150 cargo test --release -p auro-daemon --test crash_tidy -- --nocapture
# Disque vraiment plein (Linux, WSL) : tmpfs de 8 Mio monté sans root, puis le test ignoré :
D=$(mktemp -d); unshare -rm sh -c "mount -t tmpfs -o size=8m tmpfs $D && \
  AURO_FULL_DISK_DIR=$D cargo test -p auro-engine --lib -- --ignored really_full"
# Banc de performance face à aria2, HTTP et HTTPS (ignoré par défaut ; aria2c installé
# par winget ; sous Linux, travail `perf` de la CI, lancé à la main ou chaque lundi) :
AURO_ARIA2=$LOCALAPPDATA/Microsoft/WinGet/Links/aria2c.exe AURO_PERF_SIZE=536870912 \
  AURO_PERF_RUNS=5 cargo test --release -p auro-cli --test perf_vs_aria2 -- --ignored --nocapture
# Application de bureau (dans apps/desktop ; aurod cherché à côté, sinon AURO_DAEMON) :
cargo fmt ; cargo clippy --all-targets -- -D warnings ; cargo test
AURO_DAEMON=../../target/release/aurod cargo run --release -- --endpoint <essai> \
  --db <essai.db> --prefs <essai.json>
# Page : tests sans navigateur (Node 22.22 ou 24.15 et plus, exigé par jsdom 31 ; Node 24 de la
# CI installé dans ~/tools/node de la distribution WSL d'essai Ubuntu-24.04, archive officielle
# à signature vérifiée, npm 11 compris ; `export PATH=$HOME/tools/node/bin:$PATH` d'abord, le
# Node 18 d'Ubuntu reste à côté) ; dépendances des tests d'accessibilité d'abord :
cd ui && npm ci --ignore-scripts && cd ..
node --test ui/tests/*.test.js
node --test extension/tests/*.test.cjs
node --test scripts/tests/*.test.mjs
# Guide de l'utilisateur (docs/guide, étape 9c) : copie de l'application refaite, vérifiée :
node scripts/guide.mjs ; node scripts/guide.mjs --check
# Version (cinq fichiers ; docs/PUBLICATION.md) : affichée, réglée, vérifiée :
sh scripts/version.sh ; sh scripts/version.sh 0.2.0 ; sh scripts/version.sh --check 0.2.0
# Installateurs (SPEC 4.6 ; tauri-cli : cargo install tauri-cli --version "^2" --locked) :
apps/desktop/bundle.ps1   # Windows, NSIS : apps/desktop/target/release/bundle/nsis/
apps/desktop/bundle.sh    # Linux, .deb et AppImage (distribution WSL Ubuntu-24.04)
# Application Android (dans apps/android ; compile aussi le moteur pour arm64) :
cd apps/android && ./gradlew assembleDebug   # app/build/outputs/apk/debug/app-debug.apk
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n org.aurodownloader/.MainActivity --es url <adresse>
# Accessibilité (étape 7c) : tests instrumentés sur un appareil, sans connectedAndroidTest
# (qui désinstalle l'application) ; l'application réelle tourne : effacer ses données après.
./gradlew assembleDebug assembleDebugAndroidTest
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb install -r app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb shell am instrument -w -r org.aurodownloader.test/androidx.test.runner.AndroidJUnitRunner
adb shell pm clear org.aurodownloader ; adb uninstall org.aurodownloader.test
```

## Règles du projet

- La fiabilité passe avant les fonctionnalités : aucune modification de la reprise ou de
  l'intégrité sans test qui la couvre.
- Une migration publiée ne se modifie jamais : ajouter `000N_nom.sql`, l'enregistrer dans
  `MIGRATIONS` (`store.rs`) et mettre à jour la section 5 de la spécification.
- Protocole : ajouter un champ optionnel ou une méthode ne casse rien ; renommer ou supprimer
  exige une nouvelle version majeure (SPEC 6.1). Mettre à jour la section 6, et le schéma de
  la méthode ou de la notification dans `docs/protocol` (les tests du protocole valident
  chaque réponse et chaque notification contre lui ; une méthode sans schéma les fait
  échouer). Une requête nouvelle d'un client va dans son corpus (`docs/protocol/corpus`).
  Ne jamais modifier `docs/protocol/v1` (version 1 figée, garde de compatibilité).
- Ordre d'écriture : octets écrits et vidés sur disque (`fdatasync`), puis seulement le
  compteur en base (SPEC 5.6, règle 1).
- Aucune télémétrie. Aucun secret en base ni dans les journaux (SPEC 5.1 et 8.2).
- Journaux (N-12) : par `tracing` seulement (jamais `eprintln!` dans le moteur, hors
  erreurs de démarrage d'`aurod`). Jamais une adresse complète, un en-tête ni un nom de
  fichier dans un événement : l'identifiant de la tâche, un hôte au plus (champ `host`,
  que le diagnostic retire), un chemin dans un champ (que le diagnostic coupe). Tout ce
  que rend `engine.diagnostic` passe par `logs::scrub`.
- Proxy (F-07) : toute connexion HTTP du moteur passe par `net::Client` (ou `plugin_http`),
  qui applique `net::proxy::apply` ; ne jamais construire un client reqwest à côté. Une
  connexion limitée au réseau public ne suit qu'un SOCKS5 en résolution locale
  (`proxy::route`), jamais un proxy HTTP. Les torrents ne passent jamais par le proxy.
  Programmes externes : le proxy par leur environnement, jamais en argument.
- Règles et commande de fin (SPEC 7.21) : une tâche ne finit que par `postproc::finish`
  (jamais `complete_task` directement à la fin d'un téléchargement), qui passe par
  `post_processing` quand sa règle a une commande. Le rangement s'enregistre dans la
  transaction qui enregistre le nom pris (`store::rules::save_placement`). Les règles ne
  s'écrivent que par le canal local (`rules.set`, portée `admin`) ; un jeton ne voit pas
  les commandes. Une commande : programme et arguments, jamais de shell, rien de ses
  arguments ni de ses sorties dans les journaux ; les flux internes d'une vidéo n'ont
  jamais de règle.
- Licence GPL-3.0 ou ultérieure (N-11). Toute dépendance ajoutée ou mise à jour passe
  `cargo deny check licenses` (et sa variante du bureau) ; une licence nouvelle ne s'ajoute
  à `deny.toml` qu'après vérification de sa compatibilité, notée dans la SPEC 8.3. Les
  dépendances Gradle d'Android se relèvent à la main (même section).
- Secrets des tâches (`Cookie`, `Authorization`, `Proxy-Authorization`) : seulement par
  `secrets::Vault`, la base n'en garde que la référence ; le secret est écrit avant sa
  référence, la référence effacée avant le secret. Tests : `Vault::memory()` (défaut
  d'`Options`) ; le coffre réel seulement dans les tests de `secrets`, sur un espace de
  noms d'essai vidé à la fin. Secret Service sous Linux : `AURO_SECRET_SERVICE=1`, dans
  une session D-Bus avec un trousseau d'essai (`gnome-keyring-daemon --unlock`,
  `XDG_DATA_HOME` à part). Mots de passe des identifiants de sites : même règle
  (`site_logins.secret_ref`). Toute nouvelle table qui référence un secret s'ajoute à
  `store::headers::all_secret_refs`, sinon le ramassage du démarrage efface ses secrets.
  Un mot de passe ne ressort jamais par le protocole ni dans un journal ; Basic ne part
  jamais en clair (HTTP).
- Aléa : aws-lc est compilé sans entropie de gigue (`AWS_LC_SYS_NO_JITTER_ENTROPY`,
  `.cargo/config.toml`, SPEC 8.1) ; il s'amorce sur l'aléa du système.
- Invariant de couverture (SPEC 5.6, règle 2) : calcul dans `segmenter`, application en
  base dans `store::segments` (vérifié dans la transaction de chaque écriture, contrôle au
  démarrage par `find_coverage_errors`). Ne jamais écrire dans `segments` sans passer par
  ce module.
- Noms de fichier pris sur le disque (SPEC 5.6, règle 7) : toujours par `claims::claim`
  (réservation notée dans `name_claims` avant la création du `.part` ou du dossier), puis
  enregistrés dans une transaction qui appelle `store::claims::release` ; `claims::recover`
  au démarrage (moteur et mode `direct`) efface ce qu'un arrêt a laissé. Ne jamais créer
  un `.part` de nouveau nom autrement.
- Ordre d'écriture, application : `written_bytes` ne s'enregistre que par
  `store::segments::save_progress`, qui n'accepte que des `io::SyncedProgress`, fabriqués
  par `io` après `sync_data`. Ne pas ajouter d'autre chemin d'écriture de ce compteur.
- Noms de fichier venus du serveur : toujours par `net::filename::sanitize` (SPEC 8.1).
  Les messages d'erreur réseau ne citent jamais l'URL ni la valeur d'un en-tête (SPEC 8.2).
- États d'une tâche : toujours par `store::tasks::change_state` ou `complete_task`, qui
  vérifient la table de la SPEC 5.5, `store::pieces::start_round` (tour de reprise des morceaux
  faux, F-12), `restart_task` (retéléchargement, hors de la
  table, SPEC 5.5) ou `store::site::begin_update` (mise à jour d'une copie de site, hors de
  la table, SPEC 5.5 et 7.18 quater). Ne jamais écrire `tasks.state` directement.
- Fichier d'une tâche déplacé (SPEC 7.12) : seulement par `Scheduler::relocate`, journal
  `store::moves` écrit avant de toucher au disque ; la tâche ne prend son nouvel
  emplacement que quand le fichier y est, et l'original d'une copie n'est effacé
  qu'ensuite. Un nom choisi par l'utilisateur est vérifié tel quel (`sanitize` doit le
  rendre inchangé), jamais corrigé en silence.
- Empreinte (SPEC 7.9) : le `.part` est vidé et fermé (`PartFile::seal`) avant le passage
  à `verifying`, et ne prend son nom (`SealedPart::finish`) qu'après une empreinte juste ;
  une empreinte différente le laisse sous son nom provisoire, tâche `failed`
  `CHECKSUM_MISMATCH`.
- Toute modification de `transfer`, `io` ou `store` passe aussi le banc de reprise
  (`crates/cli/tests/crash_resume.rs`) ; un échec s'y rejoue avec `AURO_CRASH_SEED`.
  Toute modification de `scheduler`, `rpc` ou du daemon passe aussi celui d'`aurod`
  (`crates/daemon/tests/crash_daemon.rs`). Leurs contrôles communs sont dans
  `testing::Checker`. Toute modification du module `torrent` ou de `store::torrents` passe
  aussi celui des torrents (`crates/daemon/tests/crash_torrent.rs`, essaim local de
  `testing::swarm`). Toute modification du module `media` ou de `store::media` passe aussi celui des
  vidéos (`crates/daemon/tests/crash_media.rs`, faux outils de `testing::tools`). Toute
  modification du module `site` ou de `store::site` passe aussi celui des copies de sites
  (`crates/daemon/tests/crash_site.rs`, copies ajoutées en base moteur arrêté). Toute
  modification du module `export` ou de `store::exports` passe aussi celui de la copie vers
  une destination document (`crates/daemon/tests/crash_export.rs`). Toute modification du
  module `extract`, de `scheduler::extracts` ou de `store::extractions` passe aussi celui des
  extractions (`crates/daemon/tests/crash_extract.rs`). Toute modification de
  `scheduler::tidy`, de `store::tidy` ou de `moves` passe aussi celui du rangement
  (`crates/daemon/tests/crash_tidy.rs`).
- Guide de l'utilisateur (`docs/guide/fr` et `docs/guide/en`, mêmes fichiers numérotés et
  mêmes titres dans les deux langues) : tout changement de l'interface qui le concerne s'y
  reporte, dans les deux langues, avec les libellés exacts de la page (`index.html`,
  `i18n.js`) ; puis `node scripts/guide.mjs` refait sa copie de l'application
  (`ui/src/guide/*.html`, servie aussi par le moteur, `remote::page`), sinon les tests de
  `scripts/tests` échouent.
- Pages de manuel : tout changement d'une commande, d'une option ou de son aide (clap) dans
  `auro` ou `aurod` se refait dans `docs/man` (`AURO_UPDATE_MAN=1`), sinon le test échoue.
- Tests qui démarrent un moteur dans un dossier temporaire : finir par
  `testing::stop(&engine).await` (arrêt, puis fermeture de la base attendue) ; sous Windows,
  un fichier encore ouvert ne s'efface pas et le dossier resterait dans `%TEMP%`.
- Vidages du `.part` : toujours par le `SyncGate` du fichier (`PartFile::checkpoint`,
  `SegmentWriter::finish`), jamais par un `sync_data` direct pendant que des écrivains
  tournent : des vidages simultanés du même fichier coûtent très cher sous Linux.
- Écritures du `.part` : seulement par sa file (`SegmentWriter::flush` vers `io::queue`),
  jamais depuis le fil d'une connexion : sous Windows, un vidage bloque les écritures du
  fichier, et la connexion cesserait de lire (SPEC §7.5, `docs/MESURES.md` du 2026-12-09).
  Le compteur `issued` d'un segment n'avance qu'après l'écriture de ses octets.
- Redécoupage (SPEC 7.2) : la borne d'un segment en cours ne recule que par
  `ProgressHandle::shrink_end`, avant l'enregistrement de la coupe (`save_split`). Jamais
  l'inverse : la base ne doit pas promettre à un nouveau segment des octets que l'ancien
  écrivain peut encore accepter.
- Mesures de performance : seulement en `--release`, sur des téléchargements longs
  (512 Mio et plus) et répétés (médiane de 5) ; sous 4 s, le bruit atteint 10 %.
- Temps processeur sous Windows : par cycles (`QueryProcessCycleTime`), jamais par
  `GetProcessTimes`, qui échantillonne et compte mal les processus d'entrées-sorties.
- Banc de performance équitable (SPEC 9.1) : chaque mesure va jusqu'au fichier sur
  disque (le banc le vide après chaque outil) ; médiane de chaque grandeur, outils
  alternés. Ne rien faire tourner d'autre pendant une campagne.
- WSL : `wsl -d Ubuntu -- bash -lc '…'` développe les `$` trop tôt ; passer par un script
  (`wsl -d Ubuntu -- bash /mnt/c/…/script.sh`). Clone de travail : `~/AuroDownloader`
  (système de fichiers Linux, jamais `/mnt/c` pour mesurer).
- N-01 (SPEC 3), décision du 2026-11-06 :
  - la porte est le rapport par octet auro / aria2 du temps processeur du processus plus
    celui du vidage sur disque laissé au banc, à nombre de connexions égal (le vidage
    compte pour tous : auro paie le sien, règle 1) ; le processus seul n'est
    qu'indicatif (parité 0,93 à 1,07 à 16 connexions, dans le bruit) ;
  - le temps de toute la machine n'est qu'indicatif : ±30 % d'un passage à l'autre sous
    WSL ;
  - les 15 % d'un cœur ne sont qu'un objectif indicatif, sur la machine de référence
    nommée dans le relevé ;
  - mesurer en HTTP et en HTTPS ;
  - une validation sur Linux natif ou en intégration continue dédiée reste à mettre en
    place.
- Phase 2, plan validé (2026-10-16) : 1. planificateur (`scheduler`, fait) ; 2. protocole
  JSON-RPC (`rpc`) et binaire `aurod` (faits ; méthodes servies : SPEC 6.5) ; 3. CLI
  cliente du moteur (fait : commandes, démarrage d'`aurod`, mode `direct`, banc de reprise
  sur `aurod`) ; 4. limites de débit (F-15) et espace disque (F-18) (faits : SPEC 7.6
  et 7.6 bis, commande `auro limit`) ; 5. prototypes Qt Quick et Tauri comparés (faits,
  `experiments/desktop/README.md`), Tauri choisi le 2026-11-06, application de bureau
  (`apps/desktop`, `ui`, fenêtre à la manière d'IDM ; essai NVDA fait par
  l'utilisateur le 2026-11-08 sur l'application installée, Historique et Empreinte
  compris : fonctionnel) ; 6. plages horaires (F-16, fait le 2026-11-07 : SPEC 7.11, `auro schedule`,
  boîte « Planification »). Porte : utilisation quotidienne
  sans perte de données, franchie le 2026-11-08 (déclarée par l'utilisateur après un
  usage quotidien de l'application installée depuis le 2026-11-07, sans perte).
- Phase 3, plan du 2026-11-07 : 1. portée déclarée à l'ouverture, sans jeton sur le canal
  local (fait, SPEC 6.9) ; 2. `idempotencyKey` (fait) et dossier des téléchargements dans
  le moteur (fait) ; 3. relais `auro-relay` et sa déclaration aux navigateurs (fait) ;
  4. extension (écrite, `extension/` ; essai réel fait par l'utilisateur le 2026-11-08) ;
  5. cookies et en-têtes de la page (fait : `headers` de `task.add`, coffre du système,
  SPEC 4.5, 5.1 et 6.5 ; repli en mémoire sous Linux sans Secret Service, à
  confirmer).
- Porte de la phase 3 (SPEC 9.3), franchie le 2026-11-08 : les 9 essais de
  `docs/ESSAI-EXTENSION.md` validés par l'utilisateur sous Firefox, Chrome et Edge, ainsi que
  CCleaner Browser (Chromium). Porte de la phase 2 franchie
  le même jour.
- Phase 4, plan du 2026-11-08 (validé par l'utilisateur) : 1. moteur dans l'application
  (`crates/android`, `apps/android`, HTTPS ; fait le 2026-11-08) ; 2. dossier public
  `Download/AuroDownloader` par chemins ordinaires (fait le 2026-11-08, décision de
  l'utilisateur ; le sélecteur de stockage, avec son repli, vient plus tard) ;
  3. application Kotlin et Jetpack Compose (liste, ajout, partage, détails, réglages ;
  fait le 2026-11-08, essai TalkBack à faire) ; 4. arrière-plan (fait le
  2026-11-09, SPEC 7.15 : transfert lancé par l'utilisateur à partir d'Android 14, service
  avant, notification, Wi-Fi seulement, redémarrage ; vrai redémarrage et « Tout mettre en
  pause » essayés sur la tablette le 2026-11-09) ; 5. porte : téléchargements longs sur deux appareils
  réels, Android 15 et 16 (décision de l'utilisateur ; le téléphone est passé à Android 17).
  Porte franchie le 2026-11-09, déclarée par l'utilisateur après les essais sur les deux
  (SPEC 7.15 et 9.3), Android 17 accepté à la place du 16. Restes : TalkBack, Android 8 à
  13, sélecteur de stockage (carte SD, Drive).
- Phase 5, plan du 2026-11-09 (validé par l'utilisateur) : 1. licence GPL-3.0 ou ultérieure
  (N-11, décision du même jour : `LICENSE`, champ `license` des paquets) et contrôle des
  licences des dépendances (`cargo deny check licenses`, `deny.toml` ; fait le même jour,
  aucune dépendance incompatible) ; 2. prototype
  torrent : librqbit (Rust) face à libtorrent-rasterbar (C++) (fait le même jour,
  `experiments/torrent/README.md` ; décision de l'utilisateur : librqbit, sans
  chiffrement du protocole, sources web ni torrents v2 en v1 ; la liaison à une
  interface sous Windows sera ajoutée par le projet) ; 3. module `torrent` du moteur,
  conception SPEC 7.16 (décisions de l'utilisateur : partage jusqu'au ratio 1, port
  d'écoute sans UPnP ; revérification complète à chaque démarrage, sans reprise rapide) :
  3a. ajout (magnet, `.torrent`) et téléchargement jusqu'à la fin, essaim local dans les
  tests (fait le 2026-11-09) ; 3b. partage, limites (envoi compris), choix des fichiers,
  réglages, réseau (fait le 2026-11-09, essai réel sous WSL : netinst Debian par magnet,
  DHT seul) ; 3c. banc de reprise et écritures perdues (fait le 2026-11-09,
  `crash_torrent`) ; 3d. liaison à une interface (VPN), Windows compris (faite le 2026-11-09 :
  copies corrigées de librqbit, torrents en attente sans l'interface, torrents seulement ;
  décisions de l'utilisateur ; essai réel par son VPN sous Windows le même jour) ; 4. module `media` : yt-dlp et ffmpeg en processus séparés (yt-dlp récupéré
  avec contrôle de l'empreinte publiée, mise à jour indépendante, F-22, F-23, F-25),
  essais sur des vidéos sous licence libre ; conception SPEC 7.17 (décisions de
  l'utilisateur du 2026-11-09 : architecture mixte, yt-dlp n'extrait que, le moteur
  télécharge les flux directs et yt-dlp les flux fragmentés, ffmpeg fusionne ; outils
  téléchargés au besoin sur accord, empreinte vérifiée ; yt-dlp mis à jour seul, signature
  vérifiée ; essais réels sans YouTube, exception à « pas d'exécutable téléchargé » pour
  yt-dlp et ffmpeg officiels) : 4a. outils (fait le 2026-11-09 : installation
  vérifiée, essai réel sous Windows et Linux) ; 4b. extraction (fait le 2026-11-09) ; 4c. ajout, flux et
  fusion (fait le 2026-11-09) ; 4d. banc de reprise des vidéos et limite de
  débit des flux fragmentés (fait le 2026-11-09) ; 4e. essais réels, sous-titres (fait le
  2026-11-09 : sous-titres à côté de la vidéo, au format du site, langue manquante signalée
  par `SUBTITLES_MISSING`, décisions de l'utilisateur ; essais réels sous Windows et Linux,
  qui ont corrigé `If-Range` sans guillemets et les plages annoncées sans validateur,
  SPEC 7.1 et 7.4) ; 5. interfaces, plan du 2026-11-09 (validé) : 5a. CLI (fait le
  2026-11-09 : `auro video`, `auro config`, `auro files`, `.torrent` local, `limit
  --upload`, SPEC 4.6 ; essais réels Framatube sous Windows et netinst Debian sous WSL),
  5b. bureau : torrents (fait le 2026-11-09, essai de l'interface validé par l'utilisateur
  sur la variante d'essai : ajout magnet et `.torrent`, glisser-déposer,
  « Ouvrir avec », Propriétés et choix des fichiers, rubrique BitTorrent, association en
  option désactivée, `torrent.interfaces`, SPEC 4.6 ; `opened.rs`, `links.rs`), 5c. bureau :
  vidéo (fait le 2026-11-09, essai de l'interface validé par l'utilisateur, outils
  installés depuis la boîte : boîte « Ajouter une vidéo », qualités et formats,
  sous-titres, installation des outils sur accord, rubrique Vidéo ; le moteur refuse
  empreinte, déplacement et adresse pour une vidéo),
  5d. extension (écrite le 2026-11-10 : clic sur un lien magnet capté, option active par
  défaut ; `.torrent` lu par l'extension et envoyé en base64 ; fenêtre de l'icône avec le
  choix de la qualité, menu contextuel en meilleure qualité ; messages `probe` et `video` du
  relais ; messages du moteur et du relais portés à 24 Mio ; décisions de l'utilisateur ;
  essais 10 à 17 de `docs/ESSAI-EXTENSION.md` validés par l'utilisateur sous Edge le même
  jour, Firefox et Chrome à la porte ; lien magnet rendu au navigateur seulement si
  AuroDownloader est injoignable ; menus contextuels recréés à chaque démarrage),
  5e. torrents sur Android (fait le 2026-11-10 : périmètre du bureau, ajout direct de ce
  qu'une autre application confie, partage seulement application à l'écran ou
  téléchargement protégé, pas de liaison à une interface ; décisions de l'utilisateur ;
  essai réel sur le téléphone, SPEC 4.4 ; « Annuler » et « Retirer » effacent le `.part`) ;
  6. porte, franchie le 2026-11-10, déclarée par l'utilisateur (campagne du même jour : bancs et essais réels sous Windows et Linux, fuzzing des `.torrent`
  (`torrent::fuzz`, décision de l'utilisateur), licences ; trouvés et corrigés : torrents
  aux fichiers au même chemin une fois nettoyés, refusés, et fin d'une vidéo interrompue
  après le renommage, `already_merged` ; SPEC 9.1 et 9.3). Décisions du même jour : le torrent d'abord ; la vidéo
  seulement sous Windows et Linux en v1 (pas sur Android).
- Phase 6, plan du 2026-11-10 (validé par l'utilisateur) : 1. miroirs (F-26, F-28 :
  plusieurs sources par tâche, répartition par débit, bascule ; puis Metalink, F-27 ;
  1a protocole et CLI, 1b répartition et bascule, faites le 2026-11-10 ; 1c bureau, faite
  le 2026-11-11 : champ « Miroirs », sources et source de chaque segment dans les
  Propriétés, pas de retrait, essai de l'interface validé par l'utilisateur sur la
  variante d'essai avec des miroirs Debian réels ; 1d Metalink, faite le 2026-11-11 :
  formats 4 et 3, une tâche par fichier, fichier local ou adresse, empreinte du fichier
  seule, ordre par priorité, torrents et signatures ignorés, décisions de l'utilisateur ;
  essai réel de la CLI sur openSUSE et essai de l'interface validé par l'utilisateur ;
  étape 1 terminée) ;
  2. analyse de liens (F-29, F-31 ; F-30 presse-papiers au bureau ; SPEC 7.18, décisions de
  l'utilisateur du 2026-11-11 : page HTML lue par le moteur sans JavaScript ni exploration,
  tailles lues d'office (500, 4 à la fois), pages masquées sauf si le serveur les décrit
  comme des fichiers, toute adresse d'une liste importée, ajout groupé sans tout-ou-rien,
  bureau et CLI ; 2a moteur et CLI, 2b boîte « Analyser des liens », faites le 2026-11-11,
  essai de l'interface validé ; 2c presse-papiers, faite le 2026-11-11 : notification du
  système, ajout sur clic, désactivée par défaut, avertissement si Windows coupe les
  notifications ; `apps/desktop/src/clipboard.rs` ; essai de l'interface validé ; étape 2
  terminée) ; 3. interface web
  distante (F-39 : WebSocket, jetons, `Host` et `Origin`, TLS, SSRF ; 3a à 3e faites, la
  dernière le 2026-11-12 : page servie, rubrique du bureau et QR code, fuzzing, essai réel
  depuis un téléphone sur le Wi-Fi validé ; étape 3 terminée) ; 4. plugins (F-41 :
  décisions de l'utilisateur du 2026-11-12 : 4a prototype comparant wasmtime et wasmi
  (`experiments/plugins`, fait le même jour : wasmi choisi par l'utilisateur, SPEC 4.3) ; hébergeurs seulement en v1 (un plugin reçoit l'adresse d'une
  page de ses domaines déclarés et rend des liens directs, que le moteur télécharge) ; ni
  fichiers ni système, réseau seulement par le moteur vers les domaines déclarés (réseau
  public), limites de mémoire, de calcul et de temps ; installé depuis un fichier choisi
  par l'utilisateur, sans catalogue ni mise à jour seule, permissions et empreinte
  acceptées, de nouveau si elles changent ; Windows et Linux d'abord, Android plus tard ;
  4b moteur et CLI, faite le 2026-11-12, SPEC 7.20 ; 4c bureau et page : rubrique
  « Plugins », plugin lancé à la validation d'« Ajouter », liens à cocher comme un
  Metalink, case « sans plugin », page d'origine dans les Propriétés, décisions de
  l'utilisateur du 2026-11-12 ; 4d plugin d'exemple Internet Archive en Rust, `plugins/`,
  essai réel par la CLI ; essai de l'interface validé par l'utilisateur le 2026-11-12 sur
  la variante d'essai ; étape 4 terminée) ;
  5. porte : revue de sécurité de l'API distante et des plugins (faite le 2026-11-12,
  décisions de l'utilisateur : revue écrite et essais, failles corrigées au fil ; rapport
  `docs/SECURITE.md`, six constats corrigés). Porte franchie le 2026-11-12, déclarée par
  l'utilisateur.
- Phase 7, plan du 2026-11-12 (validé par l'utilisateur ; version 1, porte : tous les tests
  bloquants de la SPEC 9.1) : 1. contrat du protocole (schémas JSON des échanges de
  référence, client de la version précédente ; décisions du 2026-11-12 : JSON Schema, tout
  le protocole, version 1 figée et corpus des clients ; fait le même jour) ; 2. journaux et
  diagnostic (N-12) (décisions du 2026-11-12 : lignes JSON et rotation, `info` réglable,
  archive nettoyée montrée avant l'enregistrement, jamais d'adresse ; fait le même jour) ; 3. proxy
  (F-07) (décisions du 2026-11-12 : HTTP, HTTPS et SOCKS5, système par défaut ou
  manuel, tout le HTTP sauf les torrents, réseau public par SOCKS5 seulement, sinon en
  direct ; fait le même jour) ; 4. règles de rangement et commande de fin (F-32, F-34)
  (décisions du 2026-11-12 : rangement à la préparation, tâches sans dossier choisi
  seulement, type, domaine et expression, première règle seule, dossier et modèle de nom
  (dossier seul pour un torrent), commande action d'une règle, programme et arguments sans
  shell, attendue en `post_processing`, échec `POSTPROCESS_FAILED` relançable ; règles
  écrites par le canal local seulement ; CLI : dossier courant sans `-o`, `--auto` pour
  les règles ; 4a et 4b le 2026-11-16 : moteur, protocole, CLI, commit 54b8c46 ; 4c bureau et page
  écrite le 2026-11-17, rubrique « Règles » des Options ; essai de l'interface des
  étapes 2 à 4 validé par l'utilisateur le même jour sur la variante d'essai, deux défauts
  d'affichage corrigés : dossier annoncé à la préparation, avancement complet en
  `post_processing` ; étape 4 terminée) ; 5. segment fautif (F-12) (décisions du
  2026-11-17 : Metalink seulement, contrôle à la fin en `verifying`, morceau redemandé de
  préférence à une autre source, source écartée à 2 morceaux faux, 3 tours puis
  `CHECKSUM_MISMATCH`, Propriétés ; écrite le même jour, SPEC 7.9 ; essai de l'interface et essai
  réel validés ; bascule d'une référence muette vers un miroir, décision du même jour) ;
  6. FTP, FTPS, SFTP (F-08) (décisions du 2026-11-17, SPEC 7.22 : Rust pur, prototype
  d'abord ; segments, 4 connexions au plus ; clé SSH inconnue montrée et acceptée par
  l'utilisateur ; mot de passe FTP seulement sous TLS sauf autorisation par site ; SFTP par
  mot de passe ou clé privée ; SOCKS5 seulement ; un fichier par adresse ; Android aussi) ;
  6a prototype (`experiments/ftp`, 59c6cb9), Rust 1.88 (04cf712), 6b moteur FTP et FTPS
  écrit le 2026-11-17 (13aa7a5) ; 6c moteur SFTP écrit le même jour (décisions : clé
  acceptée relance seule ses tâches, `known_hosts` jamais lu, clé privée dans les identifiants
  de sites) ; 6d interfaces écrites le même jour (clé acceptée dans les Propriétés, rubrique
  des clés SSH ; Android : ajout et clé, sans écran d'identifiants ; essai de l'interface validé
  par l'utilisateur le même jour) ; 6e essais réels faits le 2026-11-17 (CLI sous Windows,
  SOCKS5 par `real_socks5_rebex`, Android sur la tablette) ; étape 6 terminée ;
  7. accessibilité (contrôles WCAG et tests
  automatiques ; essais réels NVDA, Orca, TalkBack faits par l'utilisateur ; décisions du
  2026-11-18 : axe-core et jsdom pour la page, avec un test des contrastes à part ; tests
  Compose instrumentés avec l'Accessibility Test Framework pour Android ; audit WCAG 2.2 AA
  de toutes les interfaces (page, Android, extension) écrit dans `docs/ACCESSIBILITE.md`,
  défauts corrigés au fil ; Orca sous WSLg préparé par Claude ; 7a page, 7b extension et
  7c Android faites le 2026-11-18, puis 7d rapport et essais réels : TalkBack, NVDA (bureau
  et extension) et Orca 46.1 conformes le 2026-11-18 après correction d'A12 à A18, commits
  07a08d5, 130103b, 2103498 ; écueils de l'essai Orca sous WSLg dans la section 6 du
  rapport : quitter NVDA, qui garde Insert ; `PULSE_SERVER` pour speech-dispatcher ; étape 7
  terminée) ; 8. (décisions du 2026-11-18, SPEC 4.6 : dépôt public dès le départ ; émulateur
  et ARM64 à chaque envoi, ARM64 sur les machines ARM de GitHub ; APK signé par la clé de
  l'utilisateur joint aux publications ; étiquette `v0.x.y`, brouillon publié par
  l'utilisateur ; clé des mises à jour créée par l'utilisateur, jamais par Claude ;
  `latest.json` des publications GitHub ; `.deb` averti seulement) dépôt
  GitHub (créé et poussé par l'utilisateur, jamais par Claude), CI Windows, Linux et
  émulateur Android, ARM64 construits non essayés, signature SignPath (facultative depuis le 2026-11-18, non retenue le 2026-11-26 : installateurs Windows non signés, utilisateurs avertis dans les notes de publication, le README et le guide ; Google Play exclu), mise à jour Tauri
  signée proposée puis installée sur accord ; 9. guide de l'utilisateur en français et en
  anglais (`docs/guide`), page de manuel, README ; 10. porte (banc de 1 000 reprises sur
  1 Gio, performance, tout le 9.1), franchie le 2026-12-01, déclarée par l'utilisateur après
  la campagne du 2026-11-25 et celle des reprises refaite le 2026-12-01 sur le commit 374028b
  (SPEC 9.1 et 9.3). Audit du Grabber avant la publication (`docs/AUDIT-GRABBER.md`,
  lots G-a et G-b, 2026-12-01). **Version 0.1.0 publiée le 2026-12-02** (étiquette `v0.1.0`,
  commit 36eeca4 ; `docs/PUBLICATION.md`, section 6) ; installée par l'utilisateur sur sa
  propre installation (base migrée de 7 à 21). **Version 0.1.1 publiée le 2026-12-03**
  (étiquette `v0.1.1`, commit 63aea8e ; `.xpi` signé par Mozilla) : mise à jour de bout en
  bout réussie depuis l'installation 0.1.0 de l'utilisateur (`docs/PUBLICATION.md`,
  section 6 bis ; « Release label » à « Latest » à la publication). **Version 0.2.0 publiée le
  2026-12-07** (étiquette `v0.2.0`, commit 2f5ff59, refaite après l'audit de la bibliothèque ;
  sans `.xpi`, Mozilla en attente) : mise à jour réussie depuis l'installation 0.1.1 de
  l'utilisateur, base migrée de 21 à 27 (section 6 ter). **Version 0.2.1 publiée le
  2026-12-08** (étiquette `v0.2.1`, commit 2794c19 ; correctifs B2 et B4 ; `.xpi` signé) : mise
  à jour réussie depuis l'installation 0.2.0 de l'utilisateur (section 6 quater). **Version
  0.2.2 publiée le 2026-12-10** (étiquette `v0.2.2`, commit 1a935ee ; détection des vidéos,
  HLS, écriture sous Windows, IPv4 d'abord ; `.xpi` signé) : mise à jour réussie depuis
  l'installation 0.2.1 de l'utilisateur, base migrée de 27 à 28 (section 6 quinquies).
  **Version 0.2.3 publiée le 2026-12-12** (étiquette `v0.2.3`, commit 66e16d6 ; HLS par le
  moteur, HTTP/1.1 seulement, sites protégés laissés au navigateur ; `.xpi` signé) : mise à
  jour réussie depuis l'installation 0.2.2 de l'utilisateur, base migrée de 28 à 29
  (section 6 sexies). **Version 0.2.4 publiée le 2026-12-14** (étiquette `v0.2.4`, commit
  aef257a ; destinations documents sous Android, Android 8 à 10, mises à jour cherchées à chaque
  lancement ; `.xpi` signé ; travail Android relancé après un `429` de Maven Central) : mise à
  jour réussie depuis l'installation 0.2.3 de l'utilisateur, base migrée de 29 à 30
  (section 6 septies). **Version 0.2.5 publiée le 2026-12-14** (étiquette `v0.2.5`, commit
  28e1741 ; raison d'un échec Android montrée sans rechargement, document copié relu par
  SHA-256 ; `.xpi` signé ; brouillon refait après un `408` de GitHub à l'envoi) : mise à jour
  réussie depuis l'installation 0.2.4 de l'utilisateur, sans migration (section 6 octies).
  **Version 0.3.0 publiée le 2026-12-18** (étiquette `v0.3.0`, commit 4e7a234 ; phase 9, après
  sa porte ; `.xpi` signé) : mise à jour réussie depuis l'installation 0.2.5 de l'utilisateur,
  base migrée de 30 à 35 (section 6 nonies). Phase 8
  « Bibliothèque », plan validé par l'utilisateur le 2026-12-03 (SPEC 7.23, F-45 à F-47 ;
  décisions : adresse d'origine gardée entière en base locale, rendue à toute portée ;
  SHA-256 de chaque fichier à la fin ; fichier déplacé hors de l'application marqué
  introuvable, retrouvé par empreinte) : 8.1 catalogue, 8.2 empreinte de chaque fichier,
  8.3 recherche et interface, 8.4 doublons, 8.5 surveillance et flux, 8.6 serveur et NAS.
  Porte franchie le 2026-12-12, déclarée par l'utilisateur (0.2.0 publiée avant la porte,
  décision du 2026-12-05 ; usage quotidien sans perte depuis la 0.2.0, bancs du 2026-12-05
  et du 2026-12-10, migration d'une base 0.1.1 jusqu'à la 29 ; SPEC 9.3).
  G8 à G10 de l'audit faits le 2026-12-02 (mesure de la copie
  de 19 191 éléments : `measure_a_copy_of_twenty_thousand_items`, ignorée).
- Phase 10 « Android et finitions », plan du 2026-12-18 (validé par l'utilisateur, SPEC 9.3) :
  1. Android : bibliothèque ; 2. Android : projets, flux, identifiants (coffre par le Keystore
  d'abord), import des réglages ; 3. extraction des archives (F-33) ; 4. listes de lecture vidéo et
  « déjà téléchargé » partout ; 5. liens de la page ouverte par l'extension ; 6. F-Droid et image
  Docker publiée ; 7. entretien (dépendances, F-20). Une 0.3.x après les étapes 1 et 2, la 0.4.0
  après la porte (phase 9 plus essais réels sur la tablette et le téléphone). Chaque étape commence
  par les choix de détail de l'utilisateur, écrits dans la SPEC avant le code. Étape 1 terminée le
  2026-12-18 (essais réels sur la tablette et le téléphone, TalkBack) ; **version 0.3.1 publiée le
  même jour** (étiquette `v0.3.1`, commit be2bed9 ; mise à jour réussie depuis la 0.3.0, sans
  migration ; `docs/PUBLICATION.md`, section 6 decies). Étape 2 terminée le 2026-12-19 (essais
  réels sur la tablette et le téléphone, TalkBack) ; **version 0.3.2 publiée le même jour**
  (étiquette `v0.3.2`, commit c885866, tests stabilisés par 020a1fd ; mise à jour réussie depuis
  la 0.3.1, sans migration ; `docs/PUBLICATION.md`, section 6 undecies). Étapes 3 à 7 terminées le
  2026-12-26 ; porte franchie le 2026-12-27, déclarée par l'utilisateur (audit Q1 à Q8 corrigé,
  bancs longs, migration 35 vers 38, essais réels : `docs/AUDIT-PHASE10.md`). **Version 0.4.0
  publiée le 2026-12-28** (étiquette `v0.4.0`, commit b55d27b ; `.xpi` signé, image Docker
  publiée d'elle-même) : mise à jour réussie depuis l'installation 0.3.2 de l'utilisateur, base
  migrée de 35 à 38 (section 6 terdecies).
- Phase 11 « Compléter et consolider », plan du 2026-12-28 (validé par l'utilisateur, SPEC 9.3) :
  1. fiabilité (faite) ; 2. lien expiré (SPEC 7.13 bis, faite le 2026-12-28 : `scheduler::refresh`,
  migration 39 `tasks.page_url`, `refresh.*`, `offer_refresh` du relais, `auro refresh <id>` ;
  page : `openOriginPage`, `setLinkWait`, `presentMismatch` ; bureau : `asks_about_link` de
  `bridge.rs` ; extension : `originPage` de `decide.js`, `likelyTabs` ; essais 64 à 69 conformes
  sous Edge et Firefox) ; 3. Android (tags et note, miroirs, Metalink, analyse de liens,
  VirusTotal) ; 4. rangement selon l'âge ; 5. lecteur d'écran (boîtes jamais essayées, essai 70
  compris) ; 6. porte, puis 0.5.0. Étapes 1 à 5 terminées le 2026-12-30 ; porte franchie le même
  jour, déclarée par l'utilisateur (audit R1 à R6 corrigé, bancs longs, migration 38 vers 40,
  essais réels : `docs/AUDIT-PHASE11.md`). **Version 0.5.0 publiée le même jour**
  (étiquette `v0.5.0`, commit 9b9c17d ; `.xpi` signé, image Docker) : installation 0.4.0 de
  l'utilisateur mise à jour, base déjà migrée de 38 à 40 par un moteur d'essai le 2026-12-29
  (incident sans perte, section 6 quaterdecies).
- Phase 12 « Installer et mettre à jour sans effort », plan du 2026-12-31 (validé par
  l'utilisateur, SPEC 9.3) : 1. garde-fou (un moteur d'essai refuse la base réelle) ;
  2. extension mise à jour d'elle-même (Firefox, Edge, Chrome) ; 3. nouvelle version signalée
  sur Android ; 4. `winget` et page GitHub ; 5. recherche dans les torrents et les copies de
  sites ; 6. entretien (AGP 9, dépendances sans mainteneur, découpage de `ui/src/main.js`) ;
  7. porte, puis 0.6.0. L'application reste gratuite : aucun service à abonnement ; des frais
  uniques se décident avec l'utilisateur.
- Limites de débit (SPEC 7.6) : toute lecture réseau d'un segment attend
  `Throttle::ready`, puis paie ce qu'elle a reçu (`Throttle::pay`, dans
  `transfer::pump`). Un seau dont la limite change se règle par `Bucket::set_rate`,
  jamais en le remplaçant : les connexions en cours gardent le leur.
- Espace disque (SPEC 7.6 bis) : un manque de place, mesuré ou constaté à l'écriture,
  finit en pause `disk_full` par `record_failure`, jamais en échec ; le planificateur
  relance ces tâches quand la place revient.
- Changements d'état d'une tâche dans le moteur : par les commandes de `Engine`, que la
  boucle du planificateur traite une à une ; ne pas appeler `change_state` à côté d'elle
  pendant qu'elle tourne.
- Torrent (SPEC 7.16) : librqbit ne se voit que dans le module `torrent`. Jamais sa
  reprise rapide ni sa persistance : la reprise revérifie les morceaux sur disque, et
  l'avancement enregistré n'est qu'une indication. Un fichier d'un torrent ne se renomme ni
  ne s'efface qu'après la fermeture de tous ses accès (`storage::Factory::wait_closed`), et
  se vide sur disque avant son nom final. Ne pas créer de `.torrent` de test par
  `librqbit::create_torrent` (empreinte manquante si le dernier fichier est vide).
- Vidéo (SPEC 7.17) : une tâche interne (`parent_id` non nul) ne se lance que par l'exécution
  de sa vidéo ; toute nouvelle requête qui liste, compte ou planifie des tâches l'exclut
  (`parent_id IS NULL`), mais celles des noms pris et des contrôles d'intégrité la gardent.
- Plugins (SPEC 7.20) : un plugin ne voit jamais un secret (cookies du site, identifiants,
  jetons) ; ses requêtes passent seulement par `plugins::fetch` (domaines déclarés, réseau
  public, en-têtes de la liste) ; seuls `auro.fetch` et `auro.log` sont importables ; ses
  liens font des tâches au réseau public seulement, et un lien neuf se vérifie par une
  poignée restreinte. Un fichier de plugin ne s'installe que sur l'empreinte acceptée par
  l'utilisateur, et se revérifie à chaque chargement. Rien ne s'exécute hors de
  `auro_resolve` (module à fonction de démarrage refusé) ; toute ressource d'une instance
  a sa limite dans `runtime` (calcul, mémoire, pile, taille des tables) : un nouveau
  réglage de wasmi qui alloue se borne aussi. Un lien neuf refusé ne laisse pas ses cookies.
- Canal local (SPEC 6.2) : le client vérifie le propriétaire du canal nommé
  (`winsec::owned_by_current_user`) ou du dossier du socket avant d'écrire ; le moteur fait
  de l'utilisateur le propriétaire de son canal. Ne pas retirer ces contrôles.
- Portées (SPEC 6.9) : toute méthode ajoutée à `rpc/methods.rs` reçoit la sienne dans
  `rpc::scope::required` (sinon permise à toute portée) ; le test
  `every_served_method_has_a_scope` le vérifie.
- Copies corrigées (`third_party`) : ne jamais modifier une dépendance ailleurs. Toute
  modification y est marquée « AuroDownloader » et notée dans `third_party/README.md` ;
  monter la version d'une de ces crates demande d'y reporter les modifications.
- Porte de la phase 1 (SPEC 9.3), franchie le 2026-10-16 :
  - N-01 et débit : portes tenues sous Linux (WSL, relevé du 2026-10-16 dans
    `docs/MESURES.md`) ; seuil 1,0 confirmé. Windows (relevé du 2026-10-16) : débit
    tenu ; processeur de la machine trop bruité sur un poste de travail ouvert, celui
    du processus seul tient (0,46 à 0,78). Le travail `perf` de la CI n'a pas encore
    tourné (pas de dépôt distant).
  - Banc de reprise en version longue (1 000 cycles sur 1 Gio) : passé le 2026-10-15
    (SPEC 9.1).
  - Essai Android (SPEC 7.5) : stockage interne et sélecteur de stockage (dossier
    « Téléchargements ») validés sur un appareil ; Google Drive refuse `"rw"`, le repli
    (fichier temporaire interne copié à la fin) y fonctionne. HTTPS y était refusé par `TLS_UNAVAILABLE`
    (`net::tls_available`) faute d'initialiser `rustls-platform-verifier` ; l'application
    le fait depuis le 2026-11-08 (phase 4, étape 1).
- Compilation Android : NDK du SDK (`ndk/27.2.12479018`), cible `aarch64-linux-android`,
  API 26 ; variables `CC_`, `AR_` et `CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER` vers
  `aarch64-linux-android26-clang.cmd` et `llvm-ar.exe`. Tests du moteur sur l'appareil :
  `cargo test --no-run`, `adb push` dans `/data/local/tmp`, `chmod 755`, lancer avec
  `TMPDIR` dans `/data/local/tmp`.

## Façon de travailler

- Relire le fichier concerné avant de le modifier, plutôt que de travailler de mémoire.
- Après toute modification : `cargo fmt`, `clippy` et `cargo test`, puis donner le rapport
  complet de compilation et de tests avant de dire que c'est terminé. Ne jamais annoncer
  qu'un changement est prêt sans l'avoir vérifié.
- Vérifier l'équilibre structurel (accolades, parenthèses) de tous les fichiers touchés, pas
  seulement de celui en cours, et les livrer tous.
- Si une fonctionnalité touche plusieurs fichiers, le dire explicitement avant de livrer.
- Quand un comportement visuel ou d'exécution n'est pas vérifiable directement (Android,
  Windows, réseau réel), le dire clairement plutôt qu'affirmer que ça fonctionnera.
