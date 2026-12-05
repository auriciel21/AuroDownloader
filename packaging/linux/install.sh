#!/bin/sh
# AuroDownloader pour serveur : installation de l'archive Linux (SPEC 4.6, phase 8, étape 6b).
#
#   ./install.sh                  binaires dans ~/.local/bin, pages de manuel, service
#                                 systemd de l'utilisateur activé et démarré
#   ./install.sh --prefix DIR     ailleurs que ~/.local (DIR/bin, DIR/share/man/man1)
#   ./install.sh --no-service     binaires et pages seulement
#   ./install.sh --uninstall      service arrêté, fichiers installés retirés ; la base, les
#                                 téléchargements et la clé du coffre restent
#
# Sans root : le service est celui de l'utilisateur (systemctl --user). Relancé sur une
# installation existante, il remplace les binaires et redémarre le service.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
prefix="$HOME/.local"
service=yes
action=install

while [ $# -gt 0 ]; do
  case "$1" in
    --prefix)
      [ $# -ge 2 ] || { echo "install.sh : --prefix demande un dossier" >&2; exit 2; }
      prefix=$2
      shift 2
      ;;
    --prefix=*) prefix=${1#--prefix=}; shift ;;
    --no-service) service=no; shift ;;
    --uninstall) action=uninstall; shift ;;
    -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "install.sh : option inconnue : $1 (voir --help)" >&2; exit 2 ;;
  esac
done

if [ "$(id -u)" = 0 ]; then
  echo "install.sh : à lancer sans sudo, par l'utilisateur qui fera tourner le moteur" >&2
  echo "(service systemd de l'utilisateur ; voir LISEZMOI.txt)." >&2
  exit 1
fi

case "$prefix" in
  /*) ;;
  *) prefix="$(pwd)/$prefix" ;;
esac
bin="$prefix/bin"
man="$prefix/share/man/man1"
units="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
unit="$units/aurod.service"

# systemctl --user joignable (session systemd de l'utilisateur) ?
has_systemd() {
  command -v systemctl >/dev/null 2>&1 && systemctl --user show-environment >/dev/null 2>&1
}

if [ "$action" = uninstall ]; then
  if has_systemd && [ -f "$unit" ]; then
    systemctl --user disable --now aurod.service >/dev/null 2>&1 || true
  fi
  rm -f "$unit"
  if has_systemd; then systemctl --user daemon-reload || true; fi
  rm -f "$bin/aurod" "$bin/auro"
  for page in "$here"/man/*.1; do
    [ -f "$page" ] && rm -f "$man/$(basename "$page")"
  done
  echo "AuroDownloader retiré de $prefix."
  echo "Gardés : la base et les journaux (~/.local/share/aurodownloader), les téléchargements"
  echo "et la clé du coffre, s'il y en a une."
  exit 0
fi

for f in aurod auro aurod.service; do
  [ -f "$here/$f" ] || { echo "install.sh : $f manque à côté du script" >&2; exit 1; }
done

was_active=no
if has_systemd && systemctl --user is-active --quiet aurod.service; then
  was_active=yes
fi

# Copie puis renommage : remplace un binaire en cours d'exécution sans « Text file busy ».
mkdir -p "$bin" "$man"
for f in aurod auro; do
  cp "$here/$f" "$bin/.$f.nouveau"
  chmod 755 "$bin/.$f.nouveau"
  mv -f "$bin/.$f.nouveau" "$bin/$f"
done
for page in "$here"/man/*.1; do
  [ -f "$page" ] && cp "$page" "$man/"
done
echo "Binaires : $bin/aurod, $bin/auro"

case ":$PATH:" in
  *":$bin:"*) ;;
  *) echo "Note : $bin n'est pas dans le PATH ; l'ajouter pour taper simplement « auro »." ;;
esac

if [ "$service" = no ]; then
  echo "Service non installé (--no-service). Démarrer le moteur : $bin/auro engine start"
  exit 0
fi

if ! has_systemd; then
  echo "systemctl --user n'est pas joignable (pas de session systemd de l'utilisateur) :"
  echo "service non installé. Démarrer le moteur : $bin/auro engine start"
  exit 0
fi

# Unité de l'archive, ExecStart vers le binaire installé ; une clé du coffre déjà réglée
# (ligne Environment décommentée) est gardée.
mkdir -p "$units"
key_line=
if [ -f "$unit" ]; then
  key_line=$(grep '^Environment=AURO_VAULT_KEY_FILE=' "$unit" || true)
fi
sed "s|^ExecStart=.*|ExecStart=$bin/aurod|" "$here/aurod.service" > "$unit.nouveau"
if [ -n "$key_line" ]; then
  sed "s|^#Environment=AURO_VAULT_KEY_FILE=.*|$key_line|" "$unit.nouveau" > "$unit.cle"
  mv -f "$unit.cle" "$unit.nouveau"
fi
mv -f "$unit.nouveau" "$unit"
systemctl --user daemon-reload
systemctl --user enable aurod.service >/dev/null 2>&1
# Compteur des relances remis à zéro : les démarrages faits ici ne doivent pas épuiser la
# limite de l'unité (5 en 5 minutes), faite pour arrêter une clé du coffre fausse.
systemctl --user reset-failed aurod.service >/dev/null 2>&1 || true
echo "Service : $unit (activé)"

if [ "$was_active" = yes ]; then
  systemctl --user restart aurod.service
  echo "Moteur redémarré avec les nouveaux binaires."
elif "$bin/auro" --no-start list >/dev/null 2>&1; then
  # Un moteur tourne déjà hors du service (lancé par « auro » ou par l'application).
  echo "Un moteur tourne déjà hors du service : l'arrêter (auro engine stop), puis"
  echo "  systemctl --user start aurod"
else
  systemctl --user start aurod.service
  echo "Moteur démarré."
fi

if command -v loginctl >/dev/null 2>&1 &&
  [ "$(loginctl show-user "$(id -un)" -p Linger --value 2>/dev/null || echo no)" != yes ]; then
  echo
  echo "Pour que le moteur tourne sans session ouverte (serveur, NAS) :"
  echo "  loginctl enable-linger"
fi
echo
echo "Ensuite (voir LISEZMOI.txt) : accès à distance (auro remote enable --listen 0.0.0.0:7380),"
echo "jeton (auro token create <nom>), et, sans trousseau sur ce serveur, la clé du coffre."
