# Ilmek changelog

## [0.1.6](https://github.com/guraysenova/Ilmek/releases/tag/v0.1.6) — 2026-12-25

- **Create a release from Ilmek.** Open Releases → + Create release to review version edits, write release notes, and push the branch and annotated tag together. Choose tag-only mode for projects that manage versions separately.
- **Retry interrupted builds.** Monitor release builds and retry a cancelled run without pushing another tag. GitHub also supports retrying just the failed jobs. Hosted features vary by provider.
- **Find Pull and Push beside Fetch all.** Both buttons now have wider click targets and visible labels. Push still opens a review for the repositories shown. One menu now opens the additional GitHub release commands.
- **Repair Linux launcher icons.** In Settings → Tray & startup, install or refresh the application launcher for your account. AppImage shortcuts point to the original executable and a persistent icon. Linux packages include eight PNG sizes.

## [0.1.5](https://github.com/guraysenova/Ilmek/releases/tag/v0.1.5) — 2026-12-24

- **Inspect sprites in Changes and History.** Turn on **Pixel perfect** next to the zoom slider to keep edges sharp. The setting follows you between previews until you close Ilmek.
- **Review past commits.** Select a commit in the graph, filter its files and expand a text or image comparison. The repository sidebar folds into a menu in narrow windows.
- **Manage categories.** Scan folders directly into a category, choose which blocked repositories to trust and review the selection before confirming.
- **Customize shortcuts.** Open Settings to rebind keys or review Activity. Account setup, cloning and workflow runs have updated layouts.
- **Recognize Ilmek across themes.** The loop follows the theme in the app and on the website. Desktop packages use the new full-color icon.

## [0.1.4](https://github.com/guraysenova/Ilmek/releases/tag/v0.1.4) — 2026-12-23

### Workspace and categories

- Manage folders and ignored paths in the same top bar for the workspace and each category. Category scans discover and fetch only within the linked folders. Ignoring a path in a category also excludes it from that category’s tray actions.
- **Fetch all** checks saved members, including manually added repositories. Search and status filters narrow the targets for **↓ Pull** and **↑ Commit & Push**. Checked actions remain separate.
- Search and commit defaults moved to the top right. Open **Menu** for settings, hosting, recent repositories and application commands.

### Appearance

- Added Midnight, Forest, Plum and Sand alongside Dark and Light. Customize a palette with a live sample and contrast checks. Import and export Ilmek themes or import compatible VS Code color-theme JSON.

### GitHub authentication

- GitHub HTTPS commands can fall back to GitHub CLI after existing credential helpers. Ilmek also checks standard Windows installation directories and supports an explicit executable path through `ILMEK_GH_PATH`.

**Upgrading:** Existing workspace folders, category memberships, light or dark preference and layout selection overrides are retained. Review **All repositories → Folders** if an older version added a category folder to the workspace. Unlinking a workspace folder now leaves category links intact.

