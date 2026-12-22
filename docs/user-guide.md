# Ilmek user guide

## Getting around

Ilmek restores saved repositories immediately and fetches them in the background on startup. **Fetch all** checks those paths again without searching for new repositories. **Rescan folders** discovers new repositories and fetches updates. Earlier versions saved only some paths, such as checked repositories and recent tabs. After upgrading, use **Rescan folders** once to fill in any missing projects.

A grey entry explains why a saved checkout is unavailable. **Delete entry** forgets that path without deleting files. If a drive is offline, reconnect it and choose **Fetch all** instead. Unavailable entries are excluded from bulk, tray and scheduled actions. A network failure alone leaves the local checkout usable.

Pick a parent folder and use the sidebar to jump to local changes, favorites, incoming commits, or conflicts. Click a column heading to sort and click again to reverse. Press Ctrl/Cmd+F to search as you type. Every word must match the repository name, path or branch, in any order and ignoring case. For example, `api login` finds `team/api` on `feature/login`. **Clear search** keeps your other filters and checked rows. Ctrl/Cmd+R rescans and fetches.

- Click a repository name to work on it, or use its three-dot menu for quick actions. Right-clicking the name opens the same menu.
- Shift-click checkboxes to select a range. Use **Checked only** to inspect your selection. Hidden checks stay saved and are excluded from list actions.
- **All shown** operates on every visible repository. **Actions · checked** targets only visible checked repositories. Ctrl/Cmd+K opens action search for that selection.
- **Manage** contains folder, automation, appearance, theme and activity settings. **Hosting** contains the repository browser and account controls.
- Escape returns to the list when focus is outside an editor. You can also use **Back to list**.


Install Git on PATH and configure your credentials and upstream branches before using the app. On Linux use a graphical desktop with OpenGL and an XDG file chooser portal.

Choose a **trusted** folder. Git commands may run repository hooks or credential helpers. The app scans the root and nested folders, including hidden directories, worktrees and initialized submodules. It skips symlinked directories, Git metadata and bare repositories. Choosing a folder or applying workspace discovery settings starts a scan. Scheduled and focus checks only revisit saved paths.

Selections are remembered by absolute path in Ilmek/settings.json under the OS configuration directory. When upgrading from a development build, export your settings first, turn off its login item, then import the backup and re-enable startup in Ilmek. A repository that returns at a previously checked path is checked again. Clear affects only the current list.

- **All** applies to every repository currently listed. **Selected** applies only to checked rows.
- Pull runs `git pull --ff-only --no-rebase --no-autostash`. Diverged branches require manual resolution.
- Push compares HEAD with the locally recorded upstream. **Rescan folders** scans directories and fetches remote updates without merging. Startup fetches saved repositories without prompting for credentials. A failed fetch is labeled as cached. Hover over counts to see the upstream branch. Use matching upstream and push destinations.
- Existing outgoing commits are pushed first, leaving local edits alone. Otherwise, if files changed and a title is set, confirmation runs `git add -A`, commits with the title and optional message, then runs `git push`. Check the file list for secrets and unwanted files. The preview shows paths and status, not a frozen snapshot of contents. Avoid editing files during a batch. Failed commits can leave files staged. Failed pushes leave local commits intact.
- Clean repositories with no outgoing commits are skipped. Missing upstream or a missing required title is reported per repository.
- Commands run in order per repository, with a configurable limit on parallel repositories. Expand a result to see Git output. Failures do not roll back earlier successes. Terminal credential prompts are disabled. Wait for operations to finish before closing.

## Repository browser

See [hosting accounts](providers.md) to set up accounts and self-hosted servers.

Choose an organization or search across the account. Filter by **Cloned** or **Not cloned**. Matching uses repository remotes in known local folders. A copy outside the scanned and saved folders may still appear as missing.

Select a repository to open a local copy or choose a destination for a new clone. Each owner has a remembered destination. **Use workspace** resets that owner. Use **Select cloned** to check matching local folders, then pick a category. Review individual copies when you have multiple worktrees. Only visible selections participate.

## Categories

