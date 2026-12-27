//! ratio-golden: finds the golden-ratio composition in every frame of a video or image.
//!
//! Per frame: a saliency map (Achanta 2009 frequency-tuned: each cell's Lab colour distance to
//! the frame mean) gives the subject point; that point is measured against the four phi-grid
//! points (0.382 / 0.618) and the four golden-spiral eyes (0.276 / 0.724).
//! Hidden: writes a per-frame CSV. Visible (`--show OUT`): also renders the overlay, as a
//! video or an image depending on OUT's extension.
//! Needs ffmpeg + ffprobe on PATH.

use std::f64::consts::FRAC_PI_2;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};

const PHI: f64 = std::f64::consts::GOLDEN_RATIO;
/// Analysis grid width in cells; the height follows the aspect ratio.
const AW: usize = 160;
/// Saliency weight exponent: higher locks the centroid harder onto the strongest region.
const SHARP: i32 = 4;
/// Frames whose strongest colour contrast is below this (CIE76 delta E) have no subject.
const FLAT: f64 = 3.0;
/// Normalized distance where the score reaches 0: the gap between the two phi lines (0.236).
const SCORE_RANGE: f64 = 2.0 / PHI - 1.0;
/// A frame with at least this score counts as well composed in the summary.
const GOOD: f64 = 70.0;
const CORNERS: [&str; 4] = ["top-left", "top-right", "bottom-left", "bottom-right"];

const USAGE: &str = "usage: ratio-golden VIDEO|IMAGE [--csv OUT.csv] [--show OUT.mp4|OUT.png]
  hidden (default): writes the per-frame CSV only (default ./<name>.golden.csv)
  --show OUT.mp4:   also renders the video with the golden-ratio overlay (audio copied)
  --show OUT.png:   image out (png/jpg/webp/...): the overlay on the image (last frame of a video)
  exit code: 0 = done, 1 = failed, 2 = done, but the input is damaged and only the readable part is scored";

/// Phi-grid line positions, normalized.
fn grid() -> [f64; 2] {
    [1.0 - 1.0 / PHI, 1.0 / PHI]
}

/// Golden-spiral eye offset, normalized (0.7236).
fn eye() -> f64 {
    PHI / 5f64.sqrt()
}

struct Target {
    kind: &'static str,
    corner: usize,
    x: f64,
    y: f64,
}

fn targets() -> Vec<Target> {
    let ([lo, hi], e) = (grid(), eye());
    let mut t = Vec::new();
    for corner in 0..4 {
        let (right, bottom) = (corner % 2 == 1, corner >= 2);
        let pick = |far: bool, a: f64, b: f64| if far { b } else { a };
        t.push(Target { kind: "grid", corner, x: pick(right, lo, hi), y: pick(bottom, lo, hi) });
        t.push(Target { kind: "spiral", corner, x: pick(right, 1.0 - e, e), y: pick(bottom, 1.0 - e, e) });
    }
    t
}

/// Golden spiral with its eye in `corner`, as normalized (x, y) points, y down.
/// Built in a golden rectangle [0,phi]x[0,1] (y up) from corner (0,0) inward, then stretched to the
/// frame the way photo-editor crop overlays do.
fn spiral(corner: usize) -> Vec<(f64, f64)> {
    let ex = PHI * eye(); // 1.1708
    let ey = 1.0 - eye(); // 0.2764
    let (r0, a0) = (ex.hypot(ey), (-ey).atan2(-ex));
    (0..=1200)
        .map(|i| {
            let turn = i as f64 / 100.0; // quarter turns; 12 shrink the radius to ~0.3 %
            let (r, a) = (r0 * PHI.powf(-turn), a0 - turn * FRAC_PI_2);
            let (u, v) = ((ex + r * a.cos()) / PHI, 1.0 - (ey + r * a.sin()));
            (if corner % 2 == 1 { u } else { 1.0 - u }, if corner >= 2 { v } else { 1.0 - v })
        })
        .collect()
}

