mod cli;

use clap::Parser;
use cli::{
    AppAction, AppActionExecArgs, Cli, Commands, DevicesAction, DiagnosticsAction, HidAction,
    ResearchAction, UsbAction,
};
use std::fs;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Duration;
use system_core::{
    BusType, DeviceFilter, DeviceIdentity, HardwareDiscoveryProvider, Result, SystemCoreError,
    UsbSetupPacket, UsbTopologySnapshot,
};
use system_diagnostics::{
    ControlledProbeReport, DirectUsbProbeReport, DirectUsbProbeRequest, HidDescriptorReport,
    HidWireVsHidApiComparison, MonitorOptions, MonitorReport, compare_usb_wire_vs_hidapi,
    detect_capture_tools, dissect_usbpcap_via_tshark, export_device_diagnostics, init_logging,
    inspect_hid_descriptors, load_research_session, monitor_hid_device,
    run_controlled_probe_for_device, run_winusb_probe, save_research_session,
};
use system_discovery::{WindowsHardwareDiscovery, correlate_topology, discover_usb_topology};
use system_protocol::{
    CaptureDiffReport, PacketAnalysisReport, analyze_session, compare_sessions, parse_hex_bytes,
};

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
        Commands::Usb { action } => match action {
            UsbAction::List(args) => {
                let topo = discover_usb_topology(args.vid, args.pid)?;
                if args.json {
                    print_json(&topo)?;
                } else {
                    print_usb_topology(&topo);
                }
            }
            UsbAction::Descriptors(args) => {
                let topo = discover_usb_topology(Some(args.vid), Some(args.pid))?;
                let comparisons = compare_usb_wire_vs_hidapi(&discovery, args.vid, args.pid)?;
                if args.json {
                    #[derive(serde::Serialize)]
                    struct UsbDescriptorBundle<'a> {
                        devices: &'a [system_core::UsbPortDeviceInfo],
                        hid_wire_vs_hidapi: &'a [HidWireVsHidApiComparison],
                    }
                    print_json(&UsbDescriptorBundle {
                        devices: &topo.devices,
                        hid_wire_vs_hidapi: &comparisons,
                    })?;
                } else {
                    print_usb_descriptors(&topo, &comparisons);
                }
            }
            UsbAction::Endpoints(args) => {
                let topo = discover_usb_topology(Some(args.vid), Some(args.pid))?;
                if args.json {
                    print_json(&topo.devices)?;
                } else {
                    print_usb_endpoints(&topo);
                }
            }
            UsbAction::WinusbProbe(args) => {
                let req = build_direct_usb_probe_request(&args)?;
                let report = run_winusb_probe(
                    args.vid,
                    args.pid,
                    args.mi,
                    args.interface_guid.as_deref(),
                    args.device_path.as_deref(),
                    &req,
                    &cancel,
                )?;
                if args.json {
                    print_json(&report)?;
                } else {
                    print_direct_usb_probe_report(&report);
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
        Commands::Research { action } => match action {
            ResearchAction::Tools { json } => {
                let tools = detect_capture_tools();
                if json {
                    print_json(&tools)?;
                } else {
                    println!("=== Capture & Dissection Tools ===");
                    println!(
                        "  TShark     : {}",
                        tools.tshark_path.as_deref().unwrap_or("Not found")
                    );
                    println!(
                        "  Wireshark  : {}",
                        tools.wireshark_path.as_deref().unwrap_or("Not found")
                    );
                    println!(
                        "  USBPcapCMD : {}",
                        tools.usbpcap_cmd_path.as_deref().unwrap_or("Not found")
                    );
                }
            }
            ResearchAction::Analyze(args) => {
                let session = load_research_session(&args.input)?;
                let report = analyze_session(&session, args.max_corr_ms);
                if let Some(hex_path) = &args.export_hex {
                    fs::write(hex_path, session.export_hex_text())?;
                    eprintln!("Exported hex dump to {}", hex_path.display());
                }
                if let Some(bin_path) = &args.export_bin {
                    fs::write(bin_path, session.export_binary())?;
                    eprintln!("Exported binary dump to {}", bin_path.display());
                }
                if args.json {
                    print_json(&report)?;
                } else {
                    print_analysis_report(&report);
                }
            }
            ResearchAction::Compare(args) => {
                let baseline = load_research_session(&args.baseline)?;
                let target = load_research_session(&args.target)?;
                let diff = compare_sessions(&baseline, &target);
                if args.json {
                    print_json(&diff)?;
                } else {
                    print_diff_report(&diff);
                }
            }
            ResearchAction::ImportPcap(args) => {
                let report = dissect_usbpcap_via_tshark(
                    &args.input,
                    args.device_address,
                    args.bus_id,
                    args.vid,
                    args.pid,
                )?;
                if let Some(out_path) = &args.output {
                    save_research_session(out_path, &report.session)?;
                    println!(
                        "Dissected {} -> resolved_addrs={:?}, wire_hid_descriptors={}, control_events={}, data_packets={}; saved session to {}",
                        args.input.display(),
                        report.resolved_device_addresses,
                        report.wire_hid_descriptors.len(),
                        report.control_transfer_summary.len(),
                        report.session.packets.len(),
                        out_path.display()
                    );
                    for d in &report.wire_hid_descriptors {
                        println!(
                            "  [WIRE HID DESC] Frame #{} Addr={} IF={} Len={}B: {}",
                            d.frame_number,
                            d.device_address,
                            d.interface_number,
                            d.byte_length,
                            d.hex
                        );
                    }
                } else {
                    print_json(&report)?;
                }
            }
            ResearchAction::Probe(args) => {
                let reports = run_controlled_probe_for_device(
                    &discovery,
                    args.vid,
                    args.pid,
                    args.profile.as_str(),
                    args.interface.map(i32::from),
                    args.samples,
                    args.interval_ms,
                    &cancel,
                )?;
                if let Some(out_path) = &args.output
                    && let Some(first) = reports.first()
                {
                    save_research_session(out_path, &first.session)?;
                    eprintln!(
                        "Saved research session ({} packets) to {}",
                        first.session.packets.len(),
                        out_path.display()
                    );
                }
                if args.json {
                    print_json(&reports)?;
                } else {
                    print_probe_reports(&reports);
                }
            }
        },
        Commands::App { action } => {
            #[cfg(windows)]
            {
                let app = system_app::SystemCoreApp::new_windows().map_err(|e| {
                    SystemCoreError::PlatformError {
                        operation: "SystemCoreApp::new_windows".to_string(),
                        detail: e.to_string(),
                    }
                })?;
                match action {
                    AppAction::Discover(args) => {
                        let snap = app.discover_devices(Some(!args.paired_only)).map_err(|e| {
                            SystemCoreError::PlatformError {
                                operation: "app.discover_devices".to_string(),
                                detail: e.to_string(),
                            }
                        })?;
                        if args.json {
                            print_json(&snap)?;
                        } else {
                            println!(
                                "Bluetooth Radio: {:?} | Devices: {}",
                                snap.bluetooth_radio_state,
                                snap.discovered_devices.len()
                            );
                            for d in &snap.discovered_devices {
                                println!(
                                    "  [{}] {} | {} | Paired={:?} | Connected={:?} | Battery={:?}",
                                    d.runtime_id,
                                    d.display_label,
                                    d.transport,
                                    d.pairing_state,
                                    d.connected,
                                    d.battery_percent.value
                                );
                            }
                        }
                    }
                    AppAction::Analyze(args) => {
                        let disc = app.discover_devices(Some(false)).map_err(|e| {
                            SystemCoreError::PlatformError {
                                operation: "app.discover_devices".to_string(),
                                detail: e.to_string(),
                            }
                        })?;
                        let target_id = if let Some(id) = args.id {
                            id
                        } else if let (Some(v), Some(p)) = (args.vid, args.pid) {
                            let vp = format!("{v:04X}:{p:04X}");
                            disc.discovered_devices
                                .iter()
                                .find(|d| d.vid_pid.as_deref() == Some(vp.as_str()))
                                .map(|d| d.runtime_id.clone())
                                .ok_or_else(|| {
                                    SystemCoreError::DeviceNotFound(format!(
                                        "No discovered device matching {vp}"
                                    ))
                                })?
                        } else {
                            return Err(SystemCoreError::InvalidArgument(
                                "Provide either --id <runtime_id> or --vid <hex> --pid <hex>"
                                    .to_string(),
                            ));
                        };
                        let _ = app
                            .select_device(&target_id)
                            .map_err(|e| SystemCoreError::DeviceNotFound(e.to_string()))?;
                        let snap = app.analyze_selected_device(args.uncached).map_err(|e| {
                            SystemCoreError::PlatformError {
                                operation: "app.analyze_selected_device".to_string(),
                                detail: e.to_string(),
                            }
                        })?;
                        if args.json {
                            print_json(&snap)?;
                        } else if let Some(sess) = &snap.active_session {
                            println!(
                                "Selected: {} | Transport: {} | State: {:?} | Match: {:?}",
                                sess.runtime_id,
                                sess.transport,
                                sess.connection_state,
                                sess.analysis.match_result.level
                            );
                            for exp in &sess.analysis.explanations {
                                println!("  - {exp}");
                            }
                        }
                    }
                    AppAction::Diagnostics(args) => {
                        let _ = app.discover_devices(Some(true)).map_err(|e| {
                            SystemCoreError::PlatformError {
                                operation: "app.discover_devices".to_string(),
                                detail: e.to_string(),
                            }
                        })?;
                        let _ = app
                            .select_device(&args.id)
                            .map_err(|e| SystemCoreError::DeviceNotFound(e.to_string()))?;
                        let _ = app.analyze_selected_device(false).map_err(|e| {
                            SystemCoreError::PlatformError {
                                operation: "app.analyze_selected_device".to_string(),
                                detail: e.to_string(),
                            }
                        })?;
                        let diag = app.export_sanitized_diagnostics().map_err(|e| {
                            SystemCoreError::PlatformError {
                                operation: "app.export_sanitized_diagnostics".to_string(),
                                detail: e.to_string(),
                            }
                        })?;
                        if let Some(out) = args.output {
                            let text = serde_json::to_string_pretty(&diag)
                                .map_err(|e| SystemCoreError::ProtocolError(e.to_string()))?;
                            fs::write(&out, text)?;
                            println!("Saved sanitized diagnostics to {}", out.display());
                        } else {
                            print_json(&diag)?;
                        }
                    }
                    AppAction::Profiles => {
                        let profiles = app.list_local_profiles().map_err(|e| {
                            SystemCoreError::PlatformError {
                                operation: "app.list_local_profiles".to_string(),
                                detail: e.to_string(),
                            }
                        })?;
                        print_json(&profiles)?;
                    }
                    AppAction::Plan(args) => {
                        run_cli_app_action(&app, args, true)?;
                    }
                    AppAction::Exec(args) => {
                        run_cli_app_action(&app, args, false)?;
                    }
                }
            }
            #[cfg(not(windows))]
            {
                let _ = action;
                return Err(SystemCoreError::PlatformError {
                    operation: "app".to_string(),
                    detail: "Windows runtime required for live hardware app commands".to_string(),
                });
            }
        }
    }

    Ok(())
}

