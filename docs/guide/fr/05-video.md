# Vidéos

Sous Windows et Linux, AuroDownloader télécharge la vidéo d'une page web, par deux programmes
libres : **yt-dlp** (qui lit la page) et **ffmpeg** (qui assemble l'image et le son). Il ne
télécharge pas les vidéos protégées (DRM ou flux chiffré).

## Installer les outils

La première fois, la boîte « Ajouter une vidéo » (bouton « Vidéo ») propose « Installer yt-dlp
et ffmpeg » : ils sont téléchargés depuis leurs publications officielles, leur empreinte ou
leur signature est vérifiée, et ils occupent près de 400 Mo. Rien n'est installé sans ce clic.

yt-dlp se met à jour lui-même, au plus une fois par jour (Options, Vidéo, « Mettre à jour
yt-dlp de lui-même »), car les sites changent souvent.

## Télécharger une vidéo

1. « Vidéo », collez l'adresse dans « Adresse de la page de la vidéo », puis « Analyser ».
   Les sites sans DRM conviennent : PeerTube, Wikimedia Commons, Internet Archive… La page est
   lue par yt-dlp.
2. AuroDownloader montre le titre, la durée, le site et les qualités disponibles, avec leur
   taille estimée. Choisissez la **Qualité**, ou dépliez « Tous les formats » pour un choix
   précis : chaque format avec son Contenu (image, son, ou les deux), son Image (définition),
   sa Taille et son Protocole. Choisissez aussi le **Conteneur** (« Automatique » par
   défaut).
3. **Sous-titres** : cochez les langues voulues ; ils sont gardés à côté de la vidéo, au
   format du site. Une langue manquante est signalée à la fin.
4. « Enregistrer dans » et, si besoin, un « Sous-dossier », créé dans le dossier choisi.
5. « Démarrer » ou « Télécharger plus tard ».

La vidéo passe par les mêmes files, limites de débit et plages horaires que les autres
téléchargements, et reprend de même après une coupure.

**Déjà téléchargée** : si la vidéo est déjà dans la
[bibliothèque](07-organisation.md#bibliothèque), une note le dit sous l'adresse, avec la date
et l'emplacement du fichier. Les boutons restent utilisables : « Démarrer » la télécharge de
nouveau.

## Listes de lecture

L'adresse d'une liste de lecture (une playlist PeerTube, par exemple) montre ses vidéos au lieu
d'une seule : la « Liste de lecture », le « Site » et le « Dossier de la liste », sous-dossier
créé à son nom dans le dossier choisi. Au plus 200 vidéos sont proposées ; au-delà, « Liste
coupée » le dit.

1. **Qualité** : « La meilleure », « 1080 lignes au plus », « 720 lignes au plus », « 480
   lignes au plus » ou « Son seul », la même pour toute la liste.
2. **Sous-titres (facultatif)** : les langues voulues, séparées par des virgules (`fr, en`) ;
   ils sont gardés à côté de chaque vidéo. Et le **Conteneur**, comme pour une vidéo seule.
3. **Vidéos à télécharger** : chaque vidéo a son rang et son titre (« 01 Titre — durée »), qui
   nommeront le fichier. Celles déjà dans la bibliothèque sont marquées « Déjà téléchargé » et
   décochées ; « Tout cocher » les laisse décochées. Cochée à la main, une telle vidéo est
   téléchargée de nouveau.
4. « Démarrer » ou « Télécharger plus tard ».

Si une vidéo est refusée, la boîte reste ouverte : les vidéos ajoutées y sont marquées
« Ajoutée », les refusées restent cochées.

yt-dlp, qui lit les listes, ne reconnaît celles de PeerTube que sur les instances qu'il
connaît : sur une autre, la liste est refusée, et ses vidéos s'ajoutent une à une.

Depuis le navigateur, l'[extension](09-extension.md) fait la même chose en un clic. Elle
repère aussi les vidéos que lit un onglet, et les confie avec les cookies de la page : une
vidéo d'un site où l'on est connecté se télécharge alors comme le navigateur la lit.
