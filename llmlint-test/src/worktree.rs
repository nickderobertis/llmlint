//! The files of a directory as git sees its working tree, for finding case and
//! instruction files. What git ignores is onevcs's answer; what is added here is
//! file-system work alone: following symlinks, and refusing a directory that
//! cannot be read, which onevcs leaves out of its listing.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use onevcs::history::{self, WorktreeFile, WorktreeFileKind};

/// Why a listing failed, naming the path.
type Result<T> = std::result::Result<T, String>;

fn at(path: &Path) -> impl Fn(std::io::Error) -> String + '_ {
    move |e| format!("{}: {e}", path.display())
}

/// Every file and symlink git does not ignore in the working tree at `root`,
/// relative to it.
pub fn files(root: &Path) -> Result<Vec<WorktreeFile>> {
    let listed = history::worktree_files(root).map_err(|e| e.to_string())?;
    refuse_unreadable(root, &listed)?;
    Ok(listed)
}

/// Refuse a directory that cannot be read beside `listed`'s files under `dir`:
/// what it holds would otherwise go missing unsaid. Only a directory holding
/// no listed file is opened, and none is descended into, so an ignored build
/// output costs one open.
fn refuse_unreadable(dir: &Path, listed: &[WorktreeFile]) -> Result<()> {
    let holding: BTreeSet<&Path> = listed
        .iter()
        .flat_map(|file| file.path.ancestors().skip(1))
        .chain([Path::new("")])
        .collect();
    for relative in &holding {
        let parent = dir.join(relative);
        for entry in std::fs::read_dir(&parent).map_err(at(&parent))? {
            let entry = entry.map_err(at(&parent))?;
            let path = entry.path();
            if !entry.file_type().map_err(at(&path))?.is_dir()
                || holding.contains(relative.join(entry.file_name()).as_path())
            {
                continue;
            }
            std::fs::read_dir(&path).map_err(|e| {
                format!(
                    "{}: {e}; what it holds is unknown, so it is refused even if git ignores \
                     it: make it readable, or move it out of the repository",
                    path.display()
                )
            })?;
        }
    }
    Ok(())
}

/// Every file under `root`, by the path it is found at: those git does not
/// ignore, and those a symlink leads to, a symlinked directory's under the
/// link's own path. A directory git lists nothing in (outside any repository,
/// or itself ignored) is read as it stands. A link leading back to a directory
/// it is under is refused.
pub fn files_through_links(root: &Path) -> Result<BTreeSet<PathBuf>> {
    let real = dunce::canonicalize(root).map_err(at(root))?;
    let above: Vec<Visited> = real
        .ancestors()
        .skip(1)
        .map(|dir| Visited {
            real: dir.to_path_buf(),
            found_at: dir.to_path_buf(),
        })
        .collect();
    let mut walk = Walk::default();
    let root = Visited {
        real,
        found_at: root.to_path_buf(),
    };
    walk.directory(root, &above)?;
    Ok(walk.found)
}

/// A directory the walk is inside.
#[derive(Clone)]
struct Visited {
    /// Its physical path.
    real: PathBuf,
    /// The path the walk reached it by.
    found_at: PathBuf,
}

impl Visited {
    fn join(&self, relative: &Path) -> Visited {
        Visited {
            real: self.real.join(relative),
            found_at: self.found_at.join(relative),
        }
    }
}

#[derive(Default)]
struct Walk {
    found: BTreeSet<PathBuf>,
    /// Each working tree's files, by its root.
    trees: HashMap<PathBuf, Rc<Vec<WorktreeFile>>>,
}

impl Walk {
    fn directory(&mut self, dir: Visited, above: &[Visited]) -> Result<()> {
        // Asked first: git cannot start in a directory it cannot open, and says
        // so as though git were missing.
        std::fs::read_dir(&dir.real).map_err(at(&dir.found_at))?;
        let mut inside = above.to_vec();
        inside.push(dir.clone());
        if let Some(listed) = self.listed(&dir.real)? {
            refuse_unreadable(&dir.real, &listed)?;
            for file in listed {
                // Rebuilt from its components, so it is spelled as this
                // platform spells paths.
                let relative: PathBuf = file.path.components().collect();
                match file.kind {
                    WorktreeFileKind::File => {
                        self.found.insert(dir.found_at.join(relative));
                    }
                    WorktreeFileKind::Symlink => {
                        let mut inside = inside.clone();
                        inside.extend(
                            relative
                                .ancestors()
                                .skip(1)
                                .filter(|between| !between.as_os_str().is_empty())
                                .map(|between| dir.join(between)),
                        );
                        self.link(dir.found_at.join(&relative), &inside)?;
                    }
                }
            }
            return Ok(());
        }
        for entry in std::fs::read_dir(&dir.real).map_err(at(&dir.found_at))? {
            let entry = entry.map_err(at(&dir.found_at))?;
            let child = dir.join(Path::new(&entry.file_name()));
            let kind = entry.file_type().map_err(at(&child.found_at))?;
            if kind.is_symlink() {
                self.link(child.found_at, &inside)?;
            } else if kind.is_dir() {
                self.directory(child, &inside)?;
            } else if kind.is_file() {
                self.found.insert(child.found_at);
            }
        }
        Ok(())
    }

    fn link(&mut self, link: PathBuf, inside: &[Visited]) -> Result<()> {
        let leads_to = std::fs::metadata(&link).map_err(at(&link))?;
        if leads_to.is_file() {
            self.found.insert(link);
        } else if leads_to.is_dir() {
            let real = dunce::canonicalize(&link).map_err(at(&link))?;
            if let Some(ancestor) = inside.iter().find(|dir| dir.real == real) {
                return Err(format!(
                    "File system loop found: {} points to an ancestor {}",
                    link.display(),
                    ancestor.found_at.display()
                ));
            }
            let found_at = link;
            self.directory(Visited { real, found_at }, inside)?;
        }
        Ok(())
    }

    /// The files git lists under `dir`, relative to it; `None` when it lists
    /// none there and `dir` is no working tree of its own.
    fn listed(&mut self, dir: &Path) -> Result<Option<Vec<WorktreeFile>>> {
        let Some(root) = history::worktree_root(dir).map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let root = dunce::canonicalize(&root).map_err(at(&root))?;
        let tree = match self.trees.get(&root) {
            Some(known) => Rc::clone(known),
            None => {
                let read = history::worktree_files(&root).map_err(|e| e.to_string())?;
                let read = Rc::new(read);
                self.trees.insert(root.clone(), Rc::clone(&read));
                read
            }
        };
        let below = dir.strip_prefix(&root).map_err(|e| {
            format!(
                "{} is not under its root {}: {e}",
                dir.display(),
                root.display()
            )
        })?;
        let files: Vec<WorktreeFile> = tree
            .iter()
            .filter_map(|file| {
                Some(WorktreeFile {
                    path: file.path.strip_prefix(below).ok()?.to_path_buf(),
                    kind: file.kind,
                })
            })
            .collect();
        Ok((dir == root || !files.is_empty()).then_some(files))
    }
}
