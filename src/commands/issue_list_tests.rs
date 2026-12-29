use super::*;
use crate::commands::write_test_fixture::fixture;
use clap::Parser;

fn command(args: &[&str]) -> IssueCommands {
    let mut argv = vec!["github", "issue"];
    argv.extend_from_slice(args);
    match crate::Cli::try_parse_from(argv).unwrap().command {
        crate::Commands::Issue { command } => command,
        _ => unreachable!(),
    }
}

fn request_line(request: &str) -> &str {
    request.split("\r\n").next().unwrap()
}

#[tokio::test]
async fn list_defaults_to_open_state() {
    let (client, server) = fixture(vec![("200 OK", "[]")]);
    handle(&client, command(&["list", "owner/repo"]))
        .await
        .unwrap();
    let requests = server.join().unwrap();
    assert_eq!(
        request_line(&requests[0]),
        "GET /repos/owner/repo/issues?per_page=100&state=open&page=1 HTTP/1.1"
    );
}

#[tokio::test]
async fn list_requests_supplied_state() {
    let (client, server) = fixture(vec![("200 OK", "[]")]);
    handle(
        &client,
        command(&["list", "owner/repo", "-s", "closed", "-l", "5"]),
    )
    .await
    .unwrap();
    let requests = server.join().unwrap();
    assert_eq!(
        request_line(&requests[0]),
        "GET /repos/owner/repo/issues?per_page=100&state=closed&page=1 HTTP/1.1"
    );
}

/// The fixture server serves `'static` bodies; leaking is fine in tests.
fn page_of(items: &[Value]) -> &'static str {
    Box::leak(Value::Array(items.to_vec()).to_string().into_boxed_str())
}

#[tokio::test]
async fn list_pages_past_pull_requests_to_fill_limit() {
    let prs: Vec<Value> = (0..100)
        .map(|n| json!({"number": 1000 + n, "title": "PR", "state": "closed", "pull_request": {}}))
        .collect();
    let issues = [
        json!({"number": 22, "title": "Feature", "state": "open", "labels": []}),
        json!({"number": 21, "title": "Bug", "state": "closed", "labels": []}),
    ];
    let first = page_of(&prs);
    let second = page_of(&issues);
    let (client, server) = fixture(vec![("200 OK", first), ("200 OK", second)]);
    let result = list_issues(&client, "owner/repo", "all", 1).await.unwrap();
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        request_line(&requests[1]),
        "GET /repos/owner/repo/issues?per_page=100&state=all&page=2 HTTP/1.1"
    );
    assert_eq!(
        issue_rows(&result),
        vec!["#22    open   Feature".to_string()]
    );
}

#[tokio::test]
async fn search_restricts_to_issues() {
    let (client, server) = fixture(vec![("200 OK", r#"{"items":[]}"#)]);
    handle(&client, command(&["list", "owner/repo", "-S", "editor"]))
        .await
        .unwrap();
    let requests = server.join().unwrap();
    assert!(
        request_line(&requests[0]).contains("q=repo%3Aowner%2Frepo%20is%3Aissue%20editor"),
        "{}",
        requests[0]
    );
}

#[tokio::test]
async fn search_applies_an_explicit_state() {
    let (client, server) = fixture(vec![("200 OK", r#"{"items":[]}"#)]);
    handle(
        &client,
        command(&["list", "owner/repo", "-S", "editor", "-s", "closed"]),
    )
    .await
    .unwrap();
    let requests = server.join().unwrap();
    assert!(
        request_line(&requests[0]).contains("is%3Aissue%20editor%20state%3Aclosed&"),
        "{}",
        requests[0]
    );
}

#[test]
fn list_rejects_unknown_state() {
    assert!(
        crate::Cli::try_parse_from(["github", "issue", "list", "owner/repo", "-s", "merged"])
            .is_err()
    );
}

#[test]
fn issue_rows_skip_pull_requests_from_issues_endpoint() {
    let value = json!([
        {"number": 22, "title": "Feature", "state": "open", "labels": []},
        {"number": 45, "title": "Fix resizing", "state": "closed", "labels": [], "pull_request": {}},
    ]);
    assert_eq!(
        issue_rows(&value),
        vec!["#22    open   Feature".to_string()]
    );
}
