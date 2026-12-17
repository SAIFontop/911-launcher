//! FiveM's own crash metadata: the crash signature and three-word name its crash dialog uses,
//! `citizen\crash-data.json` (known names → FiveM's explanation), `data\cache\crashometry`
//! and `data\cache\error-pickup`.
//!
//! The naming follows citizenfx/fivem `code/client/launcher/MiniDump.cpp` (`HashCrash`,
//! `UnblameCrash`, `CrashWordList.h`). `HashString` is not defined in that file; it is assumed
//! to be Jenkins one-at-a-time (joaat) without lower-casing. That assumption is **unverified**
//! (docs/findings/crash.md), so names are shown as "computed" and only ever used as extra evidence.

use std::collections::HashMap;
use std::path::Path;

/// humanhash word list as shipped in FiveM's `CrashWordList.h` (256 words).
pub const WORDS: [&str; 256] = [
    "ack", "alabama", "alanine", "alaska", "alpha", "angel", "apart", "april", "arizona", "arkansas", "artist", "asparagus",
    "aspen", "august", "autumn", "avocado", "bacon", "bakerloo", "batman", "beer", "berlin", "beryllium", "black", "blossom",
    "blue", "bluebird", "bravo", "bulldog", "burger", "butter", "california", "carbon", "cardinal", "carolina", "carpet",
    "cat", "ceiling", "charlie", "chicken", "coffee", "cola", "cold", "colorado", "comet", "connecticut", "crazy", "cup",
    "dakota", "december", "delaware", "delta", "diet", "don", "double", "early", "earth", "east", "echo", "edward", "eight",
    "eighteen", "eleven", "emma", "enemy", "equal", "failed", "fanta", "fifteen", "fillet", "finch", "fish", "five", "fix",
    "floor", "florida", "football", "four", "fourteen", "foxtrot", "freddie", "friend", "fruit", "gee", "georgia", "glucose",
    "golf", "green", "grey", "hamper", "happy", "harry", "hawaii", "helium", "high", "hot", "hotel", "hydrogen", "idaho",
    "illinois", "india", "indigo", "ink", "iowa", "island", "item", "jersey", "jig", "johnny", "juliet", "july", "jupiter",
    "kansas", "kentucky", "kilo", "king", "kitten", "lactose", "lake", "lamp", "lemon", "leopard", "lima", "lion", "lithium",
    "london", "louisiana", "low", "magazine", "magnesium", "maine", "mango", "march", "mars", "maryland", "massachusetts",
    "may", "mexico", "michigan", "mike", "minnesota", "mirror", "mississippi", "missouri", "mobile", "mockingbird", "monkey",
    "montana", "moon", "mountain", "muppet", "music", "nebraska", "neptune", "network", "nevada", "nine", "nineteen",
    "nitrogen", "north", "november", "nuts", "october", "ohio", "oklahoma", "one", "orange", "oranges", "oregon", "oscar",
    "oven", "oxygen", "papa", "paris", "pasta", "pennsylvania", "pip", "pizza", "pluto", "potato", "princess", "purple",
    "quebec", "queen", "quiet", "red", "river", "robert", "robin", "romeo", "rugby", "sad", "salami", "saturn", "september",
    "seven", "seventeen", "shade", "sierra", "single", "sink", "six", "sixteen", "skylark", "snake", "social", "sodium",
    "solar", "south", "spaghetti", "speaker", "spring", "stairway", "steak", "stream", "summer", "sweet", "table", "tango",
    "ten", "tennessee", "tennis", "texas", "thirteen", "three", "timing", "triple", "twelve", "twenty", "two", "uncle",
    "undress", "uniform", "uranus", "utah", "vegan", "venus", "vermont", "victor", "video", "violet", "virginia",
    "washington", "west", "whiskey", "white", "william", "winner", "winter", "wisconsin", "wolfram", "wyoming", "xray",
    "yankee", "yellow", "zebra", "zulu",
];

