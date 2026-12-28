<p align="center">
  <img src="assets/ilmek-512.png" alt="Ilmek Graphite Flare icon" width="96" height="96">
</p>

<h1 align="center">Ilmek — a Git GUI for multiple repositories</h1>

<p align="center"><strong>Pull all your projects, push a selected few, and see what changed across your workspace.</strong></p>

<p align="center">
  <a href="https://github.com/guraysenova/Ilmek/actions/workflows/desktop-build.yml"><img src="https://github.com/guraysenova/Ilmek/actions/workflows/desktop-build.yml/badge.svg?branch=main" alt="Desktop builds"></a>
  <a href="https://github.com/guraysenova/Ilmek/releases/latest"><img src="https://img.shields.io/github/v/release/guraysenova/Ilmek?label=latest%20release" alt="Latest release"></a>
  <a href="https://github.com/guraysenova/Ilmek/releases"><img src="https://img.shields.io/github/downloads/guraysenova/Ilmek/total?label=downloads" alt="Release downloads"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/guraysenova/Ilmek" alt="License"></a>
</p>

Ilmek is an open-source desktop Git client for macOS, Windows and Linux, built with Rust and egui. Point it at a folder and it finds the Git repositories inside. See the current branch, changed files and incoming and outgoing commits for each project in one view.

