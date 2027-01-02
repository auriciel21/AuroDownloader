# Android

The Android application holds the same engine as the desktop version: HTTP(S), FTP(S), SFTP
and torrent downloads, with the same safe resume. Site videos (yt-dlp) are not available
there.

## Adding

- **Add**, then the address: `https://…`, `ftp://…`, `sftp://…` or a magnet link.
- **Share** a link from another application (browser, messaging), or **open** a magnet link
  or a `.torrent` file with AuroDownloader: it is added directly.
- A **Metalink** (`.meta4` or `.metalink`), by its address (typed or shared), or chosen with
  **Choose a .torrent or Metalink file…**: the application shows the files it describes, to
  tick, then **Add**. Those already downloaded are marked and unticked; those that cannot be
  downloaded are shown with the reason. Some file managers also offer
  AuroDownloader to open or share a Metalink, others do not.
- **Analyze links…**, in the add dialog, or the **Analyze links** entry of Android's Share
  menu: instead of adding the address, the application reads that page and shows its file
  links, with their size. Filter by type or name, tick, choose the folder, then **Add**. Only
  the links shown and ticked are added; those already downloaded are marked and unticked. The
  page is read without running its JavaScript, and the pages it links to are not explored: for
  a whole site, see the **Projects** tab.
- An address already downloaded (in the library) is not added straight away: the application
  shows the file found and asks "Download anyway?" (**Download** or **Cancel**). A download
  that finds, before starting, a file with the same name and size in the library stops
  "already in the library": **Resume** downloads it anyway.

Files go to `Download/AuroDownloader`, where other applications see them, or to the folder
chosen in the Settings. **Change folder…**, in the add dialog, chooses another one for that
download only.

## The list and the details

Tap a download for its details: status, size, speed, time left, checksum; Pause, Resume, Retry,
Cancel the download, Remove from the list, Open; for an HTTP(S) file not yet finished,
**Add a mirror…** (another address of the same file) and, once there are several, its **Sources**
and their state; for a torrent, the choice of its files; for an
unknown SFTP server, its key fingerprint and "Accept the key…".

For a finished download, its details also show its tags and note, with **Tags and note** to change
them, and **Look up on VirusTotal**.

## Library

