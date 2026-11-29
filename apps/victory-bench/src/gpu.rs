/// One reading of the card.
#[derive(Debug, Clone, Copy, Default)]
pub struct Sample {
    /// The target process's 3D engine utilisation, 0–100.
    pub utilisation_pct: Option<f64>,
    /// The target process's local (dedicated) VRAM, in bytes.
    pub local_vram_bytes: Option<u64>,
    /// The GPU's temperature, in degrees Celsius.
    pub temperature_c: Option<u32>,
    /// The board's power draw, in watts.
    pub power_w: Option<f64>,
}

/// Totals over a run, and how many samples each figure came from.
#[derive(Debug, Clone, Default)]
pub struct Totals {
    pub samples: u64,
    pub missing: u64,
    pub utilisation_sum: f64,
    pub utilisation_peak: f64,
    pub utilisation_samples: u64,
    pub vram_sum: f64,
    pub vram_peak: u64,
    pub vram_samples: u64,
    pub temperature_sum: f64,
    pub temperature_peak: u32,
    pub temperature_samples: u64,
    pub power_sum: f64,
    pub power_peak: f64,
    pub power_samples: u64,
}

impl Totals {
    /// Adds one sample. A sample with no GPU figure at all counts as missing.
    pub fn add(&mut self, sample: Sample) {
        self.samples += 1;
        if sample.utilisation_pct.is_none()
            && sample.local_vram_bytes.is_none()
            && sample.temperature_c.is_none()
            && sample.power_w.is_none()
        {
            self.missing += 1;
        }
        if let Some(value) = sample.utilisation_pct {
            self.utilisation_sum += value;
            self.utilisation_peak = self.utilisation_peak.max(value);
            self.utilisation_samples += 1;
        }
        if let Some(value) = sample.local_vram_bytes {
            self.vram_sum += value as f64;
            self.vram_peak = self.vram_peak.max(value);
            self.vram_samples += 1;
        }
        if let Some(value) = sample.temperature_c {
            self.temperature_sum += f64::from(value);
            self.temperature_peak = self.temperature_peak.max(value);
            self.temperature_samples += 1;
        }
        if let Some(value) = sample.power_w {
            self.power_sum += value;
            self.power_peak = self.power_peak.max(value);
            self.power_samples += 1;
        }
    }

    pub fn utilisation_mean(&self) -> Option<f64> {
        (self.utilisation_samples > 0)
            .then(|| self.utilisation_sum / self.utilisation_samples as f64)
    }

    pub fn vram_mean(&self) -> Option<f64> {
        (self.vram_samples > 0).then(|| self.vram_sum / self.vram_samples as f64)
    }

    pub fn temperature_mean(&self) -> Option<f64> {
        (self.temperature_samples > 0)
            .then(|| self.temperature_sum / self.temperature_samples as f64)
    }

    pub fn power_mean(&self) -> Option<f64> {
        (self.power_samples > 0).then(|| self.power_sum / self.power_samples as f64)
    }
}

/// The open sources, and the process they are read for.
pub struct Monitor {
    pid: u32,
    #[cfg(windows)]
    pdh: Option<pdh::Query>,
    #[cfg(windows)]
    nvml: Option<nvml::Device>,
}

impl Monitor {
    /// Opens what this machine has. Never fails: an absent source is reported
    /// by [`Monitor::sources`].
    pub fn open(pid: u32) -> Self {
        Self {
            pid,
            #[cfg(windows)]
            pdh: pdh::Query::open(),
            #[cfg(windows)]
            nvml: nvml::Device::open(),
        }
    }

    /// What was found, for the report's header.
    pub fn sources(&self) -> String {
        #[cfg(windows)]
        {
            let mut parts = Vec::new();
            parts.push(if self.pdh.is_some() {
                "PDH (GPU Engine, GPU Process Memory)"
            } else {
                "PDH unavailable"
            });
            parts.push(if self.nvml.is_some() {
                "NVML (temperature, power)"
            } else {
                "NVML unavailable"
            });
            parts.join("; ")
        }
        #[cfg(not(windows))]
        {
            "GPU metrics are Windows-only".to_owned()
        }
    }

