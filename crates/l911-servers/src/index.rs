//! In-memory search index (SYSTEM.md 2.1 "البحث"): name, tags, resources, code, address;
//! fuzzy match ranked by match quality and player count; filters + sort over the whole list
//! in < 50 ms for ~30k servers (tested below).

use crate::model::{FacetCount, Facets, Framework, ListFilters, ListResult, PageReq, Server, ServerRow, SortKey};
use crate::text::{clip, color_for, locale_language};
use l911_core::events::EndpointKind;
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// Lower-cased text kept next to each server.
struct Text {
    /// plain name + project name
    name: String,
    /// Which of a–z / 0–9 occur in `name`: a fuzzy candidate must contain every token char.
    mask: u64,
    /// key, tags, resources, address, locale
    hay: String,
    lang: Option<String>,
    tags: Vec<String>,
}

#[derive(Default)]
pub struct Index {
    servers: Vec<Server>,
    text: Vec<Text>,
    by_key: HashMap<String, usize>,
    by_endpoint: HashMap<String, usize>,
    /// Server positions pre-sorted once per list (players desc, upvotes desc, name asc), so a
    /// query only filters in that order instead of sorting 30k rows each time.
    by_players: Vec<u32>,
    by_upvotes: Vec<u32>,
    by_name: Vec<u32>,
    /// Unix ms the underlying list was fetched.
    pub list_at: Option<i64>,
}

/// Per-request context the index does not own.
#[derive(Default)]
pub struct SearchCtx<'a> {
    pub favorites: Option<&'a HashSet<String>>,
    pub pings: Option<&'a HashMap<String, u32>>,
}

fn norm_endpoint(e: &str) -> String {
    e.trim().trim_end_matches('/').to_ascii_lowercase()
}

impl Index {
    pub fn new(servers: Vec<Server>, list_at: Option<i64>) -> Index {
        let mut by_key = HashMap::with_capacity(servers.len());
        let mut by_endpoint = HashMap::with_capacity(servers.len());
        let mut text = Vec::with_capacity(servers.len());
        for (i, s) in servers.iter().enumerate() {
            by_key.insert(s.key.clone(), i);
            for e in &s.connect_endpoints {
                by_endpoint.insert(norm_endpoint(e), i);
            }
            let mut name = s.name_plain.to_lowercase();
            if let Some(p) = &s.project_name {
                name.push(' ');
                name.push_str(&p.to_lowercase());
            }
            let mut hay = String::with_capacity(128);
            hay.push_str(&s.key.to_lowercase());
            for t in &s.tags {
                hay.push(' ');
                hay.push_str(&t.to_lowercase());
            }
            for r in &s.resources {
                hay.push(' ');
                hay.push_str(&r.to_lowercase());
            }
            for e in &s.connect_endpoints {
                hay.push(' ');
                hay.push_str(&e.to_lowercase());
            }
            if let Some(l) = &s.locale {
                hay.push(' ');
                hay.push_str(&l.to_lowercase());
            }
            text.push(Text {
                mask: char_mask(&name),
                name,
                hay,
                lang: s.locale.as_deref().and_then(locale_language),
                tags: s.tags.iter().map(|t| t.to_lowercase()).collect(),
            });
        }
        let all = || (0..servers.len() as u32).collect::<Vec<u32>>();
        let mut by_players = all();
        by_players.sort_by(|a, b| servers[*b as usize].clients.cmp(&servers[*a as usize].clients));
        let mut by_upvotes = all();
        by_upvotes.sort_by(|a, b| {
            let (a, b) = (&servers[*a as usize], &servers[*b as usize]);
            b.upvote_power.cmp(&a.upvote_power).then(b.clients.cmp(&a.clients))
        });
        let mut by_name = all();
        by_name.sort_by(|a, b| text[*a as usize].name.cmp(&text[*b as usize].name));
        Index { servers, text, by_key, by_endpoint, by_players, by_upvotes, by_name, list_at }
    }

