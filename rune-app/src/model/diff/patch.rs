//! Parsers for patch text carried in tool arguments: unified diffs (`diff --git`,
//! `---`/`+++`, `@@` hunks; one or many files) and the `*** Begin Patch` envelope.

use super::lines::{DiffKind, DiffLine, Hunk};
use super::patch_envelope::parse_envelope;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Modified,
    Added,
    Deleted,
    Renamed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatchFile {
    pub old_path: Option<String>,
    pub new_path: Option<String>,
    pub status: FileStatus,
    pub hunks: Vec<Hunk>,
    /// False when hunk headers carried no usable line numbers.
    pub line_numbers: bool,
}

impl PatchFile {
    fn new() -> Self {
        Self {
            old_path: None,
            new_path: None,
            status: FileStatus::Modified,
            hunks: Vec::new(),
            line_numbers: true,
        }
    }

    fn finalize(mut self) -> Self {
        if self.status == FileStatus::Modified {
            if self.old_path.is_none() && self.new_path.is_some() {
                self.status = FileStatus::Added;
            } else if self.new_path.is_none() && self.old_path.is_some() {
                self.status = FileStatus::Deleted;
            } else if self.old_path.as_deref().is_some_and(|p| !p.is_empty())
                && self.new_path.as_deref().is_some_and(|p| !p.is_empty())
                && self.old_path != self.new_path
            {
                self.status = FileStatus::Renamed;
            }
        }
        self
    }

    fn has_content(&self) -> bool {
        !self.hunks.is_empty()
            || self.old_path.as_deref().is_some_and(|p| !p.is_empty())
            || self.new_path.as_deref().is_some_and(|p| !p.is_empty())
    }
}

pub fn parse_patch(text: &str) -> Vec<PatchFile> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    if normalized
        .split('\n')
        .any(|line| line.starts_with("*** Begin Patch"))
    {
        return parse_envelope(&normalized);
    }
    parse_unified(&normalized)
}

fn strip_prefix(path: &str) -> Option<String> {
    let clean = path.split('\t').next().unwrap_or("").trim();
    if clean == "/dev/null" {
        return None;
    }
    let stripped = clean
        .strip_prefix("a/")
        .or_else(|| clean.strip_prefix("b/"))
        .unwrap_or(clean);
    Some(stripped.to_owned())
}

struct UnifiedState {
    files: Vec<PatchFile>,
    file: Option<PatchFile>,
    hunk_open: bool,
    old_no: usize,
    new_no: usize,
    prev_hunk_end: usize,
}

impl UnifiedState {
    fn new() -> Self {
        Self {
            files: Vec::new(),
            file: None,
            hunk_open: false,
            old_no: 1,
            new_no: 1,
            prev_hunk_end: 0,
        }
    }

    fn start_file(&mut self) -> &mut PatchFile {
        if let Some(prev) = self.file.take()
            && prev.has_content()
        {
            self.files.push(prev.finalize());
        }
        self.file = Some(PatchFile::new());
        self.hunk_open = false;
        self.prev_hunk_end = 0;
        self.file.as_mut().expect("file just inserted")
    }

    fn current_file(&mut self) -> &mut PatchFile {
        if self.file.is_none() {
            self.start_file();
        }
        self.file.as_mut().expect("file exists")
    }

    fn current_hunk_complete(&self) -> bool {
        if !self.hunk_open {
            return true;
        }
        let Some(hunk) = self.file.as_ref().and_then(|f| f.hunks.last()) else {
            return true;
        };
        let old = hunk
            .lines
            .iter()
            .filter(|l| l.kind != DiffKind::Add)
            .count();
        let neu = hunk
            .lines
            .iter()
            .filter(|l| l.kind != DiffKind::Del)
            .count();
        old >= hunk.old_lines && neu >= hunk.new_lines
    }

