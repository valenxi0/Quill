# Quill

[![Ko-fi](https://img.shields.io/badge/Ko--fi-FF5E5B?style=flat-square&logo=kofi&logoColor=white)](https://ko-fi.com/R2I828JQB1) [![X](https://img.shields.io/badge/X-%40valenxi-181717?style=flat-square&logo=x&logoColor=white)](https://x.com/valenxi)

Offline voice dictation for 64-bit Windows 10 and 11. Hold a shortcut, speak, and release to paste into the app you are using. Setup needs no admin prompt and downloads the models once. The installer is not code-signed, so Windows may warn. After that, recognition and cleanup run on your PC.

[Download Quill](https://github.com/valenxi0/Quill/releases/latest/download/Quill-Setup.exe) · [Setup guide](docs/SETUP-GUIDE.md) · [Changelog](docs/CHANGELOG.md) · [Troubleshooting](#troubleshooting)

[![Watch the 31-second Quill launch video](docs/media/launch-poster.jpg)](docs/media/quill-launch.mp4)

![Quill Home](docs/screenshots/settings-home.webp)

Screenshots show sample data and the default shortcuts.

## How to use Quill

- Hold **Ctrl+Alt+M**, then release to paste. Esc twice within a second cancels.
- Toggle: press once to start and again to finish.
- Hold or lock: hold to talk, or tap twice to keep going. One quick tap pastes nothing.
- The shortcut can be a mouse side button, or Right Ctrl or Right Alt alone. Dictate without cleanup pastes the words as spoken.
- Sketch, **Ctrl+Alt+S**: talk while you mark the screen. Hold Shift and move to draw. Press again to paste the shots and what you said.
- The pill, on the Dictation page: Bars, Waveform, Dots, or Glow.

![Recording pill choices](docs/screenshots/settings-pill.webp)

![Quill Dictation](docs/screenshots/settings-dictation.webp)

![Quill Sketch](docs/screenshots/settings-sketch.webp)

Live preview, under More on the Dictation page, shows the words as you speak. Say "press enter" to send, once that option is on. The window stays dark, including the title bar.

Parakeet and S1-mini are the default. S1-mini cleans English: Verbatim, Casual, Polished, or Compose, and a different style for an app you pick. Whisper Tiny, Base, Turbo, and Cohere Transcribe are also available.

![Quill Writing](docs/screenshots/settings-writing.webp)

In the middle of a sentence Quill starts lowercase and drops a full stop the sentence does not need. In a terminal it writes spoken commands as commands. Say an emoji name and then "emoji", such as "thumbs up emoji", to type it. Add vocabulary for names, or snippets for text you repeat. An entry for one app overrides the same entry for all apps.

![Quill Vocabulary](docs/screenshots/settings-vocabulary.webp)

## Privacy

Quill processes audio in memory and discards it after transcription, unless you turn on Keep recordings. Recognition and cleanup do not send audio or text to a server. Downloads and update checks need an internet connection.

Sketch screenshots are saved on your PC, in `%LOCALAPPDATA%\Quill\Sketches`, for 24 hours by default. Under **Dictation > Sketch**, choose 1 hour, 24 hours, or 7 days. The setting also applies to existing Sketch folders. Quill checks for expired folders on launch and every five minutes while running.

**Capture** lets you keep only marked screens, include clicks, or also include the starting screen and settled changes (Automatic). Quill skips similar screenshots and prioritizes marks. With a manual capture mode and no screenshots, it pastes just your words.

**Paste format** controls the attachments. Choose Overview for one sheet, Individual screenshots for separate images, or Screenshots with zooms for extra close-ups. Overview keeps the individual files in the same folder. Terminals receive paths to the selected images.

Insights store counts on your PC, including words dictated and the app you used. Transcript history is off by default. If you enable it, Quill keeps what it heard and what it pasted on your PC for a day, a week, or a month (a day unless you change it). You can search it and redo any entry in another style. Keep recordings, also off by default, saves the audio with each entry so you can play it back. A recording is deleted together with its entry. You can turn both features off in Settings.

## Build and contribute

Quill uses Rust and Tauri, with React and TypeScript for Settings and the recording overlay. See [Development](docs/DEVELOPMENT.md) for build instructions, bug reports, and pull requests.

Quill is [MIT licensed](LICENSE). Bundled runtimes and downloaded models have their own licenses, listed in the development guide and in Settings under More.

## Troubleshooting

If Windows 11 says **"Smart App Control blocked an app"** when installing or opening Quill, you can turn it off under **Windows Security > App & browser control > Smart App Control settings > Off**, then retry. This disables that protection for all apps. Updated Windows versions let you turn it back on; older versions may require a Windows reset or reinstall. See [Microsoft's Smart App Control FAQ](https://support.microsoft.com/en-us/windows/security/threat-malware-protection/smart-app-control-frequently-asked-questions).

For other installation, microphone, or shortcut issues, see the [setup guide](docs/SETUP-GUIDE.md#troubleshooting).


### Experimental Sketch delivery

Launch Quill with `QUILL_SKETCH_FILE_PASTE=1` to try sending multiple saved images as one file list to T3 Code or T3 Code (Nightly) on Windows. This is off by default. A failed file-list write falls back to individual images. Once a paste is attempted Quill cannot confirm attachment receipt, so check the composer before sending. The screenshot folder remains available for recovery.
