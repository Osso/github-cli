# github

GitHub CLI for managing issues, pull requests, teams, organizations, runners, and code search.

## Install

```bash
./deploy.sh
```

## TLS trust dependencies

HTTP clients use reqwest with Rustls and compiled-in CA roots. `Cargo.lock` pins
`webpki-roots 1.0.10` and `rustls-webpki 0.103.16`; Docker worker builds must
consume this lockfile with `--locked`. Updating OS CA certificates alone does
not refresh these compiled dependencies.

## Authentication

Token is resolved in order:

1. `GITHUB_TOKEN` environment variable
2. `~/.config/github-cli/config.json` (set via `github config --token <TOKEN>`)
3. `gh auth token` (from GitHub CLI if installed)

## Commands

### Issues

```bash
github issue list owner/repo                  # List issues
github issue list owner/repo -S "bug"         # Search issues
github issue list owner/repo -l 20            # Limit results
github issue list owner/repo -s closed        # State: open (default), closed, all; -s also filters -S
github issue view owner/repo 42               # View issue details
github issue comments owner/repo 42           # List issue comments
github issue create owner/repo -t "Title" -b "Body" --labels bug,ui --assignees login1,login2
github issue edit owner/repo 42 --title "New title" --body "" --labels ''
github issue close owner/repo 42
github issue reopen owner/repo 42
github issue comment owner/repo 42 -m "Comment"
```

### Pull Requests

```bash
github pr list owner/repo                     # List open PRs
github pr list owner/repo -s closed           # List closed PRs
github pr view owner/repo 123                 # View PR details
github pr branch feature --json               # PR + check counts for a local branch, in its push remote's repo
github pr create owner/repo --head feature --base main --title "Title" --body "Body" --draft --labels bug,ui --assignees login1,login2
github pr edit owner/repo 123 --title "New title" --base main --assignees ''
github pr close owner/repo 123
github pr reopen owner/repo 123
github pr ready owner/repo 123    # draft -> ready for review
github pr merge owner/repo 123 --sha <head-sha>  # Merge the reviewed head
github pr comment owner/repo 123 -m "LGTM"   # Comment on PR
github pr comments owner/repo 123             # List PR comments
github pr approve owner/repo 123              # Approve PR
github pr discussions owner/repo 123          # List review threads
github pr discussions owner/repo 123 --unresolved  # Unresolved only
github pr reply owner/repo 123 --comment ID -m "Fixed"  # Reply to review comment
github pr review owner/repo 123 -e APPROVE -b "Looks good"  # Submit review
github pr review owner/repo 123 -c "path:10:issue here"     # Review with inline comments
```

Issue and PR create/edit metadata options `--labels` and `--assignees` replace the full sets. Omit a field to leave it unchanged; pass `''` to clear a set. An empty `--body ''` is accepted for edits. An edit with no fields fails without sending an update.

PR metadata is written separately through the issue endpoint. A partial error identifies the PR that was already created or updated; do not retry creation blindly.

### Reactions

```bash
github react owner/repo 42                   # +1 (default)
github react owner/repo 42 rocket            # Specific reaction
```

Reactions: `+1`, `-1`, `laugh`, `confused`, `heart`, `hooray`, `rocket`, `eyes`

### Teams

```bash
github team list myorg                        # List teams
github team create myorg "team-name"          # Create team
github team view myorg team-slug              # View team details
github team members myorg team-slug           # List members
github team add-member myorg team-slug user   # Add member
github team add-member myorg team-slug user -r maintainer  # Add as maintainer
github team remove-member myorg team-slug user  # Remove member
github team add-repo myorg team-slug owner/repo  # Add repo to team
github team add-repo myorg team-slug owner/repo -p admin  # With permission
github team repos myorg team-slug             # List team repos
github org invite myorg user -r admin          # Invite by username or email; admin = owner
```

### Organizations

```bash
github org members myorg                      # List members
github org invite myorg user@example.com      # Invite by email
github org invite myorg user@example.com -t 123,456  # Invite to teams
github org invitations myorg                  # List pending invitations
```

### Repositories

```bash
github repo create owner/tool             # Create a private repo (user or org owner)
github repo create myorg/tool --public -d "A tool"  # Public, with description
github repo keys list owner/repo              # List deploy keys
github repo keys add owner/repo -t "CI" key.pub  # Add deploy key
github repo keys add owner/repo -t "CI" key.pub -w  # With write access
github repo keys remove owner/repo 12345      # Remove deploy key
github repo hooks list owner/repo             # List webhooks; URLs are redacted
github webhook list owner/repo                # List webhooks; URLs are redacted
```

Create a webhook with a secret-bearing payload URL through stdin so it never appears in process arguments or successful output. Read it from a protected file or another stdin source; do not put the URL literal in shell history:

```bash
github webhook create owner/repo --url-stdin < /path/to/protected-webhook-url
```

`--secret-stdin` reads the webhook secret from stdin; use it with `--url`. An inline secret-bearing URL is unsafe because it appears in process arguments; use `--url-stdin` for it. Both webhook list commands remove query strings and fragments and mark them `[query redacted]`. Invalid webhook URLs are rendered as `[redacted webhook URL]`. Webhook creation failures report only the method, API path, and HTTP status; response bodies and submitted URLs are not included.

### Releases

```bash
github release view owner/repo v1.0           # Show a published release and its notes
github release edit owner/repo v1.0 --notes-file NOTES.md  # Replace the notes
```

### Runners

```bash
github runner list owner/repo                 # List repo runners
github runner list myorg --org                # List org runners
github runner view owner/repo 1234            # View runner details
github runner delete owner/repo 1234          # Delete runner
```

### Workflow Runs

```bash
github run list owner/repo                    # List recent workflow runs
github run list owner/repo --sha <full-sha>   # Runs for one commit
github run view owner/repo 123456             # View run details and jobs
github run watch owner/repo 123456            # Poll until the run completes
github run watch owner/repo 123456 -i 10 -t 1800  # Poll every 10s, timeout after 30m
github run logs owner/repo 123456             # Show failed job logs
github run rerun owner/repo 123456 --failed --debug  # Run the failed jobs again with debug logging
github workflow list owner/repo               # Workflows with their state
github workflow disable owner/repo ci.yml     # Stop it without a code change (enable: start again)
```

### Code Search

```bash
github code search "pattern"                  # Search all repos
github code search "pattern" -L rust          # Filter by language
github code search "pattern" -r owner/repo    # Filter by repo
github code search "pattern" -o myorg         # Filter by org
github code search "pattern" -p "src/"        # Filter by path
github code search "pattern" -f "config.toml" # Filter by filename
github code search "pattern" -l 50            # Limit results
```

### GitHub Apps

```bash
github app list myorg                         # List app installations
```

### Watching (notification subscriptions)

```bash
github watch list                             # Repositories you watch
github watch list --owner myorg               # Only repositories owned by myorg
github watch remove owner/repo other/repo     # Stop watching repositories
github watch remove --owner myorg             # Stop watching every watched myorg repository
github watch remove --owner myorg --threads   # Also unsubscribe from existing issue/PR threads
```

`--threads` finds thread subscriptions through notification threads (`/notifications?all=true`); threads that never notified you are not found.

The token needs the `notifications` or `repo` scope (classic) or the "Watching" user permission (fine-grained).

### Configuration

```bash
github config --token ghp_xxx                 # Save token
```

## Development

```bash
./run-tests.sh
```