[Download the latest release](https://github.com/guraysenova/Ilmek/releases/latest) · [Changelog](CHANGELOG.md) · [Get started](#get-started) · [Strengths](#where-ilmek-helps) · [Limitations](#current-limitations) · [User guide](docs/user-guide.md) · [Contribute](CONTRIBUTING.md)

![Ilmek workspace with the shared toolbar, three sidebar categories and three of ten sample repositories checked for a batch action](docs/images/workspace.png)

## New in v0.1.6

- **Create a release from Ilmek.** Open Releases → + Create release to review version edits, write release notes, and push the branch and annotated tag together. Choose tag-only mode for projects that manage versions separately.
- **Retry interrupted builds.** Monitor release builds and retry a cancelled run without pushing another tag. GitHub also supports retrying just the failed jobs. Hosted features vary by provider.
- **Find Pull and Push beside Fetch all.** Both buttons now have wider click targets and visible labels. Push still opens a review for the repositories shown. One menu now opens the additional GitHub release commands.
- **Repair Linux launcher icons.** In Settings → Tray & startup, install or refresh the application launcher for your account. AppImage shortcuts point to the original executable and a persistent icon. Linux packages include eight PNG sizes.

<details>
<summary>See all six built-in themes in Appearance</summary>

![Appearance settings with Plum selected, six palette previews and controls to customize, import or export a theme](docs/images/appearance.png)

</details>

See the [full changelog](CHANGELOG.md) for upgrade notes and earlier releases. All screenshots use sample data.

## Where Ilmek helps

Imagine a product split across a web app, an API, a mobile client and several shared packages. On Monday morning you need all of them up to date. By Friday, only the API and two packages are ready to push.

| What you want to do | How to do it in Ilmek |
| --- | --- |
| Start the day up to date | Startup fetches saved repositories. **Fetch all** repeats the fetch without rescanning. **All shown → Pull all** fast-forwards the visible repositories. |
| Work on one part of a product | Create a category such as Backend or Mobile. Use the sidebar settings cog to manage [members, scan folders, ignored paths and commit defaults](docs/user-guide.md#categories). |
| Ship changes from a few repositories | Check the rows and use **Push checked**. Ilmek remembers selections between sessions. Hidden rows are excluded from list actions. |
| Find work you missed | Filter by local changes, incoming commits, outgoing commits or conflicts. Click a tray count to open the matching list. |
| Keep working without opening a window | Fetch, pull or push the entire workspace or a category from the system tray. A notification summarizes the results. |
| Repeat routine maintenance | Save a workflow, schedule eligible actions and run independent repositories in parallel. Linked worktrees share a queue. |

> [!IMPORTANT]
> **Push all can create commits.** Ilmek pushes existing outgoing commits first and leaves local edits alone in those repositories. When there are no outgoing commits and a default title is configured, it can stage all changes, including new non-ignored files, commit and push. Review the dashboard preview first. Tray pushes run immediately and ignore dashboard filters.

## Review one repository

In **Changes**, compare the working tree with the index or the index with the last commit. Select a line in the gutter, Shift-click a range or stage a whole file. **Commit** uses only staged changes. **Pull** fast-forwards without rebasing or automatically stashing your work.

![Changes showing two staged files, three working-tree changes and selectable lines in a split diff](docs/images/changes.png)

<details>
<summary>Compare a sprite in Changes with Pixel perfect enabled</summary>

![Changes comparing a mint sprite in the index with an orange working copy](docs/images/sprite.png)

</details>

In **Sync**, choose **Fetch** to refresh the comparison. Here, four incoming commits and two local commits have diverged. Review both sides before merging or rebasing.

![Sync showing four incoming commits and two outgoing commits on diverged branches](docs/images/sync.png)

In **Branches**, select a branch to see what a merge would bring into your current checkout. Review the commits and file summary before choosing a strategy.

![Branches comparing four incoming commits from feature/search with main before a merge](docs/images/branches.png)

In **History**, search commit messages or filter the graph by author, date or branch. Select a commit and a changed file to compare text or sprites with the parent revision. **Expand preview** gives the comparison more room.

Select a supported asset in **Changes** or **History** to open its viewer inline. Use **Patch** for the text diff, **Hex** for bytes and **Asset gallery** for thumbnails. **Revisions** can follow file renames. Adjust HDR exposure, step through supported skeletal clips, inspect changed JSON branches, browse ZIP members, or compare sampled spreadsheet and SQLite rows without opening an external application. For PDF rendering and audio output, build with `cargo build --locked --release --features pdf-preview,audio-output` (Linux requires ALSA development headers). Optional features include `studio-preview` for FreeCAD, 3DS, Unity packages, FITS, PFM and filled mesh thumbnails, `laz-preview` for sampled LASzip point clouds and `video-preview` for Theora and MPEG-2 intra pictures. See the [asset support table and limitations](docs/asset-preview-implementation.md).

![History comparing two versions of a transparent sprite beside the commit graph](docs/images/history.png)

### Create a release

Open **Releases → + Create release** in a repository to preview version edits, write release notes, and push a branch and annotated tag together. Follow builds, retry a cancelled run, and review the draft before publishing. See the [release guide](docs/user-guide.md#create-a-release) and [provider support](docs/providers.md#release-and-build-support).

![Release workspace with changelog editing and a side-by-side preview](docs/images/release-workspace.png)

## Current limitations

- **Batch operations are independent.** If one push fails, earlier successful pushes remain on their remotes. Check the result for each repository before retrying.
- **Pull All only fast-forwards.** Diverged branches need individual attention. Fetch first when you need current ahead and behind counts.
- **Hosting features vary.** Review lists show the first page of results. Open the provider link for comments, approvals and remote merges. Generic Git servers need a list of clone URLs.
- **Git and API credentials are separate.** Profile tokens last for the session. Git uses your configured credential helper, the GitHub CLI fallback for github.com HTTPS, or SSH keys.
- **Background jobs need Ilmek running.** Closing to the tray keeps it available. Linux tray support depends on the desktop environment.
- **Early release.** Provider tests use fixtures and a local HTTPS server. Live enterprise configurations and native Windows and Linux desktop behavior need more testing. The local macOS package is ad hoc signed.

## Get started

[GitHub Releases](https://github.com/guraysenova/Ilmek/releases) lists published builds for Windows x64 (MSI, ZIP or EXE), macOS (universal DMG or ZIP) and Linux x64 (AppImage, DEB, RPM or tar.gz). Each platform needs Git installed.

Install Git, a current stable Rust toolchain and native build tools. Linux needs a graphical session with OpenGL and a file chooser portal. Build from source with

```sh
git clone https://github.com/guraysenova/Ilmek.git
cd Ilmek
cargo run --locked --release
```

1. Choose **Folders → Add folders** in the top bar or drop a trusted parent folder onto the repository list. Drop it onto a sidebar category to group the repositories found inside. Git commands may invoke hooks or credential helpers.
2. Use **Scan** to discover repositories and fetch tracking information in the current view. **Fetch all** checks saved repositories without scanning. Ilmek remembers the list across restarts.
3. Check a few repositories or make a category. Confirm the displayed count before your first batch action.

No hosting account is required to work with local repositories. Configure Git credentials and upstream branches before syncing. Provider browsing, update checks and optional model requests use curl. The GitHub CLI enables device sign-in and advanced GitHub operations.

## Hosting accounts and self-hosted Git servers

**Using a custom Git server?** If you already have a local clone, add its parent folder and refresh. To browse several repositories, open **Hosting → Accounts → Add account → Generic Git**, name the collection and paste one clone URL per line.

```text
ssh://git@git.example.org:2222/team/api.git
https://git.example.org/team/web.git
```

Choose **Save & browse**. Ilmek uses your SSH setup or Git credential helper for cloning, fetching, pulling and pushing. Keep passwords and tokens out of the URLs. Generic Git uses your list for discovery and has no pull request or issue browser.

Connect multiple accounts in **Hosting → Accounts**. Browse GitHub, GitHub Enterprise, GitLab, Bitbucket Cloud, Bitbucket Data Center, Azure DevOps, Gitea, Forgejo and Codeberg. Filter by clone status, assign existing copies to categories and remember destinations per account and namespace.

<details>
<summary>See the repository browser</summary>

![The northstar GitLab group with nine local repositories and two more selected for cloning](docs/images/providers.png)

</details>

[Provider setup and feature coverage](docs/providers.md) · [Branches, categories, shortcuts and automation](docs/user-guide.md)

## Optional AI and MCP tools

AI assistance is off by default. Connect a local or remote model to draft a commit message or review a diff. Inspect the excerpt before sending it. Ilmek also provides a read-only Model Context Protocol server for explicitly selected repositories.

[Configure AI and MCP](docs/ai.md) · [Machine-readable documentation index](llms.txt)

## Contributing

**We’re looking for UI/UX contributors.** Can you tell at a glance which repositories **Push checked** will affect? Can you review a diff comfortably in a narrow window? Try a task in your preferred theme and [open an issue](https://github.com/guraysenova/Ilmek/issues) with a sketch, an annotated screenshot using sample data, or a short account of where you got stuck. Design feedback is welcome even if you don’t write Rust.

Reports from real multi-repository workflows are especially useful. Include your operating system, Git version, steps to reproduce and what you expected. Remove private paths, tokens and remote URLs.

[Open an issue](https://github.com/guraysenova/Ilmek/issues) · [Contributor guide](CONTRIBUTING.md) · [Coding agent instructions](AGENTS.md) · [Desktop build workflow](.github/workflows/desktop-build.yml)

## License

Ilmek is available under the [MIT License](LICENSE). See the [additional viewer notices](VIEWER-NOTICES.md). The vendored eframe code retains its [Apache 2.0 license](vendor/eframe/LICENSE-APACHE) and [local change notes](vendor/eframe/LOCAL-CHANGES.md).

## Why Ilmek?

In Turkish, *ilmek* is a loop of yarn, the stitch you make when knitting. A single thread connects the stitches, but you can still pick out each one. That’s how we want a workspace to feel. You can see how your projects fit together and still choose exactly which repositories to pull or push.

The Graphite Flare desktop icon connects two Git nodes with a single loop. Inside Ilmek, the loop follows your theme’s text color. The tray uses a monochrome version. [Themeable mark](assets/loop.svg) · [Vector icon](assets/ilmek.svg) · [High-resolution PNG](assets/ilmek-512.png)
