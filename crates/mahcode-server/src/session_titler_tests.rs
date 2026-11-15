use super::smart_provisional_title;

#[test]
fn test_smart_provisional_title_strips_fillers_and_capitalizes() {
    let title1 = smart_provisional_title(
        "now that’s probably a wirellm bug right? whh doesn’t the provider show support for reasoning",
    );
    assert_eq!(title1, "Wirellm Bug Right Whh Doesn’t Provider");

    let title2 = smart_provisional_title(
        "let’s fix a bug bugs in mah code, when a selector is clicked,the focus should be on the models",
    );
    assert_eq!(title2, "Bugs In Mah Code When Selector");

    let title3 = smart_provisional_title("can you please add support for dark mode?");
    assert_eq!(title3, "Add Support For Dark Mode");

    let title4 = smart_provisional_title("<USER_REQUEST>\nauto naming the session doesn't work...\n</USER_REQUEST>");
    assert_eq!(title4, "Auto Naming Session Doesn't Work");

    let title5 = smart_provisional_title("   ");
    assert_eq!(title5, "New Session");
}
