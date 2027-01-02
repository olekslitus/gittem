---
type: fixed
scope: desktop
---
The desktop app works when it is opened from Finder or a launcher: the hub it starts gets the `PATH` of your login shell, so it finds Homebrew, nvm and mise tools and your agents. The first start explains what it needs instead of opening a bare folder dialog, a folder that is no git repository is questioned, and missing git is named with the command that installs it.
