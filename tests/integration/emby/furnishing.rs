use super::{reader, sent, SIGNED_IN};
use lemonfiber_fixtures::http::{Answer, Fake};
use lemonfiber_ports::http::Method;
use lemonfiber_ports::service::{Failure, FiledAt, Furnished, Furnishing as _};

const MOVIES: &str = "/data/media/movies";

const TV: &str = "/data/media/tv";

const READING_TV: &str =
    r#"[{"Name":"TV Shows","Locations":["/data/media/tv/"],"CollectionType":"tvshows"}]"#;

fn filed(media_type: &str, folder: &str) -> FiledAt {
    FiledAt {
        media_type: media_type.to_owned(),
        folder: folder.to_owned(),
    }
}

fn furnished(media_type: &str, held: bool) -> Furnished {
    Furnished {
        media_type: media_type.to_owned(),
        held,
    }
}

/// What Emby can make a library of any kind with: one fetcher on by default and one off for
/// a film, and only pictures for a set of them.
const AVAILABLE: &str = r#"{"TypeOptions":[
    {"Type":"Movie",
     "MetadataFetchers":[{"Name":"TheMovieDb","DefaultEnabled":true},{"Name":"The Open Movie Database","DefaultEnabled":false}],
     "ImageFetchers":[{"Name":"TheTVDB","DefaultEnabled":true},{"Name":"FanArt"},{"Name":"TheMovieDb","DefaultEnabled":true}],
     "DefaultImageOptions":[{"Type":"Primary","Limit":1,"MinWidth":0}]},
    {"Type":"BoxSet","ImageFetchers":[{"Name":"FanArt","DefaultEnabled":true}]}
]}"#;

fn holding(libraries: &str, folder_there: u16, added: u16) -> std::sync::Arc<Fake> {
    offering(
        Answer::reply(200, AVAILABLE),
        libraries,
        folder_there,
        added,
    )
}

fn offering(
    available: Answer,
    libraries: &str,
    folder_there: u16,
    added: u16,
) -> std::sync::Arc<Fake> {
    let mut after: serde_json::Value = serde_json::from_str(libraries).unwrap_or_default();
    if let Some(after) = after.as_array_mut() {
        after.push(serde_json::json!({ "Name": "Movies", "Locations": [MOVIES] }));
    }
    let libraries = vec![
        Answer::reply(200, libraries),
        Answer::reply(200, after.to_string()),
    ];
    shelves(available, libraries, folder_there, added)
}

/// An Emby whose libraries read as each of `libraries` in turn.
fn shelves(
    available: Answer,
    libraries: Vec<Answer>,
    folder_there: u16,
    added: u16,
) -> std::sync::Arc<Fake> {
    Fake::by_route_in_turn(vec![
        (
            Method::Post,
            "/Users/AuthenticateByName",
            vec![Answer::reply(200, SIGNED_IN)],
        ),
        (Method::Get, "/Libraries/AvailableOptions", vec![available]),
        (Method::Get, "/Library/VirtualFolders", libraries),
        (
            Method::Post,
            "/Environment/ValidatePath",
            vec![Answer::reply(folder_there, "")],
        ),
        (
            Method::Post,
            "/Library/VirtualFolders",
            vec![Answer::reply(added, "")],
        ),
    ])
}

fn written(fake: &Fake) -> Vec<(Method, String)> {
    fake.requests()
        .into_iter()
        .filter(|asked| {
            asked.method != Method::Get && !asked.url.contains("/Users/AuthenticateByName")
        })
        .map(|asked| (asked.method, asked.url))
        .collect()
}

