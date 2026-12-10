use crate::win::{self, Handle};
use std::{ffi::c_void, mem, ptr, time::Instant};

#[derive(Clone, Copy, Debug, Default)]
pub struct Sample {
    pub percent: [Option<u8>; 4],
    pub download: Option<u64>,
    pub upload: Option<u64>,
}

#[repr(C)]
struct Memory { len: u32, load: u32, total: u64, available: u64, rest: [u64; 5] }

#[repr(C)]
struct Interface {
    luid: u64, index: u32, guid: [u32; 4],
    alias: [u16; 257], description: [u16; 257], address_len: u32,
    addresses: [u8; 64], properties: [u32; 7],
    flags: u8, oper: u32, admin: u32, media: u32, network: [u32; 4], connection: u32,
    transmit_rate: u64, receive_rate: u64, incoming: u64, in_details: [u64; 8],
    outgoing: u64, out_details: [u64; 8],
}
#[repr(C)]
struct Interfaces { count: u32, rows: [Interface; 1] }

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(idle: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    fn GlobalMemoryStatusEx(out: *mut Memory) -> i32;
    fn QueryDosDeviceW(name: *const u16, out: *mut u16, capacity: u32) -> u32;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn CreateFileW(name: *const u16, access: u32, sharing: u32, security: *mut c_void, creation: u32, flags: u32, template: Handle) -> Handle;
    fn DeviceIoControl(device: Handle, code: u32, input: *const c_void, input_len: u32, output: *mut c_void, output_len: u32, returned: *mut u32, overlapped: *mut c_void) -> i32;
}
#[link(name = "iphlpapi")]
extern "system" {
    fn GetIfTable2(table: *mut *mut Interfaces) -> u32;
    fn FreeMibTable(table: *mut c_void);
}
type PdhOpen = unsafe extern "system" fn(*const u16, usize, *mut Handle) -> u32;
type PdhAdd = unsafe extern "system" fn(Handle, *const u16, usize, *mut Handle) -> u32;
type PdhCollect = unsafe extern "system" fn(Handle) -> u32;
type PdhArray = unsafe extern "system" fn(Handle, u32, *mut u32, *mut u32, *mut CounterItem) -> u32;
struct PdhApi { module: Handle, open: PdhOpen, add: PdhAdd, collect: PdhCollect, array: PdhArray, close: PdhCollect }
impl PdhApi {
    fn open() -> Option<Self> {
        unsafe {
            let module = win::LoadLibraryExW(win::wide("pdh.dll").as_ptr(), 0, 0x800);
            if module == 0 { return None; }
            let symbols = [b"PdhOpenQueryW\0".as_slice(), b"PdhAddEnglishCounterW\0", b"PdhCollectQueryData\0", b"PdhGetFormattedCounterArrayW\0", b"PdhCloseQuery\0"]
                .map(|name| win::GetProcAddress(module, name.as_ptr()));
            if symbols.iter().any(|name| name.is_null()) {
                win::FreeLibrary(module);
                return None;
            }
            Some(Self {
                module, open: mem::transmute(symbols[0]), add: mem::transmute(symbols[1]),
                collect: mem::transmute(symbols[2]), array: mem::transmute(symbols[3]), close: mem::transmute(symbols[4]),
            })
        }
    }
}
impl Drop for PdhApi {
    fn drop(&mut self) { unsafe { win::FreeLibrary(self.module); } }
}
#[repr(C)]
struct CounterItem { name: *const u16, status: u32, value: f64 }

pub struct Metrics {
    previous_cpu: Option<(u64, u64)>,
    previous_net: Vec<(u64, u64, u64)>,
    next_net: Vec<(u64, u64, u64)>,
    net_time: Option<Instant>,
    pdh: Option<Pdh>,
    first_sample: bool,
    gpu_failures: u8,
    dx_checked: bool,
    dx_gpu: Option<crate::gpu::DxGpu>,
    nvidia: Option<crate::gpu::NvidiaGpu>,
    drives: Drives,
}

