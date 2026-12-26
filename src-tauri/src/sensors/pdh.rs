//! Minimal PDH wrapper. English counter paths work on every Windows language.

#[repr(C)]
struct Item {
    name: *const u16,
    status: u32,
    value: f64,
}

#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(source: *const u16, data: usize, query: *mut isize) -> u32;
    fn PdhAddEnglishCounterW(query: isize, path: *const u16, data: usize, counter: *mut isize) -> u32;
    fn PdhCollectQueryData(query: isize) -> u32;
    fn PdhGetFormattedCounterArrayW(counter: isize, format: u32, size: *mut u32, count: *mut u32, items: *mut Item) -> u32;
    fn PdhCloseQuery(query: isize) -> u32;
}

// PDH_FMT_DOUBLE | PDH_FMT_NOCAP100
const FORMAT: u32 = 0x200 | 0x8000;
const MORE_DATA: u32 = 0x8000_07D2;

pub struct Query(isize, std::cell::RefCell<Vec<u64>>);

impl Query {
    pub fn new() -> Query {
        let mut handle = 0;
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut handle) } != 0 {
            handle = 0;
        }
        Query(handle, Default::default())
    }

    pub fn add(&self, path: &str) -> Option<isize> {
        let wide: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        let mut counter = 0;
        let rc = unsafe { PdhAddEnglishCounterW(self.0, wide.as_ptr(), 0, &mut counter) };
        (rc == 0).then_some(counter)
    }

    pub fn collect(&self) {
        unsafe { PdhCollectQueryData(self.0) };
    }

    /// Returns (instance name, value). Empty until the counter has valid data.
    pub fn values(&self, counter: Option<isize>) -> Vec<(String, f64)> {
        let Some(counter) = counter else { return Vec::new() };
        let (mut size, mut count) = (0u32, 0u32);
        unsafe {
            if PdhGetFormattedCounterArrayW(counter, FORMAT, &mut size, &mut count, std::ptr::null_mut()) != MORE_DATA {
                return Vec::new();
            }
            // One buffer per query, grown as needed and reused on every tick.
            let mut buf = self.1.borrow_mut();
            let needed = size as usize / 8 + 1;
            if buf.len() < needed {
                buf.resize(needed, 0);
            }
            let items = buf.as_mut_ptr() as *mut Item;
            if PdhGetFormattedCounterArrayW(counter, FORMAT, &mut size, &mut count, items) != 0 {
                return Vec::new();
            }
            std::slice::from_raw_parts(items, count as usize)
                .iter()
                .filter(|i| i.status <= 1)
                .map(|i| {
                    let mut len = 0;
                    while *i.name.add(len) != 0 {
                        len += 1;
                    }
                    (String::from_utf16_lossy(std::slice::from_raw_parts(i.name, len)), i.value)
                })
                .collect()
        }
    }
}

impl Drop for Query {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.0) };
    }
}