    pub fn len(&self) -> usize {
        self.servers.len()
    }
    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
    }
    pub fn servers(&self) -> &[Server] {
        &self.servers
    }
    pub fn get(&self, key: &str) -> Option<&Server> {
        self.by_key.get(key).map(|i| &self.servers[*i])
    }
    /// The listed server that announced this connect endpoint (`ip:port` or URL).
    pub fn by_endpoint(&self, endpoint: &str) -> Option<&Server> {
        self.by_endpoint.get(&norm_endpoint(endpoint)).map(|i| &self.servers[*i])
    }

    pub fn row(&self, s: &Server, ctx: &SearchCtx) -> ServerRow {
        ServerRow {
            key: s.key.clone(),
            name_plain: s.name_plain.clone(),
            project_name: s.project_name.clone(),
            description: s.description.as_deref().map(|d| clip(d, 140)),
            clients: s.clients,
            max_clients: s.max_clients,
            locale: s.locale.clone(),
            country: s.country.clone(),
            tags: s.tags.iter().take(8).cloned().collect(),
            framework: s.framework,
            framework_source: s.framework_source,
            banner_url: s.banner_url.clone(),
            icon_url: s.icon_url.clone(),
            endpoint_kind: s.endpoint.as_ref().map(|e| e.kind),
            enforce_build: s.enforce_build,
            upvote_power: s.upvote_power,
            allowlisted: s.allowlisted,
            favorite: ctx.favorites.is_some_and(|f| f.contains(&s.key)),
            ping_ms: ctx.pings.and_then(|p| p.get(&s.key).copied()),
            color: color_for(&s.key),
        }
    }

    fn passes(&self, i: usize, f: &ListFilters, tags: &[String], ctx: &SearchCtx) -> bool {
        let s = &self.servers[i];
        let t = &self.text[i];
        if s.clients < f.min_players {
            return false;
        }
        if f.hide_empty && s.clients == 0 {
            return false;
        }
        if f.hide_full && s.max_clients > 0 && s.clients >= s.max_clients {
            return false;
        }
        if f.hide_allowlisted && s.allowlisted {
            return false;
        }
        if let Some(b) = f.build {
            if s.enforce_build != Some(b) {
                return false;
            }
        }
        if f.favorites_only && !ctx.favorites.is_some_and(|fav| fav.contains(&s.key)) {
            return false;
        }
        if !f.countries.is_empty() && !s.country.as_ref().is_some_and(|c| f.countries.iter().any(|x| x.eq_ignore_ascii_case(c))) {
            return false;
        }
        if !f.languages.is_empty() && !t.lang.as_ref().is_some_and(|l| f.languages.iter().any(|x| x.eq_ignore_ascii_case(l))) {
            return false;
        }
        if !f.frameworks.is_empty() && !f.frameworks.contains(&s.framework) {
            return false;
        }
        if !f.endpoint_kinds.is_empty() && !s.endpoint.as_ref().is_some_and(|e| f.endpoint_kinds.contains(&e.kind)) {
            return false;
        }
        tags.iter().all(|want| t.tags.iter().any(|have| have == want))
    }

    /// Search + filter + sort + page over the whole list.
    pub fn search(&self, query: &str, filters: &ListFilters, sort: SortKey, page: PageReq, ctx: &SearchCtx) -> ListResult {
        let started = Instant::now();
        let tokens: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).filter(|t| !t.is_empty()).take(8).collect();
        let tags: Vec<String> = filters.tags.iter().map(|t| t.to_lowercase()).collect();
        let mut hits: Vec<(usize, f32)> = Vec::with_capacity(if tokens.is_empty() { self.servers.len() } else { 2048 });
        // Walk a pre-sorted order when it already is the requested one (no per-query sort).
        let order: Option<&[u32]> = match sort {
            SortKey::Players => Some(&self.by_players),
            SortKey::Relevance if tokens.is_empty() => Some(&self.by_players),
            SortKey::Upvotes => Some(&self.by_upvotes),
            SortKey::Name => Some(&self.by_name),
            _ => None,
        };
        let natural = || 0..self.servers.len();
        let positions: Box<dyn Iterator<Item = usize>> = match order {
            Some(o) => Box::new(o.iter().map(|i| *i as usize)),
            None => Box::new(natural()),
        };
        for i in positions {
            if !self.passes(i, filters, &tags, ctx) {
                continue;
            }
            let Some(score) = match_score(&tokens, &self.text[i], &self.servers[i].key) else {
                continue;
            };
            hits.push((i, score));
        }
        let s = &self.servers;
        let pings = ctx.pings;
        match sort {
            _ if order.is_some() => {}
            SortKey::Relevance => {
                for h in hits.iter_mut() {
                    h.1 += ((s[h.0].clients as f32) + 1.0).ln() * 12.0;
                }
                hits.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(s[b.0].clients.cmp(&s[a.0].clients)));
            }
            SortKey::Players | SortKey::Upvotes | SortKey::Name => {}
            SortKey::Ping => {
                let p = |i: usize| pings.and_then(|m| m.get(&s[i].key).copied()).unwrap_or(u32::MAX);
                hits.sort_unstable_by(|a, b| p(a.0).cmp(&p(b.0)).then(s[b.0].clients.cmp(&s[a.0].clients)));
            }
        }
        let total = hits.len() as u32;
        let limit = page.limit.clamp(1, 500) as usize;
        let rows = hits.iter().skip(page.offset as usize).take(limit).map(|(i, _)| self.row(&s[*i], ctx)).collect();
        ListResult { total, rows, took_ms: started.elapsed().as_secs_f64() * 1000.0, list_at: self.list_at, refreshing: false }
    }

    pub fn facets(&self) -> Facets {
        let mut countries: HashMap<&str, u32> = HashMap::new();
        let mut langs: HashMap<&str, u32> = HashMap::new();
        let mut tags: HashMap<&str, (u32, &str)> = HashMap::new();
        let mut fws: HashMap<Framework, u32> = HashMap::new();
        let mut players = 0u32;
        for (s, t) in self.servers.iter().zip(&self.text) {
            players = players.saturating_add(s.clients);
            if let Some(c) = &s.country {
                *countries.entry(c).or_default() += 1;
            }
            if let Some(l) = &t.lang {
                *langs.entry(l).or_default() += 1;
            }
            for (lc, orig) in t.tags.iter().zip(&s.tags) {
                tags.entry(lc).or_insert((0, orig)).0 += 1;
            }
            *fws.entry(s.framework).or_default() += 1;
        }
        fn top<'a>(m: impl Iterator<Item = (&'a str, u32)>, n: usize) -> Vec<FacetCount> {
            let mut v: Vec<FacetCount> = m.map(|(value, count)| FacetCount { value: value.to_string(), count }).collect();
            v.sort_by(|a, b| b.count.cmp(&a.count).then(a.value.cmp(&b.value)));
            v.truncate(n);
            v
        }
        Facets {
            total: self.servers.len() as u32,
            players_online: players,
            countries: top(countries.into_iter(), 60),
            languages: top(langs.into_iter(), 40),
            tags: top(tags.into_values().map(|(c, o)| (o, c)), 48),
            frameworks: top(fws.into_iter().map(|(f, c)| (f.as_str(), c)), 8),
        }
    }

    /// Servers per endpoint kind, in `EndpointKind` declaration order.
    pub fn endpoint_kinds(&self) -> Vec<(EndpointKind, u32)> {
        let mut m: Vec<(EndpointKind, u32)> = Vec::new();
        for s in &self.servers {
            if let Some(e) = &s.endpoint {
                match m.iter_mut().find(|(k, _)| *k == e.kind) {
                    Some((_, c)) => *c += 1,
                    None => m.push((e.kind, 1)),
                }
            }
        }
        m
    }
}

