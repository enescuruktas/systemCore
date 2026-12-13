use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use system_core::{BusType, VidPid};

/// SystemCore — Windows hardware intelligence, HID/USB diagnostics, and protocol research platform.
#[derive(Debug, Parser)]
#[command(name = "system-core", version, about)]
pub struct Cli {
    /// Enable verbose diagnostic logging on stderr.
    #[arg(short, long, global = true)]
    pub verbose: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Discover and inspect Windows hardware devices (USB, HID, Audio, Bluetooth).
    Devices {
        #[command(subcommand)]
        action: DevicesAction,
    },
    /// Inspect low-level Windows USB host controllers, hubs, ports, descriptors, and endpoints.
    Usb {
        #[command(subcommand)]
        action: UsbAction,
    },
    /// Enumerate HID interfaces, parse report descriptors, and monitor traffic.
    Hid {
        #[command(subcommand)]
        action: HidAction,
    },
    /// Run full read-only hardware diagnostics and export structured JSON bundles.
    Diagnostics {
        #[command(subcommand)]
        action: DiagnosticsAction,
    },
    /// General-purpose protocol research: packet analysis, capture diff, USBPcap import, and controlled probes.
    Research {
        #[command(subcommand)]
        action: ResearchAction,
    },
    /// End-user product commands powered by the shared `system-app` layer (Bluetooth/USB discovery, analysis, sanitized diagnostics).
    App {
        #[command(subcommand)]
        action: AppAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum AppAction {
    /// Passively discover devices with opaque runtime IDs and Bluetooth radio state.
    Discover(AppDiscoverArgs),
    /// Select and analyze a device by opaque runtime ID (read-only standard inspection & matching).
    Analyze(AppAnalyzeArgs),
    /// Export sanitized, privacy-safe diagnostics JSON for a selected device.
    Diagnostics(AppDiagnosticsArgs),
    /// List validated local device profiles stored in %LOCALAPPDATA%/SystemCore.
    Profiles,
    /// Plan a typed hardware action (`--id <runtime_id> --action-json '<json>'`) with zero I/O.
    Plan(AppActionExecArgs),
    /// Execute (or dry-run) a typed hardware action through the unified policy gate.
    Exec(AppActionExecArgs),
}

#[derive(Debug, Args)]
pub struct AppActionExecArgs {
    /// Opaque runtime ID from `system-core app discover`.
    #[arg(long)]
    pub id: String,
    /// JSON-serialized `HardwareActionRequest` payload.
    #[arg(long)]
    pub action_json: String,
    /// Perform a zero-I/O dry run.
    #[arg(long)]
    pub dry_run: bool,
    /// Unlock control session for temporary/confirmed writes (never auto-confirms persistent writes).
    #[arg(long)]
    pub unlock_session: bool,
    /// Explicitly confirm a persistent write using the staged plan token.
    #[arg(long)]
    pub confirm_persistent: bool,
}

#[derive(Debug, Args)]
pub struct AppDiscoverArgs {
    #[arg(long)]
    pub json: bool,
    #[arg(long)]
    pub paired_only: bool,
}

#[derive(Debug, Args)]
pub struct AppAnalyzeArgs {
    /// Opaque runtime ID from `system-core app discover` (optional if --vid/--pid is supplied).
    #[arg(long)]
    pub id: Option<String>,
    /// Match discovered device by hex VID (e.g., 258A).
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: Option<u16>,
    /// Match discovered device by hex PID (e.g., 010C).
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: Option<u16>,
    /// Allow uncached BLE GATT discovery if cached discovery is incomplete.
    #[arg(long)]
    pub uncached: bool,
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct AppDiagnosticsArgs {
    /// Opaque runtime ID from `system-core app discover`.
    #[arg(long)]
    pub id: String,
    #[arg(long)]
    pub output: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum BusFilterArg {
    Usb,
    Hid,
    Audio,
    Bluetooth,
}

impl From<BusFilterArg> for BusType {
    fn from(value: BusFilterArg) -> Self {
        match value {
            BusFilterArg::Usb => BusType::Usb,
            BusFilterArg::Hid => BusType::Hid,
            BusFilterArg::Audio => BusType::Audio,
            BusFilterArg::Bluetooth => BusType::Bluetooth,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum DevicesAction {
    /// List discovered hardware devices across Windows subsystems.
    List(DevicesListArgs),
    /// Inspect topology, capabilities, and profile notes for a specific VID/PID.
    Inspect(DeviceInspectArgs),
}

#[derive(Debug, Args)]
pub struct DevicesListArgs {
    /// Emit machine-readable JSON output to stdout.
    #[arg(long)]
    pub json: bool,

    /// Limit discovery to a single bus/subsystem.
    #[arg(long, value_enum)]
    pub bus: Option<BusFilterArg>,

    /// Filter by hexadecimal Vendor ID (e.g., 0600 or 0x0600).
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: Option<u16>,

    /// Filter by hexadecimal Product ID (e.g., 036C or 0x036C).
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: Option<u16>,
}

#[derive(Debug, Args)]
pub struct DeviceInspectArgs {
    /// Hexadecimal Vendor ID (e.g., 0600 or 0x0600).
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: u16,

    /// Hexadecimal Product ID (e.g., 036C or 0x036C).
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: u16,

    /// Emit machine-readable JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum UsbAction {
    /// List USB host controllers, hubs, ports, addresses, and operating speeds via USB Hub IOCTLs.
    List(UsbListArgs),
    /// Inspect full USB Device, Configuration, Interface, HID Class, String descriptors & wire vs HIDAPI diff.
    Descriptors(UsbTargetArgs),
    /// Inspect USB endpoint addresses, directions, transfer types, max packet sizes, and polling intervals.
    Endpoints(UsbTargetArgs),
    /// Perform a direct WinUSB interface probe (exact-length EP0 control transfers and optional pipe I/O).
    WinusbProbe(UsbWinUsbProbeArgs),
}

#[derive(Debug, Args)]
pub struct UsbWinUsbProbeArgs {
    /// Target hexadecimal Vendor ID (e.g., 0600).
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: u16,

    /// Target hexadecimal Product ID (e.g., 036C).
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: u16,

    /// Optional USB composite interface number (MI_xx, e.g. 3 or 4).
    #[arg(long)]
    pub mi: Option<u8>,

    /// Optional custom WinUSB DeviceInterfaceGUID (defaults to GUID_DEVINTERFACE_USB_DEVICE).
    #[arg(long)]
    pub interface_guid: Option<String>,

    /// Optional explicit Win32 device interface path (overrides SetupAPI lookup).
    #[arg(long)]
    pub device_path: Option<String>,

    /// Repeatable HID GET_REPORT spec: `<report_type>:<report_id_hex>:<length>` (e.g. `1:BC:16` or `1:FD:32`).
    #[arg(long = "get-report")]
    pub get_reports: Vec<String>,

    /// Also issue raw `GET_DESCRIPTOR(HID_REPORT 0x22)` for this interface with the given byte length.
    #[arg(long)]
    pub get_hid_descriptor_len: Option<u16>,

    /// Optional hexadecimal OUT pipe ID (e.g. 04) for an explicit evidence-based write test.
    #[arg(long, value_parser = parse_hex_byte)]
    pub write_pipe: Option<u8>,

    /// Hexadecimal payload bytes for `--write-pipe` (e.g. "FE DC BA ...").
    #[arg(long)]
    pub write_hex: Option<String>,

    /// Explicit safety opt-in required whenever `--write-pipe` is used (defaults to strictly read-only).
    #[arg(long)]
    pub allow_write: bool,

    /// Optional hexadecimal IN pipe ID (e.g. 84 or 82) to read with timeout.
    #[arg(long, value_parser = parse_hex_byte)]
    pub read_pipe: Option<u8>,

    /// Read buffer length in bytes for `--read-pipe` (1..=65536, default 64).
    #[arg(long, default_value_t = 64, value_parser = parse_winusb_read_len)]
    pub read_len: usize,

    /// Transfer timeout in milliseconds (1..=60000, default 1000).
    #[arg(long, default_value_t = 1000, value_parser = parse_winusb_timeout_ms)]
    pub timeout_ms: u64,

    /// Emit machine-readable JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct UsbListArgs {
    /// Optional hexadecimal Vendor ID filter.
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: Option<u16>,

    /// Optional hexadecimal Product ID filter.
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: Option<u16>,

    /// Emit machine-readable JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct UsbTargetArgs {
    /// Target hexadecimal Vendor ID (e.g., 0600).
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: u16,

    /// Target hexadecimal Product ID (e.g., 036C).
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: u16,

    /// Emit machine-readable JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Subcommand)]
pub enum HidAction {
    /// List HID interfaces with Usage Page, Usage, and report byte lengths.
    List(HidListArgs),
    /// Read and parse HID report descriptors (distinguishing HIDAPI-reconstructed vs raw USB).
    Descriptor(HidDescriptorArgs),
    /// Passively monitor HID input traffic and perform read-only report probes.
    Monitor(HidMonitorArgs),
}

#[derive(Debug, Args)]
pub struct HidListArgs {
    /// Filter by hexadecimal Vendor ID.
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: Option<u16>,

    /// Filter by hexadecimal Product ID.
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: Option<u16>,

    /// Emit machine-readable JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct HidDescriptorArgs {
    /// Hexadecimal Vendor ID (e.g., 0600).
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: Option<u16>,

    /// Hexadecimal Product ID (e.g., 036C).
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: Option<u16>,

    /// Emit machine-readable JSON output to stdout.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct HidMonitorArgs {
    /// Hexadecimal Vendor ID (e.g., 0600).
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: u16,

    /// Hexadecimal Product ID (e.g., 036C).
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: u16,

    /// Duration in seconds to passively listen on each matching HID interface (1..=3600).
    #[arg(long, default_value_t = 10, value_parser = parse_monitor_seconds)]
    pub seconds: u64,

    /// Skip read-only GetInputReport / GetFeatureReport probes before passive listening.
    #[arg(long)]
    pub no_probe: bool,

    /// Emit machine-readable JSON output to stdout.
    #[arg(long)]
    pub json: bool,

    /// Write captured monitor session JSON to a file.
    #[arg(long)]
    pub output: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub enum DiagnosticsAction {
    /// Export full read-only hardware & HID diagnostics as structured JSON.
    Export(DiagnosticsExportArgs),
}

#[derive(Debug, Args)]
pub struct DiagnosticsExportArgs {
    /// Target hexadecimal Vendor ID (e.g., 0600).
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: Option<u16>,

    /// Target hexadecimal Product ID (e.g., 036C).
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: Option<u16>,

    /// Passive listen duration in seconds for matching HID interfaces (0..=300).
    #[arg(long, default_value_t = 2, value_parser = parse_export_seconds)]
    pub seconds: u64,

    /// Optional file path to write the exported JSON (prints to stdout when omitted).
    #[arg(long)]
    pub output: Option<PathBuf>,
}

#[derive(Debug, Subcommand)]
pub enum ResearchAction {
    /// Check installed USB capture & dissection tools (Wireshark, TShark, USBPcap).
    Tools {
        #[arg(long)]
        json: bool,
    },
    /// Analyze a saved ResearchSession JSON file (headers, constant/variable bytes, CRC candidates, correlation).
    Analyze(ResearchAnalyzeArgs),
    /// Compare two ResearchSession JSON files (baseline vs target) to detect changed bytes & bitmasks.
    Compare(ResearchCompareArgs),
    /// Import USBPcap .pcap/.pcapng traffic filtered strictly to a target USB device via TShark.
    ImportPcap(ResearchImportPcapArgs),
    /// Execute a controlled, strictly read-only HID probe profile and analyze responses.
    Probe(ResearchProbeArgs),
}

#[derive(Debug, Args)]
pub struct ResearchAnalyzeArgs {
    /// Path to a saved ResearchSession JSON file.
    #[arg(long)]
    pub input: PathBuf,

    /// Maximum request-response correlation window in milliseconds.
    #[arg(long, default_value_t = 500)]
    pub max_corr_ms: u64,

    /// Optional file path to export timestamped hexadecimal packet dump.
    #[arg(long)]
    pub export_hex: Option<PathBuf>,

    /// Optional file path to export SYSC framed binary packet dump.
    #[arg(long)]
    pub export_bin: Option<PathBuf>,

    /// Emit machine-readable JSON analysis output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ResearchCompareArgs {
    /// Baseline ResearchSession JSON file.
    #[arg(long)]
    pub baseline: PathBuf,

    /// Target ResearchSession JSON file to compare against baseline.
    #[arg(long)]
    pub target: PathBuf,

    /// Emit machine-readable JSON diff output.
    #[arg(long)]
    pub json: bool,
}

#[derive(Debug, Args)]
pub struct ResearchImportPcapArgs {
    /// Path to USBPcap .pcap or .pcapng capture file.
    #[arg(long)]
    pub input: PathBuf,

    /// Target USB device address (from `system-core usb list`) to isolate target traffic.
    #[arg(long)]
    pub device_address: Option<u16>,

    /// Optional USB bus ID filter.
    #[arg(long)]
    pub bus_id: Option<u16>,

    /// Optional VID metadata tag.
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: Option<u16>,

    /// Optional PID metadata tag.
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: Option<u16>,

    /// Optional output path to save imported ResearchSession JSON.
    #[arg(long)]
    pub output: Option<PathBuf>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ProbeProfileArg {
    ReadonlyHidReports,
}

impl ProbeProfileArg {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadonlyHidReports => "readonly-hid-reports",
        }
    }
}

#[derive(Debug, Args)]
pub struct ResearchProbeArgs {
    /// Target hexadecimal Vendor ID (e.g., 0600).
    #[arg(long, value_parser = parse_hex_id)]
    pub vid: u16,

    /// Target hexadecimal Product ID (e.g., 036C).
    #[arg(long, value_parser = parse_hex_id)]
    pub pid: u16,

    /// Optional composite USB/HID interface number (e.g., 3 or 4) to narrow probing to one interface.
    #[arg(long)]
    pub interface: Option<u8>,

    /// Controlled strictly read-only probe profile.
    #[arg(long, value_enum, default_value_t = ProbeProfileArg::ReadonlyHidReports)]
    pub profile: ProbeProfileArg,

    /// Number of repeated read-only sampling passes (1..=20).
    #[arg(long, default_value_t = 3, value_parser = parse_probe_samples)]
    pub samples: u32,

    /// Delay between repeated sampling passes in milliseconds (0..=5000).
    #[arg(long, default_value_t = 250, value_parser = parse_probe_interval_ms)]
    pub interval_ms: u64,

    /// Optional path to write the first captured ResearchSession JSON for later comparison/analysis.
    #[arg(long)]
    pub output: Option<PathBuf>,

    /// Emit machine-readable JSON output.
    #[arg(long)]
    pub json: bool,
}

pub fn parse_hex_id(input: &str) -> Result<u16, String> {
    VidPid::parse_hex_u16(input).map_err(|e| e.to_string())
}

pub fn parse_hex_byte(input: &str) -> Result<u8, String> {
    let trimmed = input
        .trim()
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    u8::from_str_radix(trimmed, 16)
        .map_err(|_| format!("Invalid hexadecimal byte '{input}': expected 00..FF"))
}

fn parse_monitor_seconds(input: &str) -> Result<u64, String> {
    let val: u64 = input
        .parse()
        .map_err(|_| format!("Invalid duration '{input}': expected integer seconds"))?;
    if val == 0 || val > 3600 {
        return Err("Monitor duration must be between 1 and 3600 seconds".to_string());
    }
    Ok(val)
}

fn parse_export_seconds(input: &str) -> Result<u64, String> {
    let val: u64 = input
        .parse()
        .map_err(|_| format!("Invalid duration '{input}': expected integer seconds"))?;
    if val > 300 {
        return Err(
            "Diagnostic export listen duration must be between 0 and 300 seconds".to_string(),
        );
    }
    Ok(val)
}

fn parse_probe_samples(input: &str) -> Result<u32, String> {
    let val: u32 = input
        .parse()
        .map_err(|_| format!("Invalid sample count '{input}': expected integer"))?;
    if val == 0 || val > 20 {
        return Err("Probe samples must be between 1 and 20".to_string());
    }
    Ok(val)
}

fn parse_probe_interval_ms(input: &str) -> Result<u64, String> {
    let val: u64 = input
        .parse()
        .map_err(|_| format!("Invalid interval '{input}': expected integer milliseconds"))?;
    if val > 5000 {
        return Err("Probe interval must be between 0 and 5000 ms".to_string());
    }
    Ok(val)
}

fn parse_winusb_read_len(input: &str) -> Result<usize, String> {
    let val: usize = input
        .parse()
        .map_err(|_| format!("Invalid read length '{input}': expected integer bytes"))?;
    if val == 0 || val > 65536 {
        return Err("WinUSB read length must be between 1 and 65536 bytes".to_string());
    }
    Ok(val)
}

fn parse_winusb_timeout_ms(input: &str) -> Result<u64, String> {
    let val: u64 = input
        .parse()
        .map_err(|_| format!("Invalid timeout '{input}': expected integer milliseconds"))?;
    if val == 0 || val > 60000 {
        return Err("WinUSB timeout must be between 1 and 60000 ms".to_string());
    }
    Ok(val)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_required_phase1_cli_commands() {
        let cases: &[&[&str]] = &[
            &["system-core", "devices", "list"],
            &["system-core", "devices", "list", "--json"],
            &[
                "system-core",
                "devices",
                "inspect",
                "--vid",
                "0600",
                "--pid",
                "036C",
            ],
            &["system-core", "hid", "list"],
            &[
                "system-core",
                "hid",
                "descriptor",
                "--vid",
                "0600",
                "--pid",
                "036C",
            ],
            &[
                "system-core",
                "hid",
                "monitor",
                "--vid",
                "0600",
                "--pid",
                "036C",
                "--seconds",
                "10",
            ],
            &[
                "system-core",
                "diagnostics",
                "export",
                "--vid",
                "0600",
                "--pid",
                "036C",
            ],
        ];

        for args in cases {
            let parsed = Cli::try_parse_from(*args);
            assert!(
                parsed.is_ok(),
                "Failed to parse {:?}: {:?}",
                args,
                parsed.err()
            );
        }
    }

    #[test]
    fn parses_all_phase2_usb_and_research_cli_commands() {
        let cases: &[&[&str]] = &[
            &["system-core", "usb", "list"],
            &["system-core", "usb", "list", "--json"],
            &[
                "system-core",
                "usb",
                "descriptors",
                "--vid",
                "0600",
                "--pid",
                "036C",
            ],
            &[
                "system-core",
                "usb",
                "endpoints",
                "--vid",
                "0600",
                "--pid",
                "036C",
            ],
            &[
                "system-core",
                "usb",
                "winusb-probe",
                "--vid",
                "0600",
                "--pid",
                "036C",
                "--mi",
                "4",
                "--get-report",
                "1:BC:16",
                "--get-report",
                "1:FD:32",
                "--read-pipe",
                "82",
            ],
            &["system-core", "research", "tools"],
            &[
                "system-core",
                "research",
                "analyze",
                "--input",
                "session.json",
            ],
            &[
                "system-core",
                "research",
                "compare",
                "--baseline",
                "a.json",
                "--target",
                "b.json",
            ],
            &[
                "system-core",
                "research",
                "import-pcap",
                "--input",
                "cap.pcapng",
                "--device-address",
                "7",
            ],
            &[
                "system-core",
                "research",
                "probe",
                "--vid",
                "0600",
                "--pid",
                "036C",
                "--profile",
                "readonly-hid-reports",
                "--interface",
                "4",
                "--samples",
                "3",
            ],
        ];

        for args in cases {
            let parsed = Cli::try_parse_from(*args);
            assert!(
                parsed.is_ok(),
                "Failed to parse Phase 2 CLI {:?}: {:?}",
                args,
                parsed.err()
            );
        }
    }

    #[test]
    fn rejects_invalid_hex_ids_and_out_of_range_seconds() {
        assert!(
            Cli::try_parse_from([
                "system-core",
                "devices",
                "inspect",
                "--vid",
                "GGGG",
                "--pid",
                "036C"
            ])
            .is_err()
        );

        assert!(
            Cli::try_parse_from([
                "system-core",
                "hid",
                "monitor",
                "--vid",
                "0600",
                "--pid",
                "036C",
                "--seconds",
                "0"
            ])
            .is_err()
        );

        assert!(
            Cli::try_parse_from([
                "system-core",
                "research",
                "probe",
                "--vid",
                "0600",
                "--pid",
                "036C",
                "--samples",
                "99"
            ])
            .is_err()
        );

        assert!(
            Cli::try_parse_from([
                "system-core",
                "research",
                "probe",
                "--vid",
                "0600",
                "--pid",
                "036C",
                "--interval-ms",
                "9000"
            ])
            .is_err()
        );

        assert!(
            Cli::try_parse_from([
                "system-core",
                "usb",
                "winusb-probe",
                "--vid",
                "0600",
                "--pid",
                "036C",
                "--timeout-ms",
                "0"
            ])
            .is_err()
        );

        assert!(
            Cli::try_parse_from([
                "system-core",
                "usb",
                "winusb-probe",
                "--vid",
                "0600",
                "--pid",
                "036C",
                "--read-len",
                "0"
            ])
            .is_err()
        );

        let cli = Cli::try_parse_from([
            "system-core",
            "devices",
            "inspect",
            "--vid",
            "0x0600",
            "--pid",
            "0x036c",
        ])
        .unwrap();
        match cli.command {
            Commands::Devices {
                action: DevicesAction::Inspect(args),
            } => {
                assert_eq!(args.vid, 0x0600);
                assert_eq!(args.pid, 0x036C);
            }
            _ => panic!("Unexpected command variant"),
        }
    }
}
