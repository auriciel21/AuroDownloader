# Audit du « Grabber » avant la version 0.1.0 (2026-12-01)

Audit demandé par l'utilisateur le 2026-12-01, avant l'étiquette `v0.1.0` : le code ajouté
depuis le dernier correctif de l'audit précédent (`docs/AUDIT.md`, commit 6e98a81) jusqu'au
commit bc0226d, soit 41 commits et environ 16 000 lignes : exploration d'un site (F-42,
SPEC 7.18 bis), copie pour la navigation hors ligne (F-43, 7.18 ter), projets enregistrés et
programmés (F-44, 7.18 quater). Même méthode et mêmes gravités que `docs/AUDIT.md` : rapport
d'abord, correctifs choisis ensuite.

## Méthode

- Relecture complète du code du moteur : `site/layout.rs`, `site/html.rs`, `site/css.rs`,
  `site/run.rs`, `store/site.rs`, `store/projects.rs`, `scheduler/projects.rs`,
  `linkscan/crawl.rs`, `linkscan/robots.rs`, les changements de `net.rs`, `scheduler.rs`,
  `store.rs` (migration 18), `rpc` (méthodes, portées, session), `claims.rs`, `io.rs`,
  `store/sources.rs`, `store/headers.rs`. Bureau : `files.rs` et `main.rs`. Page : injections
  HTML et ouverture d'une copie. CLI : survolée (paniques, journaux).
- Chaque constat majeur a été **vérifié dans le code** ; aucun n'est encore reproduit par un
  test : le test proposé de chaque correctif le fera d'abord échouer.
- État de départ : CI verte sur bc0226d ; campagne de reprise de 1 000 cycles sur 1 Gio
  refaite le 2026-12-01 sous Windows et Linux (SPEC 9.1).

## Synthèse

| Gravité | Nombre |
| --- | --- |
| Critique | 0 |
| Majeure (sécurité) | 2 |
| Mineure | 7 (dont G13 et G14, trouvées au lot G-a) |
| Performance (à mesurer avant tout changement) | 2 |
| Tests qui manquent | 2 |
| Nettoyage | 1 |

## Points vérifiés, sans défaut

- **Chemins sur le disque** (`site/layout.rs`) : chaque partie décodée puis nettoyée par
  `sanitize` (jamais `..`, ni séparateur, ni point en tête), propriété vérifiée par proptest ;
  noms réservés par `claims` (règle 7), doublons sans casse réglés ; dossier de la copie
  réservé à part (`exemple.org (1)`). Un hôte ne peut pas tomber dans `.auro-pages` ni
  `.auro-maj` (le point de tête est retiré).
- **Réécriture** (`site/html.rs`, `site/css.rs`) : valeurs réécrites échappées (`&`, `"`,
  `<`, `>`, et `'` entre apostrophes), `<meta charset>` filtré, adresses en ligne sérialisées
  par `Url` (sans `<` ni `>`) : rien ne sort d'un attribut ni d'un bloc `<style>`.
- **Connexion à jeton** : la copie et ses fichiers cochés passent par le client restreint
  (`scheduler.rs`, `reaching(task.public_only)`), les tâches internes héritent de
  `public_only`, le dossier reste sous celui des téléchargements (`resolve_sub_dir`,
  `destination`). Portées : exploration en `add`, `project.set` et `project.delete` en
  `admin`, `project.run` en `control` (le projet garde son propre `public_only`).
  `linkscan.crawl` refusé par `POST /rpc`.
