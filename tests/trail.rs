use taskfactory::trail::Trail;

#[test]
fn a_followed_dependency_leads_back_to_where_it_was_opened() {
    let mut trail = Trail::default();
    trail.follow("a", "A", "b");
    assert_eq!(trail.previous("b"), Some(("a", "A")));
    assert_eq!(trail.back().as_deref(), Some("a"));
    assert_eq!(trail.previous("a"), None);
}

#[test]
fn several_steps_are_taken_back_one_at_a_time() {
    let mut trail = Trail::default();
    trail.follow("a", "A", "b");
    trail.follow("b", "B", "c");
    assert_eq!(trail.previous("c"), Some(("b", "B")));
    assert_eq!(trail.back().as_deref(), Some("b"));
    assert_eq!(trail.previous("b"), Some(("a", "A")));
    assert_eq!(trail.back().as_deref(), Some("a"));
    assert_eq!(trail.previous("a"), None);
}

#[test]
fn a_task_not_reached_through_a_dependency_has_no_way_back() {
    let mut trail = Trail::default();
    assert_eq!(trail.previous("a"), None);
    trail.follow("a", "A", "b");
    assert_eq!(trail.previous("a"), None);
    assert_eq!(trail.previous("x"), None);
}

#[test]
fn following_from_an_unrelated_task_drops_the_old_trail() {
    let mut trail = Trail::default();
    trail.follow("a", "A", "b");
    trail.follow("x", "X", "y");
    assert_eq!(trail.back().as_deref(), Some("x"));
    assert_eq!(trail.previous("b"), None);
    assert_eq!(trail.back(), None);
}
