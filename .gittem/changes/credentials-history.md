---
type: fixed
scope: credentials
---
Looking for pushed credentials takes little memory on branches with large histories: commits are read one at a time, each once whichever branches have it, and generated files of more than 2 MB of changes are left out.