    fn ensure_hunk(&mut self) -> &mut Hunk {
        if !self.hunk_open {
            // Bare +/- lines without an @@ header: numbers are unknown.
            let file = self.current_file();
            file.line_numbers = false;
            file.hunks.push(Hunk {
                old_start: 1,
                old_lines: 0,
                new_start: 1,
                new_lines: 0,
                lines: Vec::new(),
                skipped_before: None,
            });
            self.hunk_open = true;
        }
        self.file
            .as_mut()
            .expect("file exists")
            .hunks
            .last_mut()
            .expect("hunk just created")
    }

    fn open_hunk(&mut self, header: (usize, usize, usize, usize)) {
        let (old_start, old_lines, new_start, new_lines) = header;
        self.old_no = old_start;
        self.new_no = new_start;
        // A zero-length old range names the line *after which* the insertion lands.
        let adjust = usize::from(old_lines != 0);
        let skipped_before = old_start
            .saturating_sub(adjust)
            .saturating_sub(self.prev_hunk_end);
        self.prev_hunk_end = if old_lines == 0 {
            old_start
        } else {
            old_start.saturating_sub(1).saturating_add(old_lines)
        };
        let file = self.current_file();
        file.hunks.push(Hunk {
            old_start,
            old_lines,
            new_start,
            new_lines,
            lines: Vec::new(),
            skipped_before: Some(skipped_before),
        });
        self.hunk_open = true;
    }
}

fn parse_unified(text: &str) -> Vec<PatchFile> {
    let mut st = UnifiedState::new();
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }

    for raw in lines {
        if raw.starts_with("diff --git ") {
            let file = st.start_file();
            if let Some((old_p, new_p)) = parse_diff_git(raw) {
                file.old_path = Some(old_p.to_owned());
                file.new_path = Some(new_p.to_owned());
            }
            continue;
        }
        if st.file.is_none() {
            st.start_file();
        }
        let between_hunks = st.current_hunk_complete();
        if let Some(rest) = raw.strip_prefix("--- ")
            && between_hunks
        {
            if !st.current_file().hunks.is_empty() {
                st.start_file();
            }
            st.current_file().old_path = strip_prefix(rest);
            continue;
        }
        if let Some(rest) = raw.strip_prefix("+++ ")
            && between_hunks
        {
            st.current_file().new_path = strip_prefix(rest);
            continue;
        }
        if between_hunks && is_metadata_line(raw) {
            let file = st.current_file();
            if raw.starts_with("new file mode") {
                file.status = FileStatus::Added;
            }
            if raw.starts_with("deleted file mode") {
                file.status = FileStatus::Deleted;
            }
            continue;
        }
        if let Some(rest) = raw.strip_prefix("rename from ")
            && between_hunks
        {
            let file = st.current_file();
            file.old_path = Some(rest.to_owned());
            file.status = FileStatus::Renamed;
            continue;
        }
        if let Some(rest) = raw.strip_prefix("rename to ")
            && between_hunks
        {
            st.current_file().new_path = Some(rest.to_owned());
            continue;
        }
        if let Some(header) = parse_hunk_header(raw) {
            st.open_hunk(header);
            continue;
        }
        if raw.starts_with("@@") {
            // Header without numbers (e.g. "@@" or "@@ fn name @@").
            let old_no = st.old_no;
            let new_no = st.new_no;
            let file = st.current_file();
            file.line_numbers = false;
            file.hunks.push(Hunk {
                old_start: old_no,
                old_lines: 0,
                new_start: new_no,
                new_lines: 0,
                lines: Vec::new(),
                skipped_before: None,
            });
            st.hunk_open = true;
            continue;
        }
        if raw.starts_with('\\') {
            continue; // "\ No newline at end of file"
        }
        let mut old_no = st.old_no;
        let mut new_no = st.new_no;
        let hunk = st.ensure_hunk();
        push_line(hunk, raw, &mut old_no, &mut new_no);
        st.old_no = old_no;
        st.new_no = new_no;
    }

    if let Some(file) = st.file.take() {
        st.files.push(file.finalize());
    }
    for file in &mut st.files {
        let numbered = file.line_numbers;
        for hunk in &mut file.hunks {
            fix_counts(hunk, numbered);
        }
    }
    st.files
        .into_iter()
        .filter(PatchFile::has_content)
        .collect()
}

