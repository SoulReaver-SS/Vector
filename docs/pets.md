# Pets

This branch adds a pet to Vector's desktop client: a character that flies around inside Vector's own window. It
patrols over your chats and settings, looks at new messages, picks fights with your pointer, and can be shot, thrown,
or hacked in one of two small games. [Demo video](https://github.com/SoulReaver-SS/Vector/releases/download/pet-demo/pet-demo.mp4)
(filmed before the second game was added).

It is an unofficial fork of Vector 0.6 (the `gpui` branch), not made or endorsed by the Vector team. Official Vector
can't show pets.

- [The approach](#the-approach)
- [Where it connects to Vector](#where-it-connects-to-vector)
- [What a pet knows](#what-a-pet-knows)
- [Make a pet](#make-a-pet)
- [What needs a rebuild](#what-needs-a-rebuild)
- [Build it](#build-it)
- [Try it](#try-it)
- [Limits](#limits)

## The approach

A pet has two parts, kept strictly apart:

- **The engine** is Rust code compiled into Vector. It does the flying, fighting, games, sound and menu, and knows
  nothing about any one character.
- **The pack** is a folder on your PC with pictures, sounds and a `pet.json`. It is only data, no code. Vector reads it
  when it starts, so any character works, and none comes with this repository except the example ghost.

There were three ways to put a character over Vector:

| | Where it runs | What that means |
| --- | --- | --- |
| Mini App | Its own window or panel | Works in official Vector today, but can't leave its panel |
| Overlay | A second program with a see-through window that follows Vector | Nothing in Vector changes, but it is never part of it: it has to chase the window and guess what is open |
| **Layer (this one)** | Vector's own window, drawn by Vector | Moves, resizes and minimizes with Vector and sits correctly under its menus, but needs a changed Vector |

Vector has no plugin or theme hook that lets something roam its whole window, so the layer had to go into its code.

Vector draws its window in layers. The pet is one more, above the chats and settings and below dialogs, menus and
viewers, so it never covers something you have to answer. It is a GPUI view of its own, so its frames leave the other
panes in place. Drawing, input and sound go through what Vector already uses: GPUI for pictures and clicks, `cpal` for
sound.

## Where it connects to Vector

Almost everything is in files of its own. Vector's files only get small hooks, kept away from the busy lists so that
newer versions merge easily.

| Vector's file | What was added |
| --- | --- |
| `crates/vector-app/src/lib.rs` | The module, and one call at startup that looks for packs |
| `crates/vector-app/src/ui.rs` | The layer, its menu actions, and one line where a new message arrives |
| `crates/vector-app/src/settings.rs` | The switch under Settings > Appearance > Display |
| `crates/vector-app/src/backend/sound.rs` | Three existing functions made visible to the pet's mixer |
| `crates/vector-i18n/locales/en-GB/settings*.ftl` | The switch's texts |

| The pet's own files | What they do |
| --- | --- |
| `crates/vector-app/src/ui_pet.rs` | When the layer shows, what tells it something happened, the right-click menu |
| `src/pet/mod.rs` | The view: loading, clicks, dragging, painting |
| `src/pet/sim.rs`, `edge.rs`, `demo.rs` | Behavior: a state machine that knows nothing about Vector, which makes it easy to test |
| `src/pet/pack.rs` | Reads a pack, with limits on what it may hold |
| `src/pet/flyer.rs`, `paint.rs`, `fx.rs` | Drawing the pet and its effects |
| `src/pet/game.rs`, `gauge.rs` | The needle game |
| `src/pet/pipes.rs`, `pipe_art.rs`, `table.rs` | The pipe game |
| `src/pet/sound.rs`, `options.rs` | The sound mixer, and your settings for it |
| `src/pet_off.rs` | Stands in for all of it on Android and the web, where there are no pets |
| `crates/vector-i18n/locales/en-GB/pet.ftl` | The menu's texts |

(`src/` here is `crates/vector-app/src/`.)

## What a pet knows

- **Messages:** when someone else's message arrives, the pet is told which part of the window to look at, the open chat
  or the chat list. It isn't told what the message says, who sent it or which chat it is in. See `pet_notices` in
  `ui_pet.rs`.
- **Calls and the lock screen:** it goes silent during a call, and is gone while Vector is locked or logged out.
- **Your pointer:** where it is, while it is over Vector's window.
- **Network:** the pet's code makes no connections.
- **Files:** it reads its pack and nothing else. A path in `pet.json` can't lead out of the folder, and a pack may use
  at most 4 MB a file, 2000 files and 96 MB in all.

## Make a pet

The quickest start is to copy [`docs/pets/little-ghost`](pets/little-ghost), which is a complete pet: 12 pictures and
this `pet.json`.

```json
{
  "name": "Little Ghost",
  "size": 90,
  "cell": 128,
  "headings": 3,
  "phases": 4,
  "spin": 8,
  "frames": "ghost_{heading}_{phase}.png",
  "looks": { "calm": "n" },
  "eye": [[64, 56], [64, 56], [64, 56]]
}
```

| Field | Meaning |
| --- | --- |
| `name` | Shown at the top of its menu |
| `size` | How wide it is drawn at 100%, in pixels. 150 when left out |
| `cell` | The side of its pictures in pixels. They are square, and every position below is measured in them |
| `headings` | How many directions it was drawn in, from facing left (0) to facing right (the last) |
| `phases` | How many pictures one loop of its movement has: a rotor turning, wings beating, a ghost bobbing |
| `spin` | Phases a second. 24 when left out |
| `frames` | The pictures' path, with `{look}`, `{heading}` and `{phase}` filled in |
| `looks` | What `{look}` becomes: `calm`, and if you like `alert` while it attacks and `tamed` while it is on your side |
| `eye` | Where it looks from, one `[x, y]` for each heading |

Use PNG pictures with a transparent background. Everything else is optional:

| Field | Meaning |
| --- | --- |
| `weapon` | `none`, `gun`, `rockets`, `laser` or `arc`. A pet with a `muzzle` gets a gun if you don't say |
| `muzzle` | Where it shoots from, one `[x, y]` for each heading |
| `lamps` | Its headlights: for each heading a list of `[x, y, direction x, direction y, reach, strength]` |
| `sounds` | By name, `{ "files": ["a.wav", "b.wav"], "volume": 0.5 }`. One of the files is picked each time |
| `effects` | Pictures for flashes, sparks, smoke, holes, the explosion and the wreckage |
| `bodies` | Several characters in one pack to change between, each with its own `key`, `name`, `frames`, `weapon`, `sounds` and so on. What one leaves out comes from the pack. `ally` never attacks you, `tough` can't be shot down, `hard` is harder to hack |
| `pipes` | The pipe game: its boards, texts and pictures. Without it the pet only has the needle game |

The exact shape of all of them is at the top of
[`pack.rs`](../crates/vector-app/src/pet/pack.rs), the sound names are in `Cue::name` in
[`sound.rs`](../crates/vector-app/src/pet/sound.rs), and the pipe game's are in
[`pipes.rs`](../crates/vector-app/src/pet/pipes.rs) and [`pipe_art.rs`](../crates/vector-app/src/pet/pipe_art.rs).
Sounds can be WAV, MP3, FLAC or Ogg Vorbis. `hum` is the one that plays all the time while it flies.

Put the folder into `pets` in Vector's data folder and restart Vector. With more than one there, the pet's right-click
menu gets a **Choose Pet** entry.

If your pet doesn't show up, Vector can say why. In PowerShell, next to `vector-app.exe`:

```powershell
$env:RUST_LOG = "warn"
Start-Process .\vector-app.exe -ArgumentList "--data-dir", "C:\vector-pets-data" -RedirectStandardError pets.log
```

Then look for lines with `pet` in `pets.log`.

Only share packs whose art and sounds are yours to share.

## What needs a rebuild

| Change | Rebuild Vector? |
| --- | --- |
| A new pet, look, sound or board for the pipe game | No, it is all in the folder |
| A new ability: another weapon, game or way of moving | Yes, that is engine code |
| A newer Vector | Yes: merge its `gpui` branch into this one |

## Build it

**On GitHub, without installing anything:** fork this repository with all its branches, switch Actions on in your
fork, and run **Vector pets (Windows)** by pushing a commit that changes something under `crates/` to the `pets` branch.
After 40 to 50 minutes the run has an artifact named `vector-pets-windows` with `vector-app.exe` in it. It isn't
signed, so Windows may warn about it, and it was built without FFmpeg, so videos in chats show as plain files. The
recipe is [`pets.yaml`](../.github/workflows/pets.yaml).

**On your own computer:** as in [Building Vector](building.md), from the `pets` branch.

## Try it

**With made-up chats and no account.** Vector's offline demo mode saves nothing and needs no login. From the
repository's folder, with `vector-app.exe` copied into it, in PowerShell:

```powershell
$env:VECTOR_PETS = "$PWD\docs\pets"
.\vector-app.exe --fixtures "$PWD\crates\vector-app\reference\fixtures.json" --data-dir demo-data
```

`VECTOR_PETS` names a folder to look for packs in, in place of the data folder's `pets`.

**With an account.** This is a preview of an unreleased version, so give it a data folder of its own instead of letting
it open the one your installed Vector uses:

```powershell
.\vector-app.exe --data-dir C:\vector-pets-data
```

Then put your pack into `C:\vector-pets-data\pets`.

**In the window:** click the pet to hack it, click fast to shoot it down, drag it to throw it, and right-click it for
everything else, including **Demo**, which shows all it can do. Settings > Appearance > Display > **Show Pet** turns it
off and on. Vector's own Reduce Motion switch hides it too.

## Limits

- Built and tried on Windows only. The code isn't tied to Windows, but nobody has run it on Linux or macOS yet. There
  are no pets on Android or the web.
- Its menu is in English only.
- Official Vector doesn't have this, so every newer Vector has to be merged in by hand.
- The robot in the video is a fan project, not affiliated with or endorsed by the owners of the game it comes from. Its
  pictures and sounds aren't in this repository and aren't offered for download.
