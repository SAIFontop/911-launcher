//! Step 1: read a minidump with `minidump` + `minidump-processor` (no symbols, no network).

use std::path::Path;

use minidump::{Minidump, MinidumpModuleList, MinidumpSystemInfo, Module};
use minidump_processor::ProcessState;
use minidump_unwind::{simple_symbol_supplier, FrameTrust, Symbolizer};

use crate::model::{DumpSummary, Frame, LoadedModule, MemoryState};
use crate::modules::ModuleClassifier;

/// Frames kept from the crashing thread.
pub const MAX_FRAMES: usize = 48;

/// `MINIDUMP_STREAM_TYPE` values the `minidump` crate does not parse.
const SYSTEM_MEMORY_INFO_STREAM: u32 = 21;
const PROCESS_VM_COUNTERS_STREAM: u32 = 22;

#[derive(Debug)]
pub struct DumpAnalysis {
    pub summary: DumpSummary,
    pub memory: MemoryState,
    /// Exception code as a number, for the signature and KB.
    pub code: u32,
    /// Offset of the exception inside `summary.module`.
    pub offset: Option<u64>,
    /// Dump creation time (Unix ms), from the header.
    pub time_ms: Option<i64>,
}

pub fn hex(v: u64) -> String {
    format!("{v:#x}")
}

/// Analyse a minidump file. Blocking (runs the async processor on the current thread):
/// call it from `spawn_blocking`.
pub fn analyze_path(path: &Path, classifier: &ModuleClassifier) -> Result<DumpAnalysis, String> {
    let dump = Minidump::read_path(path).map_err(|e| format!("not a readable minidump: {e}"))?;
    analyze(&dump, classifier)
}

