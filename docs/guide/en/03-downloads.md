# Downloads

## Adding

The "Add downloads" box takes:

- **addresses** `http://`, `https://`, `ftp://`, `ftps://` or `sftp://`, one per line (several
  at once);
- **magnet links** (see [Torrents](04-torrents.md));
- **`.torrent` or Metalink files** ("Choose .torrent or Metalink files…", or dropped on the
  window).

Optional fields:

- **Mirrors**, one per line: other addresses of the same file. Each one is checked (same size,
  same bytes) before use, and the download is spread between them by speed; a failing mirror
  is set aside.
- **Expected checksum**: SHA-256, SHA-1 or MD5 (`sha256:…` or the value alone). The file only
  takes its name once checked; otherwise the download fails with "the file does not match its
  expected checksum" and the file keeps its temporary name.
- **Save to**: the folder ("Browse…" picks another one).
- **Subfolder**: created in the folder above, for example `Music/Album`; handy from the
  [remote interface](11-remote-access.md), which does not choose a folder.

"Start" starts the downloads at once; "Download later" adds them paused. **Show the archive
contents**, with a single address in the field, shows what it holds before downloading it (see
[Archive contents](#archive-contents)).

If the address is refused, the box stays open and says why, with the cursor in the field
concerned.

**Already downloaded**: an address already in the [library](07-organising.md#library) stays in
the field, with the date and location of the file; tick **Download them anyway**, then "Start",
to add it again. A file with the same name and size from another address stops before
downloading, "Paused (already in the library)": its Properties offer **Download it anyway** and
**Show in the library**; "Cancel" removes it.

A page of a file host supported by a [plugin](08-options.md#plugins) is read by that plugin;
"Add these pages as they are, without a plugin" avoids it.

## Statuses

Queued (queue full, or time slot closed), Downloading, Paused, Retrying soon (network or server
outage: AuroDownloader retries by itself), Verifying the checksum, Finishing (the command of a
[rule](07-organising.md#filing-rules) is running), Completed, Failed (the reason is given),
Cancelled, Seeding (torrent), Suspect (the antivirus finds the file dangerous: see
[Antivirus](08-options.md#antivirus)).

Each finished file goes through "Verifying the checksum": AuroDownloader reads it once more to
compute its SHA-256 checksum, kept in the history (and compared with the expected checksum, if
there is one, in the same read). For a large file, this takes a few more seconds at the end.

A full disk pauses the download ("disk full"): it starts again by itself once there is room.

## Properties

Double click on a row, Enter, or "Properties". The box keeps up to date while downloading.

- **At the top**: File, Folder, Address, Source page (where the link came from, through the
  extension or a plugin), Status, Size, Downloaded, Speed, Time left, Added, Finished, then a
  progress bar and a **map** of what has been received, part by part.
- **Connections**: the number of connections of this download (automatic by default:
  AuroDownloader adds some as long as the speed gains from it, removes some if the server is
  overloaded, then tries one more every 30 seconds).
- **Can resume**: whether the server allows resuming where the download stopped; otherwise,
  resuming starts over.
- **Checksum**: the expected one, or the one found next to the file, and whether it was
  checked. **Pieces** (Metalink): how many and how big, and how many were downloaded again
  because they were faulty.
- **Sent to other peers** (torrent): what was shared; the status gives the ratio.
- **Seeded for** (torrent): the active seeding time.
- **SSH server key** (SFTP): the fingerprint of a key not yet known, and "Accept the key…"
  (see below).
- **Segments and connections**: each part in progress (No., Downloaded, State) and the source
  sending it.
- **Sources**: the Main one and each Mirror, with their state (To be checked, Good, Slow, Set
  aside) and their Average speed. "Add a mirror", then "Add": another address of the same
  file, checked before use; a running download restarts with it at once.
- **Torrent files**: Download (box), File, Size, Received, Content; untick what you do not
  want, then "Apply the choice". The list arrives with the torrent's metadata, once it has
  started. The "Content" button of an archive received in full shows what it holds,
  "Extract…" extracts it (never to the recycle bin).
- **Archive contents** (finished archive): "Show the contents", and "Extract…" (see
  [Extracting an archive](#extracting-an-archive)); greyed out, with "File not found on the
  disk.", if the file was moved, deleted or moved to the recycle bin.
- **Last extraction** (archive already extracted, on request or by a
  [rule](07-organising.md#filing-rules)): its date, the path of the result, the number of
  files and what was skipped, the recycle bin, or why it failed or was refused; "Show the
  result in its folder".
- **Tidying by age** (file a rule will tidy, or has tidied): the day and the destination, or why
  it stayed in place; "Keep this file" (see [Tidying by age](07-organising.md#tidying-by-age)).
- **Antivirus scan** (finished file): the verdict (Clean, Suspect and the threat's name, Not
  scanned and why), the antivirus and the time; "Analyse" has it scanned now, "Look up on
  VirusTotal" asks VirusTotal about its checksum (see [Antivirus](08-options.md#antivirus)),
  then "Open the report" shows its page.
- **Maximum speed of this download**, then "Apply": the global limit also applies, the lower
  one wins. For a torrent, a new limit applies when it next resumes.
- **Expected checksum**, then "Save": SHA-256, SHA-1 or MD5; empty to check none. It can be
  changed until the download is finished. After a checksum failure, "Retry" checks the
  received file again, without downloading it again.
- **At the bottom**: "Pause" (or "Resume", "Retry" after a failure, "Stop seeding" for a
  torrent), "Cancel the download", and, once finished, "Open" and "Show in folder". A suspect
  file never opens: the "Suspect file" box says so and offers "Open the folder".

## Archive contents

AuroDownloader shows what an archive holds without extracting or writing anything:

- **before the download**, from its address ("Show the archive contents" button of "Add"):
  ZIP and 7z only, through a few reads of the end of the file. For a RAR, a TAR, a compressed
  file, a server that does not allow reading part of the file or a directory too large, the
  box says "The contents will be visible after the download";
- **after**, for a finished file in `.zip`, `.7z`, `.rar`, `.tar` (`.tar.gz`, `.tgz`,
  `.tar.xz`, `.tar.bz2`, `.tar.zst`…), `.gz`, `.xz`, `.bz2`, `.zst`, `.jar`, `.apk`, `.cbz` or
  `.cbr`: "Archive contents…" in the menu, "Show the contents" in the Properties, the
  "Content" button of each file of a torrent, "Show contents" in the
  [library](07-organising.md#library).

The **Archive contents** box gives the format, the number of entries, the unpacked size and
the size of the archive, then the **warnings**:

- programs or scripts (`.exe`, `.msi`, `.bat`, `.sh`…): only open them if the source is
  trusted;
- paths that would leave the folder on extraction (`../`, absolute path, drive letter) and
  links;
- possible decompression bomb (more than 100 times the size of the archive, a file more than
  1,000 times larger once unpacked) or larger than the free space of the folder;
- files protected by a password, list protected by a password (names unreadable), volume of a
  multi-volume archive (list of this volume only), list cut (10,000 entries at most).

Then the Name, Size, Date table: click a column title to sort (a second time for the reverse
order); **Filter by name** keeps the entries whose path contains the text, ignoring case and
accents; the "program", "dangerous path", "link" and "encrypted" marks follow the name. The
first 500 rows are shown, then **Show more**.

## Extracting an archive

A finished archive is extracted from "Extract the archive…" in the menu, "Extract…" in the
Properties ("Archive contents" section), the "Extract…" button of each archive file of a
torrent, the one in the "Archive contents" box, or "Extract…" in the
[library](07-organising.md#library). Formats: ZIP, 7z, TAR (compressed or not) and a single
compressed file (`.gz`, `.xz`, `.bz2`, `.zst`); a RAR is listed, but not extracted.

The **Extract the archive** box first reads the list and shows its alerts (see above), then:

- the archive is extracted **into a new folder next to it**, named after it (`photos.zip` →
  `photos`, numbered if the name is taken); nothing is ever replaced. A single compressed
  file gives that file (`image.iso.xz` → `image.iso`); an archive whose content is all in one
  folder does not create an extra folder;
- **Archive password**, when files or the list are protected: left empty, protected files
  are skipped (a fully protected archive is refused); wrong, nothing is written and the field
  says so. The password is never saved;
- **Extract anyway**, when a decompression bomb is flagged: without this box, the extraction
  is refused;
- **Move the archive to the recycle bin afterwards**: only after a complete extraction,
  never for a torrent's file (it is being shared) nor from the remote interface; the task and
  the library then mark the file as missing. The archive stays, and the box says why, if
  entries were not extracted (they then exist only in the archive), if it changed after the
  extraction started, or if the recycle bin refuses it (network drive, file too large).

An archive the antivirus found suspicious can be extracted, but the box says so, and
AuroDownloader does not open what comes out of it.

**Extract** starts the extraction (two at a time, the next ones wait, 100 at most; the same
archive is extracted only once at a time), with its progress and
**Cancel the extraction**. It is written into a hidden temporary folder, then takes its name
at once: a canceled extraction, a failed one (damaged archive, not enough space) or one
interrupted by the engine stopping leaves nothing. Closing the box does not stop it. At the
end, the box gives the path, the number of files, what was skipped (dangerous paths, links,
protected files, unsupported compression method), renamed, and the programs; **Open the
folder** shows it. This outcome then stays in "Last extraction" in Properties and in the
library (the latest only). A [rule](07-organising.md#filing-rules) can also extract each
archive when its download ends.

## FTP, FTPS and SFTP

- Unencrypted FTP never sends a password, unless you allow it for that site ("FTP: allow
  without encryption", in the [site logins](08-options.md#site-logins)).
- SFTP: on first contact, AuroDownloader shows the **server key fingerprint**, in the
  Properties ("SSH server key", "Accept the key…", which asks "Accept this server's key?").
  Check it with the server's administrator before accepting it; downloads from that server then resume. A key that changes blocks the
  downloads: it may be an attack.
- Logins: name and password, or an SSH private key, in the site logins. An address like
  `ftp://name:password@server/file` works too: the password is stored in the system vault and
  removed from the address.

## Sites that need an account

A site's login (Basic or Digest) is set in the [site logins](08-options.md#site-logins).
Passwords are kept in the system vault (Windows Credential Manager, Linux keyring), never in
AuroDownloader's database. For a site where you sign in through a page, use the
[extension](09-extension.md), which passes the cookies on.

An address like `https://name:password@site/file` works too for a download: the password is
stored in the system vault and removed from the address. With `http://`, it is refused: the
password would travel in clear over the network. For a mirror, a video, a site copy or a
project, use the site logins.

## Metalink

A `.meta4` or `.metalink` file, or its address, gives each file's addresses and checksum. If it
holds several files, the box lets you tick them. A file already in the library is marked
"Already downloaded" there and unticked; ticked by hand, it is downloaded again. The same goes
for the links of a page read by a plugin. Every faulty piece is downloaded again,
preferably from another source; a source that gives two faulty pieces is set aside.

## Moving, renaming, refreshing, downloading again

- **Move/Rename…**: "File name" and "Folder" ("Browse…"), then "Move"; even to another disk
  (the file is then copied, and the original deleted). Possible for a download that is not
  running, finished or not. A refused name (forbidden character, name already in use) is
  reported, never silently corrected.
- **Refresh address…**: replaces an expired link; the box shows the "Current address", you
  give the "New address", then "Refresh". For a started download, the new address must give
  the same file; what was received is kept.
- **Open the source page** (in "Refresh address", desktop application): the new link comes from
  the browser by itself. The page opens, you start the download again there, the
  [extension](09-extension.md) passes the link on, and the download resumes. A strip at the top
  of the window says until when the link is awaited, 10 minutes at most; "Stop waiting" ends
  it. If the link gives a different file, it is added separately, paused, and AuroDownloader
  asks: "Download it", "Discard it" or "Leave paused". If the source page is not known, paste
  the address. The page opens in your default browser: if the extension is in another one, open
  the page there yourself. Reload a page that is already open first, as its old links have
  expired.
- **Download again…**: starts over. "Replace the file already downloaded" overwrites it;
  otherwise the new one gets another name.

## Where files go

While downloading, the file has a temporary `.part` name; it takes its name at the end. A name
already in use gets a suffix (`file (1).iso`). [Filing rules](07-organising.md#filing-rules)
can choose the folder and the name.
