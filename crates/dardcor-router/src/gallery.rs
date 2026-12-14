/*---------------------------------------------------------------------------------------------
 *  Copyright (c) Dardcor Corporation. All rights reserved.
 *  Licensed under the MIT License. See License.txt in the project root for license information.
 *--------------------------------------------------------------------------------------------*/
use serde_json::{json, Value};
use std::sync::mpsc::Sender;
use std::time::Duration;

const ROOT: &str = "https://marketplace.visualstudio.com/_apis/public/gallery";
const QUERY_FLAGS: u32 = 915;

#[derive(Clone, Debug)]
pub struct Listing {
    pub id: String,
    pub title: String,
    pub description: String,
    pub publisher: String,
    pub publisher_display_name: String,
    pub verified_publisher: bool,
    pub version: String,
    pub installs: u64,
    pub rating: f64,
    pub rating_count: u64,
    pub icon_url: Option<String>,
    pub icon_fallback_url: Option<String>,
    pub details_url: Option<String>,
    pub categories: Vec<String>,
    pub tags: Vec<String>,
    pub repository_url: Option<String>,
}

#[derive(Clone, Debug)]
pub struct IconRequest {
    pub id: String,
    pub version: String,
    pub primary_url: Option<String>,
    pub fallback_url: Option<String>,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(20))
        .user_agent("Dardcor-Code/1.0.1")
        .build()
        .map_err(|e| e.to_string())
}

fn asset(id: &str, version: &str, kind: &str) -> Result<String, String> {
    let (publisher, name) = id.split_once('.').ok_or("Invalid extension ID")?;
    for part in [publisher, name, version] {
        if part.is_empty()
            || part.starts_with('.')
            || !part
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
        {
            return Err("Invalid marketplace identifier".into());
        }
    }
    Ok(format!("{ROOT}/publishers/{publisher}/vsextensions/{name}/{version}/assets/Microsoft.VisualStudio.Services.{kind}"))
}

