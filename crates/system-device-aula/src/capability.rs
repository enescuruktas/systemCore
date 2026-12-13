use crate::model::{
    AccessMode, AulaCapabilityEntry, AulaCapabilityId, AulaChannelInfo, AulaModelVariant,
    ConnectionMode, EvidenceTier, HardwareIdentityStatus,
};
use std::collections::BTreeSet;
use system_core::CapabilityState;

/// Evidence record binding a single capability to cross-verified AULA protocol evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerifiedCapabilityEvidence {
    pub capability: AulaCapabilityId,
    pub mode: ConnectionMode,
    pub vid_pid: &'static str,
    pub bcd_device: Option<u16>,
    pub required_variant: Option<AulaModelVariant>,
    pub evidence_fixture: &'static str,
    pub detail: &'static str,
}

/// Per-capability registry of hardware-verified AULA F87 Pro commands (`258A:010C`, USB Wired).
///
/// Every entry below was independently live-verified on the connected AULA F87 Pro
/// (`[03 00 00 00 03 66]`, `bcdDevice=0x0100`) with post-write hardware readback (for flash
/// commands) and byte-for-byte backup restoration (`2026-12-13`).
pub const HARDWARE_VERIFIED_CAPABILITIES: &[VerifiedCapabilityEvidence] = &[
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::RgbEffects,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x04-0x0A",
        detail: "Live-verified AULA F87 Pro 0x84/0x04 lighting effect & 0x8A/0x0A 7-color palette (read-modify-write, 5A A5 verified)",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::LightingParameters,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x04",
        detail: "Live-verified AULA F87 Pro per-effect brightness (0..=4), speed (0..=4), and color/multicolor nibble (direction not exposed by 128B block)",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::PerKeyRgb,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x06-perkey",
        detail: "Live-verified AULA F87 Pro planar 0x86/0x06 (384B with preserved 6B tail) & custom mode flag (readback & restore verified)",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::SideLighting,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x04-side",
        detail: "Live-verified AULA F87 Pro 128B block offsets 0x12..=0x15 side-strip mode, color, brightness, and speed (readback & restore verified)",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::KeyRemapping,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x03-layer0",
        detail: "Live-verified AULA F87 Pro Layer 0 0x83/0x03 87-key matrix RMW with Fn slot protection (readback & restore verified)",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::FnLayerRemap,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x03-layer1",
        detail: "Live-verified AULA F87 Pro Fn1 Layer 1 0x83/0x03 matrix RMW with consumer & standard bindings (readback & restore verified)",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::Macros,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x05-macros",
        detail: "Live-verified AULA F87 Pro 0x85/0x05 4096B (8x512B) UTF-16LE macro table upload & 4096B backup restore",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::DebounceConfig,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x04-debounce",
        detail: "Live-verified AULA F87 Pro switch debounce stage 1..=5 at 0x84/0x04 offset 0x03 (readback & restore verified)",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::SleepTimer,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x04-sleep",
        detail: "Live-verified AULA F87 Pro sleep timeout presets (0, 1..5, 10, 15, 20 min) at 0x84/0x04 offset 0x18 (readback & restore verified)",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::VerifiedHardwareBackup,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-backup",
        detail: "Live-verified AULA F87 Pro readback (0x82/0x84/0x8A/0x83/0x85/0x86) & allowlisted byte-for-byte restore",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::MusicReactiveLighting,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x08-music-stream",
        detail: "Live-verified volatile fixed-header 0x08 real-time RGB streaming (non-mutating on flash) paired with WASAPI render loopback",
    },
    VerifiedCapabilityEvidence {
        capability: AulaCapabilityId::TelemetryReactiveLighting,
        mode: ConnectionMode::UsbWired,
        vid_pid: "258A:010C",
        bcd_device: None,
        required_variant: Some(AulaModelVariant::F87Pro),
        evidence_fixture: "live-verified:aula-f87pro-wired-0x08-telemetry-stream",
        detail: "Live-verified volatile fixed-header 0x08 real-time RGB streaming (non-mutating on flash) paired with GetSystemTimes CPU telemetry",
    },
];

/// Target hardware context evaluated against `HARDWARE_VERIFIED_CAPABILITIES`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HardwareVerificationContext<'a> {
    pub mode: ConnectionMode,
    pub vid_pid: Option<&'a str>,
    pub bcd_device: Option<u16>,
    pub verified_variant: Option<AulaModelVariant>,
}

/// Controls whether write/read capabilities require local live hardware protocol evidence.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum VerificationPolicy {
    /// Production default: unverified vendor opcodes stay `Unknown` and blocked.
    #[default]
    StrictHardwareVerified,
    /// Deterministic test-only policy simulating verified protocol capabilities on `MockHidTransport`.
    MockTestVerified(BTreeSet<AulaCapabilityId>),
}

