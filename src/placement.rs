use windows::Win32::{
    Foundation::{LPARAM, RECT},
    Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW},
};
use windows_core::BOOL;

pub type MonitorDevice = [u16; 32];

pub fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFOEXW> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of_val(&info) as u32;
    let ok = unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) }.as_bool();
    let work = info.monitorInfo.rcWork;
    (ok && work.right > work.left && work.bottom > work.top).then_some(info)
}

pub fn monitors() -> Vec<(HMONITOR, MONITORINFOEXW)> {
    type Entry = (HMONITOR, MONITORINFOEXW);
    unsafe extern "system" fn visit(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let entries = &mut *(data.0 as *mut Vec<Entry>);
        if let Some(info) = monitor_info(monitor) {
            entries.push((monitor, info));
        }
        true.into()
    }
    let mut entries: Vec<Entry> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(visit), LPARAM(&mut entries as *mut _ as isize)); }
    entries
}

pub fn find_monitor(device: &MonitorDevice) -> Option<(HMONITOR, MONITORINFOEXW)> {
    monitors().into_iter().find(|(_, info)| &info.szDevice == device)
}

pub fn monitor_name(device: &MonitorDevice) -> String {
    let length = device.iter().position(|&value| value == 0).unwrap_or(device.len());
    String::from_utf16_lossy(&device[..length])
}

/// Fit the outer frame in physical pixels, preserving its position if possible.
pub fn fit_frame(frame: RECT, work: RECT, center: bool) -> RECT {
    let work_width = (work.right - work.left).max(1);
    let work_height = (work.bottom - work.top).max(1);
    let width = (frame.right - frame.left).clamp(1, work_width);
    let height = (frame.bottom - frame.top).clamp(1, work_height);
    let left = if center { work.left + (work_width - width) / 2 } else { frame.left }
        .clamp(work.left, work.left + work_width - width);
    let top = if center { work.top + (work_height - height) / 2 } else { frame.top }
        .clamp(work.top, work.top + work_height - height);
    RECT { left, top, right: left + width, bottom: top + height }
}
pub fn content_size_for_work_area(work: RECT, dpi: u32) -> (f64,f64) { let scale=f64::from(dpi.max(96))/96.0; let w=f64::from((work.right-work.left).max(1))/scale; let h=f64::from((work.bottom-work.top).max(1))/scale; ((w-32.0).clamp(1.0,1080.0),(h-65.0).clamp(1.0,790.0)) }

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
        RECT { left, top, right, bottom }
    }

    #[test]
    fn small_secondary_screen_contains_oversized_frame() {
        let work = rect(-800, 40, 0, 540);
        assert_eq!(fit_frame(rect(0, 0, 1200, 900), work, true), work);
    }

    #[test]
    fn recovery_keeps_frame_on_original_screen() {
        let work = rect(2560, 0, 3360, 560);
        assert_eq!(fit_frame(rect(0, 90, 660, 760), work, false), rect(2560, 0, 3220, 560));
    }

    #[test]
    fn ordinary_user_position_is_preserved() {
        let work = rect(0, 0, 2048, 1104);
        let frame = rect(300, 110, 1200, 800);
        assert_eq!(fit_frame(frame, work, false), frame);
    }
    #[test] fn compact_work_area_returns_positive_dip_size(){let s=content_size_for_work_area(rect(0,0,640,440),144);assert!(s.0>0.&&s.1>0.&&s.0<=1080.&&s.1<=790.);}
    #[test] fn normal_work_area_caps_content(){assert_eq!(content_size_for_work_area(rect(0,0,2048,1104),96),(1080.,790.));}
}
