<p align="center"><img src="brand/banner.png" alt="RLC, a modern, open source media player"></p>

# RLC

**A modern, open source media player for Windows, Linux, Android phones and Android TV.**
Design based on [VLC Redesign](https://www.figma.com/community/file/1691465999134370980/vlc-redesign) by [Juxtopposed](https://www.youtube.com/@juxtopposed). Built with Rust and [Slint](https://slint.dev/) on computers, and Kotlin on Android, on top of the [libVLC](https://www.videolan.org/vlc/libvlc.html) playback engine.

**[Website](https://dimitrimabom.github.io/RLC/)**, with a player you can try in the page.

> 🇫🇷 *RLC est un lecteur de vidéos et de musique pour Windows, Linux, les téléphones Android et Android TV. Il est écrit en Rust (ordinateur) et en Kotlin (Android), et lit les fichiers avec le moteur libVLC. Tout est compris : rien d'autre à installer. Son design part de la maquette [VLC Redesign](https://www.figma.com/community/file/1691465999134370980/vlc-redesign) de [Juxtopposed](https://www.youtube.com/@juxtopposed), avec des modifications. RLC est fait avec Claude Code.*

RLC is the new version of **Pylon**, rewritten from scratch. The Python version stays in the history of this repository, under the tag `v0.2.1-alpha`.

![The player](docs/player.png)

## Download

**[Download RLC](https://github.com/dimitrimabom/RLC/releases/latest)**

| System | File |
|---|---|
| Windows 10 and 11, 64-bit | `RLC-Setup-….exe` |
| Ubuntu, Mint, Debian | `rlc_…_amd64.deb` |
| Android 7 or later, phone and TV | `RLC-….apk` |

**Windows**

- The playback engine is included. You do not need VLC, and a VLC you already have is left alone.
- It installs for the current user, without administrator rights.
- The installer is not code-signed yet, so Windows may show a warning: "More info", then "Run anyway". The SHA-256 is in the release notes.
- If you have Pylon, the installer uninstalls it. RLC takes over your library, playlists, bookmarks and settings.

**Android phone and Android TV** (first version, in French only for now)

- One file for both: open the `.apk` and allow the installation when Android asks. RLC is not on the Play Store.
- Each device is a complete player. On the same Wi-Fi, you can also send a video or a song from one to another, or play it on several at once.

**Linux** (your feedback is welcome)
- Open the `.deb` and choose Install. RLC is then in your applications menu. The engine is included.
- It needs a version from 2022 or later (Ubuntu 22.04, Mint 21, Debian 12…) on a PC with an Intel or AMD processor.
- The window animations of the Windows version are not there: your desktop animates the window. The graphics card draws the video, but decoding still uses the processor.

Something wrong? Please [report it](https://github.com/dimitrimabom/RLC/issues/new/choose). If RLC closed by itself, a report is waiting in Settings, About, Advanced. It stays on your computer until you share it.

## What it does

- Plays most video and audio files, network streams and playlists
- Subtitles (delay, size, colour, presets per series, lines shown in the seek bar), audio tracks, equalizer, picture settings, speed, chapters, bookmarks
- Library with folders, playlists, favourites, search and resume, full screen or next to the video, in seven views with a zoom (two fingers or Ctrl + wheel)
- The real waveform of a song in the seek bar, and a preview of the picture when you hover it on a video
- Music view with a glow that follows the beat, small always-visible window, queue
- Converts to MP4, MKV, MP3, M4A and WAV
- Same volume from one file to the next (off by default, in Settings, Audio)
- Plays with your phone and your TV over Wi-Fi
- Dark and light themes, sleep timer
- One-click updates
- Editable keyboard shortcuts, 10 accent colours, English and French

| Library | Music |
|---|---|
| ![Library](docs/library.png) | ![Music](docs/music.png) |

Not there yet: online subtitle search, recording, discs and macOS. RLC does not read DVD and Blu-ray discs.

## Build it

You need Windows, [Rust](https://rustup.rs/) with the MSVC toolchain, and [VLC 3](https://www.videolan.org/vlc/) installed: when there is no `vlc` folder next to `rlc.exe`, RLC uses the engine of the installed VLC.

```powershell
cd app
cargo run --release
```

To make the installer, you also need Python 3, Git Bash and [Inno Setup 6.7](https://jrsoftware.org/isinfo.php):

```sh
cd app && cargo build --release
sh ../setup/construire.sh
```

On Linux (Ubuntu 22.04), you need Rust and `build-essential pkg-config patchelf libvlc5 libvlc-bin vlc-plugin-base libfontconfig-dev libxkbcommon-dev libx11-dev libxcb1-dev`. `setup/linux.sh` then makes the `.deb`:

```sh
cd app && cargo run --release
bash ../setup/linux.sh . ..
```

The Android app is in `android/`. It needs the Android SDK and a JDK 17 or later:

```sh
cd android && ./gradlew assembleRelease
```

`setup/moteur.py` copies the parts of VLC that RLC uses. The code comments are in French; questions and pull requests are welcome in English or French.

## Help

- [Report a bug, suggest an idea or ask for help](https://github.com/dimitrimabom/RLC/issues/new/choose)
- [Discussions](https://github.com/dimitrimabom/RLC/discussions)
- Want to take part? See [CONTRIBUTING.md](CONTRIBUTING.md). Testing on other Linux distributions helps a lot.

## Credits

- **Design:** [VLC Redesign](https://www.figma.com/community/file/1691465999134370980/vlc-redesign) by **Juxtopposed**, who imagined a new face for VLC and shared the mockup with everyone. See [the video, "I Redesigned VLC After 25 Years"](https://www.youtube.com/watch?v=ERFeOgqk324) and [the YouTube channel](https://www.youtube.com/@juxtopposed).
  - From the mockup: the layout of the player, the panels and the library, the dark look, nine of the ten theme colours and the interface icons, exported from the Figma file.
  - Changed in RLC: the name, the logo, the typeface, sky blue as the starting colour, the glow that follows the music, the small window reduced to the picture.
  - If you are its author and would like something changed or removed, please open an issue.
- **Playback:** libVLC, by VideoLAN and contributors.

RLC is independent: it is not made by, affiliated with or endorsed by VideoLAN or Juxtopposed. "VLC" and the cone are trademarks of VideoLAN.

## Made with Claude Code

In the interest of transparency: the code of RLC was written with [Claude Code](https://claude.com/claude-code), the AI coding tool from Anthropic. I decide what RLC should do, try each version and ask for corrections. The code is all here for anyone to read and check.

## License

RLC is released under the **GNU GPL v3** (see [LICENSE](LICENSE)). The components in the installer and their licenses are listed in [setup/licenses/LISEZMOI.txt](setup/licenses/LISEZMOI.txt).
