//! Pure ffmpeg command-line builders. Everything that decides *what* ffmpeg
//! runs lives here so it can be unit tested without ffmpeg installed.

use std::path::Path;

use super::encoder::Encoder;

/// How the screen is grabbed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grabber {
    /// DXGI desktop duplication (`ddagrab` filter). `adapter` selects the D3D11
    /// device (`-init_hw_device d3d11va=dda:<adapter>`); `output` is the index
    /// of the monitor among that adapter's outputs (`output_idx`).
    Dda { adapter: u32, output: u32 },
    /// GDI BitBlt (`gdigrab`), slower but works everywhere.
    Gdi,
}

/// What part of the screen to grab and how to deliver frames.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoSpec {
    pub grabber: Grabber,
    /// For `Dda`: offset relative to the output's top-left corner.
    /// For `Gdi`: virtual-desktop coordinates.
    pub x: i32,
    pub y: i32,
    /// Grabbed size (even).
    pub w: u32,
    pub h: u32,
    /// Encoded size (even). When it differs from (w, h) the frame is scaled to
    /// fit and padded, so every segment of one recording has the same size and
    /// can be concatenated with stream copy.
    pub out_w: u32,
    pub out_h: u32,
    pub fps: u32,
    pub cursor: bool,
    /// The encoder gets the frames on the GPU, where they were grabbed, instead
    /// of through memory and the CPU (see [`stays_on_gpu`]).
    pub gpu: bool,
}

/// Raw f32 PCM arriving through a named pipe.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioInput {
    pub pipe: String,
    pub rate: u32,
    pub channels: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// Foreground recording: quality first, still real time.
    Record,
    /// Background replay buffer: as light as possible.
    Replay,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Output<'a> {
    /// MP4 written in fragments, so a crash leaves every finished one playable,
    /// and turned into a plain MP4 when it closes: a recording of one segment
    /// is then finished as it is.
    Fmp4(&'a Path),
    /// Rolling MPEG-TS segments `pattern` (e.g. `replay_%03d.ts`).
    Ring {
        pattern: &'a Path,
        seg_secs: u32,
        wrap: u32,
    },
}

fn s(v: impl ToString) -> String {
    v.to_string()
}

fn path(p: &Path) -> String {
    p.to_string_lossy().to_string()
}