async fn fetch(req: reqwest::RequestBuilder, limit: usize) -> Result<Vec<u8>, String> {
    let mut response = req
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > limit {
            return Err("Marketplace response exceeds size limit".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn runtime() -> Result<tokio::runtime::Runtime, String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())
}

fn find_file_source(files: Option<&Vec<Value>>, asset_type: &str) -> Option<String> {
    files?
        .iter()
        .find(|f| f["assetType"].as_str() == Some(asset_type))
        .and_then(|f| f["source"].as_str())
        .filter(|s| s.starts_with("https://"))
        .map(str::to_string)
}

fn find_property(props: Option<&Vec<Value>>, key: &str) -> Option<String> {
    props?
        .iter()
        .find(|p| p["key"].as_str() == Some(key))
        .and_then(|p| p["value"].as_str())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

pub fn parse_search_response(data: &Value) -> Result<Vec<Listing>, String> {
    let results = data["results"][0]["extensions"]
        .as_array()
        .ok_or("Invalid gallery response")?;
    let mut rows = Vec::new();
    for item in results {
        let Some(publisher) = item["publisher"]["publisherName"].as_str() else {
            continue;
        };
        let Some(name) = item["extensionName"].as_str() else {
            continue;
        };
        let Some(ver_obj) = item["versions"].as_array().and_then(|v| v.first()) else {
            continue;
        };
        let Some(version) = ver_obj["version"].as_str() else {
            continue;
        };
        let stat = |key: &str| {
            item["statistics"]
                .as_array()
                .and_then(|a| a.iter().find(|s| s["statisticName"] == key))
                .and_then(|s| s["value"].as_f64())
                .unwrap_or_default()
        };
        let files = ver_obj["files"].as_array();
        let props = ver_obj["properties"].as_array();
        let id = format!("{publisher}.{name}");
        let icon_url = find_file_source(files, "Microsoft.VisualStudio.Services.Icons.Default")
            .or_else(|| find_file_source(files, "Microsoft.VisualStudio.Services.Icons.Small"))
            .or_else(|| {
                ver_obj["assetUri"]
                    .as_str()
                    .filter(|s| s.starts_with("https://"))
                    .map(|base| {
                        format!(
                            "{}/Microsoft.VisualStudio.Services.Icons.Default",
                            base.trim_end_matches('/')
                        )
                    })
            });
        let icon_fallback_url = ver_obj["fallbackAssetUri"]
            .as_str()
            .filter(|s| s.starts_with("https://"))
            .map(|base| {
                format!(
                    "{}/Microsoft.VisualStudio.Services.Icons.Default",
                    base.trim_end_matches('/')
                )
            })
            .or_else(|| asset(&id, version, "Icons.Default").ok());
        let details_url =
            find_file_source(files, "Microsoft.VisualStudio.Services.Content.Details");
        let repository_url =
            find_property(props, "Microsoft.VisualStudio.Services.Links.Source")
                .or_else(|| find_property(props, "Microsoft.VisualStudio.Services.Links.GitHub"))
                .or_else(|| {
                    find_property(props, "Microsoft.VisualStudio.Services.Links.Getstarted")
                });
        let publisher_display_name = item["publisher"]["displayName"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(publisher)
            .to_string();
        let verified_publisher = item["publisher"]["flags"]
            .as_str()
            .is_some_and(|f| f.contains("verified"))
            || item["publisher"]["isDomainVerified"]
                .as_bool()
                .unwrap_or(false);
        let categories = item["categories"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        let tags = item["tags"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .filter(|t| !t.starts_with("__"))
                    .collect()
            })
            .unwrap_or_default();
        rows.push(Listing {
            id,
            title: item["displayName"].as_str().unwrap_or(name).into(),
            description: item["shortDescription"].as_str().unwrap_or_default().into(),
            publisher: publisher.into(),
            publisher_display_name,
            verified_publisher,
            version: version.into(),
            installs: stat("install") as u64,
            rating: stat("averagerating"),
            rating_count: stat("ratingcount") as u64,
            icon_url,
            icon_fallback_url,
            details_url,
            categories,
            tags,
            repository_url,
        });
    }
    Ok(rows)
}

pub fn search(query: &str, page: usize) -> Result<Vec<Listing>, String> {
    runtime()?.block_on(async {
        let client = client()?;
        let mut criteria = vec![json!({"filterType":8,"value":"Microsoft.VisualStudio.Code"})];
        if let Some(ids) = query.strip_prefix("@id:") {
            criteria.extend(
                ids.split(',')
                    .map(|id| json!({"filterType":7,"value":id.trim()})),
            );
        } else {
            criteria.push(json!({"filterType":10,"value":query}));
        }
        let req = client
            .post(format!("{ROOT}/extensionquery"))
            .header("Accept", "application/json;api-version=7.2-preview.1")
            .json(&json!({"filters":[{"criteria":criteria,
                "pageNumber":page,"pageSize":25,"sortBy":0,"sortOrder":0}],"flags": QUERY_FLAGS}));
        let data: Value = serde_json::from_slice(&fetch(req, 8 * 1024 * 1024).await?)
            .map_err(|e| e.to_string())?;
        parse_search_response(&data)
    })
}

async fn fetch_single_icon(client: &reqwest::Client, req: &IconRequest) -> Vec<u8> {
    let mut candidates = Vec::new();
    if let Some(ref primary) = req.primary_url {
        candidates.push(primary.clone());
    }
    if let Some(ref fallback) = req.fallback_url {
        if !candidates.contains(fallback) {
            candidates.push(fallback.clone());
        }
    }
    if candidates.is_empty() {
        if let Ok(url) = asset(&req.id, &req.version, "Icons.Default") {
            candidates.push(url);
        }
    }
    for url in candidates {
        if let Ok(bytes) = fetch(
            client.get(&url).timeout(Duration::from_secs(6)),
            512 * 1024,
        )
        .await
        {
            if !bytes.is_empty() {
                return bytes;
            }
        }
    }
    Vec::new()
}

pub fn fetch_icons(requests: Vec<IconRequest>, tx: Sender<(String, Vec<u8>)>, on_each: impl Fn() + Send + Sync + 'static) {
    let Ok(rt) = runtime() else {
        return;
    };
    let Ok(client) = client() else {
        return;
    };
    rt.block_on(async move {
        let mut join_set = tokio::task::JoinSet::new();
        let mut iter = requests.into_iter();
        let max_concurrent = 8usize;
        for _ in 0..max_concurrent {
            if let Some(req) = iter.next() {
                let c = client.clone();
                join_set.spawn(async move {
                    let bytes = fetch_single_icon(&c, &req).await;
                    (req.id, bytes)
                });
            }
        }
        while let Some(res) = join_set.join_next().await {
            if let Ok((id, bytes)) = res {
                if tx.send((id, bytes)).is_err() {
                    break;
                }
                on_each();
            }
            if let Some(req) = iter.next() {
                let c = client.clone();
                join_set.spawn(async move {
                    let bytes = fetch_single_icon(&c, &req).await;
                    (req.id, bytes)
                });
            }
        }
    });
}

pub fn icon(id: &str, version: &str) -> Result<Vec<u8>, String> {
    runtime()?.block_on(async {
        fetch(
            client()?
                .get(asset(id, version, "Icons.Default")?)
                .timeout(Duration::from_secs(5)),
            512 * 1024,
        )
        .await
    })
}

pub fn details(details_url: &str) -> Result<String, String> {
    if !details_url.starts_with("https://") {
        return Err("Invalid details URL".into());
    }
    runtime()?.block_on(async {
        let bytes = fetch(
            client()?
                .get(details_url)
                .timeout(Duration::from_secs(10)),
            1024 * 1024,
        )
        .await?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
}

pub fn package(id: &str, version: &str) -> Result<Vec<u8>, String> {
    runtime()?.block_on(async {
        fetch(
            client()?.get(asset(id, version, "VSIXPackage")?),
            64 * 1024 * 1024,
        )
        .await
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_gallery_files_stats_and_publisher_metadata() {
        let sample = json!({
            "results": [{
                "extensions": [{
                    "publisher": {
                        "publisherName": "sst-dev",
                        "displayName": "SST",
                        "flags": "verified"
                    },
                    "extensionName": "opencode",
                    "displayName": "opencode",
                    "shortDescription": "opencode for VS Code",
                    "categories": ["AI", "Other"],
                    "tags": ["ai", "__ext_tag"],
                    "statistics": [
                        { "statisticName": "install", "value": 42500.0 },
                        { "statisticName": "averagerating", "value": 4.85 },
                        { "statisticName": "ratingcount", "value": 19.0 }
                    ],
                    "versions": [{
                        "version": "1.0.1",
                        "fallbackAssetUri": "https://sst-dev.gallerycdn.vsassets.io/extensions/sst-dev/opencode/1.0.1/1",
                        "files": [
                            {
                                "assetType": "Microsoft.VisualStudio.Services.Icons.Default",
                                "source": "https://sst-dev.gallerycdn.vsassets.io/extensions/sst-dev/opencode/1.0.1/1/Microsoft.VisualStudio.Services.Icons.Default"
                            },
                            {
                                "assetType": "Microsoft.VisualStudio.Services.Content.Details",
                                "source": "https://sst-dev.gallerycdn.vsassets.io/extensions/sst-dev/opencode/1.0.1/1/Microsoft.VisualStudio.Services.Content.Details"
                            }
                        ],
                        "properties": [
                            {
                                "key": "Microsoft.VisualStudio.Services.Links.Source",
                                "value": "https://github.com/sst/opencode"
                            }
                        ]
                    }]
                }]
            }]
        });

        let rows = parse_search_response(&sample).expect("parse should succeed");
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.id, "sst-dev.opencode");
        assert_eq!(r.publisher, "sst-dev");
        assert_eq!(r.publisher_display_name, "SST");
        assert!(r.verified_publisher);
        assert_eq!(r.installs, 42500);
        assert!((r.rating - 4.85).abs() < 0.001);
        assert_eq!(r.rating_count, 19);
        assert_eq!(
            r.icon_url.as_deref(),
            Some("https://sst-dev.gallerycdn.vsassets.io/extensions/sst-dev/opencode/1.0.1/1/Microsoft.VisualStudio.Services.Icons.Default")
        );
        assert_eq!(
            r.details_url.as_deref(),
            Some("https://sst-dev.gallerycdn.vsassets.io/extensions/sst-dev/opencode/1.0.1/1/Microsoft.VisualStudio.Services.Content.Details")
        );
        assert_eq!(
            r.repository_url.as_deref(),
            Some("https://github.com/sst/opencode")
        );
        assert_eq!(r.categories, vec!["AI", "Other"]);
        assert_eq!(r.tags, vec!["ai"]);
    }
}
