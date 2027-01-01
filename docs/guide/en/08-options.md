# Options

"Options" opens the settings, in sections. The left and right arrow keys move from one section
to the next.

## General

- **Language**: "System language", Français or English; the window changes at once.
- **Start with the session, in the notification area**.
- **Closing the window keeps the app in the notification area**: otherwise, closing the window
  quits the application (downloads go on, through the engine).
- **Bring the window to the front when a download is added** (by the browser or the command
  line).
- **Bring the window to the front when a queued download starts**: when a place frees up in
  its queue, or when its time slot opens. Not for a new attempt after a temporary error, nor
  for the downloads that resume when the session opens.
- **Offer to add copied links**: see [Link grabber](06-links.md#copied-links).
- **Updates**: "Check for updates" (at each launch, then once a day, from GitHub, which sees
  the IP address and the version in use, nothing else) and "Check now". A new version shows
  up in "New version", with "What's new": "Install and restart" (Windows, AppImage), "Open
  the release page" (`.deb` package), or "Later" (it comes back at the next launch, as long
  as it is not installed). The update is checked by its signature; nothing is
  installed without your consent. During the installation, the application closes, then
  restarts, and downloads resume.
- **Browsers**: Firefox, Edge and Chrome found on the computer; "Install the extension"
  (Firefox, Edge) or "Install by hand", and "Open the extensions folder"; see
  [Browser extension](09-extension.md#installing).
- **Settings**: see [Exporting and importing settings](#exporting-and-importing-settings).

### Exporting and importing settings

A file keeps AuroDownloader's settings, to copy them to another machine or get them back
after reinstalling. Not in the remote interface (administration scope), like
`auro settings` on the command line.

**Export settings…** opens the "Export settings" dialog, with four ticked groups: "Engine
settings, time slots and queues" (folder, limits, torrents, video, library, logs, proxy,
antivirus), "Filing rules and projects", "Notifications, site logins and SSH keys", "Library
tags and notes". **Save…** asks where to write the JSON file. No password, token or key is
written to it, nor remote access, nor plugins; still, keep it to yourself: it contains the
addresses of your notifications and of your library.

**Import settings…** asks for the file, then shows the "Import settings" dialog: where the
file comes from (date, system, version), the groups "To import" that the file contains,
with their number of changes, and **What will change**, group by group: each **Added**, **Replaced** (with what
changes) and **Left out** item (with the reason: folder missing on this machine, path from
another system, setting unknown to this version…). Nothing is written before **Import**.
Unticking a group leaves it aside: after the import, it is marked "(not imported)".

Importing adds and replaces, and never deletes anything from this machine. As a precaution:

- a rule with a finishing command, the "Other program" antivirus, a time slot that sleeps or
  shuts down and any notification destination added or changed arrive disabled; the program
  and its arguments are shown in the preview;
- a rule that extracts archives arrives without moving them to the recycle bin, unless this
  machine's rule of the same name already does it: tick it by hand;
- a scheduled project arrives paused ("Resume", in the "Projects" dialog);
- an SSH key is added only if the server has none yet; another key already accepted is never
  replaced;
- a library retention shorter than this machine's is not imported (older entries would be
  erased): set it by hand;
- an import never turns on plain-text sending of a site password.

The preview shows the values: for a replacement, the old and new value of each field; for an
addition, what will act on this machine (proxy address, types and folder of a rule, page and
folder of a project, address of a notification). Read them before **Import**, above all for
a file that comes from elsewhere.

After the import, the dialog shows **What changed**. The secrets that existed on the other
machine (proxy password, VirusTotal key, notification token, site password) are never in the
file: they stay listed under the "Settings" section, each with **Enter…**, which opens the
section, or the login dialog filled in (site and user name). A notification whose address
the file changes loses this machine's token, to be entered again. **Clear this list**
removes the list.

## Saving

- **Folder for new downloads**, when none is chosen (extension, copied links, remote
  interface).
- **Reserve each file's space from the start** (Linux only): a full disk shows at once, and the
  file is less fragmented. On Windows, the space is taken as the download goes, so it starts
  at once, even for a very large file.
- **Look for the checksum next to the file (SHA256SUMS, .sha256…)**: when you give none,
  AuroDownloader looks for the checksum published next to the file, and checks it.

## Rules

