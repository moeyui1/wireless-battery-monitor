#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod bluetooth;
mod config;
mod hid;
mod i18n;
mod model;
mod monitor;
mod protocols;
mod registry;
#[cfg(windows)]
mod ui;
mod updater;

use crate::config::AppConfig;
use crate::hid::win32::enumerate_hid;
use crate::i18n::Lang;
use crate::model::sort_snapshots;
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
    updater::cleanup_old_binary_if_present();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let debug = args.iter().any(|arg| arg == "--debug");
    let json = args.iter().any(|arg| arg == "--json");
    let include_bt = !args.iter().any(|arg| arg == "--no-bluetooth");
    let cli_mode = args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--help"
                | "-h"
                | "--version"
                | "-V"
                | "--scan"
                | "--once"
                | "--validate"
                | "--check-update"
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
        println!("wireless-battery-monitor {}", env!("CARGO_PKG_VERSION"));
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

    if args.iter().any(|arg| arg == "--check-update") {
        run_check_update();
        return;
    }

    if args.iter().any(|arg| arg == "--once") {
        run_once(json, debug, include_bt);
        return;
    }

    #[cfg(windows)]
    if let Err(err) = ui::run_tray_app(debug) {
        attach_parent_console_if_needed();
        eprintln!("wireless-battery-monitor failed: {err}");
        std::process::exit(1);
    }
}

fn print_help() {
    println!("wireless-battery-monitor - Lightweight Windows 2.4G HID & Bluetooth battery monitor");
    println!();
    println!("Usage:");
    println!(
        "  wireless-battery-monitor                Start tray monitor with Win11 Acrylic flyout"
    );
    println!("  wireless-battery-monitor --once         Read matched devices once and print");
    println!("  wireless-battery-monitor --once --json  Read matched devices once as JSON");
    println!("  wireless-battery-monitor --no-bluetooth Skip Windows Bluetooth devices in --once");
    println!("  wireless-battery-monitor --scan         Enumerate all HID interfaces (read-only)");
    println!("  wireless-battery-monitor --validate     Validate built-in & local device catalogs");
    println!("  wireless-battery-monitor --check-update Check GitHub Releases for a newer version");
    println!("  wireless-battery-monitor --debug        Print raw TX/RX frames to stderr");
}

fn run_check_update() {
    let current = env!("CARGO_PKG_VERSION");
    match updater::check_latest_release() {
        Ok(Some(info)) => {
            println!(
                "Update available: {} (current: v{}) -> {}",
                info.tag_name, current, info.html_url
            );
        }
        Ok(None) => {
            println!("Up to date (v{current}).");
        }
        Err(err) => {
            eprintln!("Update check failed: {err}");
            std::process::exit(1);
        }
    }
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

fn run_once(as_json: bool, debug: bool, include_bluetooth: bool) {
    let registry = match DeviceRegistry::load_default() {
        Ok(reg) => reg,
        Err(err) => {
            eprintln!("Failed to load device registry: {err}");
            std::process::exit(1);
        }
    };
    let config = AppConfig::load();
    let mut engine = MonitorEngine::new(registry);
    let mut snapshots = engine.poll_all(debug, include_bluetooth);
    sort_snapshots(&mut snapshots, config.sort_order);

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&snapshots).unwrap_or_else(|_| "[]".into())
        );
        return;
    }

    if snapshots.is_empty() {
        println!("No matched wireless devices found. Run `wireless-battery-monitor --scan` to inspect connected HID devices.");
        return;
    }

    let lang = Lang::resolve(config.language);
    for snap in &snapshots {
        let pct = snap
            .reading
            .percent
            .map(|val| format!("{val}%"))
            .unwrap_or_else(|| "--".into());
        let id_tag = if snap.protocol == "bluetooth_pnp" {
            "Bluetooth".to_string()
        } else {
            format!("{:04X}:{:04X}", snap.vendor_id, snap.product_id)
        };
        let status = lang.device_status_text(snap);
        if status.is_empty() {
            println!(
                "[{}] {} ({}) : {}",
                lang.device_kind_label(snap.kind),
                snap.name,
                id_tag,
                pct,
            );
        } else {
            println!(
                "[{}] {} ({}) : {} · {}",
                lang.device_kind_label(snap.kind),
                snap.name,
                id_tag,
                pct,
                status,
            );
        }
    }
}
