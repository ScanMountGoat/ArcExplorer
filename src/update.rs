use std::time::Duration;

use self_update::{
    backends::github::AsyncUpdate, cargo_crate_version, check_interval::UpdateCheckGuard,
};
use tracing::error;

use crate::app::application_directory;

pub struct NewRelease {
    pub tag: String,
    pub update: Option<AsyncUpdate>,
    pub release_notes: Option<String>,
}

pub async fn check_for_updates() -> anyhow::Result<Option<NewRelease>> {
    // Only check for updates at most once per day.
    let update_guard = UpdateCheckGuard::new(
        application_directory().join("update_check_time.txt"),
        Duration::from_hours(24),
    );
    let (update, new_release_tag) = if update_guard.should_check()? {
        update_guard.record_check()?;

        let update = configure_update()?;

        let tag = update
            .is_update_available_async()
            .await?
            .map(|r| r.version().to_string());
        (Some(update), tag)
    } else {
        (None, None)
    };

    let new_release = if let Some(new_tag) = new_release_tag {
        // Only generate release notes if there is a new update.
        let current_tag = env!("CARGO_PKG_VERSION");
        let release_notes = get_release_notes(current_tag, &new_tag).await;
        Some(NewRelease {
            tag: new_tag,
            update,
            release_notes,
        })
    } else {
        None
    };

    Ok(new_release)
}

fn configure_update() -> anyhow::Result<AsyncUpdate> {
    // The GitHub release only has compiled binaries for common configurations.
    let target = if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "win_x64"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "macos_apple_silicon"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "macos_intel"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux_x64"
    } else {
        anyhow::bail!(
            "Updates for {} {} are not supported",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    };
    let bin_name = if cfg!(target_os = "windows") {
        "arc_explorer.exe"
    } else {
        "arc_explorer"
    };

    let mut update = self_update::backends::github::Update::configure();
    update
        .repo_owner("ScanMountGoat")
        .repo_name("ArcExplorer")
        .current_version(cargo_crate_version!())
        .no_confirm(true)
        .show_output(false)
        .target(target)
        .bin_name(bin_name);

    #[cfg(target_os = "macos")]
    {
        update.bundle_path_in_archive("arc_explorer.app");
    }

    update.build_async().map_err(Into::into)
}

async fn get_release_notes(current_tag: &str, new_tag: &str) -> Option<String> {
    let changelog = get_changelog()
        .await
        .inspect_err(|e| {
            error!("Failed to download changelog: {e:?}");
        })
        .ok()?;

    // Find the sections after the current version.
    let start = changelog.find(&format!("## {new_tag}"))?;
    let end = changelog.find(&format!("## {current_tag}"))?;
    changelog.get(start..end).map(|s| s.to_string())
}

async fn get_changelog() -> anyhow::Result<String> {
    let url = "https://raw.githubusercontent.com/ScanMountGoat/ArcExplorer/master/CHANGELOG.md";
    reqwest::get(url).await?.text().await.map_err(Into::into)
}
