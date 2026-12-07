# Audit de la « Bibliothèque » avant la publication de la version 0.2.0 (2026-12-05)

L'utilisateur a demandé cet audit le 2026-12-05. L'étiquette `v0.2.0` était posée et le
brouillon de publication attendait la signature de l'extension Firefox par Mozilla.

Il porte sur le code ajouté depuis la version 0.1.1 (étiquette `v0.1.1`) jusqu'au commit
6289970 (étiquette `v0.2.0`, première pose), soit 28 commits et environ 9 400 lignes de
code : la phase 8, SPEC 7.23 (F-45 à F-47).

La revue de sécurité et la revue d'accessibilité de la porte de la phase 8 sont déjà faites
(`docs/SECURITE.md`, `docs/ACCESSIBILITE.md`, constats S1 à S3). Cet audit cherche donc
autre chose : ce qui peut perdre ou abîmer des données sans retour. On emploie les mêmes
gravités que `docs/AUDIT.md` et `docs/AUDIT-GRABBER.md`.

Décisions de l'utilisateur prises avant l'audit :

- périmètre : les risques de perte d'abord, puis un survol du reste ;
- défaut grave (perte de données, migration fausse) : la 0.2.0 est refaite (brouillon et
  étiquette supprimés, correctif, nouvelle étiquette), les défauts mineurs vont en 0.2.1 ;
- rapport : ce fichier.

## Méthode

