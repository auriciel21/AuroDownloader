# Mesures de performance

Relevés du banc de performance face à aria2 (SPEC 9.1, porte de la phase 1 ; N-01).
Le banc est `crates/cli/tests/perf_vs_aria2.rs` :

```
AURO_ARIA2=chemin/vers/aria2c cargo test --release -p auro-cli --test perf_vs_aria2 -- --ignored --nocapture
```

Chaque mesure lance un processus neuf dans un dossier vide, à nombre de connexions égal
(`auro -c N` face à `aria2c -x N -s N -k 1M --file-allocation=none`). Le temps processeur
est celui du processus, en mode utilisateur et système. « Cœur à 1 Gbit/s » est la part
d'un cœur que coûterait 1 Gbit/s au même coût par octet. Depuis le troisième relevé, la
porte de N-01 est le rapport des coûts par octet auro / aria2. Les 15 % d'un cœur sont un
objectif indicatif, qui n'a de sens que sur la machine de référence (SPEC §3).

## 2026-10-15 : Windows 11, Intel Core i7-3930K, aria2 1.37.0, auro 0.1.0 (d7176a9 + banc)

> **Correction :** les colonnes « Cœur à 1 Gbit/s » de cette section sont fausses. Elles
> venaient de `GetProcessTimes`, qui échantillonne le temps à chaque tic d'horloge et compte
> très mal un processus qui s'endort sans cesse pour ses entrées-sorties. Voir la section
> suivante, mesurée en cycles. Les débits restent valables.

**Serveur local, fichier de 512 Mio, médiane de 5 mesures :**

| Scénario | Outil | Débit (Mio/s) | auro / aria2 | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 111,3 | 1,60 | 3,3 % |
| local, sans bridage | aria2c -x 4 | 69,5 | | 26,2 % |
| local, 8 Mio/s par connexion | auro -c 16 | 84,5 | 1,28 | 10,2 % |
| local, 8 Mio/s par connexion | auro (automatique) | 41,1 | 0,62 | 2,2 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 66,2 | | 14,9 % |

**Serveur réel : ISO Debian 13.7 de 756 Mio, `cdimage.debian.org` et ses miroirs,
médiane de 2 mesures :**

| Scénario | Outil | Débit (Mio/s) | auro / aria2 | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- |
| serveur réel | auro -c 16 | 31,8 | 1,12 | 8,9 % |
| serveur réel | auro (automatique) | 42,3 | 1,49 | 11,3 % |
| serveur réel | aria2c -x 16 | 28,5 | | 12,1 % |

**Lecture :**

- À nombre de connexions égal, auro va aussi vite qu'aria2 ou plus vite, et coûte
  nettement moins de processeur. Le critère de débit de la porte (écart sous 5 %) est
  tenu dans ces scénarios, et N-01 aussi : moins de 15 % d'un cœur partout.
- Le mode automatique perd face à aria2 réglé sur 16 connexions quand le serveur bride
  chaque connexion et que le téléchargement est court : la règle de la SPEC 7.3 (une
  connexion de plus toutes les 2 s) n'a pas le temps de monter. Face à la configuration
  par défaut d'aria2 (une seule connexion par serveur), il reste devant.
- Sur des mesures de 3 à 4 s, le bruit atteint 10 % : un premier relevé à 256 Mio donnait
  0,90 à 16 connexions, que les mesures plus longues n'ont pas confirmé. Retenir les
  mesures longues et répétées.
- Le débit sans bridage n'atteint pas 1 Gbit/s sur cette machine. La limite est commune
  aux deux outils et vient sans doute du disque ou de l'antivirus, pas des outils. Le
  critère « saturer 1 Gbit/s » reste à vérifier sur une machine plus rapide.
- Le serveur réel répond par des miroirs différents d'une mesure à l'autre : ce sont les
  chiffres les plus bruités.

## 2026-10-15, second relevé : même machine, montée automatique par doublement, temps processeur en cycles

Changements depuis le relevé précédent :
- le mode automatique double ses connexions à chaque fenêtre (SPEC 7.3) ;
- le temps processeur vient de `QueryProcessCycleTime` (cycles exacts, convertis avec la
  fréquence du compteur, étalonnée) ;
- curl (livré avec Windows, une seule connexion) sert de référence : vers le disque, et
  sans rien écrire.

**Serveur local, fichier de 512 Mio, médiane de 5 mesures :**

| Scénario | Outil | Débit (Mio/s) | auro / aria2 | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 136,5 | 1,76 | 28,3 % |
| local, sans bridage | aria2c -x 4 | 77,4 | | 62,5 % |
| local, sans bridage | curl (disque) | 320,7 | | 36,0 % |
| local, sans bridage | curl (sans disque) | 791,9 | | 10,1 % |
| local, 8 Mio/s par connexion | auro -c 16 | 77,2 | 1,07 | 23,7 % |
| local, 8 Mio/s par connexion | auro (automatique) | 61,1 | 0,85 | 25,3 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 72,3 | | 55,5 % |

Trois autres campagnes identiques, mesurées avant le passage aux cycles, donnent les mêmes
rapports de débit : mode automatique entre 0,85 et 0,91, auro -c 16 entre 1,03 et 1,27.

**Lecture :**

- **Mode automatique :** il passe de 0,62 à environ 0,87 face à aria2 réglé sur 16
  connexions. Il reste derrière sur un téléchargement de 7 à 8 s, car il passe ses deux
  premières fenêtres de mesure à 4 puis 8 connexions.
