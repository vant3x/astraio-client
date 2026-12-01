use std::collections::HashMap;

fn parse_cookie_expiry(s: &str) -> Option<i64> {
    // Try RFC 3339 / ISO 8601
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|dt| dt.timestamp())
        .or_else(|| {
            chrono::DateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f%:z")
                .ok()
                .map(|dt| dt.timestamp())
        })
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f")
                .ok()
                .map(|dt| dt.and_utc().timestamp())
        })
        .or_else(|| {
            chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S")
                .ok()
                .map(|dt| dt.and_utc().timestamp())
        })
        .or_else(|| {
            // Manual parse for RFC 1123: "Thu, 01 Jan 2020 00:00:00 GMT"
            let s = s.trim();
            // Skip day-of-week and comma if present
            let s = if let Some(idx) = s.find(',') {
                s[idx + 1..].trim()
            } else {
                s
            };
            // Parse "DD Mon YYYY HH:MM:SS" and optional timezone
            let parts: Vec<&str> = s.split_whitespace().collect();
            if parts.len() < 4 {
                return None;
            }
            let day: u32 = parts[0].parse().ok()?;
            let month = match parts[1] {
                "Jan" => 1u32,
                "Feb" => 2,
                "Mar" => 3,
                "Apr" => 4,
                "May" => 5,
                "Jun" => 6,
                "Jul" => 7,
                "Aug" => 8,
                "Sep" => 9,
                "Oct" => 10,
                "Nov" => 11,
                "Dec" => 12,
                _ => return None,
            };
            let year: i32 = parts[2].parse().ok()?;
            let time_parts: Vec<&str> = parts[3].split(':').collect();
            if time_parts.len() != 3 {
                return None;
            }
            let hour: u32 = time_parts[0].parse().ok()?;
            let min: u32 = time_parts[1].parse().ok()?;
            let sec: u32 = time_parts[2].parse().ok()?;
            let naive =
                chrono::NaiveDate::from_ymd_opt(year, month, day)?.and_hms_opt(hour, min, sec)?;
            Some(naive.and_utc().timestamp())
        })
}

#[derive(Debug, Clone)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub host_only: bool,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: SameSite,
    #[allow(dead_code)]
    pub expires: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SameSite {
    Strict,
    #[default]
    Lax,
    None,
}

impl std::fmt::Display for SameSite {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Strict => write!(f, "Strict"),
            Self::Lax => write!(f, "Lax"),
            Self::None => write!(f, "None"),
        }
    }
}

impl std::fmt::Display for Cookie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}={}; domain={}; path={}",
            self.name, self.value, self.domain, self.path
        )?;
        if self.secure {
            write!(f, "; Secure")?;
        }
        if self.http_only {
            write!(f, "; HttpOnly")?;
        }
        write!(f, "; SameSite={}", self.same_site)
    }
}

impl Cookie {
    pub fn is_expired(&self, now_timestamp: i64) -> bool {
        match &self.expires {
            Some(expires_str) => {
                if let Some(ts) = parse_cookie_expiry(expires_str) {
                    ts <= now_timestamp
                } else {
                    false
                }
            }
            None => false,
        }
    }

    pub fn path_matches(&self, request_path: &str) -> bool {
        if self.path == "/" {
            return true;
        }
        if request_path == self.path {
            return true;
        }
        if request_path.starts_with(&self.path) {
            if self.path.ends_with('/') {
                return true;
            }
            let next_char = request_path.as_bytes().get(self.path.len());
            return next_char == Some(&b'/') || next_char.is_none();
        }
        false
    }
}

#[derive(Debug, Clone, Default)]
pub struct CookieJar {
    cookies: HashMap<String, Vec<Cookie>>,
}

impl CookieJar {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_from_set_cookie(&mut self, set_cookie_header: &str, request_url: &str) {
        let parts: Vec<&str> = set_cookie_header.split(';').collect();
        if parts.is_empty() {
            return;
        }

        let name_value = parts[0].trim();
        let (name, value) = match name_value.split_once('=') {
            Some((k, v)) => (k.trim().to_string(), v.trim().to_string()),
            None => (name_value.to_string(), String::new()),
        };

        if name.is_empty() {
            return;
        }

        let mut domain = String::new();
        let mut path = None;
        let mut secure = false;
        let mut http_only = false;
        let mut same_site = SameSite::default();
        let mut expires = None;
        let mut max_age = None;