- **Relecture du code** :
  - les migrations 22 à 27 et `store.rs` (`rebuild_tasks`, `migrate`, sauvegarde
    `.bak-v<N>`) ;
  - dans `transfer.rs` : la fin d'un téléchargement (`finish_part`, `hash_final`,
    `rename_part`, `resume_verifying`), la pause des doublons, et les redirections
    (`Reached`, `Target::open`, `mirrors::headers_for`) ;
  - `store/history.rs` (origine, recherche, doublons, `relocate`, `clear`, `purge`) et
    `store/tasks.rs` (`pause_as_duplicate`, `restart_task`, `complete_task`) ;
  - les réglages de conservation et `Scheduler::purge_history` ;
  - `history.locate` dans `rpc/methods.rs` ;
  - `secrets/file.rs`, pour l'écriture du coffre ;
  - `scheduler/projects.rs` (`take_feed_items`, pour l'idempotence des flux) ;
  - « Mettre à la corbeille… » : `apps/desktop/src/main.rs`, `files::trashable`, et les
    réglages de la crate `trash` 5.4.0 sous Windows ;
  - `packaging/linux/install.sh` (désinstallation) et `packaging/docker/entrypoint.sh`
    (propriétaires).
- **Essai réel** de chaque constat majeur, sur un moteur d'essai : point d'accès
  `\\.\pipe\auro-essai-audit`, base et dossiers dans le bloc-notes, serveur HTTP local.
  Ni le moteur ni la base de l'utilisateur n'ont été touchés.
- **État de départ** :
  - CI verte sur 6289970 ;
  - campagne de la porte de la phase 8 verte (1 000 cycles de reprise sous Windows et
    Linux, bancs d'`aurod`, des copies, des vidéos et des torrents, banc face à aria2) ;
  - migration essayée sur une base faite par la 0.1.1.

## Synthèse

| Gravité | Nombre |
| --- | --- |
| Grave (perte de données) | 1 (B1) |
| Majeure (confidentialité) | 1 (B2) |
| Mineure | 2 (B3, B4) |
| Risque résiduel noté | 1 (B5) |

## Points vérifiés, sans défaut

- **Migrations 22 à 27** :
  - toutes additives (colonnes, index, tables), sauf la 25, qui refait `tasks` pour sa
    contrainte `pause_reason` par la même procédure que la 18 :
    - texte de la table relu, contrainte remplacée seulement si elle est là une fois ;
    - clés étrangères coupées hors de la transaction et vérifiées avant la validation ;
    - index et déclencheurs refaits ;
  - copie `.bak-v<N>` de la base avant toute migration ;
  - déjà essayées sur une base faite par la 0.1.1 (contenu intact table par table).
- **Fin d'un téléchargement** :
  - la SHA-256 de la bibliothèque est calculée dans la même lecture que l'empreinte
    attendue et les morceaux (`hash_all`) ;
  - elle est enregistrée avant le renommage, donc une reprise après le renommage la
    retrouve, et `hash_final` la calcule si elle manque ;
  - le `.part` reste vidé et fermé avant `verifying` (règle de l'empreinte, SPEC 7.9) ;
  - un arrêt pendant la lecture laisse la tâche reprenable ;
  - tout cela est couvert par le banc de reprise.
- **Redirections (6a342fb)** :
  - les segments vont à l'adresse atteinte ;
  - les secrets de la tâche n'y partent que selon `mirrors::headers_for` (même origine,
    audit T7) ;
  - les identifiants du site gardent leur portée ;
  - le réseau public seulement reste appliqué par le client restreint ;
  - une adresse refusée (401, 403, 404, 410) fait repartir la requête de la source.
- **Pause des doublons** : sans `.part` ni nom pris ; la cause est enregistrée et la
  vérification retirée dans une seule transaction.
- **Conservation** :
  - de 1 à 36 500 jours, ou sans limite ;
  - réglable par la CLI seulement (`config history.keepDays`) ;
  - n'efface que des entrées de la bibliothèque, jamais un fichier ni une tâche.
- **Coffre en fichier** :
  - écriture dans `.tmp`, `sync_all`, renommage, puis vidage du dossier ;
  - un changement non écrit est annulé en mémoire ;
  - une mauvaise clé ou un fichier abîmé est refusé et laissé en place (test R4).
- **Flux** :
  - chaque fichier d'un élément est ajouté avec une clé d'idempotence par élément et par
    fichier, et l'élément n'est noté vu qu'ensuite ;
  - un arrêt entre les deux ne crée pas de double, et un ajout refusé laisse l'élément à
    reprendre au passage suivant.
- **Corbeille** :
  - la page demande une confirmation qui montre le chemin, et le bureau n'accepte qu'un
    fichier ordinaire ;
  - `trash` 5.4.0 passe `FOF_NO_UI | FOF_ALLOWUNDO | FOF_WANTNUKEWARNING` à
    `IFileOperation` : un fichier qui ne peut pas aller à la corbeille (partage réseau) est
    refusé et signalé, jamais effacé pour de bon ;
  - ce cas n'a pas été essayé sur un vrai partage.
- **Serveur et NAS** :
  - `install.sh --uninstall` n'efface que les fichiers qu'il a posés (`rm -f` de chemins
    précis) ;
  - l'image Docker ne change les propriétaires que de `/data` (et seulement quand `PUID`
    ou `PGID` changent), jamais d'un `/downloads` non vide.

## 1. Grave

### B1. « Retélécharger » cassé pour toute tâche ajoutée par l'application, l'extension ou la CLI

Lieu : `store/tasks.rs`, `restart_task`.

**Défaut.** Depuis l'étape 8.4, les ajouts de l'application (« Ajouter »), de l'extension et
de la CLI (`auro add`, `auro get`) demandent la vérification « déjà téléchargé »
(`check_duplicate = 1`). La vérification n'est retirée que quand elle arrête la tâche. Une
tâche terminée la garde donc, et `restart_task` ne l'efface pas.

**Scénario.**

1. L'utilisateur fait « Retélécharger » sur une tâche terminée.
2. La préparation trouve dans la bibliothèque le fichier de la tâche elle-même (même nom,
   même taille) et met la tâche en pause « déjà dans la bibliothèque ».
3. Avec « remplacer le fichier » (`deleteFiles`), le fichier a d'abord été effacé, et rien
   ne le remplace tant que l'utilisateur ne fait pas « Reprendre ». Si la source a changé
   ou expiré, le fichier est perdu.

**Essai.** `auro get http://127.0.0.1:…/f.bin`, puis `auro restart --delete-files <id>` :
la tâche se met en `paused (duplicate)` et le dossier est vide.

**Correctif.** `restart_task` remet aussi `check_duplicate = 0` et `duplicate_of = NULL`.
Un retéléchargement est une demande explicite, il ne s'arrête jamais devant le fichier
qu'il remplace.

**Test.** `a_completed_task_is_downloaded_again` ajoute maintenant sa tâche avec la
vérification, comme les clients, et retélécharge en remplaçant le fichier puis en le
gardant. Le banc `crash_resume` couvre le changement de `store`.

## 2. Majeure (confidentialité)

### B2. Mot de passe écrit dans une adresse HTTP(S)

Lieu : `scheduler.rs` (`add`), `store/history.rs` (`origin`).

**Défaut.** Une adresse `http(s)://nom:motdepasse@hôte/…` est acceptée telle quelle. Le mot
de passe reste en clair dans `sources.url` : c'est contraire à la SPEC 5.1 (aucun secret
en base) et c'était déjà vrai avant la 0.2.0. Depuis la 0.2.0, il est en plus recopié dans
la bibliothèque (`history.url`), et de là :

- montré dans le volet « Détails » ;
- exporté en CSV ;
- rendu aux connexions à jeton (`history.list`, portée `read`) ;
- gardé après le retrait de la tâche.