- **Coût processeur :** auro coûte 2,2 à 2,4 fois moins qu'aria2. Mais il dépasse N-01
  (moins de 15 % d'un cœur à 1 Gbit/s) sur cette machine.
- **Ce dépassement vient du système, pas d'auro :**
  - recevoir seulement coûte 10 % (curl sans disque) ;
  - recevoir et écrire coûte 36 % (curl vers disque), soit environ 26 points pour le seul
    chemin d'écriture de Windows, antivirus compris ;
  - auro, à 28 %, coûte moins que curl vers disque.
  N-01 tel qu'écrit n'est pas atteignable ici, même par l'outil le plus simple. Il faut le
  redéfinir (par exemple par rapport à curl vers disque sur la même machine) ou le mesurer
  sur une machine de référence.
- **Débit sans bridage :** curl écrit à 321 Mio/s, auro à 136 Mio/s. Auro vide ses données
  sur disque (`fdatasync`) toutes les 2 s et à la fin de chaque segment (règle 1) : son
  débit est très probablement celui du disque (hypothèse, à confirmer en mesurant le disque
  seul). Curl laisse les données dans le cache du système, et le
  fichier n'est pas encore sur disque quand il rend la main. Le coût de la fiabilité est
  là, et il est voulu.

## 2026-10-15, troisième relevé : même machine, HTTP et HTTPS, coût processeur relatif

Changements depuis le relevé précédent :
- N-01 est redéfini (SPEC §3). Sa porte est le rapport des coûts processeur par octet
  auro / aria2, à nombre de connexions égal ; son seuil reste à fixer. Les 15 % d'un cœur
  deviennent un objectif indicatif, sur une machine de référence nommée ;
- nouvelle colonne « Processeur par octet auro / aria2 » ;
- scénarios HTTPS : le serveur de test présente un certificat signé par une autorité créée
  pour le banc. auro la reçoit par `--ca-cert`, curl par `--cacert --ssl-no-revoke`. aria2
  tourne avec `--check-certificate=false`, car sa version Windows ignore
  `--ca-certificate` (son journal : « TLS CA bundle files are not supported ») ;
- machine : celle des relevés précédents, avec l'antivirus actif sur le dossier
  temporaire. Ce n'est pas la machine de référence de N-01.

**Serveur local, fichier de 512 Mio, médiane de 5 mesures :**

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processeur par octet auro / aria2 | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 106,1 | 1,52 | 0,42 | 27,8 % |
| local, sans bridage | aria2c -x 4 | 69,9 | | | 65,8 % |
| local, sans bridage | curl (disque) | 319,6 | | | 36,6 % |
| local, sans bridage | curl (sans disque) | 803,7 | | | 9,9 % |
| local HTTPS, sans bridage | auro -c 4 | 105,3 | 1,56 | 0,63 | 50,9 % |
| local HTTPS, sans bridage | aria2c -x 4 | 67,4 | | | 81,0 % |
| local HTTPS, sans bridage | curl (disque) | 205,4 | | | 57,1 % |
| local HTTPS, sans bridage | curl (sans disque) | 336,9 | | | 32,5 % |
| local, 8 Mio/s par connexion | auro -c 16 | 89,0 | 1,22 | 0,42 | 24,8 % |
| local, 8 Mio/s par connexion | auro (automatique) | 62,8 | 0,86 | 0,41 | 24,4 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 72,9 | | | 59,5 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 74,7 | 1,06 | 0,87 | 58,1 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 58,7 | 0,84 | 0,81 | 54,4 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 70,2 | | | 66,7 % |

**Lecture :**

- **Coût processeur relatif :** auro coûte par octet 0,41 à 0,42 fois aria2 en HTTP, et
  0,63 à 0,87 fois en HTTPS. Il reste moins coûteux qu'aria2 dans tous les scénarios,
  alors qu'aria2 ne vérifie pas le certificat ici.
- **Surcoût de HTTPS :**
  - auro : de 23 à 33 points d'un cœur ;
  - curl : 23 points, avec la pile TLS de Windows (Schannel) ;
  - aria2 : 7 à 15 points, alors que sa version Windows passe aussi par Schannel.
  Le chiffrement d'auro (rustls) coûte donc plus que celui d'aria2. La marge la plus
  faible est en HTTPS bridé à 16 connexions (0,87).
- **Coût fixe par processus (hypothèse, à confirmer) :** sur un essai de 32 Mio, auro
  coûtait en HTTPS deux fois aria2 par octet. Sur 512 Mio, ce n'est plus que 0,63 : une
  grande part du surcoût est fixe. Une mesure isolée donne environ 2,4 ms par poignée de
  main TLS une fois le client chaud, et 13 ms en moyenne sur les vingt premières. Le coût
  fixe viendrait donc surtout du démarrage, par exemple du chargement des racines du
  système, plutôt que de chaque connexion.
- **Proposition de seuil pour N-01 :** 1,0, soit jamais plus coûteux qu'aria2 par octet.
  Le pire cas mesuré (0,87) le tient avec une marge de 13 %, qui reste à confirmer sous
  Linux, où aria2 vérifie le certificat.
- **Débit :** à nombre de connexions égal, auro va aussi vite qu'aria2 ou plus vite en
  HTTPS comme en HTTP. Le mode automatique reste à 0,84–0,86 sur les téléchargements de
  7 à 9 s, comme au relevé précédent.

## 2026-10-16 : Linux (WSL 2), banc équitable, vidages groupés

Machine : la même (Intel Core i7-3930K, 12 processeurs logiques), Ubuntu 20.04.6 sous
WSL 2, système de fichiers ext4 du disque virtuel, sans antivirus. aria2 1.35.0 (celui de
la distribution), curl 7.68.0. C'est une approximation de Linux : le disque virtuel de
WSL rend chaque vidage plus coûteux qu'un disque natif.

Changements de méthode (SPEC §9.1) :
- chaque mesure va jusqu'au fichier sur disque : le banc vide lui-même le fichier après
  chaque outil, car aria2 et curl ne le font pas, alors qu'auro le fait (règle 1) ;
- le temps processeur est celui de toute la machine pendant la mesure, moins celui du
  banc et de son serveur : il compte l'écriture différée par le système ;
- aria2 vérifie ici le certificat HTTPS (`--ca-certificate`), contrairement à Windows.

**Avant correction (f845435), 512 Mio, médiane de 5 :**

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processeur par octet auro / aria2 | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 66,2 | 0,40 | 9,90 | 208,5 % |
| local, sans bridage | aria2c -x 4 | 166,3 | | | 21,1 % |
| local HTTPS, sans bridage | auro -c 4 | 92,9 | 0,63 | 3,43 | 137,1 % |
| local HTTPS, sans bridage | aria2c -x 4 | 146,7 | | | 39,9 % |
| local, 8 Mio/s par connexion | auro -c 16 | 99,1 | 1,21 | 1,37 | 33,4 % |
| local, 8 Mio/s par connexion | auro (automatique) | 32,8 | 0,40 | 10,48 | 256,5 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 82,0 | | | 24,5 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 94,9 | 1,16 | 0,82 | 25,8 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 31,9 | 0,39 | 9,18 | 290,1 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 82,1 | | | 31,6 % |

**Diagnostic :**
- **Où part le coût :** pendant un lancement d'auro sans bridage, `/proc/stat` relève
  6,9 s de temps système et 22,7 s d'attente disque (tous cœurs), contre 0,66 s et
  0,09 s pour aria2. Le relevé `strace` montre 7 `fdatasync` de 1,7 s en moyenne.
- **Ce qui n'est pas en cause :** un script Python qui reproduit le motif d'écriture
  d'auro (4 flux positionnés), avec un vidage toutes les 2 s, va aussi vite que sans
  vidage (environ 200 Mio/s, 2 s de temps système).
- **La cause :** quand chaque flux vide aussi le fichier à sa fin, comme un segment
  d'auro, les vidages simultanés du même fichier font monter le temps système à 6–8 s et
  l'attente disque à 12–20 s.
- **La correction (`io::SyncGate`) :** un seul vidage à la fois par fichier ; les
  demandes faites pendant un vidage attendent le suivant, qui les couvre toutes.

**Après correction, 512 Mio, médiane de 5 :**

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processeur par octet auro / aria2 | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 197,0 | 1,03 | 0,68 | 15,9 % |
| local, sans bridage | aria2c -x 4 | 190,7 | | | 23,5 % |
| local, sans bridage | curl (disque) | 166,3 | | | 18,9 % |
| local, sans bridage | curl (sans disque) | 2619,9 | | | 4,8 % |
| local HTTPS, sans bridage | auro -c 4 | 154,3 | 1,06 | 0,83 | 33,8 % |
| local HTTPS, sans bridage | aria2c -x 4 | 145,2 | | | 40,7 % |
| local HTTPS, sans bridage | curl (disque) | 137,2 | | | 44,7 % |
| local HTTPS, sans bridage | curl (sans disque) | 512,7 | | | 24,4 % |
| local, 8 Mio/s par connexion | auro -c 16 | 98,6 | 1,20 | 0,80 | 18,1 % |
| local, 8 Mio/s par connexion | auro (automatique) | 67,0 | 0,82 | 1,23 | 27,9 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 81,8 | | | 22,7 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 92,4 | 1,23 | 0,62 | 35,9 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 64,5 | 0,86 | 0,80 | 46,7 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 75,4 | | | 58,1 % |

**Lecture :**
- **Portes de la phase 1, à nombre de connexions égal :** toutes tenues sous Linux.
  - Débit : 1,03 à 1,23 fois celui d'aria2 (porte : au moins 0,95).
  - Coût processeur par octet : 0,62 à 0,83 fois (N-01 : au plus 1,0).
- **Objectif indicatif de N-01 :** auro sans bridage coûterait 15,9 % d'un cœur à
  1 Gbit/s, contre 23,5 % pour aria2 et 18,9 % pour curl vers disque. Ce n'est pas la
  machine de référence.
- **Mode automatique :** il reste sous aria2 réglé sur 16 connexions (0,82 à 0,86) sur
  des téléchargements de 7 à 8 s, comme sous Windows. Il ne fait pas partie de la porte.
- **Avant correction :** l'écart venait des vidages simultanés, et non d'un défaut de
  la règle 1. Le même code vide maintenant autant, mais un seul vidage à la fois.

## 2026-10-16, second relevé : Windows 11, banc équitable, vidages groupés

Même machine et mêmes outils que le troisième relevé du 2026-10-15 (aria2 1.37.0 sans
vérification du certificat), commit 1937ef7, antivirus actif. 512 Mio, médiane de 5.

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processeur machine par octet auro / aria2 | Processeur du processus (s) |
| --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 109,2 | 1,53 | 0,58 | 1,31 |
| local, sans bridage | aria2c -x 4 | 71,6 | | | 2,85 |
| local, sans bridage | curl (disque) | 164,7 | | | 1,67 |
| local HTTPS, sans bridage | auro -c 4 | 97,2 | 1,30 | 0,61 | 2,24 |
| local HTTPS, sans bridage | aria2c -x 4 | 74,8 | | | 3,34 |
| local HTTPS, sans bridage | curl (disque) | 130,4 | | | 2,59 |
| local, 8 Mio/s par connexion | auro -c 16 | 87,2 | 1,22 | 1,38 | 1,01 |
| local, 8 Mio/s par connexion | auro (automatique) | 62,9 | 0,88 | 1,52 | 1,02 |
| local, 8 Mio/s par connexion | aria2c -x 16 | 71,3 | | | 1,68 |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 76,7 | 1,06 | 0,84 | 2,25 |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 56,8 | 0,78 | 0,74 | 2,29 |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 72,3 | | | 2,89 |

**Lecture :**
- **Débit :** auro dépasse aria2 à nombre de connexions égal, de 1,06 à 1,53.
- **Processeur de la machine : mesure trop bruitée sous Windows.** Au repos, la machine
  utilise déjà 2 à 8 % de ses 12 cœurs (applications de bureau ouvertes), soit 1,4 à
  5,8 s de processeur sur 6 s de mesure : autant que les outils eux-mêmes. Le seul
  rapport au-dessus de 1,0 (1,38, HTTP bridé à 16 connexions) en vient très
  probablement : dans ce scénario, le processus auro coûte 1,01 s contre 1,68 s pour
  aria2. Sous WSL, `/proc/stat` ne voit que la machine virtuelle, qui est au repos.
- **Processeur du processus seul :** auro coûte 0,46 à 0,78 fois aria2 dans tous les
  scénarios à nombre de connexions égal.
- **Méthode :** pour un relevé Windows avec le processeur de la machine, il faut une
  machine au repos (applications fermées), avec et sans exclusion de l'antivirus
  (SPEC §9.1). La porte reste mesurée sous Linux.

## 2026-11-06 : Linux (WSL 2), étape 4 de la phase 2 (limites de débit, espace disque)

Même machine et mêmes outils que le relevé Linux du 2026-10-16 (aria2 1.35.0, curl
7.68.0). 512 Mio, médiane de 5. Le code mesuré ajoute à chaque lecture réseau le
passage par les seaux de débit (vides dans le mode `direct` du banc). Il ajoute aussi
un contrôle de la place libre toutes les 2 s, et l'écriture d'un tampon gardé plus de
500 ms.

**Premier passage, porte vérifiée (`AURO_PERF_ENFORCE=1`) :** une porte manquée.
Dans « HTTPS, 8 Mio/s par connexion », à 16 connexions, le processeur coûte 1,08 fois
celui d'aria2 (porte : 1,0). Dans les autres scénarios à nombre de connexions égal, le
processeur coûte 0,57 à 0,97 fois celui d'aria2 et le débit vaut 0,96 à 1,28 fois le
sien.

**Comparaison A/B, pour savoir si l'étape 4 en est la cause :** trois passages à la
suite, dans les mêmes conditions :
- ec15393, le commit d'avant l'étape 4 ;
- puis le code de l'étape 4 ;
- puis ec15393 de nouveau.

Scénario « HTTPS, 8 Mio/s par connexion », 16 connexions :

| Passage | Code | Processeur machine par octet auro / aria2 | Processeur du processus auro (s) | Processeur du processus aria2 (s) |
| --- | --- | --- | --- | --- |
| porte vérifiée | étape 4 | 1,08 | 1,95 | 1,71 |
| A/B 1 | ec15393 | 0,83 | 1,94 | 1,86 |
| A/B 2 | étape 4 | 1,47 | 1,89 | 1,87 |
| A/B 3 | ec15393 | 1,32 | 1,94 | 1,75 |

**Lecture :**
- **Pas de coût mesurable de l'étape 4.** Le processeur du processus auro reste le même
  avec ou sans elle (1,89 à 1,95 s, contre 1,94 s). Dans les autres scénarios aussi,
  les écarts entre les deux versions restent dans ceux d'une version d'un passage à
  l'autre.
- **La porte N-01 n'est pas reproductible sur ce poste.** L'ancien code passe la porte
  au premier passage (0,83) et la manque au troisième (1,32). La mesure de la porte est
  le processeur de toute la machine virtuelle, qui varie de ±30 % d'un passage à
  l'autre. Celui d'aria2, par exemple, passe de 2,25 s à 1,60 s pour le même
  téléchargement. Le relevé du 2026-10-16 (0,62 dans ce scénario) était donc un passage
  favorable, non une marge acquise.
- **Débit :** en HTTPS sans bridage, auro descend une fois à 0,93 fois aria2 (porte
  0,95) avec le code de l'étape 4, contre 1,20 et 1,06 pour l'ancien code. Son temps
  processeur n'a pas changé (1,25 à 1,30 s, contre 1,31 et 1,32 s). L'ancien code
  varie lui-même de 146 à 119 Mio/s d'un passage à l'autre.
- **Décision (2026-11-06) :** le temps processeur de toute la machine n'est plus un
  critère bloquant. Il varie de ±30 % d'un passage à l'autre, même binaire compris.
  - La porte de N-01 porte désormais sur le temps processeur du processus : rapport par
    octet auro / aria2 au plus égal à 1,0, médiane de chaque grandeur.
  - Le temps de la machine reste relevé, à titre indicatif.
  - Une validation périodique sur une machine Linux native ou en intégration continue
    dédiée est prévue (SPEC §3 et §9.1).
  - Sur les quatre passages de ce relevé, le rapport des temps du processus vaut, à 16
    connexions en HTTPS bridé : 1,14 et 1,01 avec le code de l'étape 4 ; 1,04 et 1,11
    avec l'ancien code. La porte est à refaire avec le banc révisé (médiane de chaque
    grandeur).

