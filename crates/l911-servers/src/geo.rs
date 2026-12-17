//! Offline country + ASN lookup (SYSTEM.md 2.1.3): DB-IP Lite, CC BY 4.0 (`data/ATTRIBUTION.md`).
//! No request about an IP ever leaves the machine.
//!
//! The databases ship gzip-compressed inside the binary. On first use they are unpacked once to
//! `<cache>/geo/` and memory-mapped, so they cost page cache instead of ~18 MB of private RAM.
//! A newer edition placed in that folder (same file name pattern, e.g. by the updater) is preferred.

use maxminddb::{geoip2, Mmap, Reader};
use std::net::IpAddr;
use std::path::{Path, PathBuf};

pub const BUNDLED_EDITION: &str = "2026-12";
const COUNTRY_GZ: &[u8] = include_bytes!("../data/dbip-country-lite-2026-12.mmdb.gz");
const ASN_GZ: &[u8] = include_bytes!("../data/dbip-asn-lite-2026-12.mmdb.gz");

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GeoInfo {
    pub country: Option<String>,
    pub asn: Option<u32>,
    pub asn_org: Option<String>,
}

pub struct Geo {
    country: Reader<Mmap>,
    asn: Reader<Mmap>,
    pub edition: String,
}

impl Geo {
    /// Opens (unpacking the bundled databases into `dir` when needed).
    pub fn open(dir: &Path) -> std::io::Result<Geo> {
        std::fs::create_dir_all(dir)?;
        let country_path = Self::ensure(dir, "country", COUNTRY_GZ)?;
        let asn_path = Self::ensure(dir, "asn", ASN_GZ)?;
        let edition = edition_of(&country_path).unwrap_or_else(|| BUNDLED_EDITION.to_string());
        let open = |p: &Path| {
            // SAFETY (memmap): the files live in our own cache dir and are only ever replaced by
            // rename, never modified in place.
            unsafe { Reader::open_mmap(p) }.map_err(|e| std::io::Error::other(e.to_string()))
        };
        Ok(Geo { country: open(&country_path)?, asn: open(&asn_path)?, edition })
    }

    /// Newest `dbip-<kind>-lite-YYYY-MM.mmdb` in `dir`; unpacks the bundled one if it is newer.
    fn ensure(dir: &Path, kind: &str, gz: &[u8]) -> std::io::Result<PathBuf> {
        let bundled = dir.join(format!("dbip-{kind}-lite-{BUNDLED_EDITION}.mmdb"));
        let newest = newest_edition(dir, kind);
        if let Some(p) = newest {
            if edition_of(&p).as_deref() >= Some(BUNDLED_EDITION) {
                return Ok(p);
            }
        }
        if !bundled.exists() {
            let mut bytes = Vec::with_capacity(gz.len() * 3);
            std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(gz), &mut bytes)?;
            l911_core::fsutil::write_atomic(&bundled, &bytes).map_err(|e| std::io::Error::other(e.to_string()))?;
        }
        Ok(bundled)
    }

    pub fn lookup(&self, ip: IpAddr) -> GeoInfo {
        let mut out = GeoInfo::default();
        if let Ok(r) = self.country.lookup(ip) {
            if let Ok(Some(c)) = r.decode::<geoip2::Country>() {
                out.country = c.country.iso_code.map(|s| s.to_string());
            }
        }
        if let Ok(r) = self.asn.lookup(ip) {
            if let Ok(Some(a)) = r.decode::<geoip2::Asn>() {
                out.asn = a.autonomous_system_number;
                out.asn_org = a.autonomous_system_organization.map(|s| s.to_string());
            }
        }
        out
    }
}

fn edition_of(p: &Path) -> Option<String> {
    let name = p.file_name()?.to_str()?;
    let ed = name.strip_suffix(".mmdb")?.rsplit("-lite-").next()?;
    (ed.len() == 7 && ed.as_bytes()[4] == b'-').then(|| ed.to_string())
}

fn newest_edition(dir: &Path, kind: &str) -> Option<PathBuf> {
    let prefix = format!("dbip-{kind}-lite-");
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".mmdb"))
        })
        .filter(|p| edition_of(p).is_some())
        .max_by_key(|p| edition_of(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_databases_answer_offline() {
        let dir = tempfile::tempdir().unwrap();
        let geo = Geo::open(dir.path()).unwrap();
        assert_eq!(geo.edition, BUNDLED_EDITION);
        // 1.1.1.1 is Cloudflare's public resolver (AS13335).
        let g = geo.lookup("1.1.1.1".parse().unwrap());
        assert_eq!(g.asn, Some(13335));
        assert!(g.country.is_some());
        // 8.8.8.8 → Google, US
        let g = geo.lookup("8.8.8.8".parse().unwrap());
        assert_eq!(g.asn, Some(15169));
        assert_eq!(g.country.as_deref(), Some("US"));
        // Private space has no record.
        assert_eq!(geo.lookup("192.168.1.1".parse().unwrap()), GeoInfo::default());
        // Second open reuses the unpacked files.
        let again = Geo::open(dir.path()).unwrap();
        assert_eq!(again.lookup("8.8.8.8".parse().unwrap()).asn, Some(15169));
    }

    #[test]
    fn edition_names() {
        assert_eq!(edition_of(Path::new("x/dbip-asn-lite-2027-01.mmdb")).as_deref(), Some("2027-01"));
        assert_eq!(edition_of(Path::new("x/other.mmdb")), None);
    }
}
