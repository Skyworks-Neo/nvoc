//! Windows Event Log GPU-instability queries for the audit guard.
//!
//! Mirrors the criteria used by `auto-optimizer/src/oc_scanner/windows_events.rs`
//! (and the instability thresholds in `pressure.rs`):
//! * System log events from provider `nvlddmkm` (plus `Display` 4101), and
//!   `Microsoft-Windows-DriverFrameworks-UserMode/Operational` events;
//! * event IDs 13/14/153/4101/10110/10111;
//! * XML payload classification: `FECS` exception, TDR ("Restarting TDR" /
//!   "Reset TDR" / "Resetting TDR" / "UCodeReset TDR"), and `GPUID:` token.
//!
//! The auto-optimizer kills a stressor on the first target-GPU event and uses
//! its >3 FECS / >6 TDR thresholds for the stronger PnP recovery step; the
//! read-only audit is stricter and aborts on any new target-GPU event.

use std::time::{SystemTime, UNIX_EPOCH};

/// One parsed Windows GPU instability event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowsGpuEvent {
    pub event_id: u32,
    pub provider: String,
    /// Raw `GPUID:` token from the XML (e.g. `100`), if present.
    pub gpu_id_raw: Option<String>,
    pub is_fecs: bool,
    pub is_tdr: bool,
    pub timestamp_ms: i128,
    pub detail: String,
}

impl WindowsGpuEvent {
    /// Auto-optimizer matching rule: events carrying no `GPUID` are
    /// system-wide and match; events with a GPUID must match the target GPU
    /// (the driver prints the handle in hex, while some payloads/tests use
    /// decimal — accept either interpretation).
    pub fn matches_target_gpu(&self, target_gpu_id: Option<u32>) -> bool {
        let Some(target) = target_gpu_id else {
            return true;
        };
        let Some(raw) = &self.gpu_id_raw else {
            return true;
        };
        gpuid_matches(raw, target)
    }

    pub fn report_line(&self) -> String {
        let provider = if self.provider.is_empty() {
            "nvlddmkm"
        } else {
            self.provider.as_str()
        };
        let kind = match (self.is_fecs, self.is_tdr) {
            (true, true) => "FECS/TDR",
            (true, false) => "FECS",
            (false, true) => "TDR",
            (false, false) => "GPU event",
        };
        let gpuid = self
            .gpu_id_raw
            .as_deref()
            .map(|value| format!(" GPUID={value}"))
            .unwrap_or_default();
        let detail = if self.detail.is_empty() {
            String::new()
        } else {
            format!(": {}", truncate_chars(&self.detail, 300))
        };
        format!("{provider} EventID={} {kind}{gpuid}{detail}", self.event_id)
    }
}

/// Injectable Windows Event Log query source (real OS backend by default;
/// tests supply fixtures).
pub trait WindowsGpuEventSource: Send + Sync {
    fn query(&self, start_ms: i128, end_ms: i128) -> Option<Vec<WindowsGpuEvent>>;
}

/// Real Windows Event Log backend. On non-Windows hosts `query` returns
/// `None` (the Linux journalctl/dmesg path handles those hosts).
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemWindowsGpuEventSource;

impl WindowsGpuEventSource for SystemWindowsGpuEventSource {
    fn query(&self, start_ms: i128, end_ms: i128) -> Option<Vec<WindowsGpuEvent>> {
        #[cfg(windows)]
        {
            query_windows_gpu_events_ms(start_ms, end_ms)
        }
        #[cfg(not(windows))]
        {
            let _ = (start_ms, end_ms);
            None
        }
    }
}

/// Current wall-clock time in Unix milliseconds.
pub(crate) fn current_unix_millis() -> i128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i128)
        .unwrap_or(0)
}

/// Parse the `--gpu` selector into the numeric GPU id used in event GPUIDs.
pub(crate) fn parse_gpu_selector_id(selector: &str) -> Option<u32> {
    let raw = selector.trim();
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok()
    } else {
        raw.parse::<u32>().ok()
    }
}

/// Derive the NVAPI/event GPU id (`(domain << 16) | (bus << 8)`) from an
/// `nvidia-smi` `pci.bus_id` value such as `00000000:01:00.0` or
/// `0000000F:01:00.0` (GB10 domain 0xF → `0xF0100`).
pub(crate) fn parse_pci_bus_gpu_id(pci_bus_id: &str) -> Option<u32> {
    crate::target::GpuId::from_pci_str(pci_bus_id.trim())
        .ok()
        .map(|id| id.0)
}

