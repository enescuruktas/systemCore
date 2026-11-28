mod cli;

use clap::Parser;
use cli::{Cli, Commands, DevicesAction, DiagnosticsAction, HidAction};
use std::fs;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use system_core::{BusType, DeviceFilter, DeviceIdentity, HardwareDiscoveryProvider, Result};
use system_diagnostics::{
    HidDescriptorReport, MonitorOptions, MonitorReport, export_device_diagnostics, init_logging,
    inspect_hid_descriptors, monitor_hid_device,
};
use system_discovery::{WindowsHardwareDiscovery, correlate_topology};

fn main() -> ExitCode {
    let cli = Cli::parse();
    init_logging(cli.verbose);

    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("Error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    let discovery = WindowsHardwareDiscovery::new();
    let cancel = AtomicBool::new(false);

    match cli.command {
        Commands::Devices { action } => match action {
            DevicesAction::List(args) => {
                let filter = DeviceFilter {
                    vid: args.vid,
                    pid: args.pid,
                    bus_type: args.bus.map(BusType::from),
                    instance_id_contains: None,
                };
                let devices = discovery.discover_filtered(&filter)?;
                if args.json {
                    print_json(&devices)?;
                } else {
                    print_device_list(&devices);
                }
            }
            DevicesAction::Inspect(args) => {
                let filter = DeviceFilter {
                    vid: Some(args.vid),
                    pid: Some(args.pid),
                    bus_type: None,
                    instance_id_contains: None,
                };
                let devices = discovery.discover_filtered(&filter)?;
                let groups = correlate_topology(devices, discovery.registry());
                if args.json {
                    print_json(&groups)?;
                } else if groups.is_empty() {
                    println!(
                        "No connected devices found matching VID 0x{:04X}, PID 0x{:04X}.",
                        args.vid, args.pid
                    );
                } else {
                    for group in &groups {
                        println!("=== Topology Group: {} ===", group.group_key);
                        if let Some(vp) = group.vid_pid {
                            println!("  VID:PID : {vp}");
                        }
                        if let Some(profile) = &group.matched_profile {
                            println!("  Profile : {profile}");
                        }
                        for note in &group.profile_notes {
                            println!("  Note    : {note}");
                        }
                        println!("  Nodes ({}):", group.devices.len());
                        for dev in &group.devices {
                            print_device_detail(dev);
                        }
                    }
                }
            }
        },
        Commands::Hid { action } => match action {
            HidAction::List(args) => {
                let filter = DeviceFilter {
                    vid: args.vid,
                    pid: args.pid,
                    bus_type: Some(BusType::Hid),
                    instance_id_contains: None,
                };
                let devices = discovery.discover_filtered(&filter)?;
                if args.json {
                    print_json(&devices)?;
                } else {
                    print_hid_list(&devices);
                }
            }
            HidAction::Descriptor(args) => {
                let reports = inspect_hid_descriptors(&discovery, args.vid, args.pid)?;
                if args.json {
                    print_json(&reports)?;
                } else {
                    print_descriptor_reports(&reports);
                }
            }
            HidAction::Monitor(args) => {
                let opts = MonitorOptions {
                    duration: Duration::from_secs(args.seconds),
                    probe_input_reports: !args.no_probe,
                    probe_feature_reports: !args.no_probe,
                    ..Default::default()
                };
                let sessions = monitor_hid_device(&discovery, args.vid, args.pid, &opts, &cancel)?;
                if let Some(out_path) = &args.output {
                    let json = serde_json::to_string_pretty(&sessions)
                        .map_err(|e| system_core::SystemCoreError::ProtocolError(e.to_string()))?;
                    fs::write(out_path, json)?;
                    eprintln!("Wrote monitor report to {}", out_path.display());
                }
                if args.json {
                    print_json(&sessions)?;
                } else {
                    print_monitor_reports(&sessions);
                }
            }
        },
        Commands::Diagnostics { action } => match action {
            DiagnosticsAction::Export(args) => {
                let export = export_device_diagnostics(
                    &discovery,
                    args.vid,
                    args.pid,
                    args.seconds,
                    &cancel,
                )?;
                let json = serde_json::to_string_pretty(&export)
                    .map_err(|e| system_core::SystemCoreError::ProtocolError(e.to_string()))?;

                if let Some(out_path) = &args.output {
                    fs::write(out_path, &json)?;
                    println!(
                        "Exported diagnostic bundle ({} devices, {} HID descriptors, {} monitor sessions) to {}",
                        export.matched_devices.len(),
                        export.hid_descriptors.len(),
                        export.monitor_sessions.len(),
                        out_path.display()
                    );
                } else {
                    println!("{json}");
                }
            }
        },
    }

    Ok(())
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| system_core::SystemCoreError::ProtocolError(e.to_string()))?;
    println!("{text}");
    Ok(())
}

