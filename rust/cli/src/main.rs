// SPDX-License-Identifier: Apache-2.0

#![forbid(unsafe_code)]

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use vaptvupt_decoder as decoder;
use vaptvupt_encoder::{self as encoder, Filter, Mode, Options};

const CHUNK: usize = 4 << 20;
const MIB: f64 = (1 << 20) as f64;

fn usage() {
    eprintln!(
        "VaptVupt {} — Rust development CLI

Usage:
  vaptvupt-rust -c [-m mode] [-T N] [-o output] input  Compress
  vaptvupt-rust -d [-o output] input.zupt             Decompress
  vaptvupt-rust -t input.zupt                         Test integrity
  vaptvupt-rust -b input                              Benchmark

Options:
  -m mode        fast, balanced (default), extreme
  -T N           1: single frame. 0 or >1: independent 4 MiB frames,
                 encoded sequentially in this build
  -o path        Defaults to input.zupt on -c, or strips .zupt/.vv
                 (appends .orig otherwise) on -d
  -D, --depth N  Chain depth 1..4096, or 0 for the mode default
  -A, --accel N  Acceleration 0..64 (0 = automatic)
  -w, --window N Window log 10..24, or 0 for auto
  --no-rep       Disable repeated-offset probing
  --fast         Omit checksum on -c, skip checksum verification on -d/-t
  --format-v2    Enable the v2 block format
  --filter name  x86, arm64 or auto (aliases: --bcj, --bcj-arm64, --auto-filter)
  -v             Accepted for compatibility
  -h             Show this help",
        env!("CARGO_PKG_VERSION")
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Command {
    Compress,
    Decompress,
    Test,
    Benchmark,
}

struct Args {
    command: Command,
    input: PathBuf,
    output: Option<PathBuf>,
    mode: String,
    options: Options,
    chunked: bool,
}

fn number(value: &OsStr, limit: u32) -> Option<u32> {
    let value = value.to_str()?;
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse().ok().filter(|&n| n <= limit)
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut args = env::args_os().skip(1);
    let mut input = None;
    let mut output = None;
    let mut commands = [false; 4];
    let mut mode = OsString::from("balanced");
    let mut nthreads = 1;
    let mut options = Options::default();
    let (mut x86, mut arm64, mut auto) = (false, false, false);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("-h") => return Ok(None),
            Some("-c") => commands[0] = true,
            Some("-d") => commands[1] = true,
            Some("-t") => commands[2] = true,
            Some("-b") => commands[3] = true,
            Some("-v") => (),
            Some("--fast") => options.checksum = false,
            Some("--no-rep") => options.no_rep = true,
            Some("--format-v2") => options.format_v2 = true,
            Some("--bcj") => x86 = true,
            Some("--bcj-arm64") => arm64 = true,
            Some("--auto-filter") => auto = true,
            Some(
                option @ ("-m" | "-o" | "--filter" | "-D" | "--depth" | "-A" | "--accel" | "-w"
                | "--window" | "-T"),
            ) => {
                let value = args
                    .next()
                    .ok_or_else(|| format!("Unknown option: {option}"))?;
                let label = value.to_string_lossy();
                match option {
                    "-m" => mode = value,
                    "-o" => output = Some(PathBuf::from(value)),
                    "--filter" => match value.to_str() {
                        Some("x86") => x86 = true,
                        Some("arm64") => arm64 = true,
                        Some("auto") => auto = true,
                        _ => {
                            return Err(format!(
                                "Unknown --filter {label} (supported: x86, arm64, auto)"
                            ))
                        }
                    },
                    "-D" | "--depth" => {
                        options.depth = number(&value, 4096).ok_or_else(|| {
                            format!("Invalid -D/--depth {label}: must be 1..4096, or 0 for the mode default")
                        })?;
                    }
                    "-A" | "--accel" => {
                        options.accel = number(&value, 64).ok_or_else(|| {
                            format!("Invalid -A/--accel {label}: must be 0..64 (0 = automatic)")
                        })?;
                    }
                    "-w" | "--window" => {
                        options.window_log = number(&value, 24)
                            .filter(|&n| n == 0 || n >= 10)
                            .ok_or_else(|| format!("Invalid -w/--window {label}: must be 10..24 (1 KiB .. 16 MiB), or 0 for auto"))?
                            as u8;
                    }
                    "-T" => {
                        nthreads = number(&value, i32::MAX as u32).ok_or_else(|| {
                            format!("Invalid -T {label}: must be 0..{}", i32::MAX)
                        })?;
                    }
                    _ => unreachable!(),
                }
            }
            _ if !arg.as_encoded_bytes().starts_with(b"-") => {
                if input.replace(PathBuf::from(arg)).is_some() {
                    return Err("Only one input file is supported".into());
                }
            }
            _ => return Err(format!("Unknown option: {}", arg.to_string_lossy())),
        }
    }

    let Some(input) = input.filter(|_| commands.iter().filter(|&&set| set).count() == 1) else {
        return Err(String::new());
    };
    let command = match commands {
        [true, _, _, _] => Command::Compress,
        [_, true, _, _] => Command::Decompress,
        [_, _, true, _] => Command::Test,
        _ => Command::Benchmark,
    };
    options.mode = match mode.to_str() {
        Some("fast") => Mode::Fast,
        Some("balanced") => Mode::Balanced,
        Some("extreme") => Mode::Extreme,
        _ => {
            return Err(format!(
                "Unknown compression mode: {}",
                mode.to_string_lossy()
            ))
        }
    };
    options.filter = match (x86, arm64, auto) {
        (true, true, _) => return Err("Cannot combine --filter x86 and --filter arm64".into()),
        (true, false, _) => Filter::X86,
        (false, true, _) => Filter::Arm64,
        (false, false, true) => Filter::Auto,
        _ => Filter::None,
    };
    Ok(Some(Args {
        command,
        input,
        output,
        mode: mode.into_string().expect("recognized mode is ASCII"),
        options,
        chunked: nthreads != 1,
    }))
}