/// Resolve the event-GPUID target from the `--gpu` selector and the
/// `nvidia-smi` health rows' `pci.bus_id` values.
///
/// Values below 256 are NVML indices (matching `core::select_gpu_ids`) and
/// address the corresponding health row; values >= 256 are NVAPI GPU ids and
/// match a row whose PCI bus derives the same id. If the selector cannot be
/// mapped to one device, return `None` so callers fail closed instead of
/// silently guarding GPU 0. The production audit path binds the canonical
/// preflight GPU id directly; this helper is retained (and tested) as the
/// selector/PCI resolution reference.
#[cfg(test)]
pub(crate) fn resolve_target_gpu_id(
    selector: &str,
    device_bus_ids: &[Option<&str>],
) -> Option<u32> {
    let bus_gpu_id = |bus: Option<&str>| bus.and_then(parse_pci_bus_gpu_id);
    match parse_gpu_selector_id(selector) {
        Some(index) if index < 256 => device_bus_ids
            .get(index as usize)
            .copied()
            .flatten()
            .and_then(parse_pci_bus_gpu_id),
        Some(gpu_id) => {
            let matches_device = device_bus_ids
                .iter()
                .any(|bus| (*bus).and_then(parse_pci_bus_gpu_id) == Some(gpu_id));
            // An explicit numeric id that matches no health row must not be
            // rewritten to the sole row's id: that would guard a different
            // GPU while claiming to target the requested one. Callers with a
            // canonical preflight id bind it directly; fail closed here.
            if matches_device { Some(gpu_id) } else { None }
        }
        None => {
            if device_bus_ids.len() == 1 {
                bus_gpu_id(device_bus_ids[0])
            } else {
                None
            }
        }
    }
}

/// Check a raw `GPUID:` token against the target GPU id. The driver's
/// `nvlddmkm` XML prints the handle in hex (`GPUID:100` = 0x100 = 256), while
/// other payloads/examples use decimal; accept if either interpretation
/// matches.
pub(crate) fn gpuid_matches(raw: &str, target: u32) -> bool {
    let raw = raw.trim();
    let digits = raw
        .strip_prefix("0x")
        .or_else(|| raw.strip_prefix("0X"))
        .unwrap_or(raw);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    // Older payloads print only the bus-derived 16-bit handle (`0x100`) and
    // cannot encode a PCI domain; when the resolved target carries a nonzero
    // domain, also accept its legacy low-16-bit form (fail-closed over-match).
    let legacy_target = (target > 0xFFFF).then_some(target & 0xFFFF);
    if let Ok(hex) = u32::from_str_radix(digits, 16) {
        if hex == target || legacy_target == Some(hex) {
            return true;
        }
    }
    if digits.bytes().all(|b| b.is_ascii_digit()) {
        if let Ok(dec) = digits.parse::<u32>() {
            if dec == target || legacy_target == Some(dec) {
                return true;
            }
        }
    }
    false
}

/// Parse one event XML document from the given Windows Event Log channel.
/// Returns `None` for unrelated providers/log entries (System ID 14 can be
/// emitted by Wininit, etc.) and malformed XML.
#[cfg(any(windows, test))]
pub(crate) fn parse_event_xml(log: &str, xml: &str) -> Option<WindowsGpuEvent> {
    let timestamp_ms = parse_windows_event_time_ms(attribute_value(xml, "SystemTime")?)?;
    let event_id = event_id(xml)?;
    let provider = provider_name(xml)?;
    if !provider_log_matches(log, &provider, event_id) {
        return None;
    }

    let lower = xml.to_ascii_lowercase();
    let detail = event_detail(xml);
    let is_fecs = lower.contains("fecs");
    let is_tdr = lower.contains("tdr") || matches!(event_id, 14 | 153 | 4101);
    Some(WindowsGpuEvent {
        event_id,
        provider,
        gpu_id_raw: gpu_id_raw(xml),
        is_fecs,
        is_tdr,
        timestamp_ms,
        detail,
    })
}

#[cfg(any(windows, test))]
fn provider_log_matches(log: &str, provider: &str, event_id: u32) -> bool {
    if log.eq_ignore_ascii_case("System") {
        return provider.eq_ignore_ascii_case("nvlddmkm")
            || (provider.eq_ignore_ascii_case("Display") && event_id == 4101);
    }
    if log.to_ascii_lowercase().contains("driverframeworks") {
        return provider.eq_ignore_ascii_case("nvlddmkm")
            || provider.to_ascii_lowercase().contains("driverframeworks");
    }
    provider.eq_ignore_ascii_case("nvlddmkm")
}