Check repositories and choose **Categories…** to add or remove multiple memberships, or right-click a repository name to manage it individually. You can also enter a sidebar name and click **+ Add category**. Use **Add / remove repositories** to search all paths, filter to members, add or remove the shown group, rename or delete the category. Deleting a category keeps the repositories on disk. Repositories can belong to several categories. Only members found under the current folder appear. Selection checkboxes outside edit mode are shared across views.

Expand **Commit defaults** in each view to set independent defaults. All actions apply to the visible view. Selected actions use checked repositories within it.

## Build

With stable Rust and Cargo installed, run `cargo test --release --locked` and `cargo build --release --locked`. The executable is in target/release. On macOS run `sh scripts/package-mac.sh` to create an ad hoc signed app and zip. [GitHub Actions](../.github/workflows/desktop-build.yml) tests and packages each branch push, pull request and manual run. Download the artifacts from the run page.

Pushing a tag matching the Cargo.toml version (for example `v0.1.0`) also prepares a draft GitHub release with all nine packages and SHA256SUMS. For `v0.1.2`, the workflow publishes automatically after all builds and uploads succeed. Other tags require manual publication. The workflow does not sign updates or notarize the macOS app.

## GitHub HTTPS sign-in

When Git needs credentials during a manual fetch, pull or push, the dashboard can prompt for a GitHub username and personal access token. Use a token authorized for the relevant repositories. Git handles persistence through its credential helper. The dashboard does not save tokens in settings. Existing GIT_ASKPASS or SSH_ASKPASS overrides take precedence. After cancellation or failed authentication, retry the operation to prompt again.

## Repository workbench

Click a repository name or choose **Actions · checked** or **All shown**. The current filter and category determine which rows are in scope. Choose an action or search by name, fill in its fields and review the commands and paths. Exclude any unwanted targets before confirming. Commands run in order per repository. A failed step stops that repository's workflow. Pause and cancellation affect queued jobs. The Activity view keeps the most recent 500 summaries.

- **Changes** lists files for a single repository. Hunks shows unstaged tracked text changes and can stage one hunk. **Commit all** includes non-ignored untracked files and overwrites partial staging. Use **Commit staged** for a partial commit. Titles and messages in workbench actions support `{repo}`, `{branch}` and `{changed_files}`.
- **Conflicts** opens text conflicts. Review both index stages, resolve the next block or edit the draft, then save and stage. Continue the relevant operation separately. Use another tool for binary or non-UTF-8 conflicts.
- **Sync** uses the last observed upstream counts. Use **Fetch all** before reviewing. Workbench previews compare status and HEAD for sensitive actions. File contents can still change while status codes stay identical.
- **GitHub CLI profile** requires authenticated GitHub CLI. Choose **Hosting → Browse & clone** and select your account or organization. The dropdown lists organizations visible to the authenticated account. You can also enter an owner manually. Use **Choose folder** in the browser to set a clone destination. The browser checks workspace roots, the chosen destination and previously known repositories for matching GitHub fetch URLs. Matching uses the owner and repository name, preferring origin over upstream. Select **Cloned** repositories by name to open a local copy, show its folder or edit its categories. **Name in use** indicates a folder collision, not a verified clone. For a missing repository, click its name, choose the local name and category, then click **Clone now**. For a batch, check repositories and select **Clone checked**. Review destinations and click **Clone now**. Only successful clones are added. Clones outside your workspace are tracked by their own directory, so unrelated sibling folders are left out. The GitHub, PR, issue, Actions and release commands use the local CLI. LFS requires git-lfs.
- **Settings** configures folders, exclusions, local polling and settings import/export. Only import trusted settings and use trusted repositories. The export contains local paths, notes and activity. Avoid putting credentials in any URL, message or note.
- **Saved workflows** combines catalog commands. Equal parameter names share values. There is no rollback of completed steps.

## Graph, account controls and scheduling

Open a single repository and choose History. The colored graph starts with 300 commits. Select a commit for its summary or patch, or pass its revision to an action. Load the graph again after changing filters. Interactive rebase supports linear histories above a base commit. It creates a dashboard/backup branch before changing history. Squash combines existing messages. Edit pauses for an amend. Use Conflicts to continue or abort. Rewriting shared history requires coordination.

