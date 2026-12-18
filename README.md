# gbx

gbx runs coding agents in disposable Guix containers and brings their work back as Git branches.

Install with `guix package -f guix.scm`. The `gbx` package bundles
`gbx-core` (the CLI, daemon, and browser UI), `gbx-window` (the desktop
window), and the static `gbx-sandbox` helper. Use `gbx-core` on its own
if you launch the interface with `gbx ui`.

From a checkout, `guix shell -m manifest.scm` loads the development
environment. Use `cargo run -p gbx --bin gbx -- ui` for the browser UI
or build the workspace for the desktop window. Set `GBX_SANDBOX_HELPER`
to the static Guix-built helper for container launches from a checkout.

```sh
export GBX_SANDBOX_HELPER="$(guix build -L "$PWD/.guix/modules" -e '(@ (gbx-package) gbx-sandbox)')/bin/gbx-sandbox"
```

The integration tests can use a locally built helper. Run
`cargo build -p gbx-sandbox` before `cargo test --workspace`, or set
`GBX_SANDBOX_HELPER` to the helper you want to test.

On a project card, **Launch Codex** starts a sandbox with an automatic name and base
branch and networking enabled. Select the project name to customize the launch.
**Add issue** focuses the description so you can type and choose **Queue issue**.
Pause or resume the queue beside its heading on the project page.

Open a session from the sandbox page or run `gbx terminal SESSION` in your own terminal.
The **Open terminal** button starts a separate Alacritty window. Press Ctrl+] to detach without
stopping the session. Use **Refresh** to update the browser or desktop page.

Hover over a project or sandbox and choose **⋯** for its actions. In the desktop window
you can also right-click its name to copy the project path or sandbox name,
or open the repository folder. **Pause queue** keeps new issues from starting
while running agents finish. Before confirming removal, check the links to
any unmerged branches and publish work you want to keep.

In the desktop window, use **Ctrl+Shift+N** to create a sandbox or **Ctrl+Shift+I**
to add an issue in the current project. With a sandbox selected, **Ctrl+Shift+T**
shows its terminal sessions and **Ctrl+Shift+R** opens review.

The **Projects** and **Sandboxes** menus show how many published branches have new
commits ahead of their base. Click the project’s **to merge** badge to open review directly when only one
sandbox has pending work. If several do, choose a badge beside a sandbox.
A single pending branch opens directly. Otherwise, select one under **Published branches**.
Inspect the diff, then choose **Merge into project** from the bar above it.

To regenerate the packaged agent definitions, run `cargo run -p gbx --bin update-agents`.
Pass `-- --check` to print the registry versions without updating the definitions.

For architectural changes, consult the [architecture decision log](docs/adr/README.md).

**SLOP ALERT.** I made gbx to scratch an itch. It was generated entirely with AI tools, including agents run through gbx itself. I did not read *any* of the code.

Also, this project **is not** endorsed by or affiliated with the Gnu Guix project in any way. In fact, **gbx contains proprietary software** like Claude Code. So please do NOT promote it or ask for help with this project on any official Guix communication channels.

[Licensed under the MIT License](LICENSE)
