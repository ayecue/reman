use std::ops::Range;
use std::path::Path;

use indexmap::IndexMap;
use jiff::civil::Date;
use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};

use crate::changes::Level;
use crate::release::plan::{DependencyUpdate, Release};
use crate::repository::Repository;

pub struct Changelog<'a> {
    text: &'a str,
}

struct Heading {
    span: Range<usize>,
    version: String,
}

impl<'a> Changelog<'a> {
    pub fn new(text: &'a str) -> Self {
        Changelog { text }
    }

    pub fn create_empty(title: &str) -> String {
        format!("# {title}\n")
    }

    pub fn insert_section(&self, section: &str) -> String {
        let text = self.text;

        if let Some(newest) = self.releases().first() {
            let start = newest.span.start;

            return format!("{}{section}\n{}", &text[..start], &text[start..]);
        }

        let separator = if text.ends_with("\n\n") || text.is_empty() {
            ""
        } else if text.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };

        format!("{text}{separator}{section}")
    }

    pub fn notes_of(&self, version: &str) -> Option<String> {
        let releases = self.releases();
        let index = releases
            .iter()
            .position(|release| release.version == version)?;
        let end = releases
            .get(index + 1)
            .map_or(self.text.len(), |next| next.span.start);

        Some(self.text[releases[index].span.end..end].trim().to_owned())
    }

    fn releases(&self) -> Vec<Heading> {
        let mut headings = Vec::new();
        let mut open: Option<(Range<usize>, String)> = None;

        for (event, span) in Parser::new(self.text).into_offset_iter() {
            match event {
                Event::Start(Tag::Heading {
                    level: HeadingLevel::H2,
                    ..
                }) => open = Some((span, String::new())),
                Event::Text(text) | Event::Code(text) => {
                    if let Some((_, heading)) = &mut open {
                        heading.push_str(&text);
                    }
                }
                Event::End(TagEnd::Heading(HeadingLevel::H2)) => {
                    if let Some((span, text)) = open.take()
                        && let Some(version) = text.split_whitespace().next()
                        && version.starts_with(|character: char| character.is_ascii_digit())
                    {
                        headings.push(Heading {
                            span,
                            version: version.to_owned(),
                        });
                    }
                }
                _ => {}
            }
        }

        headings
    }
}

impl Release {
    pub fn section(&self, repository: &Repository, date: Date) -> String {
        let mut text = format!("## {} · {date}\n", self.version);

        for level in [Level::Major, Level::Minor, Level::Patch] {
            let notes = self
                .notes
                .iter()
                .filter(|note| note.level == level)
                .collect::<Vec<_>>();

            if notes.is_empty() {
                continue;
            }

            text.push_str(&format!("\n### {}\n\n", level.heading()));

            for note in notes {
                let mut lines = note.text.lines();

                text.push_str(&format!("- {}\n", lines.next().unwrap_or_default()));

                for line in lines {
                    if line.trim().is_empty() {
                        text.push('\n');
                    } else {
                        text.push_str(&format!("  {line}\n"));
                    }
                }
            }
        }

        if !self.dependencies.is_empty() {
            text.push_str("\n### Dependencies\n\n");
            text.push_str(&self.list_dependencies(repository));
        }

        if self.notes.is_empty() && self.dependencies.is_empty() {
            text.push_str("\nNo changes in this package.\n");
        }

        text
    }

    /// Dependencies with the same changes share an entry.
    fn list_dependencies(&self, repository: &Repository) -> String {
        let mut updates_by_changes = IndexMap::<Vec<&Path>, Vec<&DependencyUpdate>>::new();

        for update in &self.dependencies {
            let changes = update
                .notes
                .iter()
                .map(|note| note.change.as_path())
                .collect();

            updates_by_changes.entry(changes).or_default().push(update);
        }

        let mut text = String::new();

        for updates in updates_by_changes.values() {
            let names = updates
                .iter()
                .map(|update| {
                    let name = repository.display_name(update.node);

                    match &update.versions {
                        Some((previous, version)) => format!("`{name}` {previous} to {version}"),
                        None => format!("`{name}`"),
                    }
                })
                .collect::<Vec<_>>()
                .join(", ");
            let titles = updates[0].notes.iter().map(|note| &note.title);

            if titles.len() == 0 {
                text.push_str(&format!("- Update {names}.\n"));
            } else {
                text.push_str(&format!("- Update {names} with the following changes:\n"));
            }

            for title in titles {
                text.push_str(&format!("  - {title}\n"));
            }
        }

        text
    }
}
