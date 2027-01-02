# Organising

## Queues

Every download is in a queue. The main queue exists from the start; it runs 3 downloads at a
time, the others wait ("Queued"). Other queues are created from the command line, with their
number of simultaneous downloads and their own speed limit:

```
auro queue create Night --max-active 2 --limit 2M
auro add <address> --queue Night
```

Queues appear under "Queues", in the categories.

## Speed limits

- **Global**: at the bottom of the window, "Global speed limit", or Options, Connection.
- **Of one download**: menu "Limit speed…", or its Properties.
- **Of a queue**: from the command line (`auro limit 1M --queue Night`).

A changed limit applies at once, to running downloads too.

## Schedule

"Schedule" sets, for the queue chosen in "Queue":

- **Download only during these time slots**: days and hours ("Add a time slot"), for example
  Monday to Friday from 23:00 to 07:00. Outside the slots, the queue waits ("Paused
  (schedule)") and starts again by itself when a slot opens.
- **When the queue has nothing left to download**: Do nothing, Put the computer to sleep or
  Shut down the computer. The action is announced a minute before, with a button to cancel it.

"Save" applies the schedule; an open slot starts the queue's waiting downloads at once.

## Filing rules

Options, Rules. A rule files the downloads added **without a chosen folder** (by the
extension, copied links, the remote interface):

The "Filing rule" box has a **Name** and an **Enabled** box, then:

- **If** (all criteria met; none: every download): **File types** (Archives, Documents,
  Images, Music, Programs, Videos…) **or extensions** (`iso, pdf`; one ticked type or one
  listed extension is enough), **Site domains**, **Address (regular expression)**, **File
  name (regular expression)**.
- **Then**:
  - a **folder**: full path, or relative to the download folder (`Videos/Talks`), created if
    missing;
  - a **file name**, a template with `{name}` (without the extension), `{ext}`, `{host}` and
    `{date}` (day added): for example `{date} {name}.{ext}`;
  - **Downloaded archive**: **Extract the archive**, and **then move it to the recycle bin**.
    An archive (ZIP, 7z, TAR, single compressed file) is extracted into a new folder next to
    it, before the command, as with [Extracting an
    archive](03-downloads.md#extracting-an-archive); the archive is recognized by its
    contents, but a document, an image, music, a program or a video is never extracted, even
    in ZIP format (`.docx`, `.epub`, `.apk`). A suspect archive, a password-protected one or
    one flagged as a decompression bomb is not extracted, and the command does not run; a
    damaged archive fails the download. The recycle bin only takes the archive after the
    command succeeds (or without a command), never for a torrent, nor if entries were not
    extracted or the archive changed in the meantime; the outcome shows in "Last
    extraction" in Properties and in the library;
  - a **Command when the download ends**: "Program (full path)", "Arguments, one per line",
    and "Time limit (seconds)". Variables: `{path}` (the file), `{dir}`, `{name}`, `{size}`, `{sha256}`,
    `{id}`, and `{extracted}` for what the rule extracted (also in the `AURO_EXTRACTED`
    environment variable). For example, an antivirus with `{path}`. The command never goes through a shell;
    the download stays "Finishing" while it runs, then fails if it fails or runs past its time
    limit ("Resume" runs it again);
  - **Later**: **Tidy the file by its age**, see below.

The first enabled rule that matches applies; "Move up" and "Move down" change the order. A
torrent only takes the folder. Rules can only be changed in the application on the computer
(not from the remote interface).

### Tidying by age

A rule can also take care of a file long after it finished. In the "Filing rule" box, tick
**Tidy the file by its age**, then choose:

- **After how many days (1 to 3650)**, counted from the end of the download;
- **What to do with the file**: **Move it to a folder** ("Folder to move it to"), or **Move it
  to the recycle bin**. Nothing is ever deleted for good.

Tidying runs by itself, once a day at most, while the engine is running. It only touches files
downloaded **after** this setting, without a chosen folder, and left as they were:

- a file that was modified, moved, renamed or found suspect by the antivirus stays where it is;
- a file still in use, or on a missing disk, waits for the next pass;
- neither torrents with several files nor site copies are tidied; subtitles follow their video.

Changing the number of days or the folder also applies to files already followed; changing the
action, clearing the box, disabling or deleting the rule stops following them.

- The **Properties** of a finished download show the planned day; **Keep this file** leaves it
  out of tidying.
- **Latest tidying**, below the list of rules, shows the last 30 days: what was moved, sent to
  the recycle bin or left in place, and why.
- A system notification sums up each pass that tidied a file; to receive it elsewhere, tick
  "Files tidied by age" in a [destination](08-options.md#notifications).

## Searching the list

The "Search (Ctrl+F)" field, at the right end of the toolbar, filters the list as you type: name or
folder, ignoring case and accents, within the chosen category. Several words are all required,
and keywords narrow the search (see "Search syntax" below; the "?" button next to the field
leads there). Below the field, the number of rows found and, if there are any, a link "N results
in the library" that opens it on the same search (downloads removed from the list included).
Escape clears the field; Enter or the down arrow goes to the first row found.

## Search syntax

The same syntax works in the list, in the library and for `auro history`. Case and accents do
not matter; every term is required.

| Type | Finds |
| --- | --- |
| `annual report` | both words, in any order |
| `"annual report"` | the exact phrase |
| `-draft` | without this word (the minus sign also excludes a keyword: `-site:example.org`) |
| `site:debian.org` | this site and its subdomains |
| `tag:astronomy` | this tag (library only: downloads in the list have none) |
| `type:video` | this type: video, music, document, archive, image, program, other |
| `ext:iso` | this extension |
| `file:manual.pdf` | a torrent or a site copy that contains this file (or a file with this name) |
| `>4G`, `<100M`, `>=1.5G` | a size (K, M, G, T; an unknown size never matches) |
| `since:2026-03`, `before:2026-06-01` | finished from, or before, this date (year, month or day) |
| `since:30d` | the last 30 days (also `2w` weeks, `6m` months, `1y` year) |
| `state:failed` | this state: completed, failed, cancelled; in the list also active, paused, queued, seeding |
| `duplicate` | in the library, files with the same checksum downloaded several times; in the list, those stopped "already in the library" |
| `scan:suspect` | this [antivirus](08-options.md#antivirus) verdict: clean, suspect, error, none (never scanned) |

A plain word also looks at the **files contained** in a torrent or a site copy: the matching line
says so, for example "Contains: manual.pdf and 3 more". `file:` looks at these names only, and
`file:.pdf` finds everything that contains a PDF. An excluded word (`-draft`) looks at the download
itself only; `-file:draft` excludes by contained files. Not searched: the files of a torrent you
left out, and the images, styles and scripts of a copy. The names stay in the library after you
remove the download from the list, except for torrents and copies removed before version
0.6.0.

Several values of one keyword, separated by commas, mean "either": `ext:iso,img`. Keywords can
also be written in French (`depuis:`, `avant:`, `état:`, `fichier:`, `doublon`, `analyse:`). An unknown or misspelt
keyword is searched as text. In the list, the date is the end of a finished download, otherwise
the date it was added. Example: `site:debian.org ext:iso >1G since:30d`.

## Library

"Library" keeps every finished download, even those removed from the list, most recent first:
Finished, Name, Size, State (completed, failed, cancelled), Site. Each keeps its original
address, the page where the link was found, its location and its SHA-256 checksum.

- **Search (name, folder, site, address, tags, note or contained files)**: the list filters as you
  type, with
  the syntax described above ("?" button next to the field).
- **Filters**: Type (Documents, Videos, Archives…), Site (and its subdomains), Size, Finished
  (Today, Last 7 days…), State, **Duplicates only** (files with the same checksum downloaded
  several times); they combine with the search.
- A file moved or deleted outside AuroDownloader is marked "(missing)".
- **Show more**: the next entries, page by page.
- Clicking a name (or Enter) shows its **Details**: Address, Source page, Location, SHA-256,
  Antivirus scan, the archive's **Last extraction** (on request or by a rule: its date, the
  path, the counts, the recycle bin, or why it failed or was refused, with "Show the result in
  its folder"), and the buttons:
  - **Open** (never a suspect file), **Show in folder**;
  - **Analyse**, **Look up on VirusTotal** (see [Antivirus](08-options.md#antivirus));
  - **Show contents** (archive): the list of its files, with its warnings (see [Archive
    contents](03-downloads.md#archive-contents));
  - **Extract…** (archive present, not a RAR): see [Extracting an
    archive](03-downloads.md#extracting-an-archive);
  - **Open the source page** in the browser;
  - **Copy the address**;
  - **Download again**: adds it to the list again, in its folder (a video, through its page);
  - **Locate it…** (missing file): choose it at its new location; AuroDownloader only keeps
    it if it is the same file (same checksum; for a download made before version 0.2.0, same
    size, and its checksum is then recorded);
  - **Move to the recycle bin…** (desktop application): after confirmation, the file goes to
    the system recycle bin, from where it can be restored; the entry stays, "(missing)";
  - **Remove from the library…**: after confirmation ("Remove"), the entry leaves the library;
    the file stays on disk.
- **Other copies (same checksum)**: the other locations of the same file, below the details.
  Nothing is ever deleted or merged without you.
- **Tags, separated by commas** and **Note**, then "Save the tags and note": the search finds
  them.
- **Statistics…**: over the library, the finished files kept by its search and filters (the
  whole library without a search): the total, then three tables, **By month** (the last 12
  months that have some, then "Earlier"), **By type** and **By site** (the 10 largest, then
  "Other sites" and "No site", for torrents), with the number of files, the volume and the
  **Average speed**: the volume divided by the time really spent downloading (not the wait in
  the queue, the pauses or the verification). This speed is only known for files finished
  since statistics were added, without the computer stopping abruptly during the download,
  and never for a site copy; otherwise "—".
- **Export as CSV…**: the filtered list, to open in a spreadsheet.
- **Clear history…**: after confirmation ("Clear"), the library is emptied; the files stay on
  disk.

To keep nothing, or remove entries after a while: `auro config history.enabled false` and
`auro config history.keepDays 365` ([command line](12-command-line.md)).