        for part in &parts[1..] {
            let part = part.trim();
            let (name, value) = match part.split_once('=') {
                Some((name, value)) => (name.trim(), Some(value.trim())),
                None => (part, None),
            };
            match name.to_ascii_lowercase().as_str() {
                "httponly" => http_only = true,
                "secure" => secure = true,
                "samesite" => {
                    same_site = match value.unwrap_or_default().to_ascii_lowercase().as_str() {
                        "strict" => SameSite::Strict,
                        "none" => SameSite::None,
                        _ => SameSite::Lax,
                    }
                }
                "domain" => domain = value.unwrap_or_default().to_string(),
                "path" => {
                    path = value
                        .filter(|path| path.starts_with('/'))
                        .map(str::to_string)
                }
                "max-age" => max_age = value.and_then(|value| value.parse::<i64>().ok()),
                "expires" => expires = value.map(str::to_string),
                _ => {}
            }
        }

        let Ok(url) = reqwest::Url::parse(request_url) else {
            return;
        };
        let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
            return;
        };
        if secure && url.scheme() != "https" {
            return;
        }

        let host_only = domain.is_empty();
        if host_only {
            domain = host;
        } else {
            let normalized = domain
                .trim_start_matches('.')
                .trim_end_matches('.')
                .to_ascii_lowercase();

            // RFC 6265 5.3: a response may only set a cookie for a domain it
            // belongs to. Without this check a malicious host could plant
            // cookies for every other site in the jar.
            if normalized.is_empty() || !Self::domain_matches(&host, &normalized) {
                log::warn!("Rejecting cookie for domain '{domain}' from host '{host}'");
                return;
            }

            // Reject public-suffix style domains (`com`, `co.uk` would still
            // need a PSL; single labels cover the common attack).
            if !normalized.contains('.') && normalized != host {
                log::warn!("Rejecting cookie for public suffix domain '{domain}'");
                return;
            }

            if host.parse::<std::net::IpAddr>().is_ok() && normalized != host {
                log::warn!("Rejecting cookie for IP host '{host}' with domain '{domain}'");
                return;
            }

            domain = normalized;
        }

        let path = path.unwrap_or_else(|| {
            let (parent, _) = url.path().rsplit_once('/').unwrap_or_default();
            if parent.is_empty() {
                "/".to_string()
            } else {
                parent.to_string()
            }
        });
        if let Some(age) = max_age {
            let now = chrono::Utc::now().timestamp();
            let timestamp = now.saturating_add(age.max(0)).min(253_402_300_799);
            expires = chrono::DateTime::from_timestamp(timestamp, 0).map(|time| time.to_rfc3339());
        }
        let cookie = Cookie {
            name,
            value,
            domain,
            host_only,
            path,
            secure,
            http_only,
            same_site,
            expires,
        };

        let domain_key = cookie.domain.clone();
        let entry = self.cookies.entry(domain_key).or_default();

