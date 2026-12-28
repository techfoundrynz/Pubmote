/// Newest log lines in a fixed buffer. Records must end with a newline.
pub struct LogRing<'a> { pub data: &'a mut [u8], pub head: usize, pub length: usize, pub overwritten: u32 }
impl LogRing<'_> {
    pub fn append(&mut self, _record: &[u8]) { todo!() }
    pub fn copy(&self, _out: &mut [u8]) { todo!() }
}
