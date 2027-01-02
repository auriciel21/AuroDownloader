# Publication d'AuroDownloader

Procédure du mainteneur (phase 7, étape 8 ; SPEC 4.6). Tout ce qui crée un dépôt, une clé
ou un secret, et tout envoi vers GitHub, se fait par le mainteneur lui-même : jamais par
Claude. Les clés privées ne quittent pas sa machine, sauf vers les secrets GitHub. Elles se
rangent hors du dossier du projet : le `.gitignore` ne couvre ni `.key` ni `.jks`, et un
`git add` trop large les enverrait. Les commandes ci-dessous sont pour PowerShell.

Vue d'ensemble :

| Quoi | Où | Obligatoire |
|---|---|---|
| Dépôt `auriciel21/AuroDownloader`, public | GitHub | Oui |
| Clé des mises à jour (Tauri) | Machine du mainteneur, secrets GitHub, clé publique dans `tauri.conf.json` | Oui |
| Magasin de clés Android | Machine du mainteneur, secrets GitHub | Oui |
| Signature Windows par SignPath Foundation | Compte SignPath, secrets et variables GitHub | Non retenue (2026-11-26) : installateurs non signés, utilisateurs avertis |
| Signature de l'extension Firefox par Mozilla | Compte addons.mozilla.org, secrets GitHub | Non : sans elle, Firefox ne charge l'extension que temporairement (section 7) |
| Image Docker sur GHCR | Paquet `ghcr.io/auriciel21/aurodownloader`, rendu public une fois | Oui, envoyée d'office à chaque publication (section 8) |
| Image Docker sur Docker Hub | Compte Docker Hub, secrets et variable GitHub | Non : sans eux, GHCR seul (section 8) |

## 1. Créer le dépôt et y pousser le code

1. Le dépôt **auriciel21/AuroDownloader** existe depuis le 2026-11-25 : **public**, créé
   vide (sans README, licence ni `.gitignore` : ils existent déjà). Son adresse est écrite
   dans les README, le guide, `scripts/latest-json.mjs` et l'application de bureau
   (`update.rs`, adresse des mises à jour de `tauri.conf.json`) : la changer partout si le
   dépôt change de nom ou de propriétaire.
2. Dans le dossier du projet :

   ```
   git remote add origin https://github.com/auriciel21/AuroDownloader.git
   git push -u origin main
   ```

3. Réglages du dépôt, « Actions », « General » : autoriser les actions ; « Workflow
   permissions » : laisser « Read repository contents » (la publication demande elle-même
   le droit d'écrire, pour son seul brouillon).
4. Le premier envoi lance la CI (`.github/workflows/ci.yml`). Elle n'a jamais tourné avant :
   voir la section 6 pour ce qui reste à vérifier à ce premier passage.

## 2. Clé des mises à jour (obligatoire)

Elle signe chaque mise à jour du bureau ; l'application refuse une mise à jour qui n'est pas
signée par elle.

1. Créer la clé, avec un mot de passe solide (demandé par la commande) :

   ```
   New-Item -ItemType Directory -Force "$env:USERPROFILE\.tauri"
   cargo tauri signer generate -w "$env:USERPROFILE\.tauri\aurodownloader.key"
   ```

   Deux fichiers : `aurodownloader.key` (privée) et `aurodownloader.key.pub` (publique).
   (`%USERPROFILE%` est la syntaxe de cmd : sous PowerShell, il ferait un dossier de ce nom.)
2. Copier le contenu de `aurodownloader.key.pub` dans `apps/desktop/tauri.conf.json`, à la
   place de la valeur vide de `plugins.updater.pubkey`, sur une seule ligne ; faire un commit
   et le pousser, puis attendre le vert de la CI. Tant que cette valeur est vide, la mise à
   jour reste « non configurée » et la publication refuse de démarrer. La variante d'essai
   garde une clé vide (`tauri.essai.json`) : elle ne se met jamais à jour. Les constructions
   locales (`bundle.ps1`, `bundle.sh`) n'ont pas besoin de la clé privée : seule la
   publication signe.

   ```
   Get-Content -Raw "$env:USERPROFILE\.tauri\aurodownloader.key.pub" | Set-Clipboard
   ```

3. Dans le dépôt, « Settings », « Secrets and variables », « Actions », « New repository
   secret » :
   - `TAURI_SIGNING_PRIVATE_KEY` : tout le contenu du fichier `aurodownloader.key`
     (`Get-Content -Raw "$env:USERPROFILE\.tauri\aurodownloader.key" | Set-Clipboard`) ;
   - `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` : son mot de passe.
4. **Sauvegarde** : garder la clé privée et son mot de passe en deux endroits sûrs (par
   exemple un gestionnaire de mots de passe et une copie hors ligne). Perdue, plus aucune
   mise à jour ne peut atteindre les installations existantes ; volée, quelqu'un qui
   contrôlerait aussi les publications pourrait faire passer une fausse mise à jour.

## 3. Magasin de clés Android (obligatoire)

Il signe l'APK. Android n'installe une nouvelle version par-dessus l'ancienne que si elle est
signée par la même clé.

1. Créer le magasin (le `keytool` d'un JDK 17 ou plus) :

   ```
   New-Item -ItemType Directory -Force "$env:USERPROFILE\.android-keys"
   keytool -genkeypair -v -keystore "$env:USERPROFILE\.android-keys\aurodownloader.jks" -alias aurodownloader -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=AuroDownloader"
   ```

   `-dname` : sans lui, keytool demande nom, organisation et ville, et les écrit dans le
   certificat ; or ce certificat se lit dans chaque APK publié, et la publication l'affiche
   dans son journal public (`apksigner verify --print-certs`). Rien de personnel n'y entre
   ainsi. Le magasin est au format PKCS12 (par défaut depuis le JDK 9) : un seul mot de
   passe, demandé une fois, vaut pour le magasin et pour la clé.
2. Son contenu en base64, copié dans le presse-papiers :

   ```
   [Convert]::ToBase64String([IO.File]::ReadAllBytes("$env:USERPROFILE\.android-keys\aurodownloader.jks")) | Set-Clipboard
   ```

3. Secrets du dépôt :
   - `ANDROID_KEYSTORE_BASE64` : ce texte ;
   - `ANDROID_KEYSTORE_PASSWORD` : le mot de passe du magasin ;
   - `ANDROID_KEY_ALIAS` : `aurodownloader` ;
   - `ANDROID_KEY_PASSWORD` : le même mot de passe (PKCS12).
4. **Sauvegarde** : comme pour la clé des mises à jour. Perdu, les utilisateurs devront
   désinstaller l'application pour installer une version signée d'une autre clé.

## 4. Signature Windows par SignPath (non retenue)

**Décision du 2026-11-26 : pas de SignPath.** Les installateurs Windows sont publiés non
signés : SmartScreen affiche « éditeur inconnu » à l'installation, tout le reste fonctionne.
L'utilisateur en est averti avant l'installation : le workflow ajoute l'avertissement aux
notes de chaque publication, et le README et le guide le disent. Rien à faire dans cette
section ; elle reste pour mémoire, si la décision change un jour. La signature s'active
d'elle-même quand le secret `SIGNPATH_API_TOKEN` existe.

1. Relire les conditions de SignPath Foundation (`signpath.org`, page des conditions) : elles
   peuvent changer. Au 2026-11-18 : licence libre reconnue par l'OSI (GPL-3.0 : oui), dépôt
   public, paquets construits par la CI à partir de ce dépôt, mention de SignPath et page de
   politique de signature publiées par le projet ; l'éditeur affiché par Windows est
   « SignPath Foundation ».
2. Déposer la demande. Une fois le projet accepté, dans SignPath : une configuration
   d'artefact qui signe le fichier `.exe` de l'artefact (installateur NSIS), et une
   politique de signature de publication.
3. Dans le dépôt :
   - secret `SIGNPATH_API_TOKEN` ;
   - variables (« Variables », pas « Secrets ») `SIGNPATH_ORGANIZATION_ID`,
     `SIGNPATH_PROJECT_SLUG`, `SIGNPATH_SIGNING_POLICY_SLUG`.
4. À la publication suivante, chaque installateur Windows part chez SignPath, revient signé,
   et sa signature est vérifiée avant d'être signé pour la mise à jour.

## 5. Publier une version

1. Régler la version partout, puis rafraîchir les `Cargo.lock` :

   ```
   sh scripts/version.sh 0.2.0
   cargo update --workspace --offline
   cargo update --workspace --offline --manifest-path apps/desktop/Cargo.toml
   ```

   `sh scripts/version.sh` seul affiche la version de chaque fichier ; `--check 0.2.0`
   vérifie qu'ils portent tous celle-là (c'est ce que fait la publication).
2. Faire passer la CI sur ce commit (pousser `main`, attendre le vert).
3. Créer l'étiquette **annotée** : son message devient les notes de la version, montrées
   dans l'application avant la mise à jour (texte simple, en français et en anglais si
   possible).

   ```
   git tag -a v0.2.0 -m "Notes de la version…"
   git push origin v0.2.0
   ```

