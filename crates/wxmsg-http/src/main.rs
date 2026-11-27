//! wxmsg-http 命令行入口。

use std::path::PathBuf;
use std::process;

use wxmsg_http::{Config, ConfigOverrides};

struct CliArgs {
    config_path: PathBuf,
    overrides: ConfigOverrides,
}

fn main() {
    let cli = match parse_args() {
        Ok(Some(cli)) => cli,
        Ok(None) => return,
        Err(message) => {
            eprintln!("[wxmsg-http] 参数错误: {message}");
            print_usage();
            process::exit(2);
        }
    };

    let config = match Config::load(&cli.config_path, cli.overrides) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("[wxmsg-http] 加载配置失败: {error}");
            process::exit(1);
        }
    };

    if let Err(error) = wxmsg_http::run(config) {
        eprintln!("[wxmsg-http] 启动失败: {error}");
        process::exit(1);
    }
}

fn parse_args() -> Result<Option<CliArgs>, String> {
    let mut config_path = PathBuf::from("wxmsg-http.json");
    let mut overrides = ConfigOverrides::default();
    let mut args = std::env::args().skip(1);

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => config_path = PathBuf::from(next_value(&mut args, "--config")?),
            "--host" => overrides.host = Some(next_value(&mut args, "--host")?),
            "--port" => {
                let value = next_value(&mut args, "--port")?;
                overrides.port = Some(
                    value
                        .parse::<u16>()
                        .map_err(|_| format!("--port 不是合法端口: {value}"))?,
                );
            }
            "--token" => overrides.token = Some(next_value(&mut args, "--token")?),
            "--callback-url" => {
                overrides.callback_url = Some(next_value(&mut args, "--callback-url")?)
            }
            "--auto-inject" => overrides.auto_inject = true,
            "--help" | "-h" => {
                print_usage();
                return Ok(None);
            }
            other => return Err(format!("未知参数: {other}")),
        }
    }
    Ok(Some(CliArgs {
        config_path,
        overrides,
    }))
}

fn next_value(args: &mut impl Iterator<Item = String>, name: &str) -> Result<String, String> {
    args.next().ok_or_else(|| format!("{name} 缺少参数值"))
}

fn print_usage() {
    println!(
        "用法: wxmsg-http [--config wxmsg-http.json] [--host 127.0.0.1] [--port 9999] [--token TOKEN] [--callback-url URL] [--auto-inject]"
    );
}