        entry.retain(|c| !(c.name == cookie.name && c.path == cookie.path));
        entry.push(cookie);
    }

    pub fn get_cookies_for_url(&self, url: &str) -> Vec<&Cookie> {
        let parsed = match reqwest::Url::parse(url) {
            Ok(u) => u,
            Err(_) => return Vec::new(),
        };

        let host = parsed.host_str().unwrap_or("");
        let is_secure = matches!(parsed.scheme(), "https" | "wss");
        let request_path = parsed.path();
        let now = chrono::Utc::now().timestamp();

        let mut result = Vec::new();

        for (domain, cookies) in &self.cookies {
            if Self::domain_matches(host, domain) {
                for cookie in cookies {
                    if cookie.is_expired(now) || (cookie.host_only && host != domain) {
                        continue;
                    }
                    if cookie.path_matches(request_path) && (!cookie.secure || is_secure) {
                        result.push(cookie);
                    }
                }
            }
        }

        result.sort_by_key(|cookie| std::cmp::Reverse(cookie.path.len()));
        result
    }

    pub fn to_cookie_header(&self, url: &str) -> Option<String> {
        let cookies = self.get_cookies_for_url(url);
        if cookies.is_empty() {
            return None;
        }

        let header = cookies
            .iter()
            .map(|c| {
                let escaped_value = c.value.replace('\\', "\\\\").replace('"', "\\\"");
                format!("{}=\"{}\"", c.name, escaped_value)
            })
            .collect::<Vec<_>>()
            .join("; ");

        Some(header)
    }

    pub fn clear(&mut self) {
        self.cookies.clear();
    }

    pub fn remove_expired(&mut self) {
        let now = chrono::Utc::now().timestamp();
        for cookies in self.cookies.values_mut() {
            cookies.retain(|c| !c.is_expired(now));
        }
        self.cookies.retain(|_, v| !v.is_empty());
    }

    #[allow(dead_code)]
    pub fn clear_domain(&mut self, domain: &str) {
        self.cookies.remove(domain);
    }

    pub fn domain_count(&self) -> usize {
        self.cookies.len()
    }

    pub fn total_count(&self) -> usize {
        self.cookies.values().map(std::vec::Vec::len).sum()
    }

    #[allow(dead_code)]
    pub fn domains(&self) -> Vec<(&str, usize)> {
        self.cookies
            .iter()
            .map(|(d, c)| (d.as_str(), c.len()))
            .collect()
    }

    #[allow(dead_code)]
    pub fn cookies_for_domain(&self, domain: &str) -> Vec<&Cookie> {
        if let Some(v) = self.cookies.get(domain) {
            return v.iter().collect();
        }
        let dotted = format!(".{domain}");
        if let Some(v) = self.cookies.get(&dotted) {
            return v.iter().collect();
        }
        if let Some(stripped) = domain.strip_prefix('.') {
            if let Some(v) = self.cookies.get(stripped) {
                return v.iter().collect();
            }
        }
        Vec::new()
    }

    pub fn cookies_for_domain_mut(&mut self, domain: &str) -> Option<&mut Vec<Cookie>> {
        if self.cookies.contains_key(domain) {
            return self.cookies.get_mut(domain);
        }
        let dotted = format!(".{domain}");
        if self.cookies.contains_key(&dotted) {
            return self.cookies.get_mut(&dotted);
        }
        None
    }

    fn domain_matches(host: &str, cookie_domain: &str) -> bool {
        let cd = cookie_domain
            .strip_prefix('.')
            .unwrap_or(cookie_domain)
            .to_ascii_lowercase();
        let h = host.strip_prefix('.').unwrap_or(host).to_ascii_lowercase();
        if h == cd {
            return true;
        }
        // IP hosts only match themselves; a suffix match would let a cookie
        // for "0.0.1" leak to "127.0.0.1".
        if h.parse::<std::net::IpAddr>().is_ok() {
            return false;
        }
        h.ends_with(&format!(".{cd}"))
    }

    pub fn remove_cookie(&mut self, domain: &str, name: &str, path: &str) -> bool {
        if let Some(cookies) = self.cookies.get_mut(domain) {
            let len_before = cookies.len();
            cookies.retain(|c| !(c.name == name && c.path == path));
            let removed = cookies.len() < len_before;
            if cookies.is_empty() {
                let _ = self.cookies.remove(domain);
            }
            return removed;
        }
        false
    }

    pub fn all_cookies(&self) -> Vec<&Cookie> {
        self.cookies.values().flat_map(|v| v.iter()).collect()
    }

    pub fn to_netscape(&self) -> String {
        let mut lines = vec![
            "# Netscape HTTP Cookie File".to_string(),
            "# https://curl.se/docs/http-cookies.html".to_string(),
            String::new(),
        ];
        for cookie in self.all_cookies() {
            let subdomains = if cookie.host_only { "FALSE" } else { "TRUE" };
            let secure = if cookie.secure { "TRUE" } else { "FALSE" };
            let marker = if cookie.http_only { "#HttpOnly_" } else { "" };
            let expires = cookie
                .expires
                .as_deref()
                .and_then(parse_cookie_expiry)
                .unwrap_or(0);
            lines.push(format!(
                "{marker}{}\t{subdomains}\t{}\t{secure}\t{expires}\t{}\t{}",
                cookie.domain, cookie.path, cookie.name, cookie.value
            ));
        }
        lines.join("\n")
    }

    pub fn from_netscape(content: &str) -> Result<CookieJar, String> {
        let mut jar = CookieJar::new();
        let mut lines = content.lines().peekable();
        while let Some(line) = lines.next() {
            let (http_only, line) = (
                line.starts_with("#HttpOnly_"),
                line.trim_start_matches("#HttpOnly_"),
            );
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let parts: Vec<_> = line.splitn(7, '\t').collect();
            let [domain, subdomains, path, secure, expires, name, ..] = parts.as_slice() else {
                continue;
            };
            let value = parts
                .get(6)
                .copied()
                .or_else(|| lines.next_if(|line| !line.contains('\t') && !line.starts_with('#')))
                .unwrap_or_default();
            jar.insert(Cookie {
                name: name.to_string(),
                value: value.to_string(),
                domain: domain.trim_start_matches('.').to_ascii_lowercase(),
                host_only: !subdomains.eq_ignore_ascii_case("TRUE"),
                path: path.to_string(),
                secure: secure.eq_ignore_ascii_case("TRUE"),
                http_only,
                same_site: SameSite::Lax,
                expires: expires
                    .parse::<i64>()
                    .ok()
                    .filter(|timestamp| *timestamp != 0)
                    .and_then(|timestamp| chrono::DateTime::from_timestamp(timestamp, 0))
                    .map(|timestamp| timestamp.to_rfc3339()),
            });
        }
        Ok(jar)
    }

    #[allow(dead_code)]
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        let cookies: Vec<serde_json::Value> = self
            .all_cookies()
            .iter()
            .map(|c| {
                serde_json::json!({
                    "name": c.name,
                    "value": c.value,
                    "domain": c.domain,
                    "hostOnly": c.host_only,
                    "path": c.path,
                    "secure": c.secure,
                    "httpOnly": c.http_only,
                    "sameSite": c.same_site.to_string(),
                    "expires": c.expires,
                })
            })
            .collect();
        serde_json::to_string_pretty(&cookies)
    }

    pub fn from_json(content: &str) -> Result<CookieJar, String> {
        let cookies: Vec<serde_json::Value> =
            serde_json::from_str(content).map_err(|e| e.to_string())?;
        let mut jar = CookieJar::new();
        for v in cookies {
            let name = v["name"].as_str().unwrap_or("").to_string();
            let value = v["value"].as_str().unwrap_or("").to_string();
            let domain = v["domain"]
                .as_str()
                .unwrap_or("")
                .trim_start_matches('.')
                .to_ascii_lowercase();
            let host_only = v["hostOnly"].as_bool().unwrap_or(true);
            let path = v["path"].as_str().unwrap_or("/").to_string();
            let secure = v["secure"].as_bool().unwrap_or(false);
            let http_only = v["httpOnly"].as_bool().unwrap_or(false);
            let same_site = match v["sameSite"].as_str().unwrap_or("Lax") {
                "Strict" => SameSite::Strict,
                "None" => SameSite::None,
                _ => SameSite::Lax,
            };
            let expires = v["expires"].as_str().map(std::string::ToString::to_string);
            if name.is_empty() || domain.is_empty() {
                continue;
            }
            jar.insert(Cookie {
                name,
                value,
                domain,
                host_only,
                path,
                secure,
                http_only,
                same_site,
                expires,
            });
        }
        Ok(jar)
    }

    #[allow(dead_code)]
    pub fn insert(&mut self, cookie: Cookie) {
        let domain_key = cookie.domain.clone();
        let entry = self.cookies.entry(domain_key).or_default();
        entry.retain(|c| !(c.name == cookie.name && c.path == cookie.path));
        entry.push(cookie);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_only_scope_survives_sqlite_and_exports() {
        let mut jar = CookieJar::new();
        jar.insert_from_set_cookie(
            "session=sample; Secure; HttpOnly",
            "https://parent.example.test/api/login",
        );
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::persistence::database::init_schema(&conn).unwrap();
        crate::persistence::database::save_cookies(&conn, &jar).unwrap();

        let jars = [
            crate::persistence::database::load_cookies(&conn).unwrap(),
            CookieJar::from_json(&jar.to_json_pretty().unwrap()).unwrap(),
            CookieJar::from_netscape(&jar.to_netscape()).unwrap(),
        ];
        for restored in jars {
            assert!(restored
                .to_cookie_header("https://parent.example.test/api/")
                .is_some());
            assert!(restored
                .to_cookie_header("https://child.parent.example.test/api/")
                .is_none());
            assert!(restored
                .to_cookie_header("https://parent.example.test/")
                .is_none());
            assert!(restored
                .to_cookie_header("http://parent.example.test/api/")
                .is_none());
        }
    }

    #[test]
    fn parse_simple_set_cookie() {
        let mut jar = CookieJar::new();
        jar.insert_from_set_cookie("session=abc123", "https://api.example.com/data");
        assert_eq!(jar.total_count(), 1);
        let cookie = &jar.cookies_for_domain("api.example.com")[0];
        assert_eq!(cookie.name, "session");
        assert_eq!(cookie.value, "abc123");
        assert_eq!(cookie.domain, "api.example.com");
        assert_eq!(cookie.path, "/");
    }

    #[test]
    fn parse_set_cookie_with_attributes() {
        let mut jar = CookieJar::new();
        jar.insert_from_set_cookie(
            "token=xyz; Path=/api; Domain=.example.com; Secure; HttpOnly; SameSite=Strict",
            "https://example.com/test",
        );
        assert_eq!(jar.total_count(), 1);
        let cookie = &jar.cookies_for_domain("example.com")[0];
        assert_eq!(cookie.name, "token");
        assert_eq!(cookie.value, "xyz");
        assert_eq!(cookie.path, "/api");
        assert!(cookie.secure);
        assert!(cookie.http_only);
        assert_eq!(cookie.same_site, SameSite::Strict);
    }

    #[test]
    fn parse_set_cookie_domain_defaults_to_host() {
        let mut jar = CookieJar::new();
        jar.insert_from_set_cookie("id=123; Path=/", "https://myhost.com/page");
        assert_eq!(jar.total_count(), 1);
        let cookie = &jar.cookies_for_domain("myhost.com")[0];
        assert_eq!(cookie.domain, "myhost.com");
    }

    #[test]
    fn set_cookie_rejects_cross_domain_attribute() {
        let mut jar = CookieJar::new();
        jar.insert_from_set_cookie("sid=1; Domain=evil.com", "https://example.com/");
        assert_eq!(jar.total_count(), 0);
    }

    #[test]
    fn set_cookie_accepts_parent_domain_attribute() {
        let mut jar = CookieJar::new();
        jar.insert_from_set_cookie("sid=1; Domain=.example.com", "https://api.example.com/");
        assert_eq!(jar.total_count(), 1);
        assert_eq!(jar.get_cookies_for_url("https://example.com/").len(), 1);
    }

    #[test]
    fn set_cookie_rejects_public_suffix_domain() {
        let mut jar = CookieJar::new();
        jar.insert_from_set_cookie("sid=1; Domain=com", "https://example.com/");
        assert_eq!(jar.total_count(), 0);
    }

    #[test]
    fn set_cookie_rejects_subdomain_of_host() {
        let mut jar = CookieJar::new();
        jar.insert_from_set_cookie("sid=1; Domain=api.example.com", "https://example.com/");
        assert_eq!(jar.total_count(), 0);
    }

    #[test]
    fn set_cookie_preserves_path_case() {
        let mut jar = CookieJar::new();
        jar.insert_from_set_cookie("sid=1; Path=/API/v1", "https://example.com/API/v1");
        let cookie = &jar.cookies_for_domain("example.com")[0];
        assert_eq!(cookie.path, "/API/v1");
    }

    #[test]
    fn set_cookie_ip_host_requires_exact_domain() {
        let mut jar = CookieJar::new();
        jar.insert_from_set_cookie("sid=1; Domain=0.0.1", "http://127.0.0.1/");
        assert_eq!(jar.total_count(), 0);

        jar.insert_from_set_cookie("sid=1; Domain=127.0.0.1", "http://127.0.0.1/");
        assert_eq!(jar.total_count(), 1);
    }

    #[test]
    fn get_cookies_for_url_matches_domain() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "a".to_string(),
            value: "1".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        let cookies = jar.get_cookies_for_url("https://example.com/page");
        assert_eq!(cookies.len(), 1);
    }

    #[test]
    fn get_cookies_for_url_matches_subdomain() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "a".to_string(),
            value: "1".to_string(),
            domain: ".example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        let cookies = jar.get_cookies_for_url("https://api.example.com/data");
        assert_eq!(cookies.len(), 1);
    }

    #[test]
    fn domain_matches_exact() {
        assert!(CookieJar::domain_matches("example.com", "example.com"));
    }

    #[test]
    fn domain_matches_subdomain() {
        assert!(CookieJar::domain_matches("api.example.com", ".example.com"));
    }

    #[test]
    fn domain_matches_no_dot_prefix() {
        assert!(CookieJar::domain_matches("api.example.com", "example.com"));
    }

    #[test]
    fn domain_matches_not_related() {
        assert!(!CookieJar::domain_matches("evil.com", "example.com"));
    }

    #[test]
    fn domain_matches_not_substring() {
        assert!(!CookieJar::domain_matches("notexample.com", "example.com"));
    }

    #[test]
    fn expired_cookie_is_filtered() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "old".to_string(),
            value: "1".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: Some("Thu, 01 Jan 2020 00:00:00 GMT".to_string()),
        });
        jar.insert(Cookie {
            name: "fresh".to_string(),
            value: "2".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: Some("Thu, 01 Jan 2099 00:00:00 GMT".to_string()),
        });
        let cookies = jar.get_cookies_for_url("https://example.com/");
        assert_eq!(cookies.len(), 1);
        assert_eq!(cookies[0].name, "fresh");
    }

    #[test]
    fn remove_expired_cleans_jar() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "old".to_string(),
            value: "1".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: Some("Thu, 01 Jan 2020 00:00:00 GMT".to_string()),
        });
        jar.insert(Cookie {
            name: "fresh".to_string(),
            value: "2".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        jar.remove_expired();
        assert_eq!(jar.total_count(), 1);
        assert_eq!(jar.cookies_for_domain("example.com")[0].name, "fresh");
    }

    #[test]
    fn to_cookie_header_escapes_values() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "token".to_string(),
            value: r#"val"ue"#.to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        let header = jar.to_cookie_header("https://example.com/").unwrap();
        assert!(header.contains(r#"token="val\"ue""#));
    }

    #[test]
    fn get_cookies_skips_secure_on_http() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "a".to_string(),
            value: "1".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: true,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        let cookies = jar.get_cookies_for_url("http://example.com/page");
        assert!(cookies.is_empty());
    }

    #[test]
    fn get_cookies_includes_secure_on_https() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "a".to_string(),
            value: "1".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: true,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        let cookies = jar.get_cookies_for_url("https://example.com/page");
        assert_eq!(cookies.len(), 1);
    }

    #[test]
    fn get_cookies_path_match() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "a".to_string(),
            value: "1".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/api".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        assert_eq!(
            jar.get_cookies_for_url("https://example.com/api/data")
                .len(),
            1
        );
        assert!(jar
            .get_cookies_for_url("https://example.com/other")
            .is_empty());
    }

    #[test]
    fn to_cookie_header_format() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "a".to_string(),
            value: "1".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        jar.insert(Cookie {
            name: "b".to_string(),
            value: "2".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        let header = jar.to_cookie_header("https://example.com/page").unwrap();
        assert!(header.contains("a=\"1\""));
        assert!(header.contains("b=\"2\""));
        assert!(header.contains("; "));
    }

    #[test]
    fn insert_replaces_same_name_and_path() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "sid".to_string(),
            value: "old".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        jar.insert(Cookie {
            name: "sid".to_string(),
            value: "new".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        assert_eq!(jar.total_count(), 1);
        assert_eq!(jar.cookies_for_domain("example.com")[0].value, "new");
    }

    #[test]
    fn clear_removes_all() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "a".to_string(),
            value: "1".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        jar.clear();
        assert_eq!(jar.total_count(), 0);
    }

    #[test]
    fn clear_domain_removes_only_that_domain() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "a".to_string(),
            value: "1".to_string(),
            domain: "a.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        jar.insert(Cookie {
            name: "b".to_string(),
            value: "2".to_string(),
            domain: "b.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        jar.clear_domain("a.com");
        assert_eq!(jar.total_count(), 1);
        assert!(jar.cookies_for_domain("a.com").is_empty());
    }

    #[test]
    fn domain_count_and_total_count() {
        let mut jar = CookieJar::new();
        jar.insert(Cookie {
            name: "a".to_string(),
            value: "1".to_string(),
            domain: "a.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        jar.insert(Cookie {
            name: "b".to_string(),
            value: "2".to_string(),
            domain: "a.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        jar.insert(Cookie {
            name: "c".to_string(),
            value: "3".to_string(),
            domain: "b.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: false,
            http_only: false,
            same_site: SameSite::Lax,
            expires: None,
        });
        assert_eq!(jar.domain_count(), 2);
        assert_eq!(jar.total_count(), 3);
    }

    #[test]
    fn same_site_display() {
        assert_eq!(SameSite::Strict.to_string(), "Strict");
        assert_eq!(SameSite::Lax.to_string(), "Lax");
        assert_eq!(SameSite::None.to_string(), "None");
    }

    #[test]
    fn cookie_display() {
        let c = Cookie {
            name: "sid".to_string(),
            value: "abc".to_string(),
            domain: "example.com".to_string(),
            host_only: false,
            path: "/".to_string(),
            secure: true,
            http_only: true,
            same_site: SameSite::Strict,
            expires: None,
        };
        let s = c.to_string();
        assert!(s.contains("sid=abc"));
        assert!(s.contains("example.com"));
        assert!(s.contains("Secure"));
        assert!(s.contains("HttpOnly"));
    }
}
