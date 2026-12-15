---
rs/reman-dotnet: patch
rs/reman-es-dotnet: patch
---

Changes to `Directory.Build.props`, `Directory.Build.targets` or `Directory.Packages.props`, and to the files they
import, now count for each .NET package whose projects import them, in `reman check`, `reman impact` and tasks using
`--since`. `GetPathOfFileAbove` imports find the file they name rather than always `Directory.Build.props`.
