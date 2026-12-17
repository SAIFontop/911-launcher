//! Synthetic minidumps and a fake FiveM.app tree for tests. No real dump data is used here.
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use minidump_synth::{DumpString, Exception, Module, SimpleStream, SynthMinidump, SystemInfo};
use test_assembler::{Endian, Section};

pub const GAME_BASE: u64 = 0x7ff6_0000_0000;
pub const NV_BASE: u64 = 0x7ffa_1000_0000;
pub const DISCORD_BASE: u64 = 0x7ffa_2000_0000;

pub struct SynthCrash {
    pub code: u32,
    pub address: u64,
    /// Access-violation parameters `[kind, target]`.
    pub params: Option<[u64; 2]>,
    /// (page_size, phys_pages, avail_pages, committed_pages, commit_limit_pages)
    pub memory: Option<(u32, u32, u64, u64, u64)>,
    pub private_mb: u64,
}

impl Default for SynthCrash {
    fn default() -> Self {
        SynthCrash { code: 0xC000_0005, address: GAME_BASE + 0x93_afd7, params: Some([1, 0x48]), memory: None, private_mb: 6000 }
    }
}

/// A Windows x64 minidump with three modules (game, NVIDIA driver, Discord overlay), an exception
/// and the SystemMemoryInfo (21) / ProcessVmCounters (22) streams.
pub fn minidump(c: &SynthCrash) -> Vec<u8> {
    let e = Endian::Little;
    let n_game = DumpString::new(r"C:\Users\tester\AppData\Local\FiveM\FiveM.app\data\cache\subprocess\FiveM_b3258_GTAProcess.exe", e);
    let n_nv = DumpString::new(r"C:\Windows\System32\DriverStore\FileRepository\nv_dispi.inf_amd64\nvwgf2umx.dll", e);
    let n_dc = DumpString::new(r"C:\Users\tester\AppData\Local\Discord\app-1.0\DiscordHook64.dll", e);
    let m_game = Module::new(e, GAME_BASE, 0x400_0000, &n_game, 0, 0, None);
    let m_nv = Module::new(e, NV_BASE, 0x200_0000, &n_nv, 0, 0, None);
    let m_dc = Module::new(e, DISCORD_BASE, 0x10_0000, &n_dc, 0, 0, None);

    let mut exc = Exception::new(e);
    exc.thread_id = 42;
    exc.exception_record.exception_code = c.code;
    exc.exception_record.exception_address = c.address;
    if let Some(p) = c.params {
        exc.exception_record.number_parameters = 2;
        exc.exception_record.exception_information[0] = p[0];
        exc.exception_record.exception_information[1] = p[1];
    }
    let sys = SystemInfo::new(e).set_processor_architecture(9 /* AMD64 */).set_platform_id(2 /* WIN32_NT */);

    let mut dump = SynthMinidump::with_endian(e)
        .add_system_info(sys)
        .add_module(m_game)
        .add_module(m_nv)
        .add_module(m_dc)
        .add(n_game)
        .add(n_nv)
        .add(n_dc)
        .add_exception(exc);

    if let Some((page, phys, avail, committed, limit)) = c.memory {
        let mut b = vec![0u8; 524];
        b[8..12].copy_from_slice(&page.to_le_bytes());
        b[12..16].copy_from_slice(&phys.to_le_bytes());
        b[116..124].copy_from_slice(&avail.to_le_bytes());
        b[124..132].copy_from_slice(&committed.to_le_bytes());
        b[132..140].copy_from_slice(&limit.to_le_bytes());
        dump = dump.add_stream(SimpleStream { stream_type: 21, section: Section::with_endian(e).append_bytes(&b) });
    }
    let mut vm = vec![0u8; 152];
    let mb = 1024 * 1024u64;
    vm[16..24].copy_from_slice(&(2000 * mb).to_le_bytes());
    vm[80..88].copy_from_slice(&(120_000 * mb).to_le_bytes());
    vm[88..96].copy_from_slice(&(c.private_mb * mb).to_le_bytes());
    dump = dump.add_stream(SimpleStream { stream_type: 22, section: Section::with_endian(e).append_bytes(&vm) });
    dump.finish().expect("synthetic minidump")
}

/// `FiveM.app` with crashes/, logs/, citizen/ and data/cache/.
pub struct FakeFiveM {
    pub _tmp: tempfile::TempDir,
    pub app: PathBuf,
}

impl FakeFiveM {
    pub fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("FiveM").join("FiveM.app");
        for d in ["crashes", "logs", "citizen", "data/cache"] {
            std::fs::create_dir_all(app.join(d)).unwrap();
        }
        FakeFiveM { _tmp: tmp, app }
    }
    pub fn crashes(&self) -> PathBuf {
        self.app.join("crashes")
    }
    pub fn sources(&self) -> l911_crash::analyzer::Sources {
        let mut s = l911_crash::analyzer::Sources::from_fivem_app(&self.app);
        s.event_log = false;
        s
    }
    pub fn write_dump(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.crashes().join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
    /// A CitizenFX log that started an hour ago, with `lines` written just now.
    pub fn write_log(&self, lines: &[&str]) {
        let start = l911_core::now_ms() - 3_600_000;
        let iso = l911_crash::eventlog::iso(start); // 2026-01-02T10:00:00.000Z
        let name = format!("CitizenFX_log_{}T{}.log", &iso[..10], iso[11..19].replace(':', ""));
        // No BEGIN line: stamps are then relative to the file-name time.
        let mut text = String::new();
        for (i, l) in lines.iter().enumerate() {
            text.push_str(&format!("[{:>10}] [FiveM_b3258_GTAProcess]  MainThrd/ {l}\n", 1000 + i as i64 * 1000));
        }
        std::fs::write(self.app.join("logs").join(name), text).unwrap();
    }
    pub fn write_gamelog(&self, dump: &Path, load_pct: u32, oom: bool) {
        let text = format!(
            "###### DEBUG INFO ######\n\n============ SYSTEM INFO ============\nGame State : Game Running\nSystem Memory :\n  Memory Load       : (        {load_pct}%)\n  Physical Total    : (     16000Mb)\n  Physical Free     : (       800Mb)\n  PageFile Total    : (     24000Mb)\n  PageFile Free     : (      2000Mb)\n\n============ MISC INFO ============\nVersion : 3258.0-dev_ng_Live\n============ PACK INFO ============\n0x1 : a.rpf\nTotal : 3000 / 4189\n\n============ STREAMING INFO ============\nIs Out of memory      : {} : 0\n###### END OF DEBUG INFO ######\n",
            if oom { "Yes" } else { "No" }
        );
        std::fs::write(format!("{}.gamelog", dump.display()), text).unwrap();
    }
}

pub fn bundled_kb() -> l911_crash::kb::KnowledgeBase {
    l911_crash::kb::KnowledgeBase::parse(l911_crash::BUNDLED_KB).unwrap()
}
