use beebwright::modern::{Modern, WrchAction};
#[test]
fn vdu23_128() {
    let mut m = Modern::new(&beebwright::MOS_ROM[0..0x300]);
    m.set_mode(18);
    let seq = [23u8, 128, 2, 10, 64, 200, 0, 0, 0, 0, 25, 4, 0, 5, 208, 2, 25, 157, 100, 5, 208, 2];
    for b in seq { let _ = m.wrch(b); }
    let px = m.fb[360 * 1280 + 640];
    assert_eq!(px, (10 << 16) | (64 << 8) | 200, "pixel {:06X}", px);
}
