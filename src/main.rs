// No console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod afluente;
mod config;
mod demo;
mod engine;
mod extract;
mod fmt;
#[allow(dead_code)]
mod httpdl;
mod i18n;
mod manager;
#[allow(dead_code)]
mod model;
mod nascente;
mod platform;
mod secrets;
mod single_instance;
#[allow(dead_code)]
mod torbox;
mod ui;
mod ui_more;

slint::include_modules!();

/// This release's name.
pub const CODENAME: &str = "Hydrogen";

use std::sync::Mutex;

use anyhow::Context;

fn init_logging(dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("clepsidra.log"))
        .ok();
    let filter = tracing_subscriber::EnvFilter::try_from_env("CLEPSIDRA_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info,librqbit=warn,librqbit_dht=warn"));
    match file {
        Some(f) => {
            let _ = tracing_subscriber::fmt().with_env_filter(filter).with_ansi(false).with_writer(Mutex::new(f)).try_init();
        }
        None => {
            let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
        }
    }
    std::panic::set_hook(Box::new(|info| {
        tracing::error!("panic: {info}");
        eprintln!("panic: {info}");
    }));
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start_hidden = args.iter().any(|a| a == "--tray");
    let pass_on: Vec<String> = args.iter().filter(|a| !a.starts_with("--")).cloned().collect();

    let listener = match single_instance::acquire(&pass_on) {
        single_instance::Role::Primary(l) => l,
        single_instance::Role::Forwarded => return Ok(()),
    };

    let paths = config::Paths::resolve()?;
    init_logging(&paths.log_dir);
    let cfg = config::Config::load(&paths.config_file);
    if !paths.config_file.exists() {
        // First run: write the defaults and register as the magnet / .torrent handler.
        let _ = cfg.save(&paths.config_file);
        platform::apply_integration(&cfg);
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("clepsidra-worker")
        .build()
        .context("could not start the async runtime")?;

    let manager = rt.block_on(manager::Manager::start(paths, cfg))?;
    let _guard = rt.enter();

    let ui = ui::Ui::new(manager.clone(), start_hidden)?;
    manager.spawn_background();

    {
        let m = manager.clone();
        single_instance::serve(listener, move |args| {
            let m = m.clone();
            let _ = slint::invoke_from_event_loop(move || {
                for a in args {
                    m.handle_arg(&a);
                }
            });
        });
    }
    for a in &pass_on {
        manager.handle_arg(a);
    }

    slint::run_event_loop_until_quit()?;
    drop(ui);
    rt.shutdown_timeout(std::time::Duration::from_secs(2));
    Ok(())
}
