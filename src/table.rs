//! Spreadsheet checklists: Google Sheets (fetched as CSV), CSV files, and cells copied out of a
//! spreadsheet (tab-separated). Works out which column is the item, which the area and which a
//! done checkbox, and turns the rows into checklist items.

use crate::checklist;
use crate::model::Step;

/// Splits CSV / TSV text into rows of cells. Quoted cells may hold the separator, quotes ("")
/// and line breaks.
pub fn parse_delimited(text: &str, sep: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            match c {
                '"' if chars.peek() == Some(&'"') => {
                    cell.push('"');
                    chars.next();
                }
                '"' => quoted = false,
                c => cell.push(c),
            }
            continue;
        }
        match c {
            '"' if cell.is_empty() => quoted = true,
            c if c == sep => row.push(std::mem::take(&mut cell)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    for r in &mut rows {
        for c in r.iter_mut() {
            *c = c.trim().to_string();
        }
    }
    rows
}

/// Text copied from a spreadsheet: most lines have tabs in them. Returns the separator.
pub fn looks_tabular(text: &str) -> Option<char> {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(200).collect();
    if lines.len() < 2 {
        return None;
    }
    let tabbed = lines.iter().filter(|l| l.contains('\t')).count();
    (tabbed * 10 >= lines.len() * 6).then_some('\t')
}

/// Which column is what. Columns are numbered from 0.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TableMap {
    /// The row with the column names (None = no header row).
    pub header: Option<usize>,
    pub item: usize,
    pub area: Option<usize>,
    /// A checkbox / "done" column; its ticks are taken only when `take_ticks`.
    pub done: Option<usize>,
    /// A number column ("#"), joined to the item name when names repeat ("Gold Skulltula #12").
    pub number: Option<usize>,
}

impl TableMap {
    /// "item=1,area=0,done=-,number=-,header=0": kept with the guide, so updates are read the same way.
    pub fn encode(&self) -> String {
        let o = |v: Option<usize>| v.map_or("-".to_string(), |x| x.to_string());
        format!("table:item={},area={},done={},number={},header={}", self.item, o(self.area), o(self.done), o(self.number), o(self.header))
    }

    pub fn decode(s: &str) -> Option<TableMap> {
        let rest = s.strip_prefix("table:")?;
        let mut m = TableMap::default();
        for part in rest.split(',') {
            let (k, v) = part.split_once('=')?;
            let n = v.parse::<usize>().ok();
            match k {
                "item" => m.item = n?,
                "area" => m.area = n,
                "done" => m.done = n,
                "number" => m.number = n,
                "header" => m.header = n,
                _ => {}
            }
        }
        Some(m)
    }
}

const ITEM_NAMES: [&str; 14] = ["item", "name", "title", "collectible", "trophy", "achievement", "quest", "objective", "task", "mission", "treasure", "chest", "location name", "what"];
const AREA_NAMES: [&str; 9] = ["area", "location", "region", "chapter", "section", "zone", "map", "world", "level"];
const DONE_NAMES: [&str; 7] = ["done", "got", "obtained", "complete", "completed", "check", "status"];
const NUMBER_NAMES: [&str; 5] = ["#", "no", "no.", "number", "num"];

fn is_tick(s: &str) -> Option<bool> {
    match s.trim().to_lowercase().as_str() {
        "true" | "yes" | "y" | "x" | "\u{2713}" | "\u{2714}" | "\u{2611}" | "done" | "got" | "1" => Some(true),
        "false" | "no" | "n" | "" | "\u{2610}" | "0" | "-" => Some(false),
        _ => None,
    }
}

/// A column name like "Name", "Got?" or "Location name": short, with a known word in it.
fn header_has(cell: &str, names: &[&str]) -> bool {
    let c = cell.trim().to_lowercase();
    let words: Vec<&str> = c.split(|ch: char| !ch.is_alphanumeric() && ch != '#').filter(|w| !w.is_empty()).collect();
    !c.is_empty() && (names.contains(&c.as_str()) || (words.len() <= 2 && names.iter().any(|n| words.contains(n))))
}

