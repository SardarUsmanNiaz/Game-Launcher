<p align="center">
  <img src="docs/images/hero.svg" width="100%" alt="Arcglow. Every game on your PC, lit up.">
</p>

<!-- These links always lead to the newest release, as long as its files keep these two names. -->
<p align="center">
  <a href="https://github.com/SardarUsmanNiaz/Game-Launcher/releases/latest/download/Arcglow-setup.exe"><img src="docs/images/download.svg" height="100" alt="Download Arcglow for Windows"></a>
  <a href="https://github.com/SardarUsmanNiaz/Game-Launcher/releases/latest/download/Arcglow-portable.zip"><img src="docs/images/portable.svg" height="100" alt="Download the portable zip"></a>
</p>

<p align="center">
  Free, for Windows 10 and 11. No account, no ads, no tracking.
</p>

<br>

Arcglow is one home for every game on your PC, whether it came from a store or just sits in a folder. Pick a game and the whole app takes on its colours. Press Play, and Arcglow gets out of the way.

<p align="center">
  <img src="docs/images/demo.webp" width="100%" alt="A recording of Arcglow. Moving from game to game changes the colours of the whole window. Typing the first letters of a game finds it, and pressing Enter starts it.">
</p>
<p align="center">
  <sub>Recorded at real speed. The library in these pictures is made up.</sub>
</p>

<br>

## It finds the games no store knows about

Point Arcglow at a folder. It works out which subfolders are games, which program starts each one and what the game is really called, then fetches the cover and the description. If it gets one wrong, correct it once and it remembers.

<p align="center">
  <img src="docs/images/found.webp" width="100%" alt="Folders called elden-ring, ObraDinn, TUNIC (2022), Outer_Wilds_v1.1.15 and sea_of_stars on one side, the five games with their covers on the other.">
</p>

Games from **Steam, Epic, GOG, EA, Ubisoft, Battle.net, Riot, Xbox and Amazon** show up by themselves, right next to the rest.

<br>

## The light follows your game

Every game brings its own light. Arcglow reads the colours of the art and relights the window, down to the buttons, the outlines and its own logo.

<p align="center">
  <img src="docs/images/colours.webp" width="100%" alt="One Arcglow window in five slices, lit by Balatro, Hades II, Elden Ring, Cyberpunk 2077 and Horizon Zero Dawn.">
</p>

<br>

## It uses next to nothing

When a game starts, Arcglow closes. All that stays is a tiny helper that counts your play time and brings Arcglow back when you quit.

| | 40 games | 2,000 games |
| :--- | ---: | ---: |
| **From start to your library** | 97 ms | 103 ms |
| **Memory while you browse** | 37.5 MB | 42.1 MB |
| **Memory while you play** | 0.3 MB | 0.3 MB |
| **Processor while idle** | 0% | 0% |
| **Search, per letter you type** | 0.1 ms | 1.5 ms |

<sub>Memory as Task Manager shows it, on a Ryzen 5 5600X with a solid-state drive. <a href="docs/PROGRESS.md">How it was measured</a>, or run <code>tools\measure.ps1</code> on your own PC.</sub>

<br>

## Everything about a game, on one page

Time played week by week, your notes, your rating, your latest sessions and your saves.

<p align="center">
  <img src="docs/images/game.webp" width="100%" alt="The page of Cyberpunk 2077 with its description, play time per week, notes and rating.">
</p>

<br>

## Play from the sofa

Couch mode fills the TV and works with a controller. Or scan a code with your phone and start a game from there. The phone remote never leaves your own network.

<p align="center">
  <img src="docs/images/sofa.webp" width="100%" alt="Couch mode with large covers, and a phone showing the same library.">
</p>

<br>

## Always one shortcut away

Press <kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>G</kbd> anywhere in Windows, type two letters, press <kbd>Enter</kbd>. And when the year is over, Recap turns it into a picture worth sharing.

<p align="center">
  <img src="docs/images/quick-launch.webp" width="49%" alt="Quick launch, a small search window with the latest games.">
  <img src="docs/images/recap.webp" width="49%" alt="Recap, with 1,625 hours played and the five most played games.">
</p>

<br>

## There's more in the box

