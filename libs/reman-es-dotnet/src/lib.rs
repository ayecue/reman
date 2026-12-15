mod folder_property_resolver;
mod import_chain;
mod ms_build_file;
mod package_folder;
mod solution;

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
pub use ms_build_file::MsBuildFile;
pub use package_folder::PackageFolder;
use reman_es_core::{
    DefaultTaskTable, Ecosystem, FIRST_VERSION, FileEditor, Package, PathExt, VersionChange,
    VersionScheme,
};
pub use solution::Solution;

const VERSION_ELEMENTS: [&str; 4] = [
    "Version",
    "AssemblyVersion",
    "FileVersion",
    "InformationalVersion",
];

pub struct Dotnet;

impl Ecosystem for Dotnet {
    fn name(&self) -> &str {
        "dotnet"
    }

    fn prefix(&self) -> &str {
        "dotnet"
    }

    fn version_scheme(&self) -> &dyn VersionScheme {
        self
    }

    fn task_defaults(&self) -> Result<DefaultTaskTable> {
        DefaultTaskTable::parse(include_str!("tasks.toml"))
    }
}

impl VersionScheme for Dotnet {
    fn write_versions(
        &self,
        changes: &[VersionChange<'_>],
        edits: &mut dyn FileEditor,
    ) -> Result<()> {
        let mut version_group_files = Vec::new();

        for change in changes {
            let mut has_replacement = false;

            for file in PackageFolder::find_version_files(&edits.tree(), &change.package.path) {
                let Some(text) = edits.read(&file)? else {
                    continue;
                };
                let replacement = MsBuildFile::parse(&text, &file)?.replace_values(
                    &VERSION_ELEMENTS,
                    change.previous,
                    change.version,
                );

                if let Some(replacement) = replacement {
                    edits.write(&file, replacement);
                    has_replacement = true;
                }
            }

            if let Some(props) = change
                .package
                .version_group
                .as_deref()
                .and_then(PackageFolder::find_version_group_file)
                .filter(|_| !has_replacement)
            {
                if version_group_files.contains(&props) {
                    continue;
                }

                if let Some(text) = edits.read(&props)?
                    && let Some(replacement) = MsBuildFile::parse(&text, &props)?.replace_values(
                        &VERSION_ELEMENTS,
                        change.previous,
                        change.version,
                    )
                {
                    edits.write(&props, replacement);
                    has_replacement = true;
                }

                version_group_files.push(props);
            }

            if !has_replacement {
                bail!(
                    "{}: no <Version>{}</Version> to replace",
                    change.package.path.to_slash(),
                    change.previous
                );
            }
        }

        Ok(())
    }

    fn version_file(&self, root: &Path, package: &Package) -> Result<Option<(PathBuf, String)>> {
        if package.version.is_some() {
            return Ok(None);
        }

        let ancestor_props = package.path.parent().and_then(|parent| {
            MsBuildFile::find_nearest(root, parent, MsBuildFile::DIRECTORY_PROPS)
        });
        let import = if ancestor_props.is_some() {
            "  <Import Project=\"$([MSBuild]::GetPathOfFileAbove('Directory.Build.props', '$(MSBuildThisFileDirectory)../'))\" />\n"
        } else {
            ""
        };

        Ok(Some((
            package.path.join(MsBuildFile::DIRECTORY_PROPS),
            format!(
                "<Project>\n{import}  <PropertyGroup>\n    <Version>{FIRST_VERSION}</Version>\n  </PropertyGroup>\n</Project>\n"
            ),
        )))
    }
}
