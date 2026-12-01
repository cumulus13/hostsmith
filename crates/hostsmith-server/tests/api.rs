use actix_web::http::StatusCode;
use actix_web::{test, web, App};
use hostsmith_core::api::*;
use hostsmith_server::{bootstrap_admin, configure, AppState, Config};
use serde_json::json;

const SAMPLE: &str = "# sample\n127.0.0.1 localhost\n::1 localhost\n#10.0.0.5 dev.test\n";

struct Env {
    _dir: tempfile::TempDir,
    hosts: std::path::PathBuf,
    state: web::Data<AppState>,
}

fn env() -> Env {
    let dir = tempfile::tempdir().unwrap();
    let hosts = dir.path().join("hosts");
    std::fs::write(&hosts, SAMPLE).unwrap();
    let state = AppState::new(Config {
        hosts_path: hosts.clone(),
        db_path: dir.path().join("db.sqlite"),
        session_hours: 1,
        secure_cookies: false,
        max_history: 100,
    })
    .unwrap();
    bootstrap_admin(&state, Some("admin-password-1".into()))
        .unwrap()
        .unwrap();
    Env {
        _dir: dir,
        hosts,
        state: web::Data::new(state),
    }
}

macro_rules! app {
    ($env:expr) => {
        test::init_service(App::new().app_data($env.state.clone()).configure(configure)).await
    };
}

macro_rules! send {
    ($app:expr, $req:expr) => {{
        let resp = test::call_service(&$app, $req.to_request()).await;
        let status = resp.status();
        let body = test::read_body(resp).await;
        (status, body)
    }};
}

fn bearer(t: &str) -> (&'static str, String) {
    ("Authorization", format!("Bearer {t}"))
}

async fn login(
    app: &impl actix_web::dev::Service<
        actix_http::Request,
        Response = actix_web::dev::ServiceResponse,
        Error = actix_web::Error,
    >,
    user: &str,
    pw: &str,
) -> String {
    let req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .set_json(json!({
            "username": user, "password": pw, "token_name": "test"
        }));
    let resp = test::call_service(app, req.to_request()).await;
    assert_eq!(resp.status(), StatusCode::OK, "login failed");
    let r: LoginResponse = test::read_body_json(resp).await;
    r.token
}

