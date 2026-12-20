use regex::RegexBuilder;

use crate::buffer::{Line, Point};

#[derive(Clone, Debug)]
pub struct SearchState {
    pub query: Vec<char>,
    pub origin: Point,
    pub dir: i32,
    pub current: Option<Point>,

    pub match_end: Option<Point>,
    pub wrapped: bool,
    pub case: Option<bool>,
    pub regex: bool,
    pub invalid: bool,
}

impl SearchState {
    pub fn new(dir: i32, regex: bool) -> Self {
        Self {
            query: Vec::new(),
            origin: Point::default(),
            dir,
            current: None,
            match_end: None,
            wrapped: false,
            case: None,
            regex,
            invalid: false,
        }
    }
}

impl SearchState {
    pub fn fold(&self) -> bool {
        self.case
            .unwrap_or_else(|| !self.query.iter().any(|c| c.is_uppercase()))
    }

    pub fn query_string(&self) -> String {
        self.query.iter().collect()
    }
}

pub fn all_in_line(line: &[char], needle: &[char], fold: bool) -> Vec<usize> {
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    let mut from = 0;
    while let Some(idx) = find_in_line(line, needle, from, fold) {
        out.push(idx);
        from = idx + 1;
    }
    out
}

pub fn fold_char(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn matches_at(line: &[char], start: usize, needle: &[char], fold: bool) -> bool {
    if start + needle.len() > line.len() {
        return false;
    }
    for (offset, n) in needle.iter().enumerate() {
        let c = line[start + offset];
        if fold {
            if fold_char(c) != fold_char(*n) {
                return false;
            }
        } else if c != *n {
            return false;
        }
    }
    true
}

fn find_in_line(line: &[char], needle: &[char], from: usize, fold: bool) -> Option<usize> {
    if needle.is_empty() {
        return None;
    }
    if from + needle.len() > line.len() {
        return None;
    }
    (from..=line.len() - needle.len()).find(|&i| matches_at(line, i, needle, fold))
}

pub fn find_forward(lines: &[Line], needle: &[char], from: Point, fold: bool) -> Option<Point> {
    if needle.is_empty() || lines.is_empty() {
        return None;
    }
    let row = from.row.min(lines.len() - 1);
    for (r, line) in lines.iter().enumerate().skip(row) {
        let start = if r == row { from.col } else { 0 };
        if let Some(col) = find_in_line(line, needle, start, fold) {
            return Some(Point::new(r, col));
        }
    }
    None
}

pub fn find_backward(lines: &[Line], needle: &[char], from: Point, fold: bool) -> Option<Point> {
    if needle.is_empty() || lines.is_empty() {
        return None;
    }
    let row = from.row.min(lines.len() - 1);
    let mut best = None;
    for (r, line) in lines.iter().enumerate().take(row + 1) {
        let limit = if r == row { from.col } else { line.len() };
        for col in 0..limit {
            if matches_at(line, col, needle, fold) {
                best = Some(Point::new(r, col));
            }
        }
    }
    best
}

pub fn compile(query: &[char], fold: bool) -> Option<regex::Regex> {
    RegexBuilder::new(&query.iter().collect::<String>())
        .case_insensitive(fold)
        .build()
        .ok()
}

fn line_text(line: &[char]) -> String {
    line.iter().collect()
}

fn byte_offset(text: &str, char_col: usize) -> usize {
    text.chars().take(char_col).map(char::len_utf8).sum()
}

fn char_index(text: &str, byte_pos: usize) -> usize {
    text[..byte_pos].chars().count()
}

fn regex_captures_in_line(
    line: &[char],
    re: &regex::Regex,
    from_col: usize,
) -> Option<(usize, usize, Vec<Option<String>>)> {
    let text = line_text(line);
    let captures = re.captures_at(&text, byte_offset(&text, from_col.min(line.len())))?;
    let whole = captures.get(0)?;
    let start = char_index(&text, whole.start());
    let end = char_index(&text, whole.end());
    let groups = captures
        .iter()
        .map(|group| group.map(|m| m.as_str().to_string()))
        .collect();
    Some((start, end, groups))
}

fn regex_captures_in_line_from(
    line: &[char],
    re: &regex::Regex,
    from_col: usize,
) -> Option<(usize, usize, Vec<Option<String>>)> {
    let (start, end, groups) = regex_captures_in_line(line, re, from_col)?;
    (start >= from_col).then_some((start, end, groups))
}

pub fn regex_find_forward(
    lines: &[Line],
    re: &regex::Regex,
    from: Point,
) -> Option<(Point, Point, Vec<Option<String>>)> {
    if lines.is_empty() {
        return None;
    }
    let row = from.row.min(lines.len() - 1);
    for (r, line) in lines.iter().enumerate().skip(row) {
        let start_col = if r == row { from.col } else { 0 };
        if let Some((start, end, groups)) = regex_captures_in_line_from(line, re, start_col) {
            return Some((Point::new(r, start), Point::new(r, end), groups));
        }
    }
    None
}

pub fn regex_find_backward(
    lines: &[Line],
    re: &regex::Regex,
    from: Point,
) -> Option<(Point, Point, Vec<Option<String>>)> {
    if lines.is_empty() {
        return None;
    }
    let row = from.row.min(lines.len() - 1);
    for r in (0..=row).rev() {
        let limit = if r == row { from.col } else { lines[r].len() };
        let text = line_text(&lines[r]);
        let mut best: Option<(usize, usize, Vec<Option<String>>)> = None;
        for captures in re.captures_iter(&text) {
            let Some(whole) = captures.get(0) else {
                continue;
            };
            let start = char_index(&text, whole.start());
            if start >= limit {
                break;
            }
            let end = char_index(&text, whole.end());
            let groups = captures
                .iter()
                .map(|group| group.map(|m| m.as_str().to_string()))
                .collect();
            best = Some((start, end, groups));
        }
        if let Some((start, end, groups)) = best {
            return Some((Point::new(r, start), Point::new(r, end), groups));
        }
    }
    None
}

pub fn all_in_line_regex(line: &[char], re: &regex::Regex) -> Vec<(usize, usize)> {
    let text = line_text(line);
    re.find_iter(&text)
        .map(|m| (char_index(&text, m.start()), char_index(&text, m.end())))
        .collect()
}

pub fn find_last(lines: &[Line], needle: &[char], fold: bool) -> Option<Point> {
    if needle.is_empty() || lines.is_empty() {
        return None;
    }
    let mut best = None;
    for (r, line) in lines.iter().enumerate() {
        if line.len() < needle.len() {
            continue;
        }
        for col in 0..=line.len() - needle.len() {
            if matches_at(line, col, needle, fold) {
                best = Some(Point::new(r, col));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<Line> {
        text.split('\n').map(|l| l.chars().collect()).collect()
    }

    #[test]
    fn forward_and_backward() {
        let l = lines("foo bar foo\nbaz foo");
        let needle: Vec<char> = "foo".chars().collect();
        assert_eq!(
            find_forward(&l, &needle, Point::new(0, 0), true),
            Some(Point::new(0, 0))
        );
        assert_eq!(
            find_forward(&l, &needle, Point::new(0, 1), true),
            Some(Point::new(0, 8))
        );
        assert_eq!(
            find_forward(&l, &needle, Point::new(0, 9), true),
            Some(Point::new(1, 4))
        );
        assert_eq!(
            find_backward(&l, &needle, Point::new(1, 4), true),
            Some(Point::new(0, 8))
        );
        assert_eq!(find_last(&l, &needle, true), Some(Point::new(1, 4)));
    }

    #[test]
    fn smart_case() {
        let l = lines("Foo foo");
        let needle: Vec<char> = "foo".chars().collect();
        assert_eq!(
            find_forward(&l, &needle, Point::new(0, 0), true),
            Some(Point::new(0, 0))
        );
        assert_eq!(
            find_forward(&l, &needle, Point::new(0, 0), false),
            Some(Point::new(0, 4))
        );
    }

    #[test]
    fn regex_forward_backward_and_captures() {
        let l = lines("foo bar1 baz foo2\nbar3 foo");
        let re = compile(&"foo(\\d*)".chars().collect::<Vec<_>>(), true).unwrap();
        let (start, end, groups) = regex_find_forward(&l, &re, Point::new(0, 0)).unwrap();
        assert_eq!((start, end), (Point::new(0, 0), Point::new(0, 3)));
        assert_eq!(groups, vec![Some("foo".into()), Some("".into())]);
        let (start, end, groups) = regex_find_forward(&l, &re, Point::new(0, 1)).unwrap();
        assert_eq!((start, end), (Point::new(0, 13), Point::new(0, 17)));
        assert_eq!(groups[1].as_deref(), Some("2"));
        let (start, end, _) = regex_find_backward(&l, &re, Point::new(1, 4)).unwrap();
        assert_eq!((start, end), (Point::new(0, 13), Point::new(0, 17)));
        assert_eq!(all_in_line_regex(&l[0], &re), vec![(0, 3), (13, 17)]);
    }

    #[test]
    fn regex_invalid_pattern_does_not_compile() {
        assert!(compile(&"([a".chars().collect::<Vec<_>>(), true).is_none());
    }

    #[test]
    fn regex_case_insensitive_matches_fold() {
        let l = lines("Foo foo");
        let re = compile(&"foo".chars().collect::<Vec<_>>(), true).unwrap();
        assert_eq!(
            regex_find_forward(&l, &re, Point::new(0, 1)).map(|(s, _, _)| s),
            Some(Point::new(0, 4))
        );
    }

    #[test]
    fn japanese_search() {
        let l = lines("これはテストです");
        let needle: Vec<char> = "テスト".chars().collect();
        assert_eq!(
            find_forward(&l, &needle, Point::new(0, 0), true),
            Some(Point::new(0, 3))
        );
    }
}