The **Library** tab, at the bottom of the screen, shows finished downloads, even those removed
from the list, most recent first, like the [library](07-organising.md#library) of the desktop
version.

- **Search**: the same [syntax](07-organising.md#search-syntax) as on the desktop (`site:`,
  `ext:`, `type:`, `file:`, `since:30d`, `duplicate`…); the **?** button recalls the essentials.
  A torrent found by one of its files says so under its name ("Contains: manual.pdf and 3
  more"); its entry shows the first ones.
- **Type** chips (Videos, Music, Documents, Archives, Images, Programs) and **Period** chips
  (7 days, 30 days, 1 year): one of each at most, with the search.
- An entry says "Missing" if its file was moved or deleted, "Suspect" if the antivirus judged
  it so, "Failed" or "Cancelled".
- Tap an entry for its **Entry** screen: size, date, site, address, source page, location,
  SHA-256, antivirus scan, tags and note; then **Open**, **Share** (never a suspect file),
  **Open the source page**, **Copy the address**, **Tags and note**, **Look up on VirusTotal**, **View contents** and
  **Extract…** (archive present), **Download again** (not a video or a site copy), **Delete the file** (after confirmation; the entry stays, "Missing";
  refused while the download is in progress or seeding) and **Remove from the library** (after
  confirmation; the file stays).
- **Statistics**: number, volume and average speed, in total then by month, type and site,
  according to the search and the chips.

"Locate it" only exists on the desktop and in the command line.

## Archive contents

**View contents** shows the files of an archive (`.zip`, `.7z`, `.rar`, `.tar.gz`…) without
extracting it, like the desktop version's [Archive contents](03-downloads.md#archive-contents)
box: format, number of entries, sizes, warnings (programs, dangerous paths, decompression bomb,
password-protected files), then each entry with its size, date and marks. The button is:

- in the add dialog, for a single address typed, before downloading it (ZIP and 7z from a
  server that allows reading in pieces; otherwise "The contents will be visible after the
  download"); the back arrow brings the dialog back, with its address;
- in the details of a finished download whose name has an archive extension;
- under each archive file received from a torrent;
- in the card of a library entry whose file is there.

The list shows 10,000 entries at most, without sorting or filter. A file saved in a folder
chosen with the system picker is read if it is on the device (internal storage, SD card); on
online storage (Drive, Nextcloud…), the screen says so and nothing is downloaded again.

## Extracting an archive

**Extract…** is next to **View contents** (except for a RAR, which can be read but not
extracted), and in the contents screen. The **Extract the archive** screen works like the
desktop version's [Extracting an archive](03-downloads.md#extracting-an-archive) box: it first reads
the list and shows its warnings, then

- **Archive password**, when files or the list are protected: left empty, protected files are
  skipped; never saved; a wrong password is said under the field, and nothing is extracted;
- **Extract anyway**, when a decompression bomb is flagged;
- **Delete the archive afterwards** (unticked at first; never for a file of a torrent): the
  deletion is permanent, as Android has no recycle bin, and only happens after a complete
  extraction: the archive stays, and the screen says so, if entries were not extracted or if it
  changed in the meantime. The task and the library then mark the archive as missing.

**Extract** starts the extraction (two at a time, the next ones wait) into a new folder next to
the archive, named after it (numbered if the name is taken): nothing is replaced. The screen
shows the progress and **Cancel the extraction**; leaving it does not stop it, and it goes on
with the app closed, under the notification. At the end: the folder, the number of files and
folders, and what was skipped or renamed. An archive saved in a folder chosen with the picker
(SD card…) is first extracted inside AuroDownloader, then copied next to it, each file read
back; "copying into the archive's folder" shows meanwhile, and nothing appears under the final
name before the end. On online storage, the extraction is refused. Files extracted into an
ordinary folder show up in the other apps (Files, Gallery). **Last extraction**, in the details
and the card, recalls the last one, its date and its result.

## Projects

The **Projects** tab, at the bottom of the screen, shows the desktop version's
[projects](06-links.md#projects-saved-and-scheduled-explorations) and
[feeds](06-links.md#rss-atom-and-podcast-feeds): those created here, and those brought by
**Import settings…**. Each line gives its kind, its schedule, its last and next run. Tap it to
**Run now**, **Pause** (or **Resume**), **Edit…** or **Delete…**; the files already downloaded
stay.

**New project** creates one of two kinds:

- **Files of a page**: the **Address of the page**, the **File types** (chips) or **Other
  extensions**, the **Depth** (1: the page's links only; up to 5: the linked pages of the same
  site, then theirs) and **New files only**, to watch a page;
- **RSS or Atom feed**: the address of the feed (or of a page that announces it), the file
  types to take, and the **Items taken at the first run**.

The **Schedule** is **By hand**, **At a set time** (time and days; no day: only once) or **At an
interval** (from 15 minutes to 7 days). Android does not wake the application up: a project
runs while it runs with the network, open or during a download, only once even if it missed
several runs. A new project goes into the downloads folder, in a subfolder named after it (in
`Download/AuroDownloader` if that folder is on an SD card or online). A full copy of a site,
made on the desktop, runs, pauses and is deleted here; it is edited on the desktop. A video
subscription runs only from the desktop.

## In the background

A download goes on when the application is closed: a notification shows the progress, with
"Pause all". So does an archive extraction, until it ends. Android may ask to allow notifications on the first download.

## New version

When you open the application, it checks on GitHub, once a day at most, whether a newer version
exists (from 0.6.0 on). A banner announces it at the top of the downloads: **Later** hides it
until the next version, **View** shows what is new. Then:

1. **Download**: the new version arrives like an ordinary download (resuming, "Wi-Fi only"), and
   its checksum is verified.
2. **Allow…**, the first time: Android asks you to let AuroDownloader install applications. Turn
   that setting on, then come back to the application.
3. **Install**: Android asks for your consent. The application closes during the installation;
   open it again, and the running downloads resume.

Your downloads, settings and library stay. Android refuses a version that is not signed with the
same key. Some antivirus programs report that an application can install another one: here, only
itself. **Open the version's page** always lets you take the APK by hand.

In the **Settings**, **Look for new versions** turns this check off, and **Look now** runs it.

## Settings

- **Download folder** (`Download/AuroDownloader` at first): **Change folder…** opens
  Android's folder picker, **Back to the default folder** restores it. Under `Download` or
  `Documents`, AuroDownloader writes straight into the folder. Elsewhere (SD card, Nextcloud,
  Google Drive…), it first downloads into its own folder, then copies the file at the end:
  the row says "Copying to …" during the copy, and the download is finished only once
  copied. On the device's memory, an SD card or a USB drive, the copy is then read back and
  compared with the downloaded file: a faulty card gives a failure rather than a damaged
  file. If the copy fails (card removed, access withdrawn, no space left, copy read back
  different), the file stays with AuroDownloader, and **Retry** only redoes the copy. Torrents do not go to such a
  folder: they go to `Download/AuroDownloader`, and the application says so. Downloads
  already added keep their folder.
- **Global speed limit**.
- **Look for the checksum next to the file**, **Reserve each file's space from the start**.
- **Wi-Fi only**: downloads only over Wi-Fi (or Ethernet), never over mobile data. A metered
  Wi-Fi, such as a phone hotspot, counts as Wi-Fi.
- **Resume after the device restarts**: unfinished downloads resume, or a notification offers
  to resume them (Android 14 and later).
- **BitTorrent**: seeding after downloading, seeding duration, upload limit. Nothing is seeded on
  a metered connection.

To go through a VPN, use Android's: it applies to the whole application.

### Accounts and settings

At the bottom of **Settings**, the **Accounts and settings** section opens five screens.

- **Site logins**: a name and a password for a site that asks for one (HTTP, FTP, SFTP). **Add
  a login** opens the dialog: **Site** (`example.org` also covers its subdomains;
  `https://example.org/folder` only that folder), **User name**, **Password**. For SFTP,
  **Choose a private key…** copies a key into the application, which keeps it to itself; the
  password then becomes the key's passphrase. **FTP: allow without encryption** is only useful
  for an FTP server without TLS: the password travels in clear text. Passwords are kept in the
  application's vault and never shown; a line marked "password to enter" waits for it to be
  entered again. Tap a line to change it or **Remove this login…**.
- **Saved SSH keys**: the keys of the SFTP servers you accepted. **Remove** forgets a key: it
  will be shown again at the next connection, to accept in the download's details.
- **Notifications**: tell an ntfy or Gotify service, or a web address (webhook), when a download
  finishes, fails, when a feed has new items… (see the desktop
  version's [notifications](08-options.md#notifications)). **Add a
  destination**, then the service, the address, the token (kept in the vault), the events, the
  language, **Discreet** (numbers only). **Try** sends a test message. On Android, messages go
  out while the application runs with the network.
- **VirusTotal key**: the key of your (free) account on virustotal.com, kept in the vault and never
  shown. **Look up on VirusTotal**, in the details of a finished download and in its entry, then
  asks what its antivirus engines think: only the file's SHA-256 hash is sent, never the file or
  its name. **Open the report** shows the page in the browser. **Remove the key** erases it.
- **Export and import settings**: **Export settings…** writes a file, where you choose in
  Android's picker, without any password, token or key. **Import settings…** reads a file
  exported here or by the desktop application, and first shows **What will change**, group by
  group, with the values (the address of a proxy or a notification, for example): read them if
  the file comes from elsewhere. **Import** applies what is ticked, adding and replacing, never deleting. On Android,
  filing rules and the antivirus are not imported, and each project goes into the downloads
  folder, in a subfolder named after it; a notification destination arrives disabled and a
  scheduled project arrives paused. The secrets to provide are listed under **To enter after
  the import**: **Enter…** opens the login or notification dialog.

If **Passwords unavailable** shows in this section, Android did not return the key that
protects the passwords and tokens. Nothing is erased, but they are not used this time: close
the application and open it again, or restart the device. If the message comes back at every
start, **Start with an empty vault…** creates a new vault at the next start; the passwords and
tokens then have to be entered again.

The last line, **About**, gives the application's version and the engine's.