#[cfg(windows)]
fn run_cli_app_action(
    app: &system_app::SystemCoreApp,
    args: AppActionExecArgs,
    plan_only: bool,
) -> Result<()> {
    let req: system_core::HardwareActionRequest = serde_json::from_str(&args.action_json)
        .map_err(|e| SystemCoreError::InvalidArgument(format!("Invalid --action-json: {e}")))?;
    let _ = app
        .discover_devices(Some(false))
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "app.discover_devices".to_string(),
            detail: e.to_string(),
        })?;
    let _ = app
        .select_device(&args.id)
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "app.select_device".to_string(),
            detail: e.to_string(),
        })?;
    let analyzed =
        app.analyze_selected_device(false)
            .map_err(|e| SystemCoreError::PlatformError {
                operation: "app.analyze_selected_device".to_string(),
                detail: e.to_string(),
            })?;
    let session_gen = analyzed.session_generation;
    if args.unlock_session {
        let _ = app
            .set_read_only_mode(false, Some(session_gen.0))
            .map_err(|e| SystemCoreError::PlatformError {
                operation: "app.set_read_only_mode".to_string(),
                detail: e.to_string(),
            })?;
    }
    let plan = app.plan_action(&args.id, session_gen, &req).map_err(|e| {
        SystemCoreError::PlatformError {
            operation: "app.plan_action".to_string(),
            detail: e.to_string(),
        }
    })?;
    if plan_only {
        return print_json(&plan);
    }
    let token = if args.confirm_persistent {
        plan.approval_token.clone()
    } else {
        None
    };
    let (outcome, _) = app
        .execute_action(
            &args.id,
            session_gen,
            Some(plan.expected_revision),
            req,
            args.dry_run,
            token,
        )
        .map_err(|e| SystemCoreError::PlatformError {
            operation: "app.execute_action".to_string(),
            detail: e.to_string(),
        })?;
    print_json(&outcome)
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| system_core::SystemCoreError::ProtocolError(e.to_string()))?;
    println!("{text}");
    Ok(())
}

