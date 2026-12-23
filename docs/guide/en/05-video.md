# Videos

On Windows and Linux, AuroDownloader downloads the video of a web page, through two free
programs: **yt-dlp** (which reads the page) and **ffmpeg** (which joins picture and sound). It
does not download protected videos (DRM or encrypted stream).

## Installing the tools

The first time, the "Add a video" box ("Video" button) offers "Install yt-dlp and ffmpeg":
they are downloaded from their official releases, their checksum or signature is checked, and
they take about 400 MB. Nothing is installed without that click.

yt-dlp updates itself, at most once a day (Options, Video, "Let yt-dlp update itself"), since
sites change often.

## Downloading a video

1. "Video", paste the address into "Address of the video page", then "Analyse". Sites
   without DRM work: PeerTube, Wikimedia Commons, Internet Archive… The page is read by
   yt-dlp.
2. AuroDownloader shows the title, the duration, the site and the available qualities, with
   their estimated size. Choose the **Quality**, or open "All formats" for a precise choice:
   each format with its Content (picture, sound, or both), its Picture (resolution), its Size
   and its Protocol. Choose the **Container** too ("Automatic" by default).
3. **Subtitles**: tick the languages you want; they are kept next to the video, in the site's
   format. A missing language is reported at the end.
4. "Save to" and, if needed, a "Subfolder", created in the chosen folder.
5. "Start" or "Download later".

The video goes through the same queues, speed limits and time slots as other downloads, and
resumes the same way after an interruption.

**Already downloaded**: if the video is already in the [library](07-organising.md#library), a
note under the address says so, with the date and location of the file. The buttons still
work: "Start" downloads it again.

## Playlists

The address of a playlist (a PeerTube playlist, for example) shows its videos instead of a
single one: the "Playlist", the "Site" and the "Playlist folder", a subfolder named after it in
the chosen folder. At most 200 videos are offered; beyond that, "Playlist cut" says so.

1. **Quality**: "The best", "1080 lines at most", "720 lines at most", "480 lines at most" or
   "Audio only", the same for the whole playlist.
2. **Subtitles (optional)**: the languages you want, separated by commas (`fr, en`); they are
   kept next to each video. And the **Container**, as for a single video.
3. **Videos to download**: each video has its rank and title ("01 Title — duration"), which
   will name the file. Those already in the library are marked "Already downloaded" and
   unticked; "Check all" leaves them unticked. Ticked by hand, such a video is downloaded
   again.
4. "Start" or "Download later".

If a video is refused, the box stays open: the videos added are marked "Added" there, the
refused ones stay ticked.

yt-dlp, which reads playlists, only recognises PeerTube ones on the instances it knows: on
another one, the playlist is refused, and its videos are added one by one.

From the browser, the [extension](09-extension.md) does the same in one click. It also
spots the videos a tab plays, and hands them over with the page's cookies: a video from a site
where you are signed in then downloads the way the browser plays it.