- **Ouvrir une copie** (`apps/desktop/src/files.rs`, `site_page`) : page HTML existante,
  chemin canonique sous le dossier de la copie ; testé contre `..`, `\`, chemin absolu,
  exécutable.
- **Page** : aucune donnée du moteur injectée en HTML (seul le guide, fichier de
  l'application, passe par `innerHTML`).
- **Fiabilité** : octets vidés avant l'enregistrement de l'élément (règle 1) ; réécriture
  depuis le brut, par un fichier voisin vidé puis renommé ; transactions immédiates là où une
  lecture précède une écriture (`site.rs`, `sources.rs`, `headers.rs`) ; migration 18 dans
  une transaction, clés étrangères vérifiées avant la validation, copie `.bak-v17`.
- **Journaux** : identifiants, hôte (`host`) et nombres seulement.

## 1. Majeures (sécurité)

| Id | Lieu | Défaut et scénario | Correctif proposé | Test | Vérifié |
| --- | --- | --- | --- | --- | --- |
| **G1** | `site/run.rs:1147` (`found`), `1206` | Les ressources d'affichage et les styles d'une copie se lisent « d'où qu'ils viennent » (SPEC 7.18 ter), réseau privé compris pour une copie du canal local. Une page publique qui cite `<img src="http://192.168.1.1/…">` ou `url(http://127.0.0.1:…)` fait envoyer au moteur des `GET` vers la box, l'imprimante ou un service local de l'utilisateur. Rien ne ressort vers le site (le corps reste sur le disque), mais un appareil qui agit sur un simple `GET` le subit. Les navigateurs récents bloquent ce cas (Private Network Access). | **Décision demandée (D1)**. Proposé : quand la page de départ est sur le réseau public, les ressources, styles et fichiers d'un autre hôte passent par le client restreint (réseau public seulement, redirections comprises) ; refusés, ils restent en ligne (`failed`, `ADDRESS_FORBIDDEN`). Une copie d'un site du réseau local garde l'accès au réseau local. | Faux site public (`FileSite`) dont la page cite une ressource en `127.0.0.1` : aucune requête reçue, élément en échec, lien en ligne ; même page servie en local : copiée. `crash_site`. | oui |
| **G2** | `site/run.rs:643` (`login`) | La copie n'utilise les identifiants des sites que si `tasks.public_only` est faux. Avec le réglage `remote.allowPrivate`, une connexion à jeton ajoute des tâches `public_only = false` : sa copie lit alors les pages protégées avec les identifiants enregistrés, et `task.get` (`include: ["items"]`) rend à l'appareil la liste de leurs liens. C'est exactement ce que la SPEC 7.18 bis et 7.18 ter refusent (« identifiants des sites sur le canal local seulement »). L'exploration (`crawl_login`) le fait bien, par `Engine::remote`. | Marquer la copie à l'ajout : migration 21, `site_jobs.logins` (1 par défaut, 0 pour une copie ajoutée par une connexion à jeton) ; `Explorer::login` le lit au lieu de `public_only`. | Poignée `restricted(true)`, copie d'un faux site qui répond `401` sans identifiants et `200` avec : aucune page protégée lue. Migration sur une base remplie. `crash_site`, `crash_resume`. | oui |

## 2. Mineures

| Id | Lieu | Défaut | Correctif proposé |
| --- | --- | --- | --- |
| G3 | `site/html.rs:536` et `512` | Un attribut `style` réécrit, et un `srcset` dont un candidat reste en ligne, sont refaits depuis leur texte lu en UTF-8 avec remplacement : sur une page en encodage ancien (windows-1252…), leurs octets hors ASCII deviennent `U+FFFD` en UTF-8. Contraire à « le reste de la page gardé octet pour octet » (SPEC 7.18 ter). | Ne remplacer que la plage de chaque adresse dans les octets d'origine (comme pour les blocs `<style>`), pas l'attribut entier. |
| G4 | `linkscan/robots.rs:194` (`matches`), `crawl.rs:683` | Un robots.txt hostile (10 000 règles, motifs de 2 048 octets pleins de `*`) coûte jusqu'à des milliards de comparaisons par lien jugé ; l'exploration juge les liens en tenant le verrou de ses résultats (`Shared::update`). Le site doit être choisi par l'utilisateur. | Borner le total des motifs (par exemple 64 Kio) et le nombre de `*` par motif ; juger hors du verrou. |
| G5 | `site/run.rs:1534` (`put_in_place`) | Mise à jour d'une copie : un fichier ouvert ailleurs (Windows refuse de le remplacer) fait échouer toute la copie en `DISK_IO`, au lieu du seul élément. | Élément en échec (`DISK_IO`), nouvelle version laissée dans `.auro-maj`, copie qui continue. |
| G6 | `site/run.rs:1494` (`done_file`) | `strip_prefix(...).unwrap_or_default()` peut enregistrer un chemin vide ; « Retirer et effacer » tenterait alors d'effacer le dossier de la copie comme un fichier, et s'arrêterait. Théorique (le dossier est toujours sous la copie). | Refuser le chemin vide (élément en échec). |
| G13 | `site/run.rs:1341` (`file`) | La taille d'un fichier (filtres de taille d'un projet, mise à jour) se lisait sans les identifiants du site : un fichier protégé finissait en échec. | `probe_as` avec les identifiants permis à la copie. Test : `a_size_filter_reads_a_protected_file_with_the_site_login`. |
| G14 | `site/run.rs:643` (`login`) | Les identifiants lus étaient gardés par hôte : la page de départ, sans identifiants, faisait retenir « aucun » pour tout le site ; des identifiants enregistrés pour un chemin (`/prive/`) n'étaient jamais donnés. Trouvée par le test de G2. | Cherchés pour chaque adresse, gardés par identifiant, comme l'exploration. |
| G7 | `scheduler/projects.rs:47` (`next_run_of`) | Un projet enregistré pendant l'heure répétée du passage à l'heure d'hiver peut recevoir une date déjà passée : un lancement de plus, aussitôt. Théorique. | Prendre la date suivante si la conversion tombe avant maintenant. |

