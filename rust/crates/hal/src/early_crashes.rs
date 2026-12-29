//! Counts crashes before the end of the start, over restarts. A remote that crashes at every start would otherwise
//! erase the partition of the core dump every time, and lose the first dump.
#![cfg_attr(not(target_os = "none"), allow(dead_code))]

/// The upper half of the word in RTC memory. Memory does not hold it by chance after power-on.
const VALID: u32 = 0xC4A5_0000;

/// The word for a start that ended well.
pub(crate) const NONE: u32 = VALID;

/// Crashes in a row, without the one that happens now.
fn count(word: u32) -> u32 {
    if word & 0xFFFF_0000 == VALID { word & 0xFFFF } else { 0 }
}
/// Adds a crash. Returns the new word and how many starts in a row have crashed.
pub(crate) fn add(word: u32) -> (u32, u32) {
    let crashes = (count(word) + 1).min(0xFFFF);
    (VALID | crashes, crashes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_from_any_content_of_the_memory() {
        for content in [0, u32::MAX, 0xC4A4_0007, NONE] {
            let (word, crashes) = add(content);
            assert_eq!(crashes, 1);
            assert_eq!(add(word).1, 2);
        }
        assert_eq!(add(VALID | 0xFFFF), (VALID | 0xFFFF, 0xFFFF));
    }
}
