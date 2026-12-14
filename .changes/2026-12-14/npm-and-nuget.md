---
rs/reman-cli: major
rs/reman-core: major
rs/reman-pm-core: major
rs/reman-pm-npm: major
rs/reman-pm-pnpm: major
rs/reman-pm-dotnet: major
rs/reman-es-dotnet: major
rs/reman-typescript: major
rs/reman-dotnet: major
---

`release publish` uploads packages to npm and NuGet, with npm provenance in CI and duplicate skipping for NuGet;
`[languages.<language>] registry` selects another registry. After an upload failure, reman checks registry versions
again and uploads only packages still missing from the registry. `--packages <folder>` uploads prebuilt package files. A
.NET solution's projects are packages, and packages can inherit their version from a `Directory.Build.props` above them.