4. Le workflow « Publication » (`.github/workflows/release.yml`) :
   - vérifie la version, la clé publique et les secrets ;
   - prépare l'extension de navigateur (`.zip`), et la fait signer par Mozilla (`.xpi`) si
     ses secrets existent (section 7) ;
   - construit les installateurs NSIS (x64 et ARM64), les `.deb` et AppImage (x64 et
     aarch64), qui gardent l'extension dans leur dossier `extensions`, l'APK (arm64 ; jusqu'à
     trois essais quand Maven Central refuse un téléchargement, depuis le 2026-12-14) ;
   - construit les archives pour serveur (`AuroDownloader-server_…_linux_x86_64.tar.gz` et
     `…_aarch64.tar.gz` : `aurod` et `auro` statiques, service systemd, `install.sh`) ;
   - fait signer les installateurs Windows par SignPath si elle est configurée (non retenue :
     sinon, ajoute aux notes l'avertissement des installateurs non signés) ;
   - signe les installateurs et les AppImage pour la mise à jour, puis l'APK ;
   - prépare un **brouillon** de publication avec `latest.json` et `SHA256SUMS`.
5. Relire le brouillon (onglet « Releases ») : quatre installateurs ou AppImage avec leur
   `.sig`, deux `.deb`, deux archives pour serveur, l'APK, l'extension (`_extension.zip`, `_edge.zip` depuis la 0.6.0, et
   `_firefox.xpi` si la
   signature Firefox est configurée), `latest.json`, `SHA256SUMS` ; essayer au moins un
   installateur.
   Puis, dans « Edit », **« Release label » à « Latest »**, et « Publish release ».
6. Vérifier qu'elle est bien la « dernière publication » : l'adresse
   `https://github.com/auriciel21/AuroDownloader/releases/latest/download/latest.json`, celle
   que consultent les applications installées, doit rendre la nouvelle version. Les
   applications la trouvent alors dans la journée (au plus une recherche par jour), et la
   proposent.
7. « Publish release » lance aussi le workflow « Image Docker » (`.github/workflows/docker.yml`,
   onglet « Actions ») : image du moteur construite depuis l'étiquette pour amd64 et arm64,
   essayée, puis envoyée à GHCR et à Docker Hub (section 8). Attendre son vert, puis vérifier
   comme à la section 8. Un échec ne touche pas la publication : corriger, puis relancer à la
   main.
8. Il lance aussi le workflow « winget » : proposer ses fichiers à Microsoft (section 10).

Un brouillon raté : le supprimer, ainsi que l'étiquette (`git push origin
:refs/tags/v0.2.0`, puis `git tag -d v0.2.0`), corriger, recommencer. Une version
**publiée**, elle, ne change plus : les publications du dépôt sont immuables (ni étiquette
ni fichier modifiables après « Publish release »). Un défaut trouvé ensuite se corrige par
une nouvelle version (0.2.1…).

La page du brouillon ne montre plus de case « Set as the latest release » : c'est « Release
label » qui la remplace. Choisir « Latest » (ni « None » ni « Pre-release »). Avec « None »,
la publication précédente reste la « dernière version », et aucune application installée ne
voit la nouvelle : c'est arrivé à 0.1.1 (section 6 bis). La première version, seule, était
devenue la dernière d'office. Si c'est fait après coup, le libellé se change encore sur une
publication immuable (« Edit », « Latest », « Update release ») ; seuls ses fichiers et son
étiquette sont figés.

## 6. Premier passage (version 0.1.0, 2026-12-02)

La CI (`ci.yml`) tourne sur GitHub depuis le premier envoi : machines ARM `windows-11-arm` et
`ubuntu-24.04-arm` (moteur et bureau), émulateur Android (tests instrumentés), banc de
performance du lundi. Le workflow de publication a réussi dès son premier passage
(étiquette `v0.1.0`, commit 36eeca4) : installateurs NSIS x64 et ARM64, `.deb` et AppImage
amd64 et aarch64 (`ubuntu-22.04` et `ubuntu-22.04-arm`), APK signé, brouillon avec
`latest.json`, `SHA256SUMS` et l'avertissement des installateurs non signés.

Vérifié avant « Publish release » :

- empreintes de l'installateur x64 et de l'APK face à `SHA256SUMS` ;
- certificat de l'APK `CN=AuroDownloader`, RSA 4096 bits (signatures v2 et v3) ;
- installateur x64 lancé par le mainteneur sur sa propre installation (version du
  2026-11-10, base en version 7 migrée en 21 sans perte ; dossier des données copié avant).

Une fois publiée, « Rechercher maintenant » répond « à jour (version 0.1.0) ».

Un fichier de trop, `AuroDownloader_0.1.0_arm64.apk.idsig` (signature v4 d'`apksigner`, sans
danger), reste dans 0.1.0, puisque la publication est immuable ; le workflow ne le produit
plus.

Restait à faire à la prochaine version : l'essai de bout en bout de la mise à jour. Une
installation en 0.1.0 doit proposer la suivante, vérifier sa signature, l'installer sur accord
et redémarrer. Fait avec 0.1.1 (section 6 bis).

## 6 bis. Version 0.1.1 (2026-12-03)

Étiquette `v0.1.1` (commit 63aea8e), notes en français et en anglais dans son message.
Workflow réussi : 15 fichiers, dont le premier `_firefox.xpi` signé par Mozilla (fichiers de
signature `META-INF/mozilla.rsa` et `cose.sig`, identifiant `extension@aurodownloader.org`).
Vérifié après la publication : empreintes de l'installateur x64, de l'APK, du `.xpi` et de
`latest.json` face à `SHA256SUMS` ; `latest.json` annonce 0.1.1 et ses quatre paquets signés.

Publiée d'abord avec « Release label » à « None » : la 0.1.0 est restée la « dernière
version » (15 minutes sans changement), et `latest.json` de la dernière version annonçait
toujours 0.1.0. Corrigé par « Latest » sur la publication, puis la procédure (section 5).

Essai de bout en bout de la mise à jour, sur l'installation 0.1.0 du mainteneur (Windows x64) :
« Rechercher maintenant » ouvre « Nouvelle version » (0.1.1 face à 0.1.0, notes complètes),
« Installer et redémarrer » télécharge, vérifie et installe la nouvelle version ; Options ›
À propos montre ensuite « AuroDownloader 0.1.1, moteur 0.1.1 », et « Rechercher
maintenant » répond « AuroDownloader est à jour (version 0.1.1) ». Aucune migration de la
base dans cette version.

## 6 ter. Version 0.2.0 (2026-12-07)

Première pose de l'étiquette `v0.2.0` le 2026-12-05 (commit 6289970). Workflow réussi, mais
sans `.xpi` : Mozilla a mis la version « En attente de validation », et la signature a
dépassé ses 30 minutes. Décision du mainteneur : attendre 24 heures avant de publier sans
lui.

En attendant, audit de la phase 8 (`docs/AUDIT-BIBLIOTHEQUE.md`) : un défaut grave
(B1 : « Retélécharger » s'arrêtait devant sa propre entrée de la bibliothèque) a fait
**refaire la version** avant toute publication, comme le prévoit la section 5. Brouillon et
étiquette supprimés, correctifs B1 et B3 (commit 2f5ff59, CI verte), étiquette reposée sur
lui avec les mêmes notes. Le second passage du workflow a réussi ; Mozilla y a refusé la
signature en quelques secondes, ce numéro de version lui ayant déjà été envoyé (section 7).
L'extension était identique entre les deux commits.

Toujours « En attente de validation » après plus de 24 heures : publiée le 2026-12-07
**sans `.xpi`**, « Release label » à « Latest ». Une publication étant immuable, le `.xpi`
ne pourra plus y être joint : celui de la 0.2.0 ira dans la 0.2.1. L'extension Firefox 0.1.1
déjà installée reste utilisable avec le moteur 0.2.0 (protocole inchangé) ; seul lui manque
l'avertissement « déjà téléchargé ». Les installateurs de cette version n'ont pas le `.xpi`
dans leur dossier `extensions` ; l'archive `_extension.zip` est jointe comme d'habitude.
Mozilla l'a approuvée le jour même, quelques heures après la publication : le `.xpi` signé,
téléchargé du Developer Hub et vérifié (fichiers de signature, identifiant, version, contenu
égal à `extension/`), a servi à l'installer dans le Firefox du mainteneur ; la 0.2.1 aura le
sien.

Vérifié après la publication : les 11 empreintes de `SHA256SUMS` égales à celles que GitHub
a calculées pour les fichiers publiés ; `latest.json` de la dernière version annonce 0.2.0,
ses quatre paquets pointent vers `v0.2.0` et chaque signature est celle de son `.sig`.

Mise à jour depuis l'installation 0.1.1 du mainteneur (Windows x64) : moteur arrêté par
« Quitter et arrêter les téléchargements » et `auro.db` copiée à part ; la mise à jour
proposée, installée sur accord, a redémarré l'application. Options › À propos montre
« AuroDownloader 0.2.0, moteur 0.2.0 ». Le moteur a fait sa copie `auro.db.bak-v21`,
puis migré la base de la version 21 à la 27 avant de démarrer, sans avertissement dans son
journal. Les tâches sont intactes, et la Bibliothèque montre tout l'historique (118
entrées) ; les fichiers déplacés à la main depuis leur téléchargement y sont marqués
« introuvable », comme prévu (SPEC 7.23).

## 6 quater. Version 0.2.1 (2026-12-08)

Correctifs B2 et B4 de l'audit de la bibliothèque (commit 2277228), version portée par le
commit 2794c19 (CI verte), étiquette `v0.2.1` avec les notes en français et en anglais.
Workflow réussi ; Mozilla a signé l'extension en deux minutes et demie, sans mise en
attente : 17 fichiers, dont `_firefox.xpi` (fichiers de signature, identifiant, version
0.2.1, contenu égal à `extension/` ; Mozilla ne fait que remettre en forme les espaces de
`manifest.json`, au contenu JSON inchangé). Publiée avec « Release label » à « Latest ».

Vérifié après la publication : les 12 empreintes de `SHA256SUMS` égales à celles que GitHub
a calculées ; `latest.json` de la dernière version annonce 0.2.1, ses quatre paquets
pointent vers `v0.2.1` et chaque signature est celle de son `.sig`.

Mise à jour depuis l'installation 0.2.0 du mainteneur (Windows x64), par « Rechercher
maintenant » : Options › À propos montre « AuroDownloader 0.2.1, moteur 0.2.1 », et le
journal du moteur son démarrage en 0.2.1, sans avertissement. Pas de migration, donc pas de
copie `auro.db.bak-v…` ; aucune adresse enregistrée ne portait de mot de passe (le
nettoyage du démarrage n'a rien écrit au journal).

## 6 quinquies. Version 0.2.2 (2026-12-10)

Détection des vidéos par l'extension, titres et flux HLS des vidéos, file d'écriture et
`.part` creux sous Windows, IPv4 d'abord (commits 48fd062 à 3ab4ad8), version portée par le
commit 1a935ee (CI verte, ARM64 et émulateur compris). Avant l'étiquette, campagne longue
sur ce commit, sous Windows et sous Linux (WSL) : licences, fuzzing de l'interface distante
(5 000 cas), bancs d'`aurod`, des copies de sites, des vidéos et des torrents (150 cycles
chacun), banc de reprise de 1 000 cycles sur 1 Gio ; tout vert, aucun fichier faux.
Étiquette `v0.2.2` avec les notes en français et en anglais ; workflow réussi en 36 minutes,
`.xpi` signé par Mozilla : 17 fichiers. Publiée avec « Release label » à « Latest ».

Vérifié après la publication : les 12 empreintes de `SHA256SUMS` égales à celles que GitHub
a calculées ; `latest.json` de la dernière version annonce 0.2.2, ses quatre paquets
pointent vers `v0.2.2` et chaque signature est celle de son `.sig` ; `_firefox.xpi` en
version 0.2.2, signé, contenu égal à `extension/` (`manifest.json` remis en forme seulement).

Mise à jour depuis l'installation 0.2.1 du mainteneur (Windows x64), par « Rechercher
maintenant » : Options › À propos montre « AuroDownloader 0.2.2, moteur 0.2.2 » ; base
migrée de 27 à 28, copie `auro.db.bak-v27` écrite avant ; journal du moteur : démarrage en
0.2.2, sans avertissement.

## 6 sexies. Version 0.2.3 (2026-12-12)

HLS par le moteur (morceaux à plusieurs à la fois, morceau de tête figé redemandé),
HTTP/1.1 seulement, sites protégés laissés au navigateur par l'extension (commits 451a187
à 3f2d24f), version portée par le commit 66e16d6 (CI verte, ARM64 et émulateur compris).
Avant l'étiquette, campagne longue sur 3f2d24f, sous Windows et sous Linux (WSL) :
licences, fuzzing de l'interface distante (5 000 cas), bancs d'`aurod`, des copies de
sites, des vidéos et des torrents (150 cycles chacun), banc de reprise de 1 000 cycles sur
1 Gio ; tout vert, aucun fichier faux. Étiquette `v0.2.3` avec les notes en français et en
anglais ; workflow réussi en 36 minutes, `.xpi` signé par Mozilla : 17 fichiers. Publiée
avec « Release label » à « Latest ».

Vérifié après la publication : les 12 empreintes de `SHA256SUMS` égales à celles que GitHub
a calculées ; `latest.json` de la dernière version annonce 0.2.3, ses quatre paquets
pointent vers `v0.2.3` et chaque signature est celle de son `.sig` ; `_firefox.xpi` en
version 0.2.3, signé, contenu égal à `extension/` (`manifest.json` remis en forme seulement).

Mise à jour depuis l'installation 0.2.2 du mainteneur (Windows x64), par « Rechercher
maintenant » : Options › À propos montre « AuroDownloader 0.2.3, moteur 0.2.3 » ; base
migrée de 28 à 29, copie `auro.db.bak-v28` écrite avant ; journal du moteur : démarrage en
0.2.3, sans avertissement.

## 6 septies. Version 0.2.4 (2026-12-14)

Destinations documents sous Android (emplacements du sélecteur de stockage, carte SD comprise :
attente dans le dossier de l'application, copie par le moteur, SPEC 7.5 bis), Android 8 à 10,
recherche des mises à jour à chaque lancement (commits 5a22539 à 08b0084), version portée par
le commit aef257a (CI verte, ARM64 et émulateurs Android 8.0, 10, 13 et 14 compris). Avant
l'étiquette, campagne longue sur ce contenu, sous Windows et sous Linux (WSL) : licences,
fuzzing de l'interface distante (5 000 cas), bancs d'`aurod`, des copies de sites, des vidéos,
des torrents et, pour la première fois, de la copie vers un document (150 cycles chacun), banc
de reprise de 1 000 cycles sur 1 Gio ; tout vert, aucun fichier faux. Étiquette `v0.2.4` avec
les notes en français et en anglais.

Premier passage du workflow en échec sur le seul travail Android : Maven Central a répondu
`429 Too Many Requests` à chaque composant de Gradle, avant toute compilation. Le travail
relancé seul (« Re-run failed jobs ») a réussi, les autres fichiers gardés : 17 fichiers,
`.xpi` signé par Mozilla sans attente. Publiée avec « Release label » à « Latest ».

Vérifié après la publication : les 12 empreintes de `SHA256SUMS` égales à celles que GitHub
a calculées ; `latest.json` de la dernière version annonce 0.2.4, ses quatre paquets
pointent vers `v0.2.4` et chaque signature est celle de son `.sig` ; `_firefox.xpi` en
version 0.2.4, signé, contenu égal à `extension/` (`manifest.json` remis en forme seulement).

Mise à jour depuis l'installation 0.2.3 du mainteneur (Windows x64), proposée par la boîte
« Nouvelle version » : Options › À propos montre « AuroDownloader 0.2.4, moteur 0.2.4 » ; base
migrée de 29 à 30, copie `auro.db.bak-v29` écrite avant ; journal du moteur : démarrage en
0.2.4, sans avertissement.

## 6 octies. Version 0.2.5 (2026-12-14)

Sous Android, raison d'un échec montrée sans rechargement et document copié relu par SHA-256
sur le stockage de l'appareil (copie relue différente : document effacé, échec relançable) ;
nouvel essai de Gradle à la publication sur une erreur de téléchargement (commits 81d45f6 et
e0ccc2f), version portée par le commit 28e1741 (CI verte, ARM64 et émulateurs Android
compris). Seuls la copie vers un document et Android ont changé depuis la 0.2.4 : pas de
campagne longue, mais le banc de la copie vers un document (150 cycles) vert sous Windows et
sous Linux (WSL), avec les tests et `clippy`. Un échec du banc court des
torrents sur la machine ARM64 de la CI (module inchangé, graine rejouée sans échec en local)
est passé au second essai. Étiquette `v0.2.5` avec les notes en français et en anglais.

Premier passage du workflow en échec à l'étape du brouillon : GitHub a répondu `408 Upload
body timed out` pendant l'envoi du `.deb` ARM64. Le brouillon incomplet effacé (étiquette
gardée), le travail relancé seul (« Re-run failed jobs ») a réussi : 17 fichiers, `.xpi`
signé par Mozilla. Publiée avec « Release label » à « Latest ».

Vérifié après la publication : les 12 empreintes de `SHA256SUMS` égales à celles que GitHub
a calculées ; `latest.json` de la dernière version annonce 0.2.5, ses quatre paquets
pointent vers `v0.2.5` et chaque signature est celle de son `.sig` ; `_firefox.xpi` en
version 0.2.5, signé, contenu égal à `extension/` (`manifest.json` remis en forme seulement) ;
APK égal à son empreinte.

APK publié installé sur la tablette (Android 15) : copie vers un dossier de la carte SD relue
avant l'effacement du fichier en attente, empreinte juste après démontage et remontage de la
carte ; carte démontée : raison de l'échec (« création du document impossible ») affichée
aussitôt, « Relancer » recopie sans retélécharger, empreinte juste. Mise à jour depuis
l'installation 0.2.4 du mainteneur (Windows x64), proposée par la boîte « Nouvelle version » :
Options › À propos montre « AuroDownloader 0.2.5, moteur 0.2.5 » ; aucune migration (base en
version 30) ; journal du moteur : démarrage en 0.2.5, sans avertissement.

## 6 nonies. Version 0.3.0 (2026-12-18)

Phase 9 : recherche à syntaxe, statistiques, abonnements vidéo, notifications, contenu des
archives, analyse antivirus, export et import des réglages (SPEC 7.23 à 7.27). Publiée après
la porte de la phase 9, franchie le 2026-12-18 (SPEC 9.3) : audit `docs/AUDIT-PHASE9.md` et
ses correctifs (commits 1f7c21a et 7997bc3), bancs de reprise longs verts sous Windows et
Linux, migration essayée sur une base fabriquée par la 0.2.5 (version 30 à 35). Version
portée par le commit 4e7a234 (CI verte, ARM64 et émulateurs Android compris). Étiquette
`v0.3.0` avec les notes en français et en anglais.

Workflow réussi du premier coup (32 minutes) : 17 fichiers, `.xpi` signé par Mozilla.
Publiée avec « Release label » à « Latest ».

Vérifié après la publication : les 12 empreintes de `SHA256SUMS` égales à celles que GitHub
a calculées ; `latest.json` de la dernière version annonce 0.3.0, ses quatre paquets
pointent vers `v0.3.0` et chaque signature est celle de son `.sig` ; `_firefox.xpi` en
version 0.3.0, signé ; APK égal à son empreinte. L'interface `releases/latest` de l'API de
GitHub a rendu la 0.2.5 quelques minutes encore (cache), quand l'adresse lue par les
applications rendait déjà la 0.3.0.

Mise à jour depuis l'installation 0.2.5 du mainteneur (Windows x64), proposée par la boîte
« Nouvelle version » au lancement : Options › À propos montre « AuroDownloader 0.3.0, moteur
0.3.0 », avec les onglets « Notifications » et « Antivirus » ; base migrée de 30 à 35 au
premier démarrage ; journal du moteur : démarrage en 0.3.0, sans avertissement.

## 6 decies. Version 0.3.1 (2026-12-18)

Phase 10, étape 1 : bibliothèque et « déjà téléchargé » sous Android, « Retirer de la
bibliothèque » (bureau, page, `auro history remove`), correctif de la pause des copies de
sites (072e975). Sans migration de la base. Publiée après les essais réels de l'étape
(tablette Android 15 et téléphone Android 17, TalkBack ; SPEC 7.23, commit b313641), selon
la décision du 2026-12-18 : une 0.3.x après l'étape, passée par la CI et une mise à jour
essayée, sans campagne longue (SPEC 9.3). Version portée par le commit be2bed9 (CI verte,
ARM64, Docker et émulateurs Android compris). Étiquette `v0.3.1` avec les notes en français
et en anglais.

Workflow réussi du premier coup : 17 fichiers, `.xpi` signé par Mozilla. Publiée avec
« Release label » à « Latest ».

Vérifié après la publication : les 12 empreintes de `SHA256SUMS` égales à celles que GitHub
a calculées ; `latest.json` de la dernière version annonce 0.3.1, ses quatre paquets
pointent vers `v0.3.1` et chaque signature est celle de son `.sig` ; `_firefox.xpi` en
version 0.3.1, signé ; APK égal à son empreinte, `versionCode` 301.

Mise à jour depuis l'installation 0.3.0 du mainteneur (Windows x64), proposée par la boîte
« Nouvelle version » au lancement : Options › À propos montre « AuroDownloader 0.3.1, moteur
0.3.1 » ; journal du moteur : démarrage en 0.3.1, sans avertissement.

## 6 undecies. Version 0.3.2 (2026-12-19)

Phase 10, étape 2 : projets, comptes et réglages sous Android (onglet « Projets »,
identifiants de sites, clés SSH, notifications, export et import des réglages, « À propos »),
coffre des secrets par le Keystore, boîtes au-dessus du clavier. Sans migration de la base.
Publiée après les essais réels de l'étape (tablette Android 15 et téléphone Android 17,
TalkBack ; correctifs d045486 et aa85e8a), selon la décision du 2026-12-18 : une 0.3.x après
l'étape, passée par la CI et une mise à jour essayée, sans campagne longue (SPEC 9.3).
Version portée par le commit c885866. Étiquette `v0.3.2` avec les notes en français et en
anglais.

La CI de c885866 a échoué sous Windows (travail « moteur (windows-latest) ») sur deux tests
instables, sans défaut du produit : la version courte du banc `crash_site`, dont le tirage
pouvait ne mettre à jour aucune copie finie sur une machine lente, et
`a_disk_filling_up_stops_the_running_task_cleanly`, où tout le fichier pouvait arriver avant
la mesure de la place. Corrigés dans les tests seuls par le commit 020a1fd (CI verte : les
20 travaux, ARM64, Docker et émulateurs Android compris). Les paquets de c885866 sont gardés :
020a1fd ne touche pas au code livré.

Workflow réussi du premier coup (36 minutes) : 17 fichiers, `.xpi` signé par Mozilla. Publiée
après la CI verte de 020a1fd, avec « Release label » à « Latest » ; publication immuable.

Vérifié après la publication : les 12 empreintes de `SHA256SUMS` égales à celles que GitHub
a calculées ; `latest.json` de la dernière version annonce 0.3.2, ses quatre paquets
pointent vers `v0.3.2` et chaque signature est celle de son `.sig` ; `_firefox.xpi` en
version 0.3.2, signé, son `manifest.json` égal à celui du dépôt en JSON (Mozilla le réécrit à
la signature) ; APK en `versionCode` 302, signatures v2 et v3 valides, certificat inchangé
depuis la 0.3.0.

Mise à jour depuis l'installation 0.3.1 du mainteneur (Windows x64), proposée par la boîte
« Nouvelle version » au lancement : Options › À propos montre « AuroDownloader 0.3.2, moteur
0.3.2 » ; journal du moteur : démarrage en 0.3.2, sans avertissement.

## 6 duodecies. Première image Docker (v0.3.2, 2026-12-25)

Compte Docker Hub `auriciel21`, dépôt public `auriciel21/aurodownloader`, jeton « Read & Write »,
secrets `DOCKERHUB_USERNAME`, `DOCKERHUB_TOKEN` et variable `DOCKERHUB_REPOSITORY` créés par le
mainteneur (section 8). Workflow « Image Docker » lancé à la main sur `v0.3.2` (déjà publiée,
sans `docker.yml`) :

- premier lancement : échec à l'envoi, sans rien envoyer (sortie de travail retirée par GitHub,
  le nom du compte Docker Hub étant un secret ; section 8), corrigé par ff33fea ;
- second lancement : vert en six minutes et demie (chaque architecture construite, essayée et
  envoyée en cinq minutes environ) ; `0.3.2`, `0.3` et `latest` sur GHCR et Docker Hub, même
  liste `sha256:db7a1380…` (amd64, arm64, attestations), annotations OCI justes (révision
  `c885866`), paquet GHCR public d'emblée, vérifiés sans compte par l'interface des registres.

## 6 terdecies. Version 0.4.0 (2026-12-28)

Phase 10, étapes 3 à 7 : extraction des archives, listes de lecture vidéo et « déjà téléchargé »
partout, liens de la page ouverte envoyés par l'extension, navigation privée en mémoire
seulement, image Docker, durée de partage des torrents, dépendances à jour ; correctifs Q1 à Q8
de l'audit. Publiée après la porte de la phase 10 (`docs/AUDIT-PHASE10.md`). Version portée par
le commit b55d27b (CI n° 210 verte). Étiquette `v0.4.0` avec les notes en français et en anglais.

Workflow réussi du premier coup (29 minutes) : 17 fichiers, `.xpi` signé par Mozilla.

Vérifié sur le brouillon, avant la publication (cinq fichiers téléchargés par le mainteneur) :
empreintes de l'installateur x64, de l'APK, du `.xpi` et de `latest.json` face à `SHA256SUMS` ;
signature de mise à jour de l'installateur x64 vérifiée avec la clé publique de
`tauri.conf.json` ; notes de `latest.json` égales à celles de l'étiquette ; APK en
`versionCode` 400, signatures v2 et v3 valides, même certificat que la 0.3.2 ; `_firefox.xpi`
en version 0.4.0, avec les fichiers de signature de Mozilla, contenu égal à celui du dépôt.
Attention : un ancien `SHA256SUMS` resté dans le dossier des téléchargements fait nommer le
nouveau « SHA256SUMS (1) ».

Vérifié après la publication : publication immuable, dernière version ; les 12 empreintes de
`SHA256SUMS` égales à celles que GitHub a calculées ; `latest.json` annonce 0.4.0, ses quatre
paquets pointent vers `v0.4.0` et chaque signature est celle de son `.sig`.

Workflow « Image Docker » lancé pour la première fois par la publication elle-même, vert :
`0.4.0`, `0.4` et `latest`, même empreinte `sha256:998cb2a5…` sur GHCR et Docker Hub, amd64 et
arm64.

Mise à jour depuis l'installation 0.3.2 du mainteneur (Windows x64) : Options › À propos montre
« AuroDownloader 0.4.0, moteur 0.4.0 » ; base migrée de la version 35 à la 38 après sa copie
`auro.db.bak-v35`, intégrité bonne, toutes les lignes d'avant intactes (182 entrées de la
bibliothèque, 49 tâches) ; journal du moteur sans avertissement.

## 6 quaterdecies. Version 0.5.0 (2026-12-30)

Phase 11 : lien expiré repris depuis la page d'origine, rangement selon l'âge, compléments
d'Android (Metalink, miroirs, analyse de liens, tags et note, VirusTotal), essais au lecteur
d'écran ; correctifs R1 à R6 de l'audit. Publiée après la porte de la phase 11
(`docs/AUDIT-PHASE11.md`). Version portée par le commit 9b9c17d (CI n° 225 verte, partie avec
retard : incident de GitHub Actions). Étiquette `v0.5.0` avec les notes en français et en anglais.

Workflow réussi du premier coup : 17 fichiers, `.xpi` signé par Mozilla.

Vérifié sur le brouillon, avant la publication (cinq fichiers téléchargés par le mainteneur) :
empreintes de l'installateur x64, de l'APK, du `.xpi` et de `latest.json` face à `SHA256SUMS` ;
signature de mise à jour de l'installateur x64 vérifiée avec la clé publique de
`tauri.conf.json` ; notes de `latest.json` égales à celles de l'étiquette ; APK en
`versionCode` 500, signatures v2 et v3 valides, même certificat que la 0.4.0 ; `_firefox.xpi`
en version 0.5.0, avec les fichiers de signature de Mozilla, contenu égal à celui du dépôt.

Vérifié après la publication : publication immuable, dernière version ; les 12 empreintes de
`SHA256SUMS` égales à celles que GitHub a calculées ; `latest.json` annonce 0.5.0, ses quatre
paquets pointent vers `v0.5.0` et chaque signature est celle de son `.sig`.

Workflow « Image Docker » lancé par la publication, vert : `0.5.0`, `0.5` et `latest`, même
empreinte `sha256:1253289b…` sur GHCR et Docker Hub, amd64 et arm64.

Installation du mainteneur (Windows x64) passée de la 0.4.0 à la 0.5.0 : Options › À propos montre
« AuroDownloader 0.5.0, moteur 0.5.0 » ; intégrité de la base bonne, journal du moteur sans
avertissement. **Cette mise à jour n'a pas essayé la migration 38 vers 40** : la base y était déjà.

Incident trouvé à cette occasion : le 2026-12-29 à 22 h 07, après l'essai 70, un `aurod` d'essai
(code de la phase 11) a ouvert la vraie base du mainteneur et l'a migrée de la version 38 à la 40.
Le moteur 0.4.0 installé refusait ensuite de l'ouvrir, et l'application est restée sans moteur
jusqu'à la 0.5.0. Rien de perdu : par rapport à la copie `auro.db.bak-v38`, toutes les entrées de la
bibliothèque sont intactes (190, plus une), une tâche terminée a quitté la liste et reste dans la
bibliothèque ; schéma égal à celui de la 0.5.0. Cause très probable, déduite et non prouvée :
`AURO_DAEMON`, posé pour l'application d'essai, transmis au navigateur qu'elle a ouvert, puis au
vrai relais, qui a lancé l'`aurod` d'essai au point d'accès par défaut. Règle ajoutée aux essais de
l'extension dans `CLAUDE.md`. La migration elle-même avait été essayée à part, sur une base
fabriquée par la 0.4.0 (`docs/AUDIT-PHASE11.md`).

## 7. Extension Firefox signée par Mozilla (facultative)

Sans signature, Firefox (version normale) ne charge l'extension que temporairement : elle
disparaît à sa fermeture. Mozilla signe gratuitement une extension distribuée hors de son
catalogue (« unlisted ») : elle n'apparaît pas sur addons.mozilla.org, et s'installe
durablement depuis le fichier `.xpi` signé. Chrome et Edge ne sont pas concernés : ils la
chargent depuis le dossier `extensions` de l'installation (mode développeur).

1. Se connecter à addons.mozilla.org avec un compte Mozilla, ouvrir le « Developer Hub » et
   accepter l'accord des développeurs (demandé au premier envoi si ce n'est pas fait avant).
2. Créer les clés de l'API : page « Gérer les clés d'API »
   (`https://addons.mozilla.org/developers/addon/api/key/`), « Générer de nouvelles
   informations d'identification ». Elle donne un « Émetteur JWT » (`user:…`) et un
   « Secret JWT » : le secret ne s'affiche qu'une fois.
3. Dans le dépôt (« Settings », « Secrets and variables », « Actions », « Secrets ») :
   - `AMO_JWT_ISSUER` : l'émetteur JWT ;
   - `AMO_JWT_SECRET` : le secret JWT.
4. À la publication suivante, le travail « extension » envoie l'extension à Mozilla
   (`web-ext sign --channel unlisted`), attend sa signature (30 minutes au plus), puis la
   joint à la publication (`AuroDownloader_<version>_firefox.xpi`) et aux installateurs
   (`extensions/AuroDownloader-firefox.xpi`). Le premier envoi enregistre l'identifiant
   `extension@aurodownloader.org` au nom de ce compte. Mozilla peut relire plus tard une
   extension hors catalogue.

Une signature refusée ou trop longue n'arrête pas la publication : le workflow l'avertit
(« extension Firefox non signée pour cette version »), et la publication part sans `.xpi`.
Un numéro de version déjà envoyé à Mozilla ne peut pas l'être de nouveau : relancer le
workflow ne le signera pas. Si Mozilla l'a signé après coup, le `.xpi` se télécharge depuis
le Developer Hub (« Gérer le statut et les versions ») et peut être joint à la main au
brouillon, sous le nom `AuroDownloader_<version>_firefox.xpi` ; les installateurs de cette
version ne l'auront pas. Refaire alors `firefox-updates.json` et `SHA256SUMS`, qui ne le
connaissent pas : `node scripts/firefox-updates.mjs v<version> <dossier du .xpi>
extension/manifest.json`. Ce n'est possible qu'avant « Publish release » : une publication
est immuable. Mozilla peut tarder plusieurs jours (0.2.0, section 6 ter) : fixer d'avance
l'attente acceptable, puis publier sans `.xpi`, qui ira dans la version suivante.

Mises à jour (SPEC 7.34, à partir de la 0.6.0) : l'extension porte l'adresse
`releases/latest/download/firefox-updates.json`. Le workflow joint ce fichier à chaque
publication (version, adresse et empreinte SHA-256 du `.xpi`) ; sans signature, il reprend
celui de la publication précédente. Vérifier avant « Publish release » que le brouillon le
contient. Les versions jusqu'à la 0.5.0 n'ont pas cette adresse : l'utilisateur installe la
0.6.0 à la main, une dernière fois. La première mise à jour automatique ne se verra donc qu'à
la version qui suit la 0.6.0.

Les clés se révoquent ou se refont sur la même page ; remplacer alors les deux secrets.

## 8. Image Docker (GHCR et Docker Hub)

Décisions du 2026-12-24 (SPEC 7.31) : l'image du moteur part quand une publication est
publiée, jamais avant, vers GHCR et Docker Hub ; étiquettes `X.Y.Z`, `X.Y` (seulement pour la
plus haute X.Y.z publiée) et `latest` (seulement pour la publication que GitHub marque
« Latest ») ; amd64 et arm64 ; attestation de provenance et SBOM. Le workflow construit chaque
architecture sur sa machine, essaie l'image (`packaging/docker/essai.sh`, le même essai que la
CI), l'envoie, vérifie que les couches envoyées sont celles de l'image essayée, puis pose les
étiquettes. Une étiquette `X.Y.Z` déjà présente dans un registre n'est jamais remplacée : le
workflow échoue.

