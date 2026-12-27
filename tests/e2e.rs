//! End to end: a synthetic video through ffmpeg -> ratio-golden -> CSV + overlay video.
use std::path::{Path, PathBuf};
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_ratio-golden");

fn ffmpeg(args: &[&str]) {
    let ok = Command::new("ffmpeg").args(["-v", "error", "-y"]).args(args).status().unwrap().success();
    assert!(ok, "ffmpeg {args:?}");
}

/// Per-test temp dir (tests run in parallel); removed when the test passes.
fn tmp(test: &str, name: &str) -> PathBuf {
    // lint-allow(fixed-temp-path): named for the test and the pid; kept after a failure to look into
    let d = std::env::temp_dir().join(format!("ratio-golden-e2e-{}-{test}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// 50 frames 640x360 @25 + audio: red box on the top-left phi point (244,137) for 1 s, then centred.
fn source(t: &str) -> PathBuf {
    let src = tmp(t, "src.mp4");
    ffmpeg(&[
        "-f", "lavfi", "-i", "color=c=0x404040:s=640x360:r=25:d=2", "-f", "lavfi", "-i", "sine=d=2",
        "-vf", "drawbox=x=228:y=121:w=32:h=32:c=red:t=fill:enable='lt(t,1)',drawbox=x=304:y=164:w=32:h=32:c=red:t=fill:enable='gte(t,1)'",
        "-c:v", "libx264", "-crf", "10", "-pix_fmt", "yuv420p", "-c:a", "aac", s(&src),
    ]);
    src
}

#[test]
fn hidden_and_visible_modes() {
    let t = "modes";
    let src = source(t);
    let (a, b, out) = (tmp(t, "hidden.csv"), tmp(t, "visible.csv"), tmp(t, "overlay.mp4"));
    assert!(Command::new(BIN).args([s(&src), "--csv", s(&a)]).status().unwrap().success());
    assert!(Command::new(BIN).args([s(&src), "--csv", s(&b), "--show", s(&out)]).status().unwrap().success());

    // Both modes compute the same thing.
    let csv = std::fs::read_to_string(&a).unwrap();
    assert_eq!(csv, std::fs::read_to_string(&b).unwrap());
    let rows: Vec<Vec<&str>> = csv.lines().skip(1).map(|l| l.split(',').collect()).collect();
    assert_eq!(rows.len(), 50);
    for r in &rows[..25] {
        assert_eq!((r[4], r[8]), ("top-left", "grid"), "{r:?}");
        assert!(r[9].parse::<f64>().unwrap() >= 90.0, "{r:?}");
    }
    for r in &rows[25..] {
        assert!((r[9].parse::<f64>().unwrap() - 29.0).abs() <= 5.0, "centre should score ~29: {r:?}");
    }

    // Overlay video: same size and frame count, audio kept.
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-count_frames", "-show_entries", "stream=codec_type,width,height,nb_read_frames"])
        .args(["-of", "csv=p=0", s(&out)])
        .output()
        .unwrap();
    let info = String::from_utf8(probe.stdout).unwrap();
    assert!(info.contains("video,640,360,50"), "{info}");
    assert!(info.contains("audio"), "{info}");

    // Frame 30: light phi hairline at x = 0.618 * 640 where the source is plain grey.
    let rgb = tmp(t, "frame30.rgb");
    ffmpeg(&["-i", s(&out), "-vf", "select=eq(n\\,30)", "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", s(&rgb)]);
    let px = std::fs::read(&rgb).unwrap();
    let at = |x: usize, y: usize| &px[(y * 640 + x) * 3..(y * 640 + x) * 3 + 3];
    let (line, grey) = (at(395, 330), at(470, 330));
    assert!(line.iter().all(|&c| c > 110), "phi line not drawn: {line:?}");
    assert!(grey.iter().all(|&c| (50..80).contains(&c)), "background touched: {grey:?}");
    std::fs::remove_dir_all(src.parent().unwrap()).unwrap();
}

#[test]
fn still_image_in_and_out() {
    let t = "image";
    let (src, csv, out) = (tmp(t, "box.png"), tmp(t, "box.csv"), tmp(t, "box.golden.png"));
    ffmpeg(&["-f", "lavfi", "-i", "color=c=0x404040:s=640x360", "-vf", "drawbox=x=228:y=121:w=32:h=32:c=red:t=fill", "-frames:v", "1", s(&src)]);
    assert!(Command::new(BIN).args([s(&src), "--csv", s(&csv), "--show", s(&out)]).status().unwrap().success());
    let rows = std::fs::read_to_string(&csv).unwrap();
    let r: Vec<&str> = rows.lines().nth(1).unwrap().split(',').collect();
    assert_eq!((rows.lines().count(), r[4], r[8]), (2, "top-left", "grid"), "{rows}");
    // A real PNG of the same size, not an H.264 stream with a .png name.
    let probe = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "stream=codec_name,width,height", "-of", "csv=p=0", s(&out)])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(probe.stdout).unwrap().trim(), "png,640,360");
    std::fs::remove_dir_all(src.parent().unwrap()).unwrap();
}

