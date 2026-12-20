//! 只读取操作系统提供的电源状态。没有可用读数时保留上一已确认状态。

#[cfg(target_os = "macos")]
pub(super) fn low_battery() -> Option<bool> {
    use std::ffi::{c_char, c_void};
    use std::ptr::null;

    type Ref = *const c_void;

    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSCopyPowerSourcesInfo() -> Ref;
        fn IOPSCopyPowerSourcesList(snapshot: Ref) -> Ref;
        fn IOPSGetPowerSourceDescription(snapshot: Ref, source: Ref) -> Ref;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(value: Ref);
        fn CFArrayGetCount(array: Ref) -> isize;
        fn CFArrayGetValueAtIndex(array: Ref, index: isize) -> Ref;
        fn CFDictionaryGetValue(dictionary: Ref, key: Ref) -> Ref;
        fn CFStringCreateWithCString(allocator: Ref, value: *const c_char, encoding: u32) -> Ref;
        fn CFEqual(left: Ref, right: Ref) -> u8;
        fn CFGetTypeID(value: Ref) -> usize;
        fn CFNumberGetTypeID() -> usize;
        fn CFNumberGetValue(number: Ref, kind: isize, out: *mut c_void) -> u8;
    }

    struct Owned(Ref);
    impl Owned {
        fn new(value: Ref) -> Option<Self> {
            (!value.is_null()).then(|| Self(value))
        }
    }
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: Owned accepts non-null results from Create/Copy calls and releases once.
            unsafe { CFRelease(self.0) };
        }
    }

    // SAFETY: Every borrowed item belongs to the live IOPS snapshot or a live CF array.
    // Numeric values are type-checked and the output matches kCFNumberSInt32Type.
    unsafe {
        let string = |value: &std::ffi::CStr| {
            Owned::new(CFStringCreateWithCString(
                null(),
                value.as_ptr(),
                0x0800_0100,
            ))
        };
        let snapshot = Owned::new(IOPSCopyPowerSourcesInfo())?;
        let sources = Owned::new(IOPSCopyPowerSourcesList(snapshot.0))?;
        let type_key = string(c"Type")?;
        let internal = string(c"InternalBattery")?;
        let state_key = string(c"Power Source State")?;
        let battery = string(c"Battery Power")?;
        let charge = string(c"Current Capacity")?;
        let capacity = string(c"Max Capacity")?;
        for index in 0..CFArrayGetCount(sources.0) {
            let item = CFArrayGetValueAtIndex(sources.0, index);
            let details = IOPSGetPowerSourceDescription(snapshot.0, item);
            if details.is_null() {
                continue;
            }
            let get = |key: &Owned| CFDictionaryGetValue(details, key.0);
            let kind = get(&type_key);
            if kind.is_null() || CFEqual(kind, internal.0) == 0 {
                continue;
            }
            let state = get(&state_key);
            if state.is_null() {
                return None;
            }
            if CFEqual(state, battery.0) == 0 {
                return Some(false);
            }
            let number = |value: Ref| {
                if value.is_null() || CFGetTypeID(value) != CFNumberGetTypeID() {
                    return None;
                }
                let mut out = 0i32;
                (CFNumberGetValue(value, 3, (&mut out as *mut i32).cast()) != 0).then_some(out)
            };
            let current = number(get(&charge))?;
            let maximum = number(get(&capacity))?;
            return (current >= 0 && maximum > 0)
                .then(|| i64::from(current) * 100 <= i64::from(maximum) * 20);
        }
        Some(false)
    }
}

#[cfg(windows)]
pub(super) fn low_battery() -> Option<bool> {
    #[repr(C)]
    struct SystemPowerStatus {
        ac_line_status: u8,
        battery_flag: u8,
        battery_life_percent: u8,
        system_status_flag: u8,
        battery_life_time: u32,
        battery_full_life_time: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
    }

    let mut status = std::mem::MaybeUninit::uninit();
    // SAFETY: The native function writes one SYSTEM_POWER_STATUS on successful return.
    let status = unsafe {
        if GetSystemPowerStatus(status.as_mut_ptr()) == 0 {
            return None;
        }
        status.assume_init()
    };
    if status.ac_line_status == 1 || status.battery_flag & 128 != 0 && status.battery_flag != 255 {
        Some(false)
    } else if status.ac_line_status == 0 && status.battery_life_percent <= 100 {
        Some(status.battery_life_percent <= 20)
    } else {
        None
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub(super) fn low_battery() -> Option<bool> {
    None
}