### GHCR (une fois)

L'envoi se fait par le jeton du workflow ; rien à créer. Le premier envoi crée le paquet
`aurodownloader`, lié au dépôt. Celui du 2026-12-25 est sorti **public** d'emblée (lisible
sans compte), le dépôt l'étant ; s'il ne l'était pas :

1. Sur GitHub, profil, onglet « Packages », paquet `aurodownloader`, « Package settings ».
2. « Danger Zone », « Change visibility », « Public ».
3. Vérifier, dans « Manage Actions access », que le dépôt `AuroDownloader` y figure avec le rôle
   « Write » (il y est quand le paquet a été créé par son workflow).

### Docker Hub (facultatif)

1. Créer un compte sur hub.docker.com (gratuit), puis le dépôt public qui recevra l'image
   (par exemple `aurodownloader`, sous le nom du compte).
2. « Account settings », « Personal access tokens », « Generate new token » : un nom
   (`github-auro`), les droits « Read & Write », de préférence limité à ce dépôt. Le jeton ne
   s'affiche qu'une fois.
3. Dans le dépôt GitHub (« Settings », « Secrets and variables », « Actions ») :
   - secret `DOCKERHUB_USERNAME` : le nom du compte ;
   - secret `DOCKERHUB_TOKEN` : le jeton ;
   - variable (onglet « Variables ») `DOCKERHUB_REPOSITORY` : `<compte>/<dépôt>`, en minuscules.