fn print_usb_topology(topo: &UsbTopologySnapshot) {
    println!(
        "USB Host Controllers: {} | USB Hubs: {} | Connected Port Devices: {}",
        topo.host_controllers.len(),
        topo.hubs.len(),
        topo.devices.len()
    );
    for hc in &topo.host_controllers {
        println!(
            "  [HC] {} (RootHub: {})",
            hc.description.as_deref().unwrap_or(&hc.instance_id),
            hc.root_hub_name.as_deref().unwrap_or("Unavailable")
        );
    }
    for hub in &topo.hubs {
        let err = hub
            .access_error
            .as_deref()
            .map(|e| format!(" [ERROR: {e}]"))
            .unwrap_or_default();
        println!(
            "  [HUB] {} | Ports={} | Root={}{err}",
            hub.instance_id, hub.port_count, hub.is_root_hub
        );
    }
    println!();
    println!(
        "{:<11} {:<5} {:<5} {:<24} {:<24} PRODUCT",
        "VID:PID", "PORT", "ADDR", "SPEED", "HUB"
    );
    println!("{}", "-".repeat(110));
    for d in &topo.devices {
        println!(
            "{:04X}:{:04X}   {:<5} {:<5} {:<24} {:<24} {}",
            d.device_descriptor.vid,
            d.device_descriptor.pid,
            d.port_number,
            d.device_address,
            truncate(&d.speed.to_string(), 22),
            truncate(&d.hub_instance_id, 22),
            d.product_string
                .as_deref()
                .or(d.driver_key_name.as_deref())
                .unwrap_or("Unavailable")
        );
    }
}

