# Installateur Windows (NSIS, par utilisateur, non signé ; SPEC 4.6).
#
# Construit `aurod` et `auro` (espace de travail du moteur), les place dans `binaries/`
# sous le nom que Tauri attend (`<nom>-<triplet>.exe`), puis l'application et son
# installateur. `tauri.bundle.json` ajoute ces deux binaires à la configuration : ils ne
# sont pas dans `tauri.conf.json`, sinon `cargo build` et `cargo test` exigeraient
# qu'ils existent. Demande `cargo install tauri-cli --version "^2" --locked`.
#
# Résultat : target\release\bundle\nsis\AuroDownloader_<version>_x64-setup.exe
#
# -Essai : installateur d'essai « AuroDownloader Essai » (tauri.essai.json), d'un autre nom
# et d'un autre identifiant : ses clés de registre, ses raccourcis et son instance unique
# ne touchent pas une vraie installation sur la même machine.
param([switch]$Essai)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path "$PSScriptRoot\..\.."

function Run([string]$what, [scriptblock]$cmd) {
    & $cmd
    if ($LASTEXITCODE -ne 0) { throw "$what : échec (code $LASTEXITCODE)" }
}

$triple = ((rustc -vV) -match '^host: ') -replace '^host: ', ''
# Marque des programmes à installer, lue à la compilation (SPEC 4.6) : sans elle, `aurod`
# refuse la base réelle. Jamais pour l'installateur d'essai.
$before = $env:AURO_RELEASE_BUILD
$env:AURO_RELEASE_BUILD = if ($Essai) { $null } else { '1' }
try {
    Run 'moteur, CLI et relais' { cargo build --release --manifest-path "$root\Cargo.toml" -p auro-daemon -p auro-cli }
} finally {
    $env:AURO_RELEASE_BUILD = $before
}
if (-not $Essai) {
    Run 'marque du moteur à installer' { & "$root\target\release\aurod.exe" --check-release-build }
}

$bin = New-Item -ItemType Directory -Force "$PSScriptRoot\binaries"
foreach ($name in 'aurod', 'auro', 'auro-relay') {
    Copy-Item "$root\target\release\$name.exe" "$bin\$name-$triple.exe" -Force
}

# Extension de navigateur (SPEC 4.5), sans ses tests, copiée dans target\extensions, que
# `tauri.bundle.json` installe sous `extensions` à côté de l'application. AURO_FIREFOX_XPI :
# l'extension signée par Mozilla (publication), ajoutée quand elle est donnée.
$ext = "$PSScriptRoot\target\extensions"
if (Test-Path $ext) { Remove-Item -Recurse -Force $ext }
New-Item -ItemType Directory -Force "$ext\AuroDownloader" | Out-Null
Get-ChildItem "$root\extension" -Exclude tests | Copy-Item -Destination "$ext\AuroDownloader" -Recurse
Copy-Item "$PSScriptRoot\extensions-readme.txt" "$ext\README.txt"
if ($env:AURO_FIREFOX_XPI) { Copy-Item $env:AURO_FIREFOX_XPI "$ext\AuroDownloader-firefox.xpi" }

Push-Location $PSScriptRoot
try {
    $configs = @('--config', 'tauri.bundle.json')
    if ($Essai) { $configs += @('--config', 'tauri.essai.json') }
    Run 'installateur' { cargo tauri build --bundles nsis @configs }
} finally {
    Pop-Location
    # Les programmes marqués ne restent que dans l'installateur : aucun essai ne doit les
    # prendre pour les siens (Tauri les copie aussi à côté de l'application construite).
    if (-not $Essai) {
        foreach ($name in 'aurod', 'auro', 'auro-relay') {
            Remove-Item -Force -ErrorAction SilentlyContinue "$bin\$name-$triple.exe",
                "$root\target\release\$name.exe", "$PSScriptRoot\target\release\$name.exe"
        }
    }
}