/// Jenkins one-at-a-time.
pub fn joaat(s: &str) -> u32 {
    let mut h: u32 = 0;
    for b in s.bytes() {
        h = h.wrapping_add(u32::from(b));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

/// `HashCrash`: three words from the low three bytes of the hash, lowest first.
pub fn crash_words(key: &str) -> String {
    let h = joaat(key);
    format!("{}-{}-{}", WORDS[(h & 0xFF) as usize], WORDS[((h >> 8) & 0xFF) as usize], WORDS[((h >> 16) & 0xFF) as usize])
}

/// FiveM's crash key for an exception in `module` at `offset` (RVA), already "unblamed":
/// the game image becomes `GTA5_b<build>.exe`, any other module keeps its lower-cased name.
pub fn signature(module: &str, offset: u64, build: Option<u32>) -> String {
    let lower = module.to_lowercase();
    if lower.ends_with(".exe") {
        match build {
            Some(b) => format!("GTA5_b{b}.exe+{offset:X}"),
            None => format!("FiveM.exe+{offset:X}"),
        }
    } else {
        format!("{lower}+{offset:X}")
    }
}

/// `citizen\crash-data.json`: `{ "three-word-name": "explanation" }`.
pub fn load_crash_data(path: &Path) -> HashMap<String, String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<HashMap<String, serde_json::Value>>(&s).ok())
        .map(|m| m.into_iter().filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string()))).collect())
        .unwrap_or_default()
}

/// Keys read from `crashometry`. Everything else (e.g. the Rockstar account id) is skipped.
const CRASHOMETRY_KEYS: [&str; 2] = ["gpu_name", "gpu_id"];

/// `data\cache\crashometry`: records of `u32 key_len, u32 value_len, key, value`.
/// Returns only allow-listed keys.
pub fn parse_crashometry(bytes: &[u8]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut i = 0usize;
    while i + 8 <= bytes.len() {
        let kl = u32::from_le_bytes(bytes[i..i + 4].try_into().unwrap()) as usize;
        let vl = u32::from_le_bytes(bytes[i + 4..i + 8].try_into().unwrap()) as usize;
        i += 8;
        if kl > 256 || vl > 4096 || i + kl + vl > bytes.len() {
            break;
        }
        let key = String::from_utf8_lossy(&bytes[i..i + kl]).to_string();
        let val = &bytes[i + kl..i + kl + vl];
        i += kl + vl;
        if CRASHOMETRY_KEYS.contains(&key.as_str()) {
            out.insert(key, String::from_utf8_lossy(val).to_string());
        }
    }
    out
}

/// `data\cache\error-pickup`: the fatal error FiveM showed (only `message` is read).
pub fn parse_error_pickup(text: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    v.get("message").and_then(|m| m.as_str()).map(str::to_string).filter(|m| !m.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_list_shape() {
        assert_eq!(WORDS.len(), 256);
        assert_eq!(WORDS[0], "ack");
        assert_eq!(WORDS[255], "zulu");
        let mut sorted = WORDS.to_vec();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 256, "words are unique");
    }

    #[test]
    fn joaat_known_values() {
        // Well-known GTA joaat hashes.
        assert_eq!(joaat("adder"), 0xB779A091);
        assert_eq!(joaat(""), 0);
    }

    #[test]
    fn signature_and_name_are_stable() {
        assert_eq!(signature("FiveM_b3258_GTAProcess.exe", 0x1a2b3c, Some(3258)), "GTA5_b3258.exe+1A2B3C");
        assert_eq!(signature("NVWGF2UMX.dll", 0xabc, Some(3258)), "nvwgf2umx.dll+ABC");
        let a = crash_words("GTA5_b3258.exe+1A2B3C");
        assert_eq!(a, crash_words("GTA5_b3258.exe+1A2B3C"));
        assert_eq!(a.split('-').count(), 3);
        assert_ne!(a, crash_words("GTA5_b3258.exe+1A2B3D"));
    }

    #[test]
    fn crashometry_only_keeps_allowed_keys() {
        let mut b = Vec::new();
        for (k, v) in [("RockstarId", "12345"), ("gpu_name", "Test GPU"), ("last_server_url", "http://1.2.3.4:30120/")] {
            b.extend((k.len() as u32).to_le_bytes());
            b.extend((v.len() as u32).to_le_bytes());
            b.extend(k.as_bytes());
            b.extend(v.as_bytes());
        }
        let m = parse_crashometry(&b);
        assert_eq!(m.len(), 1);
        assert_eq!(m["gpu_name"], "Test GPU");
        // Truncated input does not panic.
        assert!(parse_crashometry(&b[..10]).is_empty());
    }

    #[test]
    fn error_pickup() {
        assert_eq!(parse_error_pickup(r#"{"message":"Out of memory","line":1}"#).as_deref(), Some("Out of memory"));
        assert_eq!(parse_error_pickup("nope"), None);
    }
}