Pour une adresse `http://`, reqwest l'envoie de plus en Basic en clair. C'est contraire à
« Basic ne part jamais en clair » (règle des identifiants des sites).

Seul FTP et SFTP sortaient déjà le mot de passe de l'adresse (`ftp::split_credentials`,
vers le coffre).

**Essai.** `auro get http://moi:MotSecret42@127.0.0.1:…/g.bin` : le mot de passe apparaît
dans `sources.url`, dans `history.url` et dans `auro history --csv`.

**Correctif proposé (0.2.1, décisions à prendre).**

- À l'ajout : le mot de passe sort de l'adresse, comme pour FTP. Il devient l'en-tête
  `Authorization` au coffre pour `https://`. Pour `http://`, l'adresse est refusée, ou
  prise sans ses identifiants.
- Dans la bibliothèque : le mot de passe est retiré par `history::origin`.
- Les entrées et les sources déjà enregistrées sont nettoyées par une migration.

## 3. Mineures

### B3. Un fichier retéléchargé au même endroit est compté comme « doublon » de lui-même

Lieu : `store/history.rs` (`list`, filtre `duplicates`), `ui/src/main.js` (`loadCopies`).

**Défaut.** Chaque fin de téléchargement ajoute une entrée. Un fichier retéléchargé en le
remplaçant, ou effacé à la main puis téléchargé de nouveau, a donc deux entrées au même
chemin et de même SHA-256. Le filtre « Doublons » et `auro history --duplicates` les
listent, et les « Autres copies » des détails montrent le même chemin. Cela invite à
« Mettre à la corbeille… » la seule copie. La corbeille du système permet de la récupérer.

**Correctif.** Un doublon est le même contenu à un autre chemin : `d.final_path IS NOT
history.final_path` dans le filtre, et `otherCopies` (`ui/src/model.js`) dans la page.

**Tests.** `a_file_downloaded_again_at_the_same_place_is_not_its_own_duplicate`, et le test
« bibliothèque » de `ui/tests/model.test.js`.

### B4. « Le retrouver… » n'accepte une entrée sans empreinte que par sa taille

Lieu : `rpc/methods.rs`, `history.locate`.

**Défaut.** Les entrées faites avant la 0.2.0 n'ont pas de SHA-256. N'importe quel fichier
de même taille, choisi par l'utilisateur, les reprend. Ensuite, « Mettre à la corbeille… »
viserait ce fichier.

**Correctif proposé (0.2.1).** Enregistrer dans l'entrée la SHA-256 du fichier accepté.
Les opérations suivantes portent alors sur ce contenu-là, et les doublons le voient.

## 4. Risque résiduel

### B5. Purge de la bibliothèque et horloge du système

La conservation (`history.keepDays`) se compte sur l'horloge du système. Une horloge
avancée de plusieurs années effacerait des entrées qui n'ont pas l'âge. Ce n'est le cas
qu'avec une durée réglée à la main par la CLI, et seules des entrées de la bibliothèque
sont touchées. Aucun correctif n'est proposé.

## 5. Décisions et suivi

Réponses de l'utilisateur (2026-12-05) :

- B1 justifie de refaire la 0.2.0 ;
- B1 et B3 sont corrigés avant ;
- B2 (avec ses propres décisions) et B4 vont en 0.2.1.

Suivi :

- **B1 et B3, faits le 2026-12-05** : correctifs, tests, SPEC 5.5 et 7.23, schéma de
  `history.list`.
- **0.2.0 publiée le 2026-12-07** sur le commit 2f5ff59, B1 et B3 compris
  (`docs/PUBLICATION.md`, section 6 ter).
- **B2 et B4, faits le 2026-12-07 pour la 0.2.1** (décisions de l'utilisateur du même jour) :
  - B2 : seule l'adresse d'un téléchargement direct HTTPS, FTP(S) ou SFTP accepte un mot de
    passe, rangé au coffre ; `http://` refusé ; refusé partout ailleurs par le contrôle
    commun (`net::parse_url`) ; bases existantes nettoyées au démarrage
    (`store::url_passwords`), le mot de passe d'une tâche non finie gardé au coffre ;
    bibliothèque nettoyée aussi par `history::origin` ; un plugin ne reçoit plus une
    adresse au mot de passe. SPEC 5.1, guide.
  - B4 : « Le retrouver… » enregistre la SHA-256 du fichier accepté par la taille.
    SPEC 7.23, schéma de `history.locate`, guide.
- **0.2.1 publiée le 2026-12-08** sur le commit 2794c19, B2 et B4 compris
  (`docs/PUBLICATION.md`, section 6 quater). B5 reste un risque résiduel noté, sans correctif.