The GitHub CLI profile uses an installed GitHub CLI for device authorization and HTTPS credential setup. Check accounts, switch active users, or sign out by username. Organization access remains subject to GitHub permissions. Device codes stay in the account view during authorization.

Automation controls up to eight parallel repositories (four by default). Steps within a workflow run in sequence and linked worktrees share a queue. Pause and cancel affect pending operations. Scheduled pulls require an explicit list and a nonzero interval. The schedule runs only while the app is open and idle. It uses the current checked-out tracked branch, skipping diverged or dirty trees. Imports disable scheduled pulls and remote polling. Use Command/Ctrl+K to search actions for checked repositories in the current view.

## Desktop, schedules and GitHub cards

**Settings → Appearance** saves layout presets with zoom, row spacing, accent color, sidebar position, visibility and ordering. Closing the window keeps tray actions and schedules available by default. Linux requires a StatusNotifierItem host. The app needs to stay running for schedules.

In a repository, append actions to a saved workflow. Check target repositories and choose **Settings → Workflows**. Set an interval or a local time and weekdays. Calendar jobs can catch up later on the same day. Scheduled jobs snapshot their templates, parameters and target paths. Only fetch and selected inspection commands can run unattended. Other workflows appear under **Due** for review. Parameters are saved as plain settings, so never enter secrets. Imported settings omit schedules and update trust configuration.

Open a repository and select **Pull requests**, **Issues**, **Actions** or **Releases** to load up to 60 GitHub records. Expand a card, choose an action, fill any remaining fields and review the resulting command. Requires authenticated GitHub CLI.

## Remove, ignore or delete a repository

Right-click the repository name in the workspace list.

- **Remove from list** hides this row across restarts until the next manual scan. Files, checked state and category memberships stay intact.
- **Ignore repository** saves its folder in **Settings → Workspace → Ignored repositories and folders**. Scans skip the folder and every repository beneath it, even across restarts. Use **Ignore folder…** there to skip a whole parent directory. **Unignore** restores known paths without fetching. Use **Rescan folders** to discover additional checkouts. If a parent is still ignored, its children stay hidden.
- **Delete local repository…** previews the path, current commit and Git status before asking to move the entire local folder to Trash or the Recycle Bin. This includes untracked files, ignored files, nested repositories and unpublished history. Check the folder for files Git does not list. The remote is unchanged. Linked worktrees are excluded.

## Signed update publishing

For a manual check, enter the repository that hosts releases under **Settings → Updates**. The check uses curl to read the latest public release. It needs no signing key. A check alone leaves the installed files unchanged. Choose **Download releases** to install the appropriate package manually. The v0.1.2 packages do not include signed automatic updates.

Automatic updates default to off. Use a trusted GitHub owner/repository and the base64 line of the publisher's Minisign public key under **Settings → Updates**. The app checks the latest GitHub release on startup and daily when enabled. The check uses the installed GitHub CLI. Only a newer semantic version with a verified signature and matching signed repository, tag and asset name is eligible. An update replaces the writable executable on disk. Restart to use it. Use your package manager for system-owned installs. Publisher signing of macOS executables and the matching bundle is required to preserve a valid distribution signature.

After building all three targets, run `sh scripts/sign-updates.sh OWNER/REPO vX.Y.Z /path/to/minisign.key` using the release version in Cargo.toml. Attach all six files from dist/updates to the matching release. Keep the private key outside the project. The update signing script does not publish releases.

## Single-repository workflow

Click a repository to open **Changes**. Select a working or staged file on the left to view its patch on the right. A partially staged file appears in both groups. Drag the divider to resize. Use **Stage**, **Unstage** or **Stage hunks**. Stage all includes non-ignored new files, even when the list is filtered.

**Commit** uses only the index. **Commit & push** commits staged changes and then runs Git push. **Push** sends existing commits without staging edits. These buttons act immediately. The dashboard bulk push still previews automatic commits. Drafts stay in memory per repository until you commit or exit. Use Reload after edits in an external editor.

