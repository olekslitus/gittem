---
type: fixed
scope: cli
---
The install script checks that the new `gm` runs before it replaces the one you have. On Linux with musl (Alpine) or a glibc older than 2.34 it used to install one that can't start. There, and on systems without a release build, it points to the steps for building from source; the `cargo install --git` command it used to name can't work.