fn print_usb_descriptors(topo: &UsbTopologySnapshot, comparisons: &[HidWireVsHidApiComparison]) {
    if topo.devices.is_empty() {
        println!("No connected USB devices found matching target VID/PID.");
        return;
    }
    for d in &topo.devices {
        let dd = &d.device_descriptor;
        println!(
            "=== USB Device {:04X}:{:04X} (Hub={} Port={} Addr={}) ===",
            dd.vid, dd.pid, d.hub_instance_id, d.port_number, d.device_address
        );
        println!(
            "  Speed        : {} (Protocols: {:?})",
            d.speed, d.supported_usb_protocols
        );
        println!(
            "  Device Desc  : bcdUSB=0x{:04X} bcdDevice=0x{:04X} Class=0x{:02X}/0x{:02X}/0x{:02X} EP0MaxPkt={} NumCfgs={}",
            dd.bcd_usb,
            dd.bcd_device,
            dd.device_class,
            dd.device_subclass,
            dd.device_protocol,
            dd.max_packet_size_0,
            dd.num_configurations
        );
        println!(
            "  Strings      : Mfg={:?} Prod={:?} Serial={:?}",
            d.manufacturer_string, d.product_string, d.serial_number_string
        );
        println!("  DriverKey    : {:?}", d.driver_key_name);
        for cfg in &d.configurations {
            println!(
                "  Configuration #{}: wTotalLength={}B Interfaces={} MaxPower={}mA",
                cfg.configuration_value, cfg.total_length, cfg.num_interfaces, cfg.max_power_ma
            );
            for iface in &cfg.interfaces {
                println!(
                    "    * IF {} (Alt {}): Class=0x{:02X} ({}) Sub=0x{:02X} Proto=0x{:02X} EPs={}",
                    iface.interface_number,
                    iface.alternate_setting,
                    iface.interface_class,
                    iface.class_name,
                    iface.interface_subclass,
                    iface.interface_protocol,
                    iface.endpoints.len()
                );
                if let Some(hid) = &iface.hid_descriptor {
                    println!(
                        "      HID Class Desc: bcdHID=0x{:04X} Country={} WireReportDescLen={:?}B",
                        hid.bcd_hid,
                        hid.country_code,
                        hid.report_descriptor_wire_length()
                    );
                }
            }
        }
        for att in &d.raw_hid_descriptor_attempts {
            println!(
                "  Raw HID Report Desc Attempt (IF {}): succeeded={} expected_wire={:?}B source={}",
                att.interface_number, att.succeeded, att.expected_wire_length, att.source
            );
            if let Some(hex) = &att.raw_hex {
                println!("    Bytes: {hex}");
            }
            if let Some(err) = &att.error {
                println!("    Status: {err}");
            }
        }
        for note in &d.ioctl_notes {
            println!("  IOCTL Note   : {note}");
        }
    }
    if !comparisons.is_empty() {
        println!("=== Wire HID Descriptor vs Windows HIDAPI Reconstructed ===");
        for c in comparisons {
            println!(
                "  IF {}: WireDeclared={:?}B | HIDAPI={:?}B | LenMatch={:?} | BytesIdentical={:?}",
                c.interface_number,
                c.usb_wire_declared_length,
                c.hidapi_reconstructed_length,
                c.lengths_match,
                c.bytes_identical
            );
            println!("    -> {}", c.assessment);
        }
    }
}

