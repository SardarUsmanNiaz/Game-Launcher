![Arcglow. Every game on your PC, lit up.](docs/images/banner.png)

Arcglow is a game launcher for Windows. It shows every game on your PC in one place, whether it came from a store or just sits in a folder. It opens in a blink and gets out of the way while you play.

![Arcglow's library, lit by the selected game](docs/images/library.jpg)

## What makes it different

**It finds games that no store knows about.** Point Arcglow at a folder and it works out which subfolders are games, which program starts each one, what the game is really called, and fetches its cover and description. Correct it once and it remembers.

**It uses next to nothing.** When a game starts, Arcglow closes. A helper of about 1 MB counts your play time and brings Arcglow back when you quit.

**It never touches your games' memory.** No overlay, no injection, so anti-cheat has nothing to complain about.

## Features

- **All your games:** Steam, Epic, GOG, EA, Ubisoft, Battle.net, Riot, Xbox and Amazon, plus anything in your own folders. New games show up by themselves.
- **Instant search:** start typing anywhere, press Enter to play.
- **Quick launch:** Ctrl + Alt + G opens a search bar over your desktop.
- **Play time for everything,** with a short card after each session: how long you played, your rating, and a note for next time.
- **Save time machine:** your saves are copied after every session. Go back to any copy, or share them between PCs through a folder you already sync.
- **Storage:** see what takes up space, compress games without breaking them, move them between drives with every file checked, and get suggestions such as "you play this a lot and it's on your slow drive".
- **Boost:** switches to full power, slows down background apps and closes the ones you choose while you play. Everything goes back afterwards, even if the PC crashed.
- **Recap:** your year in games as a picture you can share.
- **Free games and deals:** what's free right now, and when something on your wishlist gets cheap.
- **Couch mode:** a full-screen view for a controller or a TV.
- **Phone remote:** scan a code and start games from the sofa. It stays on your own network.
- **Collections, favourites, ratings, notes, hidden games, filters** by store, genre and controller support.

| | |
| --- | --- |
| ![A game's page](docs/images/game.jpg) | ![Quick launch](docs/images/quick-launch.jpg) |
| ![Year recap](docs/images/recap.jpg) | ![Couch mode](docs/images/couch.jpg) |

The pictures show a made-up library.

## How fast it is

| | 40 games | 2,000 games |
| --- | --- | --- |
| Start to a library you can use | 97 ms | 103 ms |
| Memory while browsing (Task Manager) | 37.5 MB | 42.1 MB |
| Helper while you play (Task Manager) | 0.3 MB | 0.3 MB |
| Processor while idle | 0% | 0% |
| Search, per letter typed | 0.1 ms | 1.5 ms |

Measured on a Ryzen 5 5600X with a solid-state drive. [Progress](docs/PROGRESS.md) has the full table and how it was measured; `tools\measure.ps1` runs it on your PC.

## Get it

Build it yourself (below), or run the installer if you were given one. It installs for your account only and needs no administrator rights. The portable version keeps everything in its own folder.

Arcglow needs Windows 10 (1809) or Windows 11, 64-bit. The installer isn't signed, so Windows may ask whether you trust it.

## Privacy

There's no account and no tracking. Your library is one folder on your PC.

Arcglow sends the names of your games to Steam's public store to get covers and descriptions, and your Windows region to get prices in the right currency. Giveaways come from Epic Games and GamerPower. You can turn all of it off under Settings, Privacy and data. Everything already fetched keeps working offline.

## Keyboard

| Key | What it does |
| --- | --- |
| Any letter | Search |
| Arrow keys, Enter | Move around, play |
| Space | Details |
| Ctrl + D | Favourite |
| Ctrl + M | Menu |
| Ctrl + R | Surprise me |
| Ctrl + 1 to 5 | Library, Saves, Storage, Recap, Free games |
| F11 | Couch mode |
| F1 | All shortcuts |

## Build it

You need [Rust](https://rustup.rs) with the MSVC toolchain. [Inno Setup 6](https://jrsoftware.org/isinfo.php) is only needed for the installer.

```powershell
powershell -File tools\package.ps1
```

This builds everything, compiles the database of known games, and puts the installer and the portable version in `dist`.

To look around without touching your own library:

```powershell
$env:ARCGLOW_HOME = "C:\demo\home"
cargo run --release -p arcglow-cli -- demo C:\demo\Games
$env:ARCGLOW_PRETEND_STORES = "C:\demo\home\stores.tsv"
cargo run --release -p arcglow-app
```

| Folder | What's inside |
| --- | --- |
| `crates/sys` | The parts of Windows that everything shares |
| `crates/core` | Finding, naming, launching, storing and moving games. No interface |
| `crates/agent` | The small helper that runs while you play |
| `crates/app` | The interface, made with [Slint](https://slint.dev) |
| `crates/cli` | Command-line tools for testing |

[Decisions](docs/DECISIONS.md) explains why things are the way they are. [Brand](docs/BRAND.md) covers the name, the logo and the colours. [Progress](docs/PROGRESS.md) lists what's done, how it was tested, and what hasn't been. [Third-party work](THIRD-PARTY.md) lists what Arcglow is built on.
