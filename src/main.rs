#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod config;
mod hid;
mod model;
mod monitor;
mod protocols;
mod registry;
#[cfg(windows)]
mod ui;

use crate::hid::win32::enumerate_hid;
use crate::monitor::MonitorEngine;
use crate::registry::DeviceRegistry;
use std::collections::BTreeMap;

#[cfg(windows)]
fn attach_parent_console_if_needed() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
    };
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let debug = args.iter().any(|arg| arg == "--debug");
    let json = args.iter().any(|arg| arg == "--json");
    let cli_mode = args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--help" | "-h" | "--version" | "-V" | "--scan" | "--once" | "--validate"
        )
    });

    #[cfg(windows)]
    if cli_mode || debug {
        attach_parent_console_if_needed();
    }

    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help();
        return;
    }

    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("hidbat {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if args.iter().any(|arg| arg == "--scan") {
        run_scan(json);
        return;
    }

    if args.iter().any(|arg| arg == "--validate") {
        run_validate();
        return;
    }

    if args.iter().any(|arg| arg == "--once") {
        run_once(json, debug);
        return;
    }

    #[cfg(windows)]
    if let Err(err) = ui::run_tray_app(debug) {
        attach_parent_console_if_needed();
        eprintln!("hidbat failed: {err}");
        std::process::exit(1);
    }
}

fn print_help() {
    println!("hidbat - Lightweight Windows 2.4G / HID wireless peripheral battery monitor");
    println!();
    println!("Usage:");
    println!("  hidbat                Start tray monitor with Win11 flyout");
    println!("  hidbat --once         Read matched devices once and print");
    println!("  hidbat --once --json  Read matched devices once as JSON");
    println!(
        "  hidbat --scan         Enumerate all HID interfaces (read-only, for adding devices)"
    );
    println!("  hidbat --validate     Validate built-in and local device TOML catalogs");
    println!("  hidbat --debug        Print raw TX/RX frames to stderr");
}

fn run_validate() {
    let (_registry, report) = DeviceRegistry::load_with_diagnostics();
    println!(
        "Checked {} catalog(s), {} valid device definition(s).",
        report.sources.len(),
        report.total_devices
    );
    for src in &report.sources {
        println!("  source: {src}");
    }
    for warn in &report.warnings {
        println!("  [WARN] {warn}");
    }
    for err in &report.errors {
        eprintln!("  [ERR]  {err}");
    }
    if !report.is_ok() {
        std::process::exit(1);
    }
}

fn run_scan(as_json: bool) {
    let interfaces = enumerate_hid();
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&interfaces).unwrap_or_else(|_| "[]".into())
        );
        return;
    }

    let mut grouped: BTreeMap<(u16, u16, String, String), Vec<_>> = BTreeMap::new();
    for iface in interfaces {
        let key = (
            iface.vendor_id,
            iface.product_id,
            iface.manufacturer.clone(),
            iface.product.clone(),
        );
        grouped.entry(key).or_default().push(iface);
    }

    for ((vid, pid, mfg, prod), list) in grouped {
        println!("VID=0x{vid:04X} PID=0x{pid:04X} | MFG=\"{mfg}\" | PROD=\"{prod}\"");
        for item in list {
            println!(
                "  UP=0x{:04X} U=0x{:04X} in={} out={} feat={}",
                item.usage_page, item.usage, item.input_len, item.output_len, item.feature_len
            );
        }
    }
}

fn run_once(as_json: bool, debug: bool) {
    let registry = match DeviceRegistry::load_default() {
        Ok(reg) => reg,
        Err(err) => {
            eprintln!("Failed to load device registry: {err}");
            std::process::exit(1);
        }
    };
    let mut engine = MonitorEngine::new(registry);
    let snapshots = engine.poll_all(debug);

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&snapshots).unwrap_or_else(|_| "[]".into())
        );
        return;
    }

    if snapshots.is_empty() {
        println!("No matched wireless devices found. Run `hidbat --scan` to inspect connected HID devices.");
        return;
    }

    for snap in &snapshots {
        let pct = snap
            .reading
            .percent
            .map(|val| format!("{val}%"))
            .unwrap_or_else(|| "--".into());
        println!(
            "[{}] {} ({:04X}:{:04X}) : {} · {}",
            snap.kind.label_zh(),
            snap.name,
            snap.vendor_id,
            snap.product_id,
            pct,
            snap.status_text_zh()
        );
    }
}
