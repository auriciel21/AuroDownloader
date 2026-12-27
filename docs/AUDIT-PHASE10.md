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

En attente de l'utilisateur. Aucun correctif n'est écrit.

## 4. Bancs et migration de la porte

À faire après les correctifs : bancs longs sous Windows et Linux (dont `crash_extract`),
migration d'une base 0.3.0 (35 vers 38) sur une copie d'essai, essais réels sur la tablette
et le téléphone.