4. Écrire à la main la description du dépôt sur Docker Hub (« Overview ») : le workflow ne la
   change pas. Reprendre au besoin la rubrique « Docker » du guide anglais
   (`docs/guide/en/12-command-line.md`).

Sans l'un des trois, le workflow envoie à GHCR seulement et le dit dans son résumé.

Le nom du compte étant un secret, GitHub le masque (`***`) partout dans les journaux du
workflow, nom de l'image GHCR compris, et retire toute sortie d'un travail qui le contient :
le workflow refait donc la liste des registres dans chaque travail
(`packaging/docker/labels.sh`). Premier lancement du 2026-12-25 raté pour cette raison
(sortie `images` retirée, envoi sans nom), corrigé par ff33fea.

### Lancer à la main

« Actions », « Image Docker », « Run workflow », sur la branche `main`, avec l'étiquette d'une
publication **déjà publiée** (`v0.3.2`) : pour la première image (une publication plus
ancienne que ce workflow), ou pour reprendre un envoi raté. Un brouillon est refusé. Une
version déjà présente dans un registre aussi : pour remplacer une image ratée, la supprimer
d'abord à la main du registre.

### Vérifier

Sous WSL (amd64) :

```
docker pull ghcr.io/auriciel21/aurodownloader:<version>
docker buildx imagetools inspect ghcr.io/auriciel21/aurodownloader:<version>
sh packaging/docker/essai.sh ghcr.io/auriciel21/aurodownloader:<version>
```

