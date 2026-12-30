use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use reman_es_core::{PathExt, Scope, Target};

use super::{Problem, Repository};

#[derive(Clone, Debug)]
pub struct Edge {
    pub from: usize,
    pub to: usize,
    pub scope: Scope,
    pub via: Via,
}

#[derive(Clone, Debug)]
pub enum Via {
    Manifest,
    Reference(PathBuf),
    Uses,
}

#[derive(Clone, Debug)]
pub struct Input {
    pub node: usize,
    pub path: PathBuf,
    pub scope: Scope,
}

impl Repository {
    pub(super) fn link(&mut self, by_path: &BTreeMap<PathBuf, usize>) {
        let mut edges = Vec::new();
        let mut inputs = Vec::new();
        let mut problems = Vec::new();
        let tree = self.tree();

        for (from, node) in self.nodes.iter().enumerate() {
            for dependency in &node.package.dependencies {
                let to = match &dependency.target {
                    Target::Path(path) => by_path.get(path).copied().or_else(|| self.owner(path)),
                    Target::Name(name) => self
                        .nodes
                        .iter()
                        .position(|other| other.workspace == node.workspace && &other.name == name),
                };

                match to {
                    Some(to) if to != from => edges.push(Edge {
                        from,
                        to,
                        scope: dependency.scope,
                        via: Via::Manifest,
                    }),
                    Some(_) => {}
                    None => {
                        let target = match &dependency.target {
                            Target::Path(path) => path.to_slash(),
                            Target::Name(name) => name.clone(),
                        };

                        problems.push(Problem {
                            error: node.is_project() && dependency.scope == Scope::Normal,
                            message: format!(
                                "{} depends on {target}, a package of no declared workspace",
                                node.id
                            ),
                        });
                    }
                }
            }

            for reference in node
                .package
                .references
                .iter()
                .filter(|reference| !tree.is_build_output(&reference.path))
            {
                match self.owner(&reference.path) {
                    Some(to) if to != from => edges.push(Edge {
                        from,
                        to,
                        scope: reference.scope,
                        via: Via::Reference(reference.source.clone()),
                    }),
                    Some(_) => {}
                    None if !self
                        .nodes
                        .iter()
                        .any(|other| other.path().starts_with(&reference.path)) =>
                    {
                        inputs.push(Input {
                            node: from,
                            path: reference.path.clone(),
                            scope: reference.scope,
                        });
                    }
                    None => {}
                }
            }

            for name in node.project.iter().flat_map(|project| &project.uses) {
                match self.resolve(name) {
                    Ok(to) => edges.push(Edge {
                        from,
                        to,
                        scope: Scope::Normal,
                        via: Via::Uses,
                    }),
                    Err(error) => problems.push(Problem::create_error(format!(
                        "{}: `uses`: {error}",
                        node.id
                    ))),
                }
            }
        }

        edges.sort_by_key(|edge| (edge.from, edge.to, edge.scope));
        edges.dedup_by_key(|edge| (edge.from, edge.to, edge.scope));
        self.edges = edges;
        self.inputs = inputs;
        self.problems.extend(problems);
    }

    pub fn owner(&self, path: &Path) -> Option<usize> {
        self.nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| path.starts_with(node.path()))
            .max_by_key(|(_, node)| node.path().components().count())
            .map(|(index, _)| index)
    }

    pub fn dependents<'a>(
        &'a self,
        node: usize,
        scopes: &'a [Scope],
    ) -> impl Iterator<Item = usize> + 'a {
        self.edges
            .iter()
            .filter(move |edge| edge.to == node && scopes.contains(&edge.scope))
            .map(|edge| edge.from)
    }

    pub fn dependencies<'a>(
        &'a self,
        node: usize,
        scopes: &'a [Scope],
    ) -> impl Iterator<Item = usize> + 'a {
        self.edges
            .iter()
            .filter(move |edge| edge.from == node && scopes.contains(&edge.scope))
            .map(|edge| edge.to)
    }

    /// Direct and transitive dependencies, without `node`.
    pub fn collect_dependency_closure(&self, node: usize, scopes: &[Scope]) -> BTreeSet<usize> {
        let mut visits = BTreeSet::new();
        let mut queue = VecDeque::from([node]);

        while let Some(node) = queue.pop_front() {
            if visits.insert(node) {
                queue.extend(self.dependencies(node, scopes));
            }
        }

        visits.remove(&node);

        visits
    }

    pub fn collect_dependent_closure(
        &self,
        start: impl IntoIterator<Item = usize>,
        scopes: &[Scope],
    ) -> BTreeSet<usize> {
        let mut visits = BTreeSet::new();
        let mut queue = start.into_iter().collect::<VecDeque<_>>();

        while let Some(node) = queue.pop_front() {
            if visits.insert(node) {
                queue.extend(self.dependents(node, scopes));
            }
        }

        visits
    }

    /// Includes normal dependents and members of encountered version groups.
    pub fn collect_release_closure(
        &self,
        start: impl IntoIterator<Item = usize>,
    ) -> BTreeSet<usize> {
        let mut visits = BTreeSet::new();
        let mut queue = start.into_iter().collect::<VecDeque<_>>();

        while let Some(node) = queue.pop_front() {
            if !visits.insert(node) {
                continue;
            }

            queue.extend(self.dependents(node, &[Scope::Normal]));

            if let Some(group) = &self.nodes[node].version_group {
                queue.extend(
                    self.nodes
                        .iter()
                        .enumerate()
                        .filter(|(_, other)| other.version_group.as_ref() == Some(group))
                        .map(|(index, _)| index),
                );
            }
        }

        visits
    }

    pub fn workspace_order(&self) -> Vec<usize> {
        let mut order = Order::new(self.workspaces.len());

        for edge in &self.edges {
            order.require(
                self.nodes[edge.from].workspace,
                self.nodes[edge.to].workspace,
            );
        }

        order.sequence(|index| self.workspaces[index].path.clone())
    }

    pub fn node_order(&self) -> Vec<usize> {
        let mut order = Order::new(self.nodes.len());

        for edge in &self.edges {
            order.require(edge.from, edge.to);
        }

        order.sequence(|index| self.nodes[index].path().to_path_buf())
    }
}