Use the branch name in the repository header to switch local branches. In **Branches**, fetch before comparing a remote branch, then select a local or remote target. Inspect the commits and changed files. Switch, create a branch from that point, or track a remote branch. A merge brings the selected branch into the current checkout. Fast-forward only refuses divergence. Merge can fast-forward, merge commit forces a merge commit, and squash leaves the combined changes staged for a separate commit.

Stashes, Tags and Remotes provide contextual actions that prefill command forms. Review a change before running it. Use the More menu for advanced tools and recovery.

## Ilmek menu

The tray is enabled by default. Right-click the Ilmek icon in the macOS menu bar, Windows notification area or a Linux StatusNotifierItem host. **Pull all** immediately pulls every discovered repository, regardless of filters or checks. **Pull all by category** targets discovered members of the chosen category. Both use fast-forward only, with no automatic stashing. A busy dashboard skips new tray pulls. Under **Settings → Tray & startup**, turn off **Close window to tray** to exit on close. Use **Show Ilmek** to reopen it. Choose **Manage → Quit Ilmek** in the window or **Quit Ilmek** in the tray to exit after active operations finish.

**Launch at login · tray only** is off by default. Enable it from the installed app to register the current executable for your account. Turn it off before moving or deleting the app. Linux needs X11 or XWayland for window hiding. If tray creation fails, the dashboard opens so you can recover.

### Status shortcuts

Click **Incoming commits**, **Outgoing commits** or **Local changes** in the Ilmek menu to open the matching workspace list. Each number counts repositories once per row. A diverged repository appears in both commit counts. The shortcuts clear the current search, category and checked-only filter while preserving saved selections. Counts use the latest dashboard status. Fetch to update tracking information or refresh to rescan folders.

### Background fetch, pull and push

**Fetch all** updates tracking data for every discovered repository with a remote. **Fetch all by category** limits the operation to discovered members of one category. Both leave the checked-out branch and local edits alone. Use **Rescan folders** to discover new repositories.

Only **Show Ilmek** asks to bring the window forward. On macOS the menu bar uses a white loop with a transparent background as a template image. The Dock keeps the full-color loop.

**Push all** targets every discovered repository with the main defaults. **Push all by category** uses the chosen category's defaults, falling back to the main pair if the category title is blank. Tray pushes execute immediately without a preview. Existing outgoing commits take priority. Otherwise Git stages all changes including new non-ignored files and commits with the default title and optional body. A missing title blocks automatic commit creation. Sign in from the dashboard first because tray jobs suppress interactive credential prompts.

Completion notices summarize successes, unchanged repositories, failures and cancellations. Notifications depend on OS permissions. On macOS, run the packaged Ilmek.app and allow notifications when prompted. Notification Center uses the loop icon. A standalone macOS executable lacks a bundle identity. Windows toast notifications and Linux notify-send receive the loop icon. The desktop controls how it appears. The dashboard status is available even when notifications are suppressed.

### Reopening Ilmek

Launching the app again brings the existing dashboard forward, including when minimized or closed to the tray. On macOS, click the Dock icon to reopen it. A repeated background login launch leaves the window alone. The app uses an OS file lock in the settings directory. The lock is released automatically on exit or a crash. Git credential prompts run independently.

### Reviewing changes

Open **Settings** with Cmd+, or Ctrl+, and choose **Appearance** to set the default diff view. In **Changes**, select a file under Changes to compare the Git index with the working tree, or under Staged to compare the last commit with the index. Use Reload after external edits.

In **History**, select a commit and filter the changed files by path. The comparison uses the first parent for merges and an empty tree for initial commits. Split aligns old and new lines, Single pane interleaves them, and Before and After show the full text on each side. Full text previews are limited to 2 MB. In split view each side scrolls independently.

Click the boxes beside changed lines to stage, unstage or discard only those lines. Shift-click selects a range. For a replacement, select both the removed and added line to include the complete edit. Discard requires confirmation and applies only to unstaged changes. History is read-only.

PNG, JPEG, GIF, WebP, BMP, ICO and TIFF previews open side by side with original dimensions and a checkerboard for transparency. Use Before or After to expand one version. Fit resets zoom. Previews use a still frame, cap input at 32 MB per version and scale the longest side to at most 1600 pixels. Oversized or unsupported images may be unavailable.