`imagetools inspect` doit lister `linux/amd64` et `linux/arm64`, et l'essai finir par
« essai : image … conforme ». Même chose avec `docker.io/<compte>/<dépôt>`. La page du paquet
GHCR doit montrer la description et la licence ; la provenance et le SBOM se lisent par
`docker buildx imagetools inspect <image>:<version> --format '{{ json .Provenance }}'` (ou
`.SBOM`).

## 9. Extension dans la boutique d'Edge

Compte développeur ouvert par l'utilisateur le 2026-12-31 (type individuel, gratuit). Textes :
`docs/boutique/EDGE.md`. Envois à la main, à chaque version (décision, SPEC 7.34).

### Créer la fiche sans la publier (une fois)

1. Partner Center, programme Microsoft Edge, « Create new extension ».
2. « Packages » : déposer l'archive d'Edge. Identifiant donné le 2026-12-31 (« CRX ID ») :
   `imjdijcnbofdjdglflbkcdpibchapipn`.
3. Remplir les autres pages avec `docs/boutique/EDGE.md`, enregistrer le brouillon.
   **Ne pas cliquer sur « Publish »** : l'application publiée n'admet pas encore cet
   identifiant, l'extension ne marcherait pas pendant l'examen.
4. Publier la version de l'application qui admet l'identifiant (0.6.0 ; relais et rubrique
   « Navigateurs » : fait, lot 4).
