#!/bin/sh
# Archive pour serveur et NAS (SPEC 4.6, phase 8, étape 6b) : aurod et auro statiques
# (musl), le service systemd de l'utilisateur, install.sh, les pages de manuel, la licence
# et les notices.
#
#   packaging/linux/archive.sh [cible] [dossier]
#
# cible : x86_64-unknown-linux-musl (défaut) ou aarch64-unknown-linux-musl, construite sur
# une machine de la même architecture (musl-tools : musl-gcc ; rustup target add <cible>).
# Résultat : <dossier>/AuroDownloader-server_<version>_linux_<arch>.tar.gz (dossier : dist).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
target=${1:-x86_64-unknown-linux-musl}
out=${2:-dist}
case "$target" in
  x86_64-unknown-linux-musl) arch=x86_64 ;;
  aarch64-unknown-linux-musl) arch=aarch64 ;;
  *) echo "archive.sh : cible non prévue : $target" >&2; exit 2 ;;
esac
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$root/Cargo.toml")
[ -n "$version" ] || { echo "archive.sh : version introuvable dans Cargo.toml" >&2; exit 1; }

# Marque des programmes à installer, lue à la compilation (SPEC 4.6) : sans elle, `aurod`
# refuse la base réelle.
AURO_RELEASE_BUILD=1 cargo build --release --locked --manifest-path "$root/Cargo.toml" --target "$target" \
  -p auro-daemon -p auro-cli

name="AuroDownloader-server_${version}_linux_${arch}"
mkdir -p "$out"
out=$(cd "$out" && pwd)
work=$(mktemp -d)
# Les programmes marqués ne restent que dans l'archive : aucun essai ne doit les prendre.
trap 'rm -rf "$work"; rm -f "$root/target/$target/release/aurod" "$root/target/$target/release/auro"' EXIT
dir="$work/$name"
mkdir -p "$dir/man"

for b in aurod auro; do
  bin="$root/target/$target/release/$b"
  # Statique (ni bibliothèque requise ni interpréteur), sinon l'archive ne tiendrait pas
  # sa promesse (toute distribution, tout NAS). `ldd` dit « statically linked » sans échouer
  # pour un binaire static-pie : readelf.
  if readelf -d "$bin" | grep -q '(NEEDED)' || readelf -l "$bin" | grep -q 'program interpreter'; then
    echo "archive.sh : $b n'est pas statique :" >&2
    readelf -d "$bin" | grep '(NEEDED)' >&2 || true
    exit 1
  fi
  cp "$bin" "$dir/$b"
  chmod 755 "$dir/$b"
done
"$dir/auro" --version >/dev/null 2>&1 || [ "$arch" != "$(uname -m)" ] || {
  echo "archive.sh : auro ne démarre pas" >&2
  exit 1
}

[ "$arch" != "$(uname -m)" ] || "$dir/aurod" --check-release-build

cp "$here/install.sh" "$here/aurod.service" "$here/README.txt" "$here/LISEZMOI.txt" "$dir/"
chmod 755 "$dir/install.sh"
cp "$root/LICENSE" "$dir/"
cp "$root"/docs/man/auro.1 "$root"/docs/man/auro-*.1 "$root"/docs/man/aurod.1 "$dir/man/"
# Droits fixés : copiés d'un disque Windows (WSL), tous les fichiers paraîtraient exécutables.
chmod 644 "$dir"/*.txt "$dir/aurod.service" "$dir/LICENSE" "$dir"/man/*.1
chmod 755 "$dir/man"

# Archive reproductible : ordre, dates et propriétaires fixés.
stamp=$(git -C "$root" log -1 --format=%ct 2>/dev/null || date +%s)
tar --sort=name --mtime="@$stamp" --owner=0 --group=0 --numeric-owner \
  -C "$work" -cf - "$name" | gzip -n -9 > "$out/$name.tar.gz"
echo "$out/$name.tar.gz"