#[cfg(any(windows, test))]
fn provider_name(xml: &str) -> Option<String> {
    let start = xml.find("<Provider")?;
    let tag_rest = &xml[start..];
    let end = tag_rest.find('>')?;
    let tag = &tag_rest[..=end];
    attribute_value(tag, "Name").map(|value| value.to_string())
}

#[cfg(any(windows, test))]
fn event_id(xml: &str) -> Option<u32> {
    let tag_start = xml.find("<EventID")?;
    let value_start = xml[tag_start..].find('>')? + tag_start + 1;
    let value_end = xml[value_start..].find('<')? + value_start;
    xml[value_start..value_end].trim().parse().ok()
}

#[cfg(any(windows, test))]
fn gpu_id_raw(xml: &str) -> Option<String> {
    let lower = xml.to_ascii_lowercase();
    let marker = lower.find("gpuid:")?;
    let rest = xml[marker + "gpuid:".len()..].trim_start();
    let end = rest
        .find(|ch: char| !ch.is_ascii_hexdigit())
        .unwrap_or(rest.len());
    if end == 0 {
        None
    } else {
        Some(rest[..end].to_string())
    }
}

#[cfg(any(windows, test))]
fn event_detail(xml: &str) -> String {
    let mut parts = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<Data>") {
        let after = &rest[start + "<Data>".len()..];
        let Some(end) = after.find("</Data>") else {
            break;
        };
        let text = decode_xml_entities(after[..end].trim());
        if !text.is_empty() {
            parts.push(text);
        }
        rest = &after[end + "</Data>".len()..];
    }
    parts.join(" | ")
}

#[cfg(any(windows, test))]
fn decode_xml_entities(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("\r", " ")
        .replace('\n', " ")
}

#[cfg(any(windows, test))]
fn attribute_value<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let value_start = xml.find(name)? + name.len();
    let after_name = xml[value_start..].trim_start();
    let after_equals = after_name.strip_prefix('=')?.trim_start();
    let quote = after_equals.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let raw_value = &after_equals[quote.len_utf8()..];
    let value_end = raw_value.find(quote)?;
    Some(&raw_value[..value_end])
}

#[cfg(any(windows, test))]
fn parse_windows_event_time_ms(value: &str) -> Option<i128> {
    let year = parse_digits(value, 0, 4)? as i32;
    expect_byte(value, 4, b'-')?;
    let month = parse_digits(value, 5, 7)?;
    expect_byte(value, 7, b'-')?;
    let day = parse_digits(value, 8, 10)?;
    expect_byte(value, 10, b'T')?;
    let hour = parse_digits(value, 11, 13)?;
    expect_byte(value, 13, b':')?;
    let minute = parse_digits(value, 14, 16)?;
    expect_byte(value, 16, b':')?;
    let second = parse_digits(value, 17, 19)?;

    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }

    let mut millis = 0i128;
    let tail = value.get(19..)?;
    let timezone = if let Some(fraction) = tail.strip_prefix('.') {
        let digit_count = fraction
            .bytes()
            .take_while(u8::is_ascii_digit)
            .take(3)
            .count();
        let digits = &fraction[..digit_count];
        millis = match digit_count {
            0 => 0,
            1 => digits.parse::<i128>().ok()? * 100,
            2 => digits.parse::<i128>().ok()? * 10,
            _ => digits.parse::<i128>().ok()?,
        };
        &fraction[fraction.bytes().take_while(u8::is_ascii_digit).count()..]
    } else {
        tail
    };
    if timezone != "Z" {
        return None;
    }

    let days = days_from_civil(year, month, day);
    let seconds =
        days as i128 * 86_400 + hour as i128 * 3_600 + minute as i128 * 60 + second as i128;
    Some(seconds * 1_000 + millis)
}

#[cfg(any(windows, test))]
fn parse_digits(value: &str, start: usize, end: usize) -> Option<u32> {
    let digits = value.get(start..end)?;
    if digits.bytes().all(|ch| ch.is_ascii_digit()) {
        digits.parse().ok()
    } else {
        None
    }
}

#[cfg(any(windows, test))]
fn expect_byte(value: &str, index: usize, expected: u8) -> Option<()> {
    (value.as_bytes().get(index).copied()? == expected).then_some(())
}

