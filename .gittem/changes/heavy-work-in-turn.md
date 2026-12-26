---
type: added
scope: machines
---

Heavy work takes turns. `gm run --heavy cpu|memory` waits until it's a build's or test suite's turn on the machine, and says what it waits for and about how long. One queue per machine is shared by all agents and projects. A project can list its heavy commands under `[heavy]`, and `heavy_at_once` sets how many run at once.