fn print_usb_endpoints(topo: &UsbTopologySnapshot) {
    if topo.devices.is_empty() {
        println!("No connected USB devices found matching target VID/PID.");
        return;
    }
    for d in &topo.devices {
        println!(
            "=== USB Endpoints {:04X}:{:04X} (Port {} Addr {} Speed {}) ===",
            d.device_descriptor.vid,
            d.device_descriptor.pid,
            d.port_number,
            d.device_address,
            d.speed
        );
        for cfg in &d.configurations {
            for iface in &cfg.interfaces {
                if iface.endpoints.is_empty() {
                    continue;
                }
                println!(
                    "  Interface {} Alt {} ({})",
                    iface.interface_number, iface.alternate_setting, iface.class_name
                );
                for ep in &iface.endpoints {
                    println!(
                        "    EP 0x{:02X} (#{} {:<3}) | {:<11} | MaxPacket={}B | Interval={}",
                        ep.endpoint_address,
                        ep.endpoint_number,
                        ep.direction.to_string(),
                        ep.transfer_type.to_string(),
                        ep.max_packet_size,
                        ep.interval
                    );
                }
            }
        }
        println!(
            "  Active Open Pipes reported by Hub IOCTL: {}",
            d.open_pipes.len()
        );
        for ep in &d.open_pipes {
            println!(
                "    [PIPE] EP 0x{:02X} ({:<3}) {:<11} MaxPacket={}B Interval={}",
                ep.endpoint_address,
                ep.direction.to_string(),
                ep.transfer_type.to_string(),
                ep.max_packet_size,
                ep.interval
            );
        }
    }
}

