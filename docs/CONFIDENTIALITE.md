# Confidentialité de l'extension AuroDownloader

Valable pour l'extension de navigateur AuroDownloader (Edge, Chrome, Firefox), à partir de la
version 0.6.0. Dernière mise à jour : 31 décembre 2026. [English version](PRIVACY.md)

**En bref : ni l'extension ni son auteur ne reçoivent vos données. L'extension transmet ce qu'il
faut pour un téléchargement à l'application AuroDownloader, installée sur votre ordinateur, et à
elle seule. Aucune télémétrie, aucune publicité, aucune vente de données.**

## Ce que l'extension lit, et pourquoi

| Donnée | Quand | Pourquoi |
| --- | --- | --- |
| Adresse, nom, taille et type d'un téléchargement | Quand le navigateur commence un téléchargement | Décider, selon vos réglages, s'il va à l'application |
| Cookies du site du fichier, adresse de la page d'origine, identification du navigateur (`User-Agent`) | Quand un téléchargement, une vidéo ou le contenu d'une archive est demandé à l'application | Télécharger ce qui demande d'être connecté ; retrouver un lien expiré. Réglage « Transmettre les cookies et la page d'origine » |
| Adresse et titre de l'onglet | Quand vous ouvrez la fenêtre de l'icône ou choisissez un menu de l'extension | Décrire la vidéo de la page |
| Adresses des vidéos lues dans les onglets | Pendant la lecture | Les proposer dans la fenêtre de l'icône. Réglage « Repérer les vidéos lues dans les onglets » |
| Contenu de la page ouverte ou de la sélection | Seulement quand vous demandez « Liens de cette page » ou « Analyser les liens… » | En tirer les liens. Jamais avec vos cookies |
| Clic sur un lien magnet ; touche Alt enfoncée pendant un clic | Au moment du clic | Confier le lien à l'application ; laisser un téléchargement au navigateur |

L'extension ne lit pas ce que vous tapez dans les pages, ni l'historique du navigateur.

## Où vont ces données

- **À l'application AuroDownloader, sur le même ordinateur**, par la messagerie native du
  navigateur. Rien n'est envoyé à l'auteur ni à un serveur du projet : il n'y en a pas.
- **Au site du téléchargement** : l'application lui demande le fichier avec ces cookies et ces
  en-têtes, comme le navigateur l'aurait fait. Un fichier `.torrent` est demandé à son site par
  l'extension elle-même.

## Ce qui est gardé

- **Dans l'extension** : vos réglages (dont les sites exclus) ; l'adresse et le résultat du
  dernier envoi ; les dix dernières adresses déjà téléchargées, jusqu'à ce que vous les
  oubliiez ou les téléchargiez. Les vidéos repérées et les archives ouvertes ne sont qu'en
  mémoire. Les cookies n'y sont jamais gardés.
- **Synchronisation du navigateur** : si vous l'avez activée, il peut recopier les réglages de
  l'extension entre vos appareils, par votre compte Microsoft, Google ou Mozilla.
- **Dans l'application** : les cookies vont dans le coffre du système, le temps du
  téléchargement. L'adresse du fichier et sa page d'origine restent dans la liste et la
  bibliothèque des téléchargements, que vous pouvez effacer ou désactiver.
- **Fenêtre privée** : l'extension ne note rien sur le disque. Un fichier confié à
  l'application apparaît toutefois dans la liste et la bibliothèque de l'application.

Retirer l'extension efface ce qu'elle garde. Les données de l'application s'effacent dans
l'application, ou à sa désinstallation si vous le demandez.

## Mises à jour

Le navigateur cherche lui-même les nouvelles versions de l'extension : Edge et Chrome dans leur
boutique, Firefox sur GitHub. Ces services voient alors votre adresse IP, selon leurs propres
règles.

## Questions et changements

L'extension est libre : son code est
[public](https://github.com/auriciel21/AuroDownloader/tree/main/extension). Questions :
[tickets du projet](https://github.com/auriciel21/AuroDownloader/issues), qui sont publics : n'y
mettez aucune donnée personnelle. Tout changement de cette page se voit dans l'historique du
dépôt.
