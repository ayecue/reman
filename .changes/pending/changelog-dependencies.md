---
rs/reman-core: major
rs/reman-cli: major
---

Changelogs list the changes of dependencies by title instead of copying their notes.

A project's section has only the notes of the change files that name it. The other changes are listed by title under `Dependencies`, each with the dependency it was made in. The first paragraph of a pending note is its title and has at most 100 characters: `reman check` and `reman release prepare` refuse a longer one, so move the details below a blank line.
