use anyhow::Result;
use clap::Subcommand;

use crate::client::Client;

#[derive(Subcommand)]
pub enum WorkflowCommands {
    /// List workflows with their state
    List {
        /// Repository (owner/repo)
        repo: String,
    },
    /// Stop a workflow from starting, without a code change
    Disable {
        /// Repository (owner/repo)
        repo: String,
        /// Workflow file name (e.g. ci.yml) or ID
        workflow: String,
    },
    /// Let a disabled workflow start again
    Enable {
        /// Repository (owner/repo)
        repo: String,
        /// Workflow file name (e.g. ci.yml) or ID
        workflow: String,
    },
}

pub async fn handle(client: &Client, command: WorkflowCommands) -> Result<()> {
    match command {
        WorkflowCommands::List { repo } => list(client, &repo).await,
        WorkflowCommands::Disable { repo, workflow } => {
            switch(client, &repo, &workflow, "disable").await
        }
        WorkflowCommands::Enable { repo, workflow } => {
            switch(client, &repo, &workflow, "enable").await
        }
    }
}

async fn list(client: &Client, repo: &str) -> Result<()> {
    let page = client
        .get_list(
            &format!("/repos/{repo}/actions/workflows?per_page=100"),
            Some("workflows"),
        )
        .await?;
    for workflow in page["workflows"].as_array().into_iter().flatten() {
        println!(
            "{}  {}  {}  {}",
            workflow["id"],
            workflow["state"].as_str().unwrap_or("-"),
            workflow["path"].as_str().unwrap_or("-"),
            workflow["name"].as_str().unwrap_or("-"),
        );
    }
    Ok(())
}

async fn switch(client: &Client, repo: &str, workflow: &str, action: &str) -> Result<()> {
    client
        .put(
            &format!("/repos/{repo}/actions/workflows/{workflow}/{action}"),
            &serde_json::json!({}),
        )
        .await?;
    println!("{workflow}: {action}d");
    Ok(())
}