**Banc révisé (porte sur le processus, médiane de chaque grandeur), code de l'étape 4,
porte vérifiée :**

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processeur du processus par octet auro / aria2 | Processeur machine par octet auro / aria2 (indicatif) | Cœur à 1 Gbit/s (processus) |
| --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 112,3 | 0,78 ⚠ | 0,87 | 0,70 | 15,1 % |
| local, sans bridage | aria2c -x 4 | 144,4 | | | | 17,3 % |
| local HTTPS, sans bridage | auro -c 4 | 140,8 | 1,20 | 0,91 | 0,90 | 30,8 % |
| local HTTPS, sans bridage | aria2c -x 4 | 117,4 | | | | 33,9 % |
| local, 8 Mio/s par connexion | auro -c 16 | 98,5 | 1,56 | 1,08 ⚠ | 0,98 | 21,7 % |
| local, 8 Mio/s par connexion | auro (automatique) | 63,1 | 1,00 | 1,14 | 1,03 | 22,9 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 63,3 | | | | 20,0 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 99,7 | 1,45 | 0,99 | 0,73 | 40,6 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 66,0 | 0,96 | 0,98 | 0,90 | 40,3 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 69,0 | | | | 41,0 % |

**Lecture :**
- **Deux portes manquées :**
  - débit en HTTP sans bridage (0,78) : auro y va de 112 à 146 Mio/s selon les passages
    du jour, aria2 de 121 à 144 ;
  - processeur du processus en HTTP bridé à 16 connexions (1,08).
- **Sur le temps du processus, auro est à parité avec aria2 à 16 connexions, pas en
  dessous.** Sur les cinq passages du jour, le rapport vaut 0,90 à 1,15 à 16
  connexions, ancien et nouveau code confondus. À 4 connexions sans bridage, il vaut
  0,70 à 0,97.
- **Les marges du 2026-10-16 (0,62 à 0,83) venaient de la mesure de toute la machine.**
  Elle compte pour aria2 le vidage que le banc fait à sa place.
- **La porte de N-01 à 1,0 tombe donc dans le bruit de la mesure à 16 connexions.**
  Pour la tenir avec une marge, il faudrait réduire le coût par connexion d'auro, à
  examiner au profileur.

## 2026-11-06, second relevé : Linux (WSL 2), examen du coût d'auro

Même poste, 512 Mio par téléchargement, code de l'étape 4 (22748d4). Le banc gagne deux
réglages pour profiler (`AURO_PERF_ONLY`, `AURO_PERF_WRAP`) et une colonne indicative :
le temps du processus plus celui que le banc passe à vider ce que l'outil a laissé en
mémoire. Le profileur par échantillons (samply, perf) demande
`perf_event_paranoid` ≤ 1, donc `sudo` : non fait. L'examen passe par `strace` et par le
partage temps utilisateur / temps système.

**HTTP bridé à 16 connexions, un passage sous `strace -c -f` par outil :**

| Appel système | auro -c 16 | aria2c -x 16 |
| --- | --- | --- |
| lectures réseau (`recvfrom`) | 8 222 (64 Kio en moyenne) | 32 951 (16 Kio) |
| écritures disque | 2 233 `pwrite64` (256 Kio) | 32 953 `write` et 32 952 `lseek` |
| `epoll_wait` | 1 042 | 2 072 |
| `fdatasync` | 4 | 0 |

Temps utilisateur / système sur trois passages : auro 0,16 à 0,24 s / 0,65 à 0,82 s ;
aria2 0,22 à 0,39 s / 0,62 à 0,78 s. Vider soi-même 512 Mio coûte 0,04 à 0,09 s de
temps système au processus qui le fait (`dd conv=fdatasync` contre `dd`, cinq passages).

**Banc complet, cinq passages, porte non bloquante :**

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processeur du processus par octet auro / aria2 | Processus et vidage laissé au banc, auro / aria2 (indicatif) | Processeur machine par octet auro / aria2 (indicatif) | Cœur à 1 Gbit/s (processus) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 124,0 | 0,83 ⚠ | 0,77 | 0,71 | 0,86 | 14,3 % |
| local, sans bridage | aria2c -x 4 | 150,1 | | | | | 18,6 % |
| local HTTPS, sans bridage | auro -c 4 | 105,5 | 0,88 ⚠ | 0,91 | 0,87 | 0,86 | 31,6 % |
| local HTTPS, sans bridage | aria2c -x 4 | 120,0 | | | | | 34,8 % |
| local, 8 Mio/s par connexion | auro -c 16 | 92,3 | 1,26 | 0,90 | 0,84 | 0,73 | 22,1 % |
| local, 8 Mio/s par connexion | auro (automatique) | 67,3 | 0,92 | 0,94 | 0,88 | 0,78 | 23,2 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 73,3 | | | | | 24,6 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 94,7 | 1,31 | 0,97 | 0,93 | 1,14 | 40,2 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 63,9 | 0,89 | 1,03 | 0,99 | 1,33 | 42,8 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 72,1 | | | | | 41,4 % |

**Sans bridage, d'où vient la durée :** chronométré à part, le processus aria2 dure 0,8 à
1,0 s, puis le banc passe environ 2,8 s à vider le fichier (total 3,7 s). Le processus
auro dure 2,8 à 4,6 s, son vidage compris. Sous `strace -T`, auro reçoit les 512 Mio en
1,4 s, avant son premier point de contrôle (2 s), puis vide tout le fichier en une fois
(un `fdatasync` de 2,4 à 2,8 s). Aucune écriture n'est bloquée pendant ce vidage
(`pwrite64` : médiane 0,3 ms, 99e centile 1,7 ms).

**Essai : points de contrôle toutes les 250 ms au lieu de 2 s** (copie modifiée, hors
dépôt), scénarios sans bridage, versions alternées A B A B, cinq passages chacune :

| Version | HTTP : auro (Mio/s), auro / aria2 | HTTPS : auro (Mio/s), auro / aria2 | Processeur du processus, HTTP / HTTPS |
| --- | --- | --- | --- |
| A, 2 s | 131,3 ; 1,02 | 104,5 ; 0,81 | 0,82 / 0,89 |
| B, 250 ms | 136,3 ; 0,89 | 160,4 ; 1,34 | 0,81 / 0,89 |
| A, 2 s | 152,9 ; 1,22 | 100,0 ; 0,80 | 0,73 / 0,91 |
| B, 250 ms | 205,1 ; 1,61 | 181,3 ; 1,47 | 0,76 / 0,93 |

**Lecture :**
- **Aucun surcoût d'auro par connexion n'apparaît.** auro fait quatre fois moins d'appels
  système qu'aria2 et passe moins de temps en mode utilisateur. Les deux outils passent
  75 à 80 % de leur temps dans le noyau (copies réseau et disque). La différence restante
  est le vidage qu'auro paie lui-même (règle 1) : 0,84 et 0,93 à 16 connexions, une fois
  ce vidage compté pour les deux.
- **Porte N-01 tenue dans ce relevé** (0,77 à 0,97 à nombre de connexions égal), après
  0,90 à 1,15 sur les passages précédents du jour. À 16 connexions, la mesure reste à
  ±10 % d'un passage à l'autre.
- **Sans bridage, le débit mesure surtout le disque virtuel** (environ 180 Mio/s), pas
  le réseau ni le processeur. auro reçoit plus vite que le disque n'écrit, mais ne
  commence à vider qu'au premier point de contrôle.
- **Commencer à vider plus tôt recouvre le disque et le réseau.** Avec des points de
  contrôle toutes les 250 ms, auro passe de 100 à 105 Mio/s à 160 à 181 Mio/s en HTTPS,
  sans coût processeur mesurable. En HTTP, le bruit est plus fort (0,89 à 1,61). Un
  intervalle fixe de 250 ms viderait cependant quatre fois par seconde même un
  téléchargement lent. Proposition soumise : un point de contrôle aussi après un volume
  reçu (par exemple 32 Mio), en plus des 2 s (SPEC §7.5).

## 2026-11-06, troisième relevé : Linux (WSL 2), point de contrôle par volume

Même poste. Un point de contrôle a lieu aussi dès que les connexions ont remis 32 Mio au
système depuis le précédent (SPEC §7.5). 512 Mio, cinq passages, porte non bloquante.

**Banc complet :**

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processeur du processus par octet auro / aria2 | Processus et vidage laissé au banc, auro / aria2 (indicatif) | Processeur machine par octet auro / aria2 (indicatif) | Cœur à 1 Gbit/s (processus) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 119,0 | 1,31 | 0,91 | 0,81 | 0,83 | 16,1 % |
| local, sans bridage | aria2c -x 4 | 90,9 | | | | | 17,8 % |
| local HTTPS, sans bridage | auro -c 4 | 107,4 | 1,26 | 0,86 | 0,82 | 0,82 | 30,8 % |
| local HTTPS, sans bridage | aria2c -x 4 | 85,5 | | | | | 35,8 % |
| local, 8 Mio/s par connexion | auro -c 16 | 114,6 | 1,59 | 0,97 | 0,89 | 0,91 | 21,1 % |
| local, 8 Mio/s par connexion | auro (automatique) | 67,1 | 0,93 | 0,94 | 0,86 | 1,05 | 20,4 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 72,0 | | | | | 21,7 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 111,6 | 1,50 | 1,06 ⚠ | 1,02 | 0,85 | 43,4 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 72,3 | 0,97 | 1,02 | 0,99 | 0,87 | 41,9 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 74,3 | | | | | 41,1 % |

**A/B à 16 connexions, bridé** : A avec le seuil, B sans (même code, seuil infini),
ordre A B A B, cinq passages chacun. Temps du processus auro en secondes, rapport à aria2
entre parenthèses :

