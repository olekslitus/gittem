---
type: fixed
scope: hub
---
The hub no longer takes tens of gigabytes of memory when a type checker finds thousands of things in a minified file: it kept the whole line, often hundreds of kilobytes, with each finding, and now keeps the part around it.
