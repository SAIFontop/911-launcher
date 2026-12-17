//! SYSTEM.md 2.3 tests through the real `ModsService` + `Core`, on a temp folder tree that mirrors
//! a FiveM install (`FiveM.app`, `%APPDATA%\CitizenFX`) and a GTA V folder. RPF archives are
//! zip-backed fakes ([`ZipArchives`]) so the tests run without the sidecar; `sidecar_oiv` repeats
//! the OIV case with the real `gtaformats.exe` when it is available. Nothing here touches the
//! real game.

use l911_core::game::{ProcInfo, ProcessSource};
use l911_core::helper::HelperLaunch;
use l911_core::launch::Launcher;
use l911_core::paths::{AppDirs, PathRoots};
use l911_core::{Core, CoreConfig};
use l911_mods::archive::{zip_write_all, Archives, ZipArchives};
use l911_mods::model::*;
use l911_mods::service::ModsService;
use l911_core::events::ModChangeKind;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

struct NoLaunch;
impl Launcher for NoLaunch {
    fn spawn(&self, _exe: &Path, _args: &[String]) -> l911_core::Result<u32> {
        Ok(1)
    }
}

struct NoProcs;
impl ProcessSource for NoProcs {
    fn snapshot(&mut self) -> Vec<ProcInfo> {
        vec![]
    }
}

pub const VS: &str = "# visual settings (synthetic test data)\n\
car.sirenlight.night.emissive.on 150.0\n\
car.sirenlight.day.emissive.on 30.0\n\
reflection.tweaks.emissive.boost 1.0\n\
distantlights.size 0.8\n\
distantlights.streetlight.HDRIntensity 2.0\n\
distantlights.carlight.HDRIntensity 1.5\n\
Tonemapping.bright.filmic.W 4.0\n\
car.headlights.global.HeadlightDistMult 1.0\n\
car.headlights.fullbeam.DistMult 1.0\n\
lights.cutoff.distance 1000.0\n\
rain.NumberParticles 8192\n";

fn timecycle(name: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\n<timecycle_keyframe_data version=\"1.000000\">\n  <cycle name=\"{name}\" regions=\"2\">\n    <region name=\"GLOBAL\">\n      <sky_stars_iten> 1.0000 0.5000 0.0000</sky_stars_iten>\n      <postfx_vignetting_intensity> 0.2000 0.2000 0.2000</postfx_vignetting_intensity>\n      <postfx_intensity_bloom> 1.0000 1.0000 1.0000</postfx_intensity_bloom>\n    </region>\n    <region name=\"URBAN\">\n      <sky_stars_iten> 1.0000 0.5000 0.0000</sky_stars_iten>\n    </region>\n  </cycle>\n</timecycle_keyframe_data>\n"
    )
}

const WEATHER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<CContentsOfWeatherXmlFile>\n  <VersionNumber value=\"1.000000\"/>\n  <WeatherTypes>\n    <Item>\n      <Name>RAIN</Name>\n      <Rain value=\"0.700000\"/>\n      <WindMax value=\"8.000000\"/>\n    </Item>\n    <Item>\n      <Name>THUNDER</Name>\n      <Rain value=\"0.900000\"/>\n      <WindMax value=\"10.000000\"/>\n    </Item>\n  </WeatherTypes>\n</CContentsOfWeatherXmlFile>\n";

const WEAPONS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<CWeaponInfoBlob>\n  <Infos>\n    <Item>\n      <Infos>\n        <Item type=\"CWeaponInfo\">\n          <Name>WEAPON_PISTOL</Name>\n          <Model>w_pi_pistol</Model>\n          <Audio>AUDIO_ITEM_PISTOL</Audio>\n          <Group>GROUP_PISTOL</Group>\n          <DamageType>BULLET</DamageType>\n          <ClipSize value=\"12\" />\n          <Damage value=\"26.000000\" />\n          <TimeBetweenShots value=\"0.150000\" />\n        </Item>\n        <Item type=\"CWeaponInfo\">\n          <Name>WEAPON_SMG</Name>\n          <Model>w_sb_smg</Model>\n          <ClipSize value=\"30\" />\n          <Damage value=\"22.000000\" />\n        </Item>\n      </Infos>\n    </Item>\n  </Infos>\n</CWeaponInfoBlob>\n";

pub struct Env {
    pub dir: tempfile::TempDir,
    pub core: Arc<Core>,
    pub svc: Arc<ModsService>,
    pub app: PathBuf,
    pub cfx: PathBuf,
    pub gta: PathBuf,
    pub events: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
}

fn rpf(path: &Path, entries: &[(&str, &[u8])]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut v: Vec<(String, Vec<u8>)> = entries.iter().map(|(n, b)| (n.to_string(), b.to_vec())).collect();
    zip_write_all(path, &mut v).unwrap();
}

