# QA: the old pages in a browser against the Rust program (21 Dec 2026)

The program: `target\w-app\fast\arabic-church-assistant.exe --headless --data target\w-app\qa-data --port 5250
--host 127.0.0.1 --offline --speech off` (qa-data's settings.json before the first start: recordService, sendReports,
autoUpdate, remoteTunnel, displayAutoOpen off, settingsVersion 5; the PIN made by the program). Pages opened in the
desktop app's built-in browser (Chromium). Each row: step, result, fault, fix or "open".

## 0. Start
| step | result | fault | fix |
|---|---|---|---|
| build (`cargo build --profile fast -p aca-app --target-dir target/w-app`) | up to date (built 3:32 PM) | - | - |
| start, banner, `GET /api/status` | banner as NOTES; status: speech ready, listening false, input mic | - | - |

## 1. Console: welcome, Bible, plan, songs
| step | result | fault | fix |
|---|---|---|---|
| `/` loads (welcome first) | welcome: language page -> English; 5 pages (What the app does, Search, Images, Phone remote, Help) with the 3-s wait; Start closes it; settings.json gets uiLang "en", welcomeSeen true. Every load request 200 (pages, scripts, fonts css, /api/model, settings, songs, images, lyrics, status, events, bibles ar + 4 en, song-passes, phrases). No console error | - | - |
| Bible tab: book (John), chapter 3, verse 16 | the chapter's verses listed; click -> /display shows John 3:16 with tashkeel + KJV | - | - |
| Next / Next / Prev | 3:17, 3:18, 3:17 on /display | - | - |
| passage (click 5, shift+click 7) | 3:5-7 with raised numbers | - | - |
| top search: "Romans 8:28", Enter | BIBLE row, Enter shows it | - | - |
| top search: Arabic words of John 1:1 | 5 songs, 2 verses (John 1:1 first), 2 videos of the database, YouTube: "YouTube could not be searched: YouTube could not be searched (io: … refused …). Is this PC online?" (the old server's 502 text, doubled by the page as before) | - | - |
| Plan: 3 references added, Next in plan x3, Show #2 | /api/plan items in the old shape (text/id/title ""), N goes down the list, Show puts it up | - | - |
| English under the verse | every `/api/verse-en` answers 502 "Choose the API.Bible translation…": settings default to API.Bible (NKJV) and there is no key: the old app's folder has `bible-keys.json` (keys that come with the app), RUST has none. The page falls back to the KJV on this PC, as before | not a code fault: packaging must bring `bible-keys.json` into the app's folder (and offline it would fail anyway) | open (packaging) |
| Lyrics tab: search a hymn by name, open it, Show from the start, next slide (button and → key) | 11,535 songs; 6 slides; slide 1, 2 on /display, in step with the console's preview | - | - |
| console Next button with a song up | puts the verse after the last verse shown (Psalm 23:4): `step()` is the page's and ignores songs; → key moves the slide. Same page code as the old app | - | - |
| Videos tab: YouTube search | "YouTube search didn't work: YouTube could not be searched (io: … refused …). Is this PC online?" (502, the page's normal message) | - | - |
| Videos tab: Our playlists / Video database / Playlists and channels | "No playlists yet…"; the database (2,450 from 3 lists in the scratch songs.json) finds 2 for the words; lists section shows "2,450 hymns from 3 lists". Play not pressed (it would load YouTube in the browser) | - | - |
| Images tab: upload (file input), choose, Show on screen | `/api/images` lists it, `/images/<name>` serves it, screen {type: image}; the preview shows the picture | - | - |
| History tab | 11 rows "went on the screen", newest first, each once, with how (Bible tab, search, plan, next/previous); a row puts it back; export 200 text/plain with the old file name | - | - |
| Clear, Back, Back, Hold (click), Hold (H key) | clear -> Romans 8:28 -> the picture (the back stack); hold on/off, the console's `holding` class follows the `hold` event | - | - |
| Live: typed sentences (the page's rules) | Romans 5:8 card, not shown over a picture (3.4.28 rule); after Clear, John 11:25 went up by itself and reached /display | - | - |
| console errors over the whole walk | none but the 502s of `/api/verse-en` (no key, offline) and `/api/youtube/search` (offline), both handled by the page | - | - |


## 2. /display in a second tab
| step | result | fault | fix |
|---|---|---|---|
| verse, passage, message (title + text), song slide, picture, clear from the console; /display's own `screen` events logged with what is visible 0.9 s later | each one visible in turn (verse with tashkeel + reference + KJV; passage with raised numbers; message; slide + song name; the picture layer; empty after clear) | - | - |

## 3. /settings
| step | result | fault | fix |
|---|---|---|---|
| every section loads | 12 sections with content (Language, Listening, English, Detection, YouTube videos, Display, Display screen, About, Preview, Ideas and problems, Phone remote, Viewer); only failed requests: `/api/update`, `/api/tunnel` 404 (net) | - | - |
| font Cairo, text size 1.3 | `/api/settings` and qa-data's settings.json have them; /display's text took `Cairo` at once (`settings` event); `/fonts/cairo.css` answers "/* font not downloaded yet */" offline: the scratch data folder has no `fonts\` (the old server also reads only DATA\fonts) | - | - |
| interface Arabic, then English | the page reloads itself in Arabic (lang ar, Arabic headings), uiLang "ar" saved; font + size still there after the reload; back to English the same way | - | - |
| net seams on this page | Updates row: shown with no state on load (GET 404, not JSON, swallowed); Check now -> "Looking for a new version…" stays for good (POST 404). Tunnel: "From any network" shows its text, no state. No error shown, no broken page | expected until net is joined (net answers `{state:'off'}` in a checkout, hiding the row) | open (net) |
| Listening section | offers Google ("Needs Google Chrome") as in the old page; the Rust server takes any choice but Soniox as the model on this PC (`speechwire::provider`) | differs from the old server by design (no Google) | - |

## 4. /remote, /viewer, /cast
| step | result | fault | fix |
|---|---|---|---|
| /remote, a wrong PIN | "Wrong PIN. It is shown in Arabic Church Assistant → Settings → Phone remote." | - | - |
| /remote, the scratch PIN (read in the page from `/api/remote/pin`, never shown) | Connected · On this PC; the console's cards (Found while listening · 2) and the plan (3) listed | - | - |
| a verse typed on the phone with no console open | "Sending…", then "Sent to the console." and nothing on the screen: the typed command needs the console page's rules, as in the old app (its console window was always open). The native console must answer `remote` commands the same way | expected while no console runs (headless) | - |
| the same with the console open in another tab | "On screen: Romans 12:1", reaches /display | - | - |
| a hymn typed on the phone | "Found 2 in the video database: press ▶ on the one you want." (Play not pressed: YouTube) | - | - |
| Videos tab: YouTube search | 502 -> the page's "Nothing found." (as the old page) | - | - |
| Videos tab: the database search (`find-songs`) | "From the video database · 2" | - | - |
| Next slide (song from the console), Clear | slide 1 -> 2 of 6; clear; /display followed | - | - |
| /viewer (no PIN) | Connected · On this PC; follows the screen (Psalm 91:1 put up by the console); no failed request | - | - |
| /cast | loads ("No TV found yet…"), no failed request, no console error | - | - |

## 5. The net seams (404) as the pages see them
| step | result | fault | fix |
|---|---|---|---|
| Settings → Updates (GET `/api/update`, POST `/api/update/check`) | see section 3: row shown with no state; "Looking for a new version…" stays | none in the server: 404 "Not found" (text/plain) until net is joined | open (net) |
| Settings → Phone remote → From any network (POST `/api/tunnel` start) | "It could not start: Unexpected token 'N', "Not found" is not valid JSON"; the switch goes back off; remoteTunnel stays false | same | open (net) |
| Settings → Ideas and problems (POST `/api/feedback`) | not sent (a form to the developer); by the page's code a 404 shows "HTTP 404" in red under the form | same | open (net) |
| `/api/reports` | called by no page of web/ or web-dev/ (the HP's reports page only) | - | - |
| the console, /display, /remote, /viewer, /cast | call none of the seven routes; nothing breaks | - | - |

## 6. The live path (the real engine, church_cut.wav, play false)
Safe by the code, checked first: `Speech::new` starts with listening false; listening is turned on only by `POST
/api/listening` (operator), the phone's `listen-on` (PIN) and `POST /api/speech/input {kind: file}` (the file set
first, then listening on); the console turns it on only by its button or the L key (no key pressed in the console during
this part); at the file's end speech.rs puts the input back and turns listening off at the "ended" report, and the engine
opens the microphone only 0.5 s after the file's last frames are used; while not listening the pipeline runs no voice
detector, cuts no sentence; the recorder never records a file input, and recordService is off in qa-data.
| step | result | fault | fix |
|---|---|---|---|
| restart without `--speech off` | engine ready on the graphics card (RTX 4070), listening false, input the default mic (for its level only) | the engine was started twice: it loaded the model, then 47 ms after "ready" it was stopped and loaded again (log: ready, "(speech engine exited, code 0)", starting, loading, ready). Cause: the server's `start_speech` set the input before the config, and `Speech::set_input` starts an engine that is not running, so it started with the default config (no model folder) and `set_config` (a new model folder) restarted it. The old server set the config first and the input only when it differed. A Soniox church would start three times (the key restarts it too) | fixed (below) |
| `POST /api/speech/input {kind: file, path: church_cut.wav, play: false}` | state listening, input the file, file starting; nothing through the speakers | - | - |
| the console's Live tab (its own EventSource logged) | 9 sentences: Isaiah 9:6's words sung (20 s, 35 s), «وهو مجروح لأجل معاصينا» (38 s), «مسحوق لاجل اثامنا تأديب سلامنا عليه وبحبره شفينا» (44 s), then the hymns after; the page's rules made: Song heard «ليك المجد يا فادينا» (the chorus), Quoted Isaiah 53:5 ("Card only": quotes are cards by default), Song heard «كلنا كغنم ضللنا» (slide 6). Nothing went up by itself (quotes off, song follow off: the defaults) | - | - |
| the file's end | at 83.4 s: listening false and the file ended in the same instant, input back to the mic, the last sentence of the file flushed; `/api/speech` after: ready, listening false, recording false; no recordings folder; 9 `heard` history lines, all the file's | - | - |
| Show on the Isaiah 53:5 card | `screen` show by=card; /display shows Isaiah 53:5 with tashkeel | - | - |
| the fix (crates/server/src/speechwire.rs `start_speech`; line in crates/server/NOTES.md) | tests: `cargo test --profile fast -p aca-app -p aca-server -p aca-media --target-dir target/w-app`: 34 passed, 0 failed (engine.rs with the real model 36 s, pages.rs 24 s). Restarted: one "Speech engine 4.0.0 started.", one model load, ready, listening false | - | fixed |
| the live path again on the fixed build | the same 9 sentences (cut points a little different around 9:6/53:5); cards Quoted Isaiah 9:6 ("in the plan": it was in the scratch plan) and Quoted Isaiah 53:5; `POST /api/viewer {action: live}` gives the phones' Live lines; at the end listening false with the file's end, input the mic, recording false | - | - |

## Summary (4:00 PM)
- Steps tried: 47 rows above (the welcome, every console tab, the Bible, plan, songs, videos, pictures, history, clear,
  back, hold, typed sentences; /display beside it; /settings with font, size, Arabic and back; /remote with a wrong and
  the right PIN; /viewer; /cast; the seven net routes; the live path twice).
- Faults in the Rust program: 1 found, 1 fixed (the speech engine started twice at every start: aca-server).
- Open, not in this program's code: `bible-keys.json` is not in the Rust app's folder (packaging); the net seams as the
  Settings page shows them (net); phone commands typed on the phone wait for a console page (the native console must
  answer `remote` commands as app.js does).
- Differences from the old server, by design or harmless: Google in Settings means the model on this PC; the YouTube
  error names the io error instead of node's; `/api/status` lists the network addresses even when started with
  `--host 127.0.0.1` (test runs only).
- Nothing left running: the program quit (exit 0, ports 5250/5643 free); the browser tabs closed.