/// Encoder options for a profile. Hardware encoders get no B-frames (lower
/// latency, simpler cutting) and a 2 s GOP so trims and replay segments start
/// on keyframes.
pub fn encoder_args(enc: Encoder, profile: Profile, fps: u32) -> Vec<String> {
    let g = s(fps.max(1) * 2);
    let replay = profile == Profile::Replay;
    let mut a: Vec<String> = match enc {
        Encoder::Nvenc => vec![
            "-c:v",
            "h264_nvenc",
            "-preset",
            if replay { "p2" } else { "p4" },
            "-rc",
            "vbr",
            "-cq",
            if replay { "28" } else { "23" },
            "-b:v",
            "0",
            "-bf",
            "0",
            "-forced-idr",
            "1",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        Encoder::Qsv => vec![
            "-c:v",
            "h264_qsv",
            "-preset",
            if replay { "veryfast" } else { "faster" },
            "-global_quality",
            if replay { "28" } else { "23" },
            "-bf",
            "0",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        Encoder::Amf => vec![
            "-c:v",
            "h264_amf",
            "-quality",
            "speed",
            "-rc",
            "cqp",
            "-qp_i",
            if replay { "26" } else { "21" },
            "-qp_p",
            if replay { "28" } else { "23" },
            "-bf",
            "0",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        Encoder::X264 => vec![
            "-c:v",
            "libx264",
            "-preset",
            if replay { "ultrafast" } else { "veryfast" },
            "-crf",
            if replay { "28" } else { "23" },
        ]
        .into_iter()
        .map(String::from)
        .collect(),
    };
    a.extend(["-g".into(), g]);
    a
}

/// Colours of a segment. NVENC converts desktop frames itself, always with the
/// BT.601 matrix, so its CPU path does the same: segments of one recording are
/// joined without re-encoding and must agree. The other encoders use BT.709,
/// what players expect of a video this size.
fn colours(enc: Encoder) -> String {
    let matrix = if enc == Encoder::Nvenc { "bt470bg" } else { "bt709" };
    format!("out_color_matrix={matrix}:out_range=tv")
}

fn same_size(v: &VideoSpec) -> bool {
    (v.w, v.h) == (v.out_w, v.out_h)
}

/// Fit the picture into the output size, with bars where it does not reach.
fn fit(v: &VideoSpec, scale_options: &str) -> (String, String) {
    let (w, h) = (v.out_w, v.out_h);
    (
        format!("scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2{scale_options}"),
        format!("pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1"),
    )
}

/// Filters from a grabbed frame in memory to the encoder: optional fit-and-pad
/// to the output size, then NV12 (the one pixel format every encoder in the
/// fallback list accepts).
fn video_tail(v: &VideoSpec, enc: Encoder) -> String {
    let colours = colours(enc);
    if same_size(v) {
        return format!("scale={colours},format=nv12");
    }
    let (scale, pad) = fit(v, &format!(":{colours}"));
    format!("{scale},format=nv12,{pad}")
}

/// The same, ending on the GPU (starts with a comma, or is empty). NVIDIA
/// takes the desktop frames as they are; Intel converts and scales them by
/// itself, and only bars around the picture are made in memory. `None` when
/// the encoder cannot.
fn gpu_tail(v: &VideoSpec, enc: Encoder) -> Option<String> {
    let nv12 = format!("format=nv12:{}", colours(enc));
    let fits = (v.h as i64 * v.out_w as i64 / v.w.max(1) as i64 - v.out_h as i64).abs() <= 2;
    match enc {
        Encoder::Nvenc if same_size(v) => Some(String::new()),
        Encoder::Qsv if same_size(v) => Some(format!(",hwmap=derive_device=qsv,vpp_qsv={nv12}")),
        Encoder::Qsv if fits => Some(format!(
            ",hwmap=derive_device=qsv,vpp_qsv=w={}:h={}:{nv12},setsar=1",
            v.out_w, v.out_h
        )),
        Encoder::Qsv => {
            let (scale, pad) = fit(v, "");
            Some(format!(",hwdownload,format=bgra,{scale},{pad},hwupload=derive_device=qsv,vpp_qsv={nv12}"))
        }
        _ => None,
    }
}

/// Whether this grab can be handed to `enc` on the GPU. The encoder must belong
/// to the GPU that drives the monitor.
pub fn stays_on_gpu(v: &VideoSpec, enc: Encoder) -> bool {
    matches!(v.grabber, Grabber::Dda { .. }) && gpu_tail(v, enc).is_some()
}

/// Full argument list for a recording or replay ffmpeg process.
///
/// Audio pipes are inputs `0..n`; with `gdigrab` the screen is input `n`;
/// with `ddagrab` the screen is a source inside `-filter_complex` so it can use
/// the D3D11 device created on the monitor's own adapter.
///
/// `-debug_ts` makes ffmpeg print lines per frame on stderr: the first
/// `type:video` line stamps the start latency, and the times of the first
/// frames tell when the video's time zero was (A/V sync).
pub fn capture_args(
    v: &VideoSpec,
    audio: &[AudioInput],
    enc: Encoder,
    profile: Profile,
    out: &Output,
) -> Vec<String> {
    let mut a: Vec<String> = [
        "-y",
        "-hide_banner",
        "-nostats",
        // How often ffmpeg looks at its keyboard: `q` waited up to 500 ms.
        "-stats_period",
        "0.05",
        "-loglevel",
        "info",
        "-debug_ts",
    ]
    .map(String::from)
    .to_vec();

    if let Grabber::Dda { adapter, .. } = v.grabber {
        a.extend([
            "-init_hw_device".into(),
            format!("d3d11va=dda:{adapter}"),
            "-filter_hw_device".into(),
            "dda".into(),
        ]);
    }

    for inp in audio {
        a.extend(
            ["-f", "f32le", "-ar"]
                .map(String::from)
                .into_iter()
                .chain([
                    s(inp.rate),
                    "-ac".into(),
                    s(inp.channels),
                    "-i".into(),
                    inp.pipe.clone(),
                ]),
        );
    }

    // Two independent filtergraphs: the screen graph must never wait on the
    // audio graph (audio is gated until the first video frame).
    let video_graph = match v.grabber {
        Grabber::Dda { output, .. } => format!(
                "ddagrab=output_idx={output}:framerate={fps}:draw_mouse={m}:offset_x={x}:offset_y={y}:video_size={w}x{h}{tail}[v]",
                fps = v.fps,
                m = v.cursor as u8,
                x = v.x,
                y = v.y,
                w = v.w,
                h = v.h,
                tail = gpu_tail(v, enc)
                    .filter(|_| v.gpu)
                    .unwrap_or_else(|| format!(",hwdownload,format=bgra,{}", video_tail(v, enc)))
        ),
        Grabber::Gdi => {
            a.extend(
                ["-f", "gdigrab", "-framerate"]
                    .map(String::from)
                    .into_iter()
                    .chain([
                        s(v.fps),
                        "-offset_x".into(),
                        s(v.x),
                        "-offset_y".into(),
                        s(v.y),
                        "-video_size".into(),
                        format!("{}x{}", v.w, v.h),
                        "-draw_mouse".into(),
                        s(v.cursor as u8),
                        "-i".into(),
                        "desktop".into(),
                    ]),
            );
            format!("[{}:v]{}[v]", audio.len(), video_tail(v, enc))
        }
    };

    let mut graph: Vec<String> = Vec::new();
    let norm = |i: usize, label: &str| {
        format!("[{i}:a]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo[{label}]")
    };
    match audio.len() {
        0 => {}
        1 => graph.push(norm(0, "a")),
        n => {
            let mut mix = String::new();
            for i in 0..n {
                graph.push(norm(i, &format!("a{i}")));
                mix.push_str(&format!("[a{i}]"));
            }
            graph.push(format!(
                "{mix}amix=inputs={n}:duration=longest:normalize=0[a]"
            ));
        }
    }

    a.extend(["-filter_complex".into(), video_graph]);
    if !graph.is_empty() {
        a.extend(["-filter_complex".into(), graph.join(";")]);
    }
    a.extend(["-map".into(), "[v]".into()]);
    if !audio.is_empty() {
        a.extend(["-map".into(), "[a]".into()]);
    }
    a.extend(encoder_args(enc, profile, v.fps));
    if !audio.is_empty() {
        a.extend(
            [
                "-c:a",
                "aac",
                "-b:a",
                if profile == Profile::Replay {
                    "128k"
                } else {
                    "160k"
                },
            ]
            .map(String::from),
        );
    }

    match out {
        Output::Fmp4(p) => {
            a.extend(
                [
                    "-movflags",
                    "+frag_keyframe+hybrid_fragmented",
                    "-f",
                    "mp4",
                ]
                .map(String::from),
            );
            a.push(path(p));
        }
        Output::Ring {
            pattern,
            seg_secs,
            wrap,
        } => {
            a.extend([
                "-force_key_frames".into(),
                format!("expr:gte(t,n_forced*{seg_secs})"),
                "-f".into(),
                "segment".into(),
                "-segment_time".into(),
                s(seg_secs),
                "-segment_wrap".into(),
                s(wrap),
                "-reset_timestamps".into(),
                "1".into(),
                "-segment_format".into(),
                "mpegts".into(),
                path(pattern),
            ]);
        }
    }
    a
}

/// Quote a path for an ffconcat list (single quotes; `'` → `'\''`).
pub fn concat_list(files: &[impl AsRef<Path>]) -> String {
    let mut out = String::from("ffconcat version 1.0\n");
    for f in files {
        let p = f
            .as_ref()
            .to_string_lossy()
            .replace('\\', "/")
            .replace('\'', "'\\''");
        out.push_str(&format!("file '{p}'\n"));
    }
    out
}

/// Join segments without re-encoding.
#[cfg(test)]
pub fn concat_args(list: &Path, out: &Path) -> Vec<String> {
    concat_args_with(list, out, false)
}

/// Join segments; `reencode` = they were encoded with different encoders, so
/// a stream copy could produce a broken part after the switch.
pub fn concat_args_with(list: &Path, out: &Path, reencode: bool) -> Vec<String> {
    let mut a: Vec<String> = [
        "-y",
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "concat",
        "-safe",
        "0",
        "-i",
    ]
    .map(String::from)
    .to_vec();
    a.push(path(list));
    if reencode {
        a.extend(
            [
                "-map", "0", "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt",
                "yuv420p", "-c:a", "aac",
            ]
            .map(String::from),
        );
    } else {
        a.extend(["-map", "0", "-c", "copy"].map(String::from));
    }
    a.push(path(out));
    a
}

/// One small PNG of the first frame.
pub fn thumbnail_args(input: &Path, out: &Path, max: u32) -> Vec<String> {
    let mut a: Vec<String> = ["-y", "-hide_banner", "-loglevel", "error", "-i"]
        .map(String::from)
        .to_vec();
    a.push(path(input));
    a.extend([
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        format!("scale='min({max},iw)':-2"),
        path(out),
    ]);
    a
}

/// 16 kHz mono WAV for transcription.
pub fn wav16k_args(input: &Path, out: &Path) -> Vec<String> {
    let mut a: Vec<String> = ["-y", "-hide_banner", "-loglevel", "error", "-i"]
        .map(String::from)
        .to_vec();
    a.push(path(input));
    a.extend(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"].map(String::from));
    a.push(path(out));
    a
}

/// Tiny test encode used to pick the encoder.
pub fn probe_encoder_args(enc: Encoder) -> Vec<String> {
    let mut a: Vec<String> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "color=c=black:s=320x240:r=30",
        "-frames:v",
        "3",
        "-vf",
        "format=nv12",
    ]
    .map(String::from)
    .to_vec();
    a.extend(encoder_args(enc, Profile::Record, 30));
    a.extend(["-f", "null", "-"].map(String::from));
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn spec(grabber: Grabber) -> VideoSpec {
        VideoSpec {
            grabber,
            x: 100,
            y: 50,
            w: 1280,
            h: 720,
            out_w: 1280,
            out_h: 720,
            fps: 30,
            cursor: true,
            gpu: false,
        }
    }

    fn joined(a: &[String]) -> String {
        a.join(" ")
    }

    #[test]
    fn dda_uses_monitor_adapter_and_output_index() {
        let out = PathBuf::from("C:/w/seg_000.mp4");
        let a = capture_args(
            &spec(Grabber::Dda {
                adapter: 1,
                output: 2,
            }),
            &[],
            Encoder::Nvenc,
            Profile::Record,
            &Output::Fmp4(&out),
        );
        let j = joined(&a);
        assert!(j.contains("-init_hw_device d3d11va=dda:1 -filter_hw_device dda"));
        assert!(j.contains("ddagrab=output_idx=2:framerate=30:draw_mouse=1:offset_x=100:offset_y=50:video_size=1280x720,hwdownload,format=bgra,scale=out_color_matrix=bt470bg:out_range=tv,format=nv12[v]"));
        assert!(j.contains("-map [v] -c:v h264_nvenc"));
        assert!(!j.contains("-map [a]"));
        assert!(j.ends_with(
            "-movflags +frag_keyframe+hybrid_fragmented -f mp4 C:/w/seg_000.mp4"
        ));
        assert!(j.contains("-stats_period 0.05"));
        assert!(a.contains(&"-debug_ts".to_string()));
    }

    /// ffmpeg 9 rejects `-thread_queue_size` on inputs ("cannot be applied to
    /// input url"), which made every recording attempt fail before its first
    /// frame.
    #[test]
    fn no_input_option_rejected_by_ffmpeg_9() {
        let out = PathBuf::from("o.mp4");
        let mic = AudioInput {
            pipe: r"\\.\pipe\ct-mic".into(),
            rate: 48000,
            channels: 2,
        };
        for g in [Grabber::Gdi, Grabber::Dda { adapter: 0, output: 0 }] {
            for p in [Profile::Record, Profile::Replay] {
                let a = capture_args(&spec(g), std::slice::from_ref(&mic), Encoder::X264, p, &Output::Fmp4(&out));
                assert!(!a.iter().any(|x| x == "-thread_queue_size"), "{g:?} {p:?}: {}", joined(&a));
            }
        }
    }

    #[test]
    fn gdi_input_comes_after_audio_pipes() {
        let out = PathBuf::from("o.mp4");
        let mic = AudioInput {
            pipe: r"\\.\pipe\ct-mic".into(),
            rate: 48000,
            channels: 2,
        };
        let a = capture_args(
            &spec(Grabber::Gdi),
            &[mic],
            Encoder::X264,
            Profile::Record,
            &Output::Fmp4(&out),
        );
        let j = joined(&a);
        assert!(!j.contains("init_hw_device"));
        assert!(j.contains(r"-f f32le -ar 48000 -ac 2 -i \\.\pipe\ct-mic"));
        assert!(j.contains("-f gdigrab -framerate 30 -offset_x 100 -offset_y 50 -video_size 1280x720 -draw_mouse 1 -i desktop"));
        // Video and audio are separate graphs so a quiet audio pipe never
        // stalls the screen grab.
        assert!(j.contains("-filter_complex [1:v]scale=out_color_matrix=bt709:out_range=tv,format=nv12[v] -filter_complex [0:a]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo[a] -map [v] -map [a]"));
        assert!(j.contains("-c:a aac -b:a 160k"));
        let pipe_pos = a.iter().position(|x| x.contains("ct-mic")).unwrap();
        let desk_pos = a.iter().position(|x| x == "desktop").unwrap();
        assert!(pipe_pos < desk_pos);
    }

    #[test]
    fn two_audio_sources_are_mixed() {
        let out = PathBuf::from("o.mp4");
        let ins = [
            AudioInput {
                pipe: "p0".into(),
                rate: 44100,
                channels: 1,
            },
            AudioInput {
                pipe: "p1".into(),
                rate: 48000,
                channels: 2,
            },
        ];
        let j = joined(&capture_args(
            &spec(Grabber::Gdi),
            &ins,
            Encoder::Qsv,
            Profile::Record,
            &Output::Fmp4(&out),
        ));
        assert!(j.contains("-filter_complex [2:v]scale=out_color_matrix=bt709:out_range=tv,format=nv12[v] -filter_complex [0:a]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo[a0];[1:a]aresample=48000,aformat=sample_fmts=fltp:channel_layouts=stereo[a1];[a0][a1]amix=inputs=2:duration=longest:normalize=0[a] -map"));
        assert!(j.contains("-f f32le -ar 44100 -ac 1 -i p0"));
    }

    #[test]
    fn resized_segment_is_scaled_and_padded_to_output_size() {
        let mut v = spec(Grabber::Dda {
            adapter: 0,
            output: 0,
        });
        v.w = 640;
        v.h = 640;
        let out = PathBuf::from("o.mp4");
        let j = joined(&capture_args(
            &v,
            &[],
            Encoder::Amf,
            Profile::Record,
            &Output::Fmp4(&out),
        ));
        assert!(j.contains("video_size=640x640,hwdownload,format=bgra,scale=1280:720:force_original_aspect_ratio=decrease:force_divisible_by=2:out_color_matrix=bt709:out_range=tv,format=nv12,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1[v]"));
    }

    fn graph(v: &VideoSpec, enc: Encoder) -> String {
        let out = PathBuf::from("o.mp4");
        let a = capture_args(v, &[], enc, Profile::Record, &Output::Fmp4(&out));
        let i = a.iter().position(|x| x == "-filter_complex").unwrap();
        a[i + 1].split_once("video_size=").unwrap().1.to_string()
    }

    #[test]
    fn frames_stay_on_the_gpu_when_its_own_encoder_can_take_them() {
        let mut v = spec(Grabber::Dda { adapter: 0, output: 0 });
        v.gpu = true;
        assert_eq!(graph(&v, Encoder::Qsv), "1280x720,hwmap=derive_device=qsv,vpp_qsv=format=nv12:out_color_matrix=bt709:out_range=tv[v]");
        assert_eq!(graph(&v, Encoder::Nvenc), "1280x720[v]");
        // The replay of a wide screen: scaled on the GPU, same proportions.
        (v.w, v.h, v.out_w, v.out_h) = (3440, 1440, 1920, 802);
        assert_eq!(
            graph(&v, Encoder::Qsv),
            "3440x1440,hwmap=derive_device=qsv,vpp_qsv=w=1920:h=802:format=nv12:out_color_matrix=bt709:out_range=tv,setsar=1[v]"
        );
        assert!(stays_on_gpu(&v, Encoder::Qsv));
        // Bars are made in memory and the rest on the GPU, so this segment
        // joins the ones before the area was resized.
        (v.w, v.h, v.out_w, v.out_h) = (640, 640, 1280, 720);
        assert_eq!(
            graph(&v, Encoder::Qsv),
            "640x640,hwdownload,format=bgra,scale=1280:720:force_original_aspect_ratio=decrease:force_divisible_by=2,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1,hwupload=derive_device=qsv,vpp_qsv=format=nv12:out_color_matrix=bt709:out_range=tv[v]"
        );
    }

    #[test]
    fn what_the_gpu_cannot_do_goes_through_the_cpu() {
        let dda = spec(Grabber::Dda { adapter: 0, output: 0 });
        assert!(!stays_on_gpu(&dda, Encoder::X264));
        assert!(!stays_on_gpu(&dda, Encoder::Amf));
        assert!(!stays_on_gpu(&spec(Grabber::Gdi), Encoder::Qsv));
        let scaled = VideoSpec { w: 2560, h: 1440, ..dda };
        assert!(!stays_on_gpu(&scaled, Encoder::Nvenc));
        assert!(graph(&VideoSpec { gpu: true, ..scaled }, Encoder::Nvenc).contains(",hwdownload,"));
    }

    #[test]
    fn replay_ring_is_light_and_keyframe_aligned() {
        let pat = PathBuf::from("R/replay_%03d.ts");
        let a = capture_args(
            &spec(Grabber::Dda {
                adapter: 0,
                output: 0,
            }),
            &[],
            Encoder::X264,
            Profile::Replay,
            &Output::Ring {
                pattern: &pat,
                seg_secs: 2,
                wrap: 18,
            },
        );
        let j = joined(&a);
        assert!(j.contains("-c:v libx264 -preset ultrafast -crf 28 -g 60"));
        assert!(j.contains("-force_key_frames expr:gte(t,n_forced*2) -f segment -segment_time 2 -segment_wrap 18 -reset_timestamps 1 -segment_format mpegts R/replay_%03d.ts"));
    }

    #[test]
    fn encoder_args_have_gop_of_two_seconds() {
        for e in Encoder::FALLBACK_ORDER {
            let a = encoder_args(e, Profile::Record, 60);
            let i = a.iter().position(|x| x == "-g").unwrap();
            assert_eq!(a[i + 1], "120");
        }
        assert!(joined(&encoder_args(Encoder::Nvenc, Profile::Record, 30))
            .starts_with("-c:v h264_nvenc -preset p4"));
        // Forced keyframes (replay segments) must be IDR so every segment
        // decodes on its own after a stream-copy join.
        assert!(joined(&encoder_args(Encoder::Nvenc, Profile::Replay, 30)).contains("-forced-idr 1"));
    }

    #[test]
    fn concat_list_quotes_paths() {
        let l = concat_list(&[
            PathBuf::from(r"C:\a b\seg_000.mp4"),
            PathBuf::from(r"C:\it's\seg_001.mp4"),
        ]);
        assert_eq!(
            l,
            "ffconcat version 1.0\nfile 'C:/a b/seg_000.mp4'\nfile 'C:/it'\\''s/seg_001.mp4'\n"
        );
    }

    #[test]
    fn mixed_encoders_join_by_reencoding() {
        let j = joined(&concat_args_with(Path::new("l.txt"), Path::new("o.mp4"), true));
        assert!(j.contains("-c:v libx264") && j.contains("-c:a aac") && !j.contains("-c copy"));
    }

    #[test]
    fn concat_is_stream_copy() {
        let j = joined(&concat_args(Path::new("l.txt"), Path::new("o.mp4")));
        assert_eq!(
            j,
            "-y -hide_banner -loglevel error -f concat -safe 0 -i l.txt -map 0 -c copy o.mp4"
        );
    }

    #[test]
    fn helper_commands() {
        assert!(joined(&wav16k_args(Path::new("i.mp4"), Path::new("o.wav")))
            .ends_with("-i i.mp4 -vn -ac 1 -ar 16000 -c:a pcm_s16le o.wav"));
        assert!(
            joined(&thumbnail_args(Path::new("i.mp4"), Path::new("t.png"), 320))
                .ends_with("-frames:v 1 -vf scale='min(320,iw)':-2 t.png")
        );
        let p = joined(&probe_encoder_args(Encoder::Qsv));
        assert!(
            p.contains("color=c=black:s=320x240:r=30 -frames:v 3 -vf format=nv12 -c:v h264_qsv")
        );
        assert!(p.ends_with("-f null -"));
    }
}
