use super::*;
use crate::commands::write_test_fixture::fixture;
use clap::Parser;
use serde_json::{Value, json};

fn command(args: &[&str]) -> RepoCommands {
    let mut argv = vec!["github", "repo", "create"];
    argv.extend_from_slice(args);
    match crate::Cli::try_parse_from(argv).unwrap().command {
        crate::Commands::Repo { command } => command,
        _ => unreachable!(),
    }
}

fn body(request: &str) -> Value {
    serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[tokio::test]
async fn create_for_own_user_posts_private_repo_to_user_endpoint() {
    let (client, server) = fixture(vec![
        ("200 OK", r#"{"login":"Osso"}"#),
        (
            "201 Created",
            r#"{"full_name":"Osso/tool","ssh_url":"git@github.com:Osso/tool.git"}"#,
        ),
    ]);
    handle(&client, command(&["osso/tool"])).await.unwrap();
    let requests = server.join().unwrap();
    assert!(
        requests[0].starts_with("GET /user HTTP/1.1\r\n"),
        "{}",
        requests[0]
    );
    assert!(
        requests[1].starts_with("POST /user/repos HTTP/1.1\r\n"),
        "{}",
        requests[1]
    );
    assert_eq!(body(&requests[1]), json!({"name":"tool","private":true}));
}

#[tokio::test]
async fn create_for_org_posts_public_repo_with_description_to_org_endpoint() {
    let (client, server) = fixture(vec![
        ("200 OK", r#"{"login":"Osso"}"#),
        ("201 Created", r#"{"full_name":"myorg/tool"}"#),
    ]);
    handle(
        &client,
        command(&["myorg/tool", "--public", "-d", "A tool"]),
    )
    .await
    .unwrap();
    let requests = server.join().unwrap();
    assert!(
        requests[1].starts_with("POST /orgs/myorg/repos HTTP/1.1\r\n"),
        "{}",
        requests[1]
    );
    assert_eq!(
        body(&requests[1]),
        json!({"name":"tool","private":false,"description":"A tool"})
    );
}

#[tokio::test]
async fn create_rejects_names_without_owner_before_network_io() {
    let (client, _server) = fixture(vec![]);
    for repo in ["tool", "/tool", "owner/", "a/b/c"] {
        let error = handle(&client, command(&[repo])).await.unwrap_err();
        assert!(error.to_string().contains("expected owner/repo"), "{error}");
    }
}