impl VerificationPolicy {
    pub fn verified_evidence(
        &self,
        cap: AulaCapabilityId,
        ctx: &HardwareVerificationContext<'_>,
    ) -> Option<&'static VerifiedCapabilityEvidence> {
        match self {
            Self::StrictHardwareVerified => HARDWARE_VERIFIED_CAPABILITIES.iter().find(|entry| {
                entry.capability == cap
                    && entry.mode == ctx.mode
                    && ctx
                        .vid_pid
                        .is_some_and(|vp| vp.eq_ignore_ascii_case(entry.vid_pid))
                    && entry
                        .bcd_device
                        .is_none_or(|bcd| ctx.bcd_device == Some(bcd))
                    && entry
                        .required_variant
                        .is_none_or(|v| ctx.verified_variant == Some(v))
            }),
            Self::MockTestVerified(_) => None,
        }
    }

    pub fn is_protocol_verified_for(
        &self,
        cap: AulaCapabilityId,
        ctx: &HardwareVerificationContext<'_>,
    ) -> bool {
        match self {
            Self::StrictHardwareVerified => self.verified_evidence(cap, ctx).is_some(),
            Self::MockTestVerified(set) => set.contains(&cap),
        }
    }

    pub fn is_protocol_verified(&self, cap: AulaCapabilityId) -> bool {
        match self {
            Self::StrictHardwareVerified => false,
            Self::MockTestVerified(set) => set.contains(&cap),
        }
    }
}

/// Resolves the complete capability matrix for the current connection mode, channels, and identity.
pub fn resolve_capabilities(
    mode: ConnectionMode,
    channels: &[AulaChannelInfo],
    identity: &HardwareIdentityStatus,
    policy: &VerificationPolicy,
) -> Vec<AulaCapabilityEntry> {
    resolve_capabilities_with_context(mode, channels, identity, None, None, policy)
}

