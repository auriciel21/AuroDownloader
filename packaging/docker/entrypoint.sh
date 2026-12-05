#!/bin/sh
# Démarrage du conteneur AuroDownloader (SPEC 4.6, phase 8, étape 6c).
#
# 1. Utilisateur : lancé en root (cas ordinaire), le moteur tourne sous PUID:PGID (1000 par
#    défaut), propriétaire de /data ; lancé avec --user, sous cet utilisateur-là.
# 2. Réglages appliqués à chaque démarrage par la CLI, moteur démarré le temps de les
#    écrire : dossier des téléchargements /downloads, accès à distance sur AURO_LISTEN
#    (0.0.0.0:7380 par défaut ; « off » le coupe), noms acceptés AURO_HOSTS (séparés par
#    des espaces ou des virgules ; vide : aucun nom, adresses IP seulement).
# 3. aurod au premier plan (tini le surveille et lui passe SIGTERM : arrêt propre).
set -eu
# Pas d'expansion des noms de fichiers : AURO_HOSTS est découpé en mots, jamais en motifs
# (`*` reste un nom refusé par le moteur, audit S3).
set -f

auro=/usr/local/libexec/aurodownloader/auro
listen=${AURO_LISTEN:-0.0.0.0:7380}
hosts=$(printf '%s' "${AURO_HOSTS:-}" | tr ',' ' ')

if [ "$(id -u)" = 0 ]; then
  PUID=${PUID:-1000}
  PGID=${PGID:-1000}
  case "$PUID:$PGID" in
    *[!0-9:]* | :* | *:) echo "auro : PUID et PGID doivent être des nombres" >&2; exit 2 ;;
  esac
  if [ "$PUID" = 0 ] || [ "$PGID" = 0 ]; then
    echo "auro : PUID=0 et PGID=0 refusés, le moteur ne tourne pas en root" >&2
    exit 2
  fi
  getent group "$PGID" >/dev/null || echo "auro:x:$PGID:" >> /etc/group
  getent passwd "$PUID" >/dev/null ||
    echo "auro:x:$PUID:$PGID:AuroDownloader:/data:/usr/sbin/nologin" >> /etc/passwd
  mkdir -p /data "$XDG_RUNTIME_DIR"
  # La base, ses journaux et les outils de la vidéo : à l'utilisateur du moteur, refaits
  # seulement si PUID ou PGID a changé.
  if [ "$(stat -c %u:%g /data)" != "$PUID:$PGID" ]; then
    chown -R "$PUID:$PGID" /data
  fi
  chown "$PUID:$PGID" "$XDG_RUNTIME_DIR"
  chmod 700 "$XDG_RUNTIME_DIR"
  # /downloads n'est jamais changé, sauf un volume neuf (vide, à root) : un partage du NAS
  # garde ses propriétaires.
  if [ -d /downloads ] && [ "$(stat -c %u /downloads)" = 0 ] && [ -z "$(ls -A /downloads)" ]; then
    chown "$PUID:$PGID" /downloads
  fi
  # no_new_privs (audit S3) : ni le moteur ni ses programmes (yt-dlp, ffmpeg, commandes de
  # fin) ne reprennent de droits par un programme setuid de l'image.
  run() { setpriv --reuid="$PUID" --regid="$PGID" --clear-groups --no-new-privs "$@"; }
else
  run() { "$@"; }
fi

if ! run test -w /downloads; then
  echo "auro : /downloads n'est pas accessible en écriture à l'utilisateur $(run id -u):$(run id -g)" >&2
  echo "(PUID et PGID du propriétaire du dossier monté)." >&2
fi
if [ -z "${AURO_VAULT_KEY_FILE:-}" ]; then
  echo "auro : sans AURO_VAULT_KEY_FILE, les cookies, jetons et mots de passe des sites sont"
  echo "gardés en mémoire et perdus à chaque arrêt (clé du coffre : voir compose.yaml)."
fi

# Réglages : moteur démarré en arrière-plan, réglé, puis arrêté.
run /usr/local/bin/aurod &
pid=$!
ready=no
for _ in $(seq 1 60); do
  if run "$auro" --no-start remote status >/dev/null 2>&1; then ready=yes; break; fi
  kill -0 "$pid" 2>/dev/null || break
  sleep 0.5
done
if [ "$ready" = no ]; then
  echo "auro : le moteur n'a pas démarré" >&2
  kill "$pid" 2>/dev/null || true
  wait "$pid" || true
  exit 1
fi
configure() {
  run "$auro" --no-start dir /downloads >/dev/null || return 1
  # Les noms d'abord : le certificat fabriqué par le moteur les porte.
  if [ -n "$(printf '%s' "$hosts" | tr -d ' ')" ]; then
    # shellcheck disable=SC2086 # un nom par mot
    run "$auro" --no-start remote hosts $hosts >/dev/null || return 1
  else
    run "$auro" --no-start remote hosts --clear >/dev/null || return 1
  fi
  if [ "$listen" = off ]; then
    run "$auro" --no-start remote disable || return 1
  else
    run "$auro" --no-start remote enable --listen "$listen" || return 1
  fi
}
# set -e ne vaut pas dans une fonction appelée par « || » : chaque étape rend 1.
status=0
configure || status=$?
run "$auro" --no-start engine stop >/dev/null || kill "$pid" 2>/dev/null || true
wait "$pid" || true
[ "$status" = 0 ] || { echo "auro : réglages refusés (AURO_LISTEN, AURO_HOSTS ?)" >&2; exit "$status"; }

if [ "$(id -u)" = 0 ]; then
  exec setpriv --reuid="$PUID" --regid="$PGID" --clear-groups --no-new-privs /usr/local/bin/aurod
fi
exec /usr/local/bin/aurod
