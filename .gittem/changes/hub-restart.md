---
type: added
scope: hub
---
`gm hub restart` starts the hub anew after an update of gm without a gap: its ports stay open, requests that arrive meanwhile wait a moment instead of failing, and waits go on. On macOS, a hub installed with `gm hub install` closes them for a moment. A hub that takes more than eight times its memory allowance (at least 4 GB) starts anew the same way, before the system ends it. Agents' tools also ask again for some seconds when a hub that had answered is gone.