#[cfg(any(windows, test))]
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = year - i32::from(month <= 2);
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let month = month as i32;
    let doy = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day as i32 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe - 719_468) as i64
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    text.chars().take(limit).collect()
}

#[cfg(windows)]
const EVENT_QUERY: &str = "*[System[(EventID=153 or EventID=13 or EventID=14 or EventID=4101 or EventID=10110 or EventID=10111)]]";
#[cfg(windows)]
const EVENT_LOGS: [&str; 2] = [
    "System",
    "Microsoft-Windows-DriverFrameworks-UserMode/Operational",
];

#[cfg(windows)]
fn query_windows_gpu_events_ms(start_ms: i128, end_ms: i128) -> Option<Vec<WindowsGpuEvent>> {
    if end_ms < start_ms {
        return Some(Vec::new());
    }
    // The System log carries the nvlddmkm TDR events, so its query is
    // required; the DriverFrameworks operational log is optional (some
    // systems do not expose it).
    let mut events = query_log_events(EVENT_LOGS[0], start_ms, end_ms)?;
    if let Some(mut extra) = query_log_events(EVENT_LOGS[1], start_ms, end_ms) {
        events.append(&mut extra);
    }
    Some(events)
}

#[cfg(windows)]
fn query_log_events(log: &str, start_ms: i128, end_ms: i128) -> Option<Vec<WindowsGpuEvent>> {
    use std::iter::once;
    use windows_sys::Win32::Foundation::{ERROR_NO_MORE_ITEMS, GetLastError};
    use windows_sys::Win32::System::EventLog::{
        EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection,
    };

    struct EvtHandle(EVT_HANDLE);

    impl Drop for EvtHandle {
        fn drop(&mut self) {
            if self.0 != 0 {
                // SAFETY: The handle comes from a successful Windows Event Log API call.
                unsafe {
                    EvtClose(self.0);
                }
            }
        }
    }

    let log_wide = wide_null(log);
    let query_wide = EVENT_QUERY
        .encode_utf16()
        .chain(once(0))
        .collect::<Vec<_>>();
    // SAFETY: Pointers are valid NUL-terminated UTF-16 strings for the duration of the call.
    let query_handle = unsafe {
        EvtQuery(
            0,
            log_wide.as_ptr(),
            query_wide.as_ptr(),
            EvtQueryChannelPath | EvtQueryReverseDirection,
        )
    };
    if query_handle == 0 {
        return None;
    }
    let query_handle = EvtHandle(query_handle);
    let mut events = Vec::new();

    loop {
        let mut handles: [EVT_HANDLE; 16] = [0; 16];
        let mut returned = 0u32;
        // SAFETY: `handles` is a valid output buffer and `returned` is a valid out pointer.
        let ok = unsafe {
            EvtNext(
                query_handle.0,
                handles.len() as u32,
                handles.as_mut_ptr(),
                0,
                0,
                &mut returned,
            )
        };
        if ok == 0 {
            // Capture the error before closing any returned handles (EvtClose
            // may overwrite the thread's last-error value).
            // SAFETY: GetLastError has no preconditions.
            let error = unsafe { GetLastError() };
            for handle in handles.iter().take(returned as usize).copied() {
                drop(EvtHandle(handle));
            }
            if error == ERROR_NO_MORE_ITEMS {
                break;
            }
            // Any other EvtNext failure must fail closed instead of returning
            // a silently truncated event list as if the log were clean.
            return None;
        }

        let mut reached_older_event = false;
        for handle in handles.iter().take(returned as usize).copied() {
            let event_handle = EvtHandle(handle);
            if reached_older_event {
                continue;
            }
            let Some(xml) = render_event_xml(event_handle.0) else {
                continue;
            };
            // Apply the time window before provider filtering so unrelated
            // System providers with the same event ID cannot force a walk
            // through the entire historical log.
            let Some(timestamp_ms) =
                attribute_value(&xml, "SystemTime").and_then(parse_windows_event_time_ms)
            else {
                continue;
            };
            if timestamp_ms > end_ms {
                continue;
            }
            if timestamp_ms < start_ms {
                reached_older_event = true;
                continue;
            }
            let Some(event) = parse_event_xml(log, &xml) else {
                continue;
            };
            events.push(event);
        }

        if reached_older_event {
            break;
        }
    }
    Some(events)
}