impl Metrics {
    pub fn new() -> Self {
        let dx_gpu = crate::gpu::DxGpu::open();
        Self {
            previous_cpu: None, previous_net: Vec::new(), next_net: Vec::new(), net_time: None,
            pdh: dx_gpu.is_none().then(Pdh::new), first_sample: true,
            gpu_failures: 0, dx_checked: false, dx_gpu, nvidia: None, drives: Drives::default(),
        }
    }

    pub fn read(&mut self) -> Sample {
        let cpu = self.read_cpu();
        let mut memory: Memory = unsafe { mem::zeroed() };
        memory.len = mem::size_of::<Memory>() as u32;
        let ram = (unsafe { GlobalMemoryStatusEx(&mut memory) } != 0 && memory.total != 0)
            .then(|| percent((memory.total.saturating_sub(memory.available)) as f64 * 100.0 / memory.total as f64));
        let (gpu, disk) = self.read_gpu_disk();
        let (download, upload) = self.read_network();
        Sample { percent: [cpu, ram, gpu, disk], download, upload }
    }

    fn read_gpu_disk(&mut self) -> (Option<u8>, Option<u8>) {
        let mut native_gpu = None;
        let mut native_disk = None;
        let used_native = self.pdh.is_none();
        if used_native {
            native_gpu = self.dx_gpu.as_mut().and_then(crate::gpu::DxGpu::read);
            native_disk = self.drives.read(true);
            if mem::take(&mut self.first_sample) || (native_gpu.is_some() && native_disk.is_some()) {
                return (native_gpu, native_disk);
            }
            if native_gpu.is_none() { self.dx_gpu = None; }
        }
        let (counter_gpu, disk) = self.pdh.get_or_insert_with(Pdh::new).read();
        let gpu = if let Some(value) = counter_gpu {
            self.gpu_failures = 0;
            self.dx_checked = false;
            self.dx_gpu = None;
            self.nvidia = None;
            Some(value)
        } else if used_native {
            native_gpu
        } else {
            self.gpu_failures = self.gpu_failures.saturating_add(1);
            if self.gpu_failures >= 2 && !self.dx_checked {
                self.dx_checked = true;
                self.nvidia = crate::gpu::NvidiaGpu::open();
                if self.nvidia.is_none() && self.dx_gpu.is_none() { self.dx_gpu = crate::gpu::DxGpu::open(); }
            }
            self.nvidia.as_ref().and_then(crate::gpu::NvidiaGpu::read)
                .or_else(|| self.dx_gpu.as_mut().and_then(crate::gpu::DxGpu::read))
        };
        let disk = disk.or_else(|| if used_native { native_disk } else { self.drives.read(false) });
        (gpu, disk)
    }

    fn read_cpu(&mut self) -> Option<u8> {
        let (mut idle, mut kernel, mut user) = (0, 0, 0);
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } == 0 { return None; }
        let total = kernel + user;
        let (old_idle, old_total) = self.previous_cpu.replace((idle, total))?;
        let elapsed = total.checked_sub(old_total)?;
        (elapsed != 0).then(|| percent(elapsed.saturating_sub(idle.saturating_sub(old_idle)) as f64 * 100.0 / elapsed as f64))
    }

    fn read_network(&mut self) -> (Option<u64>, Option<u64>) {
        let mut table = ptr::null_mut();
        if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() { return (None, None); }
        let now = Instant::now();
        self.next_net.clear();
        let (mut rx, mut tx) = (0_u64, 0_u64);
        unsafe {
            let rows = ptr::addr_of!((*table).rows).cast::<Interface>();
            for i in 0..(*table).count as usize {
                let row = &*rows.add(i);
                if row.flags & 1 == 0 || row.oper != 1 { continue; }
                if let Some(&(_, received, sent)) = self.previous_net.iter().find(|entry| entry.0 == row.luid) {
                    rx = rx.saturating_add(row.incoming.saturating_sub(received));
                    tx = tx.saturating_add(row.outgoing.saturating_sub(sent));
                }
                self.next_net.push((row.luid, row.incoming, row.outgoing));
            }
            FreeMibTable(table.cast());
        }
        mem::swap(&mut self.previous_net, &mut self.next_net);
        let Some(old) = self.net_time.replace(now) else { return (None, None); };
        let seconds = now.duration_since(old).as_secs_f64();
        if seconds <= 0.0 { return (None, None); }
        (Some((rx as f64 / seconds) as u64), Some((tx as f64 / seconds) as u64))
    }
}

