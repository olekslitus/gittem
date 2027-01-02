---
type: security
scope: team
---
Parse results of your code (names of symbols, signatures, doc comments) go to paired teammates only for the projects your hub has now, and not for a repository in `private_repos`. Before, a paired teammate's hub could also get those of a private repository, or of a project you had removed from the hub. `private_repos` now takes an address as git has it too (`git@github.com:acme/app.git`, `https://…`), in any letter case; such an entry used to have no effect. If you pair hubs, update the hub that shares. What a teammate's hub already fetched stays on that machine.
