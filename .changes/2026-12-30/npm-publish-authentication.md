---
rs/reman-pm-npm: patch
---

Publishing to npm uses only the authentication that reman sends.

The fallback that chose between a token and the CI's identity from the environment is removed. Only `reman-package-manager` 1.0 needed it.
