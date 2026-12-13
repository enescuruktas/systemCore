use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

/// Explicitly classifies the trustworthiness and origin of any hardware telemetry value.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DataProvenance {
    /// Directly measured or reported by hardware/OS telemetry.
    Measured,
    /// Estimated or inferred value (must never be confused with measured telemetry).
    Estimated,
    /// Previously measured value served from cache.
    Cached,
    /// Raw value obtained from an unverified protocol or field.
    Unverified,
    /// No valid value is available from the hardware.
    #[default]
    Unavailable,
}

/// Wrapper for any hardware telemetry metric that enforces provenance tracking
/// and forbids fabricated defaults when data is unavailable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelemetryValue<T> {
    pub value: Option<T>,
    pub provenance: DataProvenance,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_at_utc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl<T> Default for TelemetryValue<T> {
    fn default() -> Self {
        Self::unavailable("Not queried or not exposed by hardware")
    }
}

impl<T> TelemetryValue<T> {
    pub fn measured(value: T, note: impl Into<String>) -> Self {
        Self {
            value: Some(value),
            provenance: DataProvenance::Measured,
            observed_at_utc: Some(current_utc_rfc3339()),
            note: Some(note.into()),
        }
    }

    pub fn estimated(value: T, note: impl Into<String>) -> Self {
        Self {
            value: Some(value),
            provenance: DataProvenance::Estimated,
            observed_at_utc: Some(current_utc_rfc3339()),
            note: Some(note.into()),
        }
    }

    pub fn cached(value: T, note: impl Into<String>) -> Self {
        Self {
            value: Some(value),
            provenance: DataProvenance::Cached,
            observed_at_utc: Some(current_utc_rfc3339()),
            note: Some(note.into()),
        }
    }

    pub fn unverified(value: T, note: impl Into<String>) -> Self {
        Self {
            value: Some(value),
            provenance: DataProvenance::Unverified,
            observed_at_utc: Some(current_utc_rfc3339()),
            note: Some(note.into()),
        }
    }

    pub fn unavailable(note: impl Into<String>) -> Self {
        Self {
            value: None,
            provenance: DataProvenance::Unavailable,
            observed_at_utc: None,
            note: Some(note.into()),
        }
    }

    pub fn is_measured(&self) -> bool {
        self.value.is_some() && self.provenance == DataProvenance::Measured
    }
}

/// Formats the current UTC timestamp as RFC 3339.
pub fn current_utc_rfc3339() -> String {
    OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_telemetry_never_contains_fake_value() {
        let battery: TelemetryValue<u8> =
            TelemetryValue::unavailable("2.4 GHz battery protocol not verified");
        assert!(battery.value.is_none());
        assert_eq!(battery.provenance, DataProvenance::Unavailable);
        assert!(!battery.is_measured());
    }

    #[test]
    fn measured_telemetry_tracks_timestamp_and_provenance() {
        let battery = TelemetryValue::measured(85u8, "Bluetooth PnP battery property");
        assert_eq!(battery.value, Some(85));
        assert!(battery.is_measured());
        assert!(battery.observed_at_utc.is_some());
    }

    #[test]
    fn estimated_telemetry_is_distinguished_from_measured() {
        let rate = TelemetryValue::estimated(
            1000u16,
            "Nominal schedule from USB descriptor bInterval=1 ms",
        );
        assert_eq!(rate.provenance, DataProvenance::Estimated);
        assert_eq!(rate.value, Some(1000u16));
        assert!(!rate.is_measured());
    }
}
