# Ilmek user guide

## Getting around

Ilmek restores saved repositories immediately and fetches them in the background on startup. **Fetch all** checks those paths again without searching for new repositories. **Scan** discovers new repositories and fetches updates. Earlier versions saved only some paths, such as checked repositories and recent tabs. After upgrading, use **Scan** once to fill in any missing projects.

A grey entry explains why a saved checkout is unavailable. **Delete entry** forgets that path without deleting files. If a drive is offline, reconnect it and choose **Fetch all** instead. Unavailable entries are excluded from bulk, tray and scheduled actions. A network failure alone leaves the local checkout usable.

Choose or drop a trusted parent folder and use the sidebar to jump to local changes, favorites, incoming commits, or conflicts. Click a column heading to sort and click again to reverse. Press Ctrl/Cmd+F to search as you type. Every word must match the repository name, path or branch, in any order and ignoring case. For example, `api login` finds `team/api` on `feature/login`. Pressing Escape in search clears the query and keeps your other filters and checked rows. Ctrl/Cmd+R rescans and fetches.

- Click a repository name to work on it, or use its three-dot menu for quick actions. Right-clicking the name opens the same menu. **Open or copy** contains folder, terminal, VS Code and clipboard actions.
- Shift-click checkboxes to select a range. **Selection** lets you check, clear or invert the visible rows. Use **Checked only** to inspect your selection. Hidden checks stay saved and are excluded from list actions.
- **All shown** operates on every visible repository. **Actions · checked** targets only visible checked repositories. Ctrl/Cmd+K opens action search for that selection.
- On the list, open **Menu** for Clone / New, Settings, Hosting, recent repositories and Quit Ilmek. **Settings** opens folders, appearance, tray behavior, sync, workflows, activity and keyboard shortcuts. Change the theme in **Settings → Appearance**. **Hosting** contains the repository browser and account controls.
- Escape returns to the list when focus is outside an editor. You can also use **Back to list**.


Install Git on PATH and configure your credentials and upstream branches before using the app. On Linux use a graphical desktop with OpenGL and an XDG file chooser portal.

**Linux application menu.** For an AppImage or unpacked binary, move the executable to its permanent location, open it and choose **Settings → Tray & startup → Install or repair launcher**. Ilmek saves a per-user menu entry and a PNG outside the temporary AppImage mount. Run the repair again if you move or rename the file. If an older shortcut still has a generic icon, unpin it and pin Ilmek from the application menu. DEB and RPM packages install their own system-wide menu entries. If another tool manages your launcher, refresh it there to avoid duplicates.

Choose a **trusted** folder. Git commands may run repository hooks or credential helpers. The app scans the root and nested folders, including hidden directories, worktrees and initialized submodules. It skips symlinked directories, Git metadata and bare repositories. Choosing a folder or applying workspace discovery settings starts a scan. Scheduled and focus checks only revisit saved paths.

Selections are remembered by absolute path in Ilmek/settings.json under the OS configuration directory. When upgrading from a development build, export your settings first, turn off its login item, then import the backup and re-enable startup in Ilmek. A repository that returns at a previously checked path is checked again. Clear affects only the current list.

- **All** applies to every repository currently listed. **Selected** applies only to checked rows.
- Pull runs `git pull --ff-only --no-rebase --no-autostash`. Diverged branches require manual resolution.
- Push compares HEAD with the locally recorded upstream. **Scan** scans directories and fetches remote updates without merging. Startup fetches saved repositories without prompting for credentials. A failed fetch is labeled as cached. Hover over counts to see the upstream branch. Use matching upstream and push destinations.
- Existing outgoing commits are pushed first, leaving local edits alone. Otherwise, if files changed and a title is set, confirmation runs `git add -A`, commits with the title and optional message, then runs `git push`. Check the file list for secrets and unwanted files. The preview shows paths and status, not a frozen snapshot of contents. Avoid editing files during a batch. Failed commits can leave files staged. Failed pushes leave local commits intact.
- Clean repositories with no outgoing commits are skipped. Missing upstream or a missing required title is reported per repository.
- Commands run in order per repository, with a configurable limit on parallel repositories. Expand a result to see Git output. Failures do not roll back earlier successes. Terminal credential prompts are disabled. Wait for operations to finish before closing.

## Repository browser

See [hosting accounts](providers.md) to set up accounts and self-hosted servers.

Choose an organization or search across the account. Filter by **Cloned** or **Not cloned**. Matching uses repository remotes in known local folders. A copy outside the scanned and saved folders may still appear as missing.

Select a repository to open a local copy or choose a destination for a new clone. Each owner has a remembered destination. **Use workspace** resets that owner. Use **Select cloned** to check matching local folders, then pick a category. Review individual copies when you have multiple worktrees. Only visible selections participate.

## Categories

Choose **+ New category** in the sidebar, enter a name and select **Create category**. To edit an existing category, select it or hover over its name and click the settings cog. You can also open **Folders → Category settings**. Use **Rename** to change the name and **Done** to return to the list.

| Tab | What you can change |
| --- | --- |
| Repositories | Choose **+ Add repositories** to search the workspace. Use **Add** or **Remove** on a row, Shift-click a range, or use **Add shown** and **Remove shown** on the filtered list. Membership saves automatically. Your checked repositories stay selected. |
| Scan folders | Add, change or unlink folders. **Scan category** discovers and fetches repositories in these folders. Unlinking a folder keeps existing members. |
| Ignored paths | Hide a folder and its descendants from this category and its tray actions. **Include** removes the rule. Workspace exclusions still apply. |
| Commit message | Set the default title and optional description for this category. Use `{repo}` for the repository name. |

![Category settings showing the Backend repositories and the four settings tabs](images/categories.png)

**Missing a repository after a scan?** You can scan a category before adding anything to **All repositories**. Check **Ignored paths**, workspace exclusions and previously removed members. If Git blocks a checkout because of its owner, Ilmek lists it as unavailable. Open **Repositories** to see the path and reason. If you recognize the checkout and trust everyone who can modify it, choose **Trust repository…** beside the warning in the workspace or category. Review the exact folder and confirm with **Trust repository**. **Cancel** or Escape leaves Git unchanged.

