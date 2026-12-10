use crate::win::{self, Handle};
use std::{ffi::c_void, mem, ptr, time::Instant};

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);
const FACTORY: Guid = Guid(0x78ee5945, 0xc36e, 0x4b13, [0xa6, 0x69, 0, 0x5d, 0xd1, 0x1c, 0x0f, 0x06]);
const LIST: Guid = Guid(0x526c7776, 0x40e9, 0x459b, [0xb7, 0x11, 0xf3, 0x2a, 0xd7, 0x6d, 0xfc, 0x28]);
const ADAPTER: Guid = Guid(0xa0783366, 0xcfa3, 0x43be, [0x9d, 0x79, 0x55, 0xb2, 0xda, 0x97, 0xc6, 0x3c]);
const GRAPHICS: Guid = Guid(0x0c9ece4d, 0x2f6e, 0x4f01, [0x8c, 0x96, 0xe8, 0x9e, 0x33, 0x1b, 0x47, 0xb1]);
const ENGINE_RUNNING_TIME: u32 = 4;
const PHYSICAL_COUNT: u32 = 15;
const ENGINE_COUNT: u32 = 16;
type Raw = *mut *const *const c_void;
type CreateFactory = unsafe extern "system" fn(*const Guid, *mut Raw) -> i32;
type CreateList = unsafe extern "system" fn(Raw, u32, *const Guid, *const Guid, *mut Raw) -> i32;
type GetAdapter = unsafe extern "system" fn(Raw, u32, *const Guid, *mut Raw) -> i32;
type GetCount = unsafe extern "system" fn(Raw) -> u32;
type GetProperty = unsafe extern "system" fn(Raw, u32, usize, *mut c_void) -> i32;
type GetWithInput = unsafe extern "system" fn(Raw, u32, usize, *const c_void, usize, *mut c_void) -> i32;
type Supported = unsafe extern "system" fn(Raw, u32) -> bool;
type Release = unsafe extern "system" fn(Raw) -> u32;

struct Com(Raw);
impl Com {
    // The slots are the inherited IUnknown entries followed by the methods in
    // the public dxcore_interface.h vtable. Object lifetime stays on the sampler.
    unsafe fn method(&self, slot: usize) -> *const c_void { *(*self.0).add(slot) }
    fn result(status: i32, value: Raw) -> Option<Self> {
        if status >= 0 && !value.is_null() { Some(Self(value)) } else { None }
    }
}
impl Drop for Com {
    fn drop(&mut self) { unsafe { let release: Release = mem::transmute(self.method(2)); release(self.0); } }
}
struct Module(Handle);
impl Drop for Module {
    fn drop(&mut self) { unsafe { win::FreeLibrary(self.0); } }
}

struct Engine { index: [u32; 2], previous: Option<u64> }
#[repr(C)]
struct EngineTime { runtime: u64, process_query_succeeded: u8 }
struct Adapter { object: Com, query: GetWithInput, engines: Vec<Engine> }
pub struct DxGpu { adapters: Vec<Adapter>, list: Com, _module: Module, time: Option<Instant> }

impl DxGpu {
    pub fn open() -> Option<Self> {
        unsafe {
            let handle = win::LoadLibraryExW(win::wide("dxcore.dll").as_ptr(), 0, 0x800);
            if handle == 0 { return None; }
            let module = Module(handle);
            let address = win::GetProcAddress(handle, b"DXCoreCreateAdapterFactory\0".as_ptr());
            if address.is_null() { return None; }
            let create: CreateFactory = mem::transmute(address);
            let mut raw = ptr::null_mut();
            let factory = Com::result(create(&FACTORY, &mut raw), raw)?;
            let create_list: CreateList = mem::transmute(factory.method(3));
            raw = ptr::null_mut();
            let list = Com::result(create_list(factory.0, 1, &GRAPHICS, &LIST, &mut raw), raw)?;
            let count: GetCount = mem::transmute(list.method(4));
            let adapter_at: GetAdapter = mem::transmute(list.method(3));
            let mut adapters = Vec::new();
            for index in 0..count(list.0) {
                raw = ptr::null_mut();
                let object = Com::result(adapter_at(list.0, index, &ADAPTER, &mut raw), raw)?;
                let property: GetProperty = mem::transmute(object.method(6));
                let mut hardware = 0_u8;
                if property(object.0, 11, 1, ptr::addr_of_mut!(hardware).cast()) < 0 { return None; }
                if hardware != 0 { adapters.push(Adapter::new(object)?); }
            }
            if adapters.is_empty() { return None; }
            Some(Self { adapters, list, _module: module, time: None })
        }
    }