fn probe(entries: &str, p: &Path) -> String {
    let a = ["-v", "error", "-select_streams", "v:0", "-show_entries", entries, "-of", "csv=p=0"];
    String::from_utf8(Command::new("ffprobe").args(a).arg(p).output().unwrap().stdout).unwrap().trim().into()
}

/// A JPEG with EXIF orientation 6 (portrait phone photo): the overlay must have the size ffmpeg itself decodes to.
#[test]
fn exif_rotated_photo_keeps_its_shape() {
    let t = "exif";
    let (jpg, csv, refr, out) = (tmp(t, "p.jpg"), tmp(t, "p.csv"), tmp(t, "ref.png"), tmp(t, "out.png"));
    ffmpeg(&["-f", "lavfi", "-i", "testsrc=s=320x180", "-frames:v", "1", s(&jpg)]);
    let mut d = std::fs::read(&jpg).unwrap();
    let app1 = b"\xff\xe1\x00\x22Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
    d.splice(2..2, app1.iter().copied());
    std::fs::write(&jpg, d).unwrap();
    ffmpeg(&["-i", s(&jpg), s(&refr)]); // older ffmpeg ignores EXIF: compare, do not hard-code 180x320
    assert!(Command::new(BIN).args([s(&jpg), "--csv", s(&csv), "--show", s(&out)]).status().unwrap().success());
    assert_eq!(probe("stream=width,height", &out), probe("stream=width,height", &refr));
    std::fs::remove_dir_all(jpg.parent().unwrap()).unwrap();
}

/// Odd size, anamorphic pixels, and names ffmpeg would read as a protocol or an option.
#[test]
fn odd_size_wide_pixels_and_awkward_names() {
    let t = "names";
    let src = tmp(t, "take:2.mkv");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc=s=321x181:r=5:d=1,setsar=4/3", "-c:v", "ffv1", &format!("file:{}", s(&src))]);
    let dir = src.parent().unwrap();
    let run = |a: &[&str]| Command::new(BIN).current_dir(dir).args(a).status().unwrap().success();
    assert!(run(&["take:2.mkv", "--csv", "a.csv", "--show", "-o:1.mp4"]));
    assert_eq!(probe("stream=width,height,sample_aspect_ratio", &dir.join("-o:1.mp4")), "320,180,4:3");
    std::fs::remove_dir_all(dir).unwrap();
}