fn lab(r: f64, g: f64, b: f64) -> [f64; 3] {
    let lin = |c: f64| {
        let c = c / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let fx = f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047);
    let fy = f(0.2126 * r + 0.7152 * g + 0.0722 * b);
    let fz = f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Box-downscales an RGB frame to the aw x ah analysis grid, in Lab.
fn lab_grid(rgb: &[u8], w: usize, h: usize, aw: usize, ah: usize) -> Vec<[f64; 3]> {
    let col: Vec<usize> = (0..w).map(|x| x * aw / w).collect();
    let mut sum = vec![[0u64; 4]; aw * ah];
    for (y, line) in rgb.chunks_exact(w * 3).enumerate() {
        let row = y * ah / h * aw;
        for (px, &c) in line.as_chunks::<3>().0.iter().zip(&col) {
            let s = &mut sum[row + c];
            s[0] += u64::from(px[0]);
            s[1] += u64::from(px[1]);
            s[2] += u64::from(px[2]);
            s[3] += 1;
        }
    }
    sum.iter()
        .map(|s| {
            let n = s[3].max(1) as f64;
            lab(s[0] as f64 / n, s[1] as f64 / n, s[2] as f64 / n)
        })
        .collect()
}

/// Saliency-weighted centroid of the frame, normalized; None on a flat frame.
fn subject(cells: &[[f64; 3]], aw: usize, ah: usize) -> Option<(f64, f64)> {
    let n = cells.len() as f64;
    let mean = cells.iter().fold([0.0; 3], |m, c| [m[0] + c[0] / n, m[1] + c[1] / n, m[2] + c[2] / n]);
    let sal: Vec<f64> = cells
        .iter()
        .map(|c| ((c[0] - mean[0]).powi(2) + (c[1] - mean[1]).powi(2) + (c[2] - mean[2]).powi(2)).sqrt())
        .collect();
    let max = sal.iter().copied().fold(0.0, f64::max);
    if max < FLAT {
        return None;
    }
    let (mut sw, mut sx, mut sy) = (0.0, 0.0, 0.0);
    for (i, s) in sal.iter().enumerate() {
        let wgt = (s / max).powi(SHARP);
        sw += wgt;
        sx += wgt * ((i % aw) as f64 + 0.5);
        sy += wgt * ((i / aw) as f64 + 0.5);
    }
    Some((sx / sw / aw as f64, sy / sw / ah as f64))
}

struct Analysis<'a> {
    x: f64,
    y: f64,
    grid: (&'a Target, f64),
    spiral: (&'a Target, f64),
    score: f64,
}

impl<'a> Analysis<'a> {
    fn best(&self) -> &'a Target {
        if self.grid.1 <= self.spiral.1 { self.grid.0 } else { self.spiral.0 }
    }
}

fn analyse(ts: &[Target], x: f64, y: f64) -> Analysis<'_> {
    let nearest = |kind: &str| {
        ts.iter()
            .filter(|t| t.kind == kind)
            .map(|t| (t, (t.x - x).hypot(t.y - y)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("4 targets per kind")
    };
    let (grid, spiral) = (nearest("grid"), nearest("spiral"));
    let score = 100.0 * (1.0 - grid.1.min(spiral.1) / SCORE_RANGE).max(0.0);
    Analysis { x, y, grid, spiral, score }
}

struct Canvas<'a> {
    px: &'a mut [u8],
    /// Coverage per pixel for the shape being built; `paint` blends it in once, so overlapping
    /// segments of one stroke never stack their alpha.
    mask: &'a mut [f32],
    w: usize,
    h: usize,
    dirty: Option<[usize; 4]>,
}

const BLACK: [u8; 3] = [0, 0, 0];
const WHITE: [u8; 3] = [255, 255, 255];
/// Digit width as a share of its height.
const DIGIT_W: f64 = 0.56;

/// Stroke digits in a unit box (x stretched by DIGIT_W), drawn with round joins.
fn digit(d: u8) -> Vec<Vec<(f64, f64)>> {
    let (tl, tr, ml, mr, bl, br) = ((0.0, 0.0), (1.0, 0.0), (0.0, 0.5), (1.0, 0.5), (0.0, 1.0), (1.0, 1.0));
    match d {
        0 => vec![vec![tl, tr, br, bl, tl]],
        1 => vec![vec![(0.15, 0.2), (0.6, 0.0), (0.6, 1.0)]],
        2 => vec![vec![tl, tr, mr, ml, bl, br]],
        3 => vec![vec![tl, tr, br, bl], vec![(0.25, 0.5), mr]],
        4 => vec![vec![tl, ml, mr], vec![tr, br]],
        5 => vec![vec![tr, tl, ml, mr, br, bl]],
        6 => vec![vec![tr, tl, bl, br, mr, ml]],
        7 => vec![vec![tl, tr, (0.35, 1.0)]],
        8 => vec![vec![tl, tr, br, bl, tl], vec![ml, mr]],
        _ => vec![vec![mr, ml, tl, tr, br, bl]],
    }
}

impl<'a> Canvas<'a> {
    fn new(px: &'a mut [u8], mask: &'a mut [f32], w: usize, h: usize) -> Self {
        Canvas { px, mask, w, h, dirty: None }
    }

    /// Adds a shape by its signed distance `sd` (pixels, < 0 inside) within box `b`.
    /// `feather` 1 = anti-aliased edge; larger = soft glow/shadow.
    fn cover(&mut self, b: [f64; 4], feather: f64, sd: impl Fn(f64, f64) -> f64) {
        let lo = |v: f64| (v - feather).floor().max(0.0) as usize;
        let hi = |v: f64, m: usize| ((v + feather).ceil().max(0.0) as usize).min(m);
        let (x0, y0, x1, y1) = (lo(b[0]), lo(b[1]), hi(b[2], self.w), hi(b[3], self.h));
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for y in y0..y1 {
            for x in x0..x1 {
                let c = (0.5 - sd(x as f64 + 0.5, y as f64 + 0.5) / feather).clamp(0.0, 1.0) as f32;
                let m = &mut self.mask[y * self.w + x];
                *m = m.max(c);
            }
        }
        let d = self.dirty.get_or_insert([x0, y0, x1, y1]);
        *d = [d[0].min(x0), d[1].min(y0), d[2].max(x1), d[3].max(y1)];
    }

    /// Polyline in pixels, round caps and joins.
    fn stroke(&mut self, pts: &[(f64, f64)], r: f64, feather: f64) {
        for s in pts.windows(2) {
            let ((ax, ay), (bx, by)) = (s[0], s[1]);
            let (dx, dy) = (bx - ax, by - ay);
            let len2 = (dx * dx + dy * dy).max(1e-12);
            let b = [ax.min(bx) - r, ay.min(by) - r, ax.max(bx) + r, ay.max(by) + r];
            self.cover(b, feather, |x, y| {
                let t = (((x - ax) * dx + (y - ay) * dy) / len2).clamp(0.0, 1.0);
                (x - ax - t * dx).hypot(y - ay - t * dy) - r
            });
        }
    }

    fn disc(&mut self, x: f64, y: f64, r: f64, feather: f64) {
        self.cover([x - r, y - r, x + r, y + r], feather, |px, py| (px - x).hypot(py - y) - r);
    }

    fn ring(&mut self, x: f64, y: f64, r: f64, width: f64) {
        let o = r + width;
        self.cover([x - o, y - o, x + o, y + o], 1.0, |px, py| ((px - x).hypot(py - y) - r).abs() - width / 2.0);
    }

    fn pill(&mut self, b: [f64; 4]) {
        let rad = (b[3] - b[1]) / 2.0;
        let (cx, cy, hx, hy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0, (b[2] - b[0]) / 2.0 - rad, 0.0);
        self.cover(b, 1.0, |x, y| {
            let (qx, qy) = ((x - cx).abs() - hx, (y - cy).abs() - hy);
            qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad
        });
    }

    /// Blends colour `c` at `alpha` through the mask, then clears it.
    fn paint(&mut self, c: [u8; 3], alpha: f32) {
        let Some([x0, y0, x1, y1]) = self.dirty.take() else { return };
        for y in y0..y1 {
            for x in x0..x1 {
                let k = y * self.w + x;
                let m = std::mem::take(&mut self.mask[k]);
                if m > 0.0 {
                    let a = m * alpha;
                    for (p, &v) in self.px[k * 3..k * 3 + 3].iter_mut().zip(&c) {
                        *p = (f32::from(*p) + (f32::from(v) - f32::from(*p)) * a).round() as u8;
                    }
                }
            }
        }
    }
}

/// Coral (0) -> amber (50) -> mint (100).
fn score_colour(score: f64) -> [u8; 3] {
    let (lo, mid, hi) = ([255.0, 92.0, 95.0], [255.0, 184.0, 72.0], [61.0, 220.0, 151.0]);
    let t = (score / 50.0).clamp(0.0, 2.0);
    let (a, b, t) = if t <= 1.0 { (lo, mid, t) } else { (mid, hi, t - 1.0) };
    [0, 1, 2].map(|i| (a[i] + (b[i] - a[i]) * t).round() as u8)
}

/// Overlay only: keeps the previously drawn target unless the new one is clearly closer, so a
/// subject sitting on a tie (e.g. the centre line) does not make the spiral flicker.
fn hold<'a>(prev: Option<&'a Target>, new: &'a Target, x: f64, y: f64) -> &'a Target {
    const HOLD: f64 = 0.02;
    match prev {
        Some(p) if (p.x - x).hypot(p.y - y) < (new.x - x).hypot(new.y - y) + HOLD => p,
        _ => new,
    }
}

/// `shown` = (spiral eye, best target) to draw, after `hold`.
fn draw(c: &mut Canvas, a: Option<(&Analysis, (&Target, &Target))>, spirals: &[Vec<(f64, f64)>]) {
    let (w, h) = (c.w as f64, c.h as f64);
    let u = (h / 1080.0).max(0.4); // 1 at 1080p
    let px = |p: &[(f64, f64)]| p.iter().map(|&(x, y)| (x * w, y * h)).collect::<Vec<_>>();
    let lines: Vec<_> = grid().iter().flat_map(|&g| [px(&[(g, 0.0), (g, 1.0)]), px(&[(0.0, g), (1.0, g)])]).collect();
    // Grid: soft shadow, then a see-through hairline.
    for l in &lines {
        c.stroke(l, u, 6.0 * u);
    }
    c.paint(BLACK, 0.22);
    for l in &lines {
        c.stroke(l, (0.9 * u).max(0.6), 1.0);
    }
    c.paint(WHITE, 0.5);
    let Some((a, (eye_t, best))) = a else { return };
    let sp = px(&spirals[eye_t.corner]);
    c.stroke(&sp, 1.5 * u, 8.0 * u);
    c.paint(BLACK, 0.3);
    c.stroke(&sp, (1.4 * u).max(0.7), 1.0);
    c.paint(WHITE, 0.85);

    let col = score_colour(a.score);
    let (sx, sy, tx, ty) = (a.x * w, a.y * h, best.x * w, best.y * h);
    c.stroke(&[(sx, sy), (tx, ty)], (1.3 * u).max(0.7), 1.0);
    c.paint(col, 0.9);
    // Target: glow, white rim, colour core.
    c.disc(tx, ty, 14.0 * u, 18.0 * u);
    c.paint(col, 0.45);
    c.disc(tx, ty, 8.0 * u + 1.0, 1.0);
    c.paint(WHITE, 0.95);
    c.disc(tx, ty, 6.0 * u + 0.5, 1.0);
    c.paint(col, 1.0);
    // Subject: frosted disc, thin ring, centre dot.
    let r = h / 30.0;
    c.disc(sx, sy, r, 1.0);
    c.paint(WHITE, 0.14);
    c.ring(sx, sy, r, (2.0 * u).max(1.0));
    c.paint(WHITE, 0.95);
    c.disc(sx, sy, 3.0 * u + 0.5, 1.0);
    c.paint(WHITE, 0.95);

    // Score pill: colour dot + number.
    let text = (a.score.round() as u32).to_string();
    let s = (h / 26.0).max(8.0);
    let (pad, dot, adv) = (s * 0.55, s * 0.3, s * (DIGIT_W + 0.3));
    let m = h / 36.0;
    let tx0 = m + pad + 2.0 * dot + pad * 0.7;
    let b = [m, m, tx0 + text.len() as f64 * adv - s * 0.3 + pad * 1.1, m + s + 2.0 * pad];
    c.pill(b);
    c.paint(BLACK, 0.55);
    c.disc(m + pad + dot, m + pad + s / 2.0, dot, 1.0);
    c.paint(col, 1.0);
    for (k, ch) in text.bytes().enumerate() {
        let x = tx0 + k as f64 * adv;
        for p in digit(ch - b'0') {
            let pts: Vec<_> = p.iter().map(|&(dx, dy)| (x + dx * DIGIT_W * s, m + pad + dy * s)).collect();
            c.stroke(&pts, s * 0.08, 1.0);
        }
    }
    c.paint(WHITE, 1.0);
}

struct Video {
    w: usize,
    h: usize,
    fps: String,
    fps_f: f64,
    /// Sample (pixel) aspect ratio as ffmpeg's `setsar` takes it; not 1/1 on anamorphic video.
    sar: String,
}

fn probe(path: &str) -> Result<Video, String> {
    let mut c = Command::new("ffprobe");
    add_input(&mut c, path)?;
    let out = c
        // One decoded frame too: a JPEG's EXIF rotation is only on the frame, not on the stream.
        .args(["-v", "error", "-select_streams", "v:0", "-read_intervals", "%+#1", "-show_entries"])
        .args(["stream=width,height,r_frame_rate,sample_aspect_ratio:stream_side_data=rotation:frame_side_data=rotation"])
        .args(["-of", "default=nw=1"])
        .output()
        .map_err(|e| format!("ffprobe: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)?.strip_prefix('=')).map(str::trim);
    let num = |k: &str| get(k).and_then(|v| v.parse::<usize>().ok()).filter(|&v| v > 0);
    let (Some(w), Some(h), Some(fps)) = (num("width"), num("height"), get("r_frame_rate")) else {
        return Err(format!("{path}: no video stream ({})", String::from_utf8_lossy(&out.stderr).trim()));
    };
    let (rate, per) = fps.split_once('/').unwrap_or((fps, "1"));
    let fps_f = rate.parse::<f64>().ok().zip(per.parse::<f64>().ok()).map(|(n, d)| n / d);
    let Some(fps_f) = fps_f.filter(|f| f.is_finite() && *f > 0.0) else {
        return Err(format!("{path}: unknown frame rate {fps}"));
    };
    // ffmpeg auto-rotates phone video and photos, so a 90-degree rotation swaps the decoded size.
    let turned = get("rotation").and_then(|r| r.parse::<i32>().ok()).is_some_and(|r| r.rem_euclid(180) == 90);
    let (w, h) = if turned { (h, w) } else { (w, h) };
    let sar = get("sample_aspect_ratio").and_then(|s| s.split_once(':')).filter(|&(n, d)| n != "0" && d != "0");
    let sar = sar.map_or("1/1".into(), |(n, d)| if turned { format!("{d}/{n}") } else { format!("{n}/{d}") });
    Ok(Video { w, h, fps: fps.to_string(), fps_f, sar })
}

/// `file:` keeps ffmpeg from reading `take:2.mp4` as a protocol or `-x.mp4` as an option.
fn file_url(path: &str) -> String {
    format!("file:{path}")
}

/// Like `file_url`, but leaves anything that is not a local file (a URL) to ffmpeg.
fn input_url(path: &str) -> String {
    if Path::new(path).exists() { file_url(path) } else { path.into() }
}

/// ffmpeg reads an image called `50%done.png` as a numbered series, whatever the escaping.
fn looks_numbered(path: &str) -> bool {
    cfg!(unix) && path.contains('%') && is_image(path) && Path::new(path).is_file()
}

/// Adds `-i`; an image with a `%` name goes in as stdin, where ffmpeg cannot see that name.
fn add_input(c: &mut Command, path: &str) -> Result<(), String> {
    if looks_numbered(path) {
        c.args(["-i", "file:/dev/stdin"]).stdin(File::open(path).map_err(|e| format!("{path}: {e}"))?);
    } else {
        c.args(["-i", &input_url(path)]);
    }
    Ok(())
}

/// Passes ffmpeg's errors on to our stderr and counts them: it exits 0 as long as some frames decode.
fn count_errors(log: impl Read) -> usize {
    BufReader::new(log)
        .split(b'\n')
        .map_while(Result::ok)
        .map(|l| String::from_utf8_lossy(&l).into_owned())
        // a frame with visible damage is only a warning to ffmpeg
        .filter(|l| ["[error]", "[fatal]", "corrupt decoded frame"].iter().any(|k| l.contains(k)))
        .inspect(|l| eprintln!("{l}"))
        .count()
}

fn is_image(path: &str) -> bool {
    let ext = Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase());
    matches!(ext.as_deref(), Some("png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff"))
}

/// Also true for two hard links to one file: writing to one destroys the other.
#[cfg(unix)]
fn same_file(a: &str, b: &str) -> bool {
    use std::os::unix::fs::MetadataExt;
    matches!((std::fs::metadata(a), std::fs::metadata(b)), (Ok(x), Ok(y)) if (x.dev(), x.ino()) == (y.dev(), y.ino()))
}

#[cfg(not(unix))]
fn same_file(a: &str, b: &str) -> bool {
    matches!((Path::new(a).canonicalize(), Path::new(b).canonicalize()), (Ok(x), Ok(y)) if x == y)
}

fn run() -> Result<ExitCode, String> {
    let args: Result<Vec<_>, _> = std::env::args_os().skip(1).map(|a| a.into_string()).collect();
    let mut args = args.map_err(|a| format!("not a UTF-8 path, rename it first: {}", a.display()))?.into_iter();
    let (mut input, mut csv_path, mut show) = (None, None, None);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--csv" => csv_path = Some(args.next().ok_or("--csv needs a path")?),
            "--show" => show = Some(args.next().ok_or("--show needs a path")?),
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            s if s.starts_with('-') || input.is_some() => return Err(format!("unexpected argument {s}\n{USAGE}")),
            _ => input = Some(a),
        }
    }
    let input = input.ok_or(USAGE)?;
    let csv_path = csv_path.unwrap_or_else(|| {
        let stem = Path::new(&input).file_stem().map_or("video".into(), |s| s.to_string_lossy());
        format!("{stem}.golden.csv")
    });
    for out in std::iter::once(&csv_path).chain(&show) {
        if same_file(out, &input) {
            return Err(format!("refusing to overwrite the input with {out}"));
        }
    }
    let v = probe(&input)?;
    let (aw, ah) = (AW.min(v.w), ((AW.min(v.w) * v.h + v.w / 2) / v.w).clamp(1, v.h));

    // Opened before the encoder starts, so a bad CSV path does not cost an existing overlay, but not emptied:
    // only a finished run replaces an existing CSV. Kept open so the reader of a named pipe stays connected.
    let csv_err = |e: std::io::Error| format!("{csv_path}: {e}");
    let created = File::create_new(&csv_path).is_ok();
    let csv_open = OpenOptions::new().write(true).create(true).truncate(false).open(&csv_path).map_err(csv_err)?;
    let same_out = show.as_ref().is_some_and(|out| same_file(out, &csv_path));
    if created {
        // The path works; gone again until the run has finished, so a failed or stopped run leaves no empty CSV.
        drop(csv_open);
        // lint-allow(drop-call-result): if it stays, the finished run writes into it
        let _ = std::fs::remove_file(&csv_path);
    }
    if same_out {
        return Err(format!("--csv and --show are the same file: {csv_path}"));
    }

    let mut c = Command::new("ffmpeg");
    c.args(["-v", "level+warning", "-nostdin"]);
    add_input(&mut c, &input)?;
    let mut dec = c
        // scale = guard: the pipe must carry exactly w*h*3 bytes per frame
        .args(["-map", "0:v:0", "-vf", &format!("scale={}:{}", v.w, v.h)])
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg: {e}"))?;
    let log = dec.stderr.take().expect("piped");
    let errors = std::thread::spawn(move || count_errors(log));
    let mut enc = match &show {
        None => None,
        Some(out) => {
            let mut c = Command::new("ffmpeg");
            c.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24"])
                .args(["-s", &format!("{}x{}", v.w, v.h), "-framerate", &v.fps, "-i", "pipe:0"]);
            let (sar, out_url) = (&v.sar, file_url(out));
            if is_image(out) {
                // still image: ffmpeg picks the codec from the extension; -update keeps the last frame
                c.args(["-vf", &format!("setsar={sar}"), "-update", "1"]);
                if out.to_lowercase().ends_with(".webp") {
                    // ffmpeg's own choice for .webp is an animation of every frame
                    c.args(["-c:v", "libwebp", "-f", "image2"]);
                }
                c.arg(&out_url);
            } else {
                // yuv420p needs even sides: an odd frame loses its last column/row
                let vf = format!(
                    "crop=trunc(iw/2)*2:trunc(ih/2)*2:0:0,scale=out_color_matrix=bt709,format=yuv420p,setsar={sar}"
                );
                if !looks_numbered(&input) {
                    c.args(["-i", &input_url(&input), "-map", "0:v", "-map", "1:a?", "-c:a", "copy"]);
                }
                // shortcut: always tagged BT.709 (HD); upgrade if SD/HDR sources show a colour shift
                c.args(["-c:v", "libx264", "-preset", "medium", "-crf", "18", "-vf", &vf])
                    .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", &out_url]);
            }
            Some(c.stdin(Stdio::piped()).spawn().map_err(|e| format!("ffmpeg: {e}"))?)
        }
    };

    let mut src = dec.stdout.take().expect("piped");
    // shortcut: the CSV stays in memory until the end (~15 MB per hour at 60 fps); a temp file if that gets too big
    let mut csv =
        String::from("frame,time_s,subject_x,subject_y,grid_point,grid_dist,spiral_eye,spiral_dist,match,score\n");
    let (ts, spirals) = (targets(), (0..4).map(spiral).collect::<Vec<_>>());
    let mut buf = vec![0u8; v.w * v.h * 3];
    let mut mask = vec![0f32; v.w * v.h];
    let (mut n, mut found, mut total, mut good) = (0usize, 0usize, 0.0, 0usize);
    let mut held: Option<(&Target, &Target)> = None;
    loop {
        match src.read_exact(&mut buf) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("decoder: {e}")),
        }
        let a = subject(&lab_grid(&buf, v.w, v.h, aw, ah), aw, ah).map(|(x, y)| analyse(&ts, x, y));
        let t = n as f64 / v.fps_f; // CFR: frame index / fps
        csv += &match &a {
            Some(a) => {
                let (g, s, b) = (a.grid.0, a.spiral.0, a.best());
                found += 1;
                total += a.score;
                good += usize::from(a.score >= GOOD);
                format!(
                    "{n},{t:.4},{:.4},{:.4},{},{:.4},{},{:.4},{},{:.0}\n",
                    a.x, a.y, CORNERS[g.corner], a.grid.1, CORNERS[s.corner], a.spiral.1, b.kind, a.score
                )
            }
            None => format!("{n},{t:.4},,,,,,,,\n"),
        };
        if let Some(e) = enc.as_mut() {
            if let Some(a) = &a {
                let (s, b) = (held.map(|h| h.0), held.map(|h| h.1));
                held = Some((hold(s, a.spiral.0, a.x, a.y), hold(b, a.best(), a.x, a.y)));
            }
            draw(&mut Canvas::new(&mut buf, &mut mask, v.w, v.h), a.as_ref().zip(held), &spirals);
            let stdin = e.stdin.as_mut().expect("piped");
            stdin.write_all(&buf).map_err(|e| format!("could not write the overlay: {e}"))?;
        }
        n += 1;
        if n % 600 == 0 {
            eprint!("\r{n} frames");
        }
    }
    let decoded = dec.wait().map_err(|e| e.to_string())?.success();
    // Wait for the encoder even after a decode error, so it is not left writing after we exit.
    let encoded = match enc {
        Some(mut e) => {
            drop(e.stdin.take());
            e.wait().map_err(|e| e.to_string())?.success()
        }
        None => true,
    };
    let errors = errors.join().expect("log reader");
    if !decoded || n == 0 {
        return Err("ffmpeg could not decode the whole video".into());
    }
    if !encoded {
        return Err("ffmpeg could not write the overlay".into());
    }
    std::fs::write(&csv_path, csv).map_err(csv_err)?;
    let mean = if found > 0 { format!("{:.1}", total / found as f64) } else { "none".into() };
    let pct = 100.0 * good as f64 / n as f64;
    eprintln!("\r{n} frames, {found} with a subject, mean score {mean}, {pct:.0}% of frames >= {GOOD}");
    eprintln!("csv: {csv_path}");
    if let Some(out) = show {
        eprintln!("overlay: {out}");
    }
    if errors > 0 {
        eprintln!("ratio-golden: damaged input ({errors} ffmpeg errors): only the readable part is scored");
        return Ok(ExitCode::from(2));
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("ratio-golden: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
    }

    #[test]
    fn spiral_runs_through_the_golden_rectangle_corners_into_its_eye() {
        let s = spiral(3); // eye bottom-right
        assert!(close(s[0], (0.0, 1.0)), "{:?}", s[0]);
        assert!(close(s[100], (1.0 / PHI, 0.0)), "{:?}", s[100]);
        assert!(close(s[200], (1.0, 1.0 / PHI)), "{:?}", s[200]);
        let end = *s.last().unwrap();
        assert!((end.0 - eye()).hypot(end.1 - eye()) < 0.005, "{end:?}");
        assert!(close(spiral(0)[0], (1.0, 0.0)), "top-left eye starts top-right");
    }

    #[test]
    fn score_is_100_on_a_phi_point_and_low_in_the_centre() {
        let ts = targets();
        let [lo, hi] = grid();
        let a = analyse(&ts, lo, hi);
        assert_eq!((CORNERS[a.grid.0.corner], a.best().kind, a.score.round()), ("bottom-left", "grid", 100.0));
        let a = analyse(&ts, 1.0 - eye(), 1.0 - eye());
        assert_eq!((CORNERS[a.spiral.0.corner], a.best().kind, a.score.round()), ("top-left", "spiral", 100.0));
        assert_eq!(analyse(&ts, 0.5, 0.5).score.round(), 29.0);
        assert_eq!(analyse(&ts, 0.0, 0.0).score, 0.0);
    }

    #[test]
    fn subject_finds_a_red_box_and_none_on_a_flat_frame() {
        let (w, h) = (320, 180);
        let mut rgb = vec![70u8; w * h * 3];
        let (cx, cy) = ((0.618 * w as f64) as usize, (0.382 * h as f64) as usize);
        for y in cy - 8..cy + 8 {
            for x in cx - 8..cx + 8 {
                rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&[220, 30, 30]);
            }
        }
        let (aw, ah) = (160, 90);
        let (x, y) = subject(&lab_grid(&rgb, w, h, aw, ah), aw, ah).unwrap();
        assert!((x - 0.618).abs() < 0.01 && (y - 0.382).abs() < 0.01, "{x} {y}");
        assert!(subject(&lab_grid(&vec![70u8; w * h * 3], w, h, aw, ah), aw, ah).is_none());
    }

    #[test]
    fn hold_keeps_the_drawn_target_on_a_tie_and_switches_on_a_clear_win() {
        let ts = targets();
        let eye = |c: usize| ts.iter().find(|t| t.kind == "spiral" && t.corner == c).unwrap();
        let (bl, br) = (eye(2), eye(3));
        assert!(std::ptr::eq(hold(Some(br), bl, 0.495, 0.7), br), "tie: keep bottom-right");
        assert!(std::ptr::eq(hold(Some(br), bl, 0.4, 0.7), bl), "clearly left: switch");
        assert!(std::ptr::eq(hold(None, bl, 0.5, 0.7), bl));
    }

    #[test]
    fn lab_white_and_black() {
        let w = lab(255.0, 255.0, 255.0);
        assert!((w[0] - 100.0).abs() < 0.1 && w[1].abs() < 0.1 && w[2].abs() < 0.1, "{w:?}");
        assert!(lab(0.0, 0.0, 0.0)[0].abs() < 1e-9);
    }
}