/// Bit per ASCII letter/digit present; other chars share one bit.
fn char_mask(s: &str) -> u64 {
    s.bytes().fold(0u64, |m, b| {
        m | match b {
            b'a'..=b'z' => 1 << (b - b'a'),
            b'0'..=b'9' => 1 << (26 + b - b'0'),
            _ if b >= 0x80 => 1 << 36,
            _ => 0,
        }
    })
}

/// `None` = some token does not match. Exact code ≫ name substring ≫ other text ≫ fuzzy name.
fn match_score(tokens: &[String], t: &Text, key: &str) -> Option<f32> {
    let mut total = 0.0;
    for tok in tokens {
        let score = if key.eq_ignore_ascii_case(tok) {
            1000.0
        } else if let Some(pos) = t.name.find(tok.as_str()) {
            let word_start = pos == 0 || !t.name.as_bytes()[pos - 1].is_ascii_alphanumeric();
            100.0 + if word_start { 40.0 } else { 0.0 } + if pos == 0 { 20.0 } else { 0.0 }
        } else if t.hay.contains(tok.as_str()) {
            40.0
        } else if tok.chars().count() >= 3 && char_mask(tok) & !t.mask == 0 {
            fuzzy(tok, &t.name)?
        } else {
            return None;
        };
        total += score;
    }
    Some(total)
}

