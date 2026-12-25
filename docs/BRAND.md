# Brand

![Arcglow](images/banner.png)

## The name

**Arcglow** is two things at once: *arc*, from arcade and from the arches an arcade is made of, and *glow*, because the game you select lights up the whole app.

Write it **Arcglow** in a sentence. Only the logo is all lower case, because the symbol beside it is already the capital A. Never "ArcGlow" or "Arc Glow".

The line under it is **Every game on your PC, lit up.**

## The symbol

An arc around a lit door. It has three readings, and it has to keep all of them:

- Upright, it's an **A**.
- Lying on its side, it's **Play**. That turn is the brand's one animation. It plays when a game starts, and nowhere else.
- It's a doorway with the light on.

| File in `assets/brand` | Use it for |
| --- | --- |
| `logo-on-dark.svg` | Symbol and name on dark backgrounds. The normal choice |
| `logo-on-light.svg`, `logo-on-ember.svg` | The same on light backgrounds and on Ember |
| `symbol.svg` | The symbol by itself, when the name is already nearby |
| `icon.svg`, `../arcglow-1024.png` | The app icon |
| `logo-one-colour.svg`, `symbol-one-colour.svg` | Print, engraving, anything with a single ink |
| `social.png` | The preview picture for links, 1280 by 640 |

- Leave space around the logo at least as wide as the door.
- Don't make the logo smaller than 80 pixels wide or the symbol smaller than 16.
- Icons of 40 pixels and less are drawn separately, flat and aligned to the pixels. Don't shrink the big one.

## Colour

| Name | Value | What it's for |
| --- | --- | --- |
| Ember | `#FF5120` | The arc |
| Glow | `#FFF0CF` | The door, and nothing that isn't lit |
| Night | `#1A0F13` | Backgrounds |
| Paper | `#FFF6E6` | Words on Night |

Inside the app the arc gives up Ember and takes the colour of the selected game. The first start, the About page and everything outside the app use Ember.

Only one thing in a picture is lit. The banner shows a row of arches with one door open, not seven bright ones. In the README the light walks from door to door and the room changes colour with it, but it's still one light.

## Type

Mona Sans Display Expanded in ExtraBold for the name and titles, Mona Sans for everything else. Both are in `assets/fonts` under the SIL Open Font License.

## Words

Plain and short, in sentence case. Say what happens: "Move to the Recycle Bin", not "Delete". No exclamation marks, and no jokes when something went wrong.

## Drawing it again

`tools/brand/brand.py` draws every file from the same few numbers, including the Windows icon, the installer pictures and the banner. Change it there, not in the pictures. `tools/brand/readme.py` does the same for the README, from pictures taken with the demo library.
