use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use system_core::{BusType, VidPid};

/// SystemCore — Windows hardware intelligence, HID diagnostics, and extensible control platform.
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

pub fn parse_hex_id(input: &str) -> Result<u16, String> {
    VidPid::parse_hex_u16(input).map_err(|e| e.to_string())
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
                "hid",
                "monitor",
                "--vid",
                "0600",
                "--pid",
                "036C",
                "--seconds",
                "9999"
            ])
            .is_err()
        );

        // Accepts 0x prefix and lowercase hex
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
