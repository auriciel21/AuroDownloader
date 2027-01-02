# Organisation

## Files d'attente

Chaque téléchargement est dans une file. La « File principale » existe d'office ; elle fait
3 téléchargements à la fois, les autres attendent (« En attente »). D'autres files se créent
par la ligne de commande, avec leur nombre de téléchargements simultanés et leur propre limite
de débit :

```
auro queue create Nuit --max-active 2 --limit 2M
auro add <adresse> --queue Nuit
```

Les files apparaissent sous « Files d'attente », dans les catégories.

## Limites de débit

- **Globale** : en bas de la fenêtre, « Limite de débit globale », ou Options, Connexion.
- **D'un téléchargement** : menu « Limiter le débit… », ou ses Propriétés.
- **D'une file** : par la ligne de commande (`auro limit 1M --queue Nuit`).

Une limite changée vaut aussitôt, pour les téléchargements en cours aussi.

## Planification

« Planification » règle, pour la file choisie dans « File d'attente » :

- **Ne télécharger que pendant ces plages horaires** : des jours et des heures (« Ajouter une
  plage »), par exemple du lundi au vendredi de 23:00 à 07:00. Hors des plages, la file
  attend (« En pause (plage horaire) ») et repart seule à l'ouverture.
- **Quand la file n'a plus rien à télécharger** : Ne rien faire, Mettre l'ordinateur en veille
  ou Éteindre l'ordinateur. L'action est annoncée une minute avant, avec un bouton pour
  l'annuler.

« Enregistrer » applique la planification ; une plage ouverte démarre aussitôt les
téléchargements en attente de la file.

## Règles de rangement

Options, Règles. Une règle range les téléchargements ajoutés **sans dossier choisi** (par
l'extension, les liens copiés, l'interface distante) :

La boîte « Règle de rangement » a un **Nom** et une case **Activée**, puis :

- **Si** (tous les critères remplis ; vides : toute tâche) : **Types de fichier** (Archives,
  Documents, Images, Musique, Programmes, Vidéos…) **ou extensions** (`iso, pdf`, un type
  coché ou une extension listée suffit), **Domaines
  du site**, **Adresse (expression régulière)**, **Nom du fichier (expression
  régulière)**.
