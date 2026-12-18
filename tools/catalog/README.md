# The catalog

`catalog.json`, at the root of the repository, is the list of projects Mango offers to install. It
is built into the app, and every Mango also reads the copy on the `main` branch, at most every six
hours. Once there, a new project reaches every player without a new version of Mango.

Between its own list and the published one, Mango takes the one with the latest `updated_at`. The
published list can add a project, present it anew or withdraw it. It can never send a project Mango
already knows to another address, nor install it in another folder: those come with a new version.
A list with fewer than half of the projects is refused, as it can only be damaged.

The projects of the Wii U and the GameCube are in a list of their own, `more_items`: Mango 0.7.0 and older
read `items` alone, and do not know these consoles. Those Mango 0.8.1 could not set up, whose `setup` came
after it (FaceShip), and those of a console Mango 0.7.5 did not know (the Wii, the NES), are in a third one,
`newer_items`: 0.8.1 reads the first two alone. The tool puts each project in its list. Mango keeps a copy of
the list as it was published, each list apart: an older Mango reads the ones it knows from it.

## The tool

Node 18 or later, nothing to install. Without `--write`, nothing is changed. It reads public pages
only, and never downloads a release: the list of the files in its archive is enough.

| Command | What for |
|---|---|
| `node tools/catalog.mjs check` | Find the projects that are gone, have moved, or that Mango could no longer install. With a few `id`s, only those. |
| `node tools/catalog.mjs new <list>` | Find the projects of a list, an https address or a file, that are not in the catalog yet, and tell which ones Mango can install. |
| `node tools/catalog.mjs order <list>` | Put the projects in today's order, the most downloaded first. |
| `node tools/catalog.mjs recommend <id>` | Put this version of its game forward. With `--off`, leave the choice to Mango again. |
| `node tools/catalog.mjs linux` | Find the projects that publish a Linux build Mango can install, or no longer do. With a few `id`s, only those. |
| `node tools/catalog.mjs codes <folder>` | Read the cartridge IDs in the headers of N64 ROMs, and give them to the projects of these games. |
| `node tools/catalog.mjs boxes [nes...]` | List the boxes libretro has for the consoles Mango emulates, in `src-tauri/src/artwork/n64-boxes.txt`, `snes-boxes.txt`, `nes-boxes.txt`, `gamecube-boxes.txt` and `wiiu-boxes.txt`, or only those named (`nes`): Mango finds an emulated game's box there, by its title. The GameCube's also gives each game's name by the code of its discs, as Redump lists them. Ships with the next version. |

`new` takes `--only id,id` and `--skip id,id`, and puts each project at its rank. The list is an array of projects, or an object that
holds one, each with `id`, `game`, `name`, `repo` and `platform` (Switch, Switch 2, N64, SNES, NES, Wii U, GameCube or Wii). `genre`,
`tags`, `systems`, `downloads` and `first` are used when present.

## Before adding a project

The tool only knows that Mango can install it. Players will run what is in there, so look at its
page first: who makes it, since when, whether its source is public, and that it asks for the
player's own copy of the game instead of giving one. A project a few days old that hardly anyone
has downloaded can wait for the next time.

Then read the new entry again. A title can need shortening, a cover can be missing, and a project
for several games is written by hand.

## The recommended version

When several projects offer the same game, Mango recommends the one it handles on its own, else the
first of the file that has a stable release: the most downloaded. Put another one forward only when
that choice does not suit, for a reason that will last: it is a mod rather than the game, or its
project was given up. One that can no longer be installed gives way by itself.

Only Mango's own catalog recommends: the field is ignored in a catalog added by a player.

## An entry

