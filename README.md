# Astraio Client

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

<img src="assets/astra-bg.png" alt="Astraio logo" width="300">

Astraio is an open-source desktop API client built with Rust and Iced for macOS, Linux, and Windows. Work with HTTP, GraphQL, and WebSocket APIs from the desktop or run HTTP requests and collections from the terminal.

[Documentation](https://astraio.vercel.app/docs) · [GitHub](https://github.com/vant3x/astraio-client) · [Downloads](https://github.com/vant3x/astraio-client/releases) · [Issues](https://github.com/vant3x/astraio-client/issues)

## Features

- Build HTTP requests with authentication, variables, scripts, and configurable network settings. Inspect streamed responses and save bodies to disk.
- Organize requests in nested collections, run them in sequence, and import cURL, Postman, HAR, or OpenAPI data.
- Send GraphQL queries and subscriptions, exchange WebSocket messages, and serve local mock endpoints.
- Run and transfer HTTP collections from the CLI using the desktop database.
- Use optional AI assistance for request drafts, response explanations, scripts, and mock data. Choose what request context to share with your provider.

## Build from source

Install stable Rust. On Debian or Ubuntu, see [CONTRIBUTING.md](CONTRIBUTING.md) for native dependencies.

```sh
git clone https://github.com/vant3x/astraio-client.git
cd astraio-client
cargo run --locked --release
```

For SSH, use `git clone git@github.com:vant3x/astraio-client.git`.

For the CLI, pass arguments to the same executable.

```sh
cargo run --locked --release -- --help
cargo run --locked --release -- quick https://example.com
```

The [CLI guide](https://astraio.vercel.app/docs/usage/cli) covers saved requests, collection runs, and CI output.

## Release status

See [CHANGELOG.md](CHANGELOG.md#v070) for changes in **v0.7.0** and [GitHub Releases](https://github.com/vant3x/astraio-client/releases) for published builds.

## Contributing and license

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup and checks. Astraio Client is released under the [MIT License](LICENSE).
