use crate::error::{AulaError, AulaResult};
use crate::layout::valid_key_ids;
use crate::model::{
    AccessMode, AulaCapabilityId, KeyLayer, KeymapConfig, LightingConfig, MacroDefinition,
    MacroRepeatMode, MacroStep, PerKeyColorEntry, PowerConfig, ReactiveStreamMode, SideLightConfig,
    StateOrigin,
};
use crate::protocol::TransferStep;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Typed high-level hardware and controller commands.
///
/// Raw HID packets are intentionally never accepted through UI or public commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
pub enum AulaCommand {
    RefreshDevice,
    ReadHardwareState,
    ReadFirmwareInfo,
    ReadBattery,
    PreviewLighting(LightingConfig),
    CommitLighting(LightingConfig),
    SetSideLight(SideLightConfig),
    PreviewPerKey(Vec<PerKeyColorEntry>),
    CommitPerKey(Vec<PerKeyColorEntry>),
    ApplyKeymap(KeymapConfig),
    ApplyMacro(MacroDefinition),
    SetPowerConfig(PowerConfig),
    SetDebounce(u8),
    SetSleepTimer(u8),
    SetPollingRate(u16),
    SetReactiveMode(ReactiveStreamMode),
    CreateVerifiedBackup,
    RestoreVerifiedBackup { backup_id: String },
}

/// Command invocation wrapper enforcing dry-run and persistent flash confirmation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandRequest {
    pub command: AulaCommand,
    pub dry_run: bool,
    pub confirm_persistent_write: bool,
}

/// Structured command execution result returned to callers and Tauri UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandOutcome {
    pub executed: bool,
    pub dry_run: bool,
    pub state_origin: StateOrigin,
    pub message: String,
    pub planned_transfers: Vec<TransferStep>,
    pub flash_write_skipped_unchanged: bool,
}