fn default_output(input: &Path, compress: bool) -> PathBuf {
    if !compress
        && matches!(
            input.extension().and_then(OsStr::to_str),
            Some("zupt" | "vv")
        )
    {
        return input.with_extension("");
    }
    let mut output = input.as_os_str().to_os_string();
    output.push(if compress { ".zupt" } else { ".orig" });
    output.into()
}

fn zeroed(size: usize) -> Result<Vec<u8>, String> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(size).map_err(|_| "Out of memory")?;
    buf.resize(size, 0);
    Ok(buf)
}

fn compress(input: &[u8], options: &Options, chunked: bool) -> Result<(Vec<u8>, f64), String> {
    let size = encoder::compress_bound(input.len())
        .filter(|_| chunked || input.len() <= encoder::MAX_INPUT)
        .ok_or("Input too large for this mode. Use -T 0 for multiple frames.")?;
    let size = if chunked {
        input
            .len()
            .div_ceil(CHUNK)
            .max(1)
            .checked_mul(65536)
            .and_then(|extra| size.checked_add(extra))
            .ok_or("Output capacity exceeds platform limits.")?
    } else {
        size
    };
    let mut output = zeroed(size)?;
    let start = Instant::now();
    let result = if chunked {
        encoder::compress_chunked(input, &mut output, options, CHUNK)
    } else {
        encoder::compress(input, &mut output, options)
    };
    let elapsed = start.elapsed().as_secs_f64();
    output.truncate(result.map_err(|err| format!("Compression failed: {}", err.c_code()))?);
    Ok((output, input.len() as f64 / elapsed / MIB))
}

