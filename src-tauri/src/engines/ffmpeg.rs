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
/// Napisy.
pub const SUBS: &[&str] = &["srt", "vtt", "ass"];
/// Klatki z wideo zapisywane jako obrazy (katalog plików).
pub const FRAMES: &[&str] = &["jpg", "png"];

static SETS: &[ConversionSet] = &[
    set(AUDIO, AUDIO),
    set(VIDEO, VIDEO_OUT),
    // wyciąganie dźwięku z wideo
    set(VIDEO, AUDIO),
    set(VIDEO, FRAMES),
    set(SUBS, SUBS),
    // napisy zapisane w pliku wideo (MKV, MP4)
    set(&["mkv", "mp4", "mov", "m4v", "webm"], SUBS),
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
    /// Ten sam format też ma sens: zmniejszenie, przycięcie, inna jakość.
    fn supports(&self, from: &str, to: &str) -> bool {
        if from == to {
            return AUDIO.contains(&from) || VIDEO.contains(&from);
        }
        self.conversions()
            .iter()
            .any(|s| s.inputs.contains(&from) && s.outputs.contains(&to))
    }

    fn plan(&self, program: &Path, req: &ConvertRequest) -> anyhow::Result<Plan> {
        let from = req.from.as_str();
        let to = req.to.as_str();
        let o = &req.options;

        if SUBS.contains(&to) {
            let mut p = CommandPlan::new(program)
                .args(["-hide_banner", "-nostdin", "-y", "-i"])
                .arg(&req.input);
            if !SUBS.contains(&from) {
                let info = probe(program, &req.input);
                if !info.has_subtitles {
                    anyhow::bail!("ten plik wideo nie zawiera napisów");
                }
                p = p.args(["-map", "0:s:0"]);
            }
            return Ok(Plan::Command(p.arg(&req.output)));
        }

        let mut p = CommandPlan::new(program).args(["-hide_banner", "-nostdin", "-y"]);
        let start = o.trim_start.filter(|s| *s > 0.0);
        if let Some(s) = start {
            p = p.arg("-ss").arg(fmt_secs(s));
        }
        p = p.arg("-i").arg(&req.input);
        let length = match (start, o.trim_end) {
            (_, Some(end)) => Some((end - start.unwrap_or(0.0)).max(0.1)),
            _ => None,
        };
        if let Some(l) = length {
            p = p.arg("-t").arg(fmt_secs(l));
        }

        // Klatki: osobny katalog z plikami stem_0001.jpg, ...
        if VIDEO.contains(&from) && FRAMES.contains(&to) {
            let every = o.frame_every.filter(|e| *e > 0.0).unwrap_or(1.0);
            let mut vf = format!("fps=1/{}", fmt_secs(every));
            if let Some(h) = o.height {
                vf.push_str(&format!(",scale=-2:'min(ih,{h})'"));
            }
            let stem = req
                .input
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "klatka".into());
            p = p.args(["-an", "-vf"]).arg(vf);
            if to == "jpg" {
                p = p.args(["-q:v", req.quality.pick("6", "3", "2")]);
            }
            p = p
                .args(["-progress", "pipe:1", "-nostats"])
                .arg(req.output.join(format!("{stem}_%04d.{to}")));
            p.prepare_dirs = vec![req.output.clone()];
            p.progress = progress_kind(length);
            return Ok(Plan::Command(p));
        }

        let video_out = VIDEO.contains(&from) && VIDEO.contains(&to);
        let info = if video_out || o.max_mb.is_some() {
            probe(program, &req.input)
        } else {
            ProbeInfo::default()
        };
        // Docelowy rozmiar pliku: przepływność z czasu trwania
        let duration = o.max_mb.and(length.or(info.duration));
        p = p.args(codec_args(from, to, req.quality, o, duration));
        if video_out {
            p = p.args(subtitle_args(to, &info));
        }
        p = p.args(["-progress", "pipe:1", "-nostats"]).arg(&req.output);
        p.progress = progress_kind(length);
        Ok(Plan::Command(p))
    }
}

fn progress_kind(length: Option<f64>) -> ProgressKind {
    match length {
        Some(l) => ProgressKind::FfmpegFor(l),
        None => ProgressKind::Ffmpeg,
    }
}