fn print_analysis_report(r: &PacketAnalysisReport) {
    println!("=== Protocol Analysis: {} ===", r.session_id);
    println!("  Total Packets    : {}", r.total_packets);
    println!("  Directions       : {:?}", r.direction_counts);
    println!("  Length Histogram : {:?}", r.length_histogram);
    println!("  Report IDs       : {:?}", r.report_id_counts);
    println!("  Top 2B Headers   : {:?}", r.top_2byte_headers);
    println!("  Constant Offsets : {:?}", r.constant_byte_offsets);
    println!("  Variable Offsets : {:?}", r.variable_byte_offsets);
    if !r.checksum_candidates.is_empty() {
        println!("  Checksum/CRC Candidates:");
        for c in &r.checksum_candidates {
            println!(
                "    * {} ({}/{} matched): {}",
                c.algorithm, c.matched_packets, c.evaluated_packets, c.note
            );
        }
    }
    if !r.correlated_pairs.is_empty() {
        println!(
            "  Correlated Request/Response Pairs ({}):",
            r.correlated_pairs.len()
        );
        for p in &r.correlated_pairs {
            println!(
                "    #{} -> #{} (+{} ms): [{}] => [{}]",
                p.request_seq, p.response_seq, p.latency_ms, p.request_hex, p.response_hex
            );
        }
    }
    for n in &r.notes {
        println!("  Note: {n}");
    }
}

fn print_diff_report(d: &CaptureDiffReport) {
    println!(
        "=== Capture Diff: {} ({} pkts) vs {} ({} pkts) ===",
        d.baseline_session_id, d.baseline_packet_count, d.target_session_id, d.target_packet_count
    );
    println!("  Summary: {}", d.summary);
    for delta in &d.byte_deltas {
        println!(
            "  Offset {:>2}: baseline={:02X?} target={:02X?} bitmask=0x{:02X}",
            delta.offset, delta.baseline_values, delta.target_values, delta.changed_bit_mask
        );
    }
}

