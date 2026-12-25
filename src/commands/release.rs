use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Subcommand;
use serde_json::{Value, json};

use crate::client::Client;

#[derive(Subcommand)]
pub enum ReleaseCommands {
    /// Show a published release and its notes
    View {
        /// Repository (owner/repo)
        repo: String,
        /// Release tag
        tag: String,
    },
    /// Replace the notes of an existing published release
    Edit {
        /// Repository (owner/repo)
        repo: String,
        /// Release tag
        tag: String,
        /// File with the new notes (Markdown)
        #[arg(long)]
        notes_file: PathBuf,
    },
}

pub async fn handle(client: &Client, command: ReleaseCommands) -> Result<()> {
    match command {
        ReleaseCommands::View { repo, tag } => {
            print_release(&find_release(client, &repo, &tag).await?);
        }
        ReleaseCommands::Edit {
            repo,
            tag,
            notes_file,
        } => edit_notes(client, &repo, &tag, &notes_file).await?,
    }
    Ok(())
}

async fn find_release(client: &Client, repo: &str, tag: &str) -> Result<Value> {
    let tag = urlencoding::encode(tag);
    client
        .get(&format!("/repos/{repo}/releases/tags/{tag}"))
        .await
}

async fn edit_notes(client: &Client, repo: &str, tag: &str, notes_file: &Path) -> Result<()> {
    let notes = std::fs::read_to_string(notes_file)
        .with_context(|| format!("Cannot read {}", notes_file.display()))?;
    if notes.trim().is_empty() {
        bail!("{} is empty", notes_file.display());
    }
    let release = find_release(client, repo, tag).await?;
    let id = release["id"].as_u64().context("Release has no id")?;
    let updated = client
        .patch(
            &format!("/repos/{repo}/releases/{id}"),
            &json!({ "body": notes }),
        )
        .await?;
    println!(
        "Updated notes of {repo} {tag}: {}",
        updated["html_url"].as_str().unwrap_or("")
    );
    Ok(())
}

fn print_release(release: &Value) {
    let text = |key: &str| release[key].as_str().unwrap_or("-");
    println!("Release: {} ({})", text("name"), text("tag_name"));
    println!("Published: {}", text("published_at"));
    println!("URL: {}", text("html_url"));
    println!(
        "Assets: {}",
        release["assets"].as_array().map_or(0, Vec::len)
    );
    println!("\n{}", release["body"].as_str().unwrap_or(""));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::write_test_fixture::fixture;
    use clap::Parser;

    fn edit_command(notes_file: &Path) -> ReleaseCommands {
        let file = notes_file.to_str().unwrap();
        let argv = [
            "github",
            "release",
            "edit",
            "Osso/tool",
            "v1.0",
            "--notes-file",
            file,
        ];
        match crate::Cli::try_parse_from(argv).unwrap().command {
            crate::Commands::Release { command } => command,
            _ => unreachable!(),
        }
    }

    fn notes_file(name: &str, notes: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("github-cli-{}-{name}", std::process::id()));
        std::fs::write(&path, notes).unwrap();
        path
    }

    #[tokio::test]
    async fn edit_sends_only_the_exact_notes_to_the_release_of_the_tag() {
        let (client, server) = fixture(vec![
            ("200 OK", r#"{"id":42}"#),
            ("200 OK", r#"{"html_url":"https://example.test/v1.0"}"#),
        ]);
        let notes = "## Fixed\n- `a` \"b\"\n";
        let file = notes_file("exact", notes);
        handle(&client, edit_command(&file)).await.unwrap();
        std::fs::remove_file(file).unwrap();
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("GET /repos/Osso/tool/releases/tags/v1.0 HTTP/1.1\r\n"));
        assert!(requests[1].starts_with("PATCH /repos/Osso/tool/releases/42 HTTP/1.1\r\n"));
        let body: Value =
            serde_json::from_str(requests[1].split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body, json!({ "body": notes }));
    }

    #[tokio::test]
    async fn edit_rejects_empty_notes_before_network_io() {
        let (client, _server) = fixture(vec![]);
        let file = notes_file("empty", "\n");
        let error = handle(&client, edit_command(&file)).await.unwrap_err();
        std::fs::remove_file(file).unwrap();
        assert!(error.to_string().contains("is empty"), "{error}");
    }
}
