# Changelog

## 0.2.4 (2026-12-27)

- When no frame has a subject, the summary line says `mean score none` instead of `mean score 0.0`, which looked like a bad
  score. Scripts that read a number there need to allow for `none` (#24).

## 0.2.3 (2026-12-27)

- `--show OUT.webp` with a video gives the last frame, like the other image types, instead of an animation (#20).
- A failed or stopped run no longer leaves an empty new CSV behind (#20).
- Skill: a page or image without a subject is no longer ranked as the worst score.
- Building needs Rust 1.94 or newer; this is now checked (the docs said 1.85).

## 0.2.2 (2026-12-26)

- A damaged or cut-off input is no longer passed off as a clean result: the readable part is still scored, with a
  message and exit code 2 (#16).
- Images with `%d` or `%20d` in the name or folder (`50%done.png`, `my%20drawing.jpg`) work (#16).
- An existing CSV is only replaced once the run has finished, so an overlay that cannot be written (a folder, an unknown
  type, no permission) no longer costs it (#16).

## 0.2.1 (2026-12-26)

- Photos with an EXIF rotation (portrait phone JPEGs) are no longer squashed to landscape before scoring.
- `--show` works for videos and images with an odd width or height (the last column/row is cropped for H.264), and
  keeps the pixel aspect ratio of anamorphic video.
- File names like `take:2.mp4` and output names starting with `-` work; a non-UTF-8 path gives an error, not a crash.
- A hard link to the input is refused as output, `--csv` and `--show` can no longer be the same file, and a bad
  `--csv` path or a missing `--show` folder no longer costs an existing file at the other path.

## 0.2.0 (2026-12-20)

- Overlay: anti-aliased, see-through drawing (white phi hairlines and golden spiral with a soft shadow, thin subject
  ring, glowing target dot, coral → amber → mint score colours, score in a rounded pill). Scores and CSV unchanged;
  overlay speed ~45 fps on 1920x804 (#4).
- Skill: `soffice` runs under a 120 s timeout, and "source file could not be loaded" now names the missing
  LibreOffice part (#3).

## 0.1.0

- First version: per-frame golden-ratio scoring for video and images (CSV), the overlay as a video or an image, and
  the `ratio-golden` Claude Code skill for videos, images, PDFs and office documents.
