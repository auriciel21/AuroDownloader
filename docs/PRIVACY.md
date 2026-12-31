# AuroDownloader extension privacy policy

Applies to the AuroDownloader browser extension (Edge, Chrome, Firefox), from version 0.6.0 on.
Last updated: December 31, 2026. [Version française](CONFIDENTIALITE.md)

**In short: neither the extension nor its author receives your data. The extension hands what a
download needs to the AuroDownloader application installed on your computer, and to it alone. No
telemetry, no advertising, no sale of data.**

## What the extension reads, and why

| Data | When | Why |
| --- | --- | --- |
| Address, name, size and type of a download | When the browser starts a download | To decide, from your settings, whether it goes to the application |
| Cookies of the file's site, address of the page it came from, browser identification (`User-Agent`) | When a download, a video or the contents of an archive is requested from the application | To download what requires signing in; to find a fresh link when one expires. Setting "Send the page's cookies and address" |
| Address and title of the tab | When you open the icon window or choose one of the extension's menus | To describe the video on the page |
| Addresses of the videos played in tabs | While they play | To offer them in the icon window. Setting "Spot the videos played in tabs" |
| Content of the open page, or of the selection | Only when you ask for "Links of this page" or "Analyse the links…" | To extract its links. Never with your cookies |
| Click on a magnet link; Alt key held during a click | At the time of the click | To hand the link to the application; to leave a download to the browser |

The extension does not read what you type in pages, nor the browser's history.

## Where the data goes

- **To the AuroDownloader application, on the same computer**, through the browser's native
  messaging. Nothing is sent to the author or to a server of the project: there is none.
- **To the site of the download**: the application requests the file with these cookies and
  headers, as the browser would have done. A `.torrent` file is requested from its site by the
  extension itself.

## What is kept

- **In the extension**: your settings (including the excluded sites); the address and outcome
  of the last item sent; the last ten addresses already downloaded, until you forget or
  download them. Spotted videos and opened archives are only in memory. Cookies are never kept
  there.
- **Browser sync**: if you have turned it on, it may copy the extension's settings between your
  devices, through your Microsoft, Google or Mozilla account.
- **In the application**: cookies go to the system's credential store for the duration of the
  download. The file's address and the page it came from stay in the list and the library of
  downloads, which you can clear or turn off.
- **Private window**: the extension writes nothing to disk. A file handed to the application
  does appear in the application's list and library.

Removing the extension erases what it keeps. The application's data is erased in the
application, or when it is uninstalled if you ask for it.

## Updates

The browser looks for new versions of the extension by itself: Edge and Chrome in their store,
Firefox on GitHub. Those services then see your IP address, under their own policies.

## Questions and changes

The extension is free software: its code is
[public](https://github.com/auriciel21/AuroDownloader/tree/main/extension). Questions: the
project's [issues](https://github.com/auriciel21/AuroDownloader/issues), which are public: do
not post personal data there. Every change to this page shows in the repository's history.