/// Subsequence match of `needle` in `hay` (both lower-case): 0–30, higher for tighter matches.
fn fuzzy(needle: &str, hay: &str) -> Option<f32> {
    // `str::find(char)` runs on the optimised memchr in std, even in debug builds.
    let mut pos = 0usize;
    let mut first = None;
    let mut last = 0usize;
    let mut runs = 0u32;
    let mut prev_end = usize::MAX;
    for c in needle.chars() {
        let i = pos + hay[pos..].find(c)?;
        pos = i + c.len_utf8();
        if first.is_none() {
            first = Some(i);
        }
        if i == prev_end {
            runs += 1;
        }
        prev_end = i + c.len_utf8();
        last = i;
    }
    let span = (last - first.unwrap_or(0) + 1) as f32;
    let n = needle.chars().count() as f32;
    // Reject very scattered matches (they are noise on 30k names).
    if span > n * 3.0 {
        return None;
    }
    Some(10.0 + 10.0 * (n / span) + 10.0 * (runs as f32 / n))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Endpoint, EndpointSource, FrameworkSource};

    fn server(i: usize) -> Server {
        const WORDS: [&str; 12] = ["Night", "City", "Desert", "Harbor", "Neon", "Royal", "Liberty", "Vinewood", "Coast", "Patrol", "Street", "Empire"];
        const TAGS: [&str; 8] = ["roleplay", "arabic", "serious", "economy", "drift", "police", "whitelist", "pvp"];
        const LOCALES: [&str; 6] = ["ar-SA", "en-US", "pt-BR", "fr-FR", "de-DE", "ar-AE"];
        const FWS: [Framework; 5] = [Framework::QbCore, Framework::Esx, Framework::Vrp, Framework::Qbox, Framework::Unknown];
        let name = format!("{} {} RP {}", WORDS[i % 12], WORDS[(i / 12) % 12], i);
        Server {
            key: format!("k{i:06x}"),
            name_raw: format!("^1{name}"),
            name_plain: name.clone(),
            project_name: Some(name),
            description: Some("Serious roleplay community with custom jobs".into()),
            clients: ((i * 7919) % 300) as u32,
            max_clients: 256,
            gametype: String::new(),
            mapname: String::new(),
            locale: Some(LOCALES[i % 6].into()),
            country: Some(LOCALES[i % 6][3..].into()),
            tags: vec![TAGS[i % 8].into(), TAGS[(i / 8) % 8].into(), "fivem".into()],
            resources: Vec::new(),
            server_version: None,
            enforce_build: Some([3095, 3258, 3407][i % 3]),
            pure_level: None,
            onesync: None,
            framework: FWS[i % 5],
            framework_source: FrameworkSource::Tags,
            anticheat: Vec::new(),
            banner_url: None,
            icon_version: None,
            icon_url: None,
            discord: None,
            connect_endpoints: vec![format!("203.0.{}.{}:30120", (i / 250) % 250, i % 250)],
            endpoint: Some(Endpoint {
                address: format!("203.0.{}.{}:30120", (i / 250) % 250, i % 250),
                kind: if i.is_multiple_of(4) { EndpointKind::Relay } else { EndpointKind::Direct },
                country: None,
                asn: None,
                asn_org: None,
                provider: None,
                source: EndpointSource::Api,
            }),
            owner_name: None,
            upvote_power: (i % 50) as u32,
            peak_players: None,
            allowlisted: i.is_multiple_of(10),
            last_seen: String::new(),
            details_at: None,
        }
    }

    fn index(n: usize) -> Index {
        Index::new((0..n).map(server).collect(), Some(1))
    }

    #[test]
    fn search_and_filter_30k_under_50ms() {
        let idx = index(30_000);
        let favs: HashSet<String> = (0..50).map(|i| format!("k{i:06x}")).collect();
        let ctx = SearchCtx { favorites: Some(&favs), pings: None };
        let filters = ListFilters {
            languages: vec!["ar".into()],
            frameworks: vec![Framework::QbCore, Framework::Esx],
            tags: vec!["roleplay".into()],
            hide_full: true,
            min_players: 5,
            ..Default::default()
        };
        let cases: [(&str, &ListFilters, SortKey); 5] = [
            ("", &ListFilters::default(), SortKey::Players),
            ("night city", &ListFilters::default(), SortKey::Relevance),
            ("ngt cty", &ListFilters::default(), SortKey::Relevance),
            ("harbor", &filters, SortKey::Relevance),
            ("", &filters, SortKey::Name),
        ];
        // warm-up (first-touch allocations)
        idx.search("x", &ListFilters::default(), SortKey::Relevance, PageReq::default(), &ctx);
        for (q, f, sort) in cases {
            // Best of 3: the bound is about the algorithm, not about other processes on the machine.
            let mut ms = f64::MAX;
            let mut total = 0;
            for _ in 0..3 {
                let t = Instant::now();
                total = idx.search(q, f, sort, PageReq::default(), &ctx).total;
                ms = ms.min(t.elapsed().as_secs_f64() * 1000.0);
            }
            eprintln!("query {q:?}: {ms:.1} ms, {total} hits");
            assert!(ms < 50.0, "query {q:?} took {ms:.1} ms");
            assert!(total > 0, "query {q:?} found nothing");
        }
    }

    #[test]
    fn ranking_and_filters_are_correct() {
        let idx = index(2_000);
        let ctx = SearchCtx::default();
        // exact code first
        let r = idx.search("k0007cf", &ListFilters::default(), SortKey::Relevance, PageReq::default(), &ctx);
        assert_eq!(r.rows[0].key, "k0007cf");
        // every token must match
        let r = idx.search("desert harbor", &ListFilters::default(), SortKey::Relevance, PageReq { offset: 0, limit: 500 }, &ctx);
        assert!(r.total > 0);
        assert!(r.rows.iter().all(|row| {
            let n = row.name_plain.to_lowercase();
            n.contains("desert") && n.contains("harbor")
        }));
        // fuzzy: "vnwd" is too scattered for 4 chars only when spread; "vinwod" matches Vinewood
        let r = idx.search("vinwod", &ListFilters::default(), SortKey::Relevance, PageReq::default(), &ctx);
        assert!(r.rows.iter().all(|row| row.name_plain.contains("Vinewood")));
        assert!(r.total > 0);
        // tags (all of), case-insensitive; players sort descending
        let f = ListFilters { tags: vec!["PVP".into()], ..Default::default() };
        let r = idx.search("", &f, SortKey::Players, PageReq { offset: 0, limit: 500 }, &ctx);
        assert!(r.rows.iter().all(|row| row.tags.iter().any(|t| t == "pvp")));
        assert!(r.rows.windows(2).all(|w| w[0].clients >= w[1].clients));
        // country + endpoint kind + allowlisted + build
        let f = ListFilters {
            countries: vec!["sa".into()],
            endpoint_kinds: vec![EndpointKind::Relay],
            hide_allowlisted: true,
            build: Some(3095),
            ..Default::default()
        };
        let r = idx.search("", &f, SortKey::Players, PageReq { offset: 0, limit: 500 }, &ctx);
        assert!(r.total > 0);
        for row in &r.rows {
            assert_eq!(row.country.as_deref(), Some("SA"));
            assert_eq!(row.endpoint_kind, Some(EndpointKind::Relay));
            assert!(!row.allowlisted);
            assert_eq!(row.enforce_build, Some(3095));
        }
        // paging
        let all = idx.search("", &ListFilters::default(), SortKey::Players, PageReq { offset: 0, limit: 20 }, &ctx);
        let p2 = idx.search("", &ListFilters::default(), SortKey::Players, PageReq { offset: 10, limit: 10 }, &ctx);
        assert_eq!(all.rows[10..20].iter().map(|r| &r.key).collect::<Vec<_>>(), p2.rows.iter().map(|r| &r.key).collect::<Vec<_>>());
        assert_eq!(all.total, 2_000);
    }

    #[test]
    fn facets_and_lookup() {
        let idx = index(600);
        let f = idx.facets();
        assert_eq!(f.total, 600);
        assert!(f.languages.iter().any(|l| l.value == "ar"));
        assert!(f.tags.iter().any(|t| t.value == "roleplay"));
        assert_eq!(idx.get("k000001").unwrap().key, "k000001");
        assert_eq!(idx.by_endpoint("203.0.0.5:30120").unwrap().key, "k000005");
        assert!(idx.by_endpoint("198.51.100.1:30120").is_none());
    }

    #[test]
    fn fuzzy_scores() {
        assert!(fuzzy("nght", "night city").is_some());
        assert!(fuzzy("xyz", "night city").is_none());
        assert!(fuzzy("nty", "n...........t..........y").is_none(), "too scattered");
        assert!(fuzzy("night", "night city").unwrap() > fuzzy("nght", "night city").unwrap());
    }
}