/// Guesses the columns: from a header row when there is one, else from what the cells hold.
pub fn guess_map(rows: &[Vec<String>]) -> Option<TableMap> {
    let width = rows.iter().map(|r| r.len()).max()?;
    if width == 0 {
        return None;
    }
    // the header: one of the first rows with 2+ cells, at least one of them a known column name
    let header = rows.iter().take(8).position(|r| {
        r.iter().filter(|c| !c.is_empty()).count() >= 2 && r.iter().any(|c| header_has(c, &ITEM_NAMES) || header_has(c, &AREA_NAMES) || header_has(c, &DONE_NAMES))
    });
    let body: Vec<&Vec<String>> = rows.iter().skip(header.map_or(0, |h| h + 1)).collect();
    let cell = |r: &Vec<String>, c: usize| r.get(c).map(String::as_str).unwrap_or("").to_string();
    let filled = |c: usize| body.iter().filter(|r| !cell(r, c).is_empty()).count();
    let all_ticks = |c: usize| filled(c) > 0 && body.iter().all(|r| is_tick(&cell(r, c)).is_some());
    let all_numbers = |c: usize| filled(c) * 2 > body.len() && body.iter().all(|r| cell(r, c).is_empty() || cell(r, c).parse::<u32>().is_ok());
    let avg_len = |c: usize| body.iter().map(|r| cell(r, c).chars().count()).sum::<usize>() as f32 / filled(c).max(1) as f32;
    let named = |names: &[&str]| header.and_then(|h| (0..width).find(|c| header_has(&cell(&rows[h], *c), names)));

    let done = named(&DONE_NAMES).filter(|c| all_ticks(*c)).or_else(|| (0..width).find(|c| all_ticks(*c) && body.iter().any(|r| is_tick(&cell(r, *c)) == Some(true) || cell(r, *c).eq_ignore_ascii_case("false"))));
    let number = named(&NUMBER_NAMES).or_else(|| (0..width).find(|c| Some(*c) != done && all_numbers(*c)));
    let area = named(&AREA_NAMES);
    let item = named(&ITEM_NAMES).filter(|c| Some(*c) != area).or_else(|| {
        // the leftmost column that's (nearly) as filled in as the fullest one: names come before
        // their descriptions
        let cols: Vec<usize> = (0..width).filter(|c| Some(*c) != done && Some(*c) != number && Some(*c) != area).collect();
        let most = cols.iter().map(|c| filled(*c)).max()?;
        cols.into_iter().find(|c| filled(*c) * 10 >= most * 8 && avg_len(*c) > 0.0)
    })?;
    Some(TableMap { header, item, area, done, number })
}

/// The rows as checklist items. Rows with only their first cell filled (and the item in another
/// column) are area headings. Other filled columns go into the item's details.
pub fn table_steps(rows: &[Vec<String>], map: &TableMap, take_ticks: bool) -> Vec<Step> {
    let names: Vec<String> = map.header.and_then(|h| rows.get(h)).cloned().unwrap_or_default();
    let cell = |r: &Vec<String>, c: usize| r.get(c).map(String::as_str).unwrap_or("").trim().to_string();
    let body: Vec<&Vec<String>> = rows.iter().skip(map.header.map_or(0, |h| h + 1)).collect();
    // names that repeat ("Gold Skulltula") get their number
    let mut counts = std::collections::HashMap::new();
    for r in &body {
        *counts.entry(cell(r, map.item).to_lowercase()).or_insert(0) += 1;
    }
    let mut section = String::new();
    let mut out = Vec::new();
    for r in body {
        let filled: Vec<usize> = (0..r.len()).filter(|c| !cell(r, *c).is_empty()).collect();
        if filled.is_empty() {
            continue;
        }
        // a heading row: one cell filled, not in the item column
        if filled.len() == 1 && filled[0] != map.item && Some(filled[0]) != map.done {
            section = checklist::plain_quotes(&cell(r, filled[0]));
            continue;
        }
        let mut name = cell(r, map.item);
        if name.is_empty() {
            continue;
        }
        if let Some(n) = map.number.map(|c| cell(r, c)).filter(|n| !n.is_empty()) {
            if counts.get(&name.to_lowercase()).copied().unwrap_or(0) > 1 {
                name = format!("{name} #{n}");
            }
        }
        let area = map.area.map(|c| cell(r, c)).filter(|a| !a.is_empty());
        let mut details = Vec::new();
        for c in 0..r.len() {
            if c == map.item || Some(c) == map.area || Some(c) == map.done || Some(c) == map.number {
                continue;
            }
            let v = cell(r, c);
            if v.is_empty() || is_tick(&v).is_some() && v.len() <= 5 {
                continue;
            }
            match names.get(c).map(|h| h.trim()).filter(|h| !h.is_empty()) {
                Some(h) => details.push(format!("{h}: {v}")),
                None => details.push(v),
            }
        }
        let text = checklist::plain_quotes(&checklist::strip_symbols(&name));
        let kind = checklist::kind_for_label(&text);
        out.push(Step {
            section: area.unwrap_or_else(|| section.clone()),
            detail: checklist::plain_quotes(&details.join(" \u{b7} ")),
            done: take_ticks && map.done.is_some_and(|c| is_tick(&cell(r, c)) == Some(true)),
            anchor: name,
            kind,
            ..Step::task(text)
        });
    }
    out
}