pub fn analyze<'a, T>(dump: &Minidump<'a, T>, classifier: &ModuleClassifier) -> Result<DumpAnalysis, String>
where
    T: std::ops::Deref<Target = [u8]> + 'a,
{
    // Raw streams first: they are enough for the exception, the module list and memory.
    // The processor (stack walk) needs a thread list; a dump without one still gets a report.
    let raw_exc = dump
        .get_stream::<minidump::MinidumpException>()
        .map_err(|e| format!("the dump has no exception stream: {e}"))?;
    let rec = &raw_exc.raw.exception_record;
    let code = rec.exception_code;
    let exc_addr = rec.exception_address;
    let sys = dump.get_stream::<MinidumpSystemInfo>().ok();

    let module_list: MinidumpModuleList = dump.get_stream::<MinidumpModuleList>().unwrap_or_default();
    let fault_module = module_list.module_at_address(exc_addr);
    let module_name = fault_module.map(|m| file_name(&m.name));
    let offset = fault_module.map(|m| exc_addr - m.raw.base_of_image);

    // Access violations carry [kind, address] (kind 0 read, 1 write, 8 DEP/execute).
    let (access, access_address) = if code == 0xC000_0005 && rec.number_parameters >= 2 {
        let kind = match rec.exception_information[0] {
            0 => "read",
            1 => "write",
            8 => "execute",
            _ => "unknown",
        };
        (Some(kind.to_string()), Some(hex(rec.exception_information[1])))
    } else {
        (None, None)
    };

    let modules: Vec<LoadedModule> = module_list
        .by_addr()
        .map(|m| {
            let name = file_name(&m.name);
            let (path_kind, category, flag) = classifier.classify(&m.name);
            LoadedModule {
                name,
                path_kind,
                category,
                version: m.version().map(|v| v.into_owned()),
                base: hex(m.raw.base_of_image),
                size: m.raw.size_of_image,
                flag,
            }
        })
        .collect();
    let module_category = fault_module.map(|m| classifier.classify(&m.name).1);

    let mut unloaded: Vec<String> = dump
        .get_stream::<minidump::MinidumpUnloadedModuleList>()
        .map(|u| u.iter().map(|m| file_name(&m.name)).collect())
        .unwrap_or_default();
    unloaded.sort();
    unloaded.dedup();

    let symbolizer = Symbolizer::new(simple_symbol_supplier(Vec::new()));
    let state: Option<ProcessState> = futures::executor::block_on(minidump_processor::process_minidump(dump, &symbolizer)).ok();

    let exception_name = match (&state, &sys) {
        (Some(st), _) if st.exception_info.is_some() => st.exception_info.as_ref().unwrap().reason.to_string(),
        (_, Some(sys)) => raw_exc.get_crash_reason(sys.os, sys.cpu).to_string(),
        _ => format!("{code:#010x}"),
    };

    let crashing = state.as_ref().and_then(|st| st.requesting_thread.and_then(|i| st.threads.get(i)));
    let stack = crashing
        .map(|t| {
            t.frames
                .iter()
                .take(MAX_FRAMES)
                .map(|f| {
                    let (module, offset) = match &f.module {
                        Some(m) => (Some(file_name(&m.name)), f.instruction - m.raw.base_of_image),
                        None => (None, f.instruction),
                    };
                    Frame { module, offset: hex(offset), trust: trust_name(f.trust).to_string() }
                })
                .collect()
        })
        .unwrap_or_default();
    let crashing_thread = crashing.map(|t| t.thread_id).or(Some(raw_exc.thread_id));

    let os = state
        .as_ref()
        .and_then(|st| st.system_info.os_version.as_ref().map(|v| format!("{} {}", st.system_info.os.long_name(), v)))
        .or_else(|| sys.as_ref().map(|s| s.os.long_name().to_string()));
    let cpu_count = sys.as_ref().map(|s| u32::from(s.raw.number_of_processors));

    let header_secs = u64::from(dump.header.time_date_stamp);
    let time_ms = (header_secs > 0).then(|| (header_secs * 1000) as i64);
    let process_uptime_s = dump
        .get_stream::<minidump::MinidumpMiscInfo>()
        .ok()
        .and_then(|mi| mi.process_create_time())
        .and_then(|c| std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(header_secs))?.duration_since(c).ok())
        .filter(|_| header_secs > 0)
        .map(|d| d.as_secs() as u32);

    let mut memory = MemoryState::default();
    if let Ok(raw) = dump.get_raw_stream(SYSTEM_MEMORY_INFO_STREAM) {
        parse_system_memory(raw, &mut memory);
    }
    if let Ok(raw) = dump.get_raw_stream(PROCESS_VM_COUNTERS_STREAM) {
        parse_vm_counters(raw, &mut memory);
    }

    let summary = DumpSummary {
        exception_code: format!("{code:#010X}").replace("0X", "0x"),
        exception_name,
        exception_address: hex(exc_addr),
        access,
        access_address,
        module: module_name,
        module_category,
        offset: offset.map(hex),
        crashing_thread,
        stack,
        modules,
        unloaded_modules: unloaded,
        assertion: state.as_ref().and_then(|st| st.assertion.clone()).filter(|a| !a.trim().is_empty()),
        os,
        cpu_count,
        threads: dump.get_stream::<minidump::MinidumpThreadList>().map(|t| t.threads.len() as u32).unwrap_or(0),
        process_uptime_s,
    };
    Ok(DumpAnalysis { summary, memory, code, offset, time_ms })
}

/// `C:\a\b\GTA5.exe` → `GTA5.exe`.
pub fn file_name(path: &str) -> String {
    path.rsplit(['\\', '/']).next().unwrap_or(path).to_string()
}

fn trust_name(t: FrameTrust) -> &'static str {
    match t {
        FrameTrust::None => "none",
        FrameTrust::Scan => "scan",
        FrameTrust::CfiScan => "cfi_scan",
        FrameTrust::FramePointer => "frame_pointer",
        FrameTrust::CallFrameInfo => "cfi",
        FrameTrust::PreWalked => "prewalked",
        FrameTrust::Context => "context",
    }
}

