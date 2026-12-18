# Android

The Android application holds the same engine as the desktop version: HTTP(S), FTP(S), SFTP
and torrent downloads, with the same safe resume. Site videos (yt-dlp) are not available
there.

## Adding

- **Add**, then the address: `https://…`, `ftp://…`, `sftp://…` or a magnet link.
- **Share** a link from another application (browser, messaging), or **open** a magnet link
  or a `.torrent` file with AuroDownloader: it is added directly.
- An address already downloaded (in the library) is not added straight away: the application
  shows the file found and asks "Download anyway?" (**Download** or **Cancel**). A download
  that finds, before starting, a file with the same name and size in the library stops
  "already in the library": **Resume** downloads it anyway.

Files go to `Download/AuroDownloader`, where other applications see them, or to the folder
chosen in the Settings. **Change folder…**, in the add dialog, chooses another one for that
download only.

## The list and the details

Tap a download for its details: status, size, speed, time left, checksum; Pause, Resume, Retry,
Cancel the download, Remove from the list, Open; for a torrent, the choice of its files; for an
unknown SFTP server, its key fingerprint and "Accept the key…".

## Library

The **Library** tab, at the bottom of the screen, shows finished downloads, even those removed
from the list, most recent first, like the [library](07-organising.md#library) of the desktop
version.

- **Search**: the same [syntax](07-organising.md#search-syntax) as on the desktop (`site:`,
  `ext:`, `type:`, `since:30d`, `duplicate`…); the **?** button recalls the essentials.
- **Type** chips (Videos, Music, Documents, Archives, Images, Programs) and **Period** chips
  (7 days, 30 days, 1 year): one of each at most, with the search.
- An entry says "Missing" if its file was moved or deleted, "Suspect" if the antivirus judged
  it so, "Failed" or "Cancelled".
- Tap an entry for its **Entry** screen: size, date, site, address, source page, location,
  SHA-256, antivirus scan, tags and note; then **Open**, **Share** (never a suspect file),
  **Open the source page**, **Copy the address**, **Tags and note**, **Download again** (not a
  video or a site copy), **Delete the file** (after confirmation; the entry stays, "Missing";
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
- under each archive file received from a torrent.

The list shows 10,000 entries at most, without sorting or filter. A file saved in a folder
chosen with the system picker is read if it is on the device (internal storage, SD card); on
online storage (Drive, Nextcloud…), the screen says so and nothing is downloaded again.

## In the background

A download goes on when the application is closed: a notification shows the progress, with
"Pause all". Android may ask to allow notifications on the first download.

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
- **BitTorrent**: seeding after downloading, upload limit. Nothing is seeded on a metered
  connection.

To go through a VPN, use Android's: it applies to the whole application.