The [filing rules](07-organising.md#filing-rules): New…, Edit…, Move up, Move down, Disable,
Delete; and below, the "Latest tidying" [by age](07-organising.md#tidying-by-age).

## Connection

- **Global speed limit**: the same as in the status bar.
- **Proxy**: "The system's" (default), "None (always direct)", or "This one:" with:
  - **Address**: `http://host:port`, `https://host:port` or `socks5://host:port`;
  - **Direct for (comma-separated)**: the hosts reached without the proxy
    (`localhost, nas.home`);
  - **User name (optional)** and **Password** (stored in the system vault);
  - **Apply**: saves the proxy.

  Torrents never go through the proxy; the update check uses the system's.

## BitTorrent

- **After downloading, seed**: see [Seeding](04-torrents.md#seeding).
- **Seed for at most**: the time limit of seeding, none by default.
- **Upload limit**: the upload speed to other peers.
- **Network interface for torrents (VPN)**: "Refresh the list" reads the computer's interfaces
  again.
- **Open the listening port on the router (UPnP)**.
- **Open magnet links and .torrent files with AuroDownloader**: the association, off by
  default.

The details: [Torrents](04-torrents.md#settings-options-bittorrent).

## Video

- The version of yt-dlp and ffmpeg; "Install yt-dlp and ffmpeg" while they are missing,
  then "Reinstall" to download them again (for example if they are damaged).
- **Let yt-dlp update itself**: at most once a day, signature checked.

The details: [Videos](05-video.md).

## Site logins

- A site's **logins** (New…, Edit…, Delete), in the "Site login" box: **Site**, **User
  name**, **Password**, **SSH private key (SFTP, optional)** ("Browse…"), and "FTP: allow
  without encryption". Passwords go to the system vault and never come out.
- Accepted **SSH server keys**, with their fingerprint; "Forget the key".

## Notifications

AuroDownloader can notify your phone or another service when a download finishes or fails,
even with the application closed: the engine sends the messages.

- **Destination** (New…, Edit…, Delete), in the "Notification destination" box: **Name**,
  **Service** (ntfy, Gotify or "Web address (webhook)"), **Address**, **Token**.
  - ntfy: the server and the topic, for example `https://ntfy.sh/a-hard-to-guess-topic`,
    then subscribe to this topic in the ntfy app. Without a token, anyone who knows the topic
    reads the messages: make it long and unpredictable.
  - Gotify: the address of your server, and the token of an application created in Gotify.
  - Web address: receives each message as JSON, in a POST request (format described in
    `docs/protocol/webhook.json`).
- The token goes to the vault and is never shown; when editing a destination, leave the
  field empty to keep it, or tick "Remove the saved token". A token is only sent over
  `http://` to the local network.
- **Notify about**: "Each finished download", "Each failure", "New items of a feed or
  project", "Nothing left to download", "Not enough disk space", "A file the antivirus finds
  suspect", "Files tidied by age" (a file moved or sent to the recycle bin by a
  [rule](#rules)). A new destination notifies about failures, new items, missing disk space and
  suspect files (with the threat's name, see [Antivirus](#antivirus)).
- Close messages are grouped (30 seconds), and a destination gets 30 messages per hour at
  most.
- Messages give the name and size of files, never their address or folder. A failure gives
  its cause ("timed out") and its detail, with addresses, paths and user name masked.
  **Discreet**: counts only, without any file name or detail. **Message language**: French or English.
- "Send a test" sends a message at once; the section shows the last successful send or the
  last error of the chosen destination.

## Antivirus

An antivirus on this computer can scan each downloaded file. A file it finds suspect is
marked "Suspect" in the list and the library, and AuroDownloader never opens it ("Open the
folder" still works); a suspect torrent is not seeded, and a [rule](#rules)'s finishing
command is not run on a suspect file.

- **Antivirus**: None, Microsoft Defender (Windows), ClamAV (`clamdscan` if its service is
  running, otherwise `clamscan`), or "Other program": **Program (full path)** and
  **Arguments, one per line**, where `{path}` becomes the scanned file (`{dir}`: its folder;
  `{name}`: its name). Exit code 0: clean; 1: suspect; anything else: error. Never a `.bat`
  or `.cmd` script, nor a shell.
- **Time limit for a scan, in minutes** (10 by default): beyond it, the scan stops, "Not
  scanned: timed out".
- **Scan every downloaded file**: after the checksum is computed, before the end command of
  its rule (status "Antivirus scan in progress"). The pages of a site copy are not scanned;
  its ticked files are; for a video, only the final file. A missing, failing or too slow
  antivirus never makes the download fail: it ends "Not scanned", with the reason.
- "Save", then "Try": AuroDownloader has a small harmless file scanned, deleted at once; the
  antivirus should answer "clean". The try saves nothing.
- "Analyse", in Properties and the library, works even without the box, as soon as an
  antivirus is chosen.
- Microsoft Defender keeps its own quarantine: a file it removes becomes "(missing)" in the
  library. If another antivirus replaces Defender, choose "Other program" with that
  antivirus's command-line tool.

**VirusTotal**: "Look up on VirusTotal" sends the file's SHA-256 checksum, never the file or
its name, with your key (free account on virustotal.com, "API key" in your profile). Paste
it in **VirusTotal key**, then "Save the key": it is kept in the system vault and never
shown; "Remove the saved key" deletes it. The answer says how many antivirus engines find the
file malicious or suspicious, and the date of their last analysis; a file VirusTotal does not
know is not sent to it. A free key has a limit of requests per minute and per day.

## Plugins

A host plugin turns the page of a file host into direct links.

- "Install a plugin…": choose a `.wasm` file. Before installing, AuroDownloader shows its name,
  its author, the pages it handles, the domains it will contact and its fingerprint: only
  install plugins you trust.
- A plugin runs isolated: it sees neither your files, nor your passwords, nor your cookies, and
  only contacts its declared domains.
- Disable, Remove. A new version that asks for more domains asks for your consent again.

## Remote access

- **Control downloads from another device**, **Listening address** ("Refresh the list") and
  **Port**.
- The certificate in use and its fingerprint; "Use my certificate…" ("Provided certificate"
  box: "Certificate (chain included)" and "Private key", then "Use"); "Go back to
  AuroDownloader's certificate".
- **Devices**: each with its permissions and last use; "Add a device…", "Remove".

The details: [Remote access](11-remote-access.md).

## About

- AuroDownloader's version.
- **Log detail**: Errors only, Errors and warnings, Normal (recommended), Detailed, for
  troubleshooting.
- **Export a diagnostic…**: see [Troubleshooting](14-troubleshooting.md#diagnostic).
- **Quit and stop downloads**.