| Field | |
|---|---|
| `id` | Unique, and never changed: letters, digits, `-` and `_`. |
| `name` | The game. Two projects of the same game on the same console share one tile. |
| `project_name` | The project, as its author writes it. |
| `platform` | `Switch`, `Switch 2`, `N64`, `SNES`, `NES`, `Wii U`, `GameCube` or `Wii`. |
| `repo` | `owner/name` on GitHub, or `forgejo:host/owner/name`. |
| `website` | The page of the project, https only. |
| `adapter` | `recomp_manifest`, except for the few projects Mango handles on their own. |
| `default_folder_name` | Unique, and never changed: the folder of a game already installed. |
| `accent_color` | `#RRGGBB`. |
| `cover_url` | A square cover, https only. Left out, Mango draws the title instead. |
| `description`, `description_en` | One short sentence in French and in English, or nothing. |
| `tags`, `tags_en` | The genre, then at most three things the project adds. |
| `recommended` | `true` on the version of a game to put forward, one at most. |
| `linux` | `true` when the project publishes a Linux build: on Linux, Mango offers no other. `false` sets one aside whose build Mango cannot start, such as a kit to compile: the tool leaves it so. |
| `n64_ids` | The two letters in the header of the cartridge, such as `["ZL"]`: what tells Mango that a ROM is this game. |
| `play_args` | What starts the game past the project's own screen, such as `["--game", "dk64"]` for an N64 recomp's menu. Only checked commands: Mango adds them while « Lancer directement le jeu » is on. Plain words only, four at most. |
| `rom` | The one dump of its game a SNES or NES recomp is built from: `name` as No-Intro gives it, `file` the name the project looks for beside its exe, `crc32` without a copier header (SNES) or without the iNES header (NES, the `.unh` of No-Intro's list), and `sha256` of the same when the project checks it. Mango finds it in the player's dump folders and puts it there before the game starts. Without it, the game starts on the project's own screen. |
| `disc` | The player's disc a GameCube project starts on. Mango finds it in the dump folders, leaves it there, and tells the project where it is: see below. Without it, the game starts on the project's own screen. |
| `saves` | Where the project keeps its saves, when its folder says nothing of it or is wrong: the first of these folders that is there. `{install}/save`, `{config}/ttyd/EUR/Card A` or `{local}/...`, as in a manifest. It must hold saves only: a backup takes it whole. |
| `setup` | How Mango sets the project up beyond its ROM, a profile of `src-tauri/src/recomp_setup`: `snesrecomp` (the launcher RetroPortingToolKit's SNES recomps share), `dkc` (Donkey Kong Country 2 and 3), `fzerorecomp`, `sdl2` (a project on SDL 2, which reads a Nintendo controller by its letters), `phasedistorter` (EarthBound). Each gives player 1 the controller plugged in, names the ROM where the project reads it, and skips its launcher, as that project does it. `nookery`, `melee-pc` and `paper-cut` write the first settings of these three, which have no command for them: full screen, or the buttons by their place. `wind-waker-hd` and `nsmbu` start the game these two Wii U projects built, rather than their launcher, which leaves at once; the first one also gives the project a manifest, as its releases have none. `dkr-r` starts DKR-R past its screen with `--rom` and the ROM it played last, whose path it keeps in `last-rom.txt`; without one, its screen asks for it. `faceship` gives FaceShip (Super Mario Galaxy 2) a manifest, as its release is its setup program alone: Mango runs it on the player's game without a window, then starts the game it built. `nesrecomp` (the NES recomps of mstan's nesrecomp, on SDL 2): the ROM named in `rom.cfg` and given as the first argument, the launcher skipped by `NESRECOMP_NO_LAUNCHER` (an argument it does not know, such as `--no-launcher`, ends the game at once: never `play_args`), full screen in `config.ini` the first time. |
| `exe` | The program that plays the game, when the one Mango would pick is not it: `DKC2RecompSDL.exe` rather than its XInput build, `topgear.exe` rather than its launcher. |

### The disc

| Field of `disc` | |
|---|---|
| `name` | What the player is asked for: `Animal Crossing (USA)`. |
| `ids` | The six characters each disc it takes starts with, `GZ2P01`, and the revision when only one will do: `GALE01@2`. |
| `formats` | Those it reads, when it does not read them all: `iso`, `gcm`, `ciso`, `gcz`, `rvz`, `wia`, and `nkit` for an ISO that NKit made smaller. |
| `args` | Its whole command line, what names the disc first. `{disc}` is the path of the disc, `--disc2={disc2}` tells of a second one when it is there, `{fullscreen}` is `true` or `false`, `{fullscreen01}` is `1` or `0`. `GLMP01?--pal-disc` is for that disc alone, `fullscreen?--fullscreen` for a game that fills the screen. |
| `env` | Its variables, with the same words in them. |
| `programs` | The program of each disc, for a project that has one per region: `{ "G8MP01": "ttyd-eu.exe" }`. |

Only checked commands, read in the project's source at the tag of its release. Mango's own catalog alone may
name a disc, a ROM, a saves folder or a setup: all are ignored in a catalog added by a player.

`updated_at` is a full UTC date that the tool sets. Change it too when editing the file by hand:
Mango ignores a list older than its own.

## Publishing

Run the tests, which reread the whole file, then commit `catalog.json` to `main`. There is nothing
else to do.

```
cd src-tauri
cargo test --locked --lib catalog
```