[Compare v0.1.3 with v0.1.4](https://github.com/guraysenova/Ilmek/compare/v0.1.3...v0.1.4)

## [0.1.3](https://github.com/guraysenova/Ilmek/releases/tag/v0.1.3) — 2026-12-22

Drop trusted folders onto a category to keep related repositories together. Open a repository to pull or push from Changes, compare incoming and outgoing commits in Sync, and see which Git operation still needs attention in Conflicts.

### Workspace and categories

- Drop one or more folders on the repository list to discover nested repositories. Use **All repositories** for an uncategorized import. With a category selected, dropped folders link to that category.
- Drop a folder directly on a sidebar category or use **Folders → Add folders to category**. A category can follow several folders, and a repository can belong to multiple categories.
- Use **Folders → Rescan folders** to discover new checkouts and fetch updates. Startup still fetches known paths without walking the directory tree.
- Removing a member from a linked category now survives rescans and restarts. Add the repository back explicitly to restore membership. Unlinking a folder keeps current members and leaves files on disk.
- The sidebar, category editor and tray now count available repositories consistently. The tray refreshes during membership edits. Search results and hidden checks retain their own counts.
- **Selection** groups check, clear and invert. Checked-only actions appear when a visible repository is checked. Repository menus separate opening and copying from removal, ignoring and deletion.

### Changes and code review

- **Pull**, **Push** and **Reload** stay in the Changes header, including on a clean working tree. Pull only fast-forwards and never automatically stashes edits. Push sends existing commits. Reload checks local files without fetching.
- Empty file groups stay hidden. A clean worktree shows branch-specific guidance, including when local and upstream commits have diverged.
- File rows keep their action buttons aligned even with long paths and many staged files. Added and removed lines have drawn plus and minus markers. Selected lines have checkmarks. Shift-click still selects a range.
- A bundled fallback font supplies arrows and menu indicators that previously appeared as empty boxes.

### History, branches and synchronization

- Larger tabs highlight the active view. Stashes and less common tools live under **More**. **Ctrl/Cmd+K** still opens action search.
- History keeps message search visible and groups author, date and branch filters. Clear filters to restore all refs, load older commits in batches of 300, or use **Commit actions** to copy a SHA or fill in a revision.
- Branches shows local and remote counts, the current branch’s latest commit and tracking details. Empty branch lists, failed loads and searches with no matches have separate guidance.
- Sync shows source and destination branches, counts and up to eight recent commits in each direction. Narrow windows stack the lists. **Fetch** updates tracking data, while **Reload** reads local state.
- Clean branches with changes in one direction offer a reviewed fast-forward pull or push. Diverged branches, stale tracking data, missing upstreams and detached HEAD have distinct explanations.
- Conflicts lists readable file states, distinguishes filtered results from resolved files, and identifies pending merges, rebases and cherry-picks. After resolving files, review staged changes before continuing the operation.

### Hosting and settings

- Hosting and More keep their menu names while browsing. Saved provider accounts open reviews directly. GitHub CLI cards put details and item-specific actions behind the title.
- Loading, failed requests, empty lists and filtered results have separate messages. A failed repository request no longer hides successful GitHub results from other repositories.
- Settings search matches multiple words. **AI & tools**, **Updates** and **Import & export** remain separate pages. Scan exclusions, performance options, scheduled pull targets and layout presets expand on demand.
- The status-check interval now lives in **Sync & notifications**. Scheduled pulls show whether they are off, paused or enabled. **Manage** contains Activity, Workflows, Keyboard shortcuts and Quit.
- On macOS, the tray menu adjusts its activation behavior when another application fills the display. A manual test example is included for menu visibility and focus restoration.

### Upgrading and packages

Existing settings load without migration steps. Older categories start with no linked folders. To opt in, open a category and add a trusted folder. Existing checked repositories and manual memberships are preserved.

Install Git before launching. Downloads include Windows x64 (MSI, ZIP, EXE), universal macOS (DMG, ZIP) and Linux x64 (AppImage, DEB, RPM, tar.gz). Use the attached SHA256SUMS to verify downloads. Windows binaries are unsigned. The macOS application is ad hoc signed and not notarized.

[Compare v0.1.2 with v0.1.3](https://github.com/guraysenova/Ilmek/compare/v0.1.2...v0.1.3)

## [0.1.2](https://github.com/guraysenova/Ilmek/releases/tag/v0.1.2) — 2026-12-22

- Restore saved repositories immediately and fetch them in the background at startup.
- Separate fetching known repositories from discovering new ones. Show unavailable checkouts with a reason and a way to forget the saved path.
- When upgrading from an older workspace, run a folder rescan once to discover paths that previous versions did not save.

## [0.1.1](https://github.com/guraysenova/Ilmek/releases/tag/v0.1.1) — 2026-12-21

- Added temporary removal, persistent folder exclusions and a preview before moving local repositories to the system trash.
- Report discovery progress and show shallow repositories while scanning deeper directories.
- Fixed hidden-window redraws for Windows tray commands and added an explicit Quit action.

## [0.1.0](https://github.com/guraysenova/Ilmek/releases/tag/v0.1.0) — 2026-12-21

- First packaged desktop release for Windows, macOS and Linux.
- Introduced the multi-repository workspace, checked batch operations, Git workbench, hosting integrations, workflows and optional AI assistance.
- Added repository search across names, paths and branches, with all search terms required in any order.