5. Remplacer l'archive par celle de cette version, puis « Publish ». L'examen peut prendre
   sept jours ouvrés.

### À chaque version

Après « Publish release » sur GitHub : déposer `AuroDownloader_<version>_edge.zip` dans
« Packages », puis « Publish ». Si les permissions ou les données lues ont changé : mettre
d'abord à jour la fiche et la page de confidentialité.

## 10. Paquet `winget` et page GitHub

Décisions et choix : SPEC 7.36. Rien ne part sans vous : le workflow fabrique et essaie les
fichiers, vous les proposez à Microsoft.

### À chaque version

1. Le workflow « winget » part à la publication. Pour une version plus ancienne que lui :
   « Actions », « winget », « Run workflow », branche `main`, étiquette (`v0.5.0`).
2. Attendre qu'il soit vert, puis télécharger en bas de sa page l'artefact
   `winget-v<version>` et le décompresser : il contient un dossier `manifests`.
3. Ouvrir `https://github.com/microsoft/winget-pkgs/upload/master` ; la première fois, GitHub
   propose de copier (« Fork ») le dépôt dans votre compte : accepter. Y glisser le dossier
   `manifests` entier, pour garder ses sous-dossiers : quatre fichiers sous
   `manifests/a/Auriciel/AuroDownloader/<version>/`, rien d'autre.
