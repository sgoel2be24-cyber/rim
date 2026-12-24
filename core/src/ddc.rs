//! The brightness messages monitors understand (DDC/CI, feature 0x10). Only the bytes; sending them is the app's job.
pub const CHIP: u32 = 0x37;
pub const ADDRESS: u32 = 0x51;
const BRIGHTNESS: u8 = 0x10;

fn sum(seed: u8, data: &[u8]) -> u8 { data.iter().fold(seed, |a, b| a ^ b) }

/// "What is your brightness?"
pub fn ask() -> [u8; 4] {
    let d = [0x82, 0x01, BRIGHTNESS];
    [d[0], d[1], d[2], sum(0x6e, &d)]
}

/// "Set your brightness to this."
pub fn set(value: u16) -> [u8; 6] {
    let [hi, lo] = value.to_be_bytes();
    let d = [0x84, 0x03, BRIGHTNESS, hi, lo];
    [d[0], d[1], d[2], d[3], d[4], sum(0x6e ^ ADDRESS as u8, &d)]
}

/// Current and maximum, or None if the reply is damaged, refused, or about something else.
pub fn reply(r: &[u8; 11]) -> Option<(u16, u16)> {
    let ok = sum(0x50, &r[..10]) == r[10] && r[2] == 0x02 && r[3] == 0 && r[4] == BRIGHTNESS;
    let max = u16::from_be_bytes([r[6], r[7]]);
    let now = u16::from_be_bytes([r[8], r[9]]);
    (ok && max > 0).then_some((now.min(max), max))
}
