//! Auto bitrate: down quickly while the machine cannot keep up, back up slowly when it can.

#[derive(Debug)]
pub struct Auto { pub current: u32, ceiling: u32, floor: u32, calm: u32 }

impl Auto {
    pub fn new(ceiling: u32) -> Auto {
        Auto { current: ceiling, ceiling, floor: (ceiling / 4).max(1_000_000).min(ceiling), calm: 0 }
    }

    /// Fed every two seconds with the frames due and dropped in that time.
    /// Returns the new bitrate when it changes.
    pub fn step(&mut self, due: u64, dropped: u64) -> Option<u32> {
        let before = self.current;
        if dropped * 20 > due {
            self.calm = 0;
            self.current = (self.current / 10 * 7).max(self.floor);
        } else if dropped * 100 <= due {
            self.calm += 1;
            if self.calm >= 3 {
                self.calm = 0;
                self.current = self.current.saturating_add(self.ceiling / 10).min(self.ceiling);
            }
        } else {
            self.calm = 0;
        }
        (before != self.current).then_some(self.current)
    }
}