fn is_metadata_line(raw: &str) -> bool {
    raw.starts_with("index ")
        || raw.starts_with("new file mode")
        || raw.starts_with("deleted file mode")
        || raw.starts_with("old mode")
        || raw.starts_with("new mode")
        || raw.starts_with("similarity index")
        || raw.starts_with("Binary files")
}

/// Parses `diff --git a/<old> b/<new>`.
fn parse_diff_git(raw: &str) -> Option<(&str, &str)> {
    let rest = raw.strip_prefix("diff --git a/")?;
    // Match the last " b/" (closest to JS greedy `.+` before ` b/`).
    let pos = rest.rfind(" b/")?;
    let old_p = &rest[..pos];
    let new_p = &rest[pos + 3..];
    if old_p.is_empty() || new_p.is_empty() {
        return None;
    }
    Some((old_p, new_p))
}

/// Parses `@@ -<old_start>(,<old_lines>)? +<new_start>(,<new_lines>)? @@`.
fn parse_hunk_header(raw: &str) -> Option<(usize, usize, usize, usize)> {
    let rest = raw.strip_prefix("@@ -")?;
    let (old_start, rest) = take_usize(rest)?;
    let (old_lines, rest) = if let Some(after_comma) = rest.strip_prefix(',') {
        take_usize(after_comma)?
    } else {
        (1, rest)
    };
    let rest = rest.strip_prefix(" +")?;
    let (new_start, rest) = take_usize(rest)?;
    let (new_lines, rest) = if let Some(after_comma) = rest.strip_prefix(',') {
        take_usize(after_comma)?
    } else {
        (1, rest)
    };
    rest.strip_prefix(" @@")?;
    Some((old_start, old_lines, new_start, new_lines))
}

fn take_usize(s: &str) -> Option<(usize, &str)> {
    let end = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if end == 0 {
        return None;
    }
    let num = s[..end].parse::<usize>().ok()?;
    Some((num, &s[end..]))
}

pub(super) fn push_line(hunk: &mut Hunk, raw: &str, old_no: &mut usize, new_no: &mut usize) {
    let line = if let Some(text) = raw.strip_prefix('+') {
        let l = DiffLine {
            kind: DiffKind::Add,
            text: text.to_owned(),
            old_no: None,
            new_no: Some(*new_no),
        };
        *new_no = new_no.saturating_add(1);
        l
    } else if let Some(text) = raw.strip_prefix('-') {
        let l = DiffLine {
            kind: DiffKind::Del,
            text: text.to_owned(),
            old_no: Some(*old_no),
            new_no: None,
        };
        *old_no = old_no.saturating_add(1);
        l
    } else {
        // ' ' context, or a context line whose leading space was stripped.
        let text = raw.strip_prefix(' ').unwrap_or(raw);
        let l = DiffLine {
            kind: DiffKind::Context,
            text: text.to_owned(),
            old_no: Some(*old_no),
            new_no: Some(*new_no),
        };
        *old_no = old_no.saturating_add(1);
        *new_no = new_no.saturating_add(1);
        l
    };
    hunk.lines.push(line);
}

pub(super) fn fix_counts(hunk: &mut Hunk, numbered: bool) {
    if numbered {
        return;
    }
    hunk.old_lines = hunk
        .lines
        .iter()
        .filter(|l| l.kind != DiffKind::Add)
        .count();
    hunk.new_lines = hunk
        .lines
        .iter()
        .filter(|l| l.kind != DiffKind::Del)
        .count();
    for line in &mut hunk.lines {
        line.old_no = None;
        line.new_no = None;
    }
}
