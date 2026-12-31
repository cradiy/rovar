use super::*;
use crate::home::frames::{Index, Probe};

fn collect(
    session: &Session,
    index: &Index,
    section: Section,
    filter: &str,
    page: usize,
) -> Listing {
    Listing::collect(
        session,
        Some(index),
        |_| true,
        None,
        section,
        filter,
        PageRequest {
            number: page,
            size: section.page_size(false),
            sort: FileSort::CreatedOldest,
            reveal: None,
        },
    )
}

fn project(name: &str, n: u64) -> Recent {
    Recent {
        path: format!("{name}.rovar").into(),
        title: name.to_owned(),
        created: n,
        modified: n,
        preview: Some(format!("{name}.png")),
        views: Default::default(),
    }
}

#[test]
fn folders_and_documents_share_a_page_and_recent_ignores_membership() {
    let mut s = Session::default();
    let index = Index::default();
    let id = s.folders.create(None, None, "Library").unwrap();
    s.folders.create(Some("remote"), None, "Team").unwrap();
    for i in 0..7 {
        s.remember(project(&format!("File {i}"), i));
    }
    let first = &s.recent[0].path;
    s.folders.move_file(None, first, Some(id)).unwrap();
    s.removed_recent.insert(s.recent[1].path.clone());

    let root = collect(&s, &index, Section::ROOT, "", 0);
    assert_eq!(root.total, 7);
    assert_eq!(root.cards.len(), PAGE_SIZE);
    assert!(
        matches!(&root.cards[0], Card::Folder(f) if f.count == 1 && f.covers == ["File 6.png"])
    );
    assert!(matches!(&root.cards[1], Card::Project(file, _) if file.title == "File 0"));
    let last = collect(&s, &index, Section::ROOT, "", 99);
    assert_eq!(last.page, 1);
    assert!(matches!(&last.cards[..], [Card::Project(file, _)] if file.title == "File 5"));
    let recent = collect(&s, &index, Section::Recent, "", 0);
    assert_eq!(recent.total, 6);
    assert!(matches!(&recent.cards[0], Card::Project(file, _) if &file.path == first));
    s.folders
        .move_file(None, &s.recent[1].path, Some(id))
        .unwrap();
    assert_eq!(collect(&s, &index, Section::ROOT, "", 1).page, 0);
}

#[test]
fn alphabetical_order_sorts_folders_and_titles_before_pagination() {
    let mut s = Session::default();
    s.folders.create(None, None, "Zulu").unwrap();
    s.folders.create(None, None, "beta").unwrap();
    for (i, title) in ["Delta", "alpha", "Bravo"].into_iter().enumerate() {
        let mut file = project(&format!("file-{i}"), i as u64);
        file.title = title.into();
        s.remember(file);
    }
    let page = |sort, number, query| {
        let list = Listing::collect(
            &s,
            None,
            |_| true,
            None,
            Section::ROOT,
            query,
            PageRequest {
                number,
                size: 3,
                sort,
                reveal: None,
            },
        );
        list.cards
            .into_iter()
            .map(|card| match card {
                Card::Folder(f) => f.folder.name,
                Card::Project(file, _) => file.title,
                Card::Board(..) => unreachable!(),
            })
            .collect::<Vec<_>>()
    };
    use FileSort::{NameAscending, NameDescending};
    assert_eq!(page(NameAscending, 0, ""), ["beta", "Zulu", "alpha"]);
    assert_eq!(page(NameAscending, 1, ""), ["Bravo", "Delta"]);
    assert_eq!(page(NameDescending, 0, ""), ["Zulu", "beta", "Delta"]);
    assert_eq!(page(NameDescending, 1, ""), ["Bravo", "alpha"]);
    assert_eq!(page(NameAscending, 0, "A"), ["beta", "alpha", "Bravo"]);
    assert_eq!(
        page(FileSort::CreatedOldest, 0, ""),
        ["Zulu", "beta", "Delta"]
    );
}