impl AulaCommand {
    pub fn name(&self) -> &'static str {
        match self {
            Self::RefreshDevice => "refresh_device",
            Self::ReadHardwareState => "read_hardware_state",
            Self::ReadFirmwareInfo => "read_firmware_info",
            Self::ReadBattery => "read_battery",
            Self::PreviewLighting(_) => "preview_lighting",
            Self::CommitLighting(_) => "commit_lighting",
            Self::SetSideLight(_) => "set_side_light",
            Self::PreviewPerKey(_) => "preview_per_key",
            Self::CommitPerKey(_) => "commit_per_key",
            Self::ApplyKeymap(_) => "apply_keymap",
            Self::ApplyMacro(_) => "apply_macro",
            Self::SetPowerConfig(_) => "set_power_config",
            Self::SetDebounce(_) => "set_debounce",
            Self::SetSleepTimer(_) => "set_sleep_timer",
            Self::SetPollingRate(_) => "set_polling_rate",
            Self::SetReactiveMode(_) => "set_reactive_mode",
            Self::CreateVerifiedBackup => "create_verified_backup",
            Self::RestoreVerifiedBackup { .. } => "restore_verified_backup",
        }
    }

    pub fn access_mode(&self) -> AccessMode {
        match self {
            Self::RefreshDevice
            | Self::ReadHardwareState
            | Self::ReadFirmwareInfo
            | Self::ReadBattery
            | Self::SetReactiveMode(ReactiveStreamMode::Off)
            | Self::CreateVerifiedBackup => AccessMode::ReadOnly,
            Self::PreviewPerKey(_)
            | Self::SetReactiveMode(ReactiveStreamMode::Music | ReactiveStreamMode::Telemetry) => {
                AccessMode::VolatileWrite
            }
            Self::PreviewLighting(_)
            | Self::CommitLighting(_)
            | Self::SetSideLight(_)
            | Self::CommitPerKey(_)
            | Self::ApplyKeymap(_)
            | Self::ApplyMacro(_)
            | Self::SetPowerConfig(_)
            | Self::SetDebounce(_)
            | Self::SetSleepTimer(_)
            | Self::SetPollingRate(_)
            | Self::RestoreVerifiedBackup { .. } => AccessMode::PersistentWrite,
        }
    }

    pub fn required_capability(&self) -> AulaCapabilityId {
        match self {
            Self::RefreshDevice | Self::ReadHardwareState => AulaCapabilityId::DeviceDiscovery,
            Self::ReadFirmwareInfo => AulaCapabilityId::FirmwareRead,
            Self::ReadBattery => AulaCapabilityId::BatteryRead,
            Self::PreviewLighting(_) | Self::CommitLighting(_) => AulaCapabilityId::RgbEffects,
            Self::SetSideLight(_) => AulaCapabilityId::SideLighting,
            Self::PreviewPerKey(_) | Self::CommitPerKey(_) => AulaCapabilityId::PerKeyRgb,
            Self::ApplyKeymap(cfg) => {
                if cfg.bindings.iter().any(|b| b.layer == KeyLayer::Fn) {
                    AulaCapabilityId::FnLayerRemap
                } else {
                    AulaCapabilityId::KeyRemapping
                }
            }
            Self::ApplyMacro(_) => AulaCapabilityId::Macros,
            Self::SetPowerConfig(_) => AulaCapabilityId::PowerManagement,
            Self::SetDebounce(_) => AulaCapabilityId::DebounceConfig,
            Self::SetSleepTimer(_) => AulaCapabilityId::SleepTimer,
            Self::SetPollingRate(_) => AulaCapabilityId::PollingRateWrite,
            Self::SetReactiveMode(ReactiveStreamMode::Off) => AulaCapabilityId::DeviceDiscovery,
            Self::SetReactiveMode(ReactiveStreamMode::Music) => {
                AulaCapabilityId::MusicReactiveLighting
            }
            Self::SetReactiveMode(ReactiveStreamMode::Telemetry) => {
                AulaCapabilityId::TelemetryReactiveLighting
            }
            Self::CreateVerifiedBackup | Self::RestoreVerifiedBackup { .. } => {
                AulaCapabilityId::VerifiedHardwareBackup
            }
        }
    }

    pub fn required_capabilities(&self) -> Vec<AulaCapabilityId> {
        match self {
            Self::ApplyKeymap(cfg) => {
                let mut caps = Vec::new();
                if cfg.bindings.is_empty() || cfg.bindings.iter().any(|b| b.layer == KeyLayer::Base)
                {
                    caps.push(AulaCapabilityId::KeyRemapping);
                }
                if cfg.bindings.iter().any(|b| b.layer == KeyLayer::Fn) {
                    caps.push(AulaCapabilityId::FnLayerRemap);
                }
                caps
            }
            _ => vec![self.required_capability()],
        }
    }
}