    /// Reads the card once.
    pub fn sample(&mut self) -> Sample {
        #[cfg(windows)]
        {
            let mut sample = Sample::default();
            if let Some(pdh) = self.pdh.as_mut() {
                let (utilisation, vram) = pdh.sample(self.pid);
                sample.utilisation_pct = utilisation;
                sample.local_vram_bytes = vram;
            }
            if let Some(nvml) = self.nvml.as_mut() {
                let (temperature, power) = nvml.sample();
                sample.temperature_c = temperature;
                sample.power_w = power;
            }
            sample
        }
        #[cfg(not(windows))]
        {
            Sample::default()
        }
    }
}

#[cfg(windows)]
mod pdh {
    //! The Performance Data Helper counters Task Manager uses. Declared here
    //! rather than through a binding crate so the call shapes match
    //! `pdh.dll` exactly; every pointer is checked before it is read.

    #[link(name = "pdh")]
    unsafe extern "system" {
        fn PdhOpenQueryW(data_source: *const u16, user_data: usize, query: *mut isize) -> i32;
        fn PdhAddEnglishCounterW(
            query: isize,
            path: *const u16,
            user_data: usize,
            counter: *mut isize,
        ) -> i32;
        fn PdhCollectQueryData(query: isize) -> i32;
        fn PdhGetFormattedCounterArrayW(
            counter: isize,
            format: u32,
            size: *mut u32,
            count: *mut u32,
            items: *mut Item,
        ) -> i32;
        fn PdhCloseQuery(query: isize) -> i32;
    }

    /// `PDH_FMT_COUNTERVALUE`: a status word and a union whose largest member
    /// is a `double`.
    #[repr(C)]
    struct Value {
        status: u32,
        _padding: u32,
        double: f64,
    }

    /// `PDH_FMT_COUNTERVALUE_ITEM_W`: an instance name and its value.
    #[repr(C)]
    struct Item {
        name: *mut u16,
        value: Value,
    }

    const MORE_DATA: i32 = 0x8000_07D2u32 as i32;
    const DOUBLE: u32 = 0x0000_0200;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    pub struct Query {
        query: isize,
        engines: isize,
        memory: isize,
    }

    impl Query {
        pub fn open() -> Option<Self> {
            let mut query = 0isize;
            // SAFETY: a null data source asks for the real-time source, and
            // `query` is a valid out-pointer.
            if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
                return None;
            }
            let mut engines = 0isize;
            let mut memory = 0isize;
            let engine_path = wide(r"\GPU Engine(*)\Utilization Percentage");
            let memory_path = wide(r"\GPU Process Memory(*)\Local Usage");
            // SAFETY: the query is open and both paths are NUL-terminated; the
            // counters are out-pointers.
            let engine_ok =
                unsafe { PdhAddEnglishCounterW(query, engine_path.as_ptr(), 0, &mut engines) } == 0;
            // SAFETY: as above.
            let memory_ok =
                unsafe { PdhAddEnglishCounterW(query, memory_path.as_ptr(), 0, &mut memory) } == 0;
            if !engine_ok && !memory_ok {
                // SAFETY: the query was opened above and is closed once.
                unsafe { PdhCloseQuery(query) };
                return None;
            }
            Some(Self {
                query,
                engines: if engine_ok { engines } else { 0 },
                memory: if memory_ok { memory } else { 0 },
            })
        }