#[test]
fn moving_an_item_reveals_its_page_in_the_destination() {
    let mut s = Session::default();
    let id = s.folders.create(None, None, "Studio").unwrap();
    for i in 0..PAGE_SIZE {
        s.remember(project(&format!("File {i}"), i as u64));
    }
    let path = s.recent[0].path.clone();
    s.folders.move_file(None, &path, Some(id)).unwrap();
    s.folders.move_file(None, &path, None).unwrap();
    let reveal = |target: Target, previous| {
        Listing::collect(
            &s,
            None,
            |_| true,
            None,
            Section::ROOT,
            "",
            PageRequest {
                number: previous,
                size: PAGE_SIZE,
                sort: FileSort::CreatedOldest,
                reveal: Some(&target),
            },
        )
    };
    let last = reveal(Target::Project(path.clone()), 0);
    assert_eq!(last.page, 1);
    assert!(matches!(&last.cards[..], [Card::Project(file, _)] if file.path == path));
    assert_eq!(reveal(Target::Folder(id), 1).page, 0);
}

#[test]
fn folder_search_includes_nested_projects_and_excludes_siblings() {
    let mut s = Session::default();
    let index = Index::default();
    let parent = s.folders.create(None, None, "Mobile").unwrap();
    let child = s.folders.create(None, Some(parent), "Travel").unwrap();
    let other = s.folders.create(None, None, "Travel guide").unwrap();
    s.remember(project("Travel backpack", 1));
    s.remember(project("Travel maps", 2));
    s.folders
        .move_file(None, &s.recent[0].path, Some(child))
        .unwrap();
    s.folders
        .move_file(None, &s.recent[1].path, Some(other))
        .unwrap();
    let section = Section::Files(Some(parent));
    let direct = collect(&s, &index, section, "", 0);
    assert!(matches!(&direct.cards[..], [Card::Folder(folder)] if folder.folder.id == child));
    let search = collect(&s, &index, section, " TRAVel ", 0);
    assert!(
        matches!(&search.cards[..], [Card::Folder(_), Card::Project(file, _)] if file.title == "Travel maps")
    );
    assert_eq!(collect(&s, &index, Section::ROOT, "travel", 0).total, 4);
    let nested = collect(&s, &index, Section::Files(Some(child)), "", 0);
    assert_eq!(
        nested
            .trail
            .iter()
            .map(|crumb| crumb.id)
            .collect::<Vec<_>>(),
        [parent, child]
    );
    let missing = Section::Files(Some(Uuid::new_v4()));
    assert_eq!(collect(&s, &index, missing, "", 0).section, Section::ROOT);
}

#[test]
fn frame_search_only_rasterizes_the_visible_result_page() {
    let mut s = Session::default();
    let mut index = Index::default();
    s.remember(project("Trails", 1));
    let file = &s.recent[0];
    let frames = (1..=10)
        .map(|id| Board {
            page: "page-1".into(),
            page_name: "Onboarding".into(),
            id,
            name: format!("Tour {id}"),
        })
        .collect();
    index.record(file.path.clone(), file.modified, Some(frames));
    let project = collect(&s, &index, Section::ROOT, "tour 8", 0);
    assert!(matches!(&project.cards[..], [Card::Project(_, Some(10))]));
    let results = collect(&s, &index, Section::Frames, "onboarding", 1);
    assert_eq!(results.total, 10);
    assert_eq!(results.cards.len(), 2);
    assert!(
        matches!(results.probe, Some(Probe::Covers { ids, .. }) if ids == BTreeSet::from([9, 10]))
    );
    let frame = collect(&s, &index, Section::Frames, "Tour 7", 0);
    assert!(matches!(&frame.cards[..], [Card::Board(_, board, _)] if board.id == 7));
    index.invalidate(&file.path);
    let stale = collect(&s, &index, Section::Frames, "", 0);
    assert!(stale.cards.is_empty());
    assert!(matches!(stale.probe, Some(Probe::Headers(paths)) if paths.contains_key(&file.path)));
}