/// Spreadsheet text (CSV when `sep` is ',', else tab-separated) as checklist items, with the map
/// used (`map` = None works it out).
pub fn parse(text: &str, sep: char, map: Option<&TableMap>, take_ticks: bool) -> (Vec<Step>, Option<TableMap>, Vec<String>) {
    let rows = parse_delimited(text, sep);
    let Some(map) = map.cloned().or_else(|| guess_map(&rows)) else { return (Vec::new(), None, Vec::new()) };
    let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let headers = (0..width)
        .map(|c| {
            let h = map.header.and_then(|h| rows.get(h)).and_then(|r| r.get(c)).cloned().unwrap_or_default();
            let col = column_letter(c);
            if h.is_empty() { format!("Column {col}") } else { format!("{col}: {h}") }
        })
        .collect();
    (table_steps(&rows, &map, take_ticks), Some(map), headers)
}

/// 0 → "A", 26 → "AA".
pub fn column_letter(mut c: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::StepKind;

    #[test]
    fn csv_cells_with_quotes_commas_and_breaks() {
        let rows = parse_delimited("a,\"b, c\",\"say \"\"hi\"\"\"\r\n\"two\nlines\",x,\n", ',');
        assert_eq!(rows, vec![vec!["a", "b, c", "say \"hi\""], vec!["two\nlines", "x", ""]]);
        assert_eq!(column_letter(0), "A");
        assert_eq!(column_letter(27), "AB");
    }

    #[test]
    fn a_collectibles_sheet_with_headers_and_ticks() {
        let csv = "Got?,#,Name,Location,How to get\n\
                   FALSE,1,Gold Skulltula,Deku Tree,Alcove past the switch\n\
                   TRUE,2,Gold Skulltula,Deku Tree,On the vines\n\
                   FALSE,,Kokiri Sword,Kokiri Forest,Chest through the crawlspace\n";
        let (steps, map, headers) = parse(csv, ',', None, true);
        let map = map.unwrap();
        assert_eq!((map.item, map.area, map.done, map.number, map.header), (2, Some(3), Some(0), Some(1), Some(0)));
        assert_eq!(headers[2], "C: Name");
        assert_eq!(steps.iter().map(|s| s.text.as_str()).collect::<Vec<_>>(), ["Gold Skulltula #1", "Gold Skulltula #2", "Kokiri Sword"]);
        assert_eq!(steps[0].section, "Deku Tree");
        assert_eq!(steps[0].detail, "How to get: Alcove past the switch");
        assert_eq!(steps.iter().map(|s| s.done).collect::<Vec<_>>(), [false, true, false]);
        let (untaken, _, _) = parse(csv, ',', Some(&map), false);
        assert!(untaken.iter().all(|s| !s.done), "ticks only when asked");
        assert_eq!(TableMap::decode(&map.encode()), Some(map));
    }

    #[test]
    fn heading_rows_and_pasted_cells() {
        // copied out of Sheets: tab-separated, with area rows in column A and items in B
        let tsv = "Chapter 1\t\t\n\tTrophy: First Steps\tFinish the prologue\n\tMissable Letter\tTalk to Mira\nChapter 2\t\t\n\tGrand Bridge\tCross it\n";
        assert_eq!(looks_tabular(tsv), Some('\t'));
        assert_eq!(looks_tabular("just a line\nand another"), None);
        let (steps, map, _) = parse(tsv, '\t', None, false);
        assert_eq!(map.unwrap().item, 1);
        assert_eq!(steps.iter().map(|s| (s.section.as_str(), s.text.as_str())).collect::<Vec<_>>(), [("Chapter 1", "Trophy: First Steps"), ("Chapter 1", "Missable Letter"), ("Chapter 2", "Grand Bridge")]);
        assert_eq!(steps[0].kind, StepKind::Achievement);
        assert_eq!(steps[1].detail, "Talk to Mira");
    }
}