        fn items(&self, counter: isize) -> Option<Vec<(String, f64)>> {
            if counter == 0 {
                return None;
            }
            let mut size = 0u32;
            let mut count = 0u32;
            // SAFETY: the first call asks for the buffer size (a null buffer
            // with a zero size) and writes only the two out-parameters.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    counter,
                    DOUBLE,
                    &mut size,
                    &mut count,
                    std::ptr::null_mut(),
                )
            };
            if status != MORE_DATA || size == 0 || count == 0 {
                return None;
            }
            // A Vec<u64> has the alignment `PDH_FMT_COUNTERVALUE_ITEM_W`
            // needs; the byte length is what PDH reported.
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            // SAFETY: the buffer is at least `size` bytes, `size` and `count`
            // are the values PDH just wrote, and it fills the same array.
            let status = unsafe {
                PdhGetFormattedCounterArrayW(
                    counter,
                    DOUBLE,
                    &mut size,
                    &mut count,
                    buffer.as_mut_ptr().cast::<Item>(),
                )
            };
            if status != 0 {
                return None;
            }
            let items = buffer.as_ptr().cast::<Item>();
            let mut out = Vec::with_capacity(count as usize);
            for i in 0..count as usize {
                // SAFETY: PDH wrote `count` items into the buffer, and each
                // name is a NUL-terminated UTF-16 string it owns.
                let (name, value) = unsafe {
                    let item = &*items.add(i);
                    let mut len = 0usize;
                    while len < 512 && *item.name.add(len) != 0 {
                        len += 1;
                    }
                    let name = String::from_utf16_lossy(std::slice::from_raw_parts(item.name, len));
                    (name, item.value.double)
                };
                if value.is_finite() {
                    out.push((name, value));
                }
            }
            Some(out)
        }

        /// `(3D utilisation %, local VRAM bytes)` for `pid`.
        pub fn sample(&mut self, pid: u32) -> (Option<f64>, Option<u64>) {
            // SAFETY: the query is open (closed in Drop) and this is the
            // call that refreshes its counters.
            if unsafe { PdhCollectQueryData(self.query) } != 0 {
                return (None, None);
            }
            let wanted = format!("pid_{pid}_");
            let mut utilisation = None;
            if let Some(items) = self.items(self.engines) {
                let mut sum = 0.0;
                let mut seen = false;
                for (name, value) in items {
                    if name.contains(&wanted) && name.contains("engtype_3D") {
                        sum += value;
                        seen = true;
                    }
                }
                if seen {
                    utilisation = Some(sum.clamp(0.0, 100.0));
                }
            }
            let mut vram = None;
            if let Some(items) = self.items(self.memory) {
                let mut sum = 0.0f64;
                let mut seen = false;
                for (name, value) in items {
                    if name.contains(&wanted) {
                        sum += value;
                        seen = true;
                    }
                }
                if seen {
                    vram = Some(sum.max(0.0) as u64);
                }
            }
            (utilisation, vram)
        }
    }

    impl Drop for Query {
        fn drop(&mut self) {
            // SAFETY: the query was opened in `open` and is closed once.
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

#[cfg(windows)]
mod nvml {
    //! NVIDIA's management library, loaded from the driver that is already
    //! installed. Nothing is downloaded or installed; if the DLL is absent,
    //! the readings are unavailable.

    use std::ffi::c_void;

    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type Init = unsafe extern "system" fn() -> i32;
    type Shutdown = unsafe extern "system" fn() -> i32;
    type GetHandle = unsafe extern "system" fn(u32, *mut *mut c_void) -> i32;
    type GetTemperature = unsafe extern "system" fn(*mut c_void, u32, *mut u32) -> i32;
    type GetPower = unsafe extern "system" fn(*mut c_void, *mut u32) -> i32;

    #[repr(C)]
    struct Memory {
        total: u64,
        free: u64,
        used: u64,
    }

    type GetMemory = unsafe extern "system" fn(*mut c_void, *mut Memory) -> i32;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// `GetProcAddress` takes an ANSI name, not UTF-16.
    fn ansi(text: &str) -> Vec<u8> {
        text.bytes().chain([0]).collect()
    }

    pub struct Device {
        handle: *mut c_void,
        shutdown: Shutdown,
        get_temperature: GetTemperature,
        get_power: GetPower,
        get_memory: Option<GetMemory>,
    }

    impl Device {
        pub fn open() -> Option<Self> {
            let paths = [
                "nvml.dll",
                r"C:\Windows\System32\nvml.dll",
                r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll",
            ];
            let mut module = std::ptr::null_mut();
            for path in paths {
                let wide = wide(path);
                // SAFETY: the path is NUL-terminated and the handle is checked
                // before use.
                let loaded = unsafe { LoadLibraryW(wide.as_ptr()) };
                if !loaded.is_null() {
                    module = loaded;
                    break;
                }
            }
            if module.is_null() {
                return None;
            }
            // SAFETY: `module` is a live module handle; each symbol name is
            // NUL-terminated and the pointer is checked before transmuting.
            unsafe {
                let symbol = |name: &str| -> Option<*const ()> {
                    let name = ansi(name);
                    GetProcAddress(module, name.as_ptr()).map(|f| f as *const ())
                };
                let init: Init = std::mem::transmute::<*const (), Init>(symbol("nvmlInit_v2")?);
                let shutdown: Shutdown =
                    std::mem::transmute::<*const (), Shutdown>(symbol("nvmlShutdown")?);
                let get_handle: GetHandle = std::mem::transmute::<*const (), GetHandle>(symbol(
                    "nvmlDeviceGetHandleByIndex_v2",
                )?);
                let get_temperature: GetTemperature =
                    std::mem::transmute::<*const (), GetTemperature>(symbol(
                        "nvmlDeviceGetTemperature",
                    )?);
                let get_power: GetPower =
                    std::mem::transmute::<*const (), GetPower>(symbol("nvmlDeviceGetPowerUsage")?);
                let get_memory = symbol("nvmlDeviceGetMemoryInfo")
                    .map(|p| std::mem::transmute::<*const (), GetMemory>(p));
                if init() != 0 {
                    return None;
                }
                let mut handle = std::ptr::null_mut();
                if get_handle(0, &mut handle) != 0 || handle.is_null() {
                    shutdown();
                    return None;
                }
                Some(Self {
                    handle,
                    shutdown,
                    get_temperature,
                    get_power,
                    get_memory,
                })
            }
        }

        /// `(temperature °C, power W)`.
        pub fn sample(&mut self) -> (Option<u32>, Option<f64>) {
            let mut temperature = 0u32;
            // SAFETY: the handle is live and the out-pointer is valid.
            let temperature = (unsafe { (self.get_temperature)(self.handle, 0, &mut temperature) }
                == 0)
                .then_some(temperature);
            let mut milliwatts = 0u32;
            // SAFETY: as above.
            let power = (unsafe { (self.get_power)(self.handle, &mut milliwatts) } == 0)
                .then(|| f64::from(milliwatts) / 1000.0);
            (temperature, power)
        }

        /// Total local memory in bytes, when the symbol is present.
        #[allow(dead_code)]
        pub fn memory_total(&self) -> Option<u64> {
            let mut memory = Memory {
                total: 0,
                free: 0,
                used: 0,
            };
            let get = self.get_memory?;
            // SAFETY: the handle is live and `memory` is a valid out-pointer.
            (unsafe { get(self.handle, &mut memory) } == 0).then_some(memory.total)
        }
    }

    impl Drop for Device {
        fn drop(&mut self) {
            // SAFETY: the library was initialised in `open` and is shut down
            // once.
            unsafe { (self.shutdown)() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_with_no_reading_counts_as_missing_not_as_zero() {
        let mut totals = Totals::default();
        totals.add(Sample::default());
        assert_eq!(totals.samples, 1);
        assert_eq!(totals.missing, 1);
        assert_eq!(totals.utilisation_mean(), None);
        assert_eq!(totals.vram_mean(), None);
    }

    #[test]
    fn means_and_peaks_are_of_the_samples_that_had_a_reading() {
        let mut totals = Totals::default();
        totals.add(Sample {
            utilisation_pct: Some(40.0),
            local_vram_bytes: Some(1 << 30),
            temperature_c: Some(60),
            power_w: Some(200.0),
        });
        totals.add(Sample {
            utilisation_pct: Some(80.0),
            local_vram_bytes: Some(2 << 30),
            ..Sample::default()
        });
        assert_eq!(totals.utilisation_mean(), Some(60.0));
        assert_eq!(totals.utilisation_peak, 80.0);
        assert_eq!(totals.vram_peak, 2 << 30);
        assert_eq!(totals.temperature_mean(), Some(60.0));
        assert_eq!(totals.power_mean(), Some(200.0));
        assert_eq!(totals.temperature_samples, 1);
    }
}
