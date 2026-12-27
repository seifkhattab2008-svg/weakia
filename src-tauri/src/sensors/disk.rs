use super::{wide_to_string, DiskInfo};
use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::{DEVPROPKEY, DEVPROPTYPE};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, HWND};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Ioctl::GUID_DEVINTERFACE_DISK;
use windows::Win32::System::IO::DeviceIoControl;

const QUERY_PROPERTY: u32 = 0x002D_1400;
const DEVICE_NUMBER: u32 = 0x002D_1080;
const SMART_READ: u32 = 0x0007_C088;

/// DEVPKEY_PciDevice_* from pciprop.h.
const fn pci_key(pid: u32) -> DEVPROPKEY {
    DEVPROPKEY { fmtid: windows::core::GUID::from_u128(0x3ab22e31_8264_4b4e_9af5_a8d2d8e33e62), pid }
}
const LINK_SPEED: DEVPROPKEY = pci_key(9);
const LINK_WIDTH: DEVPROPKEY = pci_key(10);

/// Volumes are listed this often; temperature and wear less often.
const LIST_EVERY: Duration = Duration::from_secs(10);
const HEALTH_EVERY: Duration = Duration::from_secs(30);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

struct Device(HANDLE);

impl Device {
    /// Read/write access (needs admin) if possible, otherwise query-only access.
    fn open(path: PCWSTR) -> Option<Device> {
        [GENERIC_READ.0 | GENERIC_WRITE.0, 0].into_iter().find_map(|access| unsafe {
            CreateFileW(path, access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), HANDLE::default())
                .ok()
                .map(Device)
        })
    }

    fn ioctl(&self, code: u32, input: &[u8], out: &mut [u8]) -> bool {
        let mut returned = 0u32;
        unsafe {
            DeviceIoControl(
                self.0,
                code,
                (!input.is_empty()).then(|| input.as_ptr() as *const c_void),
                input.len() as u32,
                Some(out.as_mut_ptr().cast()),
                out.len() as u32,
                Some(&mut returned),
                None,
            )
        }
        .is_ok()
    }

    fn property(&self, id: u32, out: &mut [u8]) -> bool {
        let mut input = [0u8; 12];
        input[..4].copy_from_slice(&id.to_le_bytes());
        self.ioctl(QUERY_PROPERTY, &input, out)
    }

    fn number(&self) -> Option<u32> {
        let mut out = [0u8; 12];
        self.ioctl(DEVICE_NUMBER, &[], &mut out).then(|| u32_at(&out, 4))
    }

    /// NVMe SMART / health log: (temperature °C, percentage of life used, power-on hours).
    fn nvme_health(&self) -> Option<(f64, u8, u64)> {
        // STORAGE_PROPERTY_QUERY header, then STORAGE_PROTOCOL_SPECIFIC_DATA:
        // device-specific property 50, NVMe (3), log page (2), health log (2), data at 40, 512 bytes.
        let words: [u32; 12] = [50, 0, 3, 2, 2, 0, 40, 512, 0, 0, 0, 0];
        let input: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let mut out = [0u8; 48 + 512];
        if !self.ioctl(QUERY_PROPERTY, &input, &mut out) {
            return None;
        }
        let log = &out[48..];
        let kelvin = u16::from_le_bytes([log[1], log[2]]);
        (kelvin > 273).then(|| (kelvin as f64 - 273.0, log[5], u64::from_le_bytes(log[128..136].try_into().unwrap_or_default())))
    }

    /// The generic temperature property; works without admin on most drives.
    fn temperature(&self) -> Option<f64> {
        let mut out = [0u8; 256];
        if !self.property(52, &mut out) || u16::from_le_bytes([out[12], out[13]]) == 0 {
            return None;
        }
        let t = i16::from_le_bytes([out[26], out[27]]);
        (1..120).contains(&t).then_some(t as f64)
    }

    /// An ATA command that returns one sector (needs admin, SATA only).
    fn ata(&self, number: u32, command: u8, features: u8, cylinder: (u8, u8)) -> Option<[u8; 512]> {
        let mut input = [0u8; 33];
        input[..4].copy_from_slice(&512u32.to_le_bytes());
        input[4..11].copy_from_slice(&[features, 1, 1, cylinder.0, cylinder.1, 0xA0, command]);
        input[12] = number as u8;
        let mut out = [0u8; 16 + 512];
        if !self.ioctl(SMART_READ, &input, &mut out) || out[4] != 0 {
            return None;
        }
        out[16..].try_into().ok()
    }

    fn sata_temperature(&self, number: u32) -> Option<f64> {
        let data = self.ata(number, 0xB0, 0xD0, (0x4F, 0xC2))?;
        data[2..362]
            .chunks_exact(12)
            .find(|a| a[0] == 194 || a[0] == 190)
            .map(|a| a[5] as f64)
            .filter(|t| (1.0..120.0).contains(t))
    }

    /// SMART attribute 9 (needs admin, SATA only).
    fn sata_hours(&self, number: u32) -> Option<u64> {
        let data = self.ata(number, 0xB0, 0xD0, (0x4F, 0xC2))?;
        data[2..362].chunks_exact(12).find(|a| a[0] == 9).map(|a| u32_at(a, 5) as u64)
    }

    fn sata_link(&self, number: u32) -> Option<String> {
        let data = self.ata(number, 0xEC, 0, (0, 0))?;
        let speed = (u16::from_le_bytes([data[154], data[155]]) >> 1) & 0x7;
        let gbps = match speed { 1 => "1.5", 2 => "3.0", 3 => "6.0", _ => return None };
        Some(format!("SATA {gbps} Gb/s"))
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// PCIe speed and width of the controller above physical drive `number`.
/// NVMe Identify data does not contain the link speed; Windows' device tree does.
fn pcie_link(number: u32) -> Option<String> {
    unsafe {
        let set = SetupDiGetClassDevsW(Some(&GUID_DEVINTERFACE_DISK), PCWSTR::null(), HWND::default(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE).ok()?;
        let mut found = None;
        for index in 0.. {
            let mut face = SP_DEVICE_INTERFACE_DATA { cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(set, None, &GUID_DEVINTERFACE_DISK, index, &mut face).is_err() {
                break;
            }
            let mut buf = [0u32; 512];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let mut info = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiGetDeviceInterfaceDetailW(set, &face, Some(detail), std::mem::size_of_val(&buf) as u32, None, Some(&mut info)).is_err() {
                continue;
            }
            let path = PCWSTR(std::ptr::addr_of!((*detail).DevicePath) as *const u16);
            if Device::open(path).and_then(|d| d.number()) != Some(number) {
                continue;
            }
            let mut parent = 0;
            if CM_Get_Parent(&mut parent, info.DevInst, 0) != CR_SUCCESS {
                break;
            }
            let read = |key| {
                let (mut kind, mut value, mut size) = (DEVPROPTYPE::default(), 0u32, 4u32);
                (CM_Get_DevNode_PropertyW(parent, key, &mut kind, Some((&mut value as *mut u32).cast()), &mut size, 0) == CR_SUCCESS).then_some(value)
            };
            if let (Some(speed), Some(width)) = (read(&LINK_SPEED), read(&LINK_WIDTH)) {
                found = Some(format!("PCIe {speed}.0 x{width}"));
            }
            break;
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        found
    }
}

#[derive(Clone, Default)]
struct Drive {
    model: String,
    media: String,
    number: Option<u32>,
    link: String,
    temp: Option<f64>,
    wear: Option<u8>,
    hours: Option<u64>,
    checked: Option<Instant>,
}

/// Model, media type and link of the physical drive behind a volume.
fn hardware(letter: char) -> Drive {
    let mut drive = Drive::default();
    let path = wide(&format!("\\\\.\\{letter}:"));
    let Some(volume) = Device::open(PCWSTR(path.as_ptr())) else { return drive };
    drive.number = volume.number();
    let mut desc = [0u8; 1024];
    if !volume.property(0, &mut desc) {
        return drive;
    }
    let offset = u32_at(&desc, 16) as usize;
    if offset > 0 && offset < desc.len() {
        let end = desc[offset..].iter().position(|&b| b == 0).map_or(desc.len(), |n| offset + n);
        drive.model = String::from_utf8_lossy(&desc[offset..end]).trim().to_string();
    }
    let bus = u32_at(&desc, 28);
    match bus {
        7 => drive.media = "USB".into(),
        17 => drive.media = "NVMe SSD".into(),
        _ => {
            let mut seek = [0u8; 12];
            if volume.property(7, &mut seek) {
                drive.media = if seek[8] != 0 { "HDD" } else { "SSD" }.into();
            }
        }
    }
    let link = match (bus, drive.number) {
        (17, Some(n)) => pcie_link(n),
        (11, Some(n)) => physical(n).and_then(|d| d.sata_link(n)),
        _ => None,
    };
    drive.link = link.unwrap_or_default();
    drive
}

fn physical(number: u32) -> Option<Device> {
    let path = wide(&format!("\\\\.\\PhysicalDrive{number}"));
    Device::open(PCWSTR(path.as_ptr()))
}

fn health(drive: &mut Drive) {
    if drive.checked.is_some_and(|t| t.elapsed() < HEALTH_EVERY) {
        return;
    }
    drive.checked = Some(Instant::now());
    let Some(number) = drive.number else { return };
    let Some(device) = physical(number) else { return };
    let nvme = (drive.media == "NVMe SSD").then(|| device.nvme_health()).flatten();
    drive.temp = nvme.map(|h| h.0).or_else(|| device.temperature()).or_else(|| device.sata_temperature(number));
    drive.wear = nvme.map(|h| h.1);
    drive.hours = nvme.map(|h| h.2).or_else(|| (drive.media != "NVMe SSD").then(|| device.sata_hours(number)).flatten());
}

#[derive(Default)]
pub struct DiskSampler {
    drives: HashMap<char, Drive>,
    listed: Option<(Instant, Vec<DiskInfo>)>,
}

impl DiskSampler {
    pub fn sample(&mut self) -> Vec<DiskInfo> {
        if let Some((at, list)) = &self.listed {
            if at.elapsed() < LIST_EVERY {
                return list.clone();
            }
        }
        let list = self.list();
        self.listed = Some((Instant::now(), list.clone()));
        list
    }

    fn list(&mut self) -> Vec<DiskInfo> {
        let mut out = Vec::new();
        let mask = unsafe { GetLogicalDrives() };
        for i in 0..26u8 {
            let letter = (b'A' + i) as char;
            if mask & (1 << i) == 0 {
                self.drives.remove(&letter);
                continue;
            }
            let mount = format!("{letter}:\\");
            let root = wide(&mount);
            let root = PCWSTR(root.as_ptr());
            let kind = unsafe { GetDriveTypeW(root) };
            // removable, fixed, network, optical, RAM disk
            if !(2..=6).contains(&kind) {
                continue;
            }
            let (mut total, mut free) = (0u64, 0u64);
            if unsafe { GetDiskFreeSpaceExW(root, None, Some(&mut total), Some(&mut free)) }.is_err() {
                continue;
            }
            let (mut label, mut fs) = ([0u16; 261], [0u16; 261]);
            let _ = unsafe { GetVolumeInformationW(root, Some(&mut label), None, None, None, Some(&mut fs)) };
            let drive = if kind == 2 || kind == 3 {
                let drive = self.drives.entry(letter).or_insert_with(|| hardware(letter));
                health(drive);
                drive.clone()
            } else {
                Drive::default()
            };
            let fallback = match kind { 2 => "Removable", 3 => "Fixed", 4 => "Network", 5 => "Optical", _ => "RAM disk" };
            out.push(DiskInfo {
                mount,
                label: wide_to_string(&label),
                fs: wide_to_string(&fs),
                total_gb: total as f64 / 1_073_741_824.0,
                free_gb: free as f64 / 1_073_741_824.0,
                model: drive.model,
                kind: if drive.media.is_empty() { fallback.into() } else { drive.media },
                temp_c: drive.temp,
                wear_pct: drive.wear,
                power_on_hours: drive.hours,
                link: drive.link,
            });
        }
        out
    }
}