#[cfg(windows)]
fn render_event_xml(handle: windows_sys::Win32::System::EventLog::EVT_HANDLE) -> Option<String> {
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, GetLastError};
    use windows_sys::Win32::System::EventLog::{EvtRender, EvtRenderEventXml};

    let mut buffer_used = 0u32;
    let mut property_count = 0u32;
    // SAFETY: The zero-sized probe call follows the documented EvtRender pattern.
    let ok = unsafe {
        EvtRender(
            0,
            handle,
            EvtRenderEventXml,
            0,
            std::ptr::null_mut(),
            &mut buffer_used,
            &mut property_count,
        )
    };
    // SAFETY: GetLastError has no preconditions.
    if ok != 0 || unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER || buffer_used == 0 {
        return None;
    }

    let mut buffer = vec![0u16; buffer_used.div_ceil(2) as usize];
    // SAFETY: `buffer` has at least `buffer_used` bytes and all out pointers are valid.
    let ok = unsafe {
        EvtRender(
            0,
            handle,
            EvtRenderEventXml,
            buffer_used,
            buffer.as_mut_ptr().cast(),
            &mut buffer_used,
            &mut property_count,
        )
    };
    if ok == 0 {
        return None;
    }

    let len = buffer
        .iter()
        .position(|ch| *ch == 0)
        .unwrap_or(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..len]))
}