struct Order {
    needs: Vec<BTreeSet<usize>>,
}

impl Order {
    fn new(count: usize) -> Self {
        Order {
            needs: vec![BTreeSet::new(); count],
        }
    }

    fn require(&mut self, item: usize, need: usize) {
        if item != need {
            self.needs[item].insert(need);
        }
    }

    /// Items of a dependency cycle come after everything the cycle needs, in key order among themselves.
    fn sequence(&self, key: impl Fn(usize) -> PathBuf) -> Vec<usize> {
        let count = self.needs.len();
        let components = self.find_components();
        let mut in_order = vec![false; count];
        let mut order = Vec::with_capacity(count);
        let mut by_key = (0..count).collect::<Vec<_>>();

        by_key.sort_by_key(|index| key(*index));

        while order.len() < count {
            let ready = by_key.iter().copied().find(|index| {
                !in_order[*index]
                    && self.needs[*index]
                        .iter()
                        .all(|need| in_order[*need] || components[*need] == components[*index])
            });
            let next = ready.unwrap_or_else(|| {
                by_key
                    .iter()
                    .copied()
                    .find(|index| !in_order[*index])
                    .unwrap()
            });

            in_order[next] = true;
            order.push(next);
        }

        order
    }

    /// Uses Tarjan's algorithm to find each item's strongly connected component.
    fn find_components(&self) -> Vec<usize> {
        struct Search<'a> {
            needs: &'a [BTreeSet<usize>],
            indexes: Vec<Option<usize>>,
            lowlinks: Vec<usize>,
            stack: Vec<usize>,
            is_on_stack: Vec<bool>,
            components: Vec<usize>,
            next_index: usize,
            next_component: usize,
        }

        impl Search<'_> {
            fn visit(&mut self, item: usize) {
                self.indexes[item] = Some(self.next_index);
                self.lowlinks[item] = self.next_index;
                self.next_index += 1;
                self.stack.push(item);
                self.is_on_stack[item] = true;

                for &need in self.needs[item].iter() {
                    match self.indexes[need] {
                        None => {
                            self.visit(need);
                            self.lowlinks[item] = self.lowlinks[item].min(self.lowlinks[need]);
                        }
                        Some(index) if self.is_on_stack[need] => {
                            self.lowlinks[item] = self.lowlinks[item].min(index);
                        }
                        Some(_) => {}
                    }
                }

                if Some(self.lowlinks[item]) == self.indexes[item] {
                    while let Some(member) = self.stack.pop() {
                        self.is_on_stack[member] = false;
                        self.components[member] = self.next_component;

                        if member == item {
                            break;
                        }
                    }

                    self.next_component += 1;
                }
            }
        }

        let count = self.needs.len();
        let mut search = Search {
            needs: &self.needs,
            indexes: vec![None; count],
            lowlinks: vec![0; count],
            stack: Vec::new(),
            is_on_stack: vec![false; count],
            components: vec![0; count],
            next_index: 0,
            next_component: 0,
        };

        for item in 0..count {
            if search.indexes[item].is_none() {
                search.visit(item);
            }
        }

        search.components
    }
}
