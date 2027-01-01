# Browser extension

The extension hands the browser's downloads, magnet links and the page's video to
AuroDownloader. It works with Firefox (128 and later), Chrome (121 and later) and Edge, with the
desktop application installed (it goes through its relay, `auro-relay`).

## Installing

The extension is neither in the Chrome store nor in the Firefox catalogue. The desktop
application installs it with itself, in the `extensions` folder of its installation, and updates that folder with itself. Options,
General, "Open the extensions folder" opens that folder (on Windows, by default
`%LOCALAPPDATA%\AuroDownloader\extensions`; `.deb` package:
`/usr/lib/AuroDownloader/extensions`). Its `README.txt` file sums up what follows. The
extension is also published on its own, on the [Releases](https://github.com/auriciel21/AuroDownloader/releases) page, in
`AuroDownloader_<version>_extension.zip`.

The simplest way: Options, General, **Browsers**. For Firefox, "Install the extension" opens
Firefox, which asks for your consent; then allow access to all sites (see below). For Edge,
"Install the extension" opens the extension's page in the Edge store: click "Get"; Edge then
updates it by itself. The page is not found until Microsoft has accepted the extension: use
"Install by hand" in that case. For Chrome, "Install by hand" opens the folder and recalls the
steps. Nothing is installed in a
browser without your consent. If the signed extension is missing, or if Firefox is a Snap
package (Ubuntu's), which cannot see that folder, Firefox is also done by hand.

- **Chrome**: `chrome://extensions`, "Developer mode", "Load unpacked", `AuroDownloader`
  folder inside the `extensions` folder. After an application update, "Reload" under the
  extension, or restart Chrome.
- **Edge**, by hand: `edge://extensions`, "Developer mode", "Load unpacked", same folder. Edge reports
  a warning about `background.scripts` (for Firefox): it has no effect. If you later install the
  extension from the store, remove this one: together, they would each take the downloads.
- **Firefox**:
  - if the `extensions` folder holds `AuroDownloader-firefox.xpi`, the extension signed by
    Mozilla: `about:addons`, gear icon, "Install Add-on From File…", then this file. It stays
    installed, and Firefox updates it by itself from version 0.6.0 on (an older version
    needs this file to be installed one last time);
  - otherwise: `about:debugging#/runtime/this-firefox`, "Load Temporary Add-on…", file
    `AuroDownloader/manifest.json` inside the `extensions` folder, to load again at each
    Firefox start.

  Then, in `about:addons`, AuroDownloader, Permissions: allow access to all sites, otherwise
  cookies cannot be read.

On Linux, the relay is registered with the browsers only by the `.deb` package, not by the
AppImage.

If IDM or another download manager is installed, disable its extension: otherwise it takes the
downloads before AuroDownloader.

## What it does

- **Downloads**: those over 1 MiB (adjustable), of any type (adjustable too), go to
  AuroDownloader. The browser keeps its own until AuroDownloader has accepted it; the icon
  shows "✓" or "!".
- **Click with Alt**: leaves that download, or that magnet link, to the browser.
- **Browser sites**: downloads from Mozilla's sites (add-ons, accounts, support) and from the
  Chrome and Edge stores always stay with the browser, which alone holds your session there.
- **Magnet links**: a click hands them to AuroDownloader (option on by default). Downloaded
  `.torrent` files become torrents.
- **Context menu**: "Download with AuroDownloader" on a link, an image, a video or a sound;
  "Download this page's video with AuroDownloader" (best quality).
- **Archive contents**: "View archive contents" in the context menu of a link whose name ends
  with an archive extension (`.zip`, `.7z`, `.rar`, `.tar.gz`…) opens, in a new tab, the list of
  the files it holds, before downloading it, like the application's [Archive
  contents](03-downloads.md#archive-contents) box: warnings, sorting, filter, 500 rows then "Show
  more". The list stops at 2,000 entries ("List cut", with the total number). **Download with
  AuroDownloader** then hands the file over, with the page's cookies if that setting is ticked.
  A format or a server that does not allow this reading gives "The contents will be visible
  after the download". In private browsing, Firefox opens the list in the private window;
  Chrome and Edge do not open it (it would go to an ordinary window) and say so in a message.
- **Links of the page**: "Analyse the links of this page with AuroDownloader" (right-click on
  the page), "Analyse the links of the selection with AuroDownloader" (right-click on selected
  text, beside its links: a right-click on a link gives the link's menu), the **Links of this
  page** button in the icon window, or the Alt+Shift+L shortcut send the links of the page as
  you see it (built by JavaScript, frames included), or of the selection only,
  to AuroDownloader's "Analyse links" box, which opens if it is closed (see
  [Links of a page open in the browser](06-links.md#links-of-a-page-open-in-the-browser)).
  Files added from there go with the page as their origin and the browser's identification,
  never with its cookies. The icon shows "✓" when AuroDownloader has received the links, "!"
  otherwise: a page the extension cannot read (browser pages, extension store, PDF shown by
  the browser), no link, or AuroDownloader not found (the links then wait ten minutes for it:
  open it). A page that is too large is only partly read, and AuroDownloader says so. A send from a
  private browsing window is recorded nowhere in the extension. The
  shortcut can be changed in the browser's shortcut settings (`chrome://extensions/shortcuts`,
  `edge://extensions/shortcuts`, or Firefox's add-ons "Manage Extension Shortcuts").
- **Icon window**: the page's video, with the choice of quality, audio only and subtitles,
  then "Download". A playlist page is only named, with the number of its videos: its videos are
  chosen in the application, "Video" button (see [Playlists](05-video.md#playlists)).
- **Spotted videos**: when a tab plays a video (HLS or DASH list, video or audio file of at
  least 1 MiB), the icon shows how many, and its window lists them under "Videos spotted in
  this tab". **Choose** describes the video and offers its qualities, the best one ticked;
  **Analyse the page** describes the whole page instead, as before. The video goes with the
  page's cookies and address if that setting is ticked: a video from a site where you are
  signed in (a course site, for instance) downloads the way the browser plays it. Nothing is
  added to the pages.
- **Protected videos**: a protected video (DRM or encrypted stream) is never downloaded; the
  icon window says so.
- **Already downloaded**: a file already in the [library](07-organising.md#library) is
  downloaded neither by AuroDownloader nor by the browser; the icon shows "=", and the icon
  window lists it under "Already downloaded" with **Download anyway** and **Forget**. The same
  goes for a video (icon window or context menu): it is listed there under its title, and
  **Download anyway** keeps the quality and subtitles chosen.
- **Private browsing**: what leaves a private window (download handed over, magnet link,
  `.torrent`, video, context menu) leaves nothing on disk. The settings do not show it as
  "Last sent": only the icon tells the outcome. A file already downloaded is kept in memory:
  it appears under "Already downloaded" only in the icon window of a private window, and it
  is forgotten when the last private window closes.

The [Privacy](https://github.com/auriciel21/AuroDownloader/blob/main/docs/PRIVACY.md) page, also opened from the
extension's settings, tells what it reads, whom it hands it to (the application, on your
computer) and what it keeps.

## Settings

Icon window, "Settings":

- Hand downloads to AuroDownloader, only from a given size;
- **File types handed over**: "All types" (the default), "Only the chosen types" or "All but
  the chosen types". The chosen types are categories (Archives, Documents, Images, Music,
  Programs, Videos) and, in "Other extensions", extensions typed by hand (`dmg, apk, tar.gz`).
  The type is read from the file name, otherwise from the one the server announces; a file of
  an unknown type stays in the browser with "Only", and goes to AuroDownloader with "All
  but". `.torrent` files, magnet links and the context menu are not affected;
- Excluded sites (one per line; their subdomains too);
- In private browsing too (downloads and magnet links of private windows);
- **Send the page's cookies and address**: for downloads that require signing in;
  AuroDownloader keeps the cookies in the system vault. The page is also used to
  [refresh an expired link](03-downloads.md#moving-renaming-refreshing-downloading-again); it is not sent from a private window;
- Hand magnet links to AuroDownloader;
- **Spot the videos played in tabs** (on by default): the number of videos spotted on the
  icon, and their list in its window;
- **Link with AuroDownloader**, "Check": "Relay found" if all is well.