/// ffmpeg reads `%d` and `%20d` in an image name (or its folder) as a numbered series.
#[cfg(unix)]
#[test]
fn percent_in_an_image_name() {
    let t = "percent";
    let png = tmp(t, "p.png");
    ffmpeg(&["-f", "lavfi", "-i", "testsrc=s=320x180", "-frames:v", "1", s(&png)]);
    let dir = png.parent().unwrap();
    std::fs::create_dir(dir.join("100%done")).unwrap();
    let run = |a: &[&str]| assert!(Command::new(BIN).current_dir(dir).args(a).status().unwrap().success(), "{a:?}");
    run(&["p.png", "--csv", "ref.csv"]);
    // a PNG called .jpg: the type must still come from the content
    for (name, out) in [("50%done.png", "o1.png"), ("my%20drawing.jpg", "o.mp4"), ("100%done/p.png", "o.png")] {
        std::fs::copy(&png, dir.join(name)).unwrap();
        run(&[name, "--csv", "a.csv", "--show", out]);
        assert_eq!(std::fs::read(dir.join("a.csv")).unwrap(), std::fs::read(dir.join("ref.csv")).unwrap(), "{name}");
        assert_eq!(probe("stream=width,height", &dir.join(out)), "320,180", "{name}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// A damaged video is scored as far as it can be read, but never with exit code 0.
#[test]
fn damaged_video_is_reported() {
    let t = "damaged";
    let (src, bad, csv) = (source(t), tmp(t, "bad.mkv"), tmp(t, "bad.csv"));
    let mkv = tmp(t, "good.mkv");
    ffmpeg(&["-i", s(&src), "-c", "copy", s(&mkv)]);
    let whole = std::fs::read(&mkv).unwrap();
    std::fs::write(&bad, &whole[..whole.len() * 6 / 10]).unwrap();
    let run = |f: &Path| Command::new(BIN).args([s(f), "--csv", s(&csv)]).status().unwrap().code();
    assert_eq!(run(&bad), Some(2));
    let rows = std::fs::read_to_string(&csv).unwrap().lines().count() - 1;
    assert!((1..50).contains(&rows), "{rows} rows");
    assert_eq!(run(&mkv), Some(0));
    std::fs::remove_dir_all(src.parent().unwrap()).unwrap();
}

#[test]
fn bad_outputs_leave_existing_files_alone() {
    let t = "outputs";
    let (src, link, prev) = (tmp(t, "in.mp4"), tmp(t, "link.mp4"), tmp(t, "prev.mp4"));
    ffmpeg(&["-f", "lavfi", "-i", "color=c=gray:s=64x36:r=5:d=1", s(&src)]);
    std::fs::hard_link(&src, &link).unwrap();
    std::fs::write(&prev, "keep").unwrap();
    let before = std::fs::read(&src).unwrap();
    let run = |a: &[&str]| Command::new(BIN).args(a).status().unwrap().success();
    assert!(!run(&[s(&src), "--csv", s(&tmp(t, "a.csv")), "--show", s(&link)]), "hard link to the input");
    assert_eq!(before, std::fs::read(&src).unwrap());
    assert!(!run(&[s(&src), "--csv", s(&tmp(t, "no-dir/a.csv")), "--show", s(&prev)]), "bad CSV path");
    assert_eq!(std::fs::read(&prev).unwrap(), b"keep");
    assert!(!run(&[s(&src), "--csv", s(&prev), "--show", s(&tmp(t, "no-dir/o.mp4"))]), "bad overlay folder");
    assert_eq!(std::fs::read(&prev).unwrap(), b"keep");
    assert!(!run(&[s(&src), "--csv", s(&prev), "--show", s(&prev)]), "one existing file for both outputs");
    assert_eq!(std::fs::read(&prev).unwrap(), b"keep");
    assert!(!run(&[s(&src), "--csv", s(&prev), "--show", s(src.parent().unwrap())]), "a folder as overlay");
    assert_eq!(std::fs::read(&prev).unwrap(), b"keep");
    assert!(!run(&[s(&src), "--csv", s(&prev), "--show", s(&tmp(t, "o.nope"))]), "unknown overlay type");
    assert_eq!(std::fs::read(&prev).unwrap(), b"keep");
    let fresh = tmp(t, "fresh.csv");
    assert!(!run(&[s(&src), "--csv", s(&fresh), "--show", s(&tmp(t, "o.nope"))]), "new CSV, failed run");
    assert!(!fresh.exists(), "a failed run left an empty CSV");
    let same = tmp(t, "same.mp4");
    assert!(!run(&[s(&src), "--csv", s(&same), "--show", s(&same)]), "one new file for both outputs");
    assert!(!same.exists(), "a refused run left an empty file");
    std::fs::remove_dir_all(src.parent().unwrap()).unwrap();
}

/// A frame without a subject keeps its row: every column is there, only the frame and time are filled in.
#[test]
fn flat_frames_have_full_empty_rows() {
    let t = "flat";
    let (src, csv) = (tmp(t, "flat.mp4"), tmp(t, "flat.csv"));
    ffmpeg(&["-f", "lavfi", "-i", "color=c=gray:s=64x36:r=5:d=1", s(&src)]);
    let run = Command::new(BIN).args([s(&src), "--csv", s(&csv)]).output().unwrap();
    let log = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success() && log.contains("5 frames, 0 with a subject, mean score none,"), "{log}");
    let text = std::fs::read_to_string(&csv).unwrap();
    let rows: Vec<Vec<&str>> = text.lines().map(|l| l.split(',').collect()).collect();
    assert_eq!(rows.len(), 6, "{text}");
    for r in &rows[1..] {
        assert_eq!(r.len(), rows[0].len(), "{r:?}");
        assert!(!r[1].is_empty() && r[2..].iter().all(|f| f.is_empty()), "{r:?}");
    }
    std::fs::remove_dir_all(src.parent().unwrap()).unwrap();
}

/// ffmpeg's own choice for .webp is an animation; an image target must give the last frame only.
#[test]
fn video_to_webp_gives_the_last_frame() {
    let t = "webp";
    let (src, csv, out, png) = (source(t), tmp(t, "a.csv"), tmp(t, "o.webp"), tmp(t, "o.png"));
    for o in [&out, &png] {
        assert!(Command::new(BIN).args([s(&src), "--csv", s(&csv), "--show", s(o)]).status().unwrap().success());
    }
    let webp = std::fs::read(&out).unwrap();
    assert_eq!((&webp[..4], &webp[8..12]), (&b"RIFF"[..], &b"WEBP"[..]));
    assert!(!webp.windows(4).any(|w| w == b"ANMF"), "an animation, not a still");
    // Same picture as the PNG of the last frame, apart from the lossy compression.
    let grey = |p: &Path| {
        let raw = p.with_extension("raw");
        ffmpeg(&["-i", s(p), "-f", "rawvideo", "-pix_fmt", "gray", s(&raw)]);
        std::fs::read(raw).unwrap()
    };
    let (a, b) = (grey(&out), grey(&png));
    assert_eq!(a.len(), b.len());
    let diff = a.iter().zip(&b).map(|(x, y)| f64::from(x.abs_diff(*y))).sum::<f64>() / a.len() as f64;
    assert!(diff < 3.0, "mean difference {diff}");
    std::fs::remove_dir_all(src.parent().unwrap()).unwrap();
}

#[test]
fn refuses_to_overwrite_the_input() {
    let t = "refuse";
    let src = tmp(t, "keep.mp4");
    ffmpeg(&["-f", "lavfi", "-i", "color=c=gray:s=64x36:r=5:d=1", s(&src)]);
    let before = std::fs::read(&src).unwrap();
    let st = Command::new(BIN).args([s(&src), "--csv", s(&tmp(t, "k.csv")), "--show", s(&src)]).status().unwrap();
    assert!(!st.success());
    assert_eq!(before, std::fs::read(&src).unwrap());
    std::fs::remove_dir_all(src.parent().unwrap()).unwrap();
}
