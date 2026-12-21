# Local models, remote providers and MCP in Ilmek

## Draft a commit or review a diff

1. Open **Settings → AI & tools** and enable assistance. Choose a provider and enter its exact model ID. Both modes expect an OpenAI-compatible chat completions endpoint.
2. For a local server, use a loopback URL such as `http://127.0.0.1:11434/v1/chat/completions`. Start the model server separately. For a remote provider, enter its full HTTPS endpoint and supply a session key or set `ILMEK_AI_KEY` before launch. Keep secrets out of the URL and project files.
3. Stage changes and request a draft in **Changes**, or request a review in **Changes** or **History**. Inspect the model and editable excerpt before sending. Remove credentials and private material. Excerpts are limited to 24,000 characters, so a review may omit part of a large change.
4. Check the suggestion against the full diff. Applying a draft fills the editor. You still decide whether to commit and push.

The desktop app saves provider settings separately from the session key. The chosen server receives the submitted text. Check its data retention policy before sharing code. No model is bundled.

## Connect an MCP client

If you previously configured an MCP client, change its command path to the renamed executable. On macOS the installed path is `/Applications/Ilmek.app/Contents/MacOS/ilmek`.

The executable can run as a read-only Model Context Protocol server over standard input and output. It runs independently of the desktop AI setting. In a client that accepts an mcpServers configuration, replace both paths with absolute paths on your machine.

```json
{
  "mcpServers": {
    "ilmek": {
      "command": "/absolute/path/to/ilmek",
      "args": ["--mcp", "/absolute/path/to/repository"]
    }
  }
}
```

Add additional trusted repository roots as separate arguments. On macOS use the executable inside the app’s Contents/MacOS folder. On Windows use the .exe and escape backslashes in JSON.

| Tool | Arguments | Result |
| --- | --- | --- |
| `list_repositories` | `{}` | Names and numeric IDs for the supplied roots |
| `status` | `{"repository":0}` | Git porcelain v2 status and tracking information |
| `branches` | `{"repository":0}` | Local and remote branches |
| `history` | `{"repository":0}` | Latest 30 commits |
| `staged_diff` | `{"repository":0}` | Staged patch |
| `working_diff` | `{"repository":0}` | Unstaged patch for tracked files |

Call list_repositories first and substitute the returned ID. Each diff is limited to 65,536 characters. For example, after MCP initialization a client can request status with this JSON-RPC message.

```json
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"status","arguments":{"repository":0}}}
```

Only share repositories you trust. The client may forward filenames, commit messages and source code to its own model without a desktop confirmation. Treat repository content as untrusted input to the model. These tools cannot commit, push or run arbitrary shell commands.

[Return to Ilmek](../README.md)