/// Resolves the capability matrix using explicit device VID:PID and `bcdDevice` context.
pub fn resolve_capabilities_with_context(
    mode: ConnectionMode,
    channels: &[AulaChannelInfo],
    identity: &HardwareIdentityStatus,
    vid_pid: Option<&str>,
    bcd_device: Option<u16>,
    policy: &VerificationPolicy,
) -> Vec<AulaCapabilityEntry> {
    let verified_variant = match identity {
        HardwareIdentityStatus::Verified { variant, .. } => Some(*variant),
        HardwareIdentityStatus::UnverifiedCandidate { .. } => None,
    };
    let ctx = HardwareVerificationContext {
        mode,
        vid_pid,
        bcd_device,
        verified_variant,
    };
    let has_col05 = channels
        .iter()
        .any(|c| c.usage_page == 0xFF00 && c.feature_bytes == 6);
    let has_col06 = channels
        .iter()
        .any(|c| c.usage_page == 0xFF00 && c.feature_bytes == 520);
    let vendor_channel_access_denied = channels.iter().find_map(|c| {
        if c.usage_page == 0xFF00
            && (c.feature_bytes == 6 || c.feature_bytes == 520)
            && let CapabilityState::AccessDenied { reason } = &c.access_state
        {
            Some(reason.clone())
        } else {
            None
        }
    });

    let identity_verified = matches!(identity, HardwareIdentityStatus::Verified { .. });
    let pending_reason = match identity {
        HardwareIdentityStatus::UnverifiedCandidate { reason } => format!(
            "Hardware evidence exists for the F87 Pro (0x82 fingerprint [03 00 00 00 03 66]); enabled after the keyboard identity is read. Current status: {reason}"
        ),
        HardwareIdentityStatus::Verified { variant, .. } => format!(
            "Keyboard verified as {variant:?}; no hardware evidence exists for this feature on that model"
        ),
    };
    let is_verified_f87pro_wired =
        mode == ConnectionMode::UsbWired && verified_variant == Some(AulaModelVariant::F87Pro);

    let proto_state = |cap: AulaCapabilityId,
                       supported_detail: &str,
                       unverified_reason: &str|
     -> (CapabilityState, EvidenceTier) {
        if mode == ConnectionMode::Disconnected {
            return (
                CapabilityState::unsupported("Keyboard is disconnected"),
                EvidenceTier::Unsupported,
            );
        }
        if mode == ConnectionMode::Bluetooth {
            return (
                CapabilityState::unsupported(
                    "Vendor 520B Feature Report configuration is unavailable over Bluetooth",
                ),
                EvidenceTier::Unsupported,
            );
        }
        if mode == ConnectionMode::Rf24Ghz {
            return if policy.is_protocol_verified_for(cap, &ctx) {
                let detail = policy
                    .verified_evidence(cap, &ctx)
                    .map_or(supported_detail, |ev| ev.detail);
                (
                    CapabilityState::supported_with(detail),
                    EvidenceTier::HardwareVerified,
                )
            } else {
                (
                    CapabilityState::unknown(
                        "2.4 GHz (3554:FA09) 20-byte Output Report framing is unverified locally",
                    ),
                    EvidenceTier::CommunityReportedUnverified,
                )
            };
        }
        if let Some(reason) = &vendor_channel_access_denied {
            return (
                CapabilityState::access_denied(reason.clone()),
                EvidenceTier::RevisionUncertain,
            );
        }
        if !has_col05 || !has_col06 {
            return (
                CapabilityState::unsupported(
                    "Required MI_01 vendor Feature collections (0x05 6B / 0x06 520B) are absent",
                ),
                EvidenceTier::Unsupported,
            );
        }
        if policy.is_protocol_verified_for(cap, &ctx) {
            let detail = policy
                .verified_evidence(cap, &ctx)
                .map_or(supported_detail, |ev| ev.detail);
            return (
                CapabilityState::supported_with(detail),
                EvidenceTier::HardwareVerified,
            );
        }
        (
            CapabilityState::unknown(unverified_reason),
            EvidenceTier::CommunityReportedUnverified,
        )
    };

    let (fw_state, fw_tier) = if mode == ConnectionMode::Disconnected {
        (
            CapabilityState::unsupported("Keyboard is disconnected"),
            EvidenceTier::Unsupported,
        )
    } else if policy.is_protocol_verified_for(AulaCapabilityId::FirmwareRead, &ctx) {
        let detail = policy
            .verified_evidence(AulaCapabilityId::FirmwareRead, &ctx)
            .map_or("Verified vendor firmware query command", |ev| ev.detail);
        (
            CapabilityState::supported_with(detail),
            EvidenceTier::HardwareVerified,
        )
    } else if is_verified_f87pro_wired {
        (
            CapabilityState::unsupported(
                "USB bcdDevice and 0x82 revision fingerprint are read, but wired 258A:010C exposes no safe firmware version string command (dump/flash opcodes permanently blocked)",
            ),
            EvidenceTier::Unsupported,
        )
    } else {
        (
            CapabilityState::unknown(
                "USB bcdDevice=0x0100 observed; vendor firmware version query command is unverified",
            ),
            EvidenceTier::RevisionUncertain,
        )
    };

    let (battery_state, battery_tier) = match mode {
        ConnectionMode::Disconnected => (
            CapabilityState::unsupported("Keyboard is disconnected"),
            EvidenceTier::Unsupported,
        ),
        ConnectionMode::UsbWired => {
            if policy.is_protocol_verified_for(AulaCapabilityId::BatteryRead, &ctx) {
                let detail = policy
                    .verified_evidence(AulaCapabilityId::BatteryRead, &ctx)
                    .map_or("Verified USB wired battery query", |ev| ev.detail);
                (
                    CapabilityState::supported_with(detail),
                    EvidenceTier::HardwareVerified,
                )
            } else if is_verified_f87pro_wired {
                (
                    CapabilityState::unsupported(
                        "Wired 258A:010C exposes no HID battery or charging query; battery telemetry requires 2.4 GHz (3554:FA09) or Bluetooth GATT",
                    ),
                    EvidenceTier::Unsupported,
                )
            } else {
                (
                    CapabilityState::unknown(
                        "Wired 258A:010C exposes no standard HID battery page; base F87 wired models have no battery",
                    ),
                    EvidenceTier::RevisionUncertain,
                )
            }
        }
        ConnectionMode::Rf24Ghz => {
            if policy.is_protocol_verified_for(AulaCapabilityId::BatteryRead, &ctx) {
                let detail = policy
                    .verified_evidence(AulaCapabilityId::BatteryRead, &ctx)
                    .map_or("Verified 2.4 GHz battery status packet", |ev| ev.detail);
                (
                    CapabilityState::supported_with(detail),
                    EvidenceTier::HardwareVerified,
                )
            } else {
                (
                    CapabilityState::unknown(
                        "2.4 GHz (3554:FA09) vendor battery query requires live dongle verification",
                    ),
                    EvidenceTier::CommunityReportedUnverified,
                )
            }
        }
        ConnectionMode::Bluetooth => (
            CapabilityState::unknown(
                "Bluetooth battery depends on Windows DEVPKEY_Bluetooth_Battery / GATT 0x180F availability",
            ),
            EvidenceTier::RevisionUncertain,
        ),
    };

    let (rgb_state, rgb_tier) = proto_state(
        AulaCapabilityId::RgbEffects,
        "Verified Report ID 0x06 (520B) hardware RGB effect command",
        &pending_reason,
    );
    let (per_key_state, per_key_tier) = proto_state(
        AulaCapabilityId::PerKeyRgb,
        "Verified per-key RGB matrix mapping and 520B transfer",
        &pending_reason,
    );
    let (side_state, side_tier) = proto_state(
        AulaCapabilityId::SideLighting,
        "Verified side-strip RGB control",
        &pending_reason,
    );
    let (params_state, params_tier) = proto_state(
        AulaCapabilityId::LightingParameters,
        "Verified brightness/speed/direction/color bytes",
        &pending_reason,
    );
    let (remap_state, remap_tier) = proto_state(
        AulaCapabilityId::KeyRemapping,
        "Verified keymap flash block write",
        &pending_reason,
    );
    let (fn_state, fn_tier) = proto_state(
        AulaCapabilityId::FnLayerRemap,
        "Verified Fn layer keymap write",
        &pending_reason,
    );
    let (macro_state, macro_tier) = proto_state(
        AulaCapabilityId::Macros,
        "Verified USB macro block encoding",
        &pending_reason,
    );
    let (hw_prof_state, hw_prof_tier) = if is_verified_f87pro_wired
        && !policy.is_protocol_verified_for(AulaCapabilityId::HardwareProfiles, &ctx)
    {
        (
            CapabilityState::unsupported(
                "AULA F87 Pro wired firmware exposes a single onboard configuration bank; multi-profile management uses Local Desktop Profiles",
            ),
            EvidenceTier::Unsupported,
        )
    } else {
        proto_state(
            AulaCapabilityId::HardwareProfiles,
            "Verified onboard hardware profile switching",
            "Onboard multi-profile switching unsupported on wired F87 Pro single-bank firmware",
        )
    };
    let (debounce_state, debounce_tier) = proto_state(
        AulaCapabilityId::DebounceConfig,
        "Verified debounce register (stage 1..=5 at 0x03)",
        &pending_reason,
    );
    let (sleep_state, sleep_tier) = proto_state(
        AulaCapabilityId::SleepTimer,
        "Verified sleep timer register (0..=20 min presets at 0x18)",
        &pending_reason,
    );
    let (power_mgmt_state, power_mgmt_tier) = if is_verified_f87pro_wired
        && !policy.is_protocol_verified_for(AulaCapabilityId::PowerManagement, &ctx)
    {
        (
            CapabilityState::unsupported(
                "AULA F87 Pro 128B config block has no separate LED idle timer register; use DebounceConfig (0x03) and SleepTimer (0x18)",
            ),
            EvidenceTier::Unsupported,
        )
    } else {
        proto_state(
            AulaCapabilityId::PowerManagement,
            "Verified LED sleep / power management registers",
            "Wired F87 Pro 128B block exposes no separate LED idle timer register (use DebounceConfig & SleepTimer)",
        )
    };
    let (backup_state, backup_tier) = proto_state(
        AulaCapabilityId::VerifiedHardwareBackup,
        "Verified two-stage readback of onboard configuration pages",
        &pending_reason,
    );

    let (polling_read_state, polling_read_tier) = match mode {
        ConnectionMode::UsbWired => (
            CapabilityState::supported_with(
                "USB endpoint descriptor reports bInterval=1 ms (nominal 1000 Hz host schedule; effective keyboard polling rate not independently measured)",
            ),
            EvidenceTier::HardwareVerified,
        ),
        ConnectionMode::Rf24Ghz => (
            CapabilityState::unknown("2.4 GHz dongle endpoint interval not yet observed live"),
            EvidenceTier::RevisionUncertain,
        ),
        ConnectionMode::Bluetooth => (
            CapabilityState::unknown(
                "Bluetooth HID does not expose a static USB bInterval descriptor; effective polling rate is unverified",
            ),
            EvidenceTier::RevisionUncertain,
        ),
        ConnectionMode::Disconnected => (
            CapabilityState::unsupported("Keyboard is disconnected"),
            EvidenceTier::Unsupported,
        ),
    };

    let (polling_write_state, polling_write_tier) = if policy
        .is_protocol_verified_for(AulaCapabilityId::PollingRateWrite, &ctx)
    {
        let detail = policy
            .verified_evidence(AulaCapabilityId::PollingRateWrite, &ctx)
            .map_or("Verified polling rate configuration", |ev| ev.detail);
        (
            CapabilityState::supported_with(detail),
            EvidenceTier::HardwareVerified,
        )
    } else {
        (
            CapabilityState::unsupported(
                "Standard F87/F87 Pro runs fixed 1000 Hz (8000 Hz applies only to separate Pro V2 hardware)",
            ),
            EvidenceTier::Unsupported,
        )
    };

    let (music_state, music_tier) =
        if policy.is_protocol_verified_for(AulaCapabilityId::MusicReactiveLighting, &ctx) {
            let detail = policy
                .verified_evidence(AulaCapabilityId::MusicReactiveLighting, &ctx)
                .map_or("Verified live 520B RGB frame streaming", |ev| ev.detail);
            (
                CapabilityState::supported_with(detail),
                EvidenceTier::HardwareVerified,
            )
        } else {
            (
                CapabilityState::unknown(pending_reason.as_str()),
                EvidenceTier::CommunityReportedUnverified,
            )
        };

    let (telem_state, telem_tier) =
        if policy.is_protocol_verified_for(AulaCapabilityId::TelemetryReactiveLighting, &ctx) {
            let detail = policy
                .verified_evidence(AulaCapabilityId::TelemetryReactiveLighting, &ctx)
                .map_or("Verified live 520B RGB frame streaming", |ev| ev.detail);
            (
                CapabilityState::supported_with(detail),
                EvidenceTier::HardwareVerified,
            )
        } else {
            (
                CapabilityState::unknown(pending_reason.as_str()),
                EvidenceTier::CommunityReportedUnverified,
            )
        };

    let (identity_state, identity_tier) = if mode == ConnectionMode::Disconnected {
        (
            CapabilityState::unsupported("Keyboard is disconnected"),
            EvidenceTier::Unsupported,
        )
    } else if identity_verified {
        (
            CapabilityState::supported_with("Physical variant verified"),
            EvidenceTier::HardwareVerified,
        )
    } else {
        (
            CapabilityState::unknown(
                "USB candidate 258A:010C detected (BY Tech / Gaming Keyboard); exact F87 vs F87 Pro variant unverified",
            ),
            EvidenceTier::RevisionUncertain,
        )
    };

    vec![
        AulaCapabilityEntry {
            id: AulaCapabilityId::DeviceDiscovery,
            name: "Device Discovery & Channel Mapping".into(),
            category: "Connection".into(),
            state: if mode == ConnectionMode::Disconnected {
                CapabilityState::unsupported("No matching AULA HID device connected")
            } else {
                CapabilityState::supported_with(format!(
                    "Active mode: {mode:?}; {} HID channel(s) mapped",
                    channels.len()
                ))
            },
            access_mode: AccessMode::ReadOnly,
            evidence_tier: EvidenceTier::HardwareVerified,
            notes: "Uses SystemCore SetupAPI + Win32 HidP_GetCaps + USB Hub IOCTLs.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::HardwareIdentity,
            name: "Hardware Identity & Model Verification".into(),
            category: "Connection".into(),
            state: identity_state,
            access_mode: AccessMode::ReadOnly,
            evidence_tier: identity_tier,
            notes: "258A:010C is shared by several AULA boards; the model is confirmed from the 0x82 fingerprint read automatically on connect.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::FirmwareRead,
            name: "Firmware Version Readout".into(),
            category: "Connection".into(),
            state: fw_state,
            access_mode: AccessMode::ReadOnly,
            evidence_tier: fw_tier,
            notes: "Firmware flashing/DFU/bootloader commands are permanently forbidden.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::BatteryRead,
            name: "Battery Level & Charging Status".into(),
            category: "Power".into(),
            state: battery_state,
            access_mode: AccessMode::ReadOnly,
            evidence_tier: battery_tier,
            notes: "Never fabricated; remains Unavailable unless genuinely measured.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::RgbEffects,
            name: "Hardware RGB Effects".into(),
            category: "Lighting".into(),
            state: rgb_state,
            access_mode: AccessMode::VolatileWrite,
            evidence_tier: rgb_tier,
            notes: "Volatile preview separated from persistent flash commit.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::PerKeyRgb,
            name: "Per-Key RGB Matrix".into(),
            category: "Lighting".into(),
            state: per_key_state,
            access_mode: AccessMode::VolatileWrite,
            evidence_tier: per_key_tier,
            notes: "Planar 0x86/0x06 colors with volatile 0x08 preview; commit is backed up and read back.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::SideLighting,
            name: "Side Strip RGB Lighting".into(),
            category: "Lighting".into(),
            state: side_state,
            access_mode: AccessMode::PersistentWrite,
            evidence_tier: side_tier,
            notes: "128B config block offsets 0x12..=0x15 (F87 Pro variants).".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::LightingParameters,
            name: "Brightness, Speed & Color".into(),
            category: "Lighting".into(),
            state: params_state,
            access_mode: AccessMode::VolatileWrite,
            evidence_tier: params_tier,
            notes: "Strict range validation: brightness 0..=4, speed 0..=4.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::KeyRemapping,
            name: "Key Remapping (Base Layer)".into(),
            category: "Keys".into(),
            state: remap_state,
            access_mode: AccessMode::PersistentWrite,
            evidence_tier: remap_tier,
            notes: "Persistent flash write; requires confirmation & backup.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::FnLayerRemap,
            name: "Fn Layer Key Remapping".into(),
            category: "Keys".into(),
            state: fn_state,
            access_mode: AccessMode::PersistentWrite,
            evidence_tier: fn_tier,
            notes: "Physical Fn key itself remains protected.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::Macros,
            name: "Hardware Macros".into(),
            category: "Macros".into(),
            state: macro_state,
            access_mode: AccessMode::PersistentWrite,
            evidence_tier: macro_tier,
            notes: "Hardware upload requires a verified F87 Pro identity; every upload is backed up and read back. Local authoring works offline.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::HardwareProfiles,
            name: "Onboard Hardware Profiles".into(),
            category: "Profiles".into(),
            state: hw_prof_state,
            access_mode: AccessMode::PersistentWrite,
            evidence_tier: hw_prof_tier,
            notes: "Separated from local JSON profiles.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::LocalProfiles,
            name: "Local Desktop Profiles".into(),
            category: "Profiles".into(),
            state: CapabilityState::supported_with(
                "Local software capability: atomic versioned JSON storage",
            ),
            access_mode: AccessMode::ReadOnly,
            evidence_tier: EvidenceTier::SoftwareCapability,
            notes: "Software-only local storage tagged CachedLocal; not a hardware-verified keyboard feature.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::PollingRateRead,
            name: "USB Endpoint Descriptor Polling Interval".into(),
            category: "Power".into(),
            state: polling_read_state,
            access_mode: AccessMode::ReadOnly,
            evidence_tier: polling_read_tier,
            notes: "Reads static USB endpoint bInterval descriptor only; does not independently measure effective keyboard scan/report rate.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::PollingRateWrite,
            name: "Polling Rate Configuration".into(),
            category: "Power".into(),
            state: polling_write_state,
            access_mode: AccessMode::PersistentWrite,
            evidence_tier: polling_write_tier,
            notes: "Disabled on fixed-1000 Hz F87/F87 Pro hardware.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::DebounceConfig,
            name: "Switch Debounce Configuration".into(),
            category: "Power".into(),
            state: debounce_state,
            access_mode: AccessMode::PersistentWrite,
            evidence_tier: debounce_tier,
            notes: "Hardware debounce stage 1..=5 (raw 0..=4 at offset 0x03).".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::SleepTimer,
            name: "Wireless Sleep Timer".into(),
            category: "Power".into(),
            state: sleep_state,
            access_mode: AccessMode::PersistentWrite,
            evidence_tier: sleep_tier,
            notes: "Supported F87 Pro durations: 0 (Off), 1, 2, 3, 4, 5, 10, 15, 20 min (30s hardware units).".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::PowerManagement,
            name: "Power & LED Idle Management".into(),
            category: "Power".into(),
            state: power_mgmt_state,
            access_mode: AccessMode::PersistentWrite,
            evidence_tier: power_mgmt_tier,
            notes: "The F87 Pro 128B block has no separate LED idle timer register; use Debounce and Sleep Timer.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::ConfigImportExport,
            name: "Configuration Import & Export".into(),
            category: "Profiles".into(),
            state: CapabilityState::supported_with(
                "Local software capability: schema-validated JSON import/export",
            ),
            access_mode: AccessMode::ReadOnly,
            evidence_tier: EvidenceTier::SoftwareCapability,
            notes: "Software-only import/export (max 1 MiB, strict bounds); imported profiles remain CachedLocal.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::VerifiedHardwareBackup,
            name: "Verified Hardware Backup & Restore".into(),
            category: "Profiles".into(),
            state: backup_state,
            access_mode: AccessMode::PersistentWrite,
            evidence_tier: backup_tier,
            notes: "Refuses to treat cached local state as a hardware backup.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::MusicReactiveLighting,
            name: "Music-Reactive Lighting".into(),
            category: "Lighting".into(),
            state: music_state,
            access_mode: AccessMode::VolatileWrite,
            evidence_tier: music_tier,
            notes: "Requires verified volatile per-key streaming frame.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::TelemetryReactiveLighting,
            name: "System Telemetry-Reactive Lighting".into(),
            category: "Lighting".into(),
            state: telem_state,
            access_mode: AccessMode::VolatileWrite,
            evidence_tier: telem_tier,
            notes: "Requires verified volatile per-key streaming frame.".into(),
        },
        AulaCapabilityEntry {
            id: AulaCapabilityId::DiagnosticsExport,
            name: "Hardware Diagnostics & Audit Export".into(),
            category: "Diagnostics".into(),
            state: CapabilityState::supported_with(
                "Local software capability: redacted JSON diagnostics bundle",
            ),
            access_mode: AccessMode::ReadOnly,
            evidence_tier: EvidenceTier::SoftwareCapability,
            notes: "Software-only read-only diagnostics and audit export.".into(),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wired_channels(access: CapabilityState) -> Vec<AulaChannelInfo> {
        vec![
            AulaChannelInfo {
                collection_tag: "MI_01&COL05".into(),
                device_path: "mock://col05".into(),
                interface_number: Some(1),
                usage_page: 0xFF00,
                usage: 0x0001,
                input_bytes: 0,
                output_bytes: 0,
                feature_bytes: 6,
                access_state: access.clone(),
            },
            AulaChannelInfo {
                collection_tag: "MI_01&COL06".into(),
                device_path: "mock://col06".into(),
                interface_number: Some(1),
                usage_page: 0xFF00,
                usage: 0x0001,
                input_bytes: 8,
                output_bytes: 0,
                feature_bytes: 520,
                access_state: access,
            },
        ]
    }

    #[test]
    fn strict_policy_keeps_unverified_writes_unknown_never_supported() {
        let caps = resolve_capabilities(
            ConnectionMode::UsbWired,
            &wired_channels(CapabilityState::supported()),
            &HardwareIdentityStatus::UnverifiedCandidate {
                reason: "Shared 258A:010C".into(),
            },
            &VerificationPolicy::StrictHardwareVerified,
        );

        let rgb = caps
            .iter()
            .find(|c| c.id == AulaCapabilityId::RgbEffects)
            .unwrap();
        assert!(matches!(rgb.state, CapabilityState::Unknown { .. }));

        let polling_read = caps
            .iter()
            .find(|c| c.id == AulaCapabilityId::PollingRateRead)
            .unwrap();
        assert!(polling_read.state.is_supported());

        let polling_write = caps
            .iter()
            .find(|c| c.id == AulaCapabilityId::PollingRateWrite)
            .unwrap();
        assert!(matches!(
            polling_write.state,
            CapabilityState::Unsupported { .. }
        ));
    }

    #[test]
    fn preserves_access_denied_state_on_vendor_channels() {
        let caps = resolve_capabilities(
            ConnectionMode::UsbWired,
            &wired_channels(CapabilityState::access_denied("Win32 error 5")),
            &HardwareIdentityStatus::UnverifiedCandidate {
                reason: "Shared 258A:010C".into(),
            },
            &VerificationPolicy::StrictHardwareVerified,
        );

        let rgb = caps
            .iter()
            .find(|c| c.id == AulaCapabilityId::RgbEffects)
            .unwrap();
        assert!(matches!(rgb.state, CapabilityState::AccessDenied { .. }));
    }

    #[test]
    fn distinguishes_software_capabilities_and_unverified_identity() {
        let caps = resolve_capabilities_with_context(
            ConnectionMode::UsbWired,
            &wired_channels(CapabilityState::supported()),
            &HardwareIdentityStatus::UnverifiedCandidate {
                reason: "Shared 258A:010C".into(),
            },
            Some("258A:010C"),
            Some(0x0100),
            &VerificationPolicy::StrictHardwareVerified,
        );

        for sw_id in [
            AulaCapabilityId::LocalProfiles,
            AulaCapabilityId::ConfigImportExport,
            AulaCapabilityId::DiagnosticsExport,
        ] {
            let entry = caps.iter().find(|c| c.id == sw_id).unwrap();
            assert_eq!(entry.evidence_tier, EvidenceTier::SoftwareCapability);
        }

        let identity = caps
            .iter()
            .find(|c| c.id == AulaCapabilityId::HardwareIdentity)
            .unwrap();
        assert!(matches!(identity.state, CapabilityState::Unknown { .. }));
        assert_eq!(identity.evidence_tier, EvidenceTier::RevisionUncertain);

        let verified_caps = resolve_capabilities_with_context(
            ConnectionMode::UsbWired,
            &wired_channels(CapabilityState::supported()),
            &HardwareIdentityStatus::Verified {
                variant: crate::model::AulaModelVariant::F87Pro,
                firmware_version: Some("1.0".into()),
            },
            Some("258A:010C"),
            Some(0x0100),
            &VerificationPolicy::StrictHardwareVerified,
        );
        let verified_id = verified_caps
            .iter()
            .find(|c| c.id == AulaCapabilityId::HardwareIdentity)
            .unwrap();
        assert!(verified_id.state.is_supported());
        assert_eq!(verified_id.evidence_tier, EvidenceTier::HardwareVerified);
    }

    #[test]
    fn enables_individual_capabilities_independently_without_unblocking_others() {
        let mut verified = BTreeSet::new();
        verified.insert(AulaCapabilityId::RgbEffects);

        let caps = resolve_capabilities_with_context(
            ConnectionMode::UsbWired,
            &wired_channels(CapabilityState::supported()),
            &HardwareIdentityStatus::UnverifiedCandidate {
                reason: "Shared 258A:010C".into(),
            },
            Some("258A:010C"),
            Some(0x0100),
            &VerificationPolicy::MockTestVerified(verified),
        );

        let find = |id: AulaCapabilityId| caps.iter().find(|c| c.id == id).unwrap();
        assert!(find(AulaCapabilityId::RgbEffects).state.is_supported());
        assert!(matches!(
            find(AulaCapabilityId::PerKeyRgb).state,
            CapabilityState::Unknown { .. }
        ));
        assert!(matches!(
            find(AulaCapabilityId::LightingParameters).state,
            CapabilityState::Unknown { .. }
        ));
        assert!(matches!(
            find(AulaCapabilityId::KeyRemapping).state,
            CapabilityState::Unknown { .. }
        ));
        assert!(matches!(
            find(AulaCapabilityId::Macros).state,
            CapabilityState::Unknown { .. }
        ));
    }

    #[test]
    fn strict_f87pro_gates_writes_until_identity_verified_then_unlocks_only_live_verified_caps() {
        let channels = wired_channels(CapabilityState::supported());
        let unverified = resolve_capabilities_with_context(
            ConnectionMode::UsbWired,
            &channels,
            &HardwareIdentityStatus::UnverifiedCandidate {
                reason: "Awaiting 0x82 fingerprint".into(),
            },
            Some("258A:010C"),
            Some(0x0100),
            &VerificationPolicy::StrictHardwareVerified,
        );
        for cap_id in [
            AulaCapabilityId::RgbEffects,
            AulaCapabilityId::LightingParameters,
            AulaCapabilityId::KeyRemapping,
            AulaCapabilityId::FnLayerRemap,
            AulaCapabilityId::Macros,
            AulaCapabilityId::DebounceConfig,
            AulaCapabilityId::SleepTimer,
            AulaCapabilityId::VerifiedHardwareBackup,
        ] {
            let entry = unverified.iter().find(|c| c.id == cap_id).unwrap();
            assert!(
                matches!(entry.state, CapabilityState::Unknown { .. }),
                "{cap_id:?} must stay Unknown before 0x82 identity verification"
            );
        }

        let verified_f87pro = resolve_capabilities_with_context(
            ConnectionMode::UsbWired,
            &channels,
            &HardwareIdentityStatus::Verified {
                variant: AulaModelVariant::F87Pro,
                firmware_version: None,
            },
            Some("258A:010C"),
            Some(0x0100),
            &VerificationPolicy::StrictHardwareVerified,
        );
        for cap_id in [
            AulaCapabilityId::HardwareIdentity,
            AulaCapabilityId::RgbEffects,
            AulaCapabilityId::LightingParameters,
            AulaCapabilityId::PerKeyRgb,
            AulaCapabilityId::SideLighting,
            AulaCapabilityId::KeyRemapping,
            AulaCapabilityId::FnLayerRemap,
            AulaCapabilityId::Macros,
            AulaCapabilityId::DebounceConfig,
            AulaCapabilityId::SleepTimer,
            AulaCapabilityId::VerifiedHardwareBackup,
            AulaCapabilityId::MusicReactiveLighting,
            AulaCapabilityId::TelemetryReactiveLighting,
        ] {
            let entry = verified_f87pro.iter().find(|c| c.id == cap_id).unwrap();
            assert!(
                entry.state.is_supported(),
                "{cap_id:?} should be Supported after F87 Pro 0x82 verification"
            );
            assert_eq!(entry.evidence_tier, EvidenceTier::HardwareVerified);
        }
        for unsupported_id in [
            AulaCapabilityId::BatteryRead,
            AulaCapabilityId::FirmwareRead,
            AulaCapabilityId::HardwareProfiles,
            AulaCapabilityId::PowerManagement,
            AulaCapabilityId::PollingRateWrite,
        ] {
            let entry = verified_f87pro
                .iter()
                .find(|c| c.id == unsupported_id)
                .unwrap();
            assert!(
                matches!(entry.state, CapabilityState::Unsupported { .. }),
                "{unsupported_id:?} should be honestly Unsupported on wired F87 Pro"
            );
        }

        let verified_f87 = resolve_capabilities_with_context(
            ConnectionMode::UsbWired,
            &channels,
            &HardwareIdentityStatus::Verified {
                variant: AulaModelVariant::F87,
                firmware_version: None,
            },
            Some("258A:010C"),
            Some(0x0100),
            &VerificationPolicy::StrictHardwareVerified,
        );
        let rgb_f87 = verified_f87
            .iter()
            .find(|c| c.id == AulaCapabilityId::RgbEffects)
            .unwrap();
        assert!(matches!(rgb_f87.state, CapabilityState::Unknown { .. }));
    }
}
