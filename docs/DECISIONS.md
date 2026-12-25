# Decision log

Short notes on choices that weren't obvious, and why they were made.

## Name

- **Arcglow, because the first name was taken.** The app started as Marquee, until a check turned up another Windows game launcher called Marquee, and one for the Mac. "Marquee" also means the picture on top of an arcade cabinet, so nobody could have searched for it.
- **What else was considered:** Gamut (a company with a Windows app of that name), Backlit (a registered trademark), Gobo (pending trademarks for media software), Arclume and Arcway (both already apps). No product, Steam game or trademark called Arcglow turned up. That was a web search, not a legal check.
- **An older library moves over by itself.** Only the programs do this, once, as they start. Looking up a path never changes anything on the disk, so tests can't touch a real library.

## Look and feel

- **The art is the colour scheme.** The floor, the buttons and the glow take their hue from the selected game. Only one thing on screen is ever fully lit: Play.
- **One bold idea, everything else quiet.** The big lit panel is the signature. It shrinks to a slim bar when you scroll, so the grid gets the room.
- **No light theme.** Colour comes from the art, and a white page washes it out. There are two backgrounds: tinted, and true black for OLED screens.
- **Missing covers are designed, not apologised for.** A game without art gets a cover made from its own icon colour and name.

## Speed

- **Slint, drawn by Skia on the processor by default.** A GPU context alone costs over 100 MB, and frame-rate overlays draw themselves on top of anything that uses one. People with very large or fast screens can switch to the graphics card in Settings.
- **Covers are prepared at the exact size they appear on screen** and copied, never rescaled while drawing. That's what keeps scrolling smooth without a GPU.
- **The grid is a fixed pool of cards.** 40 games or 2,000 games use the same number of on-screen pieces.
- **Two programs.** The app closes when a game starts. A helper of about 1 MB counts play time, watches for the end of the game and brings the app back.
- **The screen's scale is asked for before the window exists.** Otherwise the first covers are prepared at the wrong size and have to be done twice.

## Finding games

- **Folders are judged on evidence, not names alone:** engine files, store files, icons, program details and a database of about 50,000 known games. Each clue adds to or takes from a score.
- **Corrections stick.** Rename a game, choose another program or leave something out, and no rescan undoes it.
- **Games are recognised by what's in the folder.** Move a game to another drive and its play time, notes and favourites follow it.
- **Several games share a name.** When they do, the program inside decides, along with the folders leading to it. That tells Prey (2006) from Prey (2017).

- **Save folders inside a game move along with it,** so copies made before a move can still be restored.

## Safety

- **One gate for every deletion.** It refuses drive roots, system and personal folders, links, folders that hold another game, Arcglow's own folder, and games that are still running.
- **The Recycle Bin is the default.** If a game is too big for it, the question says plainly that it will be gone for good.
- **Enter never confirms something that destroys.** The red button has to be clicked, or reached with Tab on purpose.
- **Moving copies first, checks every file, and only then removes the original.**
- **Boost writes down the old state before changing anything.** The helper puts it back when the game ends, and again at its next start if the PC crashed.
- **Boost never force-closes a program.** It asks, the way clicking the X does. Apps with unsaved work can say no.
- **No Do Not Disturb switch.** Windows has no supported way to set it for another program.
- **Nothing touches a game's memory.** No overlay, no injection, no hooks. Anti-cheat has nothing to object to.

## Privacy

- **No account, no telemetry.** Game names go to Steam's public store to get descriptions and covers. The country set in Windows is sent with price and giveaway requests, because prices depend on it. All of it can be switched off.
- **The phone remote is off until you turn it on.** It listens on your own network, needs the key inside the QR code, and can only list games and start them.

## Left out on purpose

- **Downloading games.** Arcglow manages what's already on your disk.
- **A plug-in system.** It would cost start-up time and safety for something no one has asked for yet.