fn print_device_list(devices: &[DeviceIdentity]) {
    println!("Discovered {} hardware entries:", devices.len());
    println!(
        "{:<10} {:<11} {:<26} {:<38} INSTANCE ID",
        "BUS", "VID:PID", "DRIVER/PROVIDER", "NAME"
    );
    println!("{}", "-".repeat(120));

    for dev in devices {
        let vid_pid = dev
            .vid_pid()
            .map(|vp| vp.to_string())
            .unwrap_or_else(|| "----:----".to_string());
        let driver = dev
            .driver
            .service
            .as_deref()
            .or(dev.driver.provider.as_deref())
            .unwrap_or("-");
        let name = truncate(dev.display_name(), 36);
        let drv = truncate(driver, 24);
        println!(
            "{:<10} {:<11} {:<26} {:<38} {}",
            dev.bus_type.to_string(),
            vid_pid,
            drv,
            name,
            dev.instance_id
        );
    }
}

fn print_device_detail(dev: &DeviceIdentity) {
    println!("    - [{}] {}", dev.bus_type, dev.display_name());
    println!("      Instance ID : {}", dev.instance_id);
    if let Some(path) = &dev.device_path {
        println!("      Device Path : {path}");
    }
    if let Some(mfg) = &dev.manufacturer {
        println!("      Manufacturer: {mfg}");
    }
    if let Some(prod) = &dev.product {
        println!("      Product     : {prod}");
    }
    if let Some(desc) = &dev.driver.description {
        println!(
            "      Driver      : {desc} (Provider: {}, Version: {}, Service: {})",
            dev.driver.provider.as_deref().unwrap_or("N/A"),
            dev.driver.version.as_deref().unwrap_or("N/A"),
            dev.driver.service.as_deref().unwrap_or("N/A")
        );
    }
    if let Some(hid) = &dev.hid {
        println!(
            "      HID Caps    : UsagePage=0x{:04X} Usage=0x{:04X} MI={:?} In={}B Out={}B Feat={}B",
            hid.usage_page,
            hid.usage,
            hid.interface_number,
            hid.input_report_byte_length,
            hid.output_report_byte_length,
            hid.feature_report_byte_length
        );
    }
    if let Some(audio) = &dev.audio {
        println!(
            "      Audio       : Flow={} State={} Interface={}",
            audio.data_flow,
            audio.state,
            audio.interface_friendly_name.as_deref().unwrap_or("N/A")
        );
    }
    if let Some(bt) = &dev.bluetooth {
        println!(
            "      Bluetooth   : Battery={:?} (Provenance: {:?})",
            bt.battery_percent.value, bt.battery_percent.provenance
        );
    }
    if !dev.capabilities.entries().is_empty() {
        println!("      Capabilities:");
        for (cap, state) in dev.capabilities.entries() {
            println!("        * {cap}: {state}");
        }
    }
}

fn print_hid_list(devices: &[DeviceIdentity]) {
    println!("Discovered {} HID interfaces:", devices.len());
    println!(
        "{:<11} {:<5} {:<8} {:<8} {:<6} {:<6} {:<6} PRODUCT / INSTANCE",
        "VID:PID", "MI", "UPAGE", "USAGE", "IN(B)", "OUT(B)", "FT(B)"
    );
    println!("{}", "-".repeat(100));

    for dev in devices {
        let vp = dev
            .vid_pid()
            .map(|v| v.to_string())
            .unwrap_or_else(|| "----:----".to_string());
        let (mi, up, us, in_b, out_b, ft_b) = if let Some(h) = &dev.hid {
            (
                h.interface_number
                    .map(|n| format!("{n:02}"))
                    .unwrap_or_else(|| "-".into()),
                format!("0x{:04X}", h.usage_page),
                format!("0x{:04X}", h.usage),
                h.input_report_byte_length.to_string(),
                h.output_report_byte_length.to_string(),
                h.feature_report_byte_length.to_string(),
            )
        } else {
            (
                "-".into(),
                "N/A".into(),
                "N/A".into(),
                "-".into(),
                "-".into(),
                "-".into(),
            )
        };
        println!(
            "{:<11} {:<5} {:<8} {:<8} {:<6} {:<6} {:<6} {}",
            vp,
            mi,
            up,
            us,
            in_b,
            out_b,
            ft_b,
            dev.display_name()
        );
    }
}