When at least two blocked repositories match the current view, choose **Trust blocked repositories…**. Category settings limit the list to category members. Nothing starts selected. Check the paths you trust or use **Select all**, then choose **Review selected**. Use **Back** to adjust the selection or **Trust selected** to confirm. A failed checkout stays unavailable and does not stop Ilmek from processing the others.

Confirming adds only the reviewed paths to [Git’s `safe.directory` list](https://git-scm.com/docs/git-config#Documentation/git-config.txt-safedirectory) in your global Git configuration. This affects other Git clients using that configuration. Git can then read repository settings and run hooks. Ilmek checks local status without fetching. To revoke trust, remove that folder’s `safe.directory` entry from your global Git configuration and scan again.

A repository can belong to several categories. Dropping trusted folders onto a category adds them and scans locally. New discoveries appear in **All repositories**, but a category scan assigns them only to that category. Removing a member keeps it out across scans and restarts until you add it again.

To delete a category, click the trash icon beside its name. Review the name and repository count, then choose **Delete category**. **Cancel** or Escape closes the window without deleting anything. Deleting a category removes its folder rules and commit defaults. Your repositories stay in the workspace, in their other categories and on disk.

In both views, **↓ Pull** fast-forwards the shown repositories. **↑ Push** opens a review with the current view’s commit defaults. Both actions follow search and filters. **Fetch all** checks saved repositories in the current workspace or category regardless of filters. To target only checked rows, use **Pull checked** or **Push checked**. Scanning uses the folder rules regardless of filters.

Choose **All repositories → Folders** to manage workspace folders and ignored paths. Unlinking the primary folder promotes the next folder. Workspace ignores apply across all categories. Workspace scans can assign discoveries to matching categories. Existing workspace folders from earlier versions remain configured. Manage them independently under **Settings → Folders & scanning**.

Check repositories and choose **Categories…** to add or remove multiple memberships, or open **•••** beside a repository (or right-click its name) and choose **Categories…**. Use **← Back** to return to the repository actions without closing the menu.

Open **Commit message** in the top right to edit the default title and optional description. Edits save automatically for the current view. On narrow windows this button reads **Message**.

## Create a release

Open one repository and choose **Hosting → Releases → + Create release**. You can also open action search with Ctrl+K or Cmd+K and search for **Create release**. Use the account matching the origin. Local version edits and Git tags work without a hosting API.

1. Start on a clean branch. Choose a project and a patch, minor or major bump, or enter a semantic version such as `1.4.0-rc.1`. Ilmek adds the `v` prefix to the annotated tag. It recognizes root Rust packages, Node.js, Python (PEP 621 or Poetry), Godot, Unity and a plain `VERSION` file. Version fields must be literal semantic versions. For a custom UTF-8 file, enter a relative path and a unique field name before `=` or `:`, or leave the field blank for a standalone version. Use **Tag only** for dynamic versions or projects with their own versioning tools.
2. Inspect the workspace tabs. Rust and Node.js previews include the matching root entry in an existing Cargo.lock or package-lock.json. For a release with no file changes, choose **Tag only** and leave **Update CHANGELOG.md** off.
3. Edit the notes in **CHANGELOG.md**. The starting text uses up to 100 non-merge commit subjects since the nearest reachable version tag. Check for sensitive information before sharing. The preview shows headings and bullets. Clearing **Include in commit** keeps the notes out of the changelog.
4. Choose **Commit & push → Prepare release**. Review the destination, exact edits and tag before confirming. A local release creates a commit only when files change. If pushing, Ilmek checks origin and attempts an atomic branch and tag push. It never replaces a tag. A rejected push leaves the local commit and tag available to retry. Only use separate pushes for a remote that lacks atomic support, since the branch can succeed while the tag fails.
5. Follow **Release activity** or reopen the version from **Releases**. Monitoring checks every 18 seconds while this page is open. **Retry run** requests another run without pushing the tag again. On GitHub, use **Retry failed jobs** for a failed run or retry the entire run after cancellation. Review deployment side effects first.
6. When the workflow creates its own draft, wait for it to appear before saving or publishing. Check the notes, builds and assets. When SHA256SUMS is present, verify the downloaded folder or let the GitHub CLI download and verify a temporary copy. Verify separately if the host reports no CI data. Confirm publication only when ready. [Hosting support](providers.md#release-and-build-support) varies by provider. Save the draft before leaving if you need to keep changes to hosted notes.

## Build

With stable Rust and Cargo installed, run `cargo test --release --locked` and `cargo build --release --locked`. The executable is in target/release. On macOS run `sh scripts/package-mac.sh` to create an ad hoc signed app and zip. [GitHub Actions](../.github/workflows/desktop-build.yml) tests and packages each branch push, pull request and manual run. Download the artifacts from the run page.

Pushing a tag matching the Cargo.toml version (for example `v0.1.0`) also prepares a draft GitHub release with all nine packages and SHA256SUMS. For `v0.1.3` and later, verify the draft assets and checksums, add release notes from CHANGELOG.md and publish the draft. Only the historical `v0.1.2` tag has an automatic publication step. The workflow does not sign updates or notarize the macOS app.

## GitHub HTTPS sign-in

For HTTPS repositories on github.com, Ilmek lets Git try its existing credential helpers first, then the installed GitHub CLI. This fallback applies to Git commands launched by Ilmek and leaves global Git settings unchanged. SSH remotes still use SSH keys. If a different account is used, check your configured Git helper and the active GitHub CLI account under **Hosting → Accounts**.

If helpers cannot sign in during a manual fetch, pull or push, the dashboard can prompt for a GitHub username and personal access token. Use a token authorized for the relevant repositories. Git handles persistence through its credential helper. The dashboard does not save tokens in settings. Existing GIT_ASKPASS or SSH_ASKPASS overrides take precedence over the dashboard prompt. After cancellation or failed authentication, retry the operation to prompt again.

## Repository workbench

Open **+ Clone / New** and choose **Clone from URL** or **New local repository**. Cloning requires an HTTPS or SSH URL. Choose a parent folder, a new folder name and an optional branch and category. The summary updates as you type. Check the path, history depth and submodule choices, then preview the operation before confirming. Local initialization ignores clone-only settings.

Click a repository name or choose **Actions · checked** or **All shown**. The current filter and category determine which rows are in scope. Choose an action or search by name, fill in its fields and review the commands and paths. Exclude any unwanted targets before confirming. Commands run in order per repository. A failed step stops that repository's workflow. Pause and cancellation affect queued jobs. The Activity view keeps the most recent 500 summaries.

- **Changes** lists files for a single repository. The file list and preview resize with the window, leaving room for **More Git actions & workflows** below them. Hunks shows unstaged tracked text changes and can stage one hunk. **Commit all** includes non-ignored untracked files and overwrites partial staging. Use **Commit staged** for a partial commit. Titles and messages in workbench actions support `{repo}`, `{branch}` and `{changed_files}`.
- The **Conflicts** tab appears when Git reports unresolved files. You can also choose **More → Conflicts**. Each file shows what happened on each side. Use **Resolve** to review both versions, edit the draft, then save and stage. Use another tool for binary or non-UTF-8 conflicts. **Clear filter** restores hidden rows. **Reload** checks for external edits.
- A merge, rebase or cherry-pick can still be in progress after the last file is staged. Review staged files in **Changes**, then return to **Conflicts** to continue the operation. Continuing and aborting require review.
- **Sync** compares the current branch with its locally recorded upstream. **Incoming** lists commits on the upstream that you can bring into your branch. **Outgoing** lists local commits absent from that upstream. Each list shows up to eight commits. Uncommitted files are counted separately. **Fetch** updates tracking data without changing your files. **Reload** checks local data only.
- For a clean branch with commits in one direction, choose **Review fast-forward pull** or **Review push**. Check your push destination before confirming. If both sides have unique commits, review **History** first. Expand **More Git actions & workflows** for other sync and conflict commands. Workbench previews compare status and HEAD for sensitive actions. File contents can still change while status codes stay identical.
- **GitHub CLI profile** requires authenticated GitHub CLI. Choose **Hosting → Browse & clone** and select your account or organization. The dropdown lists organizations visible to the authenticated account. You can also enter an owner manually. Click the folder beside **Clone into** to change the destination. The browser checks workspace roots, the chosen destination and previously known repositories for matching GitHub fetch URLs. Matching uses the owner and repository name, preferring origin over upstream. Select **Cloned** repositories by name to open a local copy, show its folder or edit its categories. **Name in use** indicates a folder collision, not a verified clone. For a missing repository, click its name, choose the local name and category, then click **Clone now**. For a batch, check repositories and select **Clone selected**. Review destinations and click **Clone now**. Only successful clones are added. Clones outside your workspace are tracked by their own directory, so unrelated sibling folders are left out. The GitHub, PR, issue, Actions and release commands use the local CLI. LFS requires git-lfs.
- **Settings** configures folders, exclusions, local polling and settings import/export. Only import trusted settings and use trusted repositories. The export contains local paths, notes and activity. Avoid putting credentials in any URL, message or note.
- Choose a command to reveal **Saved workflows**, then append it to start a draft. Existing workflows stay accessible without choosing a command. Equal parameter names share values. There is no rollback of completed steps.

## Graph, account controls and scheduling

Open a single repository and choose **History** in the sidebar. In narrow windows, open the menu named after the current page and choose **History**. History starts with up to 300 commits. Search messages with Enter or **Search**. Open **Filters** to narrow the results by author, date or branch. **Clear filters** restores all refs. **Load older** requests another 300 commits. Select a commit to list its changed files below the graph. Choose a file to preview it alongside the sidebar. In narrow windows the sidebar moves above the preview. **Expand preview** hides the repository navigation and both lists. Use the arrows beside the filename to step through files matching the path filter. **Show commits** or Escape restores the sidebar without losing the comparison. Open **Full commit patch** to review all changes together. Use **Commit actions** to copy its SHA or pass the revision to an action.

Expand **More Git actions & workflows** for interactive rebase and other history commands. Ctrl/Cmd+K opens action search directly. Interactive rebase supports linear histories above a base commit. It creates a dashboard/backup branch before changing history. Squash combines existing messages. Edit pauses for an amend. Use Conflicts to continue or abort. Rewriting shared history requires coordination.

The GitHub CLI profile uses an installed GitHub CLI for device authorization and HTTPS credential setup. Check accounts, switch active users, or sign out by username. Organization access remains subject to GitHub permissions. Device codes stay in the account view during authorization.

Automation controls up to eight parallel repositories (four by default). Steps within a workflow run in sequence and linked worktrees share a queue. Pause and cancel affect pending operations. Scheduled pulls require an explicit list and a nonzero interval. The schedule runs only while the app is open and idle. It uses the current checked-out tracked branch, skipping diverged or dirty trees. Imports disable scheduled pulls and remote polling. Use Command/Ctrl+K to search actions for checked repositories in the current view.

## Settings and keyboard shortcuts

Open **Settings** with Ctrl/Cmd+, and type a few words in **Find a setting**. **AI & tools**, **Updates** and **Import & export** each have their own entry in Settings.

In **Sync & notifications**, set the interval in minutes or choose zero to pause scheduled checks. Expand **Scheduled pulls** to replace the scheduled list with all checked, available repositories, including those hidden by filters. The heading shows whether pulls are enabled or paused. **Performance** sets how many repositories can run concurrently.

Open **Settings → Keyboard shortcuts** or click **Shortcuts** in the status bar. Select a binding and press a function key or a combination using Ctrl, Cmd or Alt/Option. Esc cancels recording. If a combination is already assigned, choose another one. **Restore default shortcuts** resets all five bindings. Shortcuts mentioned in this guide are the defaults.

In **Settings → Activity**, search by repository or operation. Choose **Passed** or **Failed** to narrow the results. Use **•••** to copy an entry or **Export log** to save the full history, including filtered entries. Open **Settings → Workflows** to schedule saved commands. The **Schedules** table lists due reviews first. Use **Details** to see commands and paths, or **•••** to review, pause, resume, copy or delete a schedule.

## Desktop, schedules and GitHub cards

Under **Settings → Appearance**, choose Dark, Light, Midnight, Forest, Plum or Sand. The Loop logo follows the theme’s text color, including in custom themes. The taskbar and desktop use Graphite Flare. The tray uses the same monochrome loop as the macOS menu bar on all platforms. It follows the system theme independently of the app palette. Select **Customize** to start from the active palette. Choose a name and edit the background, panels, buttons, text, accent and selection colors. The sample updates while you edit. **Save & apply** creates a theme. When editing a saved theme, keep its name to update it or give it a new name to save a copy. Cancel leaves the active theme unchanged.

**Export theme** writes only the theme name, format version and six RGB colors to JSON. Use **Import theme** to preview a shared file such as [Harbor](themes/harbor.json). Pick an unused name before saving. You can also import VS Code color themes in plain JSON with `colors.editor.background` and `colors.editor.foreground` (or `foreground`) in #RRGGBB format. Ilmek maps compatible interface colors and fills in missing ones. It ignores syntax rules and alpha channels. Files must be at most 512 KiB. Comments, trailing commas, extension packages and inherited colors are unsupported.

Choose sidebar placement and sort order from the dropdowns. Expand **Visible details** to adjust directories, status lines and recent tabs. **Layout presets** saves these choices along with zoom, row spacing and a selection color override. Choose **Use theme color** to clear the override. Closing the window keeps tray actions and schedules available by default. Linux requires a StatusNotifierItem host. The app needs to stay running for schedules.

In a repository, append actions to a saved workflow. Check target repositories and choose **Settings → Workflows → + Schedule workflow**. On **Saved workflows**, select **Schedule…** beside a workflow. Set an interval or a local time and weekdays. Calendar jobs can catch up later on the same day. Scheduled jobs snapshot their templates, parameters and target paths. Only fetch and selected inspection commands can run unattended. Other workflows appear under **Due** for review. Parameters are saved as plain settings, so never enter secrets. Imported settings omit schedules and update trust configuration.

With GitHub CLI signed in, open **Hosting** in a repository and choose **Pull requests**, **Issues** or **Workflow runs** to load up to 60 records per repository. Expand a title to see details and choose **Item actions** to prefill a command. Review it before running. **Clear filter** restores loaded results. If some repositories fail to load, expand **Error details** while browsing results from the others.

With GitHub CLI selected, **Releases → More GitHub release actions** opens the command list directly. Use **Hosting → GitHub tools** for GitHub CLI repository commands. Saved provider accounts also expose **Reviews**, **Workflow runs** and **Releases** in the repository sidebar. The top navigation’s **Hosting → Accounts** manages sign-in.

## Remove, ignore or delete a repository

Right-click the repository name in the workspace list and choose **Remove or ignore**.

- **Remove from list** hides this row across restarts until the next manual scan. Files, checked state and category memberships stay intact.
- **Ignore repository** saves its folder in **Settings → Folders & scanning → Scan exclusions**. Scans skip the folder and every repository beneath it, even across restarts. Use **Ignore folder…** there to skip a whole parent directory. **Unignore** restores known paths without fetching. Use **Scan** to discover additional checkouts. If a parent is still ignored, its children stay hidden.
- **Delete local repository…** previews the path, current commit and Git status before asking to move the entire local folder to Trash or the Recycle Bin. This includes untracked files, ignored files, nested repositories and unpublished history. Check the folder for files Git does not list. The remote is unchanged. Linked worktrees are excluded.

## Signed update publishing

For a manual check, enter the repository that hosts releases under **Settings → Updates**. The check uses curl to read the latest public release. It needs no signing key. A check alone leaves the installed files unchanged. Choose **Download releases** to install the appropriate package manually. The v0.1.6 build workflow does not sign automatic updates.

Automatic updates default to off. Use a trusted GitHub owner/repository and the base64 line of the publisher's Minisign public key under **Settings → Updates**. The app checks the latest GitHub release on startup and daily when enabled. The check uses the installed GitHub CLI. Only a newer semantic version with a verified signature and matching signed repository, tag and asset name is eligible. An update replaces the writable executable on disk. Restart to use it. Use your package manager for system-owned installs. Publisher signing of macOS executables and the matching bundle is required to preserve a valid distribution signature.

After building all three targets, run `sh scripts/sign-updates.sh OWNER/REPO vX.Y.Z /path/to/minisign.key` using the release version in Cargo.toml. Attach all six files from dist/updates to the matching release. Keep the private key outside the project. The update signing script does not publish releases.

## Single-repository workflow

Click a repository to open **Changes**. The header keeps **Pull**, **Push** and **Reload** available even when the working tree is clean. Pull immediately fast-forwards from the upstream without rebasing or automatically stashing edits. It stops if the branches diverge or incoming changes would overwrite your work. Reload refreshes local status without fetching. Empty file groups stay hidden. Select a working or staged file on the left to view its patch on the right. A partially staged file appears in both groups. Drag the divider to resize. Use **Stage**, **Unstage** or **Stage hunks**. Stage all includes non-ignored new files, even when the list is filtered. In the diff gutter, plus marks an added line and minus marks a removed line. Click either marker to select the line. A checkmark shows the selection. Shift-click to select a range.

**Commit** uses only the index. **Commit & push** commits staged changes and then runs Git push. **Push** sends existing commits without staging edits. These buttons act immediately. The dashboard bulk push still previews automatic commits. Drafts stay in memory per repository until you commit or exit. Use **Reload** after edits in an external editor.

Use the branch name in the repository header to switch local branches. In **Branches**, the Local and Remote tabs show branch counts. The current local branch opens with its latest commit and upstream details. Use **Refresh** to reread local references or **Fetch** to update remote branches. Select another branch to compare it with your current branch. Expand **More Git actions & workflows** to publish or rename a branch. Inspect the commits and changed files. Switch, create a branch from that point, or track a remote branch. A merge brings the selected branch into the current checkout. Fast-forward only refuses divergence. Merge can fast-forward, merge commit forces a merge commit, and squash leaves the combined changes staged for a separate commit.

Under **More**, Stashes, Tags and Remotes provide contextual actions that prefill command forms. Review a change before running it. Choose **More → Worktrees & tools** for worktrees and maintenance or **More → Recovery** for recent branch movements. Expand **More actions & workflows** for additional commands or press Ctrl/Cmd+K to search.

## Ilmek menu

The tray is enabled by default. Right-click the Ilmek icon in the macOS menu bar, Windows notification area or a Linux StatusNotifierItem host. On macOS, move the pointer to the top edge of the screen to reveal the menu bar while another app is in full screen, then click the Ilmek icon. **Pull all** immediately pulls every discovered repository, regardless of filters or checks. **Pull all by category** targets discovered members of the chosen category. Both use fast-forward only, with no automatic stashing. A busy dashboard skips new tray pulls. Under **Settings → Tray & startup**, turn off **Close window to tray** to exit on close. Use **Show Ilmek** to reopen it. Choose **Menu → Quit Ilmek** on the repository list in the window or **Quit Ilmek** in the tray to exit after active operations finish.

**Launch at login · tray only** is off by default. Enable it from the installed app to register the current executable for your account. Turn it off before moving or deleting the app. Linux needs X11 or XWayland for window hiding. If tray creation fails, the dashboard opens so you can recover.

### Status shortcuts

Click **Incoming commits**, **Outgoing commits** or **Local changes** in the Ilmek menu to open the matching workspace list. Each number counts repositories once per row. A diverged repository appears in both commit counts. The shortcuts clear the current search, category and checked-only filter while preserving saved selections. Counts use the latest dashboard status. Fetch to update tracking information or refresh to rescan folders.

### Background fetch, pull and push

**Fetch all** updates tracking data for every discovered repository with a remote. **Fetch all by category** limits the operation to discovered members of one category. Both leave the checked-out branch and local edits alone. Use **Scan** to discover new repositories.

Only **Show Ilmek** asks to bring the window forward. On macOS the menu bar uses a white loop with a transparent background as a template image. The Dock keeps the full-color loop.

**Push all** targets every discovered repository with the main defaults. **Push all by category** uses the chosen category's defaults, falling back to the main pair if the category title is blank. Tray pushes execute immediately without a preview. Existing outgoing commits take priority. Otherwise Git stages all changes including new non-ignored files and commits with the default title and optional body. A missing title blocks automatic commit creation. Sign in from the dashboard first because tray jobs suppress interactive credential prompts.

Completion notices summarize successes, unchanged repositories, failures and cancellations. Notifications depend on OS permissions. On macOS, run the packaged Ilmek.app and allow notifications when prompted. Notification Center uses the loop icon. A standalone macOS executable lacks a bundle identity. Windows toast notifications and Linux notify-send receive the loop icon. The desktop controls how it appears. The dashboard status is available even when notifications are suppressed.

### Reopening Ilmek

Launching the app again brings the existing dashboard forward, including when minimized or closed to the tray. On macOS, click the Dock icon to reopen it. A repeated background login launch leaves the window alone. The app uses an OS file lock in the settings directory. The lock is released automatically on exit or a crash. Git credential prompts run independently.

### Reviewing changes

Open **Settings** with Cmd+, or Ctrl+, and choose **Appearance** to set the default diff view. In **Changes**, select a file under Changes to compare the Git index with the working tree, or under Staged to compare the last commit with the index. Use Reload after external edits.

In **History**, select a commit and filter the changed files by path. The comparison uses the first parent for merges and an empty tree for initial commits. Split aligns old and new lines, Single pane interleaves them, and Before and After show the full text on each side. Full text previews are limited to 2 MB. In split view each side scrolls independently.

Click the boxes beside changed lines to stage, unstage or discard only those lines. Shift-click selects a range. For a replacement, select both the removed and added line to include the complete edit. Discard requires confirmation and applies only to unstaged changes. History is read-only.

### Reviewing assets

Select a supported asset in **Changes** or **History** to view the two revisions directly in the file pane. **Asset gallery** shows previews for visual assets. **Compact list** hides the tiles. Focus **Browse** with Tab or a click. Left and Right move one asset, Up and Down move one row, and Home and End jump to the first and last result. Press Enter to open the selected file. **Asset summary** counts registered formats, then samples up to 16 pairs for bytes, rows, geometry, animation, audio, translation and dependency totals. Only measurable pairs contribute. GPU estimates cover preview positions, UVs and RGBA8 texture maps. A partially staged file can appear in both groups. Close and reopen the summary after edits. Deleted files use their earlier version. Refresh thumbnails after external edits. **Retry** reloads one failed tile. Hover over it to see the error. **LFS** marks a verified local object. **LFS unavailable** indicates a pointer or object that could not be previewed. A dependency warning means the viewer could not read a referenced resource within its size limit. **Revisions** lists up to 64 commits across local refs at the exact path. Choose A for Before and B for After. Click a short hash to copy its full value. **Older B** and **Newer B** change the second selection. **Slideshow** advances adjacent comparisons every four seconds and loops. **Blob sizes** shows Git object lengths in list order, newest first. Select a bar to set B. LFS entries measure the stored pointer. Enable **Follow renames** to trace one path from the selected commit or HEAD with Git rename detection. Return to **Patch** for the original diff and line controls.

The inspector reports each revision as it loads. One-sided documents, diagrams and models use the available pane. Short tables fit their columns automatically when possible. After setting a manual width, choose **Columns → Fit columns** to restore automatic sizing. Use **Clear search** or reset the property filters to return to all fields. In History, the selected patch and full commit patch each have a 4 MiB limit. The full patch also stops at 60,000 lines or 64 KiB per line. Select an individual file to inspect its contents when the full patch is unavailable.

For Substance Designer, open an XML `.sbs` source file to inspect graph nodes and connections. Linked packages stay closed. For `Oak.sbsar`, place `Oak_BaseColor.png` beside it. The viewer previews that export on a sphere and looks for matching PNGs with the suffixes `_Normal`, `_Roughness`, `_Metallic`, `_Height`, `_Emissive` and `_Opacity`. Each side reads its own revision. Exports must fit 4 MiB each and may be out of date.

To render a trusted compiled archive, set `ILMEK_SBSRENDER` before launching Ilmek to the absolute path of your licensed Adobe `sbsrender` executable outside the checkout. Choose **Render trusted archive** on the desired side. Ilmek writes that revision to a temporary directory and requests 512 × 512 PNG maps with default graph parameters. Use a single graph with a BaseColor, Albedo or Diffuse output. Linked resources are not copied. The renderer runs with your account privileges and is not sandboxed. Never use it for untrusted archives. Dismiss a running job to cancel it. Reload to restore sibling exports. Unset the variable and restart to disable this integration.

In Changes, History and Revisions, use **Inspector** to show or hide file details and controls for the current view. The inspector scrolls separately on the right. In narrow panes it moves above the preview, and toolbar buttons wrap onto additional rows. The selected view has an accent outline. In **Hex**, expand **Copy and interpret bytes** to choose a byte count, copy a selection or inspect integer values.

In **Image**, choose a mode from **Comparison** in the inspector. **Split** fits each image independently, preserving its proportions. Use the zoom controls below the preview. Drag the divider in **Wipe** or adjust its position with the slider. Expand **Source and tile settings** for supported formats and **Background and channels** for display options.

**Image** shows stills with a transparency checkerboard. **Fit** resets zoom. **Pixel perfect** uses nearest-neighbor sampling and rounds enlargements down to whole physical pixels when enlarging a picture. Select **1:1** for actual preview pixels, or isolate red, green, blue or alpha. Hover to inspect preview coordinates and RGBA. **Grid** appears at high magnification. **Blink** alternates between versions until you select another comparison mode. **Wipe** moves the divider and **Overlay** adjusts After opacity. **Difference** shows the largest absolute channel change per pixel, including alpha, using premultiplied colors. Comparisons align the top left of each preview and count missing pixels as changed. Images are independently scaled to a maximum edge of 1600 pixels. Differences at original resolution can be lost. Set **Threshold** to ignore changes at or below that value. **Gain** and **Heatmap** affect the display only. The bounds enclose all changed preview pixels. For KRA and ORA the image comes from the saved PNG composite.

If a file has an unexpected extension, select **Preview**. Ilmek checks common file signatures and selected ZIP package entries locally. If it recognizes an image, **Image** becomes available after inspection. The gallery still uses filenames. A media type in the property list is a hint and does not validate the file.

**Compare commit IDs** in **Revisions** accepts two local hexadecimal IDs at the selected path. Use **Follow renames** instead when the path changed. Escape returns from expanded History to the commit list when no editor has focus. History detects copies as well as renames. Changes retains separate added and deleted paths for staging.

Under **Preview**, **Details** lists the source and available controls for each side. Hide the property table or copy the metadata comparison to the clipboard as JSON. Check for sensitive values before sharing. **Cancel** stops waiting for the pair. Work already inside a decoder may finish. Use **Retry** to request the pair again.

**Images and sprites**. Open **Image details and histograms** to inspect file sizes and the red, green, blue and alpha distributions of the displayed previews. In **Difference**, **Luma** compares weighted brightness and alpha and can miss hue changes. **Oklab** also detects hue changes. It measures perceptual distance over black on a 0–255 scale and uses the alpha difference if larger. Zoom transitions are smooth unless Pixel perfect or Reduce motion is enabled. Press F to fit, 1 for one physical pixel per preview pixel, and + or − to zoom. Press Space to play or pause and use Left or Right to step frames. Shortcuts require keyboard focus outside text inputs.

In **Preview → Sprite sheet**, enter columns, rows and milliseconds per frame, then **Slice**. The grid must divide the raster evenly. For a numbered file such as `walk001.png`, **Load sequence** reads up to 32 consecutive siblings starting at that version. It stops at gaps or budget limits. Use the frame strip to seek, or **Onion skin revisions** to compare the current frames. Unrotated JSON atlas regions using a local image can be selected by name.

**Models and audio**. Choose **Orientation** for a preset camera angle or **Overlays** for edges, normals and shadows. When both sides contain models, **Compare views** lets you switch between revisions, share their scale, overlay the other mesh as wireframe or highlight unmatched faces. The comparison uses exact positions on displayed triangles, ignoring order and winding. Orange indicates removed faces and cyan indicates additions. It does not measure surface distance. Expand **Piano roll** on MIDI files to filter by track and zoom in ticks. The audio meter shows the analyzed peak. Silence uses a −60 dBFS threshold on all channels. RMS and full-scale counts are sample measurements, not integrated loudness or proof of distortion.

Pinch or Ctrl-scroll over an image, model, diagram or animation to zoom. Ordinary scrolling stays available for navigation. Turn off **1:1** before zooming an animation. In **Wipe**, click or drag across the image to position the divider.

**Documents** support repeated Enter searches in **Find text**. Changing the text size keeps the same row in view.

**Keyboard and screen readers**. Tab moves between controls. Press Enter or Space to activate a focused button. The desktop accessibility tree names search fields and playback controls. Table cells include the revision, row, column and change status. Activate a cell to copy its value or its row number to copy the row. In a focused diagram or model, the arrow keys pan or orbit. Press Tab to leave the canvas.

**Delimited tables**. Each record, including the header, can contain up to 256 fields and 1 MiB of decoded text. The preview shows up to 4,096 records or 32,000 cells. Quoted delimiters and newlines stay inside their field.

**Diagrams** share a layout across revisions. Search by node ID or label in **Find node**, then press Enter repeatedly to center matches from either revision. Click the diagram and use the arrow keys to pan. **Fit** restores the initial view.

**Hex** selects the side with data when a file is added or deleted. Type a search and press Enter repeatedly to move through matches. The search wraps at the end. With the search field unfocused, F7 jumps to the previous changed region and F8 to the next. Both wrap around.

**Preview** shows structured values, models, animation and other specialized content. Search matches property names and values. Use **Changes only** to hide identical fields. Hover over a truncated cell for its displayed value. For animations, press **Play** or scrub the shared clock. The shorter side holds its last frame until the longer one loops. For models, drag to orbit, Shift-drag to pan, or choose a camera preset. Switch between shaded faces and wireframe. For textured OBJ and glTF assets, inspect the UV layout or checker pattern and isolate materials. Use the model controls for lighting, perspective and rotation. For point clouds, adjust sampling or select a Z slice. **Hex** pairs earlier (−) and later (+) rows by byte offset. An asterisk marks differing bytes. Use **First difference** to jump to the first mismatch. **Previous** and **Next** move between runs of differences. Choose Before or After and use **Find next** to search for UTF-8 text or hexadecimal byte pairs. Search starts after the current offset and wraps. Choose a byte count to copy up to 4096 bytes as hex or valid UTF-8. Numeric readings start at the offset and use little endian unless **Big endian** is checked.

**References** searches tracked text on each side for the selected filename. Click a result to copy its path. The search can find unrelated files that share a name and miss indirect or encoded references. Choose **Resolved paths only** to filter for simple relative paths in MTL, OBJ, Godot or CSS files. Godot paths assume the repository is the project root. **Check old path** flags a reference to the previous filename or location. Review it before editing, since the original asset might still exist. The search inspects up to 32 candidate files per side.

**Revisions** can open commit B or prepare its file and revision in **Recovery**. Review the path and proposed change there before restoring. In preview settings, choose automatic, stacked or side-by-side comparisons. Automatic layout stacks images, models, joints and references in narrow panes. You can limit decoded frame memory per side and skip extra model analysis.

**Joint motion** offers skin selection for glTF and supported Spine JSON files. Bind pose requires complete inverse bind matrices. Circles show attachment anchors for Spine slots. Toggle individual anchors to inspect placement. Material previews apply MTL texture scaling before the UV scale control. Inspect channel hashes and tiling in the property table.

For Markdown, select **Show first Mermaid diagram** for a static view of supported connections in a fenced block. **Math symbols** displays simple inline dollar-delimited operators and numeric indices. Document gallery tiles show the beginning of extracted text where the original page layout is unavailable.

**HDR environment** loads a 2:1 HDR or EXR file relative to the After model, or Before for a deleted file. Both sides use the same approximate lighting. **Clear lighting** releases the map. glTF models apply saved position morph weights. **Assembly tree** shows 3MF placements by build order. Area measurements cover displayed triangles only.

**Layered images and maps**. For classic 8-bit XCF files, select a layer to isolate it or choose Composite. Masks and non-normal blending are unsupported. In KTX2, choose **Environment** for a panorama of all six faces. On macOS, AVIF, HEIC and HEIF decoding depends on system ImageIO support. GeoJSON layers match across revisions by layer name or geometry type. Ogmo flat layers show tile IDs with zero reserved for empty cells.

**Static layout comparison** sketches controls and HTML text in source order. It uses approximate sizes and literal inline colors. Labels switch to black or white when the original foreground and background have too little contrast. No scripts, forms or linked stylesheets run. The font specimen reorders mixed-direction text but does not join glyphs. Windows executables can show embedded PNG icons and version strings without opening the program.

**Shared scale** fits the two models to a common box and preserves differences in size and position. **Bounds** draws that box. **Normals** draws projected face directions. **Edges** draws outlines on shaded faces. **Neutral** suppresses imported diffuse colors. A static glTF scene uses the selected scene hierarchy. OBJ colors come from a local material library at the same revision.

For CSV and TSV, choose a unique key or row number, then filter by row status. The grid pairs columns by position. Click a header to sort, a cell to copy its value or a row number to copy tab-separated values. The first click sorts ascending. Numeric statistics use visible After rows and the Before value for removed rows. **Columns** adjusts width and visibility. XLSX sheets use sparse rows of cell addresses, cached values and formulas. The property list below the grid retains its original alignment.

For diagrams, use the node search, **Zoom** and **Fit**. Drag to pan. Gold marks changed labels, nodes or connections in a shared layout. Use **Patch** to check syntax or original positioning. In the property comparison, choose a branch from **All paths**, click a displayed value to copy it or right-click a path to copy its key.

Animated frames, font samples and map rasters share zoom, drag to pan, **Fit**, and a pixel grid that appears at high magnification. For clips, use the colored strip to seek. Gold marks timing or composite changes and green marks frames present on only one side. **Onion skin** overlays the previous frame. Aseprite layer selection isolates one layer by index. Tags match by name and use the frame range from each version. Tile colors distinguish numeric IDs. They do not reproduce the artwork from the tileset.

Under **Settings → Appearance → Asset previews**, choose the initial pixel-perfect, wireframe, perspective, grid and split-image pan settings and check which components are included. **Layout and playback** stores comparison layout, image background, thumbnail size, model camera and shading, property visibility, animation timing and looping, opt-in autoplay for animation and silent video, and audio volume. **Reduce motion** disables autoplay and slideshow and switches Blink to manual control. PDF-enabled builds have synchronized page controls. Audio-enabled builds offer explicit Before and After playback. Use **Keep time** to retain position when switching sides. Click the playing waveform to seek or set a loop region when duration is known. The WAV spectrogram shows first-channel energy across time and frequency.

**Documents and tables**. Search extracted document text and move between headings. Office previews use stored paragraphs and values. They omit original page layout and never recalculate formulas. In the grid, choose a sheet or table, sort a numeric column for its distribution, or select a unique matching column. Absolute tolerance affects displayed numeric differences only. Zero compares the text exactly. Parquet previews can show up to 100 rows from the first group of flat, required, uncompressed plain columns. Values use the stored physical type. SQLite previews sample up to 100 rows per table and ignore WAL files. SQL diagrams show simple CREATE TABLE references without executing statements.

**Structured files**. Open **JSON tree** and select **Expand changes** to compare object keys and array positions. The tree accepts up to 2 MiB, 4096 nodes and 32 levels. Collapse branches to stay within 768 visible nodes. Translation filters separate missing values and placeholder warnings. Unity and Godot graphs use identifiers and parent links in text scenes. Scripts never run. Manifest comparisons highlight version changes when both versions are simple three-part numbers.

**Archive contents**. Browse ZIP folders or 7-Zip archives with plain headers and independent uncompressed files and select a member for an in-memory comparison. The viewer reads up to 256 KiB per member and displays the first 256 lines or hex rows. A nested ZIP shows one level of entries. For a single insertion or deletion, use **Align common suffix** in Hex. Navigation follows the longer file.

**Graphics and memory**. In **Settings → Appearance → Asset previews → Performance and local files**, set the raster decoder, animation and texture limits separately. The texture limit applies to each new image, frame or difference texture. Two sides and their comparison can occupy several textures. Large uploads pause or fall back to simpler visuals when estimated live texture storage would exceed 128 MiB. Close other previews and retry if this happens. On Windows and Linux the software graphics option applies to the entire window at the next start and needs a software OpenGL driver. If the window fails to open, launch Ilmek with `--automatic-graphics` and clear the option. To try software rendering for a single launch, use `--software-graphics`. If both flags are present, automatic selection takes precedence. macOS manages graphics acceleration. A visible launch reports OpenGL initialization errors with recovery instructions. Background launches stay quiet.

**DuckDB storage**. Compare the two checkpoint headers and hashes of up to 512 physical storage blocks. A block change can reflect a storage rewrite. Logical rows, extensions and WAL files are outside this preview.

In **Settings → Appearance → Asset previews → Optional components**, select a Cargo feature name to copy it. Components are chosen when building Ilmek. Copying a name does not install software.

**Project and scientific files**. Builds with `studio-preview` show FreeCAD object types and saved thumbnails, 3DS triangles, Unity package paths and saved artwork, FITS primary image planes and PFM images. FITS intensity is stretched independently per side. Compare the recorded ranges to detect a uniform brightness shift. PFM colors are clamped for display. For wireframe thumbnails, enable **Skip additional model analysis** and refresh the gallery. Opening a project never runs its macros or imports the package into an editor.

**Point clouds and artwork**. Binary USD previews sample the first supported default points array in local coordinates. They omit scene composition, transforms and faces. With the `laz-preview` build feature, Ilmek shows up to 8192 points from the first fixed-size LAZ chunk. Standard point types 0 through 3 are supported. Legacy Blender files can show sampled local vertex positions or a saved thumbnail. Paint.NET PDN3 previews read the saved PNG thumbnail. Neither viewer opens the original application.

**More preview formats**. The font specimen supports WOFF2 files with untransformed tables. Other WOFF2 files show metadata. The HDF5 viewer follows compact groups and samples small, unfiltered numeric arrays. BVH motion files use joint playback. Shader colors come from literal values in source. Ilmek never compiles repository shaders.

**Dependencies**. Use **Unavailable resources** to isolate blocked, missing and oversized resources. Tab moves between controls. Press Enter or Space on a property value to copy it.

**Slice inspection**. Move through depth planes of NumPy arrays and MagicaVoxel models. Array colors use a shared range across the two visible slices. Gray cells indicate nonfinite values. VOX shows stored palette colors when available. Use Table to inspect coordinates and values. ONNX graphs connect earlier producers to consumers by tensor name, up to 256 nodes. Models are never executed.

**Font specimen**. Edit the sample and colors, then select **Render sample**. Search properties for U+ codes. Select a collection face for the specimen. Header metadata describes the first face. Outline comparisons use sampled glyphs. Complex text shaping is unavailable.

**Inspecting assets**. Adjust exposure for HDR and EXR images. For supported KTX textures, choose a mip level, face or layer. Open **Embedded pictures** to browse stored artwork. **Joint motion** plays supported skeletal clips and lets you step through poses. Select a connected model part to isolate it or spread the parts apart. Lighting and material controls affect the preview only.

**Media and history**. Motion JPEG video starts without sound. Supported containers include simple Matroska MJPEG streams. **Fullscreen** changes the entire application window. AU previews support integer PCM. In audio-enabled builds, select an available AVI PCM track on each side to play it separately. Its position, volume and mute controls are independent of the video timeline. With audio output enabled, **Match RMS** lowers the louder side during comparison. An offset with **Keep time** helps align two recordings. In **Revisions**, **Save B copy** writes the selected Git blob to a new file. If Git stored an LFS pointer, the saved file contains the pointer.

**Gallery and sizes**. Right-click a filename or thumbnail to copy its path. In Changes, the same menu offers Stage, Unstage or Resolve. **Size ↓** puts large files first. The summary reports stored byte counts for the full list separately from the sample. Missing sizes are excluded. Git LFS sizes count the pointer. Use Refresh thumbnails after external edits.

**Native pixels and documents**. **Fit width** fills the pane horizontally. On supported rasters, choose **Native tile** and enter a zero-based column and row to compare a 1024 × 1024 region before downsampling. Hover coordinates are relative to the tile. Image details show its origin. The full image must still fit the decoder budget. Camera files use an embedded JPEG when available. PDF builds offer a strip of nearby page thumbnails. Markdown tasks are read-only. Find added and removed paragraphs in the properties below the document. In Apple string catalogs, select a language to compare its translations.

**Sprites and games**. Choose **Auto slice** for a sheet of equal-sized frames separated by transparent gutters. If cells are missing or uneven, enter the grid manually. In an Aseprite composite, **Layer visibility** applies overrides by layer number to both revisions. Restore saved visibility to remove the overrides. Simple orthogonal Tiled maps use a single local tileset image when supported.

**Models and materials**. Choose a UV set in **UV / materials**. Color UV islands in the layout view to inspect shared edges. **Compare views** offers a translucent overlay and, for smaller meshes, a heatmap of distances from triangle centers to the other surface. Choose a surface in an MTL preview to inspect individual texture channels. On Plane, the displacement map uses red for height. **Board layers** filters KiCad routes.

**Audio and subtitles**. Builds with `video-preview` decode a silent prefix of simple Ogg Theora streams and show intra pictures from standard-definition MPEG-2 elementary streams. Timing between MPEG pictures is approximate. WebM can show VP8 keyframes held until the next keyframe. Other VP8 frames and VP9 video are skipped. In audio builds, MIDI formats 0 and 1 play the first 4096 completed notes with neutral tones, tempo changes and a 60-second limit. Program changes, pedals and instrument samples are ignored. Audio builds preview the first 60 seconds of simple mono or stereo Ogg Opus files and unlaced WebM or MKV Opus tracks. Matroska audio plays independently of video. The audio preview ignores timestamp gaps and rejects block groups. Single-sample PCM16 FSB5 banks also support waveform inspection. Audio builds offer **Both** to start two streams together at half gain each. Seek and offset controls apply to individual playback. The loudness estimate covers the analyzed portion of 48 kHz mono or stereo audio. In supported video previews, open **Subtitles**, enter a relative SRT, VTT, ASS or SSA path, and select the Before or After track. The selected track follows the shared playback clock.

The maximum input limit is 32 MiB per side. A standard Git LFS pointer can use a verified object already in the default local LFS store, including shared objects in linked worktrees. No automatic LFS download is requested. For a missing object under the size limit, open **Preview → Download LFS object** and paste a trusted direct HTTPS link. Check the host and size before selecting **Download and verify**. The download uses curl, accepts no redirects, and verifies the object against its Git pointer. A cancelled or failed download can be retried with a fresh link. **Settings → Appearance → Asset previews → Performance and local files** clears the session cache. Git files remain unchanged. See [format coverage and limits](asset-preview-implementation.md) for partial readers and unsupported features.