fn decompress(input: &[u8], skip_checksum: bool) -> Result<(Vec<u8>, f64), String> {
    if input.len() < 16 {
        return Err("Input too small".into());
    }
    let limit = input.len().saturating_mul(8).max(256 << 20);
    let size = decoder::decompressed_size(input, limit)
        .map_err(|err| format!("Decompression failed: {}", err.c_code()))?;
    decode(input, size, skip_checksum)
}

fn decode(input: &[u8], size: usize, skip_checksum: bool) -> Result<(Vec<u8>, f64), String> {
    let mut output = zeroed(size)?;
    let start = Instant::now();
    let size = decoder::decompress_with(input, &mut output, decoder::Options { skip_checksum })
        .map_err(|err| format!("Decompression failed: {}", err.c_code()))?;
    let elapsed = start.elapsed().as_secs_f64();
    output.truncate(size);
    Ok((output, size as f64 / elapsed / MIB))
}

fn write_output(args: &Args, bytes: &[u8]) -> Result<(), String> {
    let path = args
        .output
        .clone()
        .unwrap_or_else(|| default_output(&args.input, args.command == Command::Compress));
    fs::write(&path, bytes).map_err(|err| format!("{}: {err}", path.display()))
}

fn benchmark(input: &[u8]) -> Result<(), String> {
    if input.len() > encoder::MAX_INPUT {
        return Err("Input too large for single-frame benchmarking.".into());
    }
    eprintln!(
        "{:<10} {:>10} {:>10} {:>8} {:>10} {:>10}",
        "Mode", "Orig", "Comp", "Ratio", "Enc MB/s", "Dec MB/s"
    );
    eprintln!("─────────────────────────────────────────────────────────");
    for (mode, name) in [Mode::Fast, Mode::Balanced, Mode::Extreme]
        .into_iter()
        .zip(["fast", "balanced", "extreme"])
    {
        let options = Options {
            mode,
            ..Options::default()
        };
        let (compressed, enc_speed) = compress(input, &options, false)?;
        let (restored, dec_speed) = decode(&compressed, input.len(), false)?;
        let status = if restored == input { "✓" } else { "FAIL" };
        let ratio = input.len() as f64 / compressed.len() as f64;
        eprintln!(
            "{name:<10} {:>10} {:>10} {ratio:>7.2}:1 {enc_speed:>9.1} {dec_speed:>9.1} {status}",
            input.len(),
            compressed.len()
        );
        if restored != input {
            return Err(format!("Benchmark round trip failed in {name} mode"));
        }
    }
    Ok(())
}

fn run(args: &Args) -> Result<(), String> {
    let input = fs::read(&args.input).map_err(|err| format!("{}: {err}", args.input.display()))?;
    match args.command {
        Command::Compress => {
            let (output, speed) = compress(&input, &args.options, args.chunked)?;
            write_output(args, &output)?;
            let ratio = if input.is_empty() {
                1.0
            } else {
                input.len() as f64 / output.len() as f64
            };
            eprintln!(
                "Compressed {} → {} bytes ({ratio:.2}:1, {speed:.1} MB/s, {} mode)",
                input.len(),
                output.len(),
                args.mode,
            );
        }
        Command::Decompress | Command::Test => {
            let (output, speed) = decompress(&input, !args.options.checksum)?;
            if args.command == Command::Test {
                eprintln!(
                    "Test OK: {} bytes decompressed ({speed:.1} MB/s)",
                    output.len()
                );
            } else {
                write_output(args, &output)?;
                eprintln!(
                    "Decompressed {} → {} bytes ({speed:.1} MB/s)",
                    input.len(),
                    output.len()
                );
            }
        }
        Command::Benchmark => benchmark(&input)?,
    }
    Ok(())
}

fn main() -> ExitCode {
    match parse_args() {
        Ok(Some(args)) => match run(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("{err}");
                ExitCode::FAILURE
            }
        },
        Ok(None) => {
            usage();
            ExitCode::SUCCESS
        }
        Err(err) => {
            if err.is_empty() {
                usage();
            } else {
                eprintln!("{err}");
            }
            ExitCode::FAILURE
        }
    }
}
