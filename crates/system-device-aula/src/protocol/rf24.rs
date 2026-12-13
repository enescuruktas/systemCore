//! F87 Pro receiver configuration. Wire reference (MIT):
//! https://github.com/leetrat/aula-f87-rgb/blob/main/aula_f87/protocol.py
//! Only the receiver uses this provider. No wired or Bluetooth fallback.
use super::wireless_20::{WirelessFragment as Frame, WirelessFragmentReassembler};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use system_core::{HidTransport, Result, SystemCoreError, sha256_hex};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReceiverSettings {
    pub effect: u8,
    pub custom: bool,
    pub brightness: Option<u8>,
    pub speed: Option<u8>,
    pub sleep_seconds: u16,
    pub debounce_ms: u16,
    pub digest: String,
}
fn offset(effect: u8) -> Option<usize> {
    (1..=18)
        .contains(&effect)
        .then(|| 56 + 2 * usize::from(effect))
}
pub fn settings(data: &[u8; 128]) -> ReceiverSettings {
    let effect = data[10];
    let pos = offset(effect);
    ReceiverSettings {
        effect,
        custom: data[9] == 1,
        brightness: pos.map(|i| data[i]),
        speed: pos.map(|i| data[i + 1] >> 4),
        sleep_seconds: u16::from(data[24]) * 30,
        debounce_ms: u16::from(data[3]) + 1,
        digest: sha256_hex(data),
    }
}

fn send(hid: &mut dyn HidTransport, packet: &[u8; 20], cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Acquire) {
        return Err(SystemCoreError::Cancelled(
            "Receiver operation cancelled".into(),
        ));
    }
    if hid.write_output_report(packet)? != 20 {
        return Err(SystemCoreError::ProtocolError(
            "Incomplete 20-byte receiver transfer".into(),
        ));
    }
    Ok(())
}
/// F87 GET_STATUS, receiver only. See FaizAsta/Aula-Control docs/PROTOCOL.md.
pub fn battery(hid: &mut dyn HidTransport, cancel: &AtomicBool) -> Result<Option<u8>> {
    send(hid, &Frame::encode(0x4a, 1, 0, &[]), cancel)?;
    let end = Instant::now() + Duration::from_millis(650);
    while Instant::now() < end {
        if let Some(bytes) = hid.read_input_timeout(Duration::from_millis(100), cancel)?
            && bytes.starts_with(&[0x13, 0x4a, 1, 0])
        {
            return Ok(Frame::parse(&bytes)?
                .payload
                .first()
                .copied()
                .filter(|p| *p <= 100));
        }
    }
    Ok(None)
}

pub fn read(hid: &mut dyn HidTransport, cancel: &AtomicBool) -> Result<[u8; 128]> {
    let mut received = 0;
    let mut fragments = 0;
    for attempt in 0..2 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(100));
        }
        send(hid, &Frame::encode(0x44, 1, 0, &[]), cancel)?;
        std::thread::sleep(Duration::from_millis(50));
        let mut page = WirelessFragmentReassembler::new();
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until {
            if let Some(bytes) = hid.read_input_timeout(Duration::from_millis(100), cancel)? {
                received += 1;
                if bytes.starts_with(&[0x13, 0xc4]) || bytes.starts_with(&[0x13, 0x44, 0x8a]) {
                    return Err(SystemCoreError::ProtocolError(
                        "Receiver refused configuration read. Wake the keyboard in 2.4 GHz mode."
                            .into(),
                    ));
                }
                if !bytes.starts_with(&[0x13, 0x44, 10]) {
                    continue;
                }
                let part = Frame::parse(&bytes)?;
                fragments += 1;
                if part.payload_len != if part.chunk_index == 9 { 2 } else { 14 } {
                    return Err(SystemCoreError::ProtocolError(
                        "Unexpected F87 receiver page shape".into(),
                    ));
                }
                if let Some(data) = page.push(part)? {
                    if data.ends_with(&[0x5a, 0xa5]) {
                        return data.try_into().map_err(|_| {
                            SystemCoreError::ProtocolError("Invalid receiver page size".into())
                        });
                    }
                    return Err(SystemCoreError::ProtocolError(
                        "Receiver configuration signature mismatch".into(),
                    ));
                }
            }
        }
    }
    Err(SystemCoreError::Timeout {
        timeout_ms: 4200,
        context: format!(
            "Receiver 0x44 received {received} input reports, {fragments} valid fragments across two reads. Wake keyboard in 2.4 GHz mode and Analyze again."
        ),
    })
}

