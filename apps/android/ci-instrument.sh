#!/bin/sh
# Tests instrumentés de l'application (accessibilité, étape 7c) sur l'émulateur de
# l'intégration continue (étape 8), sans connectedAndroidTest : les deux APK installés,
# `am instrument` lancé, son résultat lu (il rend 0 même quand un test échoue).
# Les APK viennent de `./gradlew assembleDebug assembleDebugAndroidTest -PauroAbis=x86_64`.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out="$here/app/build/outputs/apk"
adb install -r "$out/debug/app-debug.apk"
adb install -r "$out/androidTest/debug/app-debug-androidTest.apk"
adb shell am instrument -w -r org.aurodownloader.test/androidx.test.runner.AndroidJUnitRunner \
  | tee "$here/app/build/instrument.txt"
# En échec, les messages de l'application et des plantages, pour le diagnostic (journal
# de la CI et artefact) : jamais d'adresse ni de nom de fichier (SPEC 8.2).
if ! grep -q '^OK (' "$here/app/build/instrument.txt"; then
  echo "--- journal de l'application ---" | tee -a "$here/app/build/instrument.txt"
  adb logcat -d -s AuroDownloader:V AndroidRuntime:E | tail -n 80 | tee -a "$here/app/build/instrument.txt"
  echo "tests instrumentés en échec"
  exit 1
fi
