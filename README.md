# Arabic Church Assistant

Made by **Sameh Welson Faragallah**.

**Website:** [samehfaragallah.github.io/arabic-church-assistant](https://samehfaragallah.github.io/arabic-church-assistant/) (العربية) · [English](https://samehfaragallah.github.io/arabic-church-assistant/en/)

برنامج مجاني للكنيسة يساعد الحاضرين ومشاهدي البث المباشر على متابعة العظة والترانيم، ويخفف عمل من يدير الكمبيوتر وجهاز العرض. يستمع إلى القس بالعربية أو الإنجليزية، وعندما يذكر شاهداً من الكتاب المقدس، أو يقتبس آية، أو يكمل القراءة في الآية التالية، أو يذكر ترنيمة من قوائم التشغيل على يوتيوب، يجدها البرنامج ويعرضها على شاشة العرض وعلى البث المباشر، تلقائيًا أو بضغطة منك. وفيه أيضًا الكتاب المقدس بترجمة فاندايك مع الإنجليزية، وكلمات أكثر من ١١ ألف ترنيمة من تسبحنا، وريموت من الموبايل. يعمل على Windows وMac، والتحميل مجاني من [آخر إصدار](https://github.com/SamehFaragallah/arabic-church-assistant/releases/latest).

Arabic Church Assistant is for churches: it helps the congregation and the livestream follow the sermon and the songs, and leaves the person at the computer much less to do. It listens to the pastor preaching in Arabic or English. When he mentions a Bible verse, quotes one, reads on into the next verse, or names a hymn, it brings it up for the projector and the livestream.

Version 4 is a new program, written from the ground up in Rust. It does what version 3 did and more, needs no Google Chrome and nothing else installed, and takes about 400 MB on the computer with everything in it: the speech model, 11,535 songs and six Bibles.

## Download

**Windows 10 or 11 (64-bit):** `Arabic-Church-Assistant-…-Windows.zip`, about 315 MB, under **Assets** in the [latest release](https://github.com/SamehFaragallah/arabic-church-assistant/releases/latest). It is the finished app, ready to run, also without internet.

1. Right-click the zip, choose **Extract All**, and put the folder where it can stay (for example in Documents).
2. In the folder, double-click **Arabic Church Assistant**.
3. Windows may say *Windows protected your PC*, because the app is new and not signed: click **More info → Run anyway**. When it asks whether the app may use the network, click **Allow** (for the phone remote, TVs and displays on other computers).

**Mac:** the Mac version is a release of its own; the newest one is under [Releases](https://github.com/SamehFaragallah/arabic-church-assistant/releases), with `-mac` in its name.

**It updates by itself:** it asks GitHub for a newer release, checks what it downloads against it, and puts it in when nobody is using the app.

### Coming from version 3

Version 3 tells you that this one is out, and leaves itself as it is. Put version 4 in a folder of its own. To bring your church's settings and lists over, close both apps, then copy from the old folder into the new one:

- `settings.json` (your settings and keys), beside `Arabic Church Assistant.exe`
- from the old `data` folder into the new `data` folder: `history`, `images`, `plan.json`, `videos.json`, `songs.json`, `english` and `usage.json`

Listening through Google is gone: it needed Chrome. The speech model on the computer or Soniox listens instead.

## What it does

- **Bible verses** go up by themselves when the pastor names them, quotes them, or reads on into the next one, in Arabic and English. A slider sets how exact a quote must be before it goes up.
- **Songs**: Tasbe7na's 11,535 songs as slides, found by name or by words, also while they are sung. A song's YouTube videos are found too, and an announced hymn from your own playlists can start by itself.
- **Bible, Lyrics, Videos, Images, PowerPoint, Sounds, Plan and History**, each a tab of the control window.
- **PowerPoint**: finds the presentations on the computer, its other drives and flash drives, the newest first. Press one to see its slides, press a slide to put it on the screen; the arrows or a clicker go on from there. PowerPoint itself is not needed.
- **Sounds**: press a sound to play it. Add files, or search YouTube, listen, and keep the sound of a video or a part of it. Each has its volume, fades, start and end: click or drag anywhere on its wave while it plays to hear that place. Export puts all of them with their settings into one file, and Import takes them in on another computer.
- **The display** for the projector, full screen on a second screen or on the only one, with many looks, fonts and ways to change slides, also in the style of the Tasbe7na app, in Arabic with English under it.
- **Phones**: a remote with a PIN for whoever runs the screen (it finds the computer's presentations, too, and becomes a clicker for them; its QR code in **Settings → Phone remote** works at once for a phone on the same Wi-Fi, and **From any network** makes one for all others), and a viewer for everyone in church (a QR code on the screen): what is on the screen and what is said, translated into 21 languages. A page of its own adds pictures from a phone, with no PIN: its QR code is in **Images**, and can be put on the screen, so that everyone shares their photos there and downloads those of others.
- **A phone as the microphone**, for a computer that has none: such a computer shows a QR code when the app opens (on others: **Listen to → A phone's microphone**, or **Settings → Listening**). Scan it, press the button on the page that opens, and the app listens to the phone. Nothing is installed on it; it stays near whoever speaks, with the page open. On an iPhone it should go on with the screen off. An Android phone silences a page's microphone when its screen is off, so there the page makes the screen black instead. Both need the internet.
- **TVs and livestreams**: the display in a browser, for OBS, ProPresenter, a Chromecast or another computer.
- **English or Arabic**, the whole app.

## What it listens with

| | Cost | Internet |
|---|---|---|
| **Sameh's AI Speech Model**, on the computer itself (comes with the app) | free | not needed |
| **Soniox**, a service on the internet | about $0.12 an hour, with your church's own key | needed |

Sameh's AI Speech Model was trained on about 1,170 hours of church Arabic and English. On recordings kept out of its training, it wrote these many words wrong out of 100:

| | Sameh's model | Soniox (live) |
|---|---|---|
| Egyptian sermons | 4.2 | 5.4 |
| Bible readings | 0.6 | 3.9 |
| Egyptian worship songs | 4.2 | 38.1 |
| Singing in a church | 19.7 | 40.2 |

It runs on the graphics card when there is one that suits it, else on the processor (one with AVX2, as in most computers of the last ten years).

## What it sends

- **To the developer**, on unless you turn it off (**Settings → Listening → Send statistics to help app development**): when a recording ends it goes to Sameh Faragallah, who makes the app, with that day's log and history, the computer's name and hardware, and the app's settings (never a key or the phone remote's PIN), so he can hear what went wrong and make the app better.
- **To Soniox**, if you choose it: the sound while it listens.
- **To Google**: words to be translated, when a phone asks for a translation. **To YouTube**: searches and videos.
- **Through Cloudflare**, over a temporary address: it is asked for as the app starts, ends when the app closes, and leads nowhere until you show one of its QR codes. Cloudflare takes some seconds, on busy days some minutes, before a new address can be opened; no QR code is shown before that. The phone remote uses it if you turn on **From any network**; so do the page that adds pictures from a phone, and the sound of a phone that is the microphone (about 50 MB an hour). Each has a code of its own, and only its QR code leads to it. Whoever opens the pictures' page can add photos, and see and download the ones added since the code was shown. Under the code you can choose today's pictures, all of them, or none instead. Photos are given without the note of where they were taken.

## English under the verses

The NKJV through API.Bible with the key that comes with the app; the NIV, ESV and more can be chosen; the KJV, ASV, BSB and WEB are in the app and need no internet. A church can use its own keys in **Settings → English on screen**.

## Building it

With [Rust](https://rustup.rs) on Windows (and its C++ build tools):

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\get-model.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File tools\package.ps1
```

The first line gets the speech model (it is too large for the repository), the second builds the app and puts it into `dist\Arabic Church Assistant`. On a Mac: `bash tools/build-mac.sh arm64` (or `x64`), which gets the model by itself. The first build also fetches Cloudflare's `cloudflared` once (the version in `tools/cloudflared.json`) and checks it against the SHA-256 Cloudflare publishes.

`crates/` holds the program's parts: `app` (the program), `shell` (its windows), `console`, `settings`, `display` and `welcome` (what is in them), `speech` and `detect` (listening), `quotes`, `director`, `songs`, `text` and `brain` (what goes up and when), `server` (phones, TVs, the old web display), `media`, `net`, `video`, `sounds`, `picture` (photos the right way up) and `zip`. `vendor/` holds four drawing libraries with our changes, `web/` the pages for phones and TVs. `python tools/alltests.py` runs the tests; some need a recording that is not in the repository and are left out without it.

Version 3, on Electron, is in this repository's history: its last state is commit `8655cfb`.

## Credits

Smith & Van Dyck Arabic Bible (public domain); KJV, BSB, WEB and ASV (public domain); NKJV and NIV from API.Bible; ESV® text from the ESV API (Crossway), each used under its terms. Songs: Tasbe7na's database (`data/songs.db`), included with Tasbe7na's permission. Speech: Sameh's AI Speech Model, Cohere Transcribe 2 Nano (Apache-2.0) trained further by Sameh Welson Faragallah, run by [SamehASR](https://github.com/SamehFaragallah/SamehASR) (MIT). Voice detector: Silero VAD (MIT). Windows drawn with [iced](https://github.com/iced-rs/iced) (MIT). Temporary addresses for phones: [cloudflared](https://github.com/cloudflare/cloudflared) by Cloudflare (Apache-2.0), as Cloudflare released it.
