//! Velota Fuzzy 63 V2 (VID 0x373B, PID 0x12A6) BITYUAN HID profile switcher.
//! Protocol on collection FF60:0061 (ReportID 0x00, 385-byte reports):
//!   Get profile: [0x00, 0x02, 0x96, 0x23, 0x00...] -> reply [0x00, 0x02, 0x96, 0x23, profile, ...]
//!   Set profile: [0x00, 0x03, 0x96, 0x23, profile, 0x00...]

use crate::hid::{self, HidDevice, HidInfo};
use crate::log;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const FUZZY_VID: u16 = 0x373B;
const FUZZY_PID: u16 = 0x12A6;
const FUZZY_USAGE_PAGE: u16 = 0xFF60;
const FUZZY_USAGE: u16 = 0x0061;

const REPORT_ID: u8 = 0x00;
const CMD_GET_VALUE: u8 = 0x02;
const CMD_SET_VALUE: u8 = 0x03;
const CUSTOM_ID: u8 = 0x96;
const SUB_PROFILE: u8 = 0x23;
const TIMEOUT_MS: u64 = 600;

static FUZZY_IO_LOCK: Mutex<()> = Mutex::new(());
static FUZZY_STATE: Mutex<FuzzyState> = Mutex::new(FuzzyState { connected: false, profile: -1 });

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FuzzyState {
    pub connected: bool,
    /// Active onboard profile index (0 = Profile 1 / Game mode, 1 = Profile 2 / Daily mode, -1 = unknown).
    pub profile: i32,
}

pub fn cached_fuzzy_state() -> FuzzyState {
    *FUZZY_STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn store_fuzzy_state(state: FuzzyState) {
    *FUZZY_STATE.lock().unwrap_or_else(|e| e.into_inner()) = state;
}

fn find_collection() -> Option<HidInfo> {
    hid::enumerate(|v, p| v == FUZZY_VID && p == FUZZY_PID)
        .into_iter()
        .find(|i| !i.access_denied && i.usage_page == FUZZY_USAGE_PAGE && i.usage == FUZZY_USAGE && i.output_length >= 32 && i.input_length >= 32)
}

fn exchange(dev: &HidDevice, cmd: u8, payload: &[u8]) -> Option<Vec<u8>> {
    dev.flush();
    if !dev.write(payload, TIMEOUT_MS as u32).ok()? {
        return None;
    }
    let deadline = Instant::now() + Duration::from_millis(TIMEOUT_MS);
    while Instant::now() < deadline {
        let left = deadline.saturating_duration_since(Instant::now()).as_millis().max(1) as u32;
        let resp = dev.read(left).ok().flatten()?;
        if resp.len() >= 5 && resp[1] == cmd && resp[2] == CUSTOM_ID && resp[3] == SUB_PROFILE {
            return Some(resp);
        }
    }
    None
}

fn query_profile(dev: &HidDevice) -> Option<i32> {
    let req = [REPORT_ID, CMD_GET_VALUE, CUSTOM_ID, SUB_PROFILE];
    let resp = exchange(dev, CMD_GET_VALUE, &req)?;
    Some(resp[4] as i32)
}

pub fn read_fuzzy_state() -> FuzzyState {
    let _guard = FUZZY_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(info) = find_collection() else {
        let s = FuzzyState { connected: false, profile: -1 };
        store_fuzzy_state(s);
        return s;
    };
    let profile = HidDevice::open(&info).ok().and_then(|dev| query_profile(&dev)).unwrap_or_else(|| {
        let prev = cached_fuzzy_state();
        if prev.connected { prev.profile } else { -1 }
    });
    let s = FuzzyState { connected: true, profile };
    store_fuzzy_state(s);
    s
}

pub fn set_fuzzy_profile(profile: u8) -> Result<FuzzyState, ()> {
    let _guard = FUZZY_IO_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let info = find_collection().ok_or(())?;
    let dev = HidDevice::open(&info).map_err(|_| ())?;
    let req = [REPORT_ID, CMD_SET_VALUE, CUSTOM_ID, SUB_PROFILE, profile];
    let _ = exchange(&dev, CMD_SET_VALUE, &req).ok_or(())?;
    std::thread::sleep(Duration::from_millis(120));
    let confirmed = query_profile(&dev).unwrap_or(profile as i32);
    let s = FuzzyState { connected: true, profile: confirmed };
    store_fuzzy_state(s);
    log::write(&format!("Velota Fuzzy 63 V2: switched onboard profile -> {}", confirmed + 1));
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_protocol_constants() {
        assert_eq!(CMD_GET_VALUE, 0x02);
        assert_eq!(CMD_SET_VALUE, 0x03);
        assert_eq!(CUSTOM_ID, 0x96);
        assert_eq!(SUB_PROFILE, 0x23);
    }
}
