//! FFmpeg: audio i wideo.

use super::*;

pub const AUDIO: &[&str] = &[
    "mp3", "wav", "flac", "aac", "m4a", "ogg", "opus", "wma", "aiff",
];
pub const VIDEO: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "webm", "flv", "wmv", "m4v", "mpg", "ts", "3gp",
];
const VIDEO_OUT: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "webm", "flv", "wmv", "m4v", "mpg", "ts", "3gp", "gif",
];

static SETS: &[ConversionSet] = &[
    set(AUDIO, AUDIO),
    set(VIDEO, VIDEO_OUT),
    // wyciąganie dźwięku z wideo
    set(VIDEO, AUDIO),
];

pub struct Ffmpeg;

impl Engine for Ffmpeg {
    fn id(&self) -> &'static str {
        "ffmpeg"
    }
    fn name(&self) -> &'static str {
        "FFmpeg"
    }
    fn homepage(&self) -> &'static str {
        "https://ffmpeg.org/download.html"
    }
    fn detect(&self) -> Option<PathBuf> {
        find_program(
            &["ffmpeg/ffmpeg"],
            &["ffmpeg"],
            &[
                "/opt/homebrew/bin/ffmpeg",
                "/usr/local/bin/ffmpeg",
                "C:\\ffmpeg\\bin\\ffmpeg.exe",
                "%ProgramFiles%\\ffmpeg\\bin\\ffmpeg.exe",
            ],
        )
    }
    fn conversions(&self) -> &'static [ConversionSet] {
        SETS
    }
    fn score(&self, _from: &str, _to: &str) -> u8 {
        90
    }

    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        let mut p = CommandPlan::new(program)
            .args(["-hide_banner", "-nostdin", "-y", "-i"])
            .arg(&req.input);
        p = p.args(codec_args(&req.from, &req.to, req.quality));
        p = p.args(["-progress", "pipe:1", "-nostats"]).arg(&req.output);
        p.progress = ProgressKind::Ffmpeg;
        Ok(Plan::Command(p))
    }
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// Argumenty kodeków dla formatu docelowego.
pub fn codec_args(from: &str, to: &str, q: Quality) -> Vec<String> {
    let video_input = VIDEO.contains(&from);
    let mut a: Vec<String> = Vec::new();

    if AUDIO.contains(&to) {
        if video_input {
            a.push("-vn".into());
        }
        a.extend(match to {
            "mp3" => s(&["-c:a", "libmp3lame", "-q:a", q.pick("6", "4", "2")]),
            "aac" | "m4a" => s(&["-c:a", "aac", "-b:a", q.pick("96k", "160k", "256k")]),
            "ogg" => s(&["-c:a", "libvorbis", "-q:a", q.pick("3", "5", "7")]),
            "opus" => s(&["-c:a", "libopus", "-b:a", q.pick("64k", "96k", "160k")]),
            "wma" => s(&["-c:a", "wmav2", "-b:a", q.pick("96k", "160k", "256k")]),
            "flac" => s(&["-c:a", "flac"]),
            "wav" => s(&["-c:a", "pcm_s16le"]),
            "aiff" => s(&["-c:a", "pcm_s16be"]),
            _ => vec![],
        });
        return a;
    }

    let crf_h264 = q.pick("28", "23", "18");
    let h264 = |a: &mut Vec<String>| {
        a.extend(s(&[
            "-c:v", "libx264", "-preset", "medium", "-crf", crf_h264, "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "160k",
        ]));
    };
    match to {
        "mp4" | "m4v" | "mov" => {
            h264(&mut a);
            a.extend(s(&["-movflags", "+faststart"]));
        }
        "mkv" | "flv" | "ts" => h264(&mut a),
        "webm" => a.extend(s(&[
            "-c:v",
            "libvpx-vp9",
            "-b:v",
            "0",
            "-crf",
            q.pick("40", "32", "24"),
            "-row-mt",
            "1",
            "-c:a",
            "libopus",
            "-b:a",
            "128k",
        ])),
        "avi" => a.extend(s(&[
            "-c:v",
            "mpeg4",
            "-q:v",
            q.pick("8", "5", "2"),
            "-c:a",
            "libmp3lame",
            "-q:a",
            "4",
        ])),
        "wmv" => a.extend(s(&[
            "-c:v",
            "wmv2",
            "-b:v",
            q.pick("1M", "2500k", "5M"),
            "-c:a",
            "wmav2",
            "-b:a",
            "160k",
        ])),
        "mpg" => a.extend(s(&[
            "-c:v",
            "mpeg2video",
            "-q:v",
            q.pick("8", "4", "2"),
            "-c:a",
            "mp2",
            "-b:a",
            "192k",
        ])),
        "3gp" => a.extend(s(&[
            "-c:v", "libx264", "-crf", crf_h264, "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a",
            "96k",
        ])),
        "gif" => {
            let (fps, width) = q.pick(("8", "320"), ("12", "480"), ("15", "720"));
            a.extend(s(&["-an", "-vf"]));
            a.push(format!(
                "fps={fps},scale={width}:-1:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse"
            ));
            a.extend(s(&["-loop", "0"]));
        }
        _ => {}
    }
    a
}

