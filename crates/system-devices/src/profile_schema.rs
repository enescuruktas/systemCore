use serde::{Deserialize, Serialize};
use system_core::{
    DeviceCategory, InterfaceKind, PhysicalTransport, Result, SystemCoreError,
    normalize_bluetooth_uuid,
};

pub const SUPPORTED_PROFILE_SCHEMA_VERSION: &str = "1.0.0";
pub const SUPPORTED_PROFILE_SCHEMA_VERSIONS: &[&str] = &["1.0.0", "2.0.0"];
pub const MAX_PROFILE_JSON_BYTES: usize = 65_536;
pub const MAX_PROFILE_JSON_DEPTH: usize = 16;

/// Adapters permitted for unsigned local user profiles (strictly non-privileged).
pub const UNSIGNED_SAFE_ADAPTER_IDS: &[&str] = &[
    "standard.ble_keyboard",
    "standard.bt_classic_keyboard",
    "readonly.metadata",
    "readonly.generic",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandardReadKind {
    BleBatteryBas,
    BleDeviceInfoDis,
    HidMetadata,
    PnpBattery,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileMatchRules {
    #[serde(default)]
    pub vid: Option<u16>,
    #[serde(default)]
    pub pid: Option<u16>,
    #[serde(default)]
    pub required_hid_usage_page: Option<u16>,
    #[serde(default)]
    pub required_hid_usage: Option<u16>,
    #[serde(default)]
    pub required_hid_feature_len: Option<u16>,
    #[serde(default)]
    pub required_hid_input_len: Option<u16>,
    #[serde(default)]
    pub required_hid_output_len: Option<u16>,
    #[serde(default)]
    pub required_hid_report_ids: Vec<u8>,
    #[serde(default)]
    pub required_hardware_revision: Option<String>,
    #[serde(default)]
    pub receiver_slot_required: bool,
    #[serde(default)]
    pub required_gatt_services: Vec<String>,
    #[serde(default)]
    pub optional_gatt_services: Vec<String>,
    #[serde(default)]
    pub name_hints: Vec<String>,
    #[serde(default)]
    pub require_keyboard_category: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileExclusion {
    #[serde(default)]
    pub vid: Option<u16>,
    #[serde(default)]
    pub pid: Option<u16>,
    #[serde(default)]
    pub transport: Option<PhysicalTransport>,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileLimits {
    pub allow_vendor_writes: bool,
    pub max_payload_bytes: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileUiHints {
    pub summary: String,
    #[serde(default)]
    pub badge_label: Option<String>,
}

/// Versioned declarative JSON device profile.
///
/// Unsigned local profiles are strictly restricted to presentation, layout,
/// and standard read-only operations. They can NEVER declare raw commands,
/// executable code, or vendor write permissions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtocolProfile {
    pub schema_version: String,
    pub profile_id: String,
    pub version: String,
    pub display_name: String,
    pub category: DeviceCategory,
    pub adapter_id: String,
    #[serde(skip)]
    pub trusted_builtin: bool,
    pub transport: PhysicalTransport,
    pub required_interfaces: Vec<InterfaceKind>,
    pub match_rules: ProfileMatchRules,
    pub exclusions: Vec<ProfileExclusion>,
    #[serde(default)]
    pub layout_ref: Option<String>,
    pub standard_reads: Vec<StandardReadKind>,
    pub limits: ProfileLimits,
    pub evidence_refs: Vec<String>,
    pub ui_hints: ProfileUiHints,
}

/// Parses and strictly validates a JSON `ProtocolProfile` document.
///
/// Rejects oversized documents, excessive nesting depth, unknown fields,
/// invalid identifiers, unsupported schema versions, and privilege escalation
/// in unsigned local profiles.
pub fn parse_and_validate_profile_json(
    raw: &str,
    trust_as_builtin: bool,
) -> Result<ProtocolProfile> {
    if raw.len() > MAX_PROFILE_JSON_BYTES {
        return Err(SystemCoreError::InvalidArgument(format!(
            "Profile JSON exceeds maximum size of {MAX_PROFILE_JSON_BYTES} bytes"
        )));
    }
    if json_nesting_depth(raw) > MAX_PROFILE_JSON_DEPTH {
        return Err(SystemCoreError::InvalidArgument(format!(
            "Profile JSON exceeds maximum nesting depth of {MAX_PROFILE_JSON_DEPTH}"
        )));
    }

    let mut profile: ProtocolProfile = serde_json::from_str(raw).map_err(|e| {
        SystemCoreError::ProtocolError(format!("Invalid ProtocolProfile JSON: {e}"))
    })?;

    profile.trusted_builtin = trust_as_builtin;
    validate_profile(&profile, trust_as_builtin)?;

    // Canonicalize GATT service UUIDs for deterministic matching.
    for uuid in &mut profile.match_rules.required_gatt_services {
        *uuid = normalize_bluetooth_uuid(uuid);
    }
    for uuid in &mut profile.match_rules.optional_gatt_services {
        *uuid = normalize_bluetooth_uuid(uuid);
    }

    Ok(profile)
}

pub fn validate_profile(profile: &ProtocolProfile, trust_as_builtin: bool) -> Result<()> {
    if !SUPPORTED_PROFILE_SCHEMA_VERSIONS.contains(&profile.schema_version.as_str()) {
        return Err(SystemCoreError::InvalidArgument(format!(
            "Unsupported profile schema_version '{}'; expected one of {:?}",
            profile.schema_version, SUPPORTED_PROFILE_SCHEMA_VERSIONS
        )));
    }
    if profile.limits.allow_vendor_writes
        && (profile.match_rules.vid.is_some() ^ profile.match_rules.pid.is_some())
        && profile.match_rules.required_hid_usage_page.is_none()
    {
        return Err(SystemCoreError::InvalidArgument(
            "Write-capable profile cannot specify half of a VID:PID pair without HID usage evidence"
                .to_string(),
        ));
    }
    validate_identifier("profile_id", &profile.profile_id)?;
    validate_identifier("adapter_id", &profile.adapter_id)?;

    if profile.display_name.trim().is_empty()
        || profile.display_name.len() > 96
        || profile.display_name.chars().any(char::is_control)
    {
        return Err(SystemCoreError::InvalidArgument(
            "Invalid profile display_name".to_string(),
        ));
    }

    if profile.transport == PhysicalTransport::Unknown {
        return Err(SystemCoreError::InvalidArgument(
            "Profile transport cannot be 'unknown'".to_string(),
        ));
    }

    if profile.required_interfaces.len() > 8
        || profile.match_rules.required_gatt_services.len() > 16
        || profile.match_rules.optional_gatt_services.len() > 16
        || profile.match_rules.name_hints.len() > 16
        || profile.exclusions.len() > 16
        || profile.standard_reads.len() > 16
        || profile.evidence_refs.len() > 16
    {
        return Err(SystemCoreError::InvalidArgument(
            "Profile array field exceeds allowed bounds".to_string(),
        ));
    }

    if let Some(layout) = &profile.layout_ref {
        validate_identifier("layout_ref", layout)?;
    }

    if !trust_as_builtin {
        if profile.limits.allow_vendor_writes || profile.limits.max_payload_bytes > 0 {
            return Err(SystemCoreError::AccessDenied(
                "Unsigned local profiles cannot enable vendor writes or raw payload transfers"
                    .to_string(),
            ));
        }
        if !UNSIGNED_SAFE_ADAPTER_IDS.contains(&profile.adapter_id.as_str()) {
            return Err(SystemCoreError::AccessDenied(format!(
                "Unsigned local profile adapter_id '{}' is not in the allowlisted read-only set",
                profile.adapter_id
            )));
        }
    }

    Ok(())
}

fn validate_identifier(field: &str, value: &str) -> Result<()> {
    if value.len() < 3
        || value.len() > 64
        || value.contains("..")
        || !value.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
    {
        return Err(SystemCoreError::InvalidArgument(format!(
            "Invalid {field} '{value}': must be 3..64 chars of [a-z0-9._-]"
        )));
    }
    Ok(())
}

fn json_nesting_depth(raw: &str) -> usize {
    let mut depth = 0usize;
    let mut max_depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;

    for b in raw.bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                if depth > max_depth {
                    max_depth = depth;
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
    }
    max_depth
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_fields_and_oversized_or_deep_profiles() {
        let base = include_str!("../../../profiles/builtin/generic_ble_keyboard_bas.json");
        assert!(parse_and_validate_profile_json(base, true).is_ok());

        let with_unknown = base.replace(
            "\"layout_ref\": null,",
            "\"layout_ref\": null,\n  \"raw_script\": \"evil\",",
        );
        assert!(parse_and_validate_profile_json(&with_unknown, false).is_err());

        let deep = format!("{}{}", "[".repeat(20), "]".repeat(20));
        assert!(parse_and_validate_profile_json(&deep, false).is_err());

        let oversized = " ".repeat(MAX_PROFILE_JSON_BYTES + 1);
        assert!(parse_and_validate_profile_json(&oversized, false).is_err());
    }

    #[test]
    fn rejects_unsigned_profile_attempting_vendor_write_privilege_escalation() {
        let wired = include_str!("../../../profiles/builtin/aula_f87_pro_wired.json");
        assert!(parse_and_validate_profile_json(wired, true).is_ok());
        assert!(parse_and_validate_profile_json(wired, false).is_err());
    }
}
