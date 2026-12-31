//! A library for each media type the stack files that Emby takes, added where its folder
//! exists and no library reads it, and none Emby already holds changed.
//!
//! Emby reads a library whose options name no fetcher as one that fetches from nowhere, so
//! each library is made with the fetchers this Emby has on by default for its kind, and
//! watched for changes on disk.

use async_trait::async_trait;
use lemonfiber_ports::http::Method;
use lemonfiber_ports::service::{Failure, FiledAt, Furnished, Furnishing};
use serde::Deserialize;

use super::{seen, Emby};

const LIBRARIES: &str = "/Library/VirtualFolders";

/// Where Emby names what a library of one kind can be made with.
const AVAILABLE: &str = "/Libraries/AvailableOptions?LibraryContentType=";

const VALIDATE_PATH: &str = "/Environment/ValidatePath";

const NOT_THERE: u16 = 404;

struct Kind {
    media_type: &'static str,
    name: &'static str,
    collection: &'static str,
}

const TAKEN: [Kind; 2] = [
    Kind {
        media_type: "movies",
        name: "Movies",
        collection: "movies",
    },
    Kind {
        media_type: "tv",
        name: "TV Shows",
        collection: "tvshows",
    },
];

#[derive(Deserialize)]
struct Library {
    #[serde(rename = "Name", default)]
    name: String,
    #[serde(rename = "Locations", default)]
    locations: Vec<String>,
}

fn reads(libraries: &[Library], folder: &str) -> bool {
    libraries
        .iter()
        .flat_map(|library| &library.locations)
        .any(|location| location.trim_end_matches('/') == folder.trim_end_matches('/'))
}

fn named(libraries: &[Library], name: &str) -> bool {
    libraries
        .iter()
        .any(|library| library.name.eq_ignore_ascii_case(name))
}

/// What a library of one kind can be made with.
#[derive(Deserialize)]
struct Available {
    #[serde(rename = "TypeOptions", default)]
    types: Vec<AvailableType>,
}

/// What one type of item in such a library can be fetched from.
#[derive(Deserialize)]
struct AvailableType {
    #[serde(rename = "Type")]
    of: String,
    #[serde(rename = "MetadataFetchers", default)]
    metadata: Vec<Fetcher>,
    #[serde(rename = "ImageFetchers", default)]
    images: Vec<Fetcher>,
    #[serde(rename = "DefaultImageOptions", default)]
    image_options: Vec<serde_json::Value>,
}

#[derive(Deserialize)]
struct Fetcher {
    #[serde(rename = "Name")]
    name: String,
    #[serde(rename = "DefaultEnabled", default)]
    on: bool,
}

/// The names of those `fetchers` Emby has on by default, in its own order.
fn on_by_default(fetchers: &[Fetcher]) -> Vec<&str> {
    fetchers
        .iter()
        .filter(|fetcher| fetcher.on)
        .map(|fetcher| fetcher.name.as_str())
        .collect()
}

impl Available {
    /// The options a library is made with, or nothing where Emby has no fetcher on by
    /// default for anything in it.
    fn as_made(&self) -> Option<serde_json::Value> {
        let is_fetched = |one: &AvailableType| one.metadata.iter().any(|fetcher| fetcher.on);
        if !self.types.iter().any(is_fetched) {
            return None;
        }
        let types: Vec<serde_json::Value> = self
            .types
            .iter()
            .map(|one| {
                let metadata = on_by_default(&one.metadata);
                let images = on_by_default(&one.images);
                serde_json::json!({
                    "Type": one.of,
                    "MetadataFetchers": metadata,
                    "MetadataFetcherOrder": metadata,
                    "ImageFetchers": images,
                    "ImageFetcherOrder": images,
                    "ImageOptions": one.image_options,
                })
            })
            .collect();
        Some(serde_json::json!({ "EnableRealtimeMonitor": true, "TypeOptions": types }))
    }
}

impl Emby {
    /// The options a library of `kind` is made with.
    async fn options(&self, kind: &Kind) -> Result<serde_json::Value, Failure> {
        let path = format!("{AVAILABLE}{}", kind.collection);
        let response = self.as_admin(Method::Get, &path, None).await?;
        let available: Available = self.endpoint().decode(
            &response,
            "what Emby can fetch a library's titles from could not be read",
        )?;
        available.as_made().ok_or_else(|| {
            self.endpoint().refused(&format!(
                "Emby has nothing on by default to fetch the titles of {} from, so no library \
                 was made that would name none of them",
                kind.name
            ))
        })
    }

    async fn libraries(&self) -> Result<Vec<Library>, Failure> {
        let response = self.as_admin(Method::Get, LIBRARIES, None).await?;
        self.endpoint()
            .decode(&response, "the libraries Emby holds could not be read")
    }

    async fn exists(&self, folder: &str) -> Result<bool, Failure> {
        let body = serde_json::json!({ "Path": folder, "IsFile": false });
        let response = self
            .as_admin(Method::Post, VALIDATE_PATH, Some(body.to_string()))
            .await?;
        if response.status == NOT_THERE {
            return Ok(false);
        }
        self.endpoint().expect_success(&response).map(|()| true)
    }

    async fn added(&self, kind: &Kind, folder: &str) -> Result<(), Failure> {
        let options = self.options(kind).await?;
        let body = serde_json::json!({
            "Name": kind.name,
            "CollectionType": kind.collection,
            "Paths": [folder],
            "RefreshLibrary": true,
            "LibraryOptions": options,
        });
        let response = self
            .as_admin(Method::Post, LIBRARIES, Some(body.to_string()))
            .await?;
        self.endpoint().expect_success(&response)?;
        for looked in 0..seen::TRIES {
            seen::pause(looked).await;
            if reads(&self.libraries().await?, folder) {
                return Ok(());
            }
        }
        Err(self.endpoint().refused_itself(seen::NOT_SEEN))
    }
}

#[async_trait]
impl Furnishing for Emby {
    async fn furnish(&self, filed: &[FiledAt]) -> Result<Vec<Furnished>, Failure> {
        let mut libraries = self.libraries().await?;
        let mut furnished = Vec::with_capacity(filed.len());
        for one in filed {
            let held = match TAKEN.iter().find(|kind| kind.media_type == one.media_type) {
                None => false,
                Some(_) if reads(&libraries, &one.folder) => true,
                Some(kind) if named(&libraries, kind.name) => false,
                Some(kind) => {
                    let there = self.exists(&one.folder).await?;
                    if there {
                        self.added(kind, &one.folder).await?;
                        libraries.push(Library {
                            name: kind.name.to_owned(),
                            locations: vec![one.folder.clone()],
                        });
                    }
                    there
                }
            };
            furnished.push(Furnished {
                media_type: one.media_type.clone(),
                held,
            });
        }
        Ok(furnished)
    }
}
