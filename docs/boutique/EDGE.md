# Fiche de l'extension dans la boutique d'Edge

Textes à recopier dans Partner Center (SPEC 7.34). Marche à suivre : `docs/PUBLICATION.md`,
section 9. Identifiant de l'extension dans la boutique (« CRX ID ») :
`imjdijcnbofdjdglflbkcdpibchapipn`. Les titres anglais sont ceux de la documentation de Microsoft ; l'écran peut varier.

## Package

`AuroDownloader_<version>_edge.zip`, joint à la publication, ou fait par
`node scripts/extension-edge.mjs extension <dossier vide>` puis compressé.

## Availability

- Visibility : **Hidden**.
- Markets : tous.

## Privacy

**Single purpose**

> Hand downloads started in the browser (files, magnet links, videos and links chosen by the
> user) to the AuroDownloader desktop application installed on the same computer.

**Permissions**

| Permission | Justification |
| --- | --- |
| `downloads` | Detects a download started by the browser and, once the AuroDownloader application has accepted it, cancels the browser's copy. |
| `nativeMessaging` | The only way to pass a download to the AuroDownloader application on the same computer. |
| `contextMenus` | Adds the "Download with AuroDownloader" entries for links, images, videos and selections. |
| `storage` | Keeps the user's settings and the result of the last item sent. |
| `cookies` | Lets the application download files that require the user to be signed in. Read only for the address being downloaded or analysed; the user can turn this off. |
| `activeTab` | Reads the address and title of the current tab when the user opens the extension's window. |
| `webRequest` | Read-only: notices video streams played in a tab so that the user can choose one. Nothing is blocked or changed; the user can turn this off. |
| `scripting` | Reads the links of the current page, only when the user asks for "Links of this page". |
| `<all_urls>` | Downloads can start from any site. Needed to read the cookies of the site being downloaded from and to handle clicks on magnet links. |

**Remote code** : No, I am not using remote code.

**Data usage** : cocher ce que l'extension lit, même si rien ne quitte l'ordinateur vers nous :
*Authentication information* (cookies), *Web history* (adresses des pages et des fichiers),
*Website content* (liens de la page, à la demande). Certifier ensuite : pas de vente, pas
d'usage étranger au but de l'extension, pas d'usage de crédit.

**Privacy policy URL** : `https://github.com/auriciel21/AuroDownloader/blob/main/docs/PRIVACY.md`

## Properties

- Category : **Productivity**.
- Website : `https://github.com/auriciel21/AuroDownloader`
- Support : `https://github.com/auriciel21/AuroDownloader/issues`
- Mature content : non.

## Store listing : English

**Description**

> **This extension requires the AuroDownloader desktop application (Windows or Linux), free and open source: https://github.com/auriciel21/AuroDownloader/releases**
>
> AuroDownloader is a download manager. This extension connects it to your browser: downloads started in Edge are handed to the application, which splits them into several connections, resumes them after an interruption and keeps them organised.
>
> What it does:
> • Hands your downloads to AuroDownloader, with a choice of minimum size, file types and excluded sites.
> • Hands over magnet links and .torrent files.
> • Shows the contents of a ZIP or 7z archive before you download it.
> • Sends the links of the open page to the application, when you ask for it.
> • Describes the video of the open page and lets you choose its quality. The application does the download; protected videos (DRM or encrypted streams) are refused.
>
> Download only what you have the right to copy: respect copyright and each site's terms.
>
> Privacy: the extension passes the address of a download, the page it came from and, if you allow it, the site's cookies to the application on your own computer, and to nobody else. No telemetry, no advertising.
>
> If AuroDownloader is not installed, your browser keeps its downloads as usual.

**Search terms** : download manager · downloader · resume downloads · torrent · magnet

## Store listing : Français

**Description**

> **Cette extension demande l'application de bureau AuroDownloader (Windows ou Linux), gratuite et libre : https://github.com/auriciel21/AuroDownloader/releases**
>
> AuroDownloader est un gestionnaire de téléchargement. Cette extension le relie à votre navigateur : les téléchargements lancés dans Edge sont confiés à l'application, qui les partage entre plusieurs connexions, les reprend après une coupure et les range.
>
> Ce qu'elle fait :
> • Confie vos téléchargements à AuroDownloader, avec le choix de la taille minimale, des types de fichiers et des sites exclus.
> • Confie les liens magnet et les fichiers .torrent.
> • Montre le contenu d'une archive ZIP ou 7z avant de la télécharger.
> • Envoie les liens de la page ouverte à l'application, quand vous le demandez.
> • Décrit la vidéo de la page ouverte et laisse choisir sa qualité. L'application fait le téléchargement ; les vidéos protégées (DRM ou flux chiffré) sont refusées.
>
> Ne téléchargez que ce que vous avez le droit de copier : respectez le droit d'auteur et les conditions de chaque site.
>
> Confidentialité : l'extension transmet l'adresse d'un téléchargement, sa page d'origine et, si vous le permettez, les cookies du site à l'application de votre ordinateur, et à personne d'autre. Ni télémétrie, ni publicité.
>
> Sans AuroDownloader installé, votre navigateur garde ses téléchargements comme d'habitude.

**Search terms** : gestionnaire de téléchargement · téléchargement · reprise · torrent · magnet

## Images

- Extension logo (obligatoire) : `docs/boutique/logo-300.png`, 300 × 300.
- Screenshots (facultatives, 1280 × 800) : à faire par l'utilisateur, sans page ni nom
  personnels.

## Notes for certification

> The extension needs its companion desktop application, AuroDownloader, version 0.6.0 or later (free, GPL-3.0). It does nothing visible without it.
>
> To test on Windows:
> 1. Install AuroDownloader_<version>_x64-setup.exe from https://github.com/auriciel21/AuroDownloader/releases/latest (per-user, no administrator rights; the installer is not code-signed, so SmartScreen may show "More info", then "Run anyway").
> 2. Restart Edge. In the extension's settings, "Check" must answer "Relay found".
> 3. On any page, right-click a link to a file and choose "Download with AuroDownloader": the download appears in the application. Downloads larger than 1 MB started by Edge are handed over in the same way.
>
> The extension talks to the application through native messaging (host org.aurodownloader.relay). It contains no remote or obfuscated code. Source: https://github.com/auriciel21/AuroDownloader/tree/main/extension