pub fn env_with(archives: Option<Arc<dyn Archives>>) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("Local");
    let app = local.join("FiveM/FiveM.app");
    let cfx = dir.path().join("Roaming/CitizenFX");
    let gta = dir.path().join("Games/GTAV");
    fs::create_dir_all(app.join("citizen/common/data")).unwrap();
    fs::create_dir_all(app.join("plugins")).unwrap();
    fs::create_dir_all(&cfx).unwrap();
    fs::create_dir_all(&gta).unwrap();
    fs::write(local.join("FiveM/FiveM.exe"), b"exe").unwrap();
    fs::write(app.join("CitizenFX_SubProcess_game_3258_aslr.bin"), b"b").unwrap();
    fs::write(app.join("CitizenFX.ini"), format!("[Game]\r\nIVPath={}\r\nDefaultBuild=3258\r\nPureLevel=0\r\n", gta.display())).unwrap();
    fs::write(app.join("citizen/common/data/gameconfig.xml"), b"<CGameConfig />").unwrap();
    fs::write(cfx.join("gta5_settings.xml"), include_str!("../../l911-files/tests/data/gta5_settings.xml")).unwrap();
    fs::write(gta.join("GTA5.exe"), b"gta").unwrap();
    rpf(&gta.join("x64a.rpf"), &[("audio/sfx/a.awc", b"audio")]);
    rpf(&gta.join("x64e.rpf"), &[("levels/gta5/props/a_prop.ytd", b"prop-orig"), ("levels/gta5/props/b_prop.ydr", b"b-orig")]);
    rpf(&gta.join("common.rpf"), &[("data/levels/gta5/weather.xml", WEATHER.as_bytes())]);
    let tc_clear = timecycle("CLEAR");
    let tc_sunny = timecycle("EXTRASUNNY");
    rpf(
        &gta.join("update/update.rpf"),
        &[
            ("common/data/visualsettings.dat", VS.as_bytes()),
            ("common/data/ai/weapons.meta", WEAPONS.as_bytes()),
            ("common/data/timecycle/w_clear.xml", tc_clear.as_bytes()),
            ("common/data/timecycle/w_extrasunny.xml", tc_sunny.as_bytes()),
            ("common/data/handling.meta", b"<handling orig/>"),
            ("common/data/old.meta", b"<old/>"),
            ("x64/dlcpacks/patch/dlc.rpf/x64/a.ytd", b"dlc-a"),
        ],
    );
    let core = Core::new(CoreConfig {
        dirs: AppDirs::new(dir.path().join("911Launcher")),
        path_roots: Some(PathRoots { local_appdata: local, appdata: dir.path().join("Roaming") }),
        launcher: Arc::new(NoLaunch),
        process_source: Arc::new(|| Box::new(NoProcs)),
        helper_exe: PathBuf::from("none"),
        helper_launch: HelperLaunch::Unelevated,
    })
    .unwrap();
    assert!(core.require_paths().unwrap().gta_path_valid, "fake GTA folder must be valid");
    let events = Arc::new(Mutex::new(Vec::new()));
    let ev = events.clone();
    let archives = archives.unwrap_or_else(|| Arc::new(ZipArchives { protected: Some(gta.clone()) }));
    let svc = ModsService::new(core.clone(), archives, Box::new(move |n, v| ev.lock().unwrap().push((n.to_string(), v)))).unwrap();
    Env { dir, core, svc, app, cfx, gta, events }
}

pub fn env() -> Env {
    env_with(None)
}

/// Every file (hash) and folder under the three roots a mod may touch.
pub fn snapshot(e: &Env) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (tag, root) in [("app", &e.app), ("cfx", &e.cfx), ("gta", &e.gta)] {
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            for ent in fs::read_dir(&d).unwrap() {
                let p = ent.unwrap().path();
                let rel = format!("{tag}/{}", p.strip_prefix(root).unwrap().display()).replace('\\', "/");
                if p.is_dir() {
                    out.insert(rel, "<dir>".into());
                    stack.push(p);
                } else {
                    out.insert(rel, blake3::hash(&fs::read(&p).unwrap()).to_hex().to_string());
                }
            }
        }
    }
    out
}