/// Wyciąga czas trwania (sekundy) z linii stderr FFmpeg: `Duration: 00:01:02.50, ...`.
pub fn parse_duration_line(line: &str) -> Option<f64> {
    let idx = line.find("Duration:")?;
    let rest = line[idx + 9..].trim_start();
    let ts = rest.split(',').next()?.trim();
    parse_timestamp(ts)
}

pub fn parse_timestamp(ts: &str) -> Option<f64> {
    let mut parts = ts.split(':');
    let h: f64 = parts.next()?.parse().ok()?;
    let m: f64 = parts.next()?.parse().ok()?;
    let s: f64 = parts.next()?.parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

/// Czas wyjścia w sekundach z linii `-progress` (`out_time_us=...` lub `out_time_ms=...`).
pub fn parse_progress_line(line: &str) -> Option<f64> {
    let (k, v) = line.trim().split_once('=')?;
    match k {
        // FFmpeg historycznie podaje out_time_ms w mikrosekundach
        "out_time_us" | "out_time_ms" => v.parse::<f64>().ok().map(|us| us / 1_000_000.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_duration_and_progress() {
        assert_eq!(
            parse_duration_line("  Duration: 00:01:02.50, start: 0.000000, bitrate: 128 kb/s"),
            Some(62.5)
        );
        assert_eq!(parse_duration_line("  Duration: N/A, bitrate: N/A"), None);
        assert_eq!(parse_progress_line("out_time_us=31250000"), Some(31.25));
        assert_eq!(parse_progress_line("progress=continue"), None);
    }

    #[test]
    fn audio_from_video_drops_video_stream() {
        let a = codec_args("mp4", "mp3", Quality::High);
        assert_eq!(a[0], "-vn");
        assert!(a.contains(&"libmp3lame".to_string()));
        assert!(a.contains(&"2".to_string()));
    }

    #[test]
    fn gif_uses_palette() {
        let a = codec_args("mp4", "gif", Quality::Medium).join(" ");
        assert!(a.contains("palettegen"));
        assert!(a.contains("fps=12"));
    }

    #[test]
    fn plan_contains_input_and_output() {
        let req = ConvertRequest {
            job_id: "1".into(),
            input: "/in/a.wav".into(),
            output: "/out/a.mp3".into(),
            from: "wav".into(),
            to: "mp3".into(),
            quality: Quality::Medium,
        };
        let Plan::Command(p) = Ffmpeg.plan(Path::new("ffmpeg"), &req).unwrap() else {
            panic!()
        };
        let args = p.args_lossy();
        assert_eq!(args.last().unwrap(), "/out/a.mp3");
        assert!(args.contains(&"/in/a.wav".to_string()));
        assert_eq!(p.progress, ProgressKind::Ffmpeg);
    }
}
