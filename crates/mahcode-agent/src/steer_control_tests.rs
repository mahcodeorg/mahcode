use mahcode_core::MessageId;

use super::WaitingSteers;

#[test]
fn only_a_waiting_forceable_message_can_be_forced() {
    let steers = WaitingSteers::default();
    let (taken, waiting, unforceable) = (MessageId::new(), MessageId::new(), MessageId::new());
    steers.add(taken, "a", true);
    steers.add(waiting, "b", true);
    steers.add(unforceable, "c", false);

    steers.claim(taken);
    assert!(!steers.force(taken), "picked up just before the click");
    assert!(!steers.force(unforceable));
    assert!(!steers.force(MessageId::new()));
    assert!(steers.force(waiting));
    assert!(steers.force(waiting), "a second click is accepted and changes nothing");
    assert_eq!(steers.list().iter().filter(|m| m.forcing).count(), 1);
}
