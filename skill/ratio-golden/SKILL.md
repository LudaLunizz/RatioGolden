---
name: ratio-golden
description: Score how well a video, image, PDF or office document follows golden-ratio composition (phi grid + golden spiral), per frame or per page, with an optional overlay. Use when the user types /ratio-golden or says "golden ratio check on X", "run ratio golden on this", "how is the composition of this video/image/page", "show the golden spiral on X".
argument-hint: "FILE [show]"
---

Run the `ratio-golden` program on the file the user points at. If `command -v ratio-golden` finds nothing, tell the user to install it (see the README of https://github.com/LudaLunizz/RatioGolden) and stop. It also needs `ffmpeg` and `ffprobe`.

**Mode.** Hidden (CSV only) by default. Make the overlay only when the user asks to see it ("show", "overlay", "draw the spiral").
**Output.** Next to the input: `<stem>.golden.csv`, plus `<stem>.golden.mp4` (video) or `<stem>.golden.png` (image, page). Never write over the input; the program refuses that too.

Pick the route by file type (`file --mime-type -b FILE` when the extension is unclear):

1. **Video** (mp4, mkv, mov, webm, ...):
   `nice -n 10 ratio-golden VIDEO --csv DIR/STEM.golden.csv [--show DIR/STEM.golden.mp4]`.
   Runs at about 100 fps hidden at 1080p, and 45 fps with the overlay at 1920x804. For anything over a few minutes, say how long it will take and run it in the background.
2. **Image** (png, jpg, webp, bmp, tiff, ...):
   `ratio-golden IMAGE --csv DIR/STEM.golden.csv [--show DIR/STEM.golden.png]`.
3. **PDF**: render the pages, then score each page as an image:
   `D=$(mktemp -d); pdftoppm -r 72 -png [-f FIRST -l LAST] PDF "$D/page"`, then for each `$D/page-*.png` run route 2 with
   `--csv "${p%.png}.golden.csv"` (and `--show "${p%.png}.golden.png"` when asked). Ask for a page range if the PDF has more than 50 pages (`pdfinfo`).
   Afterwards, copy the overlays and CSVs the user wants into a `STEM.golden/` folder next to the PDF.
4. **Office document** (docx, odt, pptx, odp, xlsx, ...): convert it to PDF first
   (`timeout 120 soffice --headless --convert-to pdf --outdir "$(mktemp -d)" FILE`), then take route 3.
   "source file could not be loaded" usually means the LibreOffice part for that type is not installed
   (Debian/Ubuntu: `libreoffice-writer` for text, `-impress` for slides, `-calc` for sheets): tell the user, don't install it yourself.
5. Anything else (text, audio, archives): say there is nothing visual to score and stop.

**Reading the result.** Exit code 2 = the input is damaged and only the readable part is scored: say so in the reply. The program's last lines give the frames, how many have a subject, the mean score and the % of frames >= 70. The CSV columns are `frame, time_s, subject_x, subject_y, grid_point, grid_dist, spiral_eye, spiral_dist, match, score` (0-1 coordinates, y down; empty = no clear subject).
- Score: 100 = subject on a phi point or spiral eye; about 29 = dead centre; 0 = 0.236 or more away.
- "0 with a subject" = no score, not a bad one: ignore the printed mean 0.0, say so, and leave that page or image out of best and worst. If the image has transparency, flatten it and run again.
- Reply in a few lines: the mean score (per page for a PDF, best and worst page), where the subject sits, which golden point is nearest, and which way to move or crop so it lands on that point (e.g. "subject at 0.48/0.53, nearest is the bottom-left phi point at 0.382/0.618: crop or move it left and down").
- For videos, also name the stretches with the best and worst scores (group the CSV by second).
- When you made an overlay image, open it with Read and check it before describing it.

Known limits (say so when they apply): one subject point per frame, so two equally strong regions give a point between them; HUD/UI and text count as salient; transparency is ignored (flatten a transparent image first); `time_s` assumes a constant frame rate. On text pages, the "subject" is the densest block of contrast, so treat the score as a layout balance hint, not a verdict.
