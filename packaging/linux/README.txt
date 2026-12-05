AuroDownloader for servers and NAS (Linux x86_64 or aarch64)
=============================================================

The engine (aurod) and the command line (auro), without a graphical interface: drive them
from a browser, the desktop app, the phone or a script. Static binaries: they run on any
Linux distribution, with no dependency.
Licence: GPL-3.0 or later (LICENSE file). En français : LISEZMOI.txt.

Installing
----------
As the account that will run the engine, without sudo:

    tar xzf AuroDownloader-server_*.tar.gz
    cd AuroDownloader-server_*/
    ./install.sh

The script copies aurod and auro to ~/.local/bin, the manual pages to
~/.local/share/man/man1, then installs, enables and starts the systemd user service
(~/.config/systemd/user/aurod.service). Options: --prefix DIR, --no-service (binaries
only), --uninstall. Run again from a newer archive, it replaces the binaries and restarts
the service.

To keep the engine running with no open session, and start it with the machine:

    loginctl enable-linger

Without systemd (some NAS): ./install.sh --no-service, then run "auro engine start" at
boot by the system's own means (the NAS task scheduler, cron @reboot…).

Remote access
-------------
    auro dir /srv/downloads                 # folder for additions made without one
    auro remote enable --listen 0.0.0.0:7380
    auro remote hosts nas.home              # the name the server will be reached by
    auro token create phone                 # the token is shown only once

Then open https://nas.home:7380/ and paste the token. Outside the loopback, access is
always over TLS: a certificate is made next to the database (the browser warns the first
time), or use yours: auro remote cert --file cert.pem --key key.pem.
Token scopes: read, add, control (default), admin; see "man auro-token-create".
(The command line speaks French; "auro --help" lists every command.)

Secrets (cookies, site and proxy passwords)
-------------------------------------------
On a desktop they go to the system keyring (Secret Service). A server often has none:
without a keyring they stay in memory only and are lost when the engine stops. To keep
them, give the engine an encrypted vault key:

    install -d -m 700 ~/.config/aurodownloader
    (umask 077 && openssl rand -base64 32 > ~/.config/aurodownloader/vault.key)

then remove the # from the Environment=AURO_VAULT_KEY_FILE line of
~/.config/systemd/user/aurod.service, and:

    systemctl --user daemon-reload && systemctl --user restart aurod

Secrets then go, encrypted (AES-256-GCM), to auro.vault next to the database. Keep a copy
of the key off the server: without it, those secrets are lost. A wrong or unreadable key
stops the engine from starting, touching nothing.

Where things are
----------------
    ~/.local/share/aurodownloader/auro.db     the database (tasks, history, settings)
    ~/.local/share/aurodownloader/logs/       the logs
    auro dir                                  the download folder: the system's if there
                                              is one (often not on a server), otherwise
                                              to set (auro dir <folder>)
    systemctl --user status aurod             the service state
    journalctl --user -u aurod                its start-up messages

The desktop app's .deb package also installs this service, disabled
(/usr/lib/systemd/user/aurod.service): "systemctl --user enable --now aurod" enables it.
The service, the app and auro share the same database and endpoint: the app, when open,
uses the service's engine instead of starting another one.

Uninstalling: ./install.sh --uninstall (the database, the downloads and the key stay).
