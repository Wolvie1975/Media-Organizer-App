//! End-to-end: a fake two-drive library in a temp dir, scanned in-process,
//! queried through the HTTP router.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use mediaorg_api::settings::DriveSetting;
use mediaorg_api::{DriveRole, Settings};
use mediaorg_core::Catalog;
use mediaorg_service::platform::ExistsProbe;
use mediaorg_service::{AppState, Shared, api, scan};
use serde_json::Value;
use tower::ServiceExt;

const TOKEN: &str = "test-token-0123456789";

struct Fixture {
    _dir: tempfile::TempDir,
    drive1: PathBuf,
    drive2: PathBuf,
    state: Shared,
    app: Router,
}

fn put(root: &Path, rel: &str, content: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, content).unwrap();
}

fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let drive1 = dir.path().join("media1");
    let drive2 = dir.path().join("media2");

    // drive1: the movie drive
    put(&drive1, "Movies/Alien (1979)/Alien (1979).mkv", b"alien");
    put(&drive1, "Movies/Alien (1979)/Alien (1979).en.srt", b"sub");
    put(&drive1, "Movies/Dune (1984)/Dune (1984).mkv", b"dune84");
    put(&drive1, "Movies/Dune (2021)/Dune (2021).mkv", b"dune21");
    put(&drive1, "Movies/Heat (1995)/Heat (1995).mkv", b"heat");
    put(&drive1, "Movies/Untitled.mkv", b"x");
    put(&drive1, "Movies/Orphan/Orphan.en.srt", b"sub");
    put(&drive1, "Movies/Alien (1979)/Sample/clip.mkv", b"ignored");
    put(&drive1, "Movies/Alien (1979)/poster.jpg", b"not media");
    put(
        &drive1,
        "TV Shows/Lost/Season 2/Lost - S02E01.mkv",
        b"lost201",
    );
    put(&drive1, "Downloads/random clip.mkv", b"x");
    // drive2: the TV drive
    put(
        &drive2,
        "TV Shows/Lost/Season 1/Lost - S01E01.mkv",
        b"lost101",
    );
    put(
        &drive2,
        "TV Shows/Lost/Season 1/Lost - S01E03.mkv",
        b"lost103",
    );
    put(&drive2, "Movies/Heat (1995)/Heat (1995).mkv", b"heat");

    let drive = |label: &str, root: &Path, role| DriveSetting {
        label: label.into(),
        root: root.to_string_lossy().into_owned(),
        uuid: None,
        role,
        removable: false,
    };
    let settings = Settings {
        drives: vec![
            drive("drive1", &drive1, DriveRole::Movies),
            drive("drive2", &drive2, DriveRole::Tv),
        ],
        ..Default::default()
    };
    let state = AppState::new(
        Catalog::open(dir.path().join("catalog.db")).unwrap(),
        settings,
        dir.path().join("settings.toml"),
        TOKEN.into(),
        Arc::new(ExistsProbe),
    );
    let app = api::router(state.clone());
    Fixture {
        _dir: dir,
        drive1,
        drive2,
        state,
        app,
    }
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder().method(method).uri(uri);
    if let Some(t) = token {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let req = match body {
        Some(b) => req
            .header("Content-Type", "application/json")
            .body(Body::from(b.to_string())),
        None => req.body(Body::empty()),
    }
    .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let json = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    };
    (status, json)
}

async fn get(app: &Router, uri: &str) -> Value {
    let (status, json) = call(app, "GET", uri, Some(TOKEN), None).await;
    assert_eq!(status, StatusCode::OK, "GET {uri}: {json}");
    json
}

fn kinds(problems: &Value) -> BTreeMap<String, i64> {
    problems["counts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["kind"].as_str().unwrap().to_string(),
                c["count"].as_i64().unwrap(),
            )
        })
        .collect()
}

/// (rel path, size, mtime, content hash) of every file under `root`.
fn snapshot(root: &Path) -> Vec<(String, u64, std::time::SystemTime, String)> {
    let mut out: Vec<_> = walkdir::WalkDir::new(root)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file())
        .map(|e| {
            let meta = e.metadata().unwrap();
            let hash = blake3::hash(&std::fs::read(e.path()).unwrap())
                .to_hex()
                .to_string();
            (
                e.path().to_string_lossy().into_owned(),
                meta.len(),
                meta.modified().unwrap(),
                hash,
            )
        })
        .collect();
    out.sort();
    out
}

