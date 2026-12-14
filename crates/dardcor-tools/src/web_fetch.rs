/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;
use url::{Host, Url};

#[derive(Debug, thiserror::Error)]
pub enum WebFetchError {
    #[error("Invalid URL: {0}")]
    InvalidUrl(String),
    #[error("Blocked by SSRF policy: {0}")]
    SsrfBlocked(String),
    #[error("HTTP request failed: {0}")]
    HttpFailed(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebFetchResponse {
    pub url: String,
    pub status: u16,
    pub content_type: String,
    pub text: String,
    pub truncated: bool,
}

pub struct WebFetchTool;

impl WebFetchTool {
    pub fn is_blocked_ipv4(ip: Ipv4Addr) -> bool {
        let octets = ip.octets();
        ip.is_loopback()
            || ip.is_private()
            || ip.is_link_local()
            || ip.is_broadcast()
            || ip.is_unspecified()
            || ip.is_multicast()
            || (octets[0] == 100 && (octets[1] & 0b1100_0000) == 64)
            || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
            || (octets[0] == 198 && (octets[1] == 18 || octets[1] == 19))
    }

    pub fn is_blocked_ipv6(ip: Ipv6Addr) -> bool {
        if let Some(v4) = ip.to_ipv4_mapped() {
            return Self::is_blocked_ipv4(v4);
        }
        let segs = ip.segments();
        ip.is_loopback()
            || ip.is_unspecified()
            || ip.is_multicast()
            || (segs[0] & 0xFE00) == 0xFC00
            || (segs[0] & 0xFFC0) == 0xFE80
    }

    pub fn is_blocked_ip(ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(v4) => Self::is_blocked_ipv4(v4),
            IpAddr::V6(v6) => Self::is_blocked_ipv6(v6),
        }
    }

    pub fn validate_url(raw: &str) -> Result<Url, WebFetchError> {
        let parsed = Url::parse(raw).map_err(|e| WebFetchError::InvalidUrl(e.to_string()))?;
        let scheme = parsed.scheme();
        if scheme != "http" && scheme != "https" {
            return Err(WebFetchError::SsrfBlocked(format!(
                "Disallowed scheme: {}",
                scheme
            )));
        }
        if !parsed.username().is_empty() || parsed.password().is_some() {
            return Err(WebFetchError::SsrfBlocked(
                "Credentials in URL are not allowed".to_string(),
            ));
        }

        match parsed.host() {
            Some(Host::Ipv4(ip)) => {
                if Self::is_blocked_ipv4(ip) {
                    return Err(WebFetchError::SsrfBlocked(format!(
                        "Disallowed IPv4 target: {}",
                        ip
                    )));
                }
            }
            Some(Host::Ipv6(ip)) => {
                if Self::is_blocked_ipv6(ip) {
                    return Err(WebFetchError::SsrfBlocked(format!(
                        "Disallowed IPv6 target: {}",
                        ip
                    )));
                }
            }
            Some(Host::Domain(domain)) => {
                let lower = domain.to_lowercase();
                if lower == "localhost"
                    || lower.ends_with(".localhost")
                    || lower.ends_with(".local")
                    || lower.ends_with(".internal")
                    || lower == "metadata.google.internal"
                {
                    return Err(WebFetchError::SsrfBlocked(format!(
                        "Disallowed host: {}",
                        domain
                    )));
                }
            }
            None => {
                return Err(WebFetchError::InvalidUrl("Missing host".to_string()));
            }
        }

        Ok(parsed)
    }

    pub fn html_to_text(html: &str) -> String {
        let re_script = Regex::new(r"(?is)<script[^>]*>.*?</script>").unwrap();
        let re_style = Regex::new(r"(?is)<style[^>]*>.*?</style>").unwrap();
        let re_tags = Regex::new(r"(?is)<[^>]+>").unwrap();
        let re_ws = Regex::new(r"[ \t\r\n]+").unwrap();

        let no_script = re_script.replace_all(html, " ");
        let no_style = re_style.replace_all(&no_script, " ");
        let no_tags = re_tags.replace_all(&no_style, " ");
        let decoded = no_tags
            .replace("&amp;", "&")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .replace("&nbsp;", " ");
        re_ws.replace_all(&decoded, " ").trim().to_string()
    }

    pub async fn fetch(raw_url: &str, max_chars: usize) -> Result<WebFetchResponse, WebFetchError> {
        let parsed = Self::validate_url(raw_url)?;

        if let Some(host_str) = parsed.host_str() {
            let port = parsed.port_or_known_default().unwrap_or(80);
            let addrs = tokio::net::lookup_host((host_str, port))
                .await
                .map_err(|error| WebFetchError::HttpFailed(error.to_string()))?;
            let mut resolved = false;
            for addr in addrs {
                resolved = true;
                if Self::is_blocked_ip(addr.ip()) {
                    return Err(WebFetchError::SsrfBlocked(format!(
                        "Resolved IP is disallowed: {}",
                        addr.ip()
                    )));
                }
            }
            if !resolved {
                return Err(WebFetchError::HttpFailed(
                    "Host resolved to no addresses".to_owned(),
                ));
            }
        }

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::limited(5))
            .user_agent("Dardcor-Code/1.0.1")
            .build()
            .map_err(|e| WebFetchError::HttpFailed(e.to_string()))?;

        let resp = client
            .get(parsed.clone())
            .send()
            .await
            .map_err(|e| WebFetchError::HttpFailed(e.to_string()))?;

        let final_url = resp.url().to_string();
        Self::validate_url(&final_url)?;
        if let Some(host) = resp.url().host_str() {
            let port = resp.url().port_or_known_default().unwrap_or(80);
            let addrs = tokio::net::lookup_host((host, port))
                .await
                .map_err(|error| WebFetchError::HttpFailed(error.to_string()))?;
            let mut resolved = false;
            for addr in addrs {
                resolved = true;
                if Self::is_blocked_ip(addr.ip()) {
                    return Err(WebFetchError::SsrfBlocked(format!(
                        "Resolved redirect IP is disallowed: {}",
                        addr.ip()
                    )));
                }
            }
            if !resolved {
                return Err(WebFetchError::HttpFailed(
                    "Redirect host resolved to no addresses".to_owned(),
                ));
            }
        }

        let status = resp.status().as_u16();
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("text/plain")
            .to_string();

        let raw_body = resp
            .bytes()
            .await
            .map_err(|e| WebFetchError::HttpFailed(e.to_string()))?;
        let raw_body = String::from_utf8_lossy(&raw_body);

        let extracted = if content_type.contains("text/html") {
            Self::html_to_text(&raw_body)
        } else {
            raw_body.into_owned()
        };

        let (text, truncated) = if extracted.chars().count() > max_chars {
            (extracted.chars().take(max_chars).collect(), true)
        } else {
            (extracted, false)
        };

        Ok(WebFetchResponse {
            url: final_url,
            status,
            content_type,
            text,
            truncated,
        })
    }
}
