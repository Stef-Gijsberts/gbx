# gbx

gbx runs coding agents in disposable Guix containers and brings their work back as Git branches.

Install with `guix package -f guix.scm`. From a checkout, use `cargo run -p gbx --bin gbx -- ui`
for the browser UI, or build the workspace for the desktop window. Container launches require
a static `gbx-sandbox` helper, which the Guix package builds and installs.

Open a session from the sandbox page or run `gbx terminal SESSION` in your own terminal.
The **Open terminal** button starts a separate Alacritty window. Press Ctrl+] to detach without
stopping the session. Use **Refresh** to update the browser or desktop page.

The **Projects** and **Sandboxes** menus show how many published branches have new
commits ahead of their base. To merge a pushed branch, open its project and click
the **to merge** badge or **Review** beside the sandbox.
A single pending branch opens directly. Otherwise, select one under **Published branches**.
Inspect the diff. Expand **Merge branch**
below the file list and choose **Merge into project**.

To regenerate the packaged agent definitions, run `cargo run -p gbx --bin update-agents`.
Pass `-- --check` to print the registry versions without updating the definitions.

**SLOP ALERT.** I made gbx to scratch an itch. It was generated entirely with AI tools, including agents run through gbx itself. I did not read *any* of the code.

Also, this project **is not** endorsed by or affiliated with the Gnu Guix project in any way. In fact, **gbx contains proprietary software** like Claude Code. So please do NOT promote it or ask for help with this project on any official Guix communication channels.

[Licensed under the MIT License](LICENSE)