| | |
| :--- | :--- |
| **Save time machine** | Your saves are copied after every session. Go back to any of them, or share them between PCs through a folder you already sync. |
| **Boost** | Full power while you play. Background apps slow down, and the ones you choose close. Everything goes back afterwards, even after a crash. |
| **Storage** | See what takes up space. Make games smaller without changing what's in them, and move them between drives with every file checked. |
| **Free games and deals** | What's free to keep right now, and a note when something on your wishlist gets cheap. |
| **Session card** | After each game: how long you played, how you liked it, and a note for next time. |
| **Your order** | Collections, favourites, ratings, hidden games, and filters by store, genre and controller support. |
| **Surprise me** | Can't choose? <kbd>Ctrl</kbd> <kbd>R</kbd> does. |

<br>

## What it will never do

- **Touch your games' memory.** No overlay and no injection, so anti-cheat has nothing to complain about.
- **Watch you.** There's no account and no tracking. Your library is one folder on your PC.
- **Delete behind your back.** You see the folder and its size first, and it goes to the Recycle Bin.
- **Download games.** Arcglow looks after what you already have.

Covers and descriptions come from Steam's public store, so Arcglow sends it the names of your games, and your Windows region to get prices in the right currency. Giveaways come from Epic Games and GamerPower. You can turn all of it off under Settings, Privacy and data. What's already there keeps working offline.

<br>

## Get it

1. Download the [setup](https://github.com/SardarUsmanNiaz/Game-Launcher/releases/latest/download/Arcglow-setup.exe) and run it. It installs for you only, so Windows won't ask for an administrator.
2. If Windows says it protected your PC, choose **More info**, then **Run anyway**. Arcglow isn't signed yet, so Windows doesn't know it. The release page lists the checksums if you want to be sure of your download.
3. Tell Arcglow where your games are. That's it.

Rather not install anything? The [portable zip](https://github.com/SardarUsmanNiaz/Game-Launcher/releases/latest/download/Arcglow-portable.zip) keeps everything in its own folder.

You need 64-bit Windows 11, or Windows 10 from version 1809. Arcglow is new. On a real PC it has been tested with Steam and with games in folders. The other stores were tested with sample files, and nobody has tried a real controller or phone yet. [Progress](docs/PROGRESS.md) says exactly what was tested and what wasn't. If something looks wrong, [open an issue](https://github.com/SardarUsmanNiaz/Game-Launcher/issues).

<br>

<details>
<summary><b>Keyboard shortcuts</b></summary>
<br>

| Press | What it does |
| :--- | :--- |
| Any letter | Search |
| Arrow keys, <kbd>Enter</kbd> | Move around, play |
| <kbd>Space</kbd> | Details |
| <kbd>Ctrl</kbd> <kbd>D</kbd> | Favourite |
| <kbd>Ctrl</kbd> <kbd>M</kbd> | Menu |
| <kbd>Ctrl</kbd> <kbd>R</kbd> | Surprise me |
| <kbd>Ctrl</kbd> <kbd>1</kbd> to <kbd>5</kbd> | Library, Saves, Storage, Recap, Free games |
| <kbd>F11</kbd> | Couch mode |
| <kbd>F1</kbd> | All shortcuts |
| <kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>G</kbd> | Quick launch, anywhere in Windows |

</details>

<details>
<summary><b>Build it yourself</b></summary>
<br>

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
| :--- | :--- |
| `crates/sys` | The parts of Windows that everything shares |
| `crates/core` | Finding, naming, launching, storing and moving games. No interface |
| `crates/agent` | The small helper that runs while you play |
| `crates/app` | The interface, made with [Slint](https://slint.dev) |
| `crates/cli` | Command-line tools for testing |

</details>

<br>

<p align="center">
  <img src="assets/brand/symbol.svg" width="44" alt="">
</p>
<p align="center">
  Written in Rust. Read the <a href="docs/DECISIONS.md">decisions</a> behind it, the <a href="docs/BRAND.md">brand guide</a>, or what it's <a href="THIRD-PARTY.md">built on</a>.
</p>
<p align="center">
  <sub>Game names and art belong to their owners. Arcglow isn't connected to any of the stores it works with.</sub>
</p>
