# MapGyver 2

MapGyver is a desktop application for video mapping and live media composition. The product lives in [apps/mapgyver](apps/mapgyver/README.md). The runtime, desktop hosts, and shared UI live in [Golden Core](https://github.com/Golden-Geek/GoldenCore), pinned at `golden/`.

```sh
git clone --recurse-submodules https://github.com/Golden-Geek/MapGyver2.git
cd MapGyver2
npm ci
npm run check
npm run build
```

For an existing checkout, run `git submodule update --init --recursive`. Use the pinned Rust and JavaScript versions in [toolchain setup](tools/bootstrap/README.md), and the platform SDK instructions in [the FFmpeg guide](tools/mapgyver/ffmpeg/README.md). On Windows, `npm run run:mapgyver` prepares the SDK before launching the app. The desktop and headless commands are listed in the product README.

Continue product work from the [current status](docs/progress/mapgyver-status.md), which links to the active plans and earlier implementation records. Historical MapGyver 2 prereleases through `1.0.0b4` are linked from the [original Chataigne2 release page](https://github.com/Golden-Geek/Chataigne2/releases).

## Extensions

[Previs](https://github.com/Golden-Geek/Previs), [Slime](https://github.com/Golden-Geek/Slime), and [Point Cloud](https://github.com/Golden-Geek/PointCloud) each have their own repository with source, installable archives, and build instructions. MapGyver pins their revisions under `extensions/` for integration and qualification. Commit package changes in the extension repository before updating its pin here.

## MCP authoring

Run `npm ci --prefix golden/tools/mcp` from this checkout, then start MapGyver normally or in headless mode. Configure your MCP client to launch the following stdio server. Replace the example path with the absolute path to your checkout.

```json
{
  "mcpServers": {
    "mapgyver": {
      "command": "node",
      "args": ["/absolute/path/to/MapGyver2/tools/mapgyver/mcp.mjs"]
    }
  }
}
```

The server connects to the active project at `http://127.0.0.1:7011`. Set `GOLDEN_HOST_URL` in the server environment if MapGyver uses a different bind address. Call `mapgyver_create_media` with `{"media_kind":"Matrix","label":"Stage"}`, then pass the returned `reference.media` UUID to `mapgyver_inspect_matrix`. Use `mapgyver_list_media` to find existing media. Golden's node, parameter and history tools are available in the same session.

Run `node apps/mapgyver/tests/headless/mcp.mjs` to exercise both servers against an isolated MapGyver process. Set `MAPGYVER_TEST_BINARY` to select a built executable outside `target/debug`.
