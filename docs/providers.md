# Git hosting accounts and self-hosted servers

Open **Hosting → Sign-in & accounts → + Add account**. Choose the host in the provider sidebar (or the dropdown in a narrow window), give the profile a unique name such as Work or Personal, and complete the fields for that host. Use **Save & browse** to load repositories. Select a profile to inspect its details. The list moves above the controls in narrow windows. **Active** marks the current browsing profile regardless of lock status. Choose **Browse** to switch profiles.

If the GitHub browser reports that `gh` is missing, install [GitHub CLI](https://cli.github.com/) and use **Hosting → Sign-in & accounts → GitHub CLI → Browser sign-in**, or select a saved GitHub account. Local folder scans only require Git.

For a custom installation, set `ILMEK_GH_PATH` to the absolute path of the executable, for example `D:\Tools\GitHub CLI\gh.exe`, and restart Ilmek. Windows checks that path, your home directory’s `.local/bin`, directories on PATH, then Program Files. GitHub Desktop alone doesn't supply the required CLI.

Select **GitHub CLI → Check accounts** and expand **Connection details** to see the GitHub CLI executable, configuration directory and saved github.com account status. It checks stored sign-ins independently of token environment variables. If the terminal and Ilmek disagree, compare the executable and configuration directory, including any `ILMEK_GH_PATH` or `GH_CONFIG_DIR` override. If `gh auth status --hostname github.com` reports no accounts, complete **Browser sign-in** and wait for confirmation before checking again. Signing into github.com in a browser alone does not sign in the CLI.

![Hosting accounts with an example self-hosted GitLab profile and a generic Git collection](images/accounts.png)

## Connection options

| Provider | Profile scope and authentication | Reviews |
| --- | --- | --- |
| GitHub | Personal access token or existing GitHub CLI sign-in | Pull requests and issues |
| GitHub Enterprise | HTTPS server root and personal access token. Enterprise Server uses the v3 API. A dedicated ghe.com hostname uses its API subdomain. | Pull requests and issues |
| GitLab | GitLab.com or a self-managed HTTPS root and personal access token. Lists [membership projects](https://docs.gitlab.com/api/projects/) and nested groups. | Merge requests and issues |
| Bitbucket Cloud | One [workspace](https://developer.atlassian.com/cloud/bitbucket/rest/api-group-workspaces/) slug, Atlassian account email and Bitbucket API token per profile | Pull requests and issues where the tracker endpoint is available |
| Bitbucket Data Center | HTTPS server root including any context path, and a personal access token | Pull requests. External issue trackers are separate. |
| Azure DevOps | Organization or collection URL such as `https://dev.azure.com/my-org` and a personal access token. The adapter uses [Git repositories](https://learn.microsoft.com/en-us/rest/api/azure/devops/git/repositories/list?view=azure-devops-rest-7.1) and [work item queries](https://learn.microsoft.com/en-us/rest/api/azure/devops/wit/wiql/query-by-wiql?view=azure-devops-rest-7.1) from REST API 7.1. | Pull requests and project-wide work items |
| Gitea, Forgejo | HTTPS server root and access token. See [Gitea repositories](https://docs.gitea.com/api/1.27/operations/user-current-list-repos/) and [Forgejo authentication](https://forgejo.org/docs/latest/user/api/usage/). | Pull requests and issues |
| Codeberg | Access token for codeberg.org | Pull requests and issues |
| Generic Git | One credential-free HTTPS or SSH clone URL per line, with unique repository paths | Local Git functions only |

For self-hosted instances, enter the site root including the port or installation path, without an API suffix. Use HTTPS with a certificate trusted by curl. The client does not follow HTTP redirects with credentials. Use the final server URL directly. Allow read access to the repositories and review data you want to see. Some hosts require separate work item or issue permissions.

## Browse and clone

Use **Hosting → Browse & clone** to switch profiles. The second dropdown groups the account’s repositories by owner, project or namespace. An organization with no visible repositories may be absent. For Bitbucket Cloud or Azure DevOps, add a separate profile for each workspace or organization.

![Repository filters with a GitLab group selected](images/providers.png)

Click the destination beside **Clone into** to choose a folder per profile and namespace. The bottom bar shows visible selections. **Clone selected** opens a preview for missing repositories, while **Categories** applies to selected local copies. Hidden selections are excluded. **Clear** clears all checks. Select **Cloned** to open local copies or assign several to a category. **Not cloned** shows projects without a matching remote in known locations. The dashboard prefers origin when a repository has several remotes. Custom SSH aliases can prevent matching.

For a new clone, inspect the suggested URL and directory. Profiles use HTTPS by default. **Prefer SSH** uses the host’s SSH address when it matches the repository. Otherwise the browser displays the HTTPS address. For custom SSH aliases, use **Clone / New** or a generic Git collection.

## Review work

Choose **Reviews** on a browser row. In a local repository, **Hosting** opens reviews directly for saved provider accounts. With the GitHub CLI profile, choose **Hosting → Reviews**. For a local repository, choose an account matching origin. Switch between pull requests and issues, then expand a title to see the available status, author, branches and description. Use the link to comment, approve or merge on the host. Lists show the first page of results. GitHub CLI’s Workflow runs, Releases and other GitHub commands remain available with the CLI profile.

## Account and credential boundaries

- Profile names, server URLs, workspace names, email and generic repository lists are saved with settings. Review this metadata before sharing a settings export.
- Entered API tokens stay in memory for the session. Use the account menu to lock, edit or remove a profile. Closing to the tray keeps the session running. Quit to end it.
- The API token is used for discovery and review requests. Git uses the system credential helper or SSH configuration for clone, fetch, pull and push. Switching the browser profile leaves existing remotes and Git identities unchanged.
- If a repository is visible but Git cannot clone it, check your Git credential helper or SSH key for the displayed host. For two accounts on the same service, use separate SSH aliases or a credential helper configured to distinguish the accounts.

[User guide](user-guide.md) · [Project overview](../README.md)

## Release and build support

[Create a release](user-guide.md#create-a-release) works with any Git checkout. Select the account that matches the origin for hosted features. Git push authentication is independent of the API account. The workspace uses the current branch and a single matching fetch and push URL for origin. No token is stored with release state.

| Provider | Hosted releases | Monitoring and retry |
| --- | --- | --- |
| GitHub and GitHub Enterprise | Create drafts, update or publish a draft, publish a new release, review assets | Actions runs, retry an entire run or retry failed jobs |
| GitLab | Create a release directly for a pushed tag | Pipelines and retry of failed or cancelled jobs |
| Gitea, Forgejo and Codeberg | Draft and published releases when supported by the server | Actions listing and rerun on servers exposing those endpoints |
| Azure DevOps | Git tags | Azure builds, queue the definition again at the original branch and revision |
| Bitbucket Cloud | Git tags | Pipelines, start another build for the original target |
| Bitbucket Data Center | Git tags | Linked build status for the commit, retry through the connected CI system |
| Generic Git or local-only | Git tags | Use the external CI system if one is configured |

Ilmek reads recent runs and releases. Older builds, external CI, workflows without a matching ref, and inaccessible or disabled APIs may be absent. Azure and Bitbucket replacement runs do not replay private variables or interactive parameters. Check the original provider for customized runs. CI permissions and release write permissions are required separately. A rerun can deploy code or trigger other automation.
