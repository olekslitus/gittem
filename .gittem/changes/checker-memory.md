---
type: fixed
scope: checks
---
Type checkers stay within their memory. gittem remembers what each checker takes, reserves room only for those the changed files need, and no longer keeps checkers loaded that would push each other out. A check you ask for waits up to 30 seconds for room, then says it wasn't done. `check_changes` no longer reports "0 errors" from an older check in that case. .NET checks leave no build servers running that nobody stops. `gm resources memory` and the memory card show what checkers use and how often one was stopped for memory.
