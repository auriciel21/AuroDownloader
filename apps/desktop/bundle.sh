#!/bin/sh
# Paquets Linux (.deb et AppImage, non signés ; SPEC 4.6).
#
# Construit `aurod` et `auro` (espace de travail du moteur), les place dans `binaries/`
# sous le nom que Tauri attend (`<nom>-<triplet>`), puis l'application et ses paquets.
# `tauri.bundle.json` ajoute ces deux binaires à la configuration : ils ne sont pas dans
# `tauri.conf.json`, sinon `cargo build` et `cargo test` exigeraient qu'ils existent.
# Demande WebKitGTK 4.1 (Ubuntu 22.04 et plus) et
# `cargo install tauri-cli --version "^2" --locked`.
#
# Résultat : target/release/bundle/deb/*.deb et target/release/bundle/appimage/*.AppImage
set -eu
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
triple=$(rustc -vV | sed -n 's/^host: //p')

# Marque des programmes à installer, lue à la compilation (SPEC 4.6) : sans elle, `aurod`
# refuse la base réelle. Les programmes marqués ne restent que dans les paquets : aucun essai
# ne doit les prendre pour les siens (Tauri les copie aussi à côté de l'application).
unmarked() {
  for name in aurod auro auro-relay; do
    rm -f "$here/binaries/$name-$triple" "$root/target/release/$name" "$here/target/release/$name"
  done
}
trap unmarked EXIT
AURO_RELEASE_BUILD=1 cargo build --release --manifest-path "$root/Cargo.toml" -p auro-daemon -p auro-cli
"$root/target/release/aurod" --check-release-build
mkdir -p "$here/binaries"
for name in aurod auro auro-relay; do
  cp "$root/target/release/$name" "$here/binaries/$name-$triple"
done

# Extension de navigateur (SPEC 4.5), sans ses tests, copiée dans target/extensions, que
# `tauri.bundle.json` installe sous `extensions` à côté de l'application (paquet .deb :
# /usr/lib/AuroDownloader/extensions). AURO_FIREFOX_XPI : l'extension signée par Mozilla
# (publication), ajoutée quand elle est donnée.
ext="$here/target/extensions"
rm -rf "$ext"
mkdir -p "$ext/AuroDownloader"
find "$root/extension" -mindepth 1 -maxdepth 1 ! -name tests -exec cp -R {} "$ext/AuroDownloader/" \;
cp "$here/extensions-readme.txt" "$ext/README.txt"
if [ -n "${AURO_FIREFOX_XPI:-}" ]; then
  cp "$AURO_FIREFOX_XPI" "$ext/AuroDownloader-firefox.xpi"
fi

cd "$here"
cargo tauri build --bundles deb,appimage --config tauri.bundle.json