fn u32_at(b: &[u8], off: usize) -> Option<u32> {
    b.get(off..off + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap()))
}
fn u64_at(b: &[u8], off: usize) -> Option<u64> {
    b.get(off..off + 8).map(|s| u64::from_le_bytes(s.try_into().unwrap()))
}
fn mb(bytes: u64) -> u32 {
    (bytes / (1024 * 1024)).min(u32::MAX as u64) as u32
}

/// `MINIDUMP_SYSTEM_MEMORY_INFO_1` (packed to 4): BasicInfo at 4 (PageSize @8,
/// NumberOfPhysicalPages @12), FileCacheInfo 56..116, BasicPerfInfo at 116
/// (AvailablePages, CommittedPages, CommitLimit, PeakCommitment as u64).
pub fn parse_system_memory(b: &[u8], m: &mut MemoryState) {
    let (Some(page), Some(phys_pages)) = (u32_at(b, 8), u32_at(b, 12)) else { return };
    let page = u64::from(page);
    if page == 0 || !page.is_power_of_two() {
        return;
    }
    let total = u64::from(phys_pages) * page;
    m.ram_total_mb = Some(mb(total));
    if let (Some(avail), Some(committed), Some(limit)) = (u64_at(b, 116), u64_at(b, 124), u64_at(b, 132)) {
        // Sanity: pages, not bytes, and never more than the machine has.
        if avail * page <= total {
            m.ram_available_mb = Some(mb(avail * page));
            m.memory_load_pct = (avail * page * 100).checked_div(total).map(|free_pct| (100 - free_pct) as u32);
        }
        if committed <= limit && limit > 0 {
            m.commit_used_mb = Some(mb(committed * page));
            m.commit_limit_mb = Some(mb(limit * page));
        }
    }
}

/// `MINIDUMP_PROCESS_VM_COUNTERS_2`: Revision u16, Flags u16, PageFaultCount u32, then u64s:
/// PeakWorkingSet @8, WorkingSet @16, … PagefileUsage @56, PeakPagefile @64, PeakVirtual @72,
/// VirtualSize @80, PrivateUsage @88.
pub fn parse_vm_counters(b: &[u8], m: &mut MemoryState) {
    if b.len() < 96 {
        return;
    }
    m.process_working_set_mb = u64_at(b, 16).map(mb);
    m.process_virtual_mb = u64_at(b, 80).map(mb);
    m.process_private_mb = u64_at(b, 88).map(mb);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_strips_dirs() {
        assert_eq!(file_name(r"C:\Windows\System32\ntdll.dll"), "ntdll.dll");
        assert_eq!(file_name("GTA5.exe"), "GTA5.exe");
    }

    #[test]
    fn system_memory_layout() {
        let mut b = vec![0u8; 524];
        b[8..12].copy_from_slice(&4096u32.to_le_bytes());
        b[12..16].copy_from_slice(&(4 * 262_144u32).to_le_bytes()); // 4 GB
        b[116..124].copy_from_slice(&262_144u64.to_le_bytes()); // 1 GB free
        b[124..132].copy_from_slice(&(3 * 262_144u64).to_le_bytes());
        b[132..140].copy_from_slice(&(6 * 262_144u64).to_le_bytes());
        let mut m = MemoryState::default();
        parse_system_memory(&b, &mut m);
        assert_eq!(m.ram_total_mb, Some(4096));
        assert_eq!(m.ram_available_mb, Some(1024));
        assert_eq!(m.memory_load_pct, Some(75));
        assert_eq!(m.commit_used_mb, Some(3072));
        assert_eq!(m.commit_limit_mb, Some(6144));
    }

    #[test]
    fn garbage_system_memory_is_ignored() {
        let mut m = MemoryState::default();
        parse_system_memory(&[1, 2, 3], &mut m);
        let mut b = vec![0u8; 524];
        b[8..12].copy_from_slice(&3000u32.to_le_bytes()); // not a page size
        parse_system_memory(&b, &mut m);
        assert_eq!(m, MemoryState::default());
    }
}
