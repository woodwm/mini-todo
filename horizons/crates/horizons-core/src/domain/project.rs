use super::Horizon;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub id: i64,
    pub name: String,
    pub color: usize,
    pub collapsed: bool,
}

pub fn workflow(style: usize) -> Vec<Column> {
    let names: &[&str] = match style {
        1 => &["Ideas", "Experiments", "Writing", "Review", "Published"],
        2 => &["Backlog", "In progress", "Review", "Done"],
        3 => &["Resources", "Studying", "Practising", "Mastered"],
        4 => &["Someday", "Next", "Doing", "Done"],
        5 => &["Wishlist", "Planning", "Booked", "Ready"],
        _ => &["To do"],
    };
    names
        .iter()
        .enumerate()
        .map(|(i, name)| Column {
            id: i as i64,
            name: name.to_string(),
            color: if i + 1 == names.len() && i > 0 { 4 } else { i },
            collapsed: false,
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub style: usize,
    pub columns: Vec<Column>,
    pub favourite: bool,
    pub archived: bool,
    pub template: Option<Vec<Step>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub title: String,
    pub lane: Horizon,
    pub parent: Option<usize>,
    pub column: i64,
}
