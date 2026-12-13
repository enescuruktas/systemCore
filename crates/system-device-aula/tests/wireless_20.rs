use system_device_aula::protocol::wireless_20::{
    WIRELESS_PACKET_LEN, WirelessFragment, WirelessFragmentReassembler,
};

#[test]
fn parses_and_reassembles_valid_multi_fragment_wireless_message() {
    let f0 = WirelessFragment::encode(0x04, 2, 0, &[1, 2, 3, 4, 5, 6]);
    let f1 = WirelessFragment::encode(0x04, 2, 1, &[7, 8, 9]);

    let mut reasm = WirelessFragmentReassembler::new();
    assert!(
        reasm
            .push(WirelessFragment::parse(&f0).unwrap())
            .unwrap()
            .is_none()
    );
    let full = reasm
        .push(WirelessFragment::parse(&f1).unwrap())
        .unwrap()
        .expect("complete message");
    assert_eq!(full, vec![1, 2, 3, 4, 5, 6, 7, 8, 9]);
}

#[test]
fn rejects_520_byte_wired_frame_bad_checksum_wrong_report_id_and_oversized_payload() {
    let wired_520 = vec![0x06u8; 520];
    assert!(WirelessFragment::parse(&wired_520).is_err());

    let mut wrong_id = WirelessFragment::encode(0x01, 1, 0, &[0xAA]);
    wrong_id[0] = 0x06;
    assert!(WirelessFragment::parse(&wrong_id).is_err());

    let mut bad_sum = WirelessFragment::encode(0x01, 1, 0, &[0xAA]);
    bad_sum[19] ^= 0xFF;
    assert!(WirelessFragment::parse(&bad_sum).is_err());

    let mut bad_len = [0u8; WIRELESS_PACKET_LEN];
    bad_len[0] = 0x13;
    bad_len[1] = 0x01;
    bad_len[2] = 1;
    bad_len[3] = 0;
    bad_len[4] = 15; // > 14 max
    bad_len[19] = WirelessFragment::compute_checksum(&bad_len);
    assert!(WirelessFragment::parse(&bad_len).is_err());
}

#[test]
fn rejects_missing_duplicate_conflicting_and_out_of_order_mismatch() {
    let f0 = WirelessFragment::encode(0x04, 2, 0, &[1, 2]);
    let f0_dup = WirelessFragment::encode(0x04, 2, 0, &[1, 2]);
    let f0_conflict = WirelessFragment::encode(0x04, 2, 0, &[9, 9]);
    let f1_other_cmd = WirelessFragment::encode(0x05, 2, 1, &[3, 4]);

    let mut reasm = WirelessFragmentReassembler::new();
    assert!(
        reasm
            .push(WirelessFragment::parse(&f0).unwrap())
            .unwrap()
            .is_none()
    );
    assert!(
        reasm
            .push(WirelessFragment::parse(&f0_dup).unwrap())
            .is_err()
    );
    assert!(
        reasm
            .push(WirelessFragment::parse(&f0_conflict).unwrap())
            .is_err()
    );
    assert!(
        reasm
            .push(WirelessFragment::parse(&f1_other_cmd).unwrap())
            .is_err()
    );
    assert!(reasm.finalize().is_err()); // missing fragment 1
}
