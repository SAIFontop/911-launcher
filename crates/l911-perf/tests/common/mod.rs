//! Real `Core` on a temp FiveM install + fake machine (power, HKCU, processes, helper) + fake sensors.
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use l911_core::game::{ProcInfo, ProcessSource};
use l911_core::helper::{HelperLaunch, PriorityLevel};
use l911_core::launch::Launcher;
use l911_core::paths::{AppDirs, PathRoots};
use l911_core::{Core, CoreConfig};
use l911_perf::db::PerfDb;
use l911_perf::sensors::{FakeSensors, GpuInfo, SensorReading};
use l911_perf::service::{PerfService, SessionUndo, JOURNAL_KIND};
use l911_perf::system::{FakeAdmin, FakeSystem, ProcEntry};
use l911_perf::vram::VramTable;

pub const GAME_PID: u32 = 77;
pub const GAME: &str = "FiveM_b3258_GTAProcess.exe";

struct NoLaunch;
impl Launcher for NoLaunch {
    fn spawn(&self, _: &Path, _: &[String]) -> l911_core::Result<u32> {
        Ok(1)
    }
}

pub struct NoProcs;
impl ProcessSource for NoProcs {
    fn snapshot(&mut self) -> Vec<ProcInfo> {
        vec![]
    }
}

pub struct Env {
    pub dir: tempfile::TempDir,
    pub core: Arc<Core>,
    pub svc: Arc<PerfService>,
    pub sys: FakeSystem,
    pub gta: PathBuf,
    pub visual: PathBuf,
    pub events: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
}

pub fn env_with_vram(vram_mb: u32) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("Local");
    let app = local.join("FiveM/FiveM.app");
    fs::create_dir_all(app.join("citizen/common/data")).unwrap();
    fs::create_dir_all(dir.path().join("Roaming/CitizenFX")).unwrap();
    fs::write(local.join("FiveM/FiveM.exe"), b"exe").unwrap();
    fs::write(app.join("CitizenFX.ini"), b"[Game]\nDefaultBuild=3258\n").unwrap();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let gta = dir.path().join("Roaming/CitizenFX/gta5_settings.xml");
    fs::copy(data.join("gta5_settings.xml"), &gta).unwrap();
    let visual = app.join("citizen/common/data/visualsettings.dat");
    fs::copy(data.join("visualsettings.dat"), &visual).unwrap();

    let core = Core::new(CoreConfig {
        dirs: AppDirs::new(dir.path().join("911Launcher")),
        path_roots: Some(PathRoots { local_appdata: local, appdata: dir.path().join("Roaming") }),
        launcher: Arc::new(NoLaunch),
        process_source: Arc::new(|| Box::new(NoProcs)),
        helper_exe: PathBuf::from("none"),
        helper_launch: HelperLaunch::Unelevated,
    })
    .unwrap();
    core.settings.register::<l911_perf::settings::PerfSettings>();

    let sys = FakeSystem::laptop();
    sys.m().procs = vec![
        ProcEntry { pid: 501, name: "Discord.exe".into(), exe: Some(PathBuf::from(r"C:\Apps\Discord\Discord.exe")) },
        ProcEntry { pid: 502, name: "explorer.exe".into(), exe: None },
    ];
    let sensors = FakeSensors {
        info: GpuInfo { name: "NVIDIA GeForce RTX 4060 Laptop GPU".into(), vendor: "NVIDIA".into(), vram_total_mb: Some(vram_mb), nvml: true, ..Default::default() },
        reading: SensorReading { gpu_temp: Some(70.0), vram_used_mb: Some(3000), vram_total_mb: Some(vram_mb), ram_used_mb: Some(9000), ..Default::default() },
    };
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev = events.clone();
    let svc = PerfService::new(
        core.clone(),
        PerfDb::open_in_memory().unwrap(),
        Arc::new(sys.clone()),
        Arc::new(FakeAdmin(sys.clone())),
        Box::new(sensors),
        VramTable::default(),
        Arc::new(move |n, v| ev.lock().unwrap().push((n.to_string(), v))),
    );
    core.journal.register_undo(JOURNAL_KIND, Arc::new(SessionUndo(Arc::downgrade(&svc))));
    // Make the service use our temp paths even if discovery differs.
    *svc.paths_override.lock().unwrap() = Some((Some(gta.clone()), Some(visual.clone())));
    Env { dir, core, svc, sys, gta, visual, events }
}

pub fn env() -> Env {
    env_with_vram(8188)
}

impl Env {
    /// The game process appears (GameStarted on the bus) and in the fake process list.
    pub fn start_game(&self) {
        self.sys.m().procs.push(ProcEntry { pid: GAME_PID, name: GAME.into(), exe: None });
        self.core.game.observe(&[ProcInfo { pid: GAME_PID, name: GAME.into(), start_time: 0, exe: None }], &mut NoProcs);
    }

    /// The fake GPU now reports `used` MB of VRAM in use.
    pub fn set_vram_used(&self, used: u32) {
        self.svc.replace_sensors(Box::new(FakeSensors {
            info: GpuInfo { name: "NVIDIA GeForce RTX 4060 Laptop GPU".into(), vendor: "NVIDIA".into(), vram_total_mb: Some(8188), nvml: true, ..Default::default() },
            reading: SensorReading { gpu_temp: Some(70.0), vram_used_mb: Some(used), vram_total_mb: Some(8188), ram_used_mb: Some(9000), ..Default::default() },
        }));
    }

    pub fn stop_game(&self) {
        self.sys.m().procs.retain(|p| p.pid != GAME_PID);
        self.core.game.observe(&[], &mut NoProcs);
    }

    /// Everything a tweak can touch, for before/after equality.
    pub fn snapshot(&self) -> Snapshot {
        let m = self.sys.m();
        let mut reg: Vec<_> = m.registry.iter().map(|(k, v)| (k.clone(), *v)).collect();
        reg.sort();
        let mut procs: Vec<String> = m.procs.iter().map(|p| p.name.clone()).collect();
        procs.sort();
        // A priority only matters while that process lives.
        let mut prio: Vec<(u32, PriorityLevel)> =
            m.priorities.iter().filter(|(pid, _)| m.procs.iter().any(|p| p.pid == **pid)).map(|(k, v)| (*k, *v)).collect();
        prio.sort_by_key(|p| p.0);
        Snapshot {
            gta: String::from_utf8(fs::read(&self.gta).unwrap()).unwrap(),
            visual: String::from_utf8(fs::read(&self.visual).unwrap()).unwrap(),
            scheme: m.active_scheme.clone(),
            registry: reg,
            procs,
            priorities: prio,
            standby_running: self.svc.session.standby_task.lock().unwrap().as_ref().is_some_and(|h| !h.is_finished()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub gta: String,
    pub visual: String,
    pub scheme: String,
    pub registry: Vec<((String, String), u32)>,
    pub procs: Vec<String>,
    pub priorities: Vec<(u32, PriorityLevel)>,
    pub standby_running: bool,
}
