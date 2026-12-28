//! The `Range` header: one range, in bytes (RFC 9110 §14).
//!
//! Desktop asks for one chunk's range of a pack at a time; several ranges in
//! one request are refused (416) rather than answered with the whole object,
//! which for a pack can be gigabytes.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// No Range header (or not a bytes range): the whole object, 200.
    Whole,
    /// `start..=end`, 206.
    Part { start: u64, end: u64 },
    /// 416 with `Content-Range: bytes */<len>`.
    Unsatisfiable,
}

pub fn wanted(header: Option<&str>, len: u64) -> Wanted {
    let Some(h) = header else { return Wanted::Whole };
    let h = h.trim();
    let Some(spec) = h.strip_prefix("bytes=") else {
        // Another unit: ignore the header, as the RFC allows.
        return Wanted::Whole;
    };
    if spec.contains(',') {
        return Wanted::Unsatisfiable;
    }
    let Some((a, b)) = spec.trim().split_once('-') else { return Wanted::Unsatisfiable };
    let num = |s: &str| -> Option<u64> {
        if s.is_empty() || s.len() > 20 || !s.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    };
    let (a, b) = (a.trim(), b.trim());
    if a.is_empty() {
        // The last N bytes.
        let Some(n) = num(b) else { return Wanted::Unsatisfiable };
        if n == 0 || len == 0 {
            return Wanted::Unsatisfiable;
        }
        let n = n.min(len);
        return Wanted::Part { start: len - n, end: len - 1 };
    }
    let Some(start) = num(a) else { return Wanted::Unsatisfiable };
    if start >= len {
        return Wanted::Unsatisfiable;
    }
    let end = if b.is_empty() {
        len - 1
    } else {
        match num(b) {
            Some(e) if e >= start => e.min(len - 1),
            _ => return Wanted::Unsatisfiable,
        }
    };
    Wanted::Part { start, end }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Wanted::*;

    #[test]
    fn the_range_math() {
        assert_eq!(wanted(None, 100), Whole);
        assert_eq!(wanted(Some("bytes=0-0"), 100), Part { start: 0, end: 0 });
        assert_eq!(wanted(Some("bytes=10-19"), 100), Part { start: 10, end: 19 });
        assert_eq!(wanted(Some("bytes=10-"), 100), Part { start: 10, end: 99 });
        assert_eq!(wanted(Some("bytes=90-500"), 100), Part { start: 90, end: 99 });
        assert_eq!(wanted(Some("bytes=-10"), 100), Part { start: 90, end: 99 });
        assert_eq!(wanted(Some("bytes=-500"), 100), Part { start: 0, end: 99 });
        assert_eq!(wanted(Some("bytes=99-99"), 100), Part { start: 99, end: 99 });
        assert_eq!(wanted(Some("bytes=100-"), 100), Unsatisfiable);
        assert_eq!(wanted(Some("bytes=20-10"), 100), Unsatisfiable);
        assert_eq!(wanted(Some("bytes=-0"), 100), Unsatisfiable);
        assert_eq!(wanted(Some("bytes=0-1,5-6"), 100), Unsatisfiable);
        assert_eq!(wanted(Some("bytes=a-b"), 100), Unsatisfiable);
        assert_eq!(wanted(Some("bytes=-"), 100), Unsatisfiable);
        assert_eq!(wanted(Some("bytes=+1-2"), 100), Unsatisfiable);
        assert_eq!(wanted(Some("bytes=99999999999999999999-"), 100), Unsatisfiable);
        assert_eq!(wanted(Some("bytes=0-"), 0), Unsatisfiable);
        assert_eq!(wanted(Some("items=0-1"), 100), Whole);
        assert_eq!(wanted(Some("bytes=18446744073709551615-"), u64::MAX), Unsatisfiable);
        assert_eq!(wanted(Some("bytes=18446744073709551614-"), u64::MAX), Part { start: u64::MAX - 1, end: u64::MAX - 1 });
    }
}
