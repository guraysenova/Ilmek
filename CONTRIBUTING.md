# Contributing to Ilmek

Bug reports, small fixes, documentation and tests are welcome. For a new feature, describe the user workflow and expected outcome before proposing more controls. Coding agents should also read [AGENTS.md](AGENTS.md).

## Run a development build

Install stable Rust with rustfmt, Git and the platform’s native build tools. See [the quick start](README.md) for desktop requirements. Use a temporary workspace with synthetic repositories. Ilmek remembers folders and may fetch, schedule jobs or run Git hooks according to the account’s settings.

```sh
cargo run --locked
```

## Test your change

Run a focused test while iterating, for example `cargo test --locked --release providers::tests`. Then run the standard checks.

```sh
cargo fmt --check
cargo test --locked --release
cargo build --locked --release
python3 scripts/test-site.py
git diff --check
```

Two integration tests need local sockets. The model test uses sample text. The provider fixture uses Python 3, OpenSSL and curl with a temporary certificate. No account or model key is needed. From a POSIX shell run

```sh
cargo test --locked --release assistant::tests::mock_model -- --ignored --exact
binary=$(cargo test --locked --release --no-run --message-format=json | python3 -c 'import json,sys; print(next(m["executable"] for m in map(json.loads,sys.stdin) if m.get("profile",{}).get("test") and m.get("executable") and m["target"]["name"]=="ilmek"))')
python3 scripts/test-provider-http.py "$binary"
```

On other shells, pass the test executable printed by `cargo test --locked --release --no-run` to the Python script. For changes to native behavior, check the relevant operating system and note any gaps. Cross-compiling checks a build but cannot verify tray behavior or desktop notifications.

On a Windows desktop, run `cargo run --locked --release --example tray-redraw` to check the hidden window event loop. The test window hides, reappears, hides again and exits. A timeout indicates that a tray command could stall while the window is hidden.

## Submit a change

- Keep the patch focused and include a regression test or reproduction steps. Explain any Git operations that can change the working tree, index or remote.
- Use synthetic data for screenshots and issue reports. Remove access tokens, personal paths and private remote URLs.
- Update [the user guide](docs/user-guide.md), [provider coverage](docs/providers.md) or [AI setup](docs/ai.md) when behavior changes. Update [the documentation index](llms.txt) when adding or moving a guide.
- Review the [pull request checklist](.github/pull_request_template.md). Include the commands you ran and the operating systems you checked.

Ilmek uses the [MIT License](LICENSE). Preserve third-party notices and identify any dependencies you introduce.

## Documentation and search metadata

Edit the README first when the primary workflow changes. Keep the short GitHub description and topics in [repository metadata](.github/repository.json) aligned with the live About panel. The JSON is a reference for maintainers. It does not change GitHub settings on its own.

To preview the optional static site, run `python3 scripts/build-site.py https://example.org/Ilmek/` and open `target/site/index.html`. Supply the actual public HTTPS base URL for deployment. The generator writes a canonical URL, social preview metadata, JSON-LD, a sitemap and two plain-text documentation indexes. It emits robots.txt only for a domain root. Site generation stays local and does not deploy anything.