## 3. Performance (à mesurer avant tout changement)

| Id | Lieu | Constat |
| --- | --- | --- |
| G8 | `site/run.rs:766` (`next_ready`), `796` (`next_wake`), `728` (`check_limits`), `1245` (`written`) | À chaque tour, l'exploration relit l'hôte de chaque élément en attente (`Url::parse` sur toute la file) et la parcourt pour les limites ; la phase des fichiers relit tous les éléments à chaque fichier. Quadratique : une copie de 20 000 éléments fait des centaines de millions d'analyses d'adresses. Mesurer d'abord : copie de 20 000 éléments servis en local. |
| G9 | `site/run.rs:428` (`fetch`) | Écritures synchrones dans une tâche `tokio` (4 au plus, 50 Mio au plus chacune) : à mesurer avec le reste. |

## 4. Tests qui manquent

| Id | Constat |
| --- | --- |
| G10 | `crash_site` ne couvre que le mode « copie » : ni « fichiers seuls » (`.auro-pages`, pages lues puis effacées), ni les filtres d'un projet. |
| G11 | La migration 18 refait `tasks` d'après son texte et exige la contrainte `CHECK (kind IN ('http','ftp','torrent','media'))` telle quelle ; sinon elle refuse (moteur arrêté, base intacte, copie `.bak-v17`). Les tests la passent sur une base faite par nos migrations, mais elle n'a jamais tourné sur la base réelle d'une installation. La mise à jour vers 0.1.0 la fera tourner sur celle de l'utilisateur. Proposé : la passer sur une **copie** de cette base (décision D3). |

## 5. Nettoyage

| Id | Constat |
| --- | --- |
| G12 | `Engine::update_site` (public) n'a aucun appelant hors des tests ; les projets passent par `Scheduler::update_site`. |

## 6. Décisions demandées à l'utilisateur

- **D1 (G1)** : ressources d'un autre hôte limitées au réseau public quand la page de départ
  est publique (proposé) ; ou toujours limitées au réseau public ; ou garder la règle
  actuelle, notée comme risque résiduel dans `docs/SECURITE.md`.
- **D2** : quels lots avant l'étiquette `v0.1.0`.
- **D3 (G11)** : passer la migration sur une copie de la base réelle (copie dans le
  bloc-notes de Claude, jamais la base elle-même ; copie effacée après).

Réponses de l'utilisateur (2026-12-01) : D1, ressources d'un autre hôte limitées au réseau
public quand la page de départ est publique ; D2, lots G-a et G-b avant `v0.1.0`, G8 à G10
après ; D3, oui, sur une copie.

## 7. Plan de correction proposé

1. **Lot G-a, sécurité** : G2 (migration 21), G1 selon D1, puis `docs/SECURITE.md` (section
   du Grabber : modèle de menace, points vérifiés, constats corrigés, risques résiduels).
   Bancs : `crash_site`, `crash_resume` (migration), `crash_daemon`.
