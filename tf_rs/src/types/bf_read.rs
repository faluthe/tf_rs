use std::ffi::{CStr, c_char};

/// bf_read, a message being read bit by bit
#[repr(C)]
pub struct BfRead {
    data: *const u8,
    data_bytes: i32,
    data_bits: i32,
    cur_bit: i32,
    overflow: bool,
    assert_on_overflow: bool,
    debug_name: *const c_char,
}

const _: () = assert!(size_of::<BfRead>() == 0x20);

/// More than any user message holds
const MAX_BYTES: i32 = 4096;

impl BfRead {
    /// What's left to read as whole bytes, without reading it. None if it doesn't make sense.
    pub fn peek(&self) -> Option<Vec<u8>> {
        let valid = !self.data.is_null()
            && !self.overflow
            && (0..=MAX_BYTES).contains(&self.data_bytes)
            && (0..=self.data_bytes * 8).contains(&self.data_bits)
            && (0..=self.data_bits).contains(&self.cur_bit);
        if !valid {
            return None;
        }
        let bytes = unsafe { std::slice::from_raw_parts(self.data, self.data_bytes as usize) };
        Some(bytes_at(
            bytes,
            self.cur_bit as usize,
            self.data_bits as usize,
        ))
    }
}

/// The whole bytes between two bits, low bits first
fn bytes_at(bytes: &[u8], from: usize, to: usize) -> Vec<u8> {
    let shift = from % 8;
    (0..(to - from) / 8)
        .map(|i| {
            let at = from / 8 + i;
            let low = bytes[at] >> shift;
            if shift == 0 {
                low
            } else {
                low | bytes[at + 1] << (8 - shift)
            }
        })
        .collect()
}

/// The null terminated string `bytes` start with
pub fn string(bytes: &[u8]) -> Option<&str> {
    CStr::from_bytes_until_nul(bytes).ok()?.to_str().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_from_any_bit() {
        let text = b"\x021.0\0";
        for shift in 0..8 {
            let mut bytes = vec![0u8; text.len() + 1];
            for (i, &byte) in text.iter().enumerate() {
                let wide = (byte as u16) << shift;
                bytes[i] |= wide as u8;
                bytes[i + 1] |= (wide >> 8) as u8;
            }
            assert_eq!(bytes_at(&bytes, shift, shift + text.len() * 8), text);
        }
        assert_eq!(string(&text[1..]), Some("1.0"));
        assert_eq!(string(b"open"), None);
    }

    #[test]
    fn peeking_leaves_the_position() {
        let bytes = [1u8, 2, 3];
        let mut message = BfRead {
            data: bytes.as_ptr(),
            data_bytes: 3,
            data_bits: 24,
            cur_bit: 8,
            overflow: false,
            assert_on_overflow: false,
            debug_name: std::ptr::null(),
        };
        assert_eq!(message.peek(), Some(vec![2, 3]));
        assert_eq!(message.cur_bit, 8);
        message.cur_bit = 25;
        assert_eq!(message.peek(), None);
    }
}
