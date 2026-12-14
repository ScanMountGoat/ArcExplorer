use std::time::Duration;

use anyhow::Context;
use gpui_kit::SharedString;
use octocrab::models::repos::RepoCommit;
use self_update::check_interval::UpdateCheckGuard;

use crate::app::application_directory;

pub struct HashCommitInfo {
    pub author: SharedString,
    pub date: SharedString,
    pub description: SharedString,
    pub sha: String,
    pub hashes_file: String,
}

pub async fn finder_newer_hashes_commit(
    current_hashes_commit_sha: &str,
) -> anyhow::Result<Option<HashCommitInfo>> {
    if !should_check_for_update().with_context(|| "Failed to get last update time")? {
        return Ok(None);
    }

    let octocrab = octocrab::instance();

    let current_commit = octocrab
        .commits("ultimate-research", "archive-hashes")
        .get(current_hashes_commit_sha)
        .await?;

    let repo = octocrab.repos("ultimate-research", "archive-hashes");
    let page = repo.list_commits().per_page(1).send().await?;
    let latest_commit = page
        .items
        .first()
        .ok_or(anyhow::anyhow!("Failed to find latest commit"))?;

    let current_commit_date = commit_date(&current_commit)
        .ok_or(anyhow::anyhow!("Failed to find current commit date"))?;
    let latest_commit_date =
        commit_date(latest_commit).ok_or(anyhow::anyhow!("Failed to find latest commit date"))?;

    if latest_commit_date > current_commit_date {
        let hashes_file = download_hashes(octocrab, latest_commit).await?;

        Ok(Some(HashCommitInfo {
            author: latest_commit
                .commit
                .author
                .as_ref()
                .map(|a| a.name.clone().into())
                .unwrap_or_default(),
            date: latest_commit_date.to_string().into(),
            description: latest_commit.commit.message.clone().into(),
            sha: latest_commit.sha.clone(),
            hashes_file,
        }))
    } else {
        Ok(None)
    }
}

async fn download_hashes(
    octocrab: std::sync::Arc<octocrab::Octocrab>,
    latest_commit: &RepoCommit,
) -> anyhow::Result<String> {
    let result = octocrab
        .download(
            format!(
                "https://raw.githubusercontent.com/ultimate-research/archive-hashes/{}/Hashes",
                latest_commit.sha
            ),
            "application/vnd.github.raw",
        )
        .await?;
    String::from_utf8(result).map_err(Into::into)
}

fn should_check_for_update() -> anyhow::Result<bool> {
    // Only check at most once per day.
    let guard = UpdateCheckGuard::new(
        application_directory().join("hashes_update_check_time.txt"),
        Duration::from_hours(24),
    );
    if guard.should_check()? {
        guard.record_check()?;
        Ok(true)
    } else {
        Ok(false)
    }
}

fn commit_date(commit: &RepoCommit) -> Option<jiff::Timestamp> {
    commit.commit.author.as_ref()?.date
}
