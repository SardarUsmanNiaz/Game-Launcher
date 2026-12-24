# Progress

Everything in the brief is built. This page says how each part was checked, and what hasn't been.

## Numbers

Measured on 25 December 2026 with `tools/measure.ps1` on the packaged build: Ryzen 5 5600X, 16 GB of memory, solid-state drive, Windows 11, 2560 × 1440 at 125%. Median of 5 starts, with Windows' file cache warm. Restart the PC first and the very first start will be slower; that wasn't measured.

| | Target | 40 games | 2,000 games |
| --- | --- | --- | --- |
| Start to a library you can use | under 300 ms | 97 ms | 103 ms |
| Every cover on screen | | 111 ms | 117 ms |
| First of the five starts, to a usable library | | 137 ms | 114 ms |
| Memory while browsing, as Task Manager shows it | under 60 MB | 37.5 MB | 42.1 MB |
| The same, counting parts shared with other programs | | 65.0 MB | 69.6 MB |
| Processor while idle | about 0% | 0.00% | 0.00% |
| Helper while a game runs, as Task Manager shows it | under 5 MB | 0.3 MB | 0.3 MB |
| Search, per letter typed | instant | 0.1 ms | 1.5 ms |
| Looking through everything again | a few seconds | 34 ms | 92 ms |

If shared parts are counted, memory is 5 to 10 MB over the target. The shared part is program code: Marquee's own file and the Windows libraries it uses. The rescan numbers come from small stand-in folders; a real library of large games takes longer, though looking through the whole test PC took 85 ms. Drawing with the graphics card instead takes about 190 MB, so it's off by default.

## Checked

| Part | How |
| --- | --- |
| Finding games in folders | Automatic tests with made-up folders, and a read-only look through a real PC: every game it listed had the right name and the right program |
| Steam | Automatic tests and a real Steam library |
| Search, filters, collections, notes, ratings, hidden games | In the running app with a made-up library |
| Playing, play time, closing and coming back, session card | A stand-in game started from the app, several times |
| Boost | A stand-in game and a stand-in chat app: closed, reopened and priorities restored, both normally and after the helper was killed halfway |
| Save time machine | Copy after playing, go back, go back after the game moved to another drive, share through a folder |
| Compressing and moving | A stand-in game compared byte for byte before and after, and again after undoing |
| Removing | A stand-in game sent to the Recycle Bin and restored from it. Automatic tests for the folders and games it must refuse |
| Recap, free games, wishlist | In the running app, with live giveaway data |
| Phone remote | Through a browser on the same PC, with the right key, a wrong key and none |
| Quick launch, shortcut, tray icon | In a real window: opens about 80 ms after the keys are pressed |
| Installer and portable version | Installed, updated over a running helper, and uninstalled with nothing left but the library |

There are 109 automatic tests: `cargo test --workspace`.

## Not checked yet

- **Epic, GOG, EA, Ubisoft, Battle.net, Riot, Xbox and Amazon** were only tested with sample files in the format those stores use. Steam was the only store Marquee found games from on the test PC.
- **Starting, compressing, moving or removing a real game.** Only stand-ins were used, on purpose.
- **A real controller.** Couch mode was driven with the keyboard, which uses the same actions.
- **A real phone over Wi-Fi.** Windows Firewall will ask once, the first time the remote is turned on.
- **Quick launch taking over the keyboard.** A Windows dialog held the front spot during the test, so this couldn't be confirmed.
- **Boost switching the power plan.** The test PC was already on High performance, so there was nothing to switch.
- **Windows 10, several screens, snapping and dragging folders into the window.**
- **The installer isn't signed,** so Windows may warn about an unknown publisher.
