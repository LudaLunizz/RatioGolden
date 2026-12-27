# Ratio Golden

Scores the golden-ratio composition of every frame of a video, an image, or (through the Claude Code skill) every
page of a PDF or office document. Rust, std only; needs `ffmpeg` + `ffprobe`.

<picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/LudaLunizz/RatioGolden/main/assets/demo-dark.gif"><source media="(prefers-color-scheme: light)" srcset="https://raw.githubusercontent.com/LudaLunizz/RatioGolden/main/assets/demo-light.gif"><img src="https://raw.githubusercontent.com/LudaLunizz/RatioGolden/main/assets/demo-dark.gif" width="640" alt="Ratio Golden overlay: phi grid, golden spiral and live score on gameplay footage"></picture>

```
ratio-golden VIDEO                         # hidden: CSV only (./<name>.golden.csv)
ratio-golden VIDEO --csv OUT.csv           # hidden, own CSV path
ratio-golden VIDEO --show OUT.mp4          # visible: CSV + video with the overlay (audio copied)
ratio-golden IMAGE --show OUT.png          # an image in, the overlay as an image out (png/jpg/webp/bmp/tiff)
```

Exit code: 0 = done, 1 = failed (an existing CSV is left as it was; an existing overlay may already be overwritten),
2 = done, but the input is damaged and only the readable part is scored.

## What's new in 0.2.3

- `--show OUT.webp` with a video gives one still (the last frame), like the other image types, instead of an animation.
- A failed or stopped run no longer leaves an empty CSV behind.
- Skill: a page or image without a subject is no longer ranked as the worst score.

Full history in [CHANGELOG.md](CHANGELOG.md).

## Install

Building needs Rust 1.94 or newer.

```
git clone https://github.com/LudaLunizz/RatioGolden && cd RatioGolden
cargo build --release
install -m 755 target/release/ratio-golden ~/.local/bin/       # or anywhere on your PATH
ln -s "$PWD/skill/ratio-golden" ~/.claude/skills/ratio-golden   # the Claude Code skill
```

The skill also uses `pdftoppm` (poppler-utils) for PDFs and `soffice` (LibreOffice) for office documents.
Then in Claude Code: `/ratio-golden some-video.mp4` or "golden ratio check on page 3 of report.pdf, show it".

## What it calculates per frame

1. **Subject**: frequency-tuned saliency (Achanta 2009) on a 160-cell-wide grid: each cell's Lab colour distance
   to the frame's mean colour. Subject = the saliency-weighted centre (weights ^4). Flat frames (max ΔE < 3) have no subject.
2. **Golden targets** (normalized 0-1, y down):
   - phi grid points: x, y ∈ {0.382, 0.618}
   - golden-spiral eyes: x, y ∈ {0.276, 0.724} (the spiral is stretched to the frame like Lightroom/Photoshop crop overlays)
3. **Score** 0-100: 100 on a target, 0 at distance 0.236 (the gap between the two phi lines). Centre of frame ≈ 29.

## CSV columns

`frame, time_s, subject_x, subject_y, grid_point, grid_dist, spiral_eye, spiral_dist, match, score`
(`match` = `grid` or `spiral`, whichever is closer; empty fields = no subject in that frame.
When no frame has one, the summary line says `mean score none`.)

## Overlay (`--show`)

Anti-aliased, see-through: white phi hairlines and golden spiral (corner nearest the subject) with a soft shadow, a
ring on the subject, a line + glowing dot to the nearest golden point in the score colour (coral → amber → mint),
and the score in a rounded pill top-left.
The drawn spiral/target only switches when another one is clearly closer (0.02), so a subject on the centre line
does not flicker; the CSV always has the raw per-frame result. With an image as `--show` target, a video input gives
its last frame.

## Tests

`cargo test`: spiral geometry, scores, saliency on a synthetic box, flat frames, hold logic; end to end: a synthetic
640x360 video (hidden and visible CSV byte-identical, box on the phi point → score ≥ 90, centre → ~29, overlay keeps
size/frame count/audio, phi line pixel check), a still image in and a real PNG out, an EXIF-rotated photo,
odd sizes, wide pixels and awkward file names, a video to a WebP still, a cut-off video, and refusing outputs that would overwrite the input or each other.
Speed on 1080p60 game footage: ~113 fps hidden; with the overlay ~45 fps on 1920x804.

## Limits

- Damage is only reported when ffmpeg notices it; some codecs (VP9, for example) can decode a damaged part without an error.
- One subject point: two equally strong regions give a centre between them.
- HUD/UI and text count as salient. Constant frame rate assumed for `time_s`. Output is tagged BT.709.
- Transparency is ignored: black shapes on a transparent background can read as a flat frame; flatten the image first.

## License

GPL-3.0-only, see [LICENSE](LICENSE).

Copyright © 2026 LudaLunizz.

Contact: hello@ludalunizz.com.
