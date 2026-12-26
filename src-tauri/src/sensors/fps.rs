/// Stub for this phase: no frame data is collected, so no value is reported.
#[derive(Default)]
pub struct FpsSampler;

impl FpsSampler {
    pub fn start(&mut self) {}
    pub fn stop(&mut self) {}
    pub fn fps_for(&self, _pid: u32) -> Option<f32> {
        None
    }
}