/// Apply exactly one operation to the live page. Unknown settings are preserved.
pub fn patch(page: &mut [u8; 128], request: &system_core::HardwareActionRequest) -> Result<()> {
    use system_core::HardwareActionRequest::*;
    match *request {
        KeyboardLighting {
            effect,
            brightness,
            speed,
            ..
        } if effect <= 18 && brightness <= 4 && speed <= 4 => {
            page[9] = 0;
            page[10] = effect;
            if let Some(i) = offset(effect) {
                page[i] = brightness;
                if effect != 1 {
                    page[i + 1] = (speed << 4) | (page[i + 1] & 15);
                }
            }
        }
        KeyboardSleep { minutes, .. } if minutes <= 60 => page[24] = minutes * 2,
        KeyboardDebounce { milliseconds, .. } if (1..=5).contains(&milliseconds) => {
            page[3] = milliseconds - 1
        }
        _ => {
            return Err(SystemCoreError::InvalidArgument(
                "Unsupported keyboard configuration".into(),
            ));
        }
    }
    Ok(())
}
/// Only invoked after an approved, model-confirmed plan and verified backup.
pub fn commit(
    hid: &mut dyn HidTransport,
    page: &[u8; 128],
    cancel: &AtomicBool,
) -> Result<ReceiverSettings> {
    if !page.ends_with(&[0x5a, 0xa5]) {
        return Err(SystemCoreError::ProtocolError(
            "Missing receiver page signature".into(),
        ));
    }
    for (idx, chunk) in page.chunks(14).enumerate() {
        let frame = Frame::encode(4, 10, idx as u8, chunk);
        send(hid, &frame, cancel)?;
        let echo = hid.read_input_timeout(Duration::from_millis(800), cancel)?;
        if echo.as_deref() != Some(frame.as_slice()) {
            return Err(SystemCoreError::ProtocolError(format!(
                "Missing receiver echo {idx}. Stopped before save. Analyze again."
            )));
        }
    }
    let mut save = Frame::encode(10, 1, 0, &[]);
    save[4] = 4;
    save[5] = 7;
    save[19] = Frame::compute_checksum(&save);
    send(hid, &save, cancel)?;
    std::thread::sleep(Duration::from_millis(300));
    let verified = read(hid, cancel)?;
    if verified != *page {
        return Err(SystemCoreError::ProtocolError(
            "Receiver read-back mismatch. Analyze again before any change.".into(),
        ));
    }
    Ok(settings(&verified))
}

#[cfg(test)]
mod tests {
    use super::*;
    use system_core::{HardwareActionRequest, HidInterfaceInfo};
    use system_transport::{MockHidTransport, MockReadEvent};
    #[test]
    fn preserve_unrelated_bytes_and_stop_on_bad_echo() {
        let mut page = [0x42; 128];
        page[126..].copy_from_slice(&[0x5a, 0xa5]);
        let mut hid = MockHidTransport::new("simulated", HidInterfaceInfo::default());
        for (idx, payload) in page.chunks(14).enumerate() {
            hid.push_read_event(MockReadEvent::Data(
                Frame::encode(0x44, 10, idx as u8, payload).to_vec(),
            ));
        }
        let cancel = AtomicBool::new(false);
        let mut active = read(&mut hid, &cancel).unwrap();
        assert_eq!(active, page);
        patch(
            &mut active,
            &HardwareActionRequest::KeyboardSleep {
                minutes: 12,
                model_confirmed: true,
            },
        )
        .unwrap();
        page[24] = 24;
        assert_eq!(active, page);
        assert!(
            patch(
                &mut active,
                &HardwareActionRequest::KeyboardDebounce {
                    milliseconds: 0,
                    model_confirmed: true
                }
            )
            .is_err()
        );
        hid.push_read_event(MockReadEvent::Data(vec![0; 20]));
        assert!(commit(&mut hid, &active, &cancel).is_err());
        assert_eq!(hid.written_reports().len(), 2);
        assert_eq!(hid.written_reports()[0][..5], [0x13, 0x44, 1, 0, 0]);
    }
    #[test]
    fn status_requires_valid_percentage_and_checksum() {
        let cancel = AtomicBool::new(false);
        let mut hid = MockHidTransport::new("simulated", HidInterfaceInfo::default());
        for value in [0, 91, 101] {
            hid.push_read_event(MockReadEvent::Data(
                Frame::encode(0x4a, 1, 0, &[value]).to_vec(),
            ));
            assert_eq!(
                battery(&mut hid, &cancel).unwrap(),
                (value <= 100).then_some(value)
            );
        }
        let mut packet = Frame::encode(0x4a, 1, 0, &[50]);
        packet[19] ^= 1;
        hid.push_read_event(MockReadEvent::Data(packet.to_vec()));
        assert!(battery(&mut hid, &cancel).is_err());
    }
}
