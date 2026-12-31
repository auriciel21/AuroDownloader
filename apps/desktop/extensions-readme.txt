AuroDownloader : extension de navigateur
=========================================

Ce dossier est installé avec AuroDownloader et se met à jour avec lui : laissez-le à sa
place. Le guide d'AuroDownloader (touche F1, « Extension de navigateur ») en dit plus.

Chrome et Edge
  1. Ouvrez chrome://extensions (Edge : edge://extensions).
  2. Activez le « Mode développeur ».
  3. « Charger l'extension non empaquetée » (Edge : « Charger l'élément décompressé »),
     puis choisissez le dossier « AuroDownloader » qui est ici.
  Après une mise à jour d'AuroDownloader : « Recharger » sous l'extension, ou redémarrez
  le navigateur.

Firefox
  - Avec le fichier AuroDownloader-firefox.xpi (extension signée par Mozilla) :
    about:addons, roue dentée, « Installer un module depuis un fichier… », puis ce
    fichier. Firefox la met ensuite à jour de lui-même (à partir de la version 0.6.0 de
    l'extension).
  - Sans ce fichier : about:debugging#/runtime/this-firefox, « Charger un module
    complémentaire temporaire… », fichier AuroDownloader/manifest.json. Firefox l'oublie
    à chaque fermeture.
  Puis, dans about:addons, AuroDownloader, Permissions : autorisez l'accès à tous les
  sites, sans quoi les cookies ne peuvent pas être lus.


AuroDownloader: browser extension
=================================

This folder is installed with AuroDownloader and updated with it: leave it where it is.
The AuroDownloader guide (F1 key, "Browser extension") tells more.

Chrome and Edge
  1. Open chrome://extensions (Edge: edge://extensions).
  2. Turn on "Developer mode".
  3. "Load unpacked", then choose the "AuroDownloader" folder found here.
  After an AuroDownloader update: "Reload" under the extension, or restart the browser.

Firefox
  - With the file AuroDownloader-firefox.xpi (extension signed by Mozilla):
    about:addons, gear icon, "Install Add-on From File…", then this file. Firefox
    then updates it by itself (from version 0.6.0 of the extension).
  - Without this file: about:debugging#/runtime/this-firefox, "Load Temporary Add-on…",
    file AuroDownloader/manifest.json. Firefox forgets it each time it closes.
  Then, in about:addons, AuroDownloader, Permissions: allow access to all sites, or the
  cookies cannot be read.