2. **Lot G-b, mineures** : G3, G4, G5, G6, G7, G12. Bancs : `crash_site`.
3. **G11** : essai de la migration sur une copie de la base réelle (D3).
4. **Plus tard** (après 0.1.0, ou avant si l'utilisateur le veut) : G8 et G9 mesurés puis
   corrigés ; G10.

## 8. Suivi des correctifs

- **G11, fait le 2026-12-01** : copie cohérente de la base réelle prise par l'API de
  sauvegarde de SQLite (connexion en lecture seule, moteur de l'utilisateur en marche), puis
  `auro db migrate` sur la copie : version 7 (application installée le 2026-11-10) vers 20,
  migration 18 comprise. Les 35 tâches identiques colonne par colonne, sources, en-têtes,
  files et historique au même nombre ; `integrity_check` bon, `foreign_key_check` vide,
  contrainte `site` posée. Copie effacée ensuite ; base réelle intacte (date inchangée).
  Aucun moteur n'a été démarré sur la copie : elle partage l'espace de noms du coffre de la
  base réelle, et le ramassage des secrets du démarrage pourrait effacer les vrais.
- **Lot G-a, fait le 2026-12-01** : G1 (garde du réseau local, `LocalGuard`, réglage d'essai
  `transfer::Options::site_start_public`), G2 (migration 21, `site_jobs.logins`,
  `store::site::logins_allowed` lu aussi par `transfer` pour les fichiers cochés), G13
  (`probe_as`), G14 (identifiants gardés par identifiant). Tests nouveaux :
  `a_public_page_never_makes_the_engine_read_the_local_network`,
  `a_copy_added_with_a_token_never_uses_the_site_logins`,
  `a_size_filter_reads_a_protected_file_with_the_site_login`. SPEC 5 et 7.18 ter,
  `docs/SECURITE.md`. Vérifié sous Windows et Linux : fmt, clippy, tous les tests (709 et
  706 du moteur), `crash_resume` 300 cycles, `crash_daemon` et `crash_site` 150 cycles.
- **Lot G-b, fait le 2026-12-01** : G3 (`style` sans entité et `srcset` entre guillemets
  réécrits dans leurs octets d'origine, `css::rewrite_tokens`, test
  `rewritten_style_and_srcset_keep_their_other_bytes`), G4 (comparaison gloutonne et
  linéaire des règles de robots.txt, tests `the_linear_filter_agrees_with_the_backtracking_one`
  et `a_hostile_robots_file_is_judged_quickly` ; le jugement sous le verrou de l'exploration
  n'a plus de coût notable et reste tel quel), G5 (ce fichier seul en échec `DISK_IO`), G6
  (chemin vide refusé), G7 (prochain lancement toujours à venir), G12 (`Engine::update_site`
  réservé aux tests). G5, G6 et G7 sans test dédié : un fichier verrouillé au bon instant, un
  chemin hors de la copie et un changement d'heure ne se provoquent pas dans les tests (le
  fuseau des tests est fixe).
- **G8, G9 et G10, faits le 2026-12-02** (après la version 0.1.0, décision D2). Mesure par le
  test ignoré `measure_a_copy_of_twenty_thousand_items` (`--release`, 190 pages de 100
  images servies en local, sans pause entre deux lectures ; `AURO_SITE_PAGES`,
  `AURO_SITE_IMAGES`). Avant : 13,6 ms par élément pour 1 921 éléments, 35,7 ms pour
  19 191 (685 s) sous Windows : quadratique, confirmé. G8 : l'attente garde l'hôte de chaque
  élément, le nombre de ses pages et de chaque hôte (`Waiting`) ; `next_ready` et
  `next_wake` s'arrêtent quand tous les hôtes en attente sont vus ; les octets écrits sont
  une somme en base (`store::site::written_bytes`). Après : 262 s, 13,7 ms par élément pour
  19 191, linéaire. G9 : une ressource est vidée, renommée et son dossier vidé dans sa
  tâche de lecture, plus dans la boucle de l'exploration : 209 s sous Windows (−20 %) ;
  sous Linux (WSL), 489 s puis 476 s, dans le bruit : le reste est le prix des deux
  vidages par ressource (règle 1), à deux lectures par hôte, masqué en pratique par la
  pause de 250 ms entre deux lectures d'un hôte. G10 : une copie sur deux du banc
  `crash_site` est en mode « fichiers seuls » avec les filtres d'un projet (extension,
  taille minimale), avec sa propre référence (le fichier seul, à plat).
