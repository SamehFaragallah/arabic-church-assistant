# Trying the Sounds tab (23 Dec 2026)

Everything here runs on this computer, on a hidden desktop, with nothing to be heard. Needed: Python with numpy and
websocket-client, ffmpeg. Build first (a build folder of your own):

    tools/low.sh cargo build --profile fast -p aca-app --target-dir target/<yours>
    tools/low.sh cargo build --profile fast -p aca-qa --target-dir target/<yours>
    tools/low.sh cargo build --profile fast -p aca-shell --example hidden --target-dir target/<yours>

## The tab in the real program: `flow.py`

    python tools/sound/flow.py target/<yours> <scratch folder>                  files, play, options, hand, quit, missing
    python tools/sound/flow.py target/<yours> <scratch folder> look             pictures in four window sizes
    python tools/sound/flow.py target/<yours> <scratch folder> youtube          the YouTube window (needs the stand-in, below)

It makes a file of every kind with ffmpeg, starts the program under the robot (crates/qa; ports 5400 and 5401) and presses
the tab as a person does. `LANG_=ar`: in Arabic. `ICED_BACKEND=tiny-skia` or `wgpu`: the way it is drawn
(`python tools/twoways.py --folders <one>/shots <other>/shots` compares two runs). The places it presses are those of this
PC's screen (2560 x 1369 at 150 %).

The speakers: `ACA_SOUNDS_OUT=silent` opens the real ones and gives them silence (the time from a press to the first sound is
then a real one), `none` opens none, `missing` is a PC without any. With `--speech off` or `silent` it is `none` by itself.

## A stand-in for YouTube: `standin.py`

    python tools/sound/standin.py 5410 <folder>

It serves a player with the parts of YouTube's that `web/sound.html` uses (`player.js`, `embed.html`): the sound and the
picture apart, in chunks, only so far ahead, begun anew after a jump, as YouTube feeds its own through Media Source
Extensions. The first letters of a video's id say how it behaves (see the head of `standin.py`): AAC, a slow line, an
advertisement first, no pieces at all, refused at once or only when it is to begin. The program takes it in YouTube's
place with `ACA_SOUND_PLAYER=http://localhost:5410/iframe_api.js`.

`try.py` goes through the page alone, in the web view of `crates/video/examples/youtube.rs` started with
`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=<port>` (`cdp.py` presses it), and `compare.py` says how many
frames a kept sound is off from the part that was chosen.

**YouTube itself**: without a sign-in it asked this PC for one ("Sign in to confirm you're not a bot"), at times only when the
video was to begin. With the user's own (23 Dec, 11:20 AM, at their word: a scratch copy of the browser profile of their
copy, muted and hidden, deleted after) it works: 5 s of a video exact in 1.6 s, all of a song of 5:22 in 12 s, Opus as
YouTube has it (137 kb/s). What it does and the stand-in did not: it says a video's length in whole seconds, up to one too
many, until it plays (`round...` in the stand-in does so now).
