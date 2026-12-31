//! Whether two pieces of work that each add a definition of one name clash (it ends up twice in one
//! module), write the same helper twice, or only happened to pick the same name.

use std::collections::HashMap;
use std::sync::Arc;

/// Lines kept of a definition: enough to tell a copy.
const MOST: usize = 40;

/// The added lines of each new definition, as hashes, with its first line.
#[derive(Debug, Clone, Default)]
pub struct Bodies {
    of: HashMap<String, Vec<u64>>,
    /// The definitions the line being read is inside of, and how far each is indented.
    open: Vec<(String, usize)>,
    /// The last line read.
    at: Option<(Arc<str>, u32)>,
}

impl Bodies {
    /// An added line of `file`; `new` is the name it is the first to define.
    pub fn read(&mut self, file: &Arc<str>, line: u32, code: &str, new: Option<&str>) {
        if !self.at.as_ref().is_some_and(|(f, l)| f == file && l + 1 == line) {
            self.open.clear();
        }
        self.at = Some((file.clone(), line));
        let text = code.trim();
        if text.is_empty() {
            return;
        }
        let indent = code.len() - code.trim_start().len();
        // `) -> T {` goes on with a signature.
        let goes_on = text.starts_with([')', ']', '{']);
        self.open.retain(|(_, i)| *i < indent || (*i == indent && goes_on));
        if let Some(n) = new {
            self.of.insert(n.to_string(), vec![]);
            self.open.push((n.to_string(), indent));
        }
        if !text.contains(|c: char| c.is_alphanumeric()) {
            return;
        }
        let h = crate::text::hash(&text.split_whitespace().collect::<Vec<_>>().join(" "));
        for (n, _) in &self.open {
            if let Some(b) = self.of.get_mut(n).filter(|b| b.len() < MOST) {
                b.push(h);
            }
        }
    }

    /// Whether both write `name` nearly line for line. Of less than three lines it can't be said.
    fn alike(&self, other: &Bodies, name: &str) -> bool {
        let (Some(a), Some(b)) = (self.of.get(name), other.of.get(name)) else { return false };
        let mut left = b.clone();
        let same = a.iter().filter(|h| left.iter().position(|x| x == *h).map(|i| left.swap_remove(i)).is_some());
        a.len().min(b.len()) >= 3 && same.count() * 20 >= (a.len() + b.len()) * 7
    }
}

/// The languages in which the files of a folder share their names. In others a file is a module of
/// its own.
fn package(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "go" => "go",
        "java" | "kt" | "kts" | "scala" | "groovy" => "jvm",
        "cs" => "cs",
        "swift" => "swift",
        "rb" | "rake" => "ruby",
        "php" => "php",
        "c" | "h" | "cc" | "cpp" | "cxx" | "hh" | "hpp" => "c",
        _ => return None,
    })
}

/// What it means that `a` adds `name` in the file `fa`, and `b` in `fb`: Some(false) when they
/// clash, Some(true) when they are copies in two modules, None when it means nothing.
pub fn both_add(name: &str, (a, fa): (&Bodies, &str), (b, fb): (&Bodies, &str)) -> Option<bool> {
    let split = |f: &str| f.rsplit_once('/').map_or((String::new(), f.to_string()), |(d, n)| (d.into(), n.into()));
    let ((da, na), (db, nb)) = (split(fa), split(fb));
    if da != db {
        return None;
    }
    let ext = |n: &str| n.rsplit_once('.').map(|(_, e)| e.to_string()).unwrap_or_default();
    let (ea, eb) = (ext(&na), ext(&nb));
    let one_package = package(&ea).is_some() && package(&ea) == package(&eb);
    if na == nb || one_package {
        return Some(false);
    }
    a.alike(b, name).then_some(true)
}