| Scénario | A | B | A | B |
| --- | --- | --- | --- | --- |
| HTTP : débit auro (Mio/s) | 107,2 | 98,3 | 114,4 | 99,4 |
| HTTP : processeur | 0,92 (1,01) | 0,92 (1,05) | 0,95 (1,00) | 0,88 (0,93) |
| HTTPS : débit auro (Mio/s) | 111,8 | 97,4 | 111,3 | 97,7 |
| HTTPS : processeur | 1,82 (1,07) | 1,84 (1,02) | 1,73 (1,05) | 1,74 (0,99) |

**Bancs de reprise :** `crash_resume`, 300 cycles sur 64 Mio : un premier passage
échoue sur un arrêt tombé entre le renommage du `.part` et l'enregistrement de la fin,
état que le moteur termine à la reprise (SPEC §7.4, étape 7) mais que le contrôle commun
(`testing::Checker`) refusait. Le contrôle l'accepte désormais, si tous les segments sont
finis et le fichier final complet et exact, et le compte. Second passage : 204 arrêts
brutaux, 171 reprises avec des octets enregistrés, 64 arrêts sur un découpage redécoupé,
96 fichiers vérifiés (graine 1793969166062811701). `crash_daemon`, 50 cycles : 40 arrêts
brutaux, 10 arrêts demandés, 26 fichiers vérifiés. Disque vraiment plein (tmpfs de
8 Mio) : 5 963 776 octets enregistrés, exacts, puis la tâche finit.

**Lecture :**
- **Sans bridage, auro dépasse aria2** (1,26 à 1,31), parce qu'il écrit sur disque
  pendant la réception. aria2 était lent ce jour-là (86 à 91 Mio/s, contre 120 à 150
  dans les relevés précédents) : le rapport est flatteur, mais le gain d'auro est réel,
  de 100 à 105 Mio/s à 107 à 119 Mio/s en HTTPS.
- **À 16 connexions bridées, le débit gagne 10 à 15 %** (107 à 114 Mio/s contre 97 à
  99), sans coût processeur mesurable : le temps du processus est le même avec ou sans
  le seuil.
- **La porte N-01 à 16 connexions reste à parité** : 0,93 à 1,07 selon les passages,
  avec ou sans seuil, soit 0,86 à 1,03 en comptant pour les deux le vidage sur disque.
  L'écart restant correspond au vidage qu'auro paie lui-même (règle 1). La tenir à 1,0
  sur chaque passage n'est pas affaire d'optimisation par connexion (relevé précédent).

## 2026-11-06, quatrième relevé : Linux (WSL 2), nouvelle porte de N-01

Même poste. La porte de N-01 porte désormais sur le temps du processus plus celui du
vidage sur disque laissé au banc, par octet, auro / aria2, seuil 1,0 (SPEC §3 et §9.1).
Le processus seul devient indicatif. 512 Mio, cinq passages, porte bloquante
(`AURO_PERF_ENFORCE=1`).

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processeur par octet, processus et vidage laissé au banc, auro / aria2 | Processus seul, auro / aria2 (indicatif) | Processeur machine par octet auro / aria2 (indicatif) | Cœur à 1 Gbit/s (processus) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 108,1 | 1,12 | 0,76 | 0,82 | 0,81 | 14,9 % |
| local, sans bridage | aria2c -x 4 | 96,6 | | | | | 18,2 % |
| local HTTPS, sans bridage | auro -c 4 | 122,4 | 1,22 | 0,93 | 0,97 | 0,97 | 36,5 % |
| local HTTPS, sans bridage | aria2c -x 4 | 100,0 | | | | | 37,5 % |
| local, 8 Mio/s par connexion | auro -c 16 | 105,4 | 1,49 | 0,92 | 0,99 | 0,94 | 21,7 % |
| local, 8 Mio/s par connexion | auro (automatique) | 72,8 | 1,03 | 0,91 | 0,98 | 1,22 | 21,6 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 70,6 | | | | | 22,0 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 110,3 | 1,38 | 1,03 ⚠ | 1,07 | 1,35 | 41,4 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 72,1 | 0,90 | 1,01 | 1,05 | 1,12 | 40,5 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 80,0 | | | | | 38,6 % |

Le banc échoue : porte manquée en HTTPS bridé à 16 connexions (1,03). Les portes ne
s'appliquent pas au mode automatique.

**Lecture :**
- **En HTTP, la nouvelle porte passe nettement** : 0,76 sans bridage, 0,92 à
  16 connexions. Sur les relevés précédents du même code, à 16 connexions : 0,89 à 0,94.
