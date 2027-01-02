# Command line

`auro` drives the same engine as the application: a download added by `auro` shows up in the
window, and the other way round. It is installed with the application (next to it on Windows,
in the path on Linux with the `.deb` package). If the engine is not running, `auro` starts it.

Every command has its help (`auro add --help`) and, on Linux, its manual page (`man auro`,
`man auro-add`, `man aurod`). The command line's messages and manual pages are in French.

## Common commands

```
auro get https://deb.debian.org/debian/README -o .   # download and follow the progress
auro add <address>… --paused                         # add without waiting (paused)
auro list                                            # list
auro watch                                           # follow what is running
auro pause <id>… ; auro resume <id>…
auro remove <id>… ; auro restart <id>… --delete-files
auro move <id> -o <folder> -n <name>
auro refresh <id> <new-address>
```

Without `-o`, `auro add` downloads to the current folder; `--auto` lets the
[filing rules](07-organising.md#filing-rules) choose.

`auro add` and `auro get` refuse an address already downloaded (it is in the
[library](07-organising.md#library)) and say where the file is; a file with the same name
and size from another address stays paused before downloading (`auro resume <id>` to
download it anyway). `--force` downloads without checking. Commands that add several files
(videos of a playlist, `auro links --add`, files of a Metalink or of a plugin) skip those
already downloaded, with a line saying when and where, and add the others; `--force` adds
them all.

## Going further

```
auro add <address> --checksum sha256:<hex>          # expected checksum
auro get <address> --mirror <address>…              # mirrors
auro metalink <file.meta4> ; auro get <file.meta4> --select 0,2
auro add file.torrent ; auro files <id> --select 0,2-4
auro links <page> -e iso,zip --min-size 10M --add -o .
auro site <page> -o . --depth 2 ; auro site <page> -e pdf   # offline copy
auro project add <page> --name Docs -e pdf --at 03:30 --days 1-5   # scheduled project
auro project list ; auro project run Docs --wait ; auro project remove Docs
auro project pause Docs ; auro project resume Docs   # scheduled runs suspended
auro project add <page> --name Watch -e pdf --every 2h --new-only   # watch a page
auro project add <feed|page> --name Podcast --feed --first 3 -e mp3 --every 1h   # feed
auro project add <channel> --name Channel --feed --video --quality 720 --subs en   # videos
auro video info <page> ; auro video get <page> --subs fr,en
auro video info <playlist> ; auro video get <playlist> --all   # playlist, or --select 1,3-5
auro limit 2M ; auro limit --upload 500K ; auro limit 1M --queue Night
auro schedule set --days 1-5 --from 23:00 --to 07:00 --then sleep
auro login set <site> -u <name> ; auro hostkey list
auro proxy manual socks5://host:1080 -u me ; auro proxy system
auro notify add ntfy https://ntfy.sh/<topic> --name Phone ; auro notify test Phone
auro history [text] [--tag linux] [--csv]   # address, tags and note of each entry
auro history site:debian.org ext:iso ">1G" since:30d   # search syntax (chapter 7)
auro history file:manual.pdf   # inside the files of torrents and site copies
auro history "report -draft"   # an exclusion or a phrase: in quotes
auro history edit 4f2a9c1e --tags linux,iso --note "Original manual"
auro history --type documents --site example.org --min-size 1M --since 2026-01-01
auro history locate 4f2a9c1e D:\Storage\manual.pdf   # moved file, checked
auro history remove 4f2a9c1e   # entry removed from the library, file kept
auro history --duplicates   # files with the same checksum downloaded several times
auro stats ; auro stats site:debian.org since:1y   # by month, type and site; --json
auro archive https://example.org/set.zip   # contents of a ZIP or 7z before downloading
auro archive set.rar ; auro archive 4f2a9c1e --all   # a file, or a finished task; --json
auro extract set.zip   # extracts into a new folder next to it (ZIP, 7z, TAR; --yes: flagged bomb)
auro extract 4f2a9c1e ; auro extract 4f2a9c1e --history   # finished task or entry, by the engine
auro extract locked.7z   # encrypted archive: password asked without echo (empty: encrypted skipped)
auro extract locked.7z --password-stdin < pw.txt ; auro extract set.zip --no-password   # scripts
auro extract --list ; auro extract --cancel <extraction>   # waiting and running; cancel
auro extract set.zip --trash   # then the archive to the recycle bin (never a torrent's file)
auro rules add --type compressed --extract --trash-archive   # each downloaded archive extracted by a rule
auro config history.keepDays 365 ; auro config history.enabled false   # no history
auro scan use clamav ; auro scan test ; auro scan on   # antivirus (chapter 8)
auro scan run 4f2a9c1e ; auro scan key ; auro scan virustotal 4f2a9c1e   # key without echo
auro config ; auro config torrent.ratioLimit 1.5
auro config torrent.seedLimitS 6h   # seeding duration: 90m, 6h, 3d, none
auro diagnostic --save diag.zip
auro settings export -o settings.json ; auro settings import settings.json   # preview
auro settings import settings.json --yes   # imported (chapter 8)
auro engine stop
```

## Exit codes

`auro` returns 0 when everything is done, 1 after an error or when part of the request
was refused (for instance one file of a Metalink, the others being added), 2 for a
mistyped command, 130 when Ctrl-C stops a follow-up (`get` then pauses its tasks), and
141, without a message, when its output is closed before the end (`auro history | head`).
A displayed address never shows its password.

## The engine alone

`aurod` is the engine, without a window. For a server or a NAS, it runs on its own, and is
used through `auro` or through [remote access](11-remote-access.md).

### Linux server

Each release includes one archive per architecture,
`AuroDownloader-server_<version>_linux_x86_64.tar.gz` or `_aarch64`: `aurod` and `auro`
without any dependency (for any distribution and most NAS), a `systemd` service and an
installation script. Without `sudo`, as the user who will run the engine:

```
tar xzf AuroDownloader-server_*_linux_x86_64.tar.gz
cd AuroDownloader-server_*/
./install.sh
loginctl enable-linger
```

The engine then runs as a user service (`systemctl --user status aurod`), even with no
open session thanks to `enable-linger`. Next: a downloads folder (`auro dir
/srv/downloads`), remote access (`auro remote enable --listen 0.0.0.0:7380`, then `auro
remote hosts nas.home`) and one token per device (`auro token create phone`).
`./install.sh --uninstall` removes the program and keeps the database and the downloads.
The archive's `README.txt` gives the details.

Without a keyring on the server, the cookies and passwords of sites stay in memory and are
lost when the engine stops. To keep them, encrypted in a file next to the database, create
a key (`openssl rand -base64 32`, readable by you only) and uncomment the
`AURO_VAULT_KEY_FILE` line of the service. Losing the key means losing these secrets.

### Docker

The engine image is published with each version, for x86_64 and aarch64, on GHCR
(`ghcr.io/auriciel21/aurodownloader`) and on Docker Hub (`auriciel21/aurodownloader`), with
the tags `latest` (the latest version), `X.Y` (the
latest X.Y.z) and `X.Y.Z` (a given version). With the example `compose.yaml` of the
repository:

```
docker compose up -d
docker exec aurodownloader auro token create phone
```

To update: `docker compose pull`, then `docker compose up -d`; the database and the downloads
stay in the volumes. To build the image from the repository (its `Dockerfile`) instead,
follow the commented lines of `compose.yaml`, then `docker compose up -d --build`.

Settings through variables: `PUID` and `PGID` (owner of the downloaded files, 1000 by
default), `AURO_HOSTS` (accepted names of the server), `AURO_LISTEN` (`0.0.0.0:7380` by
default, `off` to turn remote access off), `AURO_VAULT_KEY_FILE` (key of the vault, as a
Docker secret: see `compose.yaml`). Volumes: `/data` (database, logs, certificate) and
`/downloads`. Publish the same port on both sides (`7380:7380`): remote access checks the
requested port.