fn percent(value: f64) -> u8 { value.clamp(0.0, 100.0).round() as u8 }

struct Pdh {
    api: Option<PdhApi>,
    query: Handle, gpu: Handle, disk: Handle, buffer: Vec<usize>,
    engines: Vec<([u16; 72], f64)>,
}
impl Pdh {
    fn new() -> Self {
        let (mut query, mut gpu, mut disk) = (0, 0, 0);
        let api = PdhApi::open();
        if let Some(api) = &api {
            unsafe {
                if (api.open)(ptr::null(), 0, &mut query) == 0 {
                    add_counter(api.add, query, r"\GPU Engine(*)\Utilization Percentage", &mut gpu);
                    add_counter(api.add, query, r"\PhysicalDisk(*)\% Idle Time", &mut disk);
                }
            }
        }
        Self { api, query, gpu, disk, buffer: Vec::new(), engines: Vec::new() }
    }
    fn read(&mut self) -> (Option<u8>, Option<u8>) {
        let Some(api) = &self.api else { return (None, None); };
        if self.query == 0 || unsafe { (api.collect)(self.query) } != 0 { return (None, None); }
        self.engines.clear();
        for item in values(api.array, &mut self.buffer, self.gpu) {
            let Some(name) = item_name(item) else { continue; };
            let Some(first) = name.windows(5).position(|s| s == [108, 117, 105, 100, 95]) else { continue; };
            let Some(last) = name.windows(9).position(|s| s == [95, 101, 110, 103, 116, 121, 112, 101, 95]) else { continue; };
            if last <= first || last - first > 72 { continue; }
            let mut key = [0; 72];
            key[..last - first].copy_from_slice(&name[first..last]);
            if let Some(engine) = self.engines.iter_mut().find(|engine| engine.0 == key) {
                engine.1 += item.value.max(0.0);
            } else {
                self.engines.push((key, item.value.max(0.0)));
            }
        }
        let gpu = self.engines.iter().map(|row| percent(row.1)).max();
        let disk = values(api.array, &mut self.buffer, self.disk).iter().filter_map(|item| {
            let name = item_name(item)?;
            (name != [95, 84, 111, 116, 97, 108]).then(|| percent(100.0 - item.value))
        }).max();
        (gpu, disk)
    }
}
impl Drop for Pdh {
    fn drop(&mut self) {
        if let Some(api) = &self.api {
            if self.query != 0 { unsafe { (api.close)(self.query); } }
        }
    }
}

