//! Other systems tell nothing.

pub struct PcProbe;

impl PcProbe {
    pub fn new() -> Self {
        Self
    }

    pub fn read(&mut self, _game: Option<u32>) -> super::PcReading {
        Default::default()
    }
}