#[tokio::test]
async fn requires_token() {
    let f = fixture();
    assert_eq!(
        call(&f.app, "GET", "/status", None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &f.app,
            "GET",
            "/status",
            Some("wrong-token-0123456789"),
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(&f.app, "GET", "/status", Some(TOKEN), None).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn scan_finds_titles_and_exact_locations() {
    let f = fixture();
    scan::full_scan(f.state.clone()).await.unwrap();

    let status = get(&f.app, "/status").await;
    assert_eq!(status["file_count"], 12, "{status}"); // sample clip and poster excluded
    assert_eq!(status["movie_count"], 5);
    assert_eq!(status["show_count"], 1);

    // The spec's phase 2 acceptance check: /titles?q=alien gives drive and path.
    let page = get(&f.app, "/titles?q=alien").await;
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["drive_badge"], "drive1");
    let detail = get(&f.app, "/titles/m-alien-1979").await;
    let file = &detail["files"][0];
    let abs = file["abs_path"].as_str().unwrap();
    assert!(abs.starts_with(&*f.drive1.to_string_lossy()), "{abs}");
    assert!(
        abs.ends_with("Movies/Alien (1979)/Alien (1979).mkv"),
        "{abs}"
    );
    assert_eq!(file["drive"], "drive1");
    assert_eq!(file["subtitles"].as_array().unwrap().len(), 1);

    // Remakes are separate titles; the ignored Sample folder is not catalogued.
    assert_eq!(get(&f.app, "/titles?q=dune").await["total"], 2);
    assert_eq!(get(&f.app, "/titles?q=clip").await["total"], 0);

    // The show is split across drives.
    let shows = get(&f.app, "/titles?kind=show").await;
    assert_eq!(shows["items"][0]["title_id"], "s-lost");
    assert_eq!(shows["items"][0]["drive_badge"], "split");
    let lost = get(&f.app, "/titles/s-lost").await;
    assert_eq!(lost["seasons"][0]["drives"], serde_json::json!(["drive2"]));
    assert_eq!(lost["seasons"][1]["drives"], serde_json::json!(["drive1"]));

    // Drive filter and paging.
    assert_eq!(get(&f.app, "/titles?drive=drive2").await["total"], 2);
    let p2 = get(&f.app, "/titles?per_page=2&page=2").await;
    assert_eq!(p2["items"].as_array().unwrap().len(), 2);
    assert_eq!(p2["total"], 6);

    assert_eq!(
        call(&f.app, "GET", "/titles/m-nothing-0", Some(TOKEN), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );

    let drives = get(&f.app, "/drives").await;
    assert_eq!(drives[0]["label"], "drive1");
    assert_eq!(drives[0]["mounted"], true);
    assert_eq!(drives[1]["show_count"], 1);
    assert!(
        drives[0]["space"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["label"] == "Movies")
    );

    assert!(
        !get(&f.app, "/activity?limit=5")
            .await
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn checks_report_every_problem_kind() {
    let f = fixture();
    scan::full_scan(f.state.clone()).await.unwrap();
    let problems = get(&f.app, "/problems").await;
    let counts = kinds(&problems);
    assert_eq!(counts.get("duplicate"), Some(&1), "{problems}");
    assert_eq!(counts.get("split_show"), Some(&1));
    assert_eq!(counts.get("wrong_drive"), Some(&2)); // Heat on drive2, Lost S02 on drive1
    assert_eq!(counts.get("missing_episode"), Some(&1));
    assert_eq!(counts.get("naming"), Some(&2)); // Untitled (no year), random clip (outside)
    assert_eq!(counts.get("orphan_subtitle"), Some(&1));

    let items = problems["items"].as_array().unwrap();
    let dup = items.iter().find(|p| p["kind"] == "duplicate").unwrap();
    assert!(
        dup["detail"].as_str().unwrap().contains("(exact copy)"),
        "{dup}"
    );
    assert_eq!(dup["title"], "Heat");
    let missing = items
        .iter()
        .find(|p| p["kind"] == "missing_episode")
        .unwrap();
    assert_eq!(missing["detail"], "Lost season 1: missing E02");

    // Filter by kind.
    let only = get(&f.app, "/problems?kind=naming").await;
    assert_eq!(only["items"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn dismissed_problem_stays_dismissed_after_rescan() {
    let f = fixture();
    scan::full_scan(f.state.clone()).await.unwrap();
    let problems = get(&f.app, "/problems?kind=orphan_subtitle").await;
    let id = problems["items"][0]["id"].as_i64().unwrap();
    let (status, _) = call(
        &f.app,
        "POST",
        &format!("/problems/{id}/dismiss"),
        Some(TOKEN),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        call(
            &f.app,
            "POST",
            "/problems/999999/dismiss",
            Some(TOKEN),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    scan::full_scan(f.state.clone()).await.unwrap();
    assert!(
        get(&f.app, "/problems?kind=orphan_subtitle").await["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let all = get(
        &f.app,
        "/problems?kind=orphan_subtitle&include_dismissed=true",
    )
    .await;
    assert_eq!(all["items"][0]["dismissed"], true);
    assert_eq!(all["items"][0]["id"], id);
}

#[tokio::test]
async fn unplugged_drive_keeps_its_rows() {
    let f = fixture();
    scan::full_scan(f.state.clone()).await.unwrap();
    let away = f.drive2.with_extension("away");
    std::fs::rename(&f.drive2, &away).unwrap();
    // An empty mount point folder stays behind, as on a real system.
    std::fs::create_dir(&f.drive2).unwrap();

    scan::full_scan(f.state.clone()).await.unwrap();
    let drives = get(&f.app, "/drives").await;
    assert_eq!(drives[1]["mounted"], false);
    assert_eq!(drives[1]["file_count"], 3, "rows kept while unmounted");
    assert_eq!(get(&f.app, "/titles?drive=drive2").await["total"], 2);

    std::fs::remove_dir(&f.drive2).unwrap();
    std::fs::rename(&away, &f.drive2).unwrap();
    scan::full_scan(f.state.clone()).await.unwrap();
    assert_eq!(get(&f.app, "/drives").await[1]["mounted"], true);
    let activity = get(&f.app, "/activity").await;
    assert!(
        activity
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["message"].as_str().unwrap().contains("not mounted"))
    );
}

#[tokio::test]
async fn live_changes_are_applied() {
    let f = fixture();
    scan::full_scan(f.state.clone()).await.unwrap();
    let state = f.state.clone();
    let apply = move |paths: Vec<PathBuf>| {
        let st = state.clone();
        async move {
            tokio::task::spawn_blocking(move || scan::apply_paths(&st, &paths).unwrap())
                .await
                .unwrap()
        }
    };

    // New file.
    put(
        &f.drive1,
        "Movies/Inception (2010)/Inception (2010).mkv",
        b"inception",
    );
    let added = f
        .drive1
        .join("Movies/Inception (2010)/Inception (2010).mkv");
    assert_eq!(apply(vec![added.clone()]).await.added, 1);
    assert_eq!(get(&f.app, "/titles?q=inception").await["total"], 1);

    // New folder with files (e.g. moved in).
    put(
        &f.drive2,
        "TV Shows/Fargo/Season 1/Fargo - S01E01.mkv",
        b"f1",
    );
    put(
        &f.drive2,
        "TV Shows/Fargo/Season 1/Fargo - S01E02.mkv",
        b"f2",
    );
    assert_eq!(apply(vec![f.drive2.join("TV Shows/Fargo")]).await.added, 2);

    // Ignored paths do nothing.
    put(&f.drive1, "Movies/Inception (2010)/Sample/s.mkv", b"s");
    assert_eq!(
        apply(vec![f.drive1.join("Movies/Inception (2010)/Sample/s.mkv")])
            .await
            .added,
        0
    );

    // Deleted file and deleted folder.
    std::fs::remove_file(&added).unwrap();
    assert_eq!(apply(vec![added]).await.removed, 1);
    assert_eq!(get(&f.app, "/titles?q=inception").await["total"], 0);
    std::fs::remove_dir_all(f.drive2.join("TV Shows/Fargo")).unwrap();
    assert_eq!(
        apply(vec![f.drive2.join("TV Shows/Fargo")]).await.removed,
        2
    );

    // A whole drive disappearing is an unmount, not a mass delete.
    let away = f.drive2.with_extension("away");
    std::fs::rename(&f.drive2, &away).unwrap();
    let gone = f.drive2.join("TV Shows/Lost/Season 1/Lost - S01E01.mkv");
    assert_eq!(apply(vec![gone]).await.removed, 0);
    let drives = get(&f.app, "/drives").await;
    assert_eq!(drives[1]["mounted"], false);
    assert_eq!(drives[1]["file_count"], 3);
}

#[tokio::test]
async fn never_modifies_the_library() {
    let f = fixture();
    let before = (snapshot(&f.drive1), snapshot(&f.drive2));
    scan::full_scan(f.state.clone()).await.unwrap(); // includes quick hashing of duplicates
    scan::full_scan(f.state.clone()).await.unwrap();
    let paths = vec![f.drive1.join("Movies"), f.drive2.join("TV Shows")];
    let st = f.state.clone();
    tokio::task::spawn_blocking(move || scan::apply_paths(&st, &paths).unwrap())
        .await
        .unwrap();
    assert_eq!((snapshot(&f.drive1), snapshot(&f.drive2)), before);
}

#[tokio::test]
async fn settings_validation_and_not_yet_routes() {
    let f = fixture();
    let s = get(&f.app, "/settings").await;
    assert_eq!(s["drive"][0]["label"], "drive1");
    assert_eq!(s["scan"]["full_scan"], "03:00");

    let mut bad = s.clone();
    bad["scan"]["full_scan"] = "25:99".into();
    let (status, body) = call(&f.app, "PUT", "/settings", Some(TOKEN), Some(bad)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(body["error"].as_str().unwrap().contains("full_scan"));

    let mut bad_glob = s.clone();
    bad_glob["library"]["ignore"] = serde_json::json!(["**/[unclosed"]);
    assert_eq!(
        call(&f.app, "PUT", "/settings", Some(TOKEN), Some(bad_glob))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );

    assert_eq!(
        call(&f.app, "GET", "/reports/duplicates", Some(TOKEN), None)
            .await
            .0,
        StatusCode::NOT_IMPLEMENTED
    );
    assert_eq!(
        call(&f.app, "POST", "/plex/test", Some(TOKEN), None)
            .await
            .0,
        StatusCode::NOT_IMPLEMENTED
    );
}