    pub fn read(&mut self) -> Option<u8> {
        let stale: unsafe extern "system" fn(Raw) -> bool = unsafe { mem::transmute(self.list.method(5)) };
        if unsafe { stale(self.list.0) } { return None; }
        let now = Instant::now();
        let elapsed = self.time.replace(now).map(|old| now.duration_since(old).as_micros()).unwrap_or(0);
        let mut busiest = None;
        for adapter in &mut self.adapters {
            for engine in &mut adapter.engines {
                // DXCoreEngineQueryInput includes the process ID (zero for adapter-wide usage).
                let input = [engine.index[0], engine.index[1], 0];
                let mut output = EngineTime { runtime: 0, process_query_succeeded: 0 };
                let status = unsafe {
                    (adapter.query)(adapter.object.0, ENGINE_RUNNING_TIME, mem::size_of_val(&input), input.as_ptr().cast(), mem::size_of_val(&output), ptr::addr_of_mut!(output).cast())
                };
                if status < 0 { engine.previous = None; return None; }
                let runtime = output.runtime;
                if let Some(delta) = engine.previous.replace(runtime).and_then(|last| runtime.checked_sub(last)) {
                    if elapsed != 0 {
                        let load = ((u128::from(delta) * 100 + elapsed / 2) / elapsed).min(100) as u8;
                        busiest = Some(busiest.unwrap_or(0).max(load));
                    }
                }
            }
        }
        busiest
    }
}

impl Adapter {
    unsafe fn new(object: Com) -> Option<Self> {
        let supports: Supported = mem::transmute(object.method(8));
        if !supports(object.0, ENGINE_RUNNING_TIME) { return None; }
        let property: GetProperty = mem::transmute(object.method(6));
        let input: GetWithInput = mem::transmute(object.method(13));
        let query: GetWithInput = mem::transmute(object.method(9));
        let mut physical = 0_u32;
        if property(object.0, PHYSICAL_COUNT, 4, ptr::addr_of_mut!(physical).cast()) < 0 { return None; }
        let mut engines = Vec::new();
        if physical > 32 { return None; }
        for device in 0..physical {
            let mut count = 0_u32;
            if input(object.0, ENGINE_COUNT, 4, ptr::addr_of!(device).cast(), 4, ptr::addr_of_mut!(count).cast()) < 0 {
                return None;
            }
            if count == 0 || count > 128 { return None; }
            for engine in 0..count {
                engines.push(Engine { index: [device, engine], previous: None });
            }
        }
        if engines.is_empty() { return None; }
        Some(Self { object, query, engines })
    }
}

const NV_MAX_GPUS: usize = 64;
type NvQuery = unsafe extern "C" fn(u32) -> *const c_void;
type NvSimple = unsafe extern "C" fn() -> i32;
type NvEnumerate = unsafe extern "C" fn(*mut Handle, *mut u32) -> i32;
type NvUtilization = unsafe extern "C" fn(Handle, *mut NvStates) -> i32;
const NV_INITIALIZE: u32 = 0x0150e828;
const NV_UNLOAD: u32 = 0xd22bdd7e;
const NV_PHYSICAL_GPUS: u32 = 0xe5ac921f;
const NV_DYNAMIC_STATES: u32 = 0x60ded2ed;

#[repr(C)]
struct NvStates { version: u32, flags: u32, domains: [[u32; 2]; 8] }
pub struct NvidiaGpu {
    _module: Module, devices: Vec<Handle>, utilization: NvUtilization, unload: NvSimple,
}
impl NvidiaGpu {
    pub fn open() -> Option<Self> {
        unsafe {
            let handle = win::LoadLibraryExW(win::wide("nvapi64.dll").as_ptr(), 0, 0x800);
            if handle == 0 { return None; }
            let module = Module(handle);
            let address = win::GetProcAddress(handle, b"nvapi_QueryInterface\0".as_ptr());
            if address.is_null() { return None; }
            let query: NvQuery = mem::transmute(address);
            let methods = [NV_INITIALIZE, NV_UNLOAD, NV_PHYSICAL_GPUS, NV_DYNAMIC_STATES].map(|id| query(id));
            if methods.iter().any(|address| address.is_null()) { return None; }
            let init: NvSimple = mem::transmute(methods[0]);
            if init() != 0 { return None; }
            let enumerate: NvEnumerate = mem::transmute(methods[2]);
            let mut gpu = Self { _module: module, devices: Vec::new(), utilization: mem::transmute(methods[3]), unload: mem::transmute(methods[1]) };
            let mut devices = [0; NV_MAX_GPUS];
            let mut count = 0_u32;
            if enumerate(devices.as_mut_ptr(), &mut count) != 0 || count == 0 || count as usize > devices.len() {
                return None;
            }
            gpu.devices.extend_from_slice(&devices[..count as usize]);
            Some(gpu)
        }
    }
    pub fn read(&self) -> Option<u8> {
        self.devices.iter().filter_map(|&device| {
            let mut state = NvStates { version: (1 << 16) | mem::size_of::<NvStates>() as u32, flags: 0, domains: [[0; 2]; 8] };
            let status = unsafe { (self.utilization)(device, &mut state) };
            (status == 0 && state.domains[0][0] & 1 != 0).then(|| state.domains[0][1].min(100) as u8)
        }).max()
    }
}
impl Drop for NvidiaGpu {
    fn drop(&mut self) { unsafe { (self.unload)(); } }
}