fn fmt_secs(s: f64) -> String {
    let v = format!("{s:.3}");
    v.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Informacje o pliku z `ffmpeg -i` (bez konwersji).
#[derive(Debug, Default)]
pub struct ProbeInfo {
    pub duration: Option<f64>,
    pub has_subtitles: bool,
    pub has_video: bool,
    /// Napisy tekstowe (SRT, ASS, mov_text, WebVTT), a nie obrazkowe (PGS, DVD).
    pub text_subtitles: bool,
    /// Kodek pierwszych napisów (np. „subrip”, „mov_text”).
    pub subtitle_codec: Option<String>,
}

pub fn probe(program: &Path, input: &Path) -> ProbeInfo {
    let mut cmd = std::process::Command::new(program);
    cmd.args(["-hide_banner", "-nostdin", "-i"]).arg(input);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let Ok(out) = cmd.output() else {
        return ProbeInfo::default();
    };
    parse_probe(&String::from_utf8_lossy(&out.stderr))
}

pub fn parse_probe(stderr: &str) -> ProbeInfo {
    let mut info = ProbeInfo::default();
    for line in stderr.lines() {
        if info.duration.is_none() {
            info.duration = parse_duration_line(line);
        }
        if line.contains("Stream #") {
            if let Some(i) = line.find("Subtitle: ") {
                info.has_subtitles = true;
                let codec = line[i + 10..].split([' ', ',', '(']).next().unwrap_or("");
                if info.subtitle_codec.is_none() {
                    info.subtitle_codec = Some(codec.to_string());
                }
                if matches!(
                    codec,
                    "subrip" | "srt" | "ass" | "ssa" | "mov_text" | "webvtt" | "text"
                ) {
                    info.text_subtitles = true;
                }
            }
            if line.contains("Video:") && !line.contains("attached pic") {
                info.has_video = true;
            }
        }
    }
    info
}

/// Napisy z pliku wideo: zachowane, gdy format docelowy je przyjmie, inaczej pominięte
/// (np. napisy obrazkowe z Blu-ray nie dadzą się zapisać jako tekst w MP4).
pub fn subtitle_args(to: &str, info: &ProbeInfo) -> Vec<String> {
    if !info.has_subtitles {
        return vec![];
    }
    let codec = match to {
        // MKV przyjmie prawie każde napisy; mov_text (z MP4) trzeba zamienić na SRT
        "mkv" if info.subtitle_codec.as_deref() == Some("mov_text") => Some("srt"),
        "mkv" => Some("copy"),
        "mp4" | "mov" | "m4v" if info.text_subtitles => Some("mov_text"),
        "webm" if info.text_subtitles => Some("webvtt"),
        _ => None,
    };
    match codec {
        Some(c) => s(&["-c:s", c]),
        None => s(&["-sn"]),
    }
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

/// Przepływność obrazu (kb/s), by plik zmieścił się w `max_mb` przy danym czasie trwania.
pub fn video_kbps_for(max_mb: f64, duration: f64, audio_kbps: u32) -> u32 {
    // 8 Mb na 1 MB, zapas 8% na kontener i wahania przepływności
    let total = max_mb * 8.0 * 1024.0 * 0.92 / duration.max(0.5);
    (total - audio_kbps as f64).clamp(100.0, 50_000.0) as u32
}

/// Argumenty kodeków dla formatu docelowego.
pub fn codec_args(
    from: &str,
    to: &str,
    q: Quality,
    o: &Options,
    duration: Option<f64>,
) -> Vec<String> {
    let video_input = VIDEO.contains(&from);
    let mut a: Vec<String> = Vec::new();

    if AUDIO.contains(&to) {
        if video_input {
            a.push("-vn".into());
        } else if matches!(to, "mp3" | "m4a" | "flac") {
            // okładka albumu (obraz w pliku audio) przechodzi bez zmian
            a.extend(s(&[
                "-map",
                "0:a:0",
                "-map",
                "0:v:0?",
                "-c:v",
                "copy",
                "-disposition:v:0",
                "attached_pic",
            ]));
            if to == "mp3" {
                a.extend(s(&["-id3v2_version", "3"]));
            }
        }
        let kbps = o.audio_kbps.map(|k| format!("{k}k"));
        let br = |def: &str| kbps.clone().unwrap_or_else(|| def.to_string());
        a.extend(match to {
            "mp3" => match &kbps {
                Some(k) => vec!["-c:a".into(), "libmp3lame".into(), "-b:a".into(), k.clone()],
                None => s(&["-c:a", "libmp3lame", "-q:a", q.pick("6", "4", "2")]),
            },
            "aac" | "m4a" => vec![
                "-c:a".into(),
                "aac".into(),
                "-b:a".into(),
                br(q.pick("96k", "160k", "256k")),
            ],
            "ogg" => match &kbps {
                Some(k) => vec!["-c:a".into(), "libvorbis".into(), "-b:a".into(), k.clone()],
                None => s(&["-c:a", "libvorbis", "-q:a", q.pick("3", "5", "7")]),
            },
            "opus" => vec![
                "-c:a".into(),
                "libopus".into(),
                "-b:a".into(),
                br(q.pick("64k", "96k", "160k")),
            ],
            "wma" => vec![
                "-c:a".into(),
                "wmav2".into(),
                "-b:a".into(),
                br(q.pick("96k", "160k", "256k")),
            ],
            "flac" => s(&["-c:a", "flac"]),
            "wav" => s(&["-c:a", "pcm_s16le"]),
            "aiff" => s(&["-c:a", "pcm_s16be"]),
            _ => vec![],
        });
        return a;
    }

    // Wideo: skalowanie (tylko w dół) i docelowa przepływność
    let scale = o.height.map(|h| format!("scale=-2:'min(ih,{h})'"));
    let audio_kbps = o
        .audio_kbps
        .unwrap_or(if o.max_mb.is_some() { 96 } else { 160 });
    let target_kbps = match (o.max_mb, duration) {
        (Some(mb), Some(d)) => Some(video_kbps_for(mb, d, audio_kbps)),
        _ => None,
    };
    let rate = |a: &mut Vec<String>, crf_flag: &str, crf: &str| match target_kbps {
        Some(k) => {
            a.extend(s(&["-b:v"]));
            a.push(format!("{k}k"));
            a.push("-maxrate".into());
            a.push(format!("{}k", k + k / 10));
            a.push("-bufsize".into());
            a.push(format!("{}k", k * 2));
        }
        None => a.extend(s(&[crf_flag, crf])),
    };
    let ab = format!("{audio_kbps}k");

    let crf_h264 = q.pick("28", "23", "18");
    let h264 = |a: &mut Vec<String>| {
        a.extend(s(&["-c:v", "libx264", "-preset", "medium"]));
        rate(a, "-crf", crf_h264);
        a.extend(s(&["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a"]));
        a.push(ab.clone());
    };
    if to != "gif"
        && let Some(sc) = &scale
    {
        a.push("-vf".into());
        a.push(sc.clone());
    }
    match to {
        "mp4" | "m4v" | "mov" => {
            h264(&mut a);
            a.extend(s(&["-movflags", "+faststart"]));
        }
        "mkv" | "flv" | "ts" => h264(&mut a),
        "webm" => {
            a.extend(s(&["-c:v", "libvpx-vp9"]));
            match target_kbps {
                Some(_) => rate(&mut a, "", ""),
                None => a.extend(s(&["-b:v", "0", "-crf", q.pick("40", "32", "24")])),
            }
            a.extend(s(&["-row-mt", "1", "-c:a", "libopus", "-b:a", "128k"]));
        }
        "avi" => {
            a.extend(s(&["-c:v", "mpeg4"]));
            rate(&mut a, "-q:v", q.pick("8", "5", "2"));
            a.extend(s(&["-c:a", "libmp3lame", "-q:a", "4"]));
        }
        "wmv" => {
            a.extend(s(&["-c:v", "wmv2"]));
            match target_kbps {
                Some(_) => rate(&mut a, "", ""),
                None => a.extend(s(&["-b:v", q.pick("1M", "2500k", "5M")])),
            }
            a.extend(s(&["-c:a", "wmav2", "-b:a", "160k"]));
        }
        "mpg" => {
            a.extend(s(&["-c:v", "mpeg2video"]));
            rate(&mut a, "-q:v", q.pick("8", "4", "2"));
            a.extend(s(&["-c:a", "mp2", "-b:a", "192k"]));
        }
        "3gp" => {
            a.extend(s(&["-c:v", "libx264"]));
            rate(&mut a, "-crf", crf_h264);
            a.extend(s(&["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "96k"]));
        }
        "gif" => {
            let (fps, width) = q.pick(("8", "320"), ("12", "480"), ("15", "720"));
            let size = match o.height {
                Some(h) => format!("-2:'min(ih,{h})'"),
                None => format!("{width}:-1"),
            };
            a.extend(s(&["-an", "-vf"]));
            a.push(format!(
                "fps={fps},scale={size}:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse"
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
        let a = codec_args("mp4", "mp3", Quality::High, &Options::default(), None);
        assert_eq!(a[0], "-vn");
        assert!(a.contains(&"libmp3lame".to_string()));
        assert!(a.contains(&"2".to_string()));
    }

    #[test]
    fn gif_uses_palette() {
        let a = codec_args("mp4", "gif", Quality::Medium, &Options::default(), None).join(" ");
        assert!(a.contains("palettegen"));
        assert!(a.contains("fps=12"));
    }

    #[test]
    fn target_size_sets_bitrate_and_scale() {
        let o = Options {
            height: Some(720),
            max_mb: Some(16.0),
            ..Default::default()
        };
        let a = codec_args("mov", "mp4", Quality::Medium, &o, Some(60.0)).join(" ");
        assert!(a.contains("scale=-2:'min(ih,720)'"), "{a}");
        // 16 MB / 60 s ≈ 2009 kb/s razem, minus 96 kb/s dźwięku
        assert!(a.contains("-b:v 1913k"), "{a}");
        assert!(!a.contains("-crf"), "{a}");
    }

    #[test]
    fn mp3_bitrate_and_cover() {
        let o = Options {
            audio_kbps: Some(320),
            ..Default::default()
        };
        let a = codec_args("flac", "mp3", Quality::Medium, &o, None).join(" ");
        assert!(a.contains("-b:a 320k"), "{a}");
        assert!(a.contains("attached_pic"), "{a}");
    }

    #[test]
    fn trim_uses_input_seek_and_length() {
        let mut req = ConvertRequest::simple("/in/a.mp4", "/out/b.mp4", "mp4", "mp4");
        req.options.trim_start = Some(15.0);
        req.options.trim_end = Some(100.0);
        let Plan::Command(p) = Ffmpeg.plan(Path::new("ffmpeg"), &req).unwrap() else {
            panic!()
        };
        let a = p.args_lossy().join(" ");
        assert!(a.contains("-ss 15 -i /in/a.mp4 -t 85"), "{a}");
        assert_eq!(p.progress, ProgressKind::FfmpegFor(85.0));
    }

    #[test]
    fn frames_go_to_directory() {
        let mut req = ConvertRequest::simple("/in/pokaz.mov", "/out/pokaz_jpg", "mov", "jpg");
        req.options.frame_every = Some(2.0);
        let Plan::Command(p) = Ffmpeg.plan(Path::new("ffmpeg"), &req).unwrap() else {
            panic!()
        };
        let a = p.args_lossy();
        assert!(a.join(" ").contains("fps=1/2"));
        assert_eq!(a.last().unwrap(), "/out/pokaz_jpg/pokaz_%04d.jpg");
        assert_eq!(p.prepare_dirs, vec![PathBuf::from("/out/pokaz_jpg")]);
    }

    #[test]
    fn probe_parses_streams() {
        let i = parse_probe(
            "  Duration: 00:00:10.00, start\n  Stream #0:0: Video: h264\n  Stream #0:2(pol): Subtitle: subrip\n",
        );
        assert_eq!(i.duration, Some(10.0));
        assert!(i.has_subtitles && i.has_video && i.text_subtitles);
        let pgs = parse_probe("  Stream #0:3: Subtitle: hdmv_pgs_subtitle (pgssub)\n");
        assert!(pgs.has_subtitles && !pgs.text_subtitles);
        assert_eq!(subtitle_args("mp4", &pgs), ["-sn"]);
        assert_eq!(subtitle_args("mkv", &pgs), ["-c:s", "copy"]);
        assert_eq!(subtitle_args("mp4", &i), ["-c:s", "mov_text"]);
        assert_eq!(subtitle_args("avi", &i), ["-sn"]);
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
            options: Default::default(),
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
