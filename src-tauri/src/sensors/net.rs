use super::NetInfo;
use serde::Serialize;
use std::collections::HashMap;
use std::time::Instant;
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::Networking::WinSock::AF_INET;

#[derive(Clone, Debug, Default, Serialize)]
pub struct NetTotal {
    pub name: String,
    pub down_bytes: u64,
    pub up_bytes: u64,
}

#[derive(Default)]
pub struct NetSampler {
    first: HashMap<u64, (u64, u64)>,
    prev: HashMap<u64, (u64, u64, Instant)>,
}

/// Interface LUID to (received, sent) byte counters.
fn counters() -> HashMap<u64, (u64, u64)> {
    let mut out = HashMap::new();
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).0 != 0 || table.is_null() {
            return out;
        }
        let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        for row in rows {
            out.insert(row.InterfaceLuid.Value, (row.InOctets, row.OutOctets));
        }
        FreeMibTable(table as *const _);
    }
    out
}

impl NetSampler {
    pub fn sample(&mut self) -> (Vec<NetInfo>, Vec<NetTotal>) {
        let (mut nets, mut totals) = (Vec::new(), Vec::new());
        let counters = counters();
        let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
        let mut size = 32_768u32;
        let mut buf = vec![0u64; size as usize / 8 + 1];
        unsafe {
            let mut rc = GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buf.as_mut_ptr().cast()), &mut size);
            if rc == 111 {
                buf = vec![0u64; size as usize / 8 + 1];
                rc = GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(buf.as_mut_ptr().cast()), &mut size);
            }
            if rc != 0 {
                return (nets, totals);
            }
            let mut p = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
            while !p.is_null() {
                let a = &*p;
                p = a.Next;
                // 24 is loopback; operational status 1 means up.
                if a.IfType == 24 || a.OperStatus.0 != 1 {
                    continue;
                }
                let name = a.FriendlyName.to_string().unwrap_or_default();
                let mut ipv4 = String::new();
                let ua = a.FirstUnicastAddress;
                if !ua.is_null() && !(*ua).Address.lpSockaddr.is_null() {
                    let d = (*(*ua).Address.lpSockaddr).sa_data;
                    ipv4 = format!("{}.{}.{}.{}", d[2] as u8, d[3] as u8, d[4] as u8, d[5] as u8);
                }
                let (mut down, mut up) = (0.0, 0.0);
                let key = a.Luid.Value;
                if let Some(&(rx, tx)) = counters.get(&key) {
                    let now = Instant::now();
                    if let Some((i, o, t)) = self.prev.insert(key, (rx, tx, now)) {
                        let secs = now.duration_since(t).as_secs_f64().max(0.001);
                        down = rx.saturating_sub(i) as f64 / secs;
                        up = tx.saturating_sub(o) as f64 / secs;
                    }
                    let start = *self.first.entry(key).or_insert((rx, tx));
                    totals.push(NetTotal { name: name.clone(), down_bytes: rx.saturating_sub(start.0), up_bytes: tx.saturating_sub(start.1) });
                }
                let speed = a.TransmitLinkSpeed;
                nets.push(NetInfo {
                    name,
                    kind: match a.IfType { 6 => "Ethernet", 71 => "Wi-Fi", _ => "Other" }.into(),
                    link_mbps: (speed > 0 && speed != u64::MAX).then(|| speed as f64 / 1e6),
                    ipv4,
                    down_bps: down,
                    up_bps: up,
                });
            }
        }
        (nets, totals)
    }
}