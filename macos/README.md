# Arabic Church Assistant for Mac

The Mac version is its own download (its own release on GitHub), so nobody downloads the other computer's files. The
code is the same as the Windows version's; only what is around it differs (a Mac app instead of a Windows folder).

## What works on a Mac

- Listening with **Sameh's AI Speech Model** on the Mac itself (since 3.4.30; free, no internet needed while listening):
  Automatic downloads it by itself (about 0.3 GB, into Application Support) on any Mac with an Apple chip, and on an
  Intel Mac with 6 GB of memory or more. SamehASR, which runs it (on the Mac's graphics, else the processor), is inside
  the app.
- Listening with **Google** (free; needs Google Chrome on the Mac) or with **Soniox** (paid, with the church's own key).
- Everything else: the display on the projector, the phone remote, OBS and displays on other computers, the Bibles and
  hymns, Back and Hold, the history of each service.
- Not on a Mac yet: listening to the Mac's own sound (a Mac can't without extra software).

It needs macOS 14 or newer on a Mac with an Apple chip (M1 and newer), or macOS 13.4 or newer on an Intel Mac.
Settings, history, logs and recordings are kept in `~/Library/Application Support/Arabic Church Assistant/data`, and the
speech model in `~/Library/Application Support/Arabic Church Assistant/models`.

## Build it (on a Mac, about 10 minutes, with internet)

1. Xcode, or only its command line tools: `xcode-select --install`.
2. Rust, which builds SamehASR (the program that runs the speech model) for the Mac, once:
   `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y`, then open a new Terminal window.
   (`SAMEHASR_SRC=<folder>` builds it from a copy of its source on the Mac instead of GitHub's.)
3. This folder on the Mac: `git clone https://github.com/SamehFaragallah/arabic-church-assistant.git`, or a copy of it.
4. In Terminal, in the folder:

   ```
   bash macos/build.sh arm64
   ```

   The zip is in `dist/`: `Arabic-Church-Assistant-<version>-Mac-AppleSilicon.zip`. For Intel Macs: `bash macos/build.sh x64`
   (on a Mac with an Apple chip this needs Rosetta: `softwareupdate --install-rosetta`).

## Signed with your Developer ID and notarized: no warnings on any Mac

With an Apple Developer account, once:

1. A **Developer ID Application** certificate in the Mac's keychain: Xcode → Settings → Accounts → your team →
   Manage Certificates → **+** → Developer ID Application. Its full name is shown by
   `security find-identity -v -p codesigning`.
2. Let the Mac send the app to Apple to be notarized: make an app-specific password at account.apple.com
   (Sign-In and Security → App-Specific Passwords), then run the line below. It asks for that password and keeps it
   in the Mac's keychain, under the name ACA.

   ```
   xcrun notarytool store-credentials ACA --apple-id YOUR_APPLE_ID --team-id YOUR_TEAM_ID
   ```

Then, for each new version:

```
MAC_SIGN_ID="Developer ID Application: Your Name (YOUR_TEAM_ID)" MAC_NOTARY_PROFILE=ACA bash macos/build.sh arm64
MAC_SIGN_ID="Developer ID Application: Your Name (YOUR_TEAM_ID)" MAC_NOTARY_PROFILE=ACA bash macos/build.sh x64
```

Without `MAC_SIGN_ID` the app is signed "ad hoc": it works, but the first time each Mac says it can't check who made it.
Then: System Settings → Privacy & Security → **Open Anyway** (or, in Terminal,
`xattr -cr "/Applications/Arabic Church Assistant.app"`).

## Try it before it goes on GitHub

1. Double-click the zip, drag **Arabic Church Assistant** into **Applications**, open it.
2. Allow the microphone when the Mac asks.
3. Settings → Speech recognition: **Automatic**, and the microphone. The card at the bottom right shows Sameh's AI
   Speech Model downloading (Google listens meanwhile), then that it is ready.
4. Start listening and say "John 3:16": the verse comes up. Settings → Speech engine says where the model runs (the
   graphics card, or the processor).
5. Quit (⌘Q). Activity Monitor should then show no `python3`, no `SamehASR` and no Chrome started by the app.

Then put the zips on the Mac release on GitHub (its own release, not the Windows one).