fn print_descriptor_reports(reports: &[HidDescriptorReport]) {
    if reports.is_empty() {
        println!("No matching HID interfaces found.");
        return;
    }

    for (idx, r) in reports.iter().enumerate() {
        println!("=== HID Interface #{} ===", idx + 1);
        println!(
            "  VID:PID    : {:04X}:{:04X}",
            r.vid.unwrap_or(0),
            r.pid.unwrap_or(0)
        );
        println!(
            "  Product    : {}",
            r.product.as_deref().unwrap_or("Unavailable")
        );
        println!("  Instance   : {}", r.instance_id);
        println!("  Path       : {}", r.device_path);
        println!("  Interface  : {:?}", r.interface_number);
        println!(
            "  Win32 Caps : UsagePage=0x{:04X} Usage=0x{:04X} In={}B Out={}B Feat={}B",
            r.win32_caps.usage_page,
            r.win32_caps.usage,
            r.win32_caps.input_report_byte_length,
            r.win32_caps.output_report_byte_length,
            r.win32_caps.feature_report_byte_length
        );
        if !r.win32_discovered_report_ids.is_empty() {
            println!("  Win32 HidP Report IDs:");
            for grp in &r.win32_discovered_report_ids {
                let ids: Vec<String> = grp
                    .report_ids
                    .iter()
                    .map(|id| format!("0x{id:02X}"))
                    .collect();
                println!("    - {:?}: [{}]", grp.kind, ids.join(", "));
            }
        }
        println!("  Descriptor Source: {}", r.descriptor_source);
        println!("  Source Note      : {}", r.descriptor_source_note);
        if let Some(hex) = &r.raw_descriptor_hex {
            println!("  Raw Bytes        : {hex}");
        }
        if let Some(parsed) = &r.parsed_descriptor {
            println!(
                "  Parsed Summary   : {} bytes, ExplicitReportIDs={}, Collections={}",
                parsed.raw_length,
                parsed.uses_explicit_report_ids,
                parsed.collections.len()
            );
            for rep in parsed
                .input_reports
                .iter()
                .chain(parsed.output_reports.iter())
                .chain(parsed.feature_reports.iter())
            {
                println!(
                    "    * {:?} Report ID=0x{:02X} (explicit={}): payload={}B, WinBuf={}B, fields={}",
                    rep.kind,
                    rep.report_id,
                    rep.uses_explicit_report_id,
                    rep.payload_byte_length,
                    rep.windows_buffer_length,
                    rep.fields.len()
                );
            }
        }
        if let Some(err) = &r.error {
            println!("  Note/Error       : {err}");
        }
    }
}

fn print_monitor_reports(sessions: &[MonitorReport]) {
    for s in sessions {
        println!(
            "=== Monitor Session: MI={:?} UsagePage=0x{:04X} Usage=0x{:04X} ===",
            s.interface_number, s.usage_page, s.usage
        );
        println!("  Path           : {}", s.device_path);
        println!("  Duration       : {} ms", s.duration_ms);
        println!("  Stopped Reason : {}", s.stopped_reason);
        println!("  Read-Only Probes ({}):", s.probes.len());
        for p in &s.probes {
            if p.success {
                if let Some(pkt) = &p.packet {
                    println!(
                        "    + {:?} ID=0x{:02X} ({}B): {} [all_zero={}]",
                        p.kind,
                        p.report_id,
                        pkt.length,
                        pkt.hex,
                        pkt.windows_observation.payload_all_zero
                    );
                }
            } else {
                println!(
                    "    - {:?} ID=0x{:02X} ({}B) FAILED: {}",
                    p.kind,
                    p.report_id,
                    p.requested_length,
                    p.error.as_deref().unwrap_or("unknown")
                );
            }
        }
        println!("  Passive Packets ({}):", s.packets.len());
        for pkt in &s.packets {
            println!(
                "    [{} +{}ms] ID=0x{:02X} ({}B): {}",
                pkt.timestamp_utc, pkt.elapsed_ms, pkt.report_id, pkt.length, pkt.hex
            );
        }
        for w in &s.warnings {
            println!("  Warning: {w}");
        }
    }
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(3)).collect();
        out.push_str("...");
        out
    }
}
