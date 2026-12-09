mod app;
mod config;
mod failure;
mod headless;
mod i18n;
mod job;
mod theme;

use std::path::PathBuf;
use std::process::ExitCode;

use app::FerryApp;
use headless::{RecvArgs, SendArgs};

enum Mode {
    Gui { prefill: Option<PathBuf> },
    HeadlessSend(SendArgs),
    HeadlessRecv(RecvArgs),
    Version,
    Help,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = match parse_args(&args) {
        Ok(mode) => mode,
        Err(message) => {
            eprintln!("ferry-gui: {message}");
            eprintln!();
            print_help();
            return ExitCode::from(2);
        }
    };
    match mode {
        Mode::Version => {
            println!("ferry-gui {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Mode::Help => {
            print_help();
            ExitCode::SUCCESS
        }
        Mode::HeadlessSend(args) => match headless::run_send(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("ferry-gui: error: {err:#}");
                ExitCode::FAILURE
            }
        },
        Mode::HeadlessRecv(args) => match headless::run_recv(args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("ferry-gui: error: {err:#}");
                ExitCode::FAILURE
            }
        },
        Mode::Gui { prefill } => match run_gui(prefill) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("ferry-gui: {err}");
                ExitCode::FAILURE
            }
        },
    }
}

fn run_gui(prefill: Option<PathBuf>) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("ferry")
            .with_inner_size([940.0, 820.0])
            .with_min_inner_size([760.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "ferry",
        options,
        Box::new(move |cc| Ok(Box::new(FerryApp::new(cc, prefill)))),
    )
}

fn parse_args(args: &[String]) -> Result<Mode, String> {
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        return Ok(Mode::Version);
    }
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        return Ok(Mode::Help);
    }
    if args.first().is_some_and(|arg| arg == "--headless-send") {
        return parse_headless_send(&args[1..]);
    }
    if args.first().is_some_and(|arg| arg == "--headless-recv") {
        return parse_headless_recv(&args[1..]);
    }
    let mut prefill = None;
    for arg in args {
        if arg.starts_with('-') {
            return Err(format!("未知参数：{arg}"));
        }
        if prefill.is_some() {
            return Err("只能指定一个文件".to_owned());
        }
        prefill = Some(PathBuf::from(arg));
    }
    Ok(Mode::Gui { prefill })
}

fn parse_headless_send(args: &[String]) -> Result<Mode, String> {
    let mut file = None;
    let mut connect = None;
    let mut streams = 4u16;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--connect" => {
                index += 1;
                connect = Some(
                    args.get(index)
                        .ok_or_else(|| "--connect 需要一个地址".to_owned())?
                        .clone(),
                );
            }
            "--streams" => {
                index += 1;
                let value = args
                    .get(index)
                    .ok_or_else(|| "--streams 需要一个数字".to_owned())?;
                streams = value
                    .parse::<u16>()
                    .ok()
                    .filter(|value| (1..=32).contains(value))
                    .ok_or_else(|| "--streams 必须在 1..=32 之间".to_owned())?;
            }
            value if value.starts_with('-') => {
                return Err(format!("未知参数：{value}"));
            }
            value => {
                if file.is_some() {
                    return Err("只能指定一个文件".to_owned());
                }
                file = Some(PathBuf::from(value));
            }
        }
        index += 1;
    }
    let file = file.ok_or_else(|| "--headless-send 需要 FILE".to_owned())?;
    let connect = connect.ok_or_else(|| "--headless-send 需要 --connect ADDR".to_owned())?;
    Ok(Mode::HeadlessSend(SendArgs {
        file,
        connect,
        streams,
    }))
}

fn parse_headless_recv(args: &[String]) -> Result<Mode, String> {
    let mut listen = None;
    let mut out = PathBuf::from(".");
    let mut force = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--listen" => {
                index += 1;
                listen = Some(
                    args.get(index)
                        .ok_or_else(|| "--listen 需要一个地址".to_owned())?
                        .clone(),
                );
            }
            "--out" => {
                index += 1;
                out = PathBuf::from(
                    args.get(index)
                        .ok_or_else(|| "--out 需要一个路径".to_owned())?,
                );
            }
            "--force" => force = true,
            value => return Err(format!("未知参数：{value}")),
        }
        index += 1;
    }
    let listen = listen.ok_or_else(|| "--headless-recv 需要 --listen ADDR".to_owned())?;
    Ok(Mode::HeadlessRecv(RecvArgs { listen, out, force }))
}

fn print_help() {
    println!(
        "ferry-gui {}\n\
         用法：\n\
         \x20 ferry-gui [FILE]                       启动图形界面（可预先选择文件）\n\
         \x20 ferry-gui --headless-send FILE --connect ADDR [--streams N]\n\
         \x20 ferry-gui --headless-recv --listen ADDR [--out DIR] [--force]\n\
         \x20 ferry-gui --version | --help\n\
         \n\
         headless 模式用于自动化测试，与 GUI 共用同一套传输核心。",
        env!("CARGO_PKG_VERSION")
    );
}