fn print_probe_reports(reports: &[ControlledProbeReport]) {
    for r in reports {
        println!(
            "=== Controlled Probe [{}] MI={:?} (read_only={}) ===",
            r.profile_name, r.interface_number, r.read_only_enforced
        );
        println!("  Path            : {}", r.device_path);
        println!("  Captured Packets: {}", r.session.packets.len());
        println!("  Constant Bytes  : {:?}", r.analysis.constant_byte_offsets);
        println!("  Variable Bytes  : {:?}", r.analysis.variable_byte_offsets);
        for p in &r.session.packets {
            println!(
                "    #{:02} [+{}ms] ID={:?} ({}B): {}",
                p.seq, p.elapsed_ms, p.report_id, p.length, p.hex
            );
        }
        for w in &r.warnings {
            println!("  Warning: {w}");
        }
    }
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

fn print_direct_usb_probe_report(report: &DirectUsbProbeReport) {
    println!("=== Direct USB (WinUSB) Probe ===");
    println!("  Path      : {}", report.device_path);
    println!(
        "  Interface : #{} Alt={} Class=0x{:02X}/0x{:02X}/0x{:02X} Endpoints={}",
        report.interface_settings.interface_number,
        report.interface_settings.alternate_setting,
        report.interface_settings.interface_class,
        report.interface_settings.interface_subclass,
        report.interface_settings.interface_protocol,
        report.interface_settings.num_endpoints
    );
    for pipe in &report.pipes {
        let dir = if (pipe.pipe_id & 0x80) != 0 {
            "IN"
        } else {
            "OUT"
        };
        println!(
            "  Pipe      : 0x{:02X} ({dir}) {:?} MaxPkt={}B Interval={}",
            pipe.pipe_id, pipe.pipe_type, pipe.max_packet_size, pipe.interval
        );
    }
    for c in &report.control_outcomes {
        if c.ok {
            println!(
                "  [CTRL OK]   {} -> {}B: {}",
                c.label, c.transferred_bytes, c.hex
            );
        } else {
            println!(
                "  [CTRL FAIL] {} -> {}",
                c.label,
                c.error.as_deref().unwrap_or("unknown")
            );
        }
    }
    for p in &report.pipe_outcomes {
        if p.timed_out {
            println!(
                "  [PIPE {}] 0x{:02X} -> TIMEOUT (0B)",
                p.direction, p.pipe_id
            );
        } else if p.ok {
            println!(
                "  [PIPE {}] 0x{:02X} -> {}B: {}",
                p.direction, p.pipe_id, p.transferred_bytes, p.hex
            );
        } else {
            println!(
                "  [PIPE {}] 0x{:02X} FAIL -> {}",
                p.direction,
                p.pipe_id,
                p.error.as_deref().unwrap_or("unknown")
            );
        }
    }
}

fn build_direct_usb_probe_request(args: &cli::UsbWinUsbProbeArgs) -> Result<DirectUsbProbeRequest> {
    let iface = u16::from(args.mi.unwrap_or(0));
    let mut control_reads = Vec::new();
    if let Some(desc_len) = args.get_hid_descriptor_len {
        control_reads.push((
            format!("GET_DESCRIPTOR(HID_REPORT 0x22, IF={iface}, len={desc_len})"),
            UsbSetupPacket::interface_get_descriptor(iface, 0x22, 0, desc_len),
        ));
    }
    for spec in &args.get_reports {
        let parts: Vec<&str> = spec.split(':').collect();
        if parts.len() != 3 {
            return Err(SystemCoreError::InvalidArgument(format!(
                "Invalid --get-report '{spec}': expected <report_type>:<report_id_hex>:<length>"
            )));
        }
        let rtype: u8 = parts[0].parse().map_err(|_| {
            SystemCoreError::InvalidArgument(format!("Invalid report_type in '{spec}'"))
        })?;
        if !(1..=3).contains(&rtype) {
            return Err(SystemCoreError::InvalidArgument(format!(
                "Invalid HID report_type {rtype} in '{spec}': expected 1 (Input), 2 (Output), or 3 (Feature)"
            )));
        }
        let rid = u8::from_str_radix(
            parts[1].trim_start_matches("0x").trim_start_matches("0X"),
            16,
        )
        .map_err(|_| SystemCoreError::InvalidArgument(format!("Invalid report_id in '{spec}'")))?;
        let rlen: u16 = parts[2]
            .parse()
            .map_err(|_| SystemCoreError::InvalidArgument(format!("Invalid length in '{spec}'")))?;
        control_reads.push((
            format!("GET_REPORT(type={rtype}, id=0x{rid:02X}, len={rlen})"),
            UsbSetupPacket::hid_get_report(iface, rtype, rid, rlen),
        ));
    }

    let write_pipe = match (args.write_pipe, &args.write_hex) {
        (Some(pipe), Some(hex)) => {
            if !args.allow_write {
                return Err(SystemCoreError::InvalidArgument(
                    "Raw USB OUT pipe writes are disabled by default; pass --allow-write to explicitly authorize --write-pipe".to_string(),
                ));
            }
            Some((pipe, parse_hex_bytes(hex)?))
        }
        (Some(_), None) => {
            return Err(SystemCoreError::InvalidArgument(
                "--write-pipe requires --write-hex".to_string(),
            ));
        }
        (None, Some(_)) => {
            return Err(SystemCoreError::InvalidArgument(
                "--write-hex requires --write-pipe".to_string(),
            ));
        }
        (None, None) => None,
    };

    Ok(DirectUsbProbeRequest {
        control_reads,
        write_pipe,
        read_pipe: args.read_pipe.map(|p| (p, args.read_len)),
        timeout: Duration::from_millis(args.timeout_ms),
    })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winusb_probe_request_enforces_allow_write_and_validates_get_report_specs() {
        let parsed = Cli::try_parse_from([
            "system-core",
            "usb",
            "winusb-probe",
            "--vid",
            "1234",
            "--pid",
            "5678",
            "--mi",
            "3",
            "--write-pipe",
            "04",
            "--write-hex",
            "01 02",
        ])
        .unwrap();
        let Commands::Usb {
            action: UsbAction::WinusbProbe(args),
        } = parsed.command
        else {
            panic!("Expected WinusbProbe");
        };
        // Without --allow-write, raw pipe writes must be rejected.
        assert!(build_direct_usb_probe_request(&args).is_err());

        // With --allow-write, request builds cleanly.
        let mut allowed = args;
        allowed.allow_write = true;
        let req = build_direct_usb_probe_request(&allowed).unwrap();
        assert_eq!(req.write_pipe, Some((0x04, vec![0x01, 0x02])));

        // Invalid report_type (e.g. 9) must be rejected.
        allowed.get_reports = vec!["9:BC:16".to_string()];
        assert!(build_direct_usb_probe_request(&allowed).is_err());
    }
}