#[actix_web::test]
async fn requires_authentication() {
    let e = env();
    let app = app!(e);
    let (s, _) = send!(app, test::TestRequest::get().uri("/api/v1/entries"));
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = send!(app, test::TestRequest::get().uri("/api/v1/health"));
    assert_eq!(s, StatusCode::OK);
    let (s, _) = send!(app, test::TestRequest::get().uri("/"));
    assert_eq!(s, StatusCode::OK);
    let (s, _) = send!(app, test::TestRequest::get().uri("/api/v1/nope"));
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[actix_web::test]
async fn login_failures_and_throttling() {
    let e = env();
    let app = app!(e);
    for _ in 0..5 {
        let req = test::TestRequest::post()
            .uri("/api/v1/auth/login")
            .set_json(json!({"username": "admin", "password": "wrong"}));
        let (s, _) = send!(app, req);
        assert_eq!(s, StatusCode::UNAUTHORIZED);
    }
    let req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .set_json(json!({"username": "admin", "password": "admin-password-1"}));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
}

#[actix_web::test]
async fn entry_lifecycle_and_history() {
    let e = env();
    let app = app!(e);
    let token = login(&app, "admin", "admin-password-1").await;

    // list
    let req = test::TestRequest::get()
        .uri("/api/v1/entries")
        .insert_header(bearer(&token));
    let resp = test::call_service(&app, req.to_request()).await;
    let list: EntriesResponse = test::read_body_json(resp).await;
    assert_eq!(list.entries.len(), 3);
    assert_eq!(list.conflicts.len(), 1); // localhost defined twice

    // add
    let req = test::TestRequest::post()
        .uri("/api/v1/entries")
        .insert_header(bearer(&token))
        .insert_header(("If-Match", list.revision.clone()))
        .set_json(json!({"ip": "10.9.9.9", "hostnames": ["app.test"], "comment": "added"}));
    let resp = test::call_service(&app, req.to_request()).await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    let added: ChangeResponse = test::read_body_json(resp).await;
    let line = added.entry.unwrap().line;
    assert!(std::fs::read_to_string(&e.hosts)
        .unwrap()
        .contains("10.9.9.9        app.test # added"));

    // stale If-Match is rejected
    let req = test::TestRequest::post()
        .uri("/api/v1/entries")
        .insert_header(bearer(&token))
        .insert_header(("If-Match", list.revision))
        .set_json(json!({"ip": "10.9.9.10", "hostnames": ["stale.test"]}));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::CONFLICT);

    // validation
    let req = test::TestRequest::post()
        .uri("/api/v1/entries")
        .insert_header(bearer(&token))
        .set_json(json!({"ip": "nope", "hostnames": ["x.test"]}));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // disable
    let req = test::TestRequest::put()
        .uri(&format!("/api/v1/entries/{line}/enabled"))
        .insert_header(bearer(&token))
        .set_json(json!({"enabled": false}));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::OK);
    assert!(std::fs::read_to_string(&e.hosts)
        .unwrap()
        .contains("# 10.9.9.9"));

    // update
    let req = test::TestRequest::put()
        .uri(&format!("/api/v1/entries/{line}"))
        .insert_header(bearer(&token))
        .set_json(
            json!({"ip": "10.9.9.8", "hostnames": ["app.test", "www.app.test"], "enabled": true}),
        );
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::OK);

    // delete
    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/entries/{line}"))
        .insert_header(bearer(&token));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::OK);
    assert_eq!(std::fs::read_to_string(&e.hosts).unwrap(), SAMPLE);

    // deleting a non-entry line -> 404
    let req = test::TestRequest::delete()
        .uri("/api/v1/entries/1")
        .insert_header(bearer(&token));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::NOT_FOUND);

    // history: baseline + add + toggle + update + delete
    let req = test::TestRequest::get()
        .uri("/api/v1/history")
        .insert_header(bearer(&token));
    let resp = test::call_service(&app, req.to_request()).await;
    let hist: Vec<HistoryItem> = test::read_body_json(resp).await;
    assert_eq!(hist.len(), 5);
    assert_eq!(hist[0].action, "delete");
    assert_eq!(hist.last().unwrap().action, "baseline");

    // diff of the "add" snapshot
    let add_id = hist[3].id;
    let req = test::TestRequest::get()
        .uri(&format!("/api/v1/history/{add_id}/diff"))
        .insert_header(bearer(&token));
    let resp = test::call_service(&app, req.to_request()).await;
    let d: DiffResponse = test::read_body_json(resp).await;
    assert!(d.diff.contains("+10.9.9.9"));

    // restore the "add" snapshot
    let req = test::TestRequest::post()
        .uri(&format!("/api/v1/history/{add_id}/restore"))
        .insert_header(bearer(&token));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::OK);
    assert!(std::fs::read_to_string(&e.hosts)
        .unwrap()
        .contains("app.test"));
}

#[actix_web::test]
async fn external_changes_are_recorded() {
    let e = env();
    let app = app!(e);
    let token = login(&app, "admin", "admin-password-1").await;
    let req = test::TestRequest::get()
        .uri("/api/v1/history")
        .insert_header(bearer(&token));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::OK);

    std::fs::write(&e.hosts, format!("{SAMPLE}1.2.3.4 outside.test\n")).unwrap();
    let req = test::TestRequest::get()
        .uri("/api/v1/history")
        .insert_header(bearer(&token));
    let resp = test::call_service(&app, req.to_request()).await;
    let hist: Vec<HistoryItem> = test::read_body_json(resp).await;
    assert_eq!(hist[0].action, "external");
}