4. Titre : `New package: Auriciel.AuroDownloader version <version>` la première fois, puis
   `Update: Auriciel.AuroDownloader to <version>`. « Propose changes », puis « Create pull
   request ».
5. Dans le modèle, cocher ce qui est vrai : pas d'autre demande ouverte pour ce paquet, un seul
   paquet modifié, `winget validate` et `winget install --manifest` (faits par le workflow).
6. La première fois, un robot demande d'accepter le contrat de contribution de Microsoft (CLA) :
   le lire et y répondre soi-même.
7. Les analyses de Microsoft puis un modérateur suivent, en quelques jours. En cas de refus (antivirus,
   programme non signé), rapporter le message avant toute autre tentative.

Une fois le premier paquet accepté : ajouter la commande `winget install
Auriciel.AuroDownloader` aux README et au guide (01).

### Page du dépôt (une fois)

Page du dépôt, roue dentée à côté de « About » :

- Description : `Free, open source download manager for Windows, Linux and Android: segmented downloads, safe resume, BitTorrent, video, browser extension.`
- Website : `https://github.com/auriciel21/AuroDownloader/releases/latest`
- Topics : `download-manager`, `downloader`, `bittorrent`, `metalink`, `rust`, `tauri`, `android`,
  `windows`, `linux`, `browser-extension`, `self-hosted`, `open-source`