- **Alors** :
  - un **dossier** : chemin complet, ou relatif au dossier des téléchargements
    (`Vidéos/Conférences`), créé s'il manque ;
  - un **nom du fichier**, modèle avec `{nom}` (sans l'extension), `{ext}`, `{hôte}` et
    `{date}` (jour de l'ajout) : par exemple `{date} {nom}.{ext}` ;
  - **Archive téléchargée** : **Extraire l'archive**, et **puis la mettre à la corbeille**.
    Une archive (ZIP, 7z, TAR, fichier compressé seul) s'extrait dans un dossier neuf à côté
    d'elle, avant la commande, comme avec [Extraire une
    archive](03-telechargements.md#extraire-une-archive) ; l'archive est reconnue par son
    contenu, mais un document, une image, une musique, un programme ou une vidéo n'est jamais
    extrait, même au format ZIP (`.docx`, `.epub`, `.apk`). Une archive suspecte, protégée par
    mot de passe ou signalée comme bombe de décompression n'est pas extraite, et la commande
    ne se lance pas ; une archive abîmée met le téléchargement en échec. La corbeille ne prend
    l'archive qu'après la commande réussie (ou sans commande), jamais pour un torrent, ni si
    des entrées n'ont pas été extraites ou si l'archive a changé entre-temps ; le
    résultat se lit dans « Dernière extraction » des Propriétés et de la bibliothèque ;
  - une **Commande à la fin du téléchargement** : « Programme (chemin complet) »,
    « Arguments, un par ligne », et « Délai (secondes) ». Variables : `{chemin}` (le fichier), `{dossier}`,
    `{nom}`, `{taille}`, `{sha256}`, `{id}`, et `{extrait}` pour ce que la règle a extrait
    (aussi dans la variable d'environnement `AURO_EXTRACTED`). Par exemple, un antivirus avec `{chemin}`. La
    commande ne passe jamais par un shell ; le téléchargement reste en « Finition » tant
    qu'elle tourne, puis échoue si elle échoue ou dépasse son délai (« Reprendre » la
    refait) ;
  - **Plus tard** : **Ranger le fichier selon son âge**, voir ci-dessous.

La première règle activée qui correspond s'applique ; « Monter » et « Descendre » changent
l'ordre. Un torrent ne prend que le dossier. Les règles ne se modifient que dans l'application
de l'ordinateur (pas par l'interface distante).

### Ranger selon l'âge

Une règle peut aussi s'occuper d'un fichier longtemps après sa fin. Dans « Règle de
rangement », cochez **Ranger le fichier selon son âge**, puis choisissez :

- **Après combien de jours (1 à 3650)**, comptés depuis la fin du téléchargement ;
- **Que faire du fichier** : **Le déplacer vers un dossier** (« Dossier où le déplacer »), ou
  **Le mettre à la corbeille**. Rien n'est jamais effacé pour de bon.

Le rangement se fait seul, au plus une fois par jour, quand le moteur tourne. Il ne touche
qu'aux fichiers téléchargés **après** ce réglage, sans dossier choisi, et restés tels quels :

- un fichier modifié, déplacé, renommé ou jugé suspect par l'antivirus reste où il est ;
- un fichier encore utilisé, ou sur un disque absent, attend le passage suivant ;
- ni les torrents à plusieurs fichiers, ni les copies de sites ne sont rangés ; les
  sous-titres suivent leur vidéo.

Changer le nombre de jours ou le dossier vaut aussi pour les fichiers déjà suivis ; changer
d'action, décocher la case, désactiver ou supprimer la règle arrête leur suivi.

- Les **Propriétés** d'un téléchargement terminé disent le jour prévu ; **Garder ce fichier**
  l'écarte du rangement.
- **Derniers rangements**, sous la liste des règles, montre les 30 derniers jours : ce qui a été
  déplacé, mis à la corbeille ou laissé en place, et pourquoi.
- Une notification du système résume chaque passage qui a rangé un fichier ; pour la recevoir
  ailleurs, cochez « Un rangement selon l'âge » d'une [destination](08-options.md#notifications).

## Rechercher dans la liste

Le champ « Rechercher (Ctrl+F) », à l'extrémité droite de la barre d'outils, filtre la liste
pendant la frappe : nom ou dossier, sans tenir compte des majuscules ni des accents, dans la
catégorie choisie. Plusieurs mots sont tous exigés, et des mots-clés affinent la recherche
(voir « Syntaxe de la recherche » ci-dessous ; le bouton « ? » à côté du champ y mène). Sous le
champ, le nombre de lignes trouvées et, s'il y en a, un lien « N résultats dans la
bibliothèque » qui l'ouvre sur la même recherche (téléchargements retirés de la liste compris).
Échap vide le champ ; Entrée ou la flèche bas va à la première ligne trouvée.

## Syntaxe de la recherche

La même syntaxe sert dans la liste, dans la bibliothèque et pour `auro history`. Les
majuscules et les accents ne comptent pas ; tous les termes sont exigés.

| Écrire | Trouve |
| --- | --- |
| `rapport annuel` | les deux mots, dans n'importe quel ordre |
| `"rapport annuel"` | la phrase exacte |
| `-brouillon` | sans ce mot (le signe moins exclut aussi un mot-clé : `-site:exemple.org`) |
| `site:debian.org` | ce site et ses sous-domaines |
| `tag:astronomie` | ce tag (bibliothèque seulement : les téléchargements de la liste n'en ont pas) |
| `type:vidéo` | ce type : vidéo, musique, document, archive, image, programme, autre |
| `ext:iso` | cette extension |
| `fichier:notice.pdf` | un torrent ou une copie de site qui contient ce fichier (ou un fichier de ce nom) |
| `>4G`, `<100M`, `>=1.5G` | une taille (K, M, G, T ; une taille inconnue ne correspond jamais) |
| `depuis:2026-03`, `avant:2026-06-01` | fini à partir de, ou avant, cette date (année, mois ou jour) |
| `depuis:30j` | ces 30 derniers jours (aussi `2s` semaines, `6m` mois, `1a` an) |
| `état:échec` | cet état : terminé, échec, annulé ; dans la liste aussi actif, pause, attente, partage |
| `doublon` | dans la bibliothèque, les fichiers de même empreinte téléchargés plusieurs fois ; dans la liste, ceux arrêtés « déjà dans la bibliothèque » |
| `analyse:suspect` | ce verdict de l'[antivirus](08-options.md#antivirus) : sain, suspect, erreur, aucune (jamais analysé) |

Un mot simple regarde aussi les **fichiers contenus** dans un torrent ou une copie de site : la
ligne trouvée l'indique, par exemple « Contient : notice.pdf et 3 autres ». `fichier:` ne regarde
que ces noms, et `fichier:.pdf` trouve tout ce qui contient un PDF. Un mot exclu (`-brouillon`) ne
regarde que le téléchargement lui-même ; `-fichier:brouillon` écarte d'après les fichiers
contenus. Ne sont pas cherchés : les fichiers d'un torrent que vous avez laissés de côté, ni les
images, styles et scripts d'une copie. Les noms restent dans la bibliothèque après le retrait de
la liste, sauf pour les torrents et les copies retirés avant la version 0.6.0.

Plusieurs valeurs d'un même mot-clé, séparées par des virgules, valent « l'une ou l'autre » :
`ext:iso,img`. Les mots-clés s'écrivent aussi sans accent ou en anglais (`etat:`, `state:`, `file:`,
`since:`, `before:`, `duplicate`, `scan:`). Un mot-clé inconnu ou mal écrit est cherché comme du texte.
Dans la liste, la date est celle de la fin d'un téléchargement fini, sinon celle de son ajout.
Exemple : `site:debian.org ext:iso >1G depuis:30j`.

## Bibliothèque

« Bibliothèque » garde tous les téléchargements finis, même retirés de la liste, les plus
récents d'abord : Fini le, Nom, Taille, État (terminé, en échec, annulé), Site. Chacun y garde
son adresse d'origine, la page où le lien a été trouvé, son emplacement et son empreinte
SHA-256.

- **Rechercher (nom, dossier, site, adresse, tags, note ou fichiers contenus)** : la liste se
  filtre pendant la frappe, avec la syntaxe décrite plus haut (bouton « ? » à côté du champ).
- **Filtres** : Type (Documents, Vidéos, Archives…), Site (et ses sous-domaines), Taille,
  Fini (Aujourd'hui, Ces 7 derniers jours…), État, **Doublons seulement** (fichiers de même
  empreinte téléchargés plusieurs fois) ; ils se combinent avec la recherche.
- Un fichier déplacé ou effacé hors d'AuroDownloader est marqué « (introuvable) ».
- **Afficher plus** : les entrées suivantes, par pages.
- Cliquer sur un nom (ou Entrée) montre ses **Détails** : Adresse, Page source, Emplacement,
  SHA-256, Analyse antivirus, la **Dernière extraction** de l'archive (à la demande ou par une
  règle : sa date, le chemin, les nombres, la corbeille, ou la raison d'un échec ou d'un refus,
  avec « Afficher le résultat dans le dossier »), et les boutons :
  - **Ouvrir** (jamais un fichier suspect), **Afficher dans le dossier** ;
  - **Analyser**, **Chercher sur VirusTotal** (voir [Antivirus](08-options.md#antivirus)) ;
  - **Voir le contenu** (archive) : la liste de ses fichiers, avec ses alertes (voir [Contenu
    d'une archive](03-telechargements.md#contenu-dune-archive)) ;
  - **Extraire…** (archive présente, pas un RAR) : voir [Extraire une
    archive](03-telechargements.md#extraire-une-archive) ;
  - **Ouvrir la page source** dans le navigateur ;
  - **Copier l'adresse** ;
  - **Retélécharger** : l'ajoute de nouveau à la liste, dans son dossier (une vidéo, par sa
    page) ;
  - **Le retrouver…** (fichier introuvable) : choisissez-le à son nouvel emplacement ;
    AuroDownloader ne le retient que si c'est bien le même fichier (même empreinte ; pour un
    téléchargement d'avant la version 0.2.0, même taille, et son empreinte est alors notée) ;
  - **Mettre à la corbeille…** (application de bureau) : après confirmation, le fichier va
    dans la corbeille du système, d'où il peut ressortir ; l'entrée reste, « (introuvable) » ;
  - **Retirer de la bibliothèque…** : après confirmation (« Retirer »), l'entrée disparaît de
    la bibliothèque ; le fichier reste sur le disque.
- **Autres copies (même empreinte)** : les autres emplacements du même fichier, sous les
  détails. Rien n'est jamais effacé ni fusionné sans vous.
- **Tags, séparés par des virgules** et **Note**, puis « Enregistrer les tags et la note » :
  la recherche les trouve.
- **Statistiques…** : par-dessus la bibliothèque, les fichiers terminés que gardent sa
  recherche et ses filtres (toute la bibliothèque sans recherche) : le total, puis trois
  tableaux, **Par mois** (les 12 derniers mois qui en ont, puis « Avant »), **Par type** et
  **Par site** (les 10 plus gros, puis « Autres sites » et « Sans site », pour les torrents),
  avec le nombre de fichiers, le volume et la **Vitesse moyenne** : le volume divisé par le
  temps passé à télécharger vraiment (ni l'attente dans la file, ni les pauses, ni la
  vérification). Cette vitesse n'est connue que pour les fichiers terminés depuis l'arrivée
  des statistiques, sans arrêt brutal de l'ordinateur pendant le téléchargement, et jamais
  pour une copie de site ; sinon « — ».
- **Exporter en CSV…** : la liste filtrée, à ouvrir dans un tableur.
- **Effacer l'historique…** : après confirmation (« Effacer »), la bibliothèque est vidée ;
  les fichiers restent sur le disque.

Pour ne rien garder, ou effacer les entrées au bout d'un certain temps : `auro config
history.enabled false` et `auro config history.keepDays 365` ([ligne de
commande](12-ligne-de-commande.md)).
