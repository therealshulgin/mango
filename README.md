<div align="center">

<img src="src/assets/mango-logo.png" alt="Mango Logo" width="132" />

# Mango

### Your all-in-one, Nintendo-inspired Recomp OS.

Everything in one place: a fast, lightweight library, settings manager & updater for static Nintendo Switch, Switch 2, Nintendo 64, Super Nintendo and NES PC recompilations, and emulation.

[![Version](https://img.shields.io/badge/version-0.8.3-FF6B4A?style=for-the-badge)](https://github.com/therealshulgin/mango)
[![Platform](https://img.shields.io/badge/platform-Windows%20%7C%20Linux%20beta-0EA5E9?style=for-the-badge)](https://github.com/therealshulgin/mango)
[![Stack](https://img.shields.io/badge/Tauri%20v2-Rust%20%2B%20React-F59E0B?style=for-the-badge)](https://tauri.app/)
[![License](https://img.shields.io/badge/license-MIT-22C58B?style=for-the-badge)](LICENSE)
[![Languages](https://img.shields.io/badge/UI-EN%20%7C%20FR-6366F1?style=for-the-badge)](#)

**English** · [Français](README.fr.md)

<img src="docs/screenshots/home-en.jpg" alt="Mango home screen: a Switch 2-style carousel, with games of six consoles" width="49%" />
<img src="docs/screenshots/catalog-en.jpg" alt="Mango catalog: recompilations for six consoles, with their official covers" width="49%" />

</div>

---

## What is Mango?

**Mango** brings all your native PC static recompilations (*Tears of the Kingdom*, *Donkey Kong Bananza*, *Mario Kart World*, *Super Mario Odyssey*, *Ocarina of Time*, and more) together in a single, snappy **~11 MB native app**.

Inspired by Nintendo's console home screen and modern emulator frontends, Mango lets you **launch, configure, mod, back up, prepare, and update** your recompilations without ever digging through folders, terminals, or `.ini` files.

---

## Features

### Console-Inspired Library & Multi-Drive Discovery
- **Only the Consoles You Play** - The Switch and the Switch 2 by default. The Nintendo 64 and the Super Nintendo, their recomps and their emulation, are turned on in **Consoles**, in the settings, as are the NES, GameCube, Wii and Wii U. Any console can be turned off.
- **Switch 2 Carousel, Grid, Favorites, Groups, Album & Activity Log** - Dark & Light themes, optional Switch UI sound effects, selectable **Nintendo / Xbox / PlayStation** controller glyphs, per-game favorite stars (`Y` / `F`), local progress status (*Backlog / Playing / Completed / 100%*), a **Random game** picker, Switch-style custom **Groups**, a built-in **Screenshot Album** across emulators & recomps, gamepad-friendly sorting (**Default / Recent / Playtime / A–Z**), a local **Activity Log**, and instant **English / French** switching.
- **Guided First Launch** - A few screens get Mango ready: the install folder, with the room left on each drive, your dump folders, the recomps already installed, then the consoles to emulate, of those whose games were found. Mango finds it all on your drives, and a controller is enough to go through.
- **Universal Recursive Scanner** - Point Mango to one or more folders across any drive (or click **Auto-detect drives**) to automatically detect installed recomps, versions, executables, saves, mods, and `.ini` files.
- **Unplugged Drives & Broken Games** - Games stored on external SSDs stay in your library with a **Drive unplugged** badge until the drive is reconnected. A game whose files went missing while its drive is plugged in (deleted, or quarantined by an antivirus) shows **Files missing** instead, and a **Reinstall** button puts the same recomp back into its folder, keeping its play time, cover and saves.
- **Seamless Windows Launching** - Automatic UAC elevation handling for executables requiring admin rights, real playtime tracking, and a stop button that lets the game write its save first. Holding - and + on the controller (Select and Start) does the same.
- **Portable Mode, Profile Transfer & Strict Offline Mode** - Place an empty `portable.txt` file next to `Mango.exe` for a self-contained `data/` folder, **Export / Import portable `.zip` profiles** (PC ↔ Steam Deck: preferences, groups, custom presets, favorites, progress, and custom covers — never ROMs or API keys), and toggle **Strict Offline Mode (Airplane Mode)** to block 100% of outbound network requests.

### Global Graphics, Presets & DLSS / FSR 4 Runtime Vault
- **Global Overrides ("Let game decide" vs "Override")** - Set display mode, resolution, aspect ratio, FPS cap, V-Sync, HDR10, upscaler (DLSS / FSR 3.1 / FSR 4), DLSS Preset (`K / J / M / L / E`), Frame Generation, Low Latency (Reflex / Anti-Lag 2), FPS overlay, anisotropic filtering, **game language, button prompts, and audio channels** once and apply them across all compatible recomps automatically on launch - or exclude specific games individually.
- **1-Click & Custom Presets** - Instantly switch between *4K DLSS Quality*, *1440p 120 FPS*, *Handheld 40 FPS*, or *Let games decide*, or save your own custom profiles (e.g. *4K OLED HDR*).
- **DLSS & FSR 4 Runtime Vault** - Harvest your newest `nvngx_dlss.dll`, `nvngx_dlssg.dll`, and AMD FSR 4 DLLs from installed games (or import local `.dll` files, modified builds included: each game's original is kept and one click puts it back), inspect exact PE versions, and deploy them across your entire library in one click.
- **DLSS 5 in the Emulators (Windows, GeForce RTX)** - Choose the folder of your own ReShade, Deep Fried Chicken and NVIDIA files: Mango recognizes them, says what is missing and whether they fit your card, then runs neural rendering in Lichii, Eden, Cemu, Dolphin and gopher64, light, normal or strong. The files sit beside the emulator for the game only, and its folder is as before once you leave. Mango provides none of them.

<p align="center">
  <a href="https://therealshulgin.github.io/mango/dlss5/"><img src="docs/dlss5/comparison.webp" alt="Ocarina of Time on Switch 2, DLSS 5 off then on" width="720" /></a><br />
  <sub><a href="https://therealshulgin.github.io/mango/dlss5/">Drag the handle yourself to compare</a></sub>
</p>

### Built-in Mod Manager & Save Backups
- **Per-Game Mod Manager, Drag-and-Drop & Shader Cache Purge** - Toggle mods on/off, drag-and-drop `.zip` or folder mods straight into the drawer (with automatic Atmosphere `atmosphere/contents/<TitleID>` unwrapping for Switch 1 & 2, isolated disabling outside Dolphin/Cemu/Switch engine trees, and `totk.ini`/`dkb.ini` load order sync), view grouped Switch base/updates/DLC files, inspect per-game storage usage, and purge per-game shader caches in one click.
- **Save Backups, Auto-Protection & Shared-Folder Sync** - Create timestamped `.zip` save snapshots with custom notes, restore safely in one click (automatically creates a `pre-restore` snapshot first), rely on **automatic `pre-update` backups**, and optionally sync saves across Windows PC & Steam Deck via your own Syncthing, OneDrive, Google Drive, or NAS folder (SHA-256 verified, 100% local).

### Emulated Nintendo 64 & Super Nintendo Games
- **One switch** - Turn on the Nintendo 64's **Emulation** in **Consoles**, in the settings: the N64 ROMs of your dump folders join the library with clean titles and their original boxes, and Mango installs the **gopher64** emulator for you. It downloads a pinned, tested version from gopher64's official releases, checks its SHA-256 and its code signature, and keeps it in its own portable folder. Saves from a gopher64 you used before are copied over.
- **Never shown, just played** - A game opens straight in full screen. The controllers plugged in, Switch controllers included, go to players 1 to 4, with A and B where they sit on the N64 controller. The global graphics settings apply (display mode, 16:9, V-Sync) and the internal resolution follows your screen. Quitting the game (- and +, or Esc) brings you back to Mango, with play time counted.
- **The Super Nintendo through ares** - Its **Emulation** switch brings the SNES ROMs of your dump folders, `.sfc`, `.smc` or zipped, into the library with their original boxes, and Mango installs the **ares** emulator: a pinned version from its official releases, checked by its SHA-256, without its 5,000 shaders. The controllers plugged in are bound by their place (B at the bottom on a Switch controller), the first one also on the keyboard. A game opens straight in full screen; - and + together, Home, Guide or Esc brings you back to Mango. Each game keeps its saves in a folder of its own, backed up like a recomp's.
- **Recomps and emulation side by side** - An emulated game stays beside its recomp, with its **Emulation** pill, and its page points to the recomp when the catalog has one, found by cartridge ID in every region. The tabs of these consoles filter **All / Recomps / Emulation**.
- **Per-game saves** - An emulated game's backups hold its own saves only, never the other ROMs' saves next to them.
- One emulator per console, chosen by Mango: no plugins, no per-game tweaking. Mango provides no ROMs: use dumps of your own cartridges.

### NES, GameCube, Wii & Wii U
- **Off until you turn them on** - Their recomps and their emulation each have a switch in **Consoles**, in the settings. Only the Switch 2's emulation is still marked **Experimental**.
- **The NES, in recomps and in emulation** - Seventeen recomps, among them *Super Mario Bros.*, *The Legend of Zelda*, *Metroid* and *Mega Man* 1 to 6. Mango finds the dump each one wants in your folders, puts it in its place and starts the game past its launcher. The rest of your NES ROMs, zipped or not, join the library with their original boxes and play through **ares**, like the SNES ones.
- **Super Mario Galaxy 2, built from your own disc (Windows)** - **FaceShip**, the first Wii recomp, takes your American copy (`.iso`, `.wbfs`, `.rvz` or an extracted folder). Mango checks the image before anything is written, lays an encrypted one out with its own Dolphin when you bring no key, follows the build, then opens the game in full screen.
- **GameCube recomps on your own disc** - Eleven projects, among them *Twilight Princess*, *Super Smash Bros. Melee*, *Luigi's Mansion* and *Paper Mario: The Thousand-Year Door*. Mango finds the right disc in your dump folders by its game code, whatever its file name, says which one a project wants when it is missing, and starts the game on it. Two of them, *Pikmin* and *Skies of Arcadia*, ask for the disc on their own screen.
- **Wii U recomps built from your own copy** - *The Wind Waker HD* and *New Super Mario Bros. U*, from a `.wua` archive or an extracted game. The wizard fills itself in and follows the build, then the game opens in full screen, in your language.
- **Emulated the same way** - GameCube discs (`.iso`, `.gcm`, `.rvz`, `.wia`, `.gcz`, `.ciso`), **Wii discs** (`.iso`, `.wbfs`, `.rvz`, `.wia`, `.gcz`, `.ciso`, with selectable Wiimote + Nunchuk, Classic Controller or Sideways profiles and per-game NAND saves), and Wii U games (`.wua` or extracted) from your dump folders join the library. Mango installs **Dolphin** and **Cemu** for them (and **Eden** / **Lichii** for Switch 1 & 2, grouping updates and DLC cleanly onto their base game with unified in-app emulator settings).
- **Controllers by place** - The bottom button confirms and the others sit where they are on the original controller. The Wii U GamePad's screen shows up with the Capture button, for the games that need it.

### Prepare Wizard, Updates Center & Catalog
- **Visual Prepare Wizard** - Recomps that are downloaded but not yet compiled show an **Setup / À préparer** badge with a guided wizard to select your local game files, updates, DLC, keys, and build options (DLSS, FSR 4, etc.) while streaming build progress live. Tell Mango where you keep your dumps (several folders, subfolders included) and it finds and fills in the right files itself: `.nup`, XCI/NSP, extracted games, N64 ROMs (checked by their cartridge ID and known-good CRC) and `prod.keys`, also picked up from Ryujinx, Lichii or yuzu-like emulators. A recomp installed from the catalog that still needs preparing opens the wizard straight away, its files already found. A Switch 2 Edition `.nup` split into several titles (game, update, DLC) is first extracted into a whole game folder with the recomp's own tool.
- **Builds You Can Follow** - The steps and the time left show while a recomp is built. The room on the disk is checked before it starts, and its saves are backed up first. A build that was stopped never passes for done, and a failure says what happened, a full disk for one, with a report to copy that names neither you nor your folders.
- **Updates Center** - Tracks GitHub & Forgejo releases across your library and runs headless update pipelines individually or all at once while preserving saves, mods, and dumps. A recomp built from your game files is then prepared again by itself, with the files and options of the last time: the wizard only opens when something is missing. GitHub releases are read on their public pages, so checks, installs and updates don't use up GitHub's API quota (60 requests an hour without an account).
- **Mango Updates Itself** - A new version of Mango is downloaded, checked against its signature and put in place on its own. It starts at the next launch, or at once with **Restart**. With the setting off, the top bar offers it and one click installs it.
- **SNES Recomps, Already Set Up** - Thirteen of the fifteen SNES recomps take one exact dump of their game. Mango finds it in your dump folders, zipped or not, puts it where the recomp looks for it, gives player 1 your controller and starts the game past its launcher. When the dump is missing, Mango names it.
- **A Catalog That Stays Up to Date** - Browse **342 open-source Switch, Switch 2, Nintendo 64, Super Nintendo, NES, GameCube, Wii & Wii U recomps and ports**, grouped by console, with their official covers or original boxes and install them in one click. The list is read from this repository: new projects show up without updating Mango, and the last list read is still there offline. A game offered by several projects (Ocarina of Time, Super Mario 64...) gets a single tile and a sheet to choose its version, the recommended one first. Mango checks that each project is still online (deleted repositories and projects without a release are flagged) and picks the right Windows build of every release. Another public `catalog.json` can be added in the settings: its projects join Mango's own.

### Official Artwork & Diagnostics
- **Keyless Nintendo eShop Artwork** - Automatically fetches crisp 1:1 official Switch & Switch 2 covers with **zero API key required**, with optional **SteamGridDB** search, local image import, and HD multi-size `.ico` Desktop shortcuts.
- **Light, Offline Covers** - Mango keeps a light copy of every cover it shows (N64 boxes about 5 times lighter) and the catalog displays offline after a first visit.
- **Logs & Diagnostics** - Inspect per-game `.log` files with Error/Warning filters, verify GPU / Vulkan / VC++ / DLSS readiness, and copy an anonymized Markdown diagnostic report in one click.

---

## Quick Start

> **First download on Windows**
>
> `Mango.exe` has no Windows code signature (Authenticode), so SmartScreen may label it an unrecognized app. Before running it, open PowerShell in the download folder and type `(Get-FileHash -LiteralPath .\Mango.exe -Algorithm SHA256).Hash`. Compare all 64 characters with the SHA-256 for the **same version** on the [official releases page](https://github.com/therealshulgin/mango/releases). If they differ, do not run the file.
>
> Mango checks its updates with its own signing key. To perform this check on your first download, save the matching `mango-update.json` next to the executable. From a trusted copy of the source tree, with Node.js installed, run `node tools/verify-release.mjs "C:\path\to\Mango.exe"`.

1. **Download** the latest `Mango.exe` (or `Mango-x86_64.AppImage` on Linux) from [Releases](https://github.com/therealshulgin/mango/releases/latest) (or [build from source](#building-from-source)).
2. **Launch `Mango.exe`**. The first time, a few screens get everything ready:
   - the **install folder** for the recomps of the catalog, with the room left on each drive;
   - your **dump folders**, found on your drives;
   - the **recomps already installed**, found on your drives too;
   - the **consoles to emulate**, from the NES to the Switch 2, of those whose games were found: all off until you choose.

   All of it can be changed later in **Settings** (gear icon in the top-right), along with the **Graphics & DLSS** global overrides.
3. **Enjoy!** Covers fetch automatically, updates are checked in the background, and every game's `.ini`, mods, save backups, and logs are available from its detail drawer (`X` / `Space` / right-click).

> **Tip - Portable Mode:** Create an empty file named `portable.txt` in the same folder as `Mango.exe`. Mango will automatically store all settings, artwork, runtimes, and save backups inside `./data/`.

### Linux & Steam Deck (Beta)

Mango ships as a Linux AppImage (`Mango-x86_64.AppImage`) right alongside `Mango.exe` in every unified **[Release](https://github.com/therealshulgin/mango/releases/latest)** (automatically smoke-tested in CI on Ubuntu & Arch). Allow it to run (`chmod +x Mango-x86_64.AppImage`) and open it: it updates itself from the same releases from then on. It automatically detects installed **Steam Proton / GE-Proton** runtimes (with isolated per-game prefixes) to run Windows-only recomps on Linux and Steam Deck, adapts to **Gamescope / Game Mode**, adds itself to Steam (`shortcuts.vdf`) in one click, supports the **`-` + `+`** in-game quit combo via Linux evdev, and runs emulated **Switch 2, Switch, Wii U, Wii, GameCube, and N64** games via local, managed, or Flatpak emulators. The DLSS / FSR DLL vault, DLSS 5, *Super Mario Galaxy 2* and the SNES and NES emulation (ares has no Linux build) remain Windows-only.

---

## Supported Recompilations

The catalog ([`catalog.json`](catalog.json)) lists **342 projects (34 Switch 2, 105 Switch, 157 Nintendo 64, 15 Super Nintendo, 17 NES, 11 GameCube, 2 Wii U, 1 Wii)**, each checked against Mango's install rules; [`tools/catalog`](tools/catalog/README.md) tells how it is kept up to date. Mango ships with dedicated adapters for popular recompilations and automatically supports **any project providing a `recomplauncher.json` manifest**, as well as manual entries:

| Project / Game | Platform | `.ini` & Global Graphics | Mod Manager | Save Backups | Auto-Update |
|---|:---:|:---:|:---:|:---:|:---:|
| **The Legend of Zelda: Tears of the Kingdom** (`totk-pc-recomp`) | Switch | Yes | Native `.ini` order | Yes | Yes |
| **Donkey Kong Bananza** (`dkb-pc-recomp`) | Switch 2 | Yes | Native `.ini` order | Yes | Yes |
| **Mario Kart World** (`mkw-recomp`) | Switch 2 | Yes | Folder-based | Yes | Yes |
| **Super Mario Odyssey** (`super-odyssey-pc-recomp`) | Switch | Yes | Folder-based | Yes | Yes |
| **The Legend of Zelda: Ocarina of Time** (`HeyListen` / `Longshot`) | Switch 2 | Yes | Folder-based | Yes | Yes |
| **The Legend of Zelda: Link's Awakening** (`LASRecomp`) | Switch | In-game | - | - | Manual |
| **Any `recomplauncher.json` project** | Switch / Switch 2 | Dynamic schema | Folder-based | Yes | Yes |

---

## Building from Source

### Prerequisites (Windows)
- [Node.js](https://nodejs.org/) 20+
- [Rust](https://rustup.rs/) (stable MSVC toolchain)
- [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **Desktop development with C++**
- Microsoft Edge WebView2 Runtime (pre-installed on Windows 10/11)

### Commands

```bash
# Install frontend dependencies
npm install

# Run in development mode (hot reload)
npm run tauri dev

# Build optimized standalone release executable
npx tauri build --no-bundle
```

The compiled executable is output to `src-tauri/target/release/mango.exe`.

On Linux, `libwebkit2gtk-4.1-dev` and `librsvg2-dev` take the place of the Visual Studio tools and WebView2, and `npx tauri build` makes the AppImage.

---

## License

Mango is released under the **MIT License** - see the [LICENSE](LICENSE) file for details. The lists of boxes in `src-tauri/src/artwork` come from [libretro](https://github.com/libretro/libretro-database), whose database is under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

N64 emulation uses [gopher64](https://github.com/gopher64/gopher64) (GPL-3.0), SNES and NES emulation [ares](https://github.com/ares-emulator/ares) (ISC), GameCube & Wii emulation [Dolphin](https://dolphin-emu.org) (GPL-2.0-or-later), Wii U emulation [Cemu](https://cemu.info) (MPL-2.0), Switch emulation [Eden](https://eden-emu.dev) (GPL-3.0-or-later), and Switch 2 emulation [Lichii](https://github.com/zortos293/Lichii) (GPL-3.0-or-later), each downloaded from its official releases or configured locally when its emulation is turned on, never bundled with Mango.

---

## Disclaimer

Mango is an independent open-source launcher and management frontend. **Mango does not include, host, or distribute any copyrighted game files, ROMs, dumps, decryption keys, or proprietary third-party runtime binaries.** Users must legally obtain and dump their own game copies from their own hardware. Nintendo Switch, Nintendo Switch 2, Nintendo 64, Super Nintendo, Nintendo Entertainment System, Nintendo GameCube, Wii and Wii U are trademarks of Nintendo Co., Ltd.
