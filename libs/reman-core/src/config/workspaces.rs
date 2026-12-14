use std::fmt;

use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde::de::{MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::WorkspaceTable;

/// `[workspace]` for one language; `[[workspace]]` for several languages in one folder.
#[derive(Debug, Default)]
pub struct WorkspaceList(pub Vec<WorkspaceTable>);

struct WorkspaceListVisitor;

impl WorkspaceList {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for WorkspaceList {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.0.as_slice() {
            [workspace] => workspace.serialize(serializer),
            workspaces => workspaces.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for WorkspaceList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(WorkspaceListVisitor)
    }
}

impl<'de> Visitor<'de> for WorkspaceListVisitor {
    type Value = WorkspaceList;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a [workspace] table or [[workspace]] tables")
    }

    fn visit_map<A: MapAccess<'de>>(self, access: A) -> Result<WorkspaceList, A::Error> {
        Ok(WorkspaceList(vec![WorkspaceTable::deserialize(
            MapAccessDeserializer::new(access),
        )?]))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, access: A) -> Result<WorkspaceList, A::Error> {
        Ok(WorkspaceList(Vec::deserialize(
            SeqAccessDeserializer::new(access),
        )?))
    }
}