/// Validates command arguments, bounds, and physical key references before transport access.
pub fn validate_command(command: &AulaCommand) -> AulaResult<()> {
    match command {
        AulaCommand::RefreshDevice
        | AulaCommand::ReadHardwareState
        | AulaCommand::ReadFirmwareInfo
        | AulaCommand::ReadBattery
        | AulaCommand::SetReactiveMode(_)
        | AulaCommand::CreateVerifiedBackup => Ok(()),
        AulaCommand::RestoreVerifiedBackup { backup_id } => {
            if backup_id.trim().is_empty() {
                return Err(AulaError::ValidationError(
                    "Backup ID cannot be empty".to_string(),
                ));
            }
            Ok(())
        }
        AulaCommand::PreviewLighting(cfg) | AulaCommand::CommitLighting(cfg) => {
            if cfg.brightness > 4 {
                return Err(AulaError::ValidationError(format!(
                    "Lighting brightness {} out of range 0..=4",
                    cfg.brightness
                )));
            }
            if cfg.speed > 4 {
                return Err(AulaError::ValidationError(format!(
                    "Lighting speed {} out of range 0..=4",
                    cfg.speed
                )));
            }
            let _ = crate::protocol::effect_to_hw_id(cfg.effect)?;
            Ok(())
        }
        AulaCommand::SetSideLight(cfg) => {
            if cfg.brightness > 4 {
                return Err(AulaError::ValidationError(format!(
                    "Side lighting brightness {} out of range 0..=4",
                    cfg.brightness
                )));
            }
            if cfg.speed > 4 {
                return Err(AulaError::ValidationError(format!(
                    "Side lighting speed {} out of range 0..=4",
                    cfg.speed
                )));
            }
            Ok(())
        }
        AulaCommand::PreviewPerKey(entries) | AulaCommand::CommitPerKey(entries) => {
            if entries.len() > 87 {
                return Err(AulaError::ValidationError(format!(
                    "Per-key color list has {} entries (max 87 for TKL)",
                    entries.len()
                )));
            }
            let valid_keys = valid_key_ids();
            let mut seen = HashSet::new();
            for entry in entries {
                if !valid_keys.contains(&entry.key_id) {
                    return Err(AulaError::ValidationError(format!(
                        "Unknown physical key ID '{}'",
                        entry.key_id
                    )));
                }
                if !seen.insert(entry.key_id.as_str()) {
                    return Err(AulaError::ValidationError(format!(
                        "Duplicate per-key color entry for '{}'",
                        entry.key_id
                    )));
                }
            }
            Ok(())
        }
        AulaCommand::ApplyKeymap(cfg) => {
            if cfg.bindings.len() > 87 * 2 {
                return Err(AulaError::ValidationError(format!(
                    "Keymap binding count {} exceeds 174 (87 Base + 87 Fn)",
                    cfg.bindings.len()
                )));
            }
            let valid_keys = valid_key_ids();
            let mut seen = HashSet::new();
            for binding in &cfg.bindings {
                if !valid_keys.contains(&binding.key_id) {
                    return Err(AulaError::ValidationError(format!(
                        "Unknown key ID '{}' in keymap",
                        binding.key_id
                    )));
                }
                if binding.key_id == "fn" {
                    return Err(AulaError::ValidationError(
                        "Physical 'fn' key cannot be remapped or disabled safely".to_string(),
                    ));
                }
                if !seen.insert((binding.layer, binding.key_id.as_str())) {
                    return Err(AulaError::ValidationError(format!(
                        "Duplicate keymap entry for ({:?}, '{}')",
                        binding.layer, binding.key_id
                    )));
                }
            }
            Ok(())
        }
        AulaCommand::ApplyMacro(mac) => {
            if mac.id.trim().is_empty() || mac.name.trim().is_empty() {
                return Err(AulaError::ValidationError(
                    "Macro id and name cannot be empty".to_string(),
                ));
            }
            if mac.steps.is_empty() || mac.steps.len() > 64 {
                return Err(AulaError::ValidationError(format!(
                    "Macro must contain 1..=64 steps (got {})",
                    mac.steps.len()
                )));
            }
            if let MacroRepeatMode::Count(n) = mac.repeat_mode
                && (n == 0 || n > 100)
            {
                return Err(AulaError::ValidationError(format!(
                    "Macro repeat count {n} out of range 1..=100"
                )));
            }
            for step in &mac.steps {
                if let MacroStep::DelayMs { ms } = step
                    && (*ms == 0 || *ms > 60_000)
                {
                    return Err(AulaError::ValidationError(format!(
                        "Macro delay {ms} ms out of range 1..=60000 ms"
                    )));
                }
            }
            let _ = crate::protocol::encode_macro_blob(mac)?;
            Ok(())
        }
        AulaCommand::SetPowerConfig(cfg) => {
            if !(1..=5).contains(&cfg.debounce_ms) {
                return Err(AulaError::ValidationError(format!(
                    "Debounce {} ms out of range 1..=5 ms",
                    cfg.debounce_ms
                )));
            }
            if !crate::protocol::SUPPORTED_SLEEP_MINUTES.contains(&cfg.sleep_timer_minutes) {
                return Err(AulaError::ValidationError(format!(
                    "Sleep timer {} minutes unsupported (supported: {:?})",
                    cfg.sleep_timer_minutes,
                    crate::protocol::SUPPORTED_SLEEP_MINUTES
                )));
            }
            if cfg.led_off_minutes > 60 {
                return Err(AulaError::ValidationError(format!(
                    "LED off timer {} minutes out of range 0..=60",
                    cfg.led_off_minutes
                )));
            }
            Ok(())
        }
        AulaCommand::SetDebounce(ms) => {
            if !(1..=5).contains(ms) {
                return Err(AulaError::ValidationError(format!(
                    "Debounce stage {ms} out of range 1..=5"
                )));
            }
            Ok(())
        }
        AulaCommand::SetSleepTimer(minutes) => {
            if !crate::protocol::SUPPORTED_SLEEP_MINUTES.contains(minutes) {
                return Err(AulaError::ValidationError(format!(
                    "Sleep timer {minutes} minutes unsupported (supported: {:?})",
                    crate::protocol::SUPPORTED_SLEEP_MINUTES
                )));
            }
            Ok(())
        }
        AulaCommand::SetPollingRate(hz) => {
            if *hz != 1000 {
                return Err(AulaError::ValidationError(format!(
                    "Polling rate {hz} Hz is invalid for standard F87/F87 Pro (fixed 1000 Hz)"
                )));
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{KeyAction, KeyBinding, LightingDirection, LightingEffect, RgbColor};

    #[test]
    fn rejects_out_of_range_lighting_debounce_sleep_and_fn_remap() {
        assert!(
            validate_command(&AulaCommand::PreviewLighting(LightingConfig {
                brightness: 5,
                ..Default::default()
            }))
            .is_err()
        );
        assert!(
            validate_command(&AulaCommand::SetPowerConfig(PowerConfig {
                debounce_ms: 0,
                sleep_timer_minutes: 5,
                led_off_minutes: 5,
            }))
            .is_err()
        );
        assert!(
            validate_command(&AulaCommand::SetPowerConfig(PowerConfig {
                debounce_ms: 3,
                sleep_timer_minutes: 61,
                led_off_minutes: 5,
            }))
            .is_err()
        );
        assert!(
            validate_command(&AulaCommand::ApplyKeymap(KeymapConfig {
                bindings: vec![KeyBinding {
                    key_id: "fn".to_string(),
                    layer: KeyLayer::Base,
                    action: KeyAction::Disabled,
                }],
            }))
            .is_err()
        );
        assert!(
            validate_command(&AulaCommand::PreviewPerKey(vec![PerKeyColorEntry {
                key_id: "nonexistent_key".into(),
                color: RgbColor { r: 1, g: 2, b: 3 },
            }]))
            .is_err()
        );
        assert!(
            validate_command(&AulaCommand::PreviewLighting(LightingConfig {
                effect: LightingEffect::Static,
                brightness: 4,
                speed: 0,
                direction: LightingDirection::LeftToRight,
                primary_color: RgbColor { r: 255, g: 0, b: 0 },
                rainbow_mode: false,
            }))
            .is_ok()
        );
        assert!(validate_command(&AulaCommand::SetDebounce(0)).is_err());
        assert!(validate_command(&AulaCommand::SetDebounce(6)).is_err());
        assert!(validate_command(&AulaCommand::SetDebounce(3)).is_ok());
        assert!(validate_command(&AulaCommand::SetSleepTimer(7)).is_err());
        assert!(validate_command(&AulaCommand::SetSleepTimer(61)).is_err());
        assert!(validate_command(&AulaCommand::SetSleepTimer(15)).is_ok());
        assert!(
            validate_command(&AulaCommand::CommitLighting(LightingConfig {
                effect: LightingEffect::Tornado,
                ..Default::default()
            }))
            .is_err()
        );
        assert!(
            validate_command(&AulaCommand::ApplyMacro(MacroDefinition {
                id: "bad".into(),
                name: "Bad".into(),
                repeat_mode: MacroRepeatMode::Once,
                steps: vec![MacroStep::KeyDown { hid_usage: 0x04 }],
            }))
            .is_err()
        );

        let mixed = AulaCommand::ApplyKeymap(KeymapConfig {
            bindings: vec![
                KeyBinding {
                    key_id: "a".to_string(),
                    layer: KeyLayer::Base,
                    action: KeyAction::Standard { hid_usage: 0x05 },
                },
                KeyBinding {
                    key_id: "b".to_string(),
                    layer: KeyLayer::Fn,
                    action: KeyAction::Standard { hid_usage: 0x06 },
                },
            ],
        });
        assert_eq!(
            mixed.required_capabilities(),
            vec![
                AulaCapabilityId::KeyRemapping,
                AulaCapabilityId::FnLayerRemap
            ]
        );
    }
}