#[cfg(windows)]
fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NVLD_XML: &str = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='nvlddmkm'/><EventID Qualifiers='0'>153</EventID><TimeCreated SystemTime='2026-12-15T14:27:10.9160100Z'/><Channel>System</Channel></System><EventData><Data>\Device\Video8</Data><Data>Reset TDR occurred on GPUID:100</Data></EventData></Event>"#;

    #[test]
    fn parses_real_nvlddmkm_tdr_xml() {
        let event = parse_event_xml("System", NVLD_XML).expect("TDR event parses");
        assert_eq!(event.event_id, 153);
        assert_eq!(event.provider, "nvlddmkm");
        assert_eq!(event.gpu_id_raw.as_deref(), Some("100"));
        assert!(event.is_tdr);
        assert!(!event.is_fecs);
        assert_eq!(event.timestamp_ms, 1_797_344_830_916);
        assert!(event.detail.contains("Reset TDR"));
        // Hex GPUID `100` matches GPU id 0x100 = 256.
        assert!(event.matches_target_gpu(Some(0x100)));
        assert!(!event.matches_target_gpu(Some(0x200)));
    }

    #[test]
    fn rejects_unrelated_system_provider_with_same_event_id() {
        let xml = r#"<Event><System><Provider Name='Microsoft-Windows-Wininit'/><EventID>14</EventID><TimeCreated SystemTime='2026-12-15T14:27:10.9160100Z'/></System></Event>"#;
        assert!(parse_event_xml("System", xml).is_none());
    }

    #[test]
    fn classifies_fecs_and_resetting_tdr_variants() {
        let fecs = r#"<Event><System><Provider Name='nvlddmkm'/><EventID>13</EventID><TimeCreated SystemTime='2026-07-25T11:22:33.456Z'/></System><EventData><Data>Graphics FECS Exception at GPUID: 512</Data></EventData></Event>"#;
        let fecs = parse_event_xml("System", fecs).unwrap();
        assert!(fecs.is_fecs);
        assert!(!fecs.is_tdr);
        assert!(fecs.matches_target_gpu(Some(512)));

        let resetting = r#"<Event><System><Provider Name='nvlddmkm'/><EventID>153</EventID><TimeCreated SystemTime='2026-07-25T11:22:33.4Z'/></System><EventData><Data>Resetting TDR occurred on GPUID:100</Data></EventData></Event>"#;
        let resetting = parse_event_xml("System", resetting).unwrap();
        assert!(resetting.is_tdr);
    }

    #[test]
    fn parses_event14_gsp_dump_detail_with_ucodereset_tdr() {
        let gsp_dump = r#"<Event xmlns='http://schemas.microsoft.com/win/2004/08/events/event'><System><Provider Name='nvlddmkm'/><EventID Qualifiers='49322'>14</EventID><Version>0</Version><Level>2</Level><TimeCreated SystemTime='2026-12-15T14:22:26.5095537Z'/><Channel>System</Channel></System><EventData><Data>\Device\Video8</Data><Data>32575b7c 000060d8 00000000 202f33f0 202f3460 202f34d2 202e6a4a 202e75b4</Data><Binary>0000000002003000000000000E00AAC0000000000000000000000000000000000000000000000000</Binary></EventData></Event>"#;
        let event = parse_event_xml("System", gsp_dump).expect("Event 14 parses");
        assert_eq!(event.event_id, 14);
        assert_eq!(event.provider, "nvlddmkm");
        assert!(event.is_tdr);
        assert!(event.detail.contains(r"\Device\Video8"));
        assert!(
            event.detail.contains(
                "32575b7c 000060d8 00000000 202f33f0 202f3460 202f34d2 202e6a4a 202e75b4"
            )
        );

        let reset = r#"<Event><System><Provider Name='nvlddmkm'/><EventID>153</EventID><TimeCreated SystemTime='2026-12-15T14:22:26.5095537Z'/></System><EventData><Data>\Device\Video8</Data><Data>UCodeReset TDR occurred on GPUID:100</Data></EventData></Event>"#;
        let reset = parse_event_xml("System", reset).expect("Event 153 parses");
        assert!(reset.is_tdr);
        assert_eq!(reset.gpu_id_raw.as_deref(), Some("100"));
        assert!(reset.matches_target_gpu(Some(0x100)));
    }

    #[test]
    fn parses_provider_display_4101_and_driverframework_log() {
        let display = r#"<Event><System><Provider Name='Display'/><EventID>4101</EventID><TimeCreated SystemTime='2026-07-25T11:22:33Z'/></System><EventData><Data>Display driver nvlddmkm stopped responding and has successfully recovered.</Data></EventData></Event>"#;
        let event = parse_event_xml("System", display).unwrap();
        assert!(event.is_tdr);
        assert!(event.matches_target_gpu(Some(0x100)));

        let framework = r#"<Event><System><Provider Name='Microsoft-Windows-DriverFrameworks-UserMode'/><EventID>10110</EventID><TimeCreated SystemTime='2026-07-25T11:22:33Z'/></System><EventData><Data>\Device\Video3</Data></EventData></Event>"#;
        assert!(
            parse_event_xml(
                "Microsoft-Windows-DriverFrameworks-UserMode/Operational",
                framework
            )
            .is_some()
        );
        assert!(parse_event_xml("System", framework).is_none());
    }

    #[test]
    fn parses_selector_and_pci_bus_ids() {
        assert_eq!(parse_gpu_selector_id("0x0100"), Some(0x100));
        assert_eq!(parse_gpu_selector_id("256"), Some(256));
        assert_eq!(parse_pci_bus_gpu_id("00000000:01:00.0"), Some(0x100));
        assert_eq!(parse_pci_bus_gpu_id("0000:0A:00.0"), Some(0xA00));
        assert_eq!(parse_pci_bus_gpu_id("0000000F:01:00.0"), Some(0xF0100));
        assert!(gpuid_matches("256", 256));
        assert!(gpuid_matches("100", 0x100));
        assert!(gpuid_matches("100", 0xF0100));
        assert!(gpuid_matches("256", 0xF0100));
        assert!(!gpuid_matches("abc", 0x100));
        assert!(!gpuid_matches("200", 0xF0100));
    }

    #[test]
    fn resolves_target_gpu_from_selector_index_and_bus_ids() {
        let two = [Some("00000000:01:00.0"), Some("00000000:02:00.0")];
        // Values below 256 are NVML indices.
        assert_eq!(resolve_target_gpu_id("0", &two), Some(0x100));
        assert_eq!(resolve_target_gpu_id("1", &two), Some(0x200));
        // Values >= 256 are NVAPI GPU ids matched against PCI buses.
        assert_eq!(resolve_target_gpu_id("0x0100", &two), Some(0x100));
        assert_eq!(resolve_target_gpu_id("0x0200", &two), Some(0x200));
        // An unmappable id on a multi-GPU host matches all GPUs (fail-closed).
        assert_eq!(resolve_target_gpu_id("0xF0100", &two), None);
        assert_eq!(resolve_target_gpu_id("1", &two[..1]), None);

        let one = [Some("00000000:01:00.0")];
        // A non-matching numeric id is never rewritten to the sole row's id
        // (that could guard the wrong GPU); only an unparsable placeholder
        // selector may refine from the single row.
        assert_eq!(resolve_target_gpu_id("0xF0100", &one), None);
        assert_eq!(resolve_target_gpu_id("not-a-gpu-id", &one), Some(0x100));
        assert_eq!(resolve_target_gpu_id("not-a-gpu-id", &two), None);
    }
}