- **En HTTPS à 16 connexions, elle ne passe pas, de peu mais à chaque fois** : 1,02
  (troisième relevé), 1,03 et 1,01 (passages A de l'A/B), 1,03 ici. Ce n'est plus du
  bruit autour de 1,0 : auro y coûte 1 à 3 % de plus qu'aria2, vidage compris. En
  HTTPS, le vidage pèse peu (0,06 s sur 1,7 s pour aria2) ; l'écart vient du chiffrement
  et de la lecture, pas de l'écriture.
- Sans bridage en HTTPS (quatre connexions, lectures pleines), auro reste en dessous
  (0,82 à 0,93). L'écart n'apparaît qu'avec seize connexions bridées, où chaque
  connexion reçoit peu à la fois : piste à examiner (taille des lectures TLS, nombre de
  réveils par connexion).

## 2026-11-06, cinquième relevé : Linux (WSL 2), d'où vient l'écart en HTTPS

Même poste : processeur Intel Core i7-3930K (2011 ; AES-NI et PCLMUL, ni AVX2 ni MOVBE).
Examen du cas où la porte manquait (HTTPS bridé à 16 connexions, 1,01 à 1,03).

**Écarté :**
- Suite TLS : la même pour les deux outils, TLS 1.3 AES-256-GCM (38 connexions relevées
  sur une copie d'essai du serveur de test).
- Bibliothèque de chiffrement : déchiffrer 512 Mio en enregistrements de 16 Kio coûte
  0,48 à 0,55 s avec GnuTLS 3.6.13 (aria2) et 0,50 à 0,60 s avec aws-lc (auro), copie
  comprise, en passages alternés.
- Appels système : auro en fait moins (32 900 lectures de 16 406 octets, un enregistrement
  TLS chacune, contre 71 200 lectures pour aria2 ; 1 230 `pwrite64` contre 32 770 `write`
  et autant de `lseek`).

**Profil échantillonné** (samply, 4 kHz, temps processeur du processus, 512 Mio) :

| Poste | auro | aria2 |
| --- | --- | --- |
| Déchiffrement (AES-CTR et GHASH) | 0,63 s | 0,63 s |
| Écriture vers le système (noyau compris) | 0,61 s, plus 0,13 s de vidage | 0,53 s, plus 0,03 s de `lseek` |
| Réception (noyau compris) | 0,20 s | 0,22 s |
| Copies mémoire | 0,21 s | 0,15 s |
| Amorçage de l'aléa d'aws-lc | 0,07 s | |
| Ouvertures et fermetures de fichiers | | 0,13 s |
| rustls, hyper, tokio, code d'auro (exclusif) | quelques ms chacun | |
| **Total échantillonné** | **2,19 s** | **2,15 s** |

**Deux coûts propres à auro :**
- **Amorçage de l'aléa d'aws-lc : 56 à 60 ms de processeur, une fois par processus**
  (trois mesures isolées), au premier tirage aléatoire, donc à la première connexion
  TLS. aws-lc y collecte de l'entropie par la gigue du processeur (`jent_*`, compilé
  sans optimisation). Compilé avec `AWS_LC_SYS_NO_JITTER_ENTROPY=1`, le premier tirage
  ne coûte plus rien (0,0 ms) : aws-lc s'amorce alors sur l'entropie du système. Ce coût
  n'existe qu'en HTTPS ; dans `aurod`, il ne se paie qu'au démarrage du moteur, mais le
  banc lance un processus par téléchargement.
- **Une copie de plus qu'aria2 :** chaque morceau reçu est recopié dans le tampon
  d'écriture de 256 Kio (`SegmentWriter::write`, 0,10 s pour 512 Mio).

**A/B** (A : code actuel ; B : même code compilé sans l'entropie de gigue), ordre
A B A B, cinq passages chacun, porte de N-01 (processus et vidage, auro / aria2) :

| Scénario | A | B | A | B |
| --- | --- | --- | --- | --- |
| HTTPS sans bridage, 4 connexions | 1,01 | 0,85 | 0,88 | 0,81 |
| HTTPS bridé, 16 connexions | 0,93 | 0,90 | 0,91 | 0,93 |

**Lecture :**
- Ce jour-là, le code actuel passe la porte à 16 connexions (0,91 et 0,93) : aria2 y a
  coûté 1,84 à 1,92 s, contre 1,66 à 1,72 s lors des relevés précédents, pour un auro
  inchangé (1,77 à 1,81 s). Le rapport suit donc encore les variations d'aria2, de
  l'ordre de ±5 %.
- L'effet de l'entropie (environ 3 % du temps d'auro en HTTPS) se voit à la mesure
  isolée, pas dans ce bruit.

## 2026-11-06, sixième relevé : Linux (WSL 2), aws-lc sans entropie de gigue

Même poste. aws-lc est désormais compilé avec `AWS_LC_SYS_NO_JITTER_ENTROPY=1`
(`.cargo/config.toml`, SPEC §8.1). 512 Mio, cinq passages, porte bloquante.

**Vérification directe du changement :** aucun symbole `jent_entropy` dans `auro` ni
`aurod` (Linux), ni dans la bibliothèque aws-lc compilée pour Windows et pour Android
(aarch64, API 26), qui gardent `RAND_bytes`. La même recherche trouve bien ces symboles
dans un ancien objet compilé avec l'entropie de gigue. Mesure isolée du premier tirage
aléatoire (cinquième relevé) : 56 à 60 ms avant, 0,0 ms après.

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processeur par octet, processus et vidage laissé au banc, auro / aria2 | Processus seul, auro / aria2 (indicatif) | Processeur machine par octet auro / aria2 (indicatif) | Cœur à 1 Gbit/s (processus) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 163,5 | 1,23 | 0,76 | 0,81 | 0,85 | 15,0 % |
| local, sans bridage | aria2c -x 4 | 133,2 | | | | | 18,5 % |
| local HTTPS, sans bridage | auro -c 4 | 149,9 | 1,55 | 0,87 | 0,90 | 0,80 | 32,2 % |
| local HTTPS, sans bridage | aria2c -x 4 | 96,5 | | | | | 35,7 % |
| local, 8 Mio/s par connexion | auro -c 16 | 106,3 | 1,43 | 0,93 | 1,02 | 1,12 | 22,6 % |
| local, 8 Mio/s par connexion | auro (automatique) | 72,7 | 0,98 | 0,98 | 1,07 | 1,01 | 23,8 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 74,5 | | | | | 22,1 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 111,4 | 1,52 | 0,86 | 0,90 | 0,70 | 39,2 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 71,2 | 0,97 | 0,91 | 0,95 | 0,81 | 41,5 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 73,1 | | | | | 43,5 % |

Le banc passe : toutes les portes tenues à nombre de connexions égal.

**Lecture :**
- En HTTPS bridé à 16 connexions, auro coûte 1,68 s, contre 1,73 à 1,84 s dans les
  relevés précédents : c'est l'ordre de grandeur attendu (environ 0,06 s). aria2 y coûte
  1,87 s, dans le haut de sa plage (1,65 à 1,92 s) : le rapport de 0,86 profite aussi de
  ce passage lent d'aria2. Le gain se prouve par la mesure isolée, pas par ce rapport.
- Reste propre à auro : la copie vers le tampon d'écriture (0,10 s pour 512 Mio), à
  traiter dans un chantier séparé de `io`.

## 2026-11-25 : audit, lot 7, annonces d'ajout et réveils du planificateur (Windows)

Mesures des deux constats de performance qu'un compteur suffit à établir (`docs/AUDIT.md`,
R12 et P27). Machine de développement sous Windows 11, compilation `--release`.

**R12, annonce des tâches ajoutées.** Chaque `task.added` faisait, pour chaque abonné, un
`engine.get` traité par la boucle du planificateur, en concurrence avec les ajouts : un lot
de 1 000 ajouts suivi par 4 abonnés coûtait 4 000 commandes de plus. Depuis, l'événement
porte la tâche telle qu'enregistrée à l'ajout. Mesure :
`cargo test --release -p auro-engine --lib -- --ignored r12_ --nocapture` (lot de 1 000
`task.add` en pause par `task.addBatch`, 4 abonnés au sujet `tasks`, cinq passages).

| | lot accepté (s), cinq passages | médiane (s) | `task.added` reçus | `EVENTS_LOST` |
| --- | --- | --- | --- | --- |
| avant | 4,56 ; 3,62 ; 3,82 ; 3,92 ; 4,79 | 3,92 | 1 000 par abonné | 0 |
| après | 2,09 ; 2,01 ; 2,06 ; 2,12 ; 2,05 | 2,06 | 1 000 par abonné | 0 |

Chez chaque abonné, le dernier `task.added` arrive quelques millisecondes avant la réponse
du lot, avant comme après : les abonnés suivaient déjà ; c'est le lot lui-même qui attendait
derrière les `engine.get` (−47 %).

**P27, réveils de la boucle au repos.** Sans planification et sans tâche en pause
`disk_full`, la boucle se réveillait toutes les 15 s (contrôle des plages, deux requêtes)
et toutes les 30 s (place libre, une requête), soit 240 réveils par heure, sous Android
aussi. Elle ne se réveille plus, au repos, qu'une fois par minute (borne gardée), soit 60
par heure : le contrôle des plages seulement s'il existe une planification, celui de la
place seulement si une tâche l'attend (vrai au démarrage, remis à jour à chaque contrôle,
remis par toute pause `disk_full`). Compteur : le délai rendu par `next_wake` au repos,
vérifié par `an_idle_loop_wakes_only_for_what_it_watches` (contre-épreuves : 30 s sans
l'indicateur de la place, 15 s sans la condition des plages).

## 2026-11-25, second relevé : Linux (WSL 2), porte de l'étape 10 après l'audit

Code de 882181b (lots 1 à 8 de l'audit), rustc 1.100.0 ; Intel Core i7-3930K (12
processeurs logiques), aria2 1.35.0, curl 7.68.0. 512 Mio, médiane de 5, outils alternés.
`cargo test --release -p auro-cli --test perf_vs_aria2 -- --ignored --nocapture`.

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processus et vidage, auro / aria2 (porte) | Processus seul (indicatif) | Machine (indicatif) | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 152,8 | 1,33 | 0,71 | 0,76 | 0,65 | 15,0 % |
| local, sans bridage | aria2c -x 4 | 115,2 | | | | | 19,7 % |
| local HTTPS, sans bridage | auro -c 4 | 132,1 | 1,29 | 0,77 | 0,81 | 0,79 | 31,1 % |
| local HTTPS, sans bridage | aria2c -x 4 | 102,4 | | | | | 38,6 % |
| local, 8 Mio/s par connexion | auro -c 16 | 106,5 | 1,83 | 0,95 | 1,02 | 1,04 | 21,7 % |
| local, 8 Mio/s par connexion | auro (automatique) | 65,7 | 1,13 | 0,95 | 1,02 | 1,02 | 21,7 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 58,1 | | | | | 21,3 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 109,8 | 1,64 | 0,85 | 0,88 | 0,82 | 38,9 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 70,3 | 1,05 | 0,89 | 0,92 | 0,72 | 40,6 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 67,0 | | | | | 43,9 % |

Le banc passe : à nombre de connexions égal, débit de 1,05 à 1,83 fois celui d'aria2 et
coût processeur par octet (processus et vidage) de 0,71 à 0,95 fois le sien, en HTTP comme
en HTTPS. Comparé au relevé du 2026-11-06 (sixième), rien n'a reculé au-delà du bruit : les
corrections de l'audit n'ont pas alourdi le chemin chaud. Les constats T15 à T18 (écriture
du `.part`, verrous, transactions de départ) restent donc sans changement : le banc ne
montre aucun écart à rattraper (lot 7b de l'audit, sans objet).

## 2026-11-25, troisième relevé : Windows 11, porte de l'étape 10 après l'audit

Même code et même machine que le relevé Linux précédent (882181b, rustc 1.100.0), sous
Windows 11 ; aria2 1.37.0 (winget). Dossier du banc exclu de Microsoft Defender (`TMP`
dirigé vers lui pour ce seul passage) ; poste de travail ouvert. 512 Mio, médiane de 5.

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processus et vidage, auro / aria2 | Processus seul | Machine (indicatif) | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 99,8 | 1,74 | 0,45 | 0,45 | 0,49 | 35,9 % |
| local, sans bridage | aria2c -x 4 | 57,4 | | | | | 79,4 % |
| local HTTPS, sans bridage | auro -c 4 | 86,1 | 1,29 | 0,63 | 0,63 | 0,66 | 59,1 % |
| local HTTPS, sans bridage | aria2c -x 4 | 66,6 | | | | | 93,3 % |
| local, 8 Mio/s par connexion | auro -c 16 | 88,2 | 1,22 | 0,55 | 0,55 | 0,73 | 26,2 % |
| local, 8 Mio/s par connexion | auro (automatique) | 69,3 | 0,96 | 0,57 | 0,57 | 0,73 | 26,7 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 72,1 | | | | | 47,3 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 86,5 | 1,16 | 0,78 | 0,78 | 1,12 | 53,6 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 66,6 | 0,89 | 0,78 | 0,78 | 0,88 | 53,9 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 74,8 | | | | | 69,1 % |

**Lecture :**
- À nombre de connexions égal, tout passe : débit de 1,16 à 1,74 fois celui d'aria2,
  processeur par octet de 0,45 à 0,78 fois le sien.
- Le mode automatique n'est pas à nombre de connexions égal (il part de 4 et monte) : ses
  0,89 et 0,96 face à `aria2c -x 16`, bridé à 8 Mio/s par connexion, ne relèvent pas de la
  porte. Il était à 1,05 et 1,13 sous Linux. Son coût par octet reste bas (0,57 et
  0,78) : l'écart tient à la montée progressive des connexions sur 7 s de mesure, cause
  non mesurée plus avant ici. À suivre seulement si un essai réel (serveur lointain) le
  montre.
- Processeur de la machine : toujours indicatif sous Windows (poste ouvert, ±30 %).

## 2026-11-30 : première campagne dans la CI (Linux, runner GitHub)

Travail `performance (Linux)` de `.github/workflows/ci.yml`, lancé par sa programmation du
lundi, sur f3d3d64 ; runner `ubuntu-latest` de GitHub (machine partagée, modèle de
processeur non relevé ici), Rust stable, aria2 du paquet Ubuntu. 512 Mio, médiane de 5.
Chiffres recopiés du journal de l'exécution 46423444188.

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processus et vidage, auro / aria2 | Processus seul | Machine (indicatif) | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 263,5 | 1,50 | 0,36 | 0,36 | 0,36 | 4,2 % |
| local, sans bridage | aria2c -x 4 | 175,5 | | | | | 11,6 % |
| local, sans bridage | curl (disque) | 174,1 | | | | | 8,1 % |
| local, sans bridage | curl (sans disque) | 4 122,8 | | | | | 2,0 % |
| local HTTPS, sans bridage | auro -c 4 | 262,3 | 1,50 | 0,53 | 0,53 | 0,53 | 6,9 % |
| local HTTPS, sans bridage | aria2c -x 4 | 174,4 | | | | | 13,0 % |
| local HTTPS, sans bridage | curl (disque) | 172,2 | | | | | 10,5 % |
| local HTTPS, sans bridage | curl (sans disque) | 3 304,1 | | | | | 3,6 % |
| local, 8 Mio/s par connexion | auro -c 16 | 119,7 | 1,54 | 0,48 | 0,48 | 0,52 | 6,9 % |
| local, 8 Mio/s par connexion | auro (automatique) | 75,5 | 0,97 | 0,51 | 0,51 | 0,57 | 7,3 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 77,8 | | | | | 14,4 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 118,4 | 1,40 | 0,59 | 0,59 | 0,61 | 9,7 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 75,0 | 0,89 | 0,62 | 0,62 | 0,67 | 10,3 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 84,4 | | | | | 16,5 % |

**Lecture :**
- Porte de N-01 tenue sur une machine qui n'est pas celle du développement : processeur
  par octet (processus et vidage) de 0,36 à 0,62 fois celui d'aria2, en HTTP et en HTTPS.
- À nombre de connexions égal, débit de 1,40 à 1,54 fois celui d'aria2. Sans bridage, auro
  dépasse curl écrivant sur le disque (263 Mio/s contre 174) ; aria2 et curl plafonnent
  tous deux vers 175 Mio/s, cause non mesurée ici.
- Mode automatique : 0,97 et 0,89 face à `aria2c -x 16`, comme sous Windows le
  2026-11-25 (0,96 et 0,89) ; hors de la porte (pas à nombre de connexions égal), même
  lecture : montée progressive des connexions sur moins de 7 s de mesure. Le banc le
  marque d'un avertissement, sans échec.
- Premier relevé de la « validation sur Linux natif ou en intégration continue dédiée »
  demandée par la décision du 2026-11-06 (CLAUDE.md) : machine partagée, chiffres d'une
  seule exécution ; à confirmer par les lundis suivants.

## 2026-12-03 : coût de la SHA-256 de chaque fichier (bibliothèque, étape 8.2)

Depuis l'étape 8.2 (SPEC 7.9 et 7.23), chaque fichier terminé est relu une fois pour sa
SHA-256. Le banc face à aria2 ne mesure toujours que le transfert : `auro direct
--no-file-sha256` (décision de l'utilisateur du 2026-12-03), ses relevés restent comparables
aux précédents. Ce coût se mesure à part :
`cargo test --release -p auro-engine --lib -- --ignored measure_the_library_sha256 --nocapture`
(512 Mio écrits puis relus, le fichier encore en mémoire comme à la fin d'un
téléchargement ; médiane de 5).

Machine de référence : Intel Core i7-3930K (2011 : ni instructions SHA, ni AVX2).

| Système | `sha2` (Rust, en mémoire) | aws-lc (fichier relu) | 512 Mio par aws-lc |
| --- | --- | --- | --- |
| Windows 11 | 151 Mio/s | 235 Mio/s | 2,2 s |
| Linux (WSL 2) | 131 Mio/s | 173 Mio/s | 3,0 s |

**Lecture :**
- La SHA-256 passe par aws-lc (déjà là pour TLS) : 1,6 à 1,7 fois plus rapide que `sha2`
  sur ce processeur. Un premier essai par `sha2` donnait 117 à 144 Mio/s sur le fichier.
- Ordre de grandeur : 4 à 6 s de plus à la fin d'un fichier de 1 Gio sur cette machine ;
  un processeur aux instructions SHA (la plupart depuis 2017 à 2019) dépasse 1 Gio/s.
- Sous WSL, la relecture passe par le système de fichiers Linux de la distribution ; la
  différence avec Windows n'est pas étudiée ici.

## 2026-12-05 : binaires statiques musl de l'archive pour serveur (étape 8.6b)

L'archive pour serveur et NAS (SPEC 4.6, étape 8.6b) livre `aurod` et `auro` liés
statiquement à musl. Trois passages du banc face à aria2, l'un après l'autre, dans la
distribution WSL 2 Ubuntu-24.04, même code (8.6b avant son commit), même machine (Intel Core
i7-3930K), aria2 du paquet Ubuntu, 512 Mio, médiane de 5 :
`cargo test --release --target <cible> -p auro-cli --test perf_vs_aria2 -- --ignored --nocapture`.

1. glibc : `x86_64-unknown-linux-gnu` ;
2. musl : `x86_64-unknown-linux-musl`, allocateur de musl ;
3. musl et mimalloc : la même cible, `mimalloc` en allocateur global d'`aurod` et d'`auro`
   (`#[cfg(target_env = "musl")]`, décision de l'utilisateur du même jour).

Processus d'auro et vidage, auro / aria2 (porte), et cœur à 1 Gbit/s du processus d'auro
(aria2 du même passage entre parenthèses) :

| Scénario | glibc | musl | musl et mimalloc |
| --- | --- | --- | --- |
| local, auro -c 4 | 0,68 ; 14,3 % (20,9 %) | 0,72 ; 17,6 % (24,3 %) | 0,81 ; 19,9 % (24,4 %) |
| local HTTPS, auro -c 4 | 0,80 ; 29,5 % (36,8 %) | 0,86 ; 32,5 % (37,9 %) | 0,96 ; 34,1 % (35,4 %) |
| local bridé, auro -c 16 | 1,05 ; 25,7 % (24,5 %) | 1,05 ; 26,2 % (25,0 %) | 0,88 ; 21,8 % (24,9 %) |
| local bridé, auro (automatique) | 1,01 ; 24,7 % | 1,09 ; 27,3 % | 0,92 ; 23,0 % |
| HTTPS bridé, auro -c 16 | 0,94 ; 45,5 % (48,3 %) | 1,28 ; 55,0 % (43,1 %) | 1,07 ; 43,3 % (40,5 %) |
| HTTPS bridé, auro (automatique) | 0,85 ; 41,3 % | 1,35 ; 58,3 % | 1,09 ; 44,2 % |

« Bridé » : 8 Mio/s par connexion. Débits d'auro égaux d'un passage à l'autre (150 à 219
Mio/s sans bridage, 108 à 114 à 16 connexions, 70 à 73 en automatique).

**Lecture :**
- L'allocateur de musl coûte cher avec beaucoup de connexions chiffrées : en HTTPS à 16
  connexions, 55 et 58 % d'un cœur contre 45 et 41 % avec glibc (21 à 41 % de plus).
  Sans bridage, à 4 connexions, l'écart reste faible (3 points).
- mimalloc ramène musl au niveau de glibc là où il le fallait : 43 et 44 % en HTTPS à 16
  connexions. Les rapports face à aria2 (1,07 et 1,09) dépassent encore 1,0, mais aria2
  lui-même varie de 40,5 à 48,3 % d'un passage à l'autre sur ce scénario : à cette échelle,
  sous WSL, l'écart est dans le bruit. Le coût d'auro en cœur, lui, est celui de glibc.
- Sans bridage, à 4 connexions, musl et mimalloc reste un peu au-dessus de glibc (19,9 %
  contre 14,3 % en clair, 34,1 % contre 29,5 % en HTTPS) ; écart non étudié plus avant, la
  porte y est tenue (0,81 et 0,96).
- La ligne « curl (sans disque) » mesure surtout le serveur local du banc, compilé dans le
  binaire de test pour la même cible et sans mimalloc : 3 040 Mio/s avec glibc, 652 et 595
  avec musl. Elle ne dit rien d'auro.
- Le banc de la CI (`perf`, chaque lundi) reste sur glibc : il mesure le moteur des paquets
  de bureau. Les binaires musl ne sont mesurés qu'ici.

## 2026-12-05, second relevé : porte de la phase 8 (Linux et Windows)

Code de 36ce84f (phase 8 et correctifs de sa revue), rustc 1.100.0, même machine (Intel
Core i7-3930K, 12 processeurs logiques). Linux : distribution WSL 2 Ubuntu (glibc), aria2
1.35.0, curl 7.68.0. Windows 11 : aria2 1.37.0 (winget), poste de travail ouvert. 512 Mio,
médiane de 5, outils alternés, l'un après l'autre, rien d'autre ne tournant :
`cargo test --release -p auro-cli --test perf_vs_aria2 -- --ignored --nocapture`.

Linux (WSL 2) :

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processus et vidage, auro / aria2 (porte) | Processus seul (indicatif) | Machine (indicatif) | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 287,5 | 1,18 | 0,81 | 0,87 | 0,77 | 15,4 % |
| local, sans bridage | aria2c -x 4 | 244,4 | | | | | 17,7 % |
| local HTTPS, sans bridage | auro -c 4 | 300,8 | 1,54 | 0,80 | 0,83 | 0,83 | 28,6 % |
| local HTTPS, sans bridage | aria2c -x 4 | 195,9 | | | | | 34,4 % |
| local, 8 Mio/s par connexion | auro -c 16 | 113,3 | 1,41 | 0,98 | 1,06 | 0,98 | 21,9 % |
| local, 8 Mio/s par connexion | auro (automatique) | 73,1 | 0,91 | 0,93 | 1,01 | 1,22 | 21,0 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 80,1 | | | | | 20,8 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 111,0 | 1,51 | 0,91 | 0,94 | 1,09 | 39,8 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 71,6 | 0,97 | 0,96 | 0,99 | 0,85 | 41,7 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 73,5 | | | | | 42,1 % |

Windows 11 :

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processus et vidage, auro / aria2 (porte) | Processus seul | Machine (indicatif) | Cœur à 1 Gbit/s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 136,5 | 1,56 | 0,50 | 0,50 | 0,75 | 35,3 % |
| local, sans bridage | aria2c -x 4 | 87,3 | | | | | 70,1 % |
| local HTTPS, sans bridage | auro -c 4 | 112,0 | 1,42 | 0,66 | 0,66 | 0,63 | 55,7 % |
| local HTTPS, sans bridage | aria2c -x 4 | 78,9 | | | | | 83,9 % |
| local, 8 Mio/s par connexion | auro -c 16 | 96,1 | 1,24 | 0,56 | 0,56 | 0,77 | 29,4 % |
| local, 8 Mio/s par connexion | auro (automatique) | 69,1 | 0,89 | 0,56 | 0,56 | 1,29 | 29,7 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 77,3 | | | | | 52,7 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 90,7 | 1,15 | 0,76 | 0,76 | 1,22 | 53,0 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 66,1 | 0,84 | 0,80 | 0,80 | 1,19 | 55,8 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 78,9 | | | | | 69,5 % |

**Lecture :**
- Porte de N-01 tenue sur les deux systèmes, en HTTP et en HTTPS : à nombre de connexions
  égal, processeur par octet (processus et vidage) de 0,80 à 0,98 fois celui d'aria2 sous
  Linux, de 0,50 à 0,76 sous Windows ; débit de 1,15 à 1,56 fois le sien.
- Comparé à la porte de l'étape 10 (2026-11-25), rien n'a reculé au-delà du bruit : la
  phase 8 ne touche pas au chemin chaud du transfert (la SHA-256 de chaque fichier est
  hors du banc, `--no-file-sha256`, relevé du 2026-12-03). Sous Linux, le 0,98 à 16
  connexions bridées (0,95 le 2026-11-25) reste dans le bruit de WSL, aria2 compris.
- Mode automatique : 0,84 à 0,97 face à `aria2c -x 16`, comme aux relevés du 2026-11-25
  (0,89 à 1,13) et de la CI (0,89 et 0,97) ; hors de la porte (pas à nombre de connexions
  égal), même lecture : montée progressive des connexions sur 7 s de mesure. Le banc le
  marque d'un avertissement, sans échec.
- Processeur de la machine : indicatif (±30 % sous WSL, poste ouvert sous Windows).

## 2026-12-09 : débit réel face à IDM, vidages et file d'écriture (Windows 11)

Constat de l'utilisateur : IDM télécharge nettement plus vite qu'Auro le même fichier. Mesures
sur son poste (Windows 11, SSD SATA, fibre), même fichier de 5,23 Gio d'un serveur HTTP
public (adresse et nom non notés), passages alternés, chaque passage jusqu'au fichier
complet ; `auro direct --no-file-sha256` en release, dossier neuf à chaque passage.
Durée mesurée de bout en bout (préparation et fin comprises), débit = taille / durée.

Le serveur limite le débit de chaque connexion : IDM y ouvre 16 connexions, toutes en
réception. Auro, lui, plafonne quel que soit le nombre de connexions : 58 Mio/s à 8
connexions, 54 à 16 (premier passage de la journée, service variable). Relevé pendant un
passage à 16 connexions : processus à 28 % d'un cœur (37 au plus), disque occupé 9 %,
réception de 52 à 89 Mio/s par à-coups. Ni le processeur ni le disque ne sont en cause :
la lecture s'arrête par moments.

Versions d'essai jetables (jamais commitées), alternées :

| Variante | Passages (Mio/s) | Moyenne |
| --- | --- | --- |
| normale (vidage toutes les 2 s et tous les 32 Mio) | 64,9 ; 65,7 | 65,3 |
| vidage toutes les 30 s, sans seuil de volume | 76,8 ; 74,9 | 75,9 |

| Variante (seconde campagne) | Passages (Mio/s) | Moyenne |
| --- | --- | --- |
| normale | 68,1 ; 69,1 | 68,6 |
| sans seuil de 32 Mio (2 s gardées) | 63,9 ; 67,5 | 65,7 |
| plusieurs fils (`direct` sur un runtime multi-thread) | 69,2 ; 64,8 | 67,0 |
| les deux | 67,5 ; 65,1 | 66,3 |
| IDM, 16 connexions (ses « Mo » sont des Mio) | 105,6 | |

Banc local (fichier creux, un fil écrit des blocs de 256 Kio à 16 positions à 70 Mio/s,
un autre vide le fichier) : sans vidage, écritures bloquées 0 à 1 % du temps ; avec un
vidage toutes les 0,5 s ou 2 s, 26 à 35 % du temps, jusqu'à 1,8 s d'affilée. Sous Windows,
`FlushFileBuffers` bloque les écritures du même fichier ; le temps bloqué suit le volume
vidé, pas le nombre de vidages (d'où l'absence de gain sans le seuil de 32 Mio). Les
connexions écrivaient depuis le fil qui lit le réseau : elles cessaient de lire.

Correctif : file d'écriture (SPEC §7.5, 64 Mio au plus par fichier), mesure alternée :

| Version | Passages (Mio/s) | Moyenne |
| --- | --- | --- |
| sans la file (main, 7e7c479) | 62,1 ; 61,8 | 62,0 |
| avec la file | 85,9 ; 86,7 | 86,3 |

**Lecture :**
- +39 % sur ce serveur ; l'écart avec IDM passe d'environ 41 % à 18 %. Le reste n'est pas
  expliqué (IDM écrit chaque connexion dans son propre fichier et ne vide rien).
- Deux passages sur quatorze se sont arrêtés à la fin sur une connexion muette 30 s
  (`NET_TIMEOUT`), quelle que soit la variante : toute l'exécution s'arrête alors (règle
  d'une source unique, SPEC §7.7). Traité à part.

Banc face à aria2 après la file d'écriture et la réouverture des connexions (b0b9357,
Windows 11, 512 Mio, médiane de 5, même poste que le 2026-12-05) :

| Scénario | Outil | Débit (Mio/s) | Débit auro / aria2 | Processus et vidage, auro / aria2 (porte) | Cœur à 1 Gbit/s | Débit le 2026-12-05 | Cœur le 2026-12-05 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| local, sans bridage | auro -c 4 | 184,8 | 3,22 | 0,62 | 45,1 % | 136,5 | 35,3 % |
| local, sans bridage | aria2c -x 4 | 57,5 | | | 72,5 % | 87,3 | 70,1 % |
| local HTTPS, sans bridage | auro -c 4 | 185,5 | 2,54 | 0,75 | 64,6 % | 112,0 | 55,7 % |
| local HTTPS, sans bridage | aria2c -x 4 | 73,0 | | | 86,2 % | 78,9 | 83,9 % |
| local, 8 Mio/s par connexion | auro -c 16 | 105,4 | 1,34 | 0,64 | 32,9 % | 96,1 | 29,4 % |
| local, 8 Mio/s par connexion | auro (automatique) | 69,8 | 0,89 | 0,78 | 39,8 % | 69,1 | 29,7 % |
| local, 8 Mio/s par connexion | aria2c -x 16 | 78,5 | | | 51,3 % | 77,3 | 52,7 % |
| local HTTPS, 8 Mio/s par connexion | auro -c 16 | 99,7 | 1,29 | 0,81 | 56,4 % | 90,7 | 53,0 % |
| local HTTPS, 8 Mio/s par connexion | auro (automatique) | 67,0 | 0,87 | 0,91 | 63,0 % | 66,1 | 55,8 % |
| local HTTPS, 8 Mio/s par connexion | aria2c -x 16 | 77,0 | | | 69,4 % | 78,9 | 69,5 % |

**Lecture :**
- Porte de N-01 tenue partout (0,62 à 0,91). Débit en local : +35 % en HTTP, +66 % en
  HTTPS sans bridage, +10 % bridé ; l'écriture ne retient plus la lecture.
- Processeur par octet un peu plus haut qu'au 2026-12-05 (35 à 45 % d'un cœur à 1 Gbit/s
  en HTTP sans bridage, 29 à 33 % bridé) : passage d'un fil à l'autre et un tampon neuf par
  écriture. Le bruit d'un poste ouvert est du même ordre ; à revoir si une campagne le
  confirme (réemploi des tampons).
- Mode automatique : 0,87 et 0,89 face à `aria2c -x 16`, comme avant (hors de la porte).

## 2026-12-09 (suite) : l'écart restant face à IDM venait de la route IPv6

Même poste, même serveur et même fichier (5 355 Mio) que la section « débit réel face à
IDM » du même jour. Chaque passage est relevé seconde par seconde en lecture seule :
octets reçus par la carte réseau, connexions TCP établies du processus et leur famille
d'adresse, segments TCP reçus par le système (IPv4 et IPv6). Rien d'autre n'utilisait le
réseau.

**Mise au point.** Les 105 Mio/s d'IDM notés plus haut sont sa vitesse instantanée : ses
« Mo » sont bien des Mio (la somme de ses 16 connexions fait le fichier), mais sa moyenne
affichée à la fin est de 89 Mio/s. L'écart de 18 % noté plus haut est donc faux :
l'écart réel était de 4 à 6 %.

| Passage | Durée (s) | Débit (Mio/s) | Reçu par la carte (Mio) | Surplus | Octets par segment TCP |
| --- | --- | --- | --- | --- | --- |
| Auro (file d'écriture), IPv6 | 62,9 à 65,8 | 81,3 à 85,1 | 5 912 à 5 934 | 10,4 à 10,8 % | environ 1 160 |
| Auro forcé en IPv4 (essai jetable) | 60,0 | 89,3 | 5 523 | 3,1 % | 1 502 |
| IDM, 16 connexions (IPv4) | 59,4 à 59,6 (du premier octet) | 89 (affiché à la fin) | 5 531 à 5 539 | 3,3 à 3,4 % | |

Durée et débit d'Auro de bout en bout, lancement compris ; IDM, du premier octet à la fin
de la réception. Débit de la carte en plein téléchargement : 94 à 98 Mio/s pour chacun.

**Lecture :**
- Auro ne lit presque rien pour rien : une version jetable qui compte a lu 5 614 872 481
  octets pour 5 614 669 824 gardés (36 requêtes : 16 au départ, 20 coupes en fin de
  téléchargement, 16 réponses abandonnées que la bibliothèque HTTP ferme sans les lire).
  En local (banc bridé à 8 Mio/s par connexion, 16 connexions), rien de lu pour rien.
- Le surplus venait des paquets : Auro passait par IPv6, comme les navigateurs, et la route
  IPv6 de ce poste vers ce serveur porte de plus petits segments, d'où plus d'en-têtes pour
  le même fichier. Forcé en IPv4, Auro fait jeu égal avec IDM.
- Correctif (décision de l'utilisateur, SPEC §7.1) : IPv4 d'abord, IPv6 en secours, pour
  HTTP, FTP et SFTP. Un seul serveur mesuré : on ne sait pas si toute la route IPv6 du
  fournisseur est en cause.

**Vérification avec la version publiée** (commit 16ecd26, IPv4 d'abord, rien de forcé ;
même serveur et même fichier, rien d'autre sur le réseau) :

| Passage | Durée (s) | Débit (Mio/s) | Reçu par la carte (Mio) | Surplus | Octets par segment TCP |
| --- | --- | --- | --- | --- | --- |
| 1 (non relevé) | 61,8 | 86,7 | | | |
| 2 (relevé) | 57,5 | 93,1 | 5 515 | 3,0 % | 1 500 |

Pendant le passage relevé : 16 connexions, aucune en IPv6, médiane de 101 Mio/s à la carte
atteinte à 3,2 s. La version publiée prend l'IPv4 d'elle-même et fait au moins jeu égal
avec IDM (89 Mio/s) ; l'écart entre les deux passages est le bruit d'Internet.

## 2026-12-11 : HLS par le moteur face à IDM, morceau de tête figé (Windows 11)

Essai réel fait par l'utilisateur sous Edge, avec une variante d'essai à part (moteur,
relais, base et application d'essai). Même vidéo HLS d'un site de cours, non chiffrée :
3 204 morceaux MPEG-TS, 2 647 276 128 octets ; fichier final de 2 550 355 614 octets
(1080p H.264 et AAC, 1 h 47, recopié en MP4 par ffmpeg, début et fin décodés sans erreur).
16 morceaux à la fois. Durées lues dans la base et le journal d'essai : la phase de
téléchargement va du passage en cours (lecture de la page par yt-dlp comprise, environ
5 s) au passage en `post_processing`.

| Passage | Téléchargement (s) | Débit (Mo/s) | Recopie MP4 (s) | De bout en bout (s) |
| --- | --- | --- | --- | --- |
| Moteur, HTTP/2 (97d6c12) | 210,2 | 12,6 | 35,4 | 245,6 |
| Moteur, HTTP/1.1 forcé (essai jetable) | 233,0 | 11,4 | 31,1 | 264,1 |
| Moteur, HTTP/1.1, mesure par morceau (essai jetable) | 169,5 | 15,6 | 26,0 | 195,6 |
| Moteur, morceau de tête redemandé | 87,9 | 30,1 | 24,2 | 112,1 |
| IDM, 16 connexions | 97 | 25,6 (affiché) | | |

**Lecture :**
- Le serveur des morceaux parle HTTP/2 : le moteur faisait passer ses 16 morceaux dans une
  seule connexion TCP. Forcé en HTTP/1.1 (16 connexions), rien ne change ici : ce n'était
  pas la cause pour ce serveur.
- La mesure par morceau (version jetable qui note chaque morceau dans le journal) : délai
  de réponse médian de 48 ms (99 % sous 0,3 s), durée médiane de 114 ms, aucune erreur ni
  relance ; mais 16 morceaux sur 3 204 restent 2,5 à 19 s sans réponse. L'écriture dans
  l'ordre attendait alors le morceau de tête, 15 morceaux prêts derrière : 118 s perdues
  sur 170 (les passages à 0 o/s vus dans l'application). Les vidages sur disque : 85, 11 s
  en tout, 0,3 s au plus.
- Correctif (décision de l'utilisateur, SPEC §7.17) : le morceau de tête sans réponse après
  dix fois le délai habituel (entre 1 et 5 s) est redemandé sur une autre connexion, deux
  fois au plus ; la première réponse gagne. Débit vu par l'utilisateur : 30 à 40 Mio/s,
  plus stable. La phase de téléchargement passe sous celle d'IDM ; de bout en bout, la
  recopie du MPEG-TS en MP4 (24 s) reste en plus, qu'IDM ne fait sans doute pas (fichier
  nommé `.mp4` ; non vérifié).
- L'écart entre les passages faits avant le correctif (210 et 170 s) vient de la place des
  morceaux figés, que le serveur décide.

**HTTP/2 des téléchargements ordinaires (relevé préliminaire).** Un miroir Debian public en
HTTP/2, image de 794 820 608 octets, `auro direct get -c 16` en `--release`, trois tours
alternés, de bout en bout (empreinte comprise) : HTTP/2 (une connexion TCP partagée par les
16 segments) 35,3, 23,1 et 24,7 Mo/s ; HTTP/1.1 forcé (essai jetable, 16 connexions TCP)
55,8, 54,7 et 54,5 Mo/s. Décision de l'utilisateur : mesurer davantage (plusieurs serveurs,
Windows et Linux) avant de changer quoi que ce soit.

## 2026-12-11 (suite) : HTTP/2 face à HTTP/1.1, téléchargements ordinaires (Windows 11 et Linux)

Suite du relevé préliminaire ci-dessus, avant la décision. Quatre miroirs Debian publics qui
proposent HTTP/2 et les plages (A à D), même image de 794 820 608 octets, `auro direct get
-c 16` en `--release` (commit 5ddc78d plus un réglage jetable, jamais commité, qui force
HTTP/1.1), de bout en bout (empreinte SHA-256 comprise). Cinq tours ; dans chaque tour, les
quatre serveurs l'un après l'autre, les deux protocoles alternés et leur ordre inversé d'un
tour à l'autre. Windows 11 (fichier sur NTFS), puis Linux (WSL Ubuntu, fichier sur ext4),
l'un après l'autre sur la même ligne ; 80 téléchargements, tous complets et à la bonne
taille. Médiane de 5, en Mo/s (minimum et maximum entre parenthèses) :

| Serveur | Windows, HTTP/2 | Windows, HTTP/1.1 | Rapport | Linux, HTTP/2 | Linux, HTTP/1.1 | Rapport |
| --- | --- | --- | --- | --- | --- | --- |
| A | 27,8 (25,6 à 32,3) | 62,1 (50,8 à 65,4) | 2,23 | 26,0 (23,9 à 33,4) | 61,4 (42,5 à 68,7) | 2,36 |
| B | 34,4 (28,5 à 48,0) | 71,2 (68,7 à 71,6) | 2,07 | 34,1 (26,3 à 46,0) | 70,8 (44,9 à 76,8) | 2,08 |
| C | 27,2 (26,3 à 29,3) | 63,7 (50,2 à 64,1) | 2,34 | 22,6 (22,4 à 25,7) | 67,7 (59,8 à 70,6) | 3,00 |
| D | 31,0 (27,0 à 31,6) | 62,9 (56,2 à 69,4) | 2,03 | 39,7 (30,1 à 46,2) | 69,8 (42,0 à 73,2) | 1,76 |
| Tous (20 mesures) | 28,9 | 63,8 | 2,21 | 28,5 | 67,8 | 2,38 |

**Lecture :**
- En HTTP/2, reqwest fait passer les 16 segments d'une tâche par une seule connexion TCP : un
  seul contrôle de congestion, une seule fenêtre, et toute perte freine tous les segments.
  Les connexions multiples (F-01) n'en sont plus.
- HTTP/1.1 l'emporte sur chaque serveur et sous les deux systèmes, de 1,8 à 3 fois. Le
  plafond d'environ 70 Mo/s en HTTP/1.1 est sans doute celui de la ligne (non vérifié) :
  l'écart réel pourrait être plus grand.
- Décision de l'utilisateur (SPEC §7.1, F-05 écartée) : HTTP/1.1 seulement dans tout le
  moteur (segments, morceaux HLS, préparation, pages, plugins).

## 2026-12-12 : HLS par le moteur en HTTP/1.1 (Windows 11)

Même vidéo que le 2026-12-11 (3 204 morceaux MPEG-TS, 2 647 276 128 octets ; fichier final de
2 550 355 614 octets), moteur 6c9d772 (HTTP/1.1 seulement, requête doublée du morceau de tête),
lancée depuis l'extension sous Edge, moteur et application d'essai. Durée de la phase de
téléchargement (de `active` à `post_processing`), puis recopie en MP4 :

| Passage | Téléchargement (s) | Mo/s | Recopie (s) | Débit vu dans l'application |
| --- | --- | --- | --- | --- |
| 2026-12-11, HTTP/2 (5ddc78d), pour mémoire | 87,9 | 30,1 | 24,2 | 30 à 40 Mio/s |
| 1 | 95,6 | 27,7 | 24,4 | 22 à 46 Mio/s |
| 2 | 86,5 | 30,6 | 23,2 | 20 à 71 Mio/s |
| 3 | 146,3 | 18,1 | 24,3 | 1,9 à 59 Mio/s |
| 4 (mesure par morceau) | 43,3 | 61,1 | 25,5 | 50 à 82 Mio/s |
| 5 (mesure par morceau) | 44,8 | 59,1 | 22,8 | 47 à 73 Mio/s |

Les passages 4 et 5 portaient une version jetable (jamais commitée) qui note chaque morceau :
délai de réponse médian de 15 ms (0,35 s au plus), plus long silence dans un corps de 0,34 s
au plus, aucune erreur ni reprise, aucune requête doublée, aucune attente du morceau de tête
d'une seconde ou plus. La veille, le même serveur répondait en 48 ms en médiane et figeait
16 morceaux de 2,5 à 19 s.

**Lecture :**
- Aucun recul dû à HTTP/1.1 : quand le serveur ne fige rien, la phase de téléchargement passe
  sous 45 s (environ 60 Mo/s), deux fois mieux que le meilleur passage en HTTP/2 et que le
  relevé d'IDM du 2026-12-11 (97 s, durée affichée par IDM).
- L'écart entre passages (43 à 146 s) suit l'état du serveur. Le ralentissement du passage 3
  n'a pas été mesuré morceau par morceau ; une hypothèse reste à vérifier quand il reviendra :
  la requête doublée ne part que tant que le serveur n'a pas répondu, et ne couvre pas un
  corps figé après les en-têtes.

## 2026-12-26 : mimalloc 3 dans les binaires musl de l'archive pour serveur (phase 10, étape 7)

La SPEC 7.32 (décision du 2026-12-25) ne passe mimalloc à sa version 3 qu'après une mesure
qui ne recule pas. La crate `mimalloc` 0.1.52 compilait déjà la bibliothèque C de mimalloc
en version 3.3.2 ; la crate 3.7.3 compile la 3.7.3. Mêmes réglages des deux côtés (sans
`secure`). Code de e4f60a1, seuls `mimalloc` et `libmimalloc-sys` changent ; rustc 1.101.0,
distribution WSL 2 Ubuntu-24.04, aria2 1.37.0, Intel Core i7-3930K (12 processeurs
logiques) ; cible `x86_64-unknown-linux-musl`, 512 Mio, médiane de 5, outils alternés :
`cargo test --release --target x86_64-unknown-linux-musl -p auro-cli --test perf_vs_aria2
-- --ignored --nocapture`. Huit passages l'un après l'autre, dans l'ordre 0.1, 3, 3, 0.1,
deux fois (dérive de la machine annulée).

Processus d'auro et vidage, auro / aria2 (porte), puis cœur à 1 Gbit/s du processus d'auro,
moyennes des passages (0.1 : 4 passages ; 3 : 3 passages, le septième écarté, voir plus bas) :

| Scénario | mimalloc 0.1 (C 3.3.2) | mimalloc 3 (C 3.7.3) |
| --- | --- | --- |
| local, auro -c 4 | 1,08 ; 24,1 % | 1,08 ; 27,4 % |
| local HTTPS, auro -c 4 | 1,11 ; 42,3 % | 1,04 ; 40,6 % |
| local bridé, auro -c 16 | 0,99 ; 25,2 % | 0,96 ; 24,6 % |
| local bridé, auro (automatique) | 1,02 ; 26,1 % | 1,02 ; 26,0 % |
| HTTPS bridé, auro -c 16 | 1,06 ; 52,8 % | 1,07 ; 50,4 % |
| HTTPS bridé, auro (automatique) | 1,05 ; 51,9 % | 1,05 ; 49,0 % |
| moyenne des rapports | 1,05 | 1,04 |

Débits d'auro égaux d'une version à l'autre (168 à 211 Mio/s sans bridage, 107 à 110 à 16
connexions bridées, 70 à 72 en automatique).

**Lecture :**
- mimalloc 3 ne recule pas : moyenne des rapports 1,04 contre 1,05 (1,01 contre 1,05 avec
  les huit passages). En HTTPS à 16 connexions bridées, le scénario qui avait fait choisir
  mimalloc le 2026-12-05, le cœur passe de 52,8 à 50,4 % (et de 51,9 à 49,0 % en
  automatique). mimalloc 3 est donc retenu.
- Sans bridage en clair, le cœur d'auro monte de 24,1 à 27,4 % ; celui d'aria2 aussi dans les
  mêmes passages (22,3 à 25,4 %), et le rapport ne bouge pas (1,08) : la machine, pas
  l'allocateur.
- Bruit : d'un passage à l'autre, un même rapport varie de ±0,1, et aria2 seul de 19 à 30 %
  d'un cœur sur le même scénario. Le septième passage (mimalloc 3) a été troublé : aria2 y
  tombe aussi à 58 Mio/s sur les scénarios bridés (70 à 79 ailleurs, débit fixé par le
  bridage), d'où son retrait des moyennes.
- Les portes « ⚠ » du tableau du banc (rapports un peu au-dessus de 1,0) touchent les deux
  versions de la même façon ; sous WSL, à cette échelle, elles restent dans le bruit, comme
  le 2026-12-05.
- Archive refaite par `packaging/linux/archive.sh` : `aurod` et `auro` toujours statiques
  (aucune bibliothèque `NEEDED`), lancés.
