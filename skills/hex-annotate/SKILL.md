---
name: hex-annotate
description: Read Hex Annotate screen captures, where someone recorded their screen while talking, clicking, and drawing red marks on it. Use whenever a message names or attaches a .hexannotation or legacy .scrawl bundle, a capture’s summary.md, contact-sheet.png, or frames/, when the user says "look at my capture" or refers to something they just recorded or drew, or when you need `hex annotate` to list or read captures. It also applies when a message starts with a `[hex-annotate …]` header, or the older `[scrawl …]` header from earlier versions.
license: MIT
---

# Hex captures

Hex's Annotate records someone's screen, their voice, clicks, and red ink, and
packs the result into a `.hexannotation` folder (or an older `.scrawl` bundle).
They sent it to show you a problem instead of describing it, so the capture is
the bug report. Read it closely before you answer, and don't ask them to
explain again what the capture already shows.

## Read the bundle first

1. `contact-sheet.png` shows every keyframe in time order, left to right and
   top to bottom, each with its number `N` in a small chip in a corner (the
   `#N` in `summary.md`). Open it, or the individual images in `frames/`
   (`frame-03.png` is #3), before changing anything: the marks and words only
   make sense on the images, and an image often shows the problem itself.
2. `summary.md` names what was recorded, its length, and one line per
   keyframe: `- #3 (0:10) “…”`, with what was said or done there. `⚑` marks a
   moment the person flagged on purpose.
3. `annotation.json` (`{"formatVersion":1,"annotation":{…}}`, or `scrawl.json`
   in older bundles) is the full manifest: `keyframes`, `marks` with shape and
   box, `strokes`, `events`, `transcript.words` with times, and the `target`
   app and window. Speech recognition mishears names and code terms, so trust
   the screen when the two disagree.
4. `recording.mp4` and `audio.wav` are the source media. Retention may have
   removed them; the images and the manifest stay.

Markers at a glance: red strokes, circles, underlines, and arrows are the
person's marks and point at the problem, and a tapering red trail is the laser
pointer. Coordinates in `summary.md` are fractions of the captured area from
the top left (x 0.51 is just right of centre). When several marks sit on one
screen the text numbers them in drawing order (`①`, `②`).

Answer with the moments named the way the summary names them, as in
#3 (0:10), so the person can find them.

## hex annotate

`command -v hex` finds the command when it is on PATH. On macOS, if PATH has
none, run `/Applications/Hex.app/Contents/MacOS/hex`. It works with Hex closed.

```sh
hex annotate list                    # id, length and summary of each capture
hex annotate summary <capture>       # summary.md, rendered from the manifest
hex annotate show <capture>          # the manifest as JSON
hex annotate validate <capture>      # counts of strokes, marks and keyframes
```

`<capture>` is an id from `list` or a path to the bundle. Add `--dir <folder>`
when the captures live somewhere other than Hex's own annotations folder.

When the problem is motion, or happens between two keyframes, look at
`recording.mp4` itself. A moment in the summary is `videoOffsetMs` (from
`annotation.json`) away from the same moment in the video:

```sh
hex annotate seek 0:21 <videoOffsetMs>   # prints where 0:21 is in the video
```

Leave the bundle as it is. Hex manages those files, so write anything you
extract somewhere else.