fn diff(a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<String> {
    let mut d = Vec::new();
    for (k, v) in a {
        match b.get(k) {
            None => d.push(format!("- {k}")),
            Some(w) if w != v => d.push(format!("~ {k}")),
            _ => {}
        }
    }
    for k in b.keys() {
        if !a.contains_key(k) {
            d.push(format!("+ {k}"));
        }
    }
    d
}

/// Writes a zip package (deflated, like real downloads) in `<tmp>/pkgs`.
pub fn package(e: &Env, name: &str, entries: &[(&str, &[u8])]) -> PathBuf {
    let dir = e.dir.path().join("pkgs");
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    let mut z = zip::ZipWriter::new(fs::File::create(&p).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (n, b) in entries {
        z.start_file(*n, o).unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap();
    p
}

pub fn loose(e: &Env, name: &str, bytes: &[u8]) -> PathBuf {
    let dir = e.dir.path().join("pkgs");
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    fs::write(&p, bytes).unwrap();
    p
}

pub async fn install(e: &Env, src: &Path, opts: InstallOptions) -> l911_mods::error::Result<ModInfo> {
    let st = e.svc.import(src).await?;
    let plan = e.svc.plan(&st.staging_id, &opts).await?;
    assert!(!plan.blocked, "plan blocked: {:?}", plan.warnings);
    e.svc.install(&st.staging_id, opts).await
}

fn read_entry(arc: &Path, entry: &str) -> Option<Vec<u8>> {
    let mut z = zip::ZipArchive::new(fs::File::open(arc).ok()?).ok()?;
    let mut f = z.by_name(entry).ok()?;
    let mut b = Vec::new();
    std::io::Read::read_to_end(&mut f, &mut b).ok()?;
    Some(b)
}

pub const OIV_ASSEMBLY: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="2.2" id="{8B5D3C3B-0000-0000-0000-000000000001}" target="Five">
  <metadata>
    <name>Test OIV</name>
    <version><major>1</major><minor>2</minor><tag>beta</tag></version>
    <author><displayName>tester</displayName></author>
    <description>synthetic package</description>
  </metadata>
  <content>
    <archive path="update\update.rpf" createIfNotExist="False" type="RPF7">
      <add source="handling.meta">common\data\handling.meta</add>
      <delete>common\data\old.meta</delete>
      <xml path="common\data\ai\weapons.meta">
        <replace xpath="//Item[Name='WEAPON_PISTOL']/Damage">
          <Damage value="40.000000" />
        </replace>
      </xml>
      <archive path="x64\dlcpacks\patch\dlc.rpf" createIfNotExist="False" type="RPF7">
        <add source="dlc\a.ytd">x64\a.ytd</add>
      </archive>
    </archive>
    <archive path="x64\dlcpacks\newcar\dlc.rpf" createIfNotExist="True" type="RPF7">
      <add source="newcar\vehicles.meta">common\data\vehicles.meta</add>
    </archive>
  </content>
</package>
"#;

pub fn oiv_package(e: &Env) -> PathBuf {
    package(
        e,
        "test.oiv",
        &[
            ("assembly.xml", OIV_ASSEMBLY.as_bytes()),
            ("content/handling.meta", b"<handling modded/>"),
            ("content/dlc/a.ytd", b"dlc-a-modded"),
            ("content/newcar/vehicles.meta", b"<vehicles new/>"),
            ("readme.txt", b"hello"),
        ],
    )
}

fn manifest_package(e: &Env) -> PathBuf {
    let manifest = serde_json::json!({
        "format": "911mod",
        "name": "Pkg911 test",
        "version": "1.0",
        "author": "me",
        "files": [
            { "src": "files/b_prop.ydr", "target": "rpf:mods/x64e.rpf|levels/gta5/props/b_prop.ydr" },
            { "src": "files/loading.xml", "target": "file:app/citizen/common/data/ui/loading.xml" }
        ],
        "values": [ { "file": "app/citizen/common/data/visualsettings.dat", "key": "rain.NumberParticles", "value": "4096" } ]
    });
    package(
        e,
        "pkg.zip",
        &[("manifest.json", manifest.to_string().as_bytes()), ("files/b_prop.ydr", b"b-modded"), ("files/loading.xml", b"<loading/>")],
    )
}

fn opts() -> InstallOptions {
    InstallOptions::default()
}

// ====================================================================== tests

#[tokio::test(flavor = "multi_thread")]
async fn install_then_uninstall_every_kind_is_byte_identical() {
    let e = env();
    let before = snapshot(&e);

    // 1. whole RPF into mods\
    let m_rpf = install(&e, &package(&e, "car.zip", &[("Car/mods/x64e.rpf", b"whole-archive-replacement")]), opts()).await.unwrap();
    assert_eq!(fs::read(e.app.join("mods/x64e.rpf")).unwrap(), b"whole-archive-replacement");
    e.svc.uninstall(&m_rpf.id).await.unwrap();
    assert!(diff(&before, &snapshot(&e)).is_empty(), "{:?}", diff(&before, &snapshot(&e)));

    // 2. loose asset found through the game index (entry of x64e.rpf → mods\x64e.rpf copy)
    let m_loose = install(&e, &loose(&e, "a_prop.ytd", b"prop-modded"), opts()).await.unwrap();
    assert_eq!(m_loose.kind, ModKind::LooseAsset);
    let copy = e.app.join("mods/x64e.rpf");
    assert_eq!(read_entry(&copy, "levels/gta5/props/a_prop.ytd").unwrap(), b"prop-modded");
    assert_eq!(read_entry(&copy, "levels/gta5/props/b_prop.ydr").unwrap(), b"b-orig", "other entries copied from the game");
    // 3. .911mod package (entry of the same archive + citizen file + value)
    let m_pkg = install(&e, &manifest_package(&e), opts()).await.unwrap();
    assert_eq!(m_pkg.kind, ModKind::Pkg911);
    assert_eq!(read_entry(&copy, "levels/gta5/props/b_prop.ydr").unwrap(), b"b-modded");
    assert_eq!(read_entry(&copy, "levels/gta5/props/a_prop.ytd").unwrap(), b"prop-modded", "both mods live in one copy");
    let vs = fs::read_to_string(e.app.join("citizen/common/data/visualsettings.dat")).unwrap();
    assert!(vs.contains("rain.NumberParticles 4096"), "{vs}");
    // 4. OIV
    let m_oiv = install(&e, &oiv_package(&e), opts()).await.unwrap();
    assert_eq!(m_oiv.kind, ModKind::Oiv);
    assert_eq!(m_oiv.version.as_deref(), Some("1.2 beta"));
    // 5. visualsettings.dat from a graphics mod (merged value by value)
    let vs_mod = VS.replace("distantlights.size 0.8", "distantlights.size 1.6");
    let m_vs = install(&e, &package(&e, "vs.zip", &[("Graphics/visualsettings.dat", vs_mod.as_bytes())]), opts()).await.unwrap();
    assert_eq!(m_vs.kind, ModKind::VisualData);
    let vs = fs::read_to_string(e.app.join("citizen/common/data/visualsettings.dat")).unwrap();
    assert!(vs.contains("distantlights.size 1.6") && vs.contains("rain.NumberParticles 4096"), "both value mods merged: {vs}");
    // 6. timecycle file
    let tc = timecycle("CLEAR").replace("<postfx_intensity_bloom> 1.0000 1.0000 1.0000", "<postfx_intensity_bloom> 2.0000 2.0000 2.0000");
    let m_tc = install(&e, &package(&e, "tc.zip", &[("w_clear.xml", tc.as_bytes())]), opts()).await.unwrap();
    let tc_disk = fs::read_to_string(e.app.join("citizen/common/data/timecycle/w_clear.xml")).unwrap();
    assert!(tc_disk.contains("2.0000 2.0000 2.0000"));
    // 7. gta5_settings.xml
    let settings = include_str!("../../l911-files/tests/data/gta5_settings.xml").replace("<LodScale value=\"0.800000\" />", "<LodScale value=\"0.500000\" />");
    let m_set = install(&e, &package(&e, "settings.zip", &[("gta5_settings.xml", settings.as_bytes())]), opts()).await.unwrap();
    assert_eq!(m_set.kind, ModKind::Settings);
    assert!(fs::read_to_string(e.cfx.join("gta5_settings.xml")).unwrap().contains("<LodScale value=\"0.500000\" />"));
    // 8. plugin: refused without consent, then installed
    let asi = package(&e, "plugin.zip", &[("bin/thing.asi", b"MZ-fake-plugin")]);
    let err = install(&e, &asi, opts()).await.unwrap_err();
    assert_eq!(err.code(), "mods.needs_consent");
    let m_asi = install(&e, &asi, InstallOptions { accept_plugins: true, ..opts() }).await.unwrap();
    assert!(e.app.join("plugins/thing.asi").is_file());
    // 9. graphics editor, 10. preset, 11. weapons (local), 12. profile
    e.svc.visual_apply(vec![GraphicsChange { file: "visualsettings".into(), key: "lights.cutoff.distance".into(), value: Some("1500".into()) }]).await.unwrap();
    e.svc.visual_apply(vec![GraphicsChange { file: "weather".into(), key: "RAIN/WindMax".into(), value: Some("9".into()) }]).await.unwrap();
    e.svc.preset_apply("night_city", true).await.unwrap();
    e.svc.preset_apply("heavy_rain", true).await.unwrap();
    e.svc.weapon_apply(WeaponContext { server_key: None, local: true }, vec![WeaponChange { weapon: "WEAPON_PISTOL".into(), stat: "Damage".into(), value: Some("30".into()) }]).await.unwrap();
    let w = fs::read_to_string(e.app.join("citizen/common/data/ai/weapons.meta")).unwrap();
    assert!(w.contains("<Damage value=\"30\" />"), "{w}");
    e.svc.profile_activate("cinematic").await.unwrap();
    assert!(fs::read_to_string(e.cfx.join("gta5_settings.xml")).unwrap().contains("<DoF value=\"true\" />"));
    let list = e.svc.list().unwrap();
    assert!(list.len() >= 12, "{}", list.len());
    assert_ne!(diff(&before, &snapshot(&e)), Vec::<String>::new());

    // Undo everything (an order different from install).
    e.svc.profile_activate("balanced").await.unwrap();
    e.svc.weapon_apply(WeaponContext { server_key: None, local: true }, vec![WeaponChange { weapon: "WEAPON_PISTOL".into(), stat: "Damage".into(), value: None }]).await.unwrap();
    e.svc.preset_apply("night_city", false).await.unwrap();
    for id in [&m_oiv.id, &m_loose.id, &m_set.id, &m_vs.id, &m_asi.id] {
        e.svc.uninstall(id).await.unwrap();
    }
    e.svc.visual_apply(vec![
        GraphicsChange { file: "visualsettings".into(), key: "lights.cutoff.distance".into(), value: None },
        GraphicsChange { file: "weather".into(), key: "RAIN/WindMax".into(), value: None },
    ])
    .await
    .unwrap();
    e.svc.preset_apply("heavy_rain", false).await.unwrap();
    e.svc.uninstall(&m_tc.id).await.unwrap();
    e.svc.uninstall(&m_pkg.id).await.unwrap();
    assert!(e.svc.list().unwrap().is_empty(), "{:?}", e.svc.list().unwrap().iter().map(|m| &m.id).collect::<Vec<_>>());
    let after = snapshot(&e);
    assert!(diff(&before, &after).is_empty(), "not byte-identical: {:?}", diff(&before, &after));
    // Progress + active set were emitted.
    let ev = e.events.lock().unwrap();
    assert!(ev.iter().any(|(n, v)| n == "mods://progress" && v["step"] == 10));
    assert!(ev.iter().any(|(n, _)| n == "mods://active-set"));
}

#[tokio::test(flavor = "multi_thread")]
async fn failure_at_every_write_rolls_back_byte_identical() {
    let e = env();
    // Something already installed, so a failed install must also keep its writes intact.
    let first = install(&e, &loose(&e, "a_prop.ytd", b"prop-modded"), opts()).await.unwrap();
    let before = snapshot(&e);
    let pkg = manifest_package(&e);
    let mut failures = 0;
    for n in 0..20 {
        e.svc.fault.0.store(n, Ordering::SeqCst);
        match install(&e, &pkg, opts()).await {
            Err(err) => {
                failures += 1;
                assert!(err.to_string().contains("injected") || err.code().starts_with("mods."), "{err}");
                let now = snapshot(&e);
                assert!(diff(&before, &now).is_empty(), "fault after {n} ops left changes: {:?}", diff(&before, &now));
                assert_eq!(e.svc.list().unwrap().len(), 1, "no half-installed mod in the DB");
            }
            Ok(m) => {
                e.svc.fault.0.store(usize::MAX, Ordering::SeqCst);
                assert!(n >= 3, "the install writes more than {n} times");
                e.svc.uninstall(&m.id).await.unwrap();
                assert!(diff(&before, &snapshot(&e)).is_empty());
                break;
            }
        }
    }
    assert!(failures >= 3, "faults were injected ({failures})");
    e.svc.fault.0.store(usize::MAX, Ordering::SeqCst);
    // A failed uninstall keeps the mod and its files.
    e.svc.fault.0.store(0, Ordering::SeqCst);
    assert!(e.svc.uninstall(&first.id).await.is_err());
    e.svc.fault.0.store(usize::MAX, Ordering::SeqCst);
    assert!(diff(&before, &snapshot(&e)).is_empty());
    assert_eq!(e.svc.list().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn malicious_packages_are_rejected_before_any_write() {
    let e = env();
    let before = snapshot(&e);
    // zip slip
    let slip = package(&e, "slip.zip", &[("ok.meta", b"x"), ("../../evil.dll", b"MZ")]);
    assert!(e.svc.import(&slip).await.is_err());
    assert!(!e.dir.path().join("evil.dll").exists());
    let slip2 = package(&e, "slip2.zip", &[("C:/Windows/evil.txt", b"x")]);
    assert!(e.svc.import(&slip2).await.is_err());
    // executables / scripts
    for (n, b) in [("setup.exe", &b"MZ"[..]), ("run.bat", b"@echo"), ("x.ps1", b"Write-Host"), ("a.vbs", b"x"), ("link.lnk", b"x"), ("reg.reg", b"x")] {
        let p = package(&e, &format!("{n}.zip"), &[("mod/a.ytd", b"x"), (&format!("mod/{n}"), b)]);
        let err = e.svc.import(&p).await.unwrap_err();
        assert_eq!(err.code(), "mods.rejected", "{n}: {err}");
    }
    // a lone executable
    assert!(e.svc.import(&loose(&e, "trainer.exe", b"MZ")).await.is_err());
    // zip bomb (ratio)
    let zeros = vec![0u8; 8 * 1024 * 1024];
    let bomb = package(&e, "bomb.zip", &[("big.ytd", &zeros)]);
    let err = e.svc.import(&bomb).await.unwrap_err();
    assert_eq!(err.code(), "mods.rejected", "{err}");
    // rar / 7z are not opened
    assert_eq!(e.svc.import(&loose(&e, "x.rar", b"Rar!\x1a\x07\x00")).await.unwrap_err().code(), "mods.archive_unsupported");
    // a target outside the allowed folders
    let manifest = serde_json::json!({"format": "911mod", "name": "evil", "files": [{"src": "a", "target": "file:app/../../evil.dll"}]});
    let p = package(&e, "evil.zip", &[("manifest.json", manifest.to_string().as_bytes()), ("a", b"x")]);
    assert!(e.svc.import(&p).await.is_err());
    let manifest = serde_json::json!({"format": "911mod", "name": "evil", "files": [{"src": "a", "target": "file:app/FiveM.exe"}]});
    let p = package(&e, "evil2.zip", &[("manifest.json", manifest.to_string().as_bytes()), ("a", b"x")]);
    assert!(e.svc.import(&p).await.is_err());
    // nothing written anywhere, no staging left behind
    assert!(diff(&before, &snapshot(&e)).is_empty());
    let staging = e.core.dirs.root.join("mods/staging");
    assert!(!staging.exists() || fs::read_dir(&staging).unwrap().next().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn conflicts_follow_load_order_and_picks() {
    let e = env();
    let before = snapshot(&e);
    let a = install(&e, &package(&e, "a.zip", &[("mods/x64e.rpf", b"A")]), opts()).await.unwrap();
    let b = install(&e, &package(&e, "b.zip", &[("mods/x64e.rpf", b"B")]), opts()).await.unwrap();
    let f = e.app.join("mods/x64e.rpf");
    assert_eq!(fs::read(&f).unwrap(), b"B", "last installed wins");
    let c = e.svc.conflicts().unwrap();
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].winner.as_deref(), Some(b.id.as_str()));
    assert_eq!(c[0].mods.len(), 2);
    assert!(!c[0].same);
    // load order: A first
    e.svc.set_load_order(vec![a.id.clone(), b.id.clone()]).await.unwrap();
    assert_eq!(fs::read(&f).unwrap(), b"A");
    // pick B regardless of order
    let c = e.svc.conflict_pick("file:app/mods/x64e.rpf", Some(b.id.clone())).await.unwrap();
    assert!(c[0].picked);
    assert_eq!(fs::read(&f).unwrap(), b"B");
    // disabling the picked winner falls back to the other
    e.svc.toggle(&b.id, false).await.unwrap();
    assert_eq!(fs::read(&f).unwrap(), b"A");
    e.svc.toggle(&a.id, false).await.unwrap();
    assert!(!f.exists(), "nothing enabled → base (no file)");
    e.svc.toggle(&b.id, true).await.unwrap();
    assert_eq!(fs::read(&f).unwrap(), b"B");

    // Value mods: different keys merge, the same key conflicts (mergeable).
    let v1 = install(&e, &package(&e, "v1.zip", &[("visualsettings.dat", VS.replace("distantlights.size 0.8", "distantlights.size 1.2").as_bytes())]), opts()).await.unwrap();
    let v2 = install(&e, &package(&e, "v2.zip", &[("visualsettings.dat", VS.replace("distantlights.size 0.8", "distantlights.size 2.0").replace("rain.NumberParticles 8192", "rain.NumberParticles 100").as_bytes())]), opts()).await.unwrap();
    let vs_path = e.app.join("citizen/common/data/visualsettings.dat");
    let vs = fs::read_to_string(&vs_path).unwrap();
    assert!(vs.contains("distantlights.size 2.0") && vs.contains("rain.NumberParticles 100"), "{vs}");
    let c = e.svc.conflicts().unwrap();
    let vc = c.iter().find(|c| c.target.contains("distantlights.size")).unwrap();
    assert!(vc.mergeable);
    assert_eq!(vc.winner.as_deref(), Some(v2.id.as_str()));
    e.svc.conflict_pick(&vc.target, Some(v1.id.clone())).await.unwrap();
    let vs = fs::read_to_string(&vs_path).unwrap();
    assert!(vs.contains("distantlights.size 1.2") && vs.contains("rain.NumberParticles 100"), "pick changes one key only: {vs}");
    // Reports
    let st = e.svc.status().await;
    assert_eq!(st.installed, 4);
    assert!(st.conflicts >= 2);
    for id in [&v1.id, &a.id, &v2.id, &b.id] {
        e.svc.uninstall(id).await.unwrap();
    }
    assert!(diff(&before, &snapshot(&e)).is_empty(), "{:?}", diff(&before, &snapshot(&e)));
}

#[tokio::test(flavor = "multi_thread")]
async fn oiv_is_converted_into_a_mods_copy_of_the_archive() {
    let e = env();
    let game_update = e.gta.join("update/update.rpf");
    let game_hash = blake3::hash(&fs::read(&game_update).unwrap());
    let st = e.svc.import(&oiv_package(&e)).await.unwrap();
    assert_eq!(st.kind, ModKind::Oiv);
    assert_eq!(st.name, "Test OIV");
    assert_eq!(st.author.as_deref(), Some("tester"));
    let plan = e.svc.plan(&st.staging_id, &opts()).await.unwrap();
    assert_eq!(plan.archives_to_copy, vec!["mods/update/update.rpf".to_string()]);
    assert_eq!(plan.deleted, 1);
    assert!(plan.warnings.iter().any(|w| w.code == "addon_dlc_needs_dlclist"));
    assert!(plan.ops.iter().any(|o| o.target == "rpf:mods/update/update.rpf|common/data/ai/weapons.meta" && o.change == ChangeKind::Replace));
    let m = e.svc.install(&st.staging_id, opts()).await.unwrap();
    let copy = e.app.join("mods/update/update.rpf");
    assert_eq!(read_entry(&copy, "common/data/handling.meta").unwrap(), b"<handling modded/>");
    assert!(read_entry(&copy, "common/data/old.meta").is_none(), "delete applied");
    let w = String::from_utf8(read_entry(&copy, "common/data/ai/weapons.meta").unwrap()).unwrap();
    assert!(w.contains("<Damage value=\"40.000000\" />") && w.contains("<Damage value=\"22.000000\" />"), "xml edit hits only the pistol: {w}");
    assert!(w.contains("<Name>WEAPON_SMG</Name>"), "rest of the file kept");
    assert_eq!(read_entry(&copy, "x64/dlcpacks/patch/dlc.rpf/x64/a.ytd").unwrap(), b"dlc-a-modded", "nested archive entry");
    assert_eq!(read_entry(&copy, "common/data/visualsettings.dat").unwrap(), VS.as_bytes(), "untouched entries come from the game copy");
    let newcar = e.app.join("mods/x64/dlcpacks/newcar/dlc.rpf");
    assert_eq!(read_entry(&newcar, "common/data/vehicles.meta").unwrap(), b"<vehicles new/>", "createIfNotExist builds a new archive");
    assert_eq!(blake3::hash(&fs::read(&game_update).unwrap()), game_hash, "the game's own archive is never written");
    e.svc.uninstall(&m.id).await.unwrap();
    assert!(!copy.exists() && !newcar.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn pure_level_and_weapon_lock() {
    let e = env();
    let vs = install(&e, &package(&e, "vs.zip", &[("visualsettings.dat", VS.replace("distantlights.size 0.8", "distantlights.size 1.2").as_bytes())]), opts()).await.unwrap();
    let car = install(&e, &loose(&e, "a_prop.ytd", b"prop-modded"), opts()).await.unwrap();
    assert_eq!(vs.category, Category::Graphics);
    assert_eq!(car.category, Category::Models);
    let r0 = e.svc.compat(0, None).unwrap();
    assert_eq!(r0.blocked.len(), 0);
    let r1 = e.svc.compat(1, None).unwrap();
    assert_eq!(r1.blocked.iter().map(|b| b.mod_id.as_str()).collect::<Vec<_>>(), vec![car.id.as_str()]);
    let r2 = e.svc.compat(2, None).unwrap();
    assert_eq!(r2.blocked.len(), 2);
    // weapon stats: refused for a public server, allowed for local or a private server
    let ch = || vec![WeaponChange { weapon: "WEAPON_PISTOL".into(), stat: "Damage".into(), value: Some("50".into()) }];
    let err = e.svc.weapon_apply(WeaponContext { server_key: Some("abc123".into()), local: false }, ch()).await.unwrap_err();
    assert_eq!(err.code(), "mods.locked");
    let mut s = e.svc.get_settings();
    s.private_servers.push("abc123".into());
    e.svc.save_settings(s).unwrap();
    e.svc.weapon_apply(WeaponContext { server_key: Some("abc123".into()), local: false }, ch()).await.unwrap();
    // out of range
    let bad = vec![WeaponChange { weapon: "WEAPON_PISTOL".into(), stat: "Damage".into(), value: Some("100000".into()) }];
    assert_eq!(e.svc.weapon_apply(WeaponContext { server_key: None, local: true }, bad).await.unwrap_err().code(), "mods.invalid");
    // the weapons edit is blocked on any non-private server even at pureLevel 0
    let r = e.svc.compat(0, Some("public1")).unwrap();
    assert!(r.blocked.iter().any(|b| b.reason == "private_server"));
    assert!(e.svc.compat(0, Some("abc123")).unwrap().blocked.is_empty());
    let view = e.svc.weapons().await;
    assert!(view.available, "{:?}", view.error);
    let p = view.weapons.iter().find(|w| w.name == "WEAPON_PISTOL").unwrap();
    assert_eq!(p.model.as_deref(), Some("w_pi_pistol"));
    assert_eq!(p.stats.iter().find(|s| s.key == "Damage").unwrap().edited.as_deref(), Some("50"));
}

#[tokio::test(flavor = "multi_thread")]
async fn profiles_and_graphics_docs() {
    let e = env();
    let before = snapshot(&e);
    // Auto profile from perf's settings section
    e.core.settings.update::<PerfAutoProfile>(|p| {
        p.values.insert("TextureQuality".into(), 1.0);
        p.values.insert("LodScale".into(), 0.65);
        p.values.insert("DoF".into(), 0.0);
    })
    .unwrap();
    let ps = e.svc.profiles().unwrap();
    let ids: Vec<&str> = ps.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, vec!["performance", "balanced", "cinematic", "auto"]);
    let auto = ps.iter().find(|p| p.id == "auto").unwrap();
    assert!(auto.settings_overrides.iter().any(|c| c.key == "graphics/LodScale" && c.value == "0.650000"), "{:?}", auto.settings_overrides);
    assert!(auto.settings_overrides.iter().any(|c| c.key == "graphics/TextureQuality" && c.value == "1"));
    assert!(auto.settings_overrides.iter().any(|c| c.key == "graphics/DoF" && c.value == "false"));
    e.svc.profile_activate("auto").await.unwrap();
    let s = fs::read_to_string(e.cfx.join("gta5_settings.xml")).unwrap();
    assert!(s.contains("<LodScale value=\"0.650000\" />") && s.contains("<TextureQuality value=\"1\" />"), "{s}");
    assert_eq!(e.svc.profiles().unwrap().iter().find(|p| p.active).unwrap().id, "auto");
    // A user profile that keeps a mod set
    let m = install(&e, &loose(&e, "a_prop.ytd", b"prop-modded"), opts()).await.unwrap();
    let saved = e.svc.profile_save(Profile { id: String::new(), name: "Photo".into(), kind: ProfileKind::Photo, mods: vec![], keep_mods: false, ..Default::default() }).unwrap();
    assert_eq!(saved.mods, vec![m.id.clone()]);
    let empty = e.svc.profile_save(Profile { id: String::new(), name: "Vanilla".into(), kind: ProfileKind::Play, mods: vec!["none".into()], keep_mods: false, ..Default::default() }).unwrap();
    e.svc.profile_activate(&empty.id).await.unwrap();
    assert!(!e.svc.list().unwrap().iter().find(|x| x.id == m.id).unwrap().enabled, "profile disables mods not in it");
    e.svc.profile_activate(&saved.id).await.unwrap();
    assert!(e.svc.list().unwrap().iter().find(|x| x.id == m.id).unwrap().enabled);
    assert!(e.svc.profile_save(Profile { id: "balanced".into(), name: "x".into(), ..Default::default() }).is_err(), "built-ins are read-only");
    e.svc.profile_bind("srv1", Some(saved.id.clone())).unwrap();
    assert_eq!(e.svc.profile_for(Some("srv1")), Some(saved.id.clone()));
    // Graphics docs read the game's values (no file in citizen yet for timecycle/weather)
    let d = e.svc.graphics_doc("visualsettings").await;
    assert!(d.available, "{:?}", d.error);
    assert!(d.values.iter().any(|v| v.key == "distantlights.size" && v.base == "0.8"));
    let d = e.svc.graphics_doc("timecycle:w_clear").await;
    assert!(d.available, "{:?}", d.error);
    assert!(d.values.iter().any(|v| v.key == "GLOBAL/sky_stars_iten"), "{:?}", d.values.iter().map(|v| &v.key).collect::<Vec<_>>());
    let d = e.svc.graphics_doc("weather").await;
    assert!(d.available, "{:?}", d.error);
    assert!(d.values.iter().any(|v| v.key == "RAIN/Rain" && v.base == "0.700000"));
    assert!(e.svc.visual_schema().unwrap().presets.len() >= 5);
    // Presets compute from the game value
    e.svc.preset_apply("night_city", true).await.unwrap();
    let tc = fs::read_to_string(e.app.join("citizen/common/data/timecycle/w_clear.xml")).unwrap();
    assert!(tc.contains("<sky_stars_iten> 1.5000 0.7500 0.0000</sky_stars_iten>"), "{tc}");
    assert!(e.svc.visual_schema().unwrap().presets.iter().find(|p| p.id == "night_city").unwrap().applied);
    // Undo all
    e.svc.preset_apply("night_city", false).await.unwrap();
    e.svc.profile_activate("balanced").await.unwrap();
    e.svc.uninstall(&m.id).await.unwrap();
    assert!(diff(&before, &snapshot(&e)).is_empty(), "{:?}", diff(&before, &snapshot(&e)));
}

/// PLAY step 4 through the real preflight: blocked mods are disabled for the session and come back
/// after the game exits (core reverts the session's captured files).
#[tokio::test(flavor = "multi_thread")]
async fn play_disables_blocked_mods_for_the_session() {
    use l911_core::preflight::ServerHint;
    use l911_core::PreflightCtx;
    let e = env();
    let car = install(&e, &loose(&e, "a_prop.ytd", b"prop-modded"), opts()).await.unwrap();
    let vs = install(&e, &package(&e, "vs.zip", &[("visualsettings.dat", VS.replace("distantlights.size 0.8", "distantlights.size 1.2").as_bytes())]), opts()).await.unwrap();
    let copy = e.app.join("mods/x64e.rpf");
    let with_mods = blake3::hash(&fs::read(&copy).unwrap());
    let ctx = PreflightCtx::new(e.core.clone(), None, false);
    ctx.set_server(ServerHint { server_key: Some("pub".into()), pure_level: Some(1), ..Default::default() });
    use l911_core::PreflightStep;
    let step = l911_mods::CompatStep(Arc::downgrade(&e.svc));
    let out = step.run(&ctx).await.unwrap();
    assert!(matches!(out, l911_core::StepOutcome::Warning(_)), "{out:?}");
    assert!(!copy.exists(), "the models mod is off for this session (its copy was ours)");
    assert!(fs::read_to_string(e.app.join("citizen/common/data/visualsettings.dat")).unwrap().contains("distantlights.size 1.2"), "graphics allowed at pureLevel 1");
    let active = e.svc.active().unwrap();
    assert_eq!(active.mod_ids, vec![vs.id.clone()]);
    assert!(e.svc.list().unwrap().iter().find(|m| m.id == car.id).unwrap().temp_disabled);
    // Session end: core reverts the session journal (what PLAY does after GameExited).
    e.core.journal.revert_scope(&ctx.session_id).await;
    e.svc.session_restored();
    assert_eq!(blake3::hash(&fs::read(&copy).unwrap()), with_mods, "mod back after the session");
    assert!(e.svc.active().unwrap().mod_ids.contains(&car.id));
}

/// The OIV case again with the real sidecar (`gtaformats.exe`) and real RPF files built by it.
#[tokio::test(flavor = "multi_thread")]
async fn sidecar_oiv() {
    let Some(exe) = l911_files::sidecar::find_exe() else {
        eprintln!("SKIPPED: gtaformats.exe not found (set L911_GTAFORMATS)");
        return;
    };
    // Build real RPFs with the sidecar in a work folder, then move them into the fake GTA folder.
    let work = tempfile::tempdir().unwrap();
    let sc = l911_files::sidecar::Sidecar::new(l911_files::sidecar::SidecarConfig { exe: Some(exe), ..Default::default() });
    let arch = l911_mods::archive::SidecarArchives { sidecar: sc.clone() };
    let srcs = work.path().join("src");
    fs::create_dir_all(&srcs).unwrap();
    let mk = |n: &str, b: &[u8]| {
        let p = srcs.join(n.replace('/', "_"));
        fs::write(&p, b).unwrap();
        (n.to_string(), p)
    };
    let update_entries = vec![
        mk("common/data/handling.meta", b"<handling orig/>"),
        mk("common/data/old.meta", b"<old/>"),
        mk("common/data/ai/weapons.meta", WEAPONS.as_bytes()),
        mk("common/data/visualsettings.dat", VS.as_bytes()),
    ];
    let upd = work.path().join("update.rpf");
    if let Err(err) = arch.create(&upd, &update_entries).await {
        panic!("sidecar rpf.create failed: {err}");
    }
    let e = env_with(Some(Arc::new(l911_mods::archive::SidecarArchives { sidecar: sc.clone() })));
    fs::copy(&upd, e.gta.join("update/update.rpf")).unwrap();
    sc.set_gta_path(Some(e.gta.clone()));
    let before = snapshot(&e);
    let assembly = r#"<?xml version="1.0" encoding="UTF-8"?>
<package version="2.2" id="{1}" target="Five">
  <metadata><name>Sidecar OIV</name><version><major>1</major><minor>0</minor></version><author><displayName>t</displayName></author></metadata>
  <content>
    <archive path="update\update.rpf" createIfNotExist="False" type="RPF7">
      <add source="handling.meta">common\data\handling.meta</add>
      <delete>common\data\old.meta</delete>
      <xml path="common\data\ai\weapons.meta">
        <replace xpath="//Item[Name='WEAPON_PISTOL']/Damage"><Damage value="40.000000" /></replace>
      </xml>
    </archive>
  </content>
</package>"#;
    let pkg = package(&e, "real.oiv", &[("assembly.xml", assembly.as_bytes()), ("content/handling.meta", b"<handling modded/>")]);
    let m = install(&e, &pkg, opts()).await.unwrap();
    let copy = e.app.join("mods/update/update.rpf");
    let out = work.path().join("x");
    assert!(arch.extract(&copy, "common/data/handling.meta", &out).await.unwrap());
    assert_eq!(fs::read(&out).unwrap(), b"<handling modded/>");
    assert!(!arch.extract(&copy, "common/data/old.meta", &out).await.unwrap());
    assert!(arch.extract(&copy, "common/data/ai/weapons.meta", &out).await.unwrap());
    assert!(fs::read_to_string(&out).unwrap().contains("<Damage value=\"40.000000\" />"));
    arch.validate(&copy).await.unwrap();
    e.svc.uninstall(&m.id).await.unwrap();
    assert!(diff(&before, &snapshot(&e)).is_empty(), "{:?}", diff(&before, &snapshot(&e)));
}

fn copy_tree(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).unwrap();
    for ent in fs::read_dir(src).unwrap() {
        let p = ent.unwrap().path();
        let to = dst.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_tree(&p, &to);
        } else {
            fs::copy(&p, &to).unwrap();
        }
    }
}

fn replace_tree(src: &Path, dst: &Path) {
    if dst.exists() {
        fs::remove_dir_all(dst).unwrap();
    }
    copy_tree(src, dst);
}

/// Repair contract (docs/requests/repair.md): `health`, and `ModChanged{mod_id:"*"}` after a
/// full reset and after its undo. Repair's own file work is simulated on the temp mirror.
#[tokio::test(flavor = "multi_thread")]
async fn repair_reset_and_undo_resync_the_registry() {
    let e = env();
    let before = snapshot(&e);
    let scratch = e.dir.path().join("scratch");
    copy_tree(&e.app.join("citizen"), &scratch.join("pristine-citizen"));

    let m_oiv = install(&e, &oiv_package(&e), opts()).await.unwrap();
    let mixed = serde_json::json!({
        "format": "911mod", "name": "Mixed", "version": "1",
        "files": [ { "src": "files/loading.xml", "target": "file:app/citizen/common/data/ui/loading.xml" } ],
        "values": [ { "file": "cfx/gta5_settings.xml", "key": "graphics/LodScale", "value": "0.300000" } ]
    });
    let m_mixed = install(&e, &package(&e, "mixed.zip", &[("manifest.json", mixed.to_string().as_bytes()), ("files/loading.xml", b"<loading/>")]), opts()).await.unwrap();
    let settings = include_str!("../../l911-files/tests/data/gta5_settings.xml").replace("<Shadow_SoftShadows value=\"3\" />", "<Shadow_SoftShadows value=\"4\" />");
    assert_ne!(settings, include_str!("../../l911-files/tests/data/gta5_settings.xml"), "test data must contain the key");
    let m_set = install(&e, &package(&e, "settings.zip", &[("gta5_settings.xml", settings.as_bytes())]), opts()).await.unwrap();
    e.svc.visual_apply(vec![GraphicsChange { file: "visualsettings".into(), key: "lights.cutoff.distance".into(), value: Some("1500".into()) }]).await.unwrap();

    // health: all good, then a file changed behind the launcher's back is reported.
    let h = e.svc.health().await.unwrap();
    assert!(h.broken.is_empty(), "{:?}", h.broken);
    assert_eq!(h.unresolved_conflicts, 0);
    let loading = e.app.join("citizen/common/data/ui/loading.xml");
    fs::write(&loading, b"<tampered/>").unwrap();
    let h = e.svc.health().await.unwrap();
    assert_eq!(h.broken.len(), 1, "{:?}", h.broken);
    assert_eq!((h.broken[0].mod_id.as_str(), h.broken[0].reason.as_str()), (m_mixed.id.as_str(), "changed"));
    fs::write(&loading, b"<loading/>").unwrap();
    fs::remove_file(e.app.join("mods/update/update.rpf")).unwrap_or(());
    let h = e.svc.health().await.unwrap();
    assert!(h.broken.iter().any(|b| b.mod_id == m_oiv.id && b.reason == "missing"), "{:?}", h.broken);
    // (put it back the normal way: off + on rebuilds the copy)
    e.svc.toggle(&m_oiv.id, false).await.unwrap();
    e.svc.toggle(&m_oiv.id, true).await.unwrap();
    assert!(e.svc.health().await.unwrap().broken.is_empty());

    // ---- Repair full reset: backup, then mods\ + plugins\ emptied, citizen\ restored.
    let pre_reset = snapshot(&e);
    copy_tree(&e.app, &scratch.join("bk/app"));
    copy_tree(&e.cfx, &scratch.join("bk/cfx"));
    fs::remove_dir_all(e.app.join("mods")).unwrap();
    fs::remove_dir_all(e.app.join("plugins")).unwrap();
    fs::create_dir_all(e.app.join("plugins")).unwrap();
    replace_tree(&scratch.join("pristine-citizen"), &e.app.join("citizen"));
    let off = e.svc.resync(ModChangeKind::Uninstalled, Some("bk1".into())).await.unwrap();
    let enabled = |e: &Env| e.svc.list().unwrap().into_iter().filter(|m| m.enabled).map(|m| m.id).collect::<BTreeSet<_>>();
    assert!(off.contains(&m_oiv.id) && off.contains(&m_mixed.id) && off.contains(&"edit-graphics".to_string()), "{off:?}");
    assert_eq!(enabled(&e), BTreeSet::from([m_set.id.clone()]), "CitizenFX-only mods stay on");
    let gs = fs::read_to_string(e.cfx.join("gta5_settings.xml")).unwrap();
    assert!(!gs.contains("<LodScale value=\"0.300000\" />"), "the mixed mod's CitizenFX part went back to base");
    assert!(gs.contains("<Shadow_SoftShadows value=\"4\" />"), "settings mod untouched");
    assert!(e.svc.health().await.unwrap().broken.is_empty(), "registry matches the reset disk");
    // After the reset, mods work again on the clean files (fresh bases).
    let post_reset = snapshot(&e);
    e.svc.toggle(&m_oiv.id, true).await.unwrap();
    assert!(e.app.join("mods/update/update.rpf").is_file());
    e.svc.toggle(&m_oiv.id, false).await.unwrap();
    assert!(diff(&post_reset, &snapshot(&e)).is_empty(), "{:?}", diff(&post_reset, &snapshot(&e)));

    // ---- Undo of the reset: Repair puts the old files back, then publishes Restored.
    replace_tree(&scratch.join("bk/app"), &e.app);
    replace_tree(&scratch.join("bk/cfx"), &e.cfx);
    assert!(diff(&pre_reset, &snapshot(&e)).is_empty());
    let back = e.svc.resync(ModChangeKind::Restored, Some("bk1".into())).await.unwrap();
    assert_eq!(back.len(), off.len());
    assert!(enabled(&e).contains(&m_oiv.id) && enabled(&e).contains(&m_mixed.id));
    assert!(e.svc.health().await.unwrap().broken.is_empty());

    // Everything still uninstalls back to the very first state.
    e.svc.visual_apply(vec![GraphicsChange { file: "visualsettings".into(), key: "lights.cutoff.distance".into(), value: None }]).await.unwrap();
    for id in [&m_oiv.id, &m_mixed.id, &m_set.id] {
        e.svc.uninstall(id).await.unwrap();
    }
    assert!(diff(&before, &snapshot(&e)).is_empty(), "{:?}", diff(&before, &snapshot(&e)));
}
