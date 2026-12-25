use std::{fs, io, path::Path};

const RATE: u32 = 44_118;
const BYTES: u32 = 3;
const CHANNELS: u32 = 2;

/// Writes `sound` with 24 bits.
///
/// The rate of the file is a whole number, so the file plays 0.0008% too fast.
pub(crate) fn write(path: &Path, sound: &[[f32; 2]]) -> io::Result<()> {
    let length = u32::try_from(sound.len())
        .ok()
        .and_then(|frames| frames.checked_mul(BYTES * CHANNELS))
        .filter(|length| *length <= u32::MAX - 36)
        .ok_or(io::ErrorKind::FileTooLarge)?;
    let mut bytes = Vec::with_capacity(sound.len() * 6 + 44);
    bytes.extend(b"RIFF");
    bytes.extend((36 + length).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16_u32.to_le_bytes());
    bytes.extend(1_u16.to_le_bytes());
    bytes.extend(2_u16.to_le_bytes());
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * BYTES * CHANNELS).to_le_bytes());
    bytes.extend(6_u16.to_le_bytes());
    bytes.extend(24_u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(length.to_le_bytes());
    for sample in sound.iter().flatten() {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the product is below 2 to the power of 23"
        )]
        let sample = (sample.clamp(-1.0, 1.0) * 8_388_607.0) as i32;
        bytes.extend(sample.to_le_bytes().iter().take(3));
    }
    fs::write(path, bytes)
}
