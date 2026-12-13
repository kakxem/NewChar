mod config;
mod render;
mod state;
mod wayland;

use config::Config;
use std::path::PathBuf;

fn print_help() {
    println!(
        "newchar {} — macOS-style press-and-hold character picker for Wayland\n\n\
         USAGE:\n\
           newchar [OPTIONS]\n\n\
         OPTIONS:\n\
           -c, --config <PATH>         Path to config.toml (default: ~/.config/newchar/config.toml)\n\
               --print-default-config  Print default config.toml and exit\n\
           -v, --version               Print version and exit\n\
           -h, --help                  Print help and exit",
        env!("CARGO_PKG_VERSION")
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut config_path: Option<PathBuf> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-c" | "--config" => {
                let Some(p) = args.next() else {
                    eprintln!("Error: --config requires a path");
                    std::process::exit(2);
                };
                config_path = Some(PathBuf::from(p));
            }
            "--print-default-config" => {
                print!("{}", Config::default_toml());
                return;
            }
            "-v" | "--version" => {
                println!("newchar {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            "-h" | "--help" => {
                print_help();
                return;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                print_help();
                std::process::exit(2);
            }
        }
    }

    let cfg = Config::load(config_path.as_deref());
    if let Err(err) = wayland::run(cfg) {
        eprintln!("[newchar] {err}");
        std::process::exit(1);
    }
}
