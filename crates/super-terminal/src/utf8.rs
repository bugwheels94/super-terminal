//! Decoding byte streams (PTY output) into text without breaking multibyte characters.

/// Take the longest decodable prefix, keeping an incomplete trailing character for later.
pub(crate) fn take_utf8(pending: &mut Vec<u8>) -> String {
    match std::str::from_utf8(pending) {
        Ok(s) => {
            let s = s.to_string();
            pending.clear();
            s
        }
        // Only an incomplete character at the end: keep it for the next read.
        Err(e) if e.error_len().is_none() => {
            let valid = e.valid_up_to();
            let s = String::from_utf8_lossy(&pending[..valid]).to_string();
            pending.drain(..valid);
            s
        }
        // Invalid bytes in the middle: replace them rather than stall.
        Err(_) => {
            let s = String::from_utf8_lossy(pending).to_string();
            pending.clear();
            s
        }
    }
}