unsafe fn add_counter(add: PdhAdd, query: Handle, path: &str, counter: &mut Handle) {
    if add(query, win::wide(path).as_ptr(), 0, counter) != 0 { *counter = 0; }
}
fn values(array: PdhArray, buffer: &mut Vec<usize>, counter: Handle) -> &[CounterItem] {
    if counter == 0 { return &[]; }
    let alignment = mem::size_of::<usize>();
    let mut size = (buffer.len() * alignment) as u32;
    let mut count = 0;
    let mut data = if buffer.is_empty() { ptr::null_mut() } else { buffer.as_mut_ptr().cast() };
    let mut status = unsafe { array(counter, 0x200, &mut size, &mut count, data) };
    if status == 0x800007D2 && size <= 2 * 1024 * 1024 {
        buffer.resize((size as usize).div_ceil(alignment), 0);
        data = buffer.as_mut_ptr().cast();
        status = unsafe { array(counter, 0x200, &mut size, &mut count, data) };
    }
    if status != 0 || count == 0 || count as usize > buffer.len() * alignment / mem::size_of::<CounterItem>() { return &[]; }
    unsafe { std::slice::from_raw_parts(data, count as usize) }
}
fn item_name(item: &CounterItem) -> Option<&[u16]> {
    if item.name.is_null() || item.status > 1 || !item.value.is_finite() { return None; }
    // PDH owns the NUL-terminated strings in the current counter buffer.
    let mut length = 0;
    unsafe {
        while *item.name.add(length) != 0 { length += 1; }
        Some(std::slice::from_raw_parts(item.name, length))
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct DiskPerformance {
    bytes_read: i64, bytes_written: i64, read_time: i64, write_time: i64, idle_time: i64,
    reads: u32, writes: u32, queue: u32, splits: u32, query_time: i64,
    device_number: u32, manager: [u16; 8],
}
struct Drive { name: Vec<u16>, physical: bool, previous: Option<DiskPerformance> }
#[derive(Default)]
struct Drives { drives: Vec<Drive>, until_refresh: u8 }
impl Drives {
    fn read(&mut self, require_all_physical: bool) -> Option<u8> {
        if self.until_refresh == 0 {
            self.refresh();
            self.until_refresh = 20;
        }
        self.until_refresh -= 1;
        let (mut physical, mut volumes) = (None, None);
        let mut complete = true;
        for drive in &mut self.drives {
            if require_all_physical && !drive.physical { continue; }
            let handle = unsafe { CreateFileW(drive.name.as_ptr(), 0, 7, ptr::null_mut(), 3, 0, 0) };
            if handle == -1 { drive.previous = None; complete = false; continue; }
            let mut current = DiskPerformance::default();
            let mut returned = 0;
            let size = mem::size_of::<DiskPerformance>() as u32;
            let ok = unsafe {
                let status = DeviceIoControl(handle, 0x70020, ptr::null(), 0, ptr::addr_of_mut!(current).cast(), size, &mut returned, ptr::null_mut());
                win::CloseHandle(handle);
                status != 0 && returned >= size
            };
            if !ok { drive.previous = None; complete = false; continue; }
            if let Some(previous) = drive.previous.replace(current) {
                let elapsed = current.query_time.saturating_sub(previous.query_time);
                let idle = current.idle_time.saturating_sub(previous.idle_time);
                if current.device_number == previous.device_number && elapsed > 0 && idle >= 0 {
                    let usage = percent(100.0 * (1.0 - idle as f64 / elapsed as f64));
                    let busiest = if drive.physical { &mut physical } else { &mut volumes };
                    *busiest = Some(busiest.unwrap_or(0).max(usage));
                    continue;
                }
            }
            complete = false;
        }
        if require_all_physical && !complete { return None; }
        physical.or(volumes)
    }

    fn refresh(&mut self) {
        let mut output = vec![0_u16; 32768];
        let count = unsafe { QueryDosDeviceW(ptr::null(), output.as_mut_ptr(), output.len() as u32) };
        let mut old = mem::take(&mut self.drives);
        let prefix: Vec<_> = "PhysicalDrive".encode_utf16().collect();
        for device in output[..(count as usize).min(output.len())].split(|ch| *ch == 0) {
            let Some(index) = device.strip_prefix(prefix.as_slice()) else { continue; };
            if index.is_empty() || index.iter().any(|c| !(48..=57).contains(c)) { continue; }
            self.add_drive(&mut old, device, true);
        }
        // Volume handles can expose the same idle-time counters when Windows
        // denies access to physical devices or to the performance catalog.
        let letters = unsafe { GetLogicalDrives() };
        for i in 0..26 {
            if letters & (1 << i) == 0 { continue; }
            let root = [u16::from(b'A') + i, u16::from(b':'), u16::from(b'\\'), 0];
            if matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3) {
                self.add_drive(&mut old, &root[..2], false);
            }
        }
    }

    fn add_drive(&mut self, old: &mut Vec<Drive>, device: &[u16], physical: bool) {
        let mut name: Vec<_> = "\\\\.\\".encode_utf16().collect();
        name.extend_from_slice(device);
        name.push(0);
        let previous = old.iter().position(|drive| drive.name == name)
            .and_then(|i| old.swap_remove(i).previous);
        self.drives.push(Drive { name, physical, previous });
    }
}
