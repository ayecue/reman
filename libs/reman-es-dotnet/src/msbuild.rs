use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use reman_es_core::{Dependency, PathExt, Scope, Target};
use roxmltree::{Document, Node};

pub struct MsBuildFile<'input> {
    text: &'input str,
    document: Document<'input>,
}

impl<'input> MsBuildFile<'input> {
    pub const DIRECTORY_PROPS: &str = "Directory.Build.props";

    pub fn is_project(path: &Path) -> bool {
        path.extension()
            .is_some_and(|extension| extension == "csproj")
    }

    pub fn find_nearest_props(root: &Path, directory: &Path) -> Option<PathBuf> {
        directory
            .ancestors()
            .map(|folder| folder.join(Self::DIRECTORY_PROPS))
            .find(|candidate| root.join(candidate).is_file())
    }

    pub fn read(root: &Path, path: &Path) -> Result<String> {
        std::fs::read_to_string(root.join(path))
            .with_context(|| format!("reading {}", path.to_slash()))
    }

    pub fn parse(text: &'input str, path: &Path) -> Result<Self> {
        let document =
            Document::parse(text).with_context(|| format!("parsing {}", path.to_slash()))?;

        Ok(MsBuildFile { text, document })
    }

    pub fn element_values<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        self.elements(name)
            .filter_map(|node| node.text())
            .map(str::trim)
    }

    pub fn element_attributes<'a>(
        &'a self,
        element: &'a str,
        attribute: &'a str,
    ) -> impl Iterator<Item = &'a str> + 'a {
        self.elements(element)
            .filter_map(move |node| node.attribute(attribute))
    }

    pub fn property_values(&self) -> impl Iterator<Item = (&str, &str)> + '_ {
        self.elements("PropertyGroup")
            .flat_map(|group| group.children().filter(Node::is_element))
            .filter_map(|property| Some((property.tag_name().name(), property.text()?.trim())))
    }

    pub fn expressions(&self) -> impl Iterator<Item = &str> + '_ {
        self.document.descendants().flat_map(|node| {
            let text = node.is_text().then(|| node.text()).flatten();

            node.attributes()
                .map(|attribute| attribute.value())
                .chain(text)
        })
    }

    pub fn replace_values(&self, names: &[&str], from: &str, to: &str) -> Option<String> {
        let mut spans = Vec::new();

        for name in names {
            for node in self.elements(name) {
                let Some(text) = node.first_child().filter(Node::is_text) else {
                    continue;
                };
                let range = text.range();
                let value = &self.text[range.clone()];

                if value.trim() == from {
                    let start = range.start + (value.len() - value.trim_start().len());

                    spans.push(start..start + from.len());
                }
            }
        }

        if spans.is_empty() {
            return None;
        }

        spans.sort_by_key(|span| span.start);

        let mut output = String::with_capacity(self.text.len());
        let mut position = 0;

        for span in spans {
            output.push_str(&self.text[position..span.start]);
            output.push_str(to);
            position = span.end;
        }

        output.push_str(&self.text[position..]);

        Some(output)
    }

    pub fn find_project_references(&self, directory: &Path, scope: Scope) -> Vec<Dependency> {
        self.element_attributes("ProjectReference", "Include")
            .filter(|include| !include.contains("$("))
            .map(|include| {
                let path = directory.join(include.replace('\\', "/"));

                Dependency {
                    target: Target::Path(path.parent().unwrap_or(Path::new("")).normalize()),
                    scope,
                }
            })
            .collect()
    }

    fn elements<'a>(&'a self, name: &'a str) -> impl Iterator<Item = Node<'a, 'input>> + 'a {
        self.document
            .descendants()
            .filter(move |node| node.is_element() && node.tag_name().name() == name)
    }
}