#[tokio::test]
async fn a_library_is_added_for_a_folder_no_library_reads_and_one_that_does_is_left_alone() {
    let fake = holding(READING_TV, 204, 204);
    assert_eq!(
        reader(&fake)
            .furnish(&[filed("movies", MOVIES), filed("tv", TV)])
            .await
            .ok(),
        Some(vec![furnished("movies", true), furnished("tv", true)])
    );
    assert_eq!(
        written(&fake),
        vec![
            (
                Method::Post,
                "http://127.0.0.1:8096/Environment/ValidatePath".to_owned()
            ),
            (
                Method::Post,
                "http://127.0.0.1:8096/Library/VirtualFolders".to_owned()
            ),
        ]
    );
    assert_eq!(
        sent(&fake, Method::Post, "/Environment/ValidatePath"),
        serde_json::json!({ "Path": MOVIES, "IsFile": false })
    );
    assert_eq!(
        sent(&fake, Method::Post, "/Library/VirtualFolders"),
        serde_json::json!({
            "Name": "Movies",
            "CollectionType": "movies",
            "Paths": [MOVIES],
            "RefreshLibrary": true,
            "LibraryOptions": { "EnableRealtimeMonitor": true, "TypeOptions": [
                {
                    "Type": "Movie",
                    "MetadataFetchers": ["TheMovieDb"],
                    "MetadataFetcherOrder": ["TheMovieDb"],
                    "ImageFetchers": ["TheTVDB", "TheMovieDb"],
                    "ImageFetcherOrder": ["TheTVDB", "TheMovieDb"],
                    "ImageOptions": [{ "Type": "Primary", "Limit": 1, "MinWidth": 0 }],
                },
                {
                    "Type": "BoxSet",
                    "MetadataFetchers": [],
                    "MetadataFetcherOrder": [],
                    "ImageFetchers": ["FanArt"],
                    "ImageFetcherOrder": ["FanArt"],
                    "ImageOptions": [],
                },
            ] }
        })
    );
    let offered: Vec<String> = fake
        .requests()
        .into_iter()
        .map(|asked| asked.url)
        .filter(|url| url.contains("/Libraries/AvailableOptions"))
        .collect();
    assert_eq!(
        offered,
        ["http://127.0.0.1:8096/Libraries/AvailableOptions?LibraryContentType=movies"]
    );
}

#[tokio::test]
async fn no_library_is_made_where_emby_names_nothing_to_fetch_its_titles_from() {
    let off = r#"{"TypeOptions":[{"Type":"Movie","MetadataFetchers":[{"Name":"TheMovieDb","DefaultEnabled":false}],"ImageFetchers":[{"Name":"FanArt","DefaultEnabled":true}]}]}"#;
    for available in [
        Answer::reply(200, "{}"),
        Answer::reply(200, off),
        Answer::reply(200, "not json"),
        Answer::reply(500, ""),
        Answer::Silent,
    ] {
        let fake = offering(available, "[]", 204, 204);
        assert!(reader(&fake)
            .furnish(&[filed("movies", MOVIES)])
            .await
            .is_err());
        assert!(!written(&fake)
            .iter()
            .any(|(_, url)| url.contains("/Library/VirtualFolders")));
    }
    let told = reader(&offering(Answer::reply(200, off), "[]", 204, 204))
        .furnish(&[filed("movies", MOVIES)])
        .await;
    assert!(matches!(
        told,
        Err(Failure::Refused { detail, .. }) if detail.contains("titles of Movies")
    ));
}

#[tokio::test]
async fn a_folder_that_is_not_there_is_not_held_and_nothing_is_added() {
    let fake = holding("[]", 404, 204);
    assert_eq!(
        reader(&fake).furnish(&[filed("tv", TV)]).await.ok(),
        Some(vec![furnished("tv", false)])
    );
    assert!(!written(&fake)
        .iter()
        .any(|(_, url)| url.contains("/Library/VirtualFolders")));
}

#[tokio::test]
async fn a_type_emby_does_not_take_or_a_name_already_taken_is_not_held_and_nothing_changes() {
    let fake = holding(
        r#"[{"Name":"movies","Locations":["/elsewhere"],"CollectionType":"movies"}]"#,
        204,
        204,
    );
    assert_eq!(
        reader(&fake)
            .furnish(&[
                filed("podcasts", "/data/media/podcasts"),
                filed("movies", MOVIES)
            ])
            .await
            .ok(),
        Some(vec![
            furnished("podcasts", false),
            furnished("movies", false)
        ])
    );
    assert!(written(&fake).is_empty());
}

#[tokio::test]
async fn libraries_that_cannot_be_read_a_folder_check_refused_or_an_add_refused_are_failures() {
    let unread = holding("not json", 204, 204);
    assert!(reader(&unread)
        .furnish(&[filed("movies", MOVIES)])
        .await
        .is_err());
    let unchecked = holding("[]", 500, 204);
    assert!(reader(&unchecked)
        .furnish(&[filed("movies", MOVIES)])
        .await
        .is_err());
    let refusing = holding("[]", 204, 500);
    assert!(matches!(
        reader(&refusing).furnish(&[filed("movies", MOVIES)]).await,
        Err(Failure::Refused { .. })
    ));
}

#[tokio::test(start_paused = true)]
async fn a_library_that_does_not_show_is_looked_for_again_and_never_added_twice() {
    let empty = vec![Answer::reply(200, "[]")];
    let fake = shelves(Answer::reply(200, AVAILABLE), empty, 204, 204);
    let told = reader(&fake).furnish(&[filed("movies", MOVIES)]).await;
    assert!(told.is_err_and(|why| why.to_string().contains("does not show it")));
    let added = written(&fake)
        .into_iter()
        .filter(|(_, url)| url.contains("/Library/VirtualFolders"))
        .count();
    assert_eq!(added, 1);
}
