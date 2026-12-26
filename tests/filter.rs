use serde_json::{Value, json};
use taskfactory::filter::Filter;
use taskfactory::refresh::Task;

fn task(fields: Value) -> Task {
    let mut json = json!({
        "uuid": "u", "description": "d", "status": "pending", "urgency": 0.0,
    });
    json.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    serde_json::from_value(json).unwrap()
}

fn counts(list: &[(&str, usize)]) -> Vec<(String, usize)> {
    list.iter()
        .map(|&(name, count)| (name.to_owned(), count))
        .collect()
}

#[test]
fn a_project_shows_itself_and_its_subprojects() {
    let filter = Filter {
        project: Some("home".into()),
        ..Filter::default()
    };
    for (project, shown) in [
        ("home", true),
        ("home.garden", true),
        ("home.garden.shed", true),
        ("homework", false),
        ("work.home", false),
        ("", false),
    ] {
        assert_eq!(
            filter.shows(&task(json!({"project": project}))),
            shown,
            "{project}"
        );
    }
}

#[test]
fn a_project_and_a_tag_must_both_hold() {
    let filter = Filter {
        project: Some("home".into()),
        tag: Some("next".into()),
        ..Filter::default()
    };
    assert!(filter.shows(&task(json!({"project": "home", "tags": ["a", "next"]}))));
    assert!(!filter.shows(&task(json!({"project": "home", "tags": ["a"]}))));
    assert!(!filter.shows(&task(json!({"project": "work", "tags": ["next"]}))));
}

#[test]
fn ancestors_are_listed_and_count_their_subprojects() {
    let tasks = [
        task(json!({"project": "home.garden.shed"})),
        task(json!({"project": "home.garden"})),
        task(json!({"project": "home.kitchen"})),
        task(json!({})),
    ];
    assert_eq!(
        Filter::default().projects(&tasks),
        counts(&[
            ("home", 3),
            ("home.garden", 2),
            ("home.garden.shed", 1),
            ("home.kitchen", 1),
        ])
    );
}

#[test]
fn subprojects_follow_their_project() {
    let tasks = ["a-b", "a.b", "a", "b"].map(|project| task(json!({"project": project})));
    let names: Vec<_> = Filter::default()
        .projects(&tasks)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    assert_eq!(names, ["a", "a.b", "a-b", "b"]);
}

#[test]
fn the_selection_does_not_narrow_the_lists() {
    let tasks = [
        task(json!({"project": "home", "tags": ["b", "a"]})),
        task(json!({"project": "work", "tags": ["b"]})),
    ];
    let filter = Filter {
        project: Some("home".into()),
        tag: Some("a".into()),
        ..Filter::default()
    };
    assert_eq!(filter.projects(&tasks), counts(&[("home", 1), ("work", 1)]));
    assert_eq!(filter.tags(&tasks), counts(&[("a", 1), ("b", 2)]));
}

#[test]
fn hidden_completed_tasks_are_neither_shown_nor_counted() {
    let tasks = [
        task(json!({"project": "home", "tags": ["a"]})),
        task(json!({"project": "old", "tags": ["b"], "status": "completed"})),
    ];
    let mut filter = Filter::default();
    assert!(filter.shows(&tasks[1]));
    assert_eq!(filter.projects(&tasks), counts(&[("home", 1), ("old", 1)]));

    filter.hide_completed = true;
    assert!(!filter.shows(&tasks[1]));
    assert_eq!(filter.projects(&tasks), counts(&[("home", 1)]));
    assert_eq!(filter.tags(&tasks), counts(&[("a", 1)]));
}

#[test]
fn a_selection_that_is_no_longer_listed_is_cleared() {
    let mut filter = Filter {
        project: Some("home".into()),
        tag: Some("gone".into()),
        ..Filter::default()
    };
    // `home` stays listed as an ancestor.
    let tasks = [task(json!({"project": "home.garden", "tags": ["a"]}))];
    filter.prune(&filter.projects(&tasks), &filter.tags(&tasks));
    assert_eq!(filter.project.as_deref(), Some("home"));
    assert_eq!(filter.tag, None);

    filter.prune(&[], &[]);
    assert_eq!(filter.project, None);
}

#[test]
fn a_search_matches_the_title_an_annotation_the_project_or_a_tag_ignoring_case() {
    let filter = Filter {
        search: "GARD".into(),
        ..Filter::default()
    };
    for (fields, shown) in [
        (json!({"project": "home.garden"}), true),
        (
            json!({"project": "home", "tags": ["backyard", "Garden"]}),
            true,
        ),
        (json!({"description": "Water the garden"}), true),
        (
            json!({"annotations": [
                {"description": "first"},
                {"description": "## Plan\nCall the Gardener"},
            ]}),
            true,
        ),
        (
            json!({
                "project": "home", "tags": ["next"], "description": "Cook",
                "annotations": [{"description": "Buy rice"}],
            }),
            false,
        ),
        (json!({}), false),
    ] {
        assert_eq!(filter.shows(&task(fields.clone())), shown, "{fields}");
    }
    assert!(Filter::default().shows(&task(json!({}))));
}