#[actix_web::test]
async fn raw_import_and_export() {
    let e = env();
    let app = app!(e);
    let token = login(&app, "admin", "admin-password-1").await;

    let req = test::TestRequest::post()
        .uri("/api/v1/import")
        .insert_header(bearer(&token))
        .set_json(json!({"content": "127.0.0.1 localhost\n9.9.9.9 new.test\n", "mode": "merge"}));
    let resp = test::call_service(&app, req.to_request()).await;
    let r: ImportResponse = test::read_body_json(resp).await;
    assert_eq!(r.added, 1);

    let req = test::TestRequest::put()
        .uri("/api/v1/raw")
        .insert_header(bearer(&token))
        .set_json(json!({"content": "127.0.0.1 only.test\n"}));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::OK);

    let req = test::TestRequest::get()
        .uri("/api/v1/export")
        .insert_header(bearer(&token));
    let (s, body) = send!(app, req);
    assert_eq!(s, StatusCode::OK);
    assert_eq!(&body[..], b"127.0.0.1 only.test\n");
}

#[actix_web::test]
async fn roles_and_user_management() {
    let e = env();
    let app = app!(e);
    let admin = login(&app, "admin", "admin-password-1").await;

    let req = test::TestRequest::post()
        .uri("/api/v1/users")
        .insert_header(bearer(&admin))
        .set_json(json!({"username": "viewer1", "password": "viewer-pass-1", "role": "viewer"}));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::CREATED);

    let viewer = login(&app, "viewer1", "viewer-pass-1").await;
    let req = test::TestRequest::get()
        .uri("/api/v1/entries")
        .insert_header(bearer(&viewer));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::OK);
    let req = test::TestRequest::post()
        .uri("/api/v1/entries")
        .insert_header(bearer(&viewer))
        .set_json(json!({"ip": "1.1.1.1", "hostnames": ["x.test"]}));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::FORBIDDEN);
    let req = test::TestRequest::get()
        .uri("/api/v1/users")
        .insert_header(bearer(&viewer));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::FORBIDDEN);

    // the last admin can be neither demoted nor deleted
    let req = test::TestRequest::get()
        .uri("/api/v1/users")
        .insert_header(bearer(&admin));
    let resp = test::call_service(&app, req.to_request()).await;
    let users: Vec<UserView> = test::read_body_json(resp).await;
    let admin_id = users.iter().find(|u| u.username == "admin").unwrap().id;
    let req = test::TestRequest::patch()
        .uri(&format!("/api/v1/users/{admin_id}"))
        .insert_header(bearer(&admin))
        .set_json(json!({"role": "viewer"}));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::CONFLICT);
    let req = test::TestRequest::delete()
        .uri(&format!("/api/v1/users/{admin_id}"))
        .insert_header(bearer(&admin));
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::CONFLICT);
}

#[actix_web::test]
async fn cookie_sessions_need_csrf_header() {
    let e = env();
    let app = app!(e);
    let req = test::TestRequest::post()
        .uri("/api/v1/auth/login")
        .set_json(json!({"username": "admin", "password": "admin-password-1"}));
    let resp = test::call_service(&app, req.to_request()).await;
    assert_eq!(resp.status(), StatusCode::OK);
    let cookie = resp
        .response()
        .cookies()
        .next()
        .expect("session cookie")
        .into_owned();
    assert!(cookie.http_only().unwrap_or(false));

    let body = json!({"ip": "1.1.1.1", "hostnames": ["csrf.test"]});
    let req = test::TestRequest::post()
        .uri("/api/v1/entries")
        .cookie(cookie.clone())
        .set_json(&body);
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::FORBIDDEN);

    let req = test::TestRequest::post()
        .uri("/api/v1/entries")
        .cookie(cookie)
        .insert_header(("X-Requested-With", "hostsmith"))
        .set_json(&body);
    let (s, _) = send!(app, req);
    assert_eq!(s, StatusCode::CREATED);
}